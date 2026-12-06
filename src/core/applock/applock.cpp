// The app lock (applock.h): a facade over brulion-applock (Rust, docs/RUST.md; the bridge is
// rust/crates/brulion-bridge/src/applock.rs). LockState owns Rust's state machine; the PIN's
// validity and hash are Rust's too. tst_applock_differential keeps a frozen copy of the C++ this
// replaced and checks both against it.
#include "applock/applock.h"

#include "bridge/qstring.h"
#include "brulion-bridge/applock.rs.h"

#include <utility>

namespace brulion::applock {

namespace {

namespace rsl = rs::applock;

rsl::Policy toRust(const Policy &policy)
{
    return rsl::Policy{policy.enabled, policy.method == Method::Device ? rsl::Method::Device : rsl::Method::Pin,
                       policy.lockOnStart, policy.backgroundMinutes, policy.idleMinutes};
}

Policy toQt(const rsl::Policy &policy)
{
    Policy out;
    out.enabled = policy.enabled;
    out.method = policy.method == rsl::Method::Device ? Method::Device : Method::Pin;
    out.lockOnStart = policy.lock_on_start;
    out.backgroundMinutes = policy.background_minutes;
    out.idleMinutes = policy.idle_minutes;
    return out;
}

} // namespace

qint64 retryDelayMs(int failures)
{
    return qint64(rsl::retry_delay_ms(failures));
}

struct LockState::State {
    State() : state(rsl::lock_state_new()) { }
    State(const State &other) : state(other.state->copy()) { }
    rust::Box<rsl::LockState> state;
};

LockState::LockState() : m_state(std::make_unique<State>()) { }

LockState::LockState(const LockState &other)
    : m_state(std::make_unique<State>(*other.m_state)), m_policy(other.m_policy)
{ }

LockState &LockState::operator=(const LockState &other)
{
    if (this != &other) {
        m_state = std::make_unique<State>(*other.m_state);
        m_policy = other.m_policy;
    }
    return *this;
}

LockState::LockState(LockState &&) noexcept = default;

LockState &LockState::operator=(LockState &&) noexcept = default;

LockState::~LockState() = default;

void LockState::setPolicy(const Policy &policy)
{
    m_state->state->set_policy(toRust(policy));
}

const Policy &LockState::policy() const
{
    m_policy = toQt(m_state->state->policy());
    return m_policy;
}

bool LockState::locked() const
{
    return m_state->state->locked();
}

void LockState::started(qint64 now)
{
    m_state->state->started(now);
}

void LockState::wentToBackground(qint64 now)
{
    m_state->state->went_to_background(now);
}

bool LockState::cameToForeground(qint64 now)
{
    return m_state->state->came_to_foreground(now);
}

void LockState::activity(qint64 now)
{
    m_state->state->activity(now);
}

bool LockState::tick(qint64 now)
{
    return m_state->state->tick(now);
}

qint64 LockState::nextDeadline() const
{
    return qint64(m_state->state->next_deadline());
}

void LockState::lockNow()
{
    m_state->state->lock_now();
}

void LockState::unlocked(qint64 now)
{
    m_state->state->unlocked(now);
}

void LockState::disable()
{
    m_state->state->disable();
}

void LockState::failedAttempt(qint64 wallNow)
{
    m_state->state->failed_attempt(wallNow);
}

bool LockState::attemptAllowed(qint64 wallNow) const
{
    return m_state->state->attempt_allowed(wallNow);
}

qint64 LockState::retryAt() const
{
    return qint64(m_state->state->retry_at());
}

Attempts LockState::attempts() const
{
    const rsl::Attempts attempts = m_state->state->attempts();
    return Attempts{attempts.failures, qint64(attempts.last_failure)};
}

void LockState::restoreAttempts(const Attempts &attempts)
{
    m_state->state->restore_attempts(rsl::Attempts{attempts.failures, attempts.lastFailure});
}

bool isValidPin(QStringView pin)
{
    const bridge::Utf8 utf8(pin);
    return rsl::is_valid_pin(utf8.str());
}

QString hashPin(QStringView pin)
{
    const bridge::Utf8 utf8(pin);
    return bridge::toQString(rsl::hash_pin(utf8.str()));
}

bool verifyPin(QStringView stored, QStringView pin)
{
    const bridge::Utf8 storedUtf8(stored);
    const bridge::Utf8 pinUtf8(pin);
    return rsl::verify_pin(storedUtf8.str(), pinUtf8.str());
}

} // namespace brulion::applock
