// Differential test of applock (docs/RUST.md R6): the C++ implementation as it was before the module
// moved (OldCpp below, a frozen copy: it stays the oracle) against the Rust one (brulion-applock over
// the bridge) and against applock/applock.h — the facade — on random sequences of the state machine's
// events (every policy, times going back, huge waits, restored attempts: the whole state is compared
// after each event), the waits after wrong PINs, the PINs' validity and the stored hashes (a hash
// made by one side verifies on the other: BearSSL's PBKDF2 in crypto/ against RustCrypto's).
#include "applock/applock.h"
#include "bridge/qstring.h"
#include "brulion-bridge/applock.rs.h"
#include "crypto/secrethash.h"
#include "differential.h"

#include <QRandomGenerator>
#include <QTest>

#include <array>

using namespace Qt::StringLiterals;
using namespace brulion;
using brulion::applock::Attempts;
using brulion::applock::Method;
using brulion::applock::Policy;

namespace OldCpp {

constexpr qint64 Minute = 60 * 1000;
constexpr int FreeAttempts = 4;

qint64 retryDelayMs(int failures)
{
    static constexpr std::array<qint64, 5> Waits = {30 * 1000, 1 * Minute, 2 * Minute, 5 * Minute, 15 * Minute};
    if (failures <= FreeAttempts)
        return 0;
    const qsizetype step = qMin<qsizetype>(failures - FreeAttempts - 1, Waits.size() - 1);
    return Waits[std::size_t(step)];
}

class LockState {
public:
    void setPolicy(const Policy &policy)
    {
        m_policy = policy;
        if (!m_policy.enabled)
            m_locked = false;
    }
    const Policy &policy() const { return m_policy; }
    bool locked() const { return m_locked; }
    void started(qint64 now)
    {
        m_inBackground = false;
        m_lastActivity = now;
        m_locked = m_policy.enabled && m_policy.lockOnStart;
    }
    void wentToBackground(qint64 now)
    {
        if (m_inBackground)
            return;
        m_inBackground = true;
        m_backgroundSince = now;
    }
    bool cameToForeground(qint64 now)
    {
        if (!m_inBackground)
            return false;
        m_inBackground = false;
        m_lastActivity = now;
        if (!m_policy.enabled || m_locked)
            return false;
        const qint64 away = now - m_backgroundSince;
        if (away < 0 || away >= qint64(qMax(0, m_policy.backgroundMinutes)) * Minute) {
            m_locked = true;
            return true;
        }
        return false;
    }
    void activity(qint64 now) { m_lastActivity = now; }
    bool tick(qint64 now)
    {
        const qint64 deadline = nextDeadline();
        if (deadline < 0 || now < deadline)
            return false;
        m_locked = true;
        return true;
    }
    qint64 nextDeadline() const
    {
        if (!m_policy.enabled || m_locked || m_inBackground || m_policy.idleMinutes <= 0)
            return -1;
        return m_lastActivity + qint64(m_policy.idleMinutes) * Minute;
    }
    void lockNow()
    {
        if (m_policy.enabled)
            m_locked = true;
    }
    void unlocked(qint64 now)
    {
        m_locked = false;
        m_lastActivity = now;
        m_attempts = {};
    }
    void disable()
    {
        m_policy.enabled = false;
        m_locked = false;
        m_attempts = {};
    }
    void failedAttempt(qint64 wallNow)
    {
        ++m_attempts.failures;
        m_attempts.lastFailure = wallNow;
    }
    bool attemptAllowed(qint64 wallNow) const
    {
        const qint64 at = retryAt();
        return at == 0 || wallNow >= at || wallNow < m_attempts.lastFailure;
    }
    qint64 retryAt() const
    {
        const qint64 delay = retryDelayMs(m_attempts.failures);
        return delay == 0 ? 0 : m_attempts.lastFailure + delay;
    }
    Attempts attempts() const { return m_attempts; }
    void restoreAttempts(const Attempts &attempts) { m_attempts = attempts; }

private:
    Policy m_policy;
    bool m_locked = false;
    bool m_inBackground = false;
    qint64 m_backgroundSince = 0;
    qint64 m_lastActivity = 0;
    Attempts m_attempts;
};

bool isValidPin(QStringView pin)
{
    if (pin.size() < 4 || pin.size() > 16)
        return false;
    for (const QChar c : pin) {
        if (c < u'0' || c > u'9')
            return false;
    }
    return true;
}

QString hashPin(QStringView pin)
{
    return isValidPin(pin) ? crypto::hashSecret(pin) : QString();
}

bool verifyPin(QStringView stored, QStringView pin)
{
    return isValidPin(pin) && crypto::verifySecret(stored, pin);
}

} // namespace OldCpp

namespace {

namespace rsl = brulion::rs::applock;

rsl::Policy toRust(const Policy &p)
{
    return rsl::Policy{p.enabled, p.method == Method::Device ? rsl::Method::Device : rsl::Method::Pin, p.lockOnStart,
                       p.backgroundMinutes, p.idleMinutes};
}

Policy toQt(const rsl::Policy &p)
{
    Policy out;
    out.enabled = p.enabled;
    out.method = p.method == rsl::Method::Device ? Method::Device : Method::Pin;
    out.lockOnStart = p.lock_on_start;
    out.backgroundMinutes = p.background_minutes;
    out.idleMinutes = p.idle_minutes;
    return out;
}

/// The Rust state with the C++ class's method names, to run one sequence on all three.
class RustLock {
public:
    RustLock() : m_state(rsl::lock_state_new()) { }
    void setPolicy(const Policy &policy) { m_state->set_policy(toRust(policy)); }
    Policy policy() const { return toQt(m_state->policy()); }
    bool locked() const { return m_state->locked(); }
    void started(qint64 now) { m_state->started(now); }
    void wentToBackground(qint64 now) { m_state->went_to_background(now); }
    bool cameToForeground(qint64 now) { return m_state->came_to_foreground(now); }
    void activity(qint64 now) { m_state->activity(now); }
    bool tick(qint64 now) { return m_state->tick(now); }
    qint64 nextDeadline() const { return m_state->next_deadline(); }
    void lockNow() { m_state->lock_now(); }
    void unlocked(qint64 now) { m_state->unlocked(now); }
    void disable() { m_state->disable(); }
    void failedAttempt(qint64 wallNow) { m_state->failed_attempt(wallNow); }
    bool attemptAllowed(qint64 wallNow) const { return m_state->attempt_allowed(wallNow); }
    qint64 retryAt() const { return m_state->retry_at(); }
    Attempts attempts() const
    {
        const rsl::Attempts a = m_state->attempts();
        return Attempts{a.failures, a.last_failure};
    }
    void restoreAttempts(const Attempts &attempts)
    {
        m_state->restore_attempts(rsl::Attempts{attempts.failures, attempts.lastFailure});
    }

private:
    rust::Box<rsl::LockState> m_state;
};

struct Op {
    int kind;
    qint64 a;
    qint64 b;
    qint64 c;
};

QString describe(const Op &op)
{
    return QStringLiteral("%1(%2, %3, %4)").arg(op.kind).arg(op.a).arg(op.b).arg(op.c);
}

/// One sequence of events as a text: every return value and the state after each event.
template<typename State>
QString run(const QList<Op> &ops)
{
    State s;
    QString trace;
    const auto state = [&] {
        const Policy p = s.policy();
        const Attempts a = s.attempts();
        trace += QStringLiteral("[locked %1 deadline %2 retryAt %3 failures %4 last %5 policy %6 %7 %8 %9 %10]")
                                        .arg(s.locked())
                                        .arg(s.nextDeadline())
                                        .arg(s.retryAt())
                                        .arg(a.failures)
                                        .arg(a.lastFailure)
                                        .arg(p.enabled)
                                        .arg(int(p.method))
                                        .arg(p.lockOnStart)
                                        .arg(p.backgroundMinutes)
                                        .arg(p.idleMinutes);
    };
    state();
    for (const Op &op : ops) {
        switch (op.kind) {
        case 0: {
            Policy p;
            p.enabled = op.a % 5 != 0;
            p.method = op.a % 2 ? Method::Device : Method::Pin;
            p.lockOnStart = op.b % 3 != 0;
            p.backgroundMinutes = int(op.b % 40) - 5; // (negative: counts as 0)
            p.idleMinutes = int(op.c % 40) - 5;
            s.setPolicy(p);
            break;
        }
        case 1: s.started(op.a); break;
        case 2: s.wentToBackground(op.a); break;
        case 3: trace += QString::number(s.cameToForeground(op.a)); break;
        case 4: s.activity(op.a); break;
        case 5: trace += QString::number(s.tick(op.a)); break;
        case 6: s.lockNow(); break;
        case 7: s.unlocked(op.a); break;
        case 8: s.disable(); break;
        case 9: s.failedAttempt(op.a); break;
        case 10: trace += QString::number(s.attemptAllowed(op.a)); break;
        case 11: s.restoreAttempts(Attempts{int(op.b), op.a}); break;
        default: break;
        }
        state();
    }
    return trace;
}

QList<QList<Op>> sequences(int count)
{
    QList<QList<Op>> out;
    QRandomGenerator random(20261206);
    constexpr qint64 Minute = 60 * 1000;
    // Times: a clock that moves forward mostly, now and then back; some far in the future.
    while (out.size() < count) {
        QList<Op> ops;
        qint64 now = random.bounded(1000);
        const int length = random.bounded(1, 40);
        for (int i = 0; i < length; ++i) {
            switch (random.bounded(5)) {
            case 0: now += random.bounded(30) * 1000; break;
            case 1: now += random.bounded(1, 90) * Minute; break;
            case 2:
                now -= random.bounded(0, 50) * Minute; // (back)
                break;
            case 3: now += qint64(random.bounded(2000)) * Minute * 60; break;
            default: break;
            }
            const int kind = random.bounded(12);
            ops.append({kind, kind == 0 ? qint64(random.bounded(100)) : now,
                        kind == 11 ? qint64(random.bounded(-3, 30)) : qint64(random.bounded(10000)),
                        qint64(random.bounded(10000))});
        }
        out.append(ops);
    }
    // Straight lines: a start, the background and the way back, the idle wait, the wrong PINs
    // (policy 2, 8, 20: enabled, a PIN, lock on start, 3 minutes in the background, 15 idle).
    out.append(QList<Op>{{0, 2, 8, 20}, {1, 0, 0, 0}, {2, 1000, 0, 0}, {3, 1000 + 70 * Minute, 0, 0}});
    out.append(QList<Op>{{0, 2, 8, 20}, {1, 0, 0, 0}, {7, 10, 0, 0}, {5, 5 * Minute, 0, 0}, {5, 16 * Minute, 0, 0}});
    QList<Op> wrong = {{0, 2, 8, 20}, {1, 0, 0, 0}};
    for (int i = 0; i < 12; ++i) {
        wrong.append({9, qint64(10000) * i, 0, 0});
        wrong.append({10, qint64(10000) * i + 40 * 1000, 0, 0});
        wrong.append({10, qint64(10000) * i - 1, 0, 0});
    }
    out.append(wrong);
    return out;
}

} // namespace

class TestAppLockDifferential : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void stateMachine();
    void retryDelays();
    void pinValidity();
    void pinHashes();
};

void TestAppLockDifferential::stateMachine()
{
    const QList<QList<Op>> inputs = sequences(1500);
    const auto show = [](const QList<Op> &ops) -> QString {
        QStringList parts;
        for (const Op &op : ops)
            parts << describe(op);
        return parts.join(u' ');
    };
    const auto oracle = [](const QList<Op> &ops) { return run<OldCpp::LockState>(ops); };
    QVERIFY(test::agree("C++ / Rust", inputs, oracle, [](const QList<Op> &ops) { return run<RustLock>(ops); }, show));
    QVERIFY(test::agree(
            "C++ / applock::LockState", inputs, oracle,
            [](const QList<Op> &ops) { return run<applock::LockState>(ops); }, show));
}

void TestAppLockDifferential::retryDelays()
{
    QList<int> failures;
    for (int i = -3; i < 80; ++i)
        failures.append(i);
    for (const int big : {1000, 100000, 2147483647})
        failures.append(big);
    const auto show = [](int n) -> QString { return QString::number(n); };
    const auto oracle = [](int n) { return OldCpp::retryDelayMs(n); };
    QVERIFY(test::agree("C++ / Rust", failures, oracle, [](int n) { return qint64(rsl::retry_delay_ms(n)); }, show));
    QVERIFY(test::agree("C++ / retryDelayMs", failures, oracle, [](int n) { return applock::retryDelayMs(n); }, show));
}

void TestAppLockDifferential::pinValidity()
{
    QList<QString> pins = test::differentialTexts(20261206, 150);
    pins.append({u"2580"_s, u"123"_s, u"12345678901234567"_s, u"1234567890123456"_s, u"٢٥٨٠"_s, u"25 80"_s,
                 u"２５８０"_s, u"+2580"_s, u"2580\n"_s, u"0000"_s, u"-258"_s, u"12345678901234567890"_s});
    QRandomGenerator random(7);
    while (pins.size() < 600) {
        QString pin;
        const int length = random.bounded(0, 20);
        for (int i = 0; i < length; ++i)
            pin += random.bounded(12) == 0 ? QString(QChar(0x0660 + random.bounded(10)))
                                           : QString::number(random.bounded(10));
        pins.append(pin);
    }
    const auto show = [](const QString &in) -> QString { return test::shown(in); };
    const auto oracle = [](const QString &in) { return OldCpp::isValidPin(in); };
    QVERIFY(test::agree(
            "C++ / Rust", pins, oracle,
            [](const QString &in) {
                const bridge::Utf8 utf8(in);
                return rsl::is_valid_pin(utf8.str());
            },
            show));
    QVERIFY(test::agree(
            "C++ / isValidPin", pins, oracle, [](const QString &in) { return applock::isValidPin(in); }, show));
}

void TestAppLockDifferential::pinHashes()
{
    // Hashes are salted and slow (210 000 rounds): a few PINs, each made by every side and checked by every
    // side — BearSSL's (crypto/) and RustCrypto's PBKDF2 must agree.
    const QStringList pins = {u"2580"_s, u"1234567890123456"_s};
    const QStringList wrongPins = {u"2581"_s, u"abcd"_s, QString(), u"٢٥٨٠"_s};
    for (const QString &pin : pins) {
        const bridge::Utf8 utf8(pin);
        const QString byCpp = OldCpp::hashPin(pin);
        const QString byRust = bridge::toQString(rsl::hash_pin(utf8.str()));
        const QString byFacade = applock::hashPin(pin);
        for (const QString &stored : {byCpp, byRust, byFacade}) {
            QVERIFY2(stored.startsWith(u"pbkdf2-sha512$210000$"_s), qPrintable(stored));
            const auto parsed = crypto::parseSecretHash(stored);
            QVERIFY(parsed);
            QCOMPARE(parsed->salt.size(), 16);
            QCOMPARE(parsed->hash.size(), 32);
            const bridge::Utf8 storedUtf8(stored);
            QVERIFY2(OldCpp::verifyPin(stored, pin), qPrintable(stored));
            QVERIFY2(rsl::verify_pin(storedUtf8.str(), utf8.str()), qPrintable(stored));
            QVERIFY2(applock::verifyPin(stored, pin), qPrintable(stored));
            for (const QString &wrong : wrongPins) {
                const bridge::Utf8 wrongUtf8(wrong);
                QVERIFY(!OldCpp::verifyPin(stored, wrong));
                QVERIFY(!rsl::verify_pin(storedUtf8.str(), wrongUtf8.str()));
                QVERIFY(!applock::verifyPin(stored, wrong));
            }
        }
        QVERIFY(byCpp != byRust); // (random salts)
    }
    // An invalid PIN has no hash; a malformed record matches nothing.
    for (const QString &bad : {u"123"_s, u"abcd"_s, QString(), u"12345678901234567"_s}) {
        const bridge::Utf8 utf8(bad);
        QVERIFY(OldCpp::hashPin(bad).isEmpty());
        QVERIFY(rsl::hash_pin(utf8.str()).empty());
        QVERIFY(applock::hashPin(bad).isEmpty());
    }
    const QStringList malformed = {
            QString(), u"garbage"_s, u"pbkdf2-sha512$210000$"_s, u"pbkdf2-sha512$1$AAAA$BBBB"_s,
            u"pbkdf2-sha256$210000$AAAAAAAAAAAAAAAAAAAAAA==$AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="_s};
    for (const QString &stored : malformed) {
        const bridge::Utf8 storedUtf8(stored);
        const bridge::Utf8 pin(u"2580"_s);
        QVERIFY(!OldCpp::verifyPin(stored, u"2580"_s));
        QVERIFY(!rsl::verify_pin(storedUtf8.str(), pin.str()));
        QVERIFY(!applock::verifyPin(stored, u"2580"_s));
    }
}

QTEST_GUILESS_MAIN(TestAppLockDifferential)
#include "tst_applock_differential.moc"
