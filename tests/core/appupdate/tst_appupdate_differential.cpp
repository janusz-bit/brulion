// Differential test of appupdate (docs/RUST.md R6): the C++ implementation as it was before the module
// moved (OldCpp below, a frozen copy: it stays the oracle) against the Rust one (brulion-appupdate over
// the bridge) and against appupdate/appupdate.h — the facade — on tst_appupdate's rows and generated
// input: version texts (digits of every script, v and V, leading zeros, lengths around the limit of nine
// digits, Polish text, emoji, NUL), GitHub's answers (draft and pre-release flags of every JSON type,
// escaped and nested tags, truncated, malformed and non-object documents, a byte order mark) and the
// check's end (every HTTP status, network error, size limit).
#include "appupdate/appupdate.h"
#include "bridge/qstring.h"
#include "brulion-bridge/appupdate.rs.h"
#include "differential.h"

#include <QJsonDocument>
#include <QJsonObject>
#include <QRandomGenerator>
#include <QRegularExpression>
#include <QTest>
#include <QVersionNumber>

using namespace Qt::StringLiterals;
using namespace brulion;

namespace OldCpp {

QUrl latestReleaseApiUrl()
{
    return QUrl(u"https://api.github.com/repos/janusz-bit/brulion/releases/latest"_s);
}

QUrl releasePageUrl(const QString &version)
{
    return QUrl(u"https://github.com/janusz-bit/brulion/releases/tag/v"_s + version);
}

QString normalizedVersion(const QString &text)
{
    // At most 9 digits: every part fits an int.
    static const QRegularExpression plain(uR"(\Av?(\d{1,9}\.\d{1,9}\.\d{1,9})\z)"_s);
    const QRegularExpressionMatch match = plain.match(text);
    return match.hasMatch() ? QVersionNumber::fromString(match.captured(1)).toString() : QString();
}

bool isNewerVersion(const QString &candidate, const QString &current)
{
    const QString newer = normalizedVersion(candidate);
    const QString base = normalizedVersion(current);
    return !newer.isEmpty() && !base.isEmpty() && QVersionNumber::fromString(newer) > QVersionNumber::fromString(base);
}

QString versionFromRelease(const QByteArray &json)
{
    const QJsonDocument document = QJsonDocument::fromJson(json);
    if (!document.isObject())
        return {};
    const QJsonObject release = document.object();
    if (release.value("draft"_L1).toBool() || release.value("prerelease"_L1).toBool())
        return {};
    return normalizedVersion(release.value("tag_name"_L1).toString());
}

/// UpdateChecker::finish()'s decisions: what the reply means, as the signal and its argument.
QString outcome(bool tooLarge, qint64 maxBytes, int status, bool hasError, const QString &error, const QByteArray &body)
{
    if (tooLarge)
        return u"failed: more than %1 bytes"_s.arg(maxBytes);
    if (status != 0 && status != 200)
        return u"failed: HTTP %1"_s.arg(status);
    if (hasError)
        return u"failed: "_s + error;
    const QString version = versionFromRelease(body);
    return version.isEmpty() ? u"failed: no version in the answer"_s : u"checked: "_s + version;
}

} // namespace OldCpp

namespace {

namespace rsa = brulion::rs::appupdate;

QString carried(const QString &text)
{
    return QString::fromUtf8(bridge::utf8Of(text));
}

QString viaRustNormalized(const QString &text)
{
    const bridge::Utf8 utf8(text);
    return bridge::toQString(rsa::normalized_version(utf8.str()));
}

/// Version texts: tst_appupdate's rows and generated ones.
QList<QString> versionTexts(int count)
{
    QList<QString> out = {u"0.6.3"_s,          u"v0.6.3"_s,    u"v01.02.003"_s,
                          u"v0.7.0-rc.1"_s,    u"1.2"_s,       u"1.2.3.4"_s,
                          QString(),           u"najnowsza"_s, u"V1.2.3"_s,
                          u" 1.2.3"_s,         u"1.2.3\n"_s,   u"1.2.3/../../evil"_s,
                          u"1.2.1234567890"_s, u"١.٢.٣"_s,     u"0.6.4"_s,
                          u"0.10.0"_s,         u"0.9.0"_s,     u"999999999.999999999.999999999"_s,
                          u"1000000000.0.0"_s, u"v"_s,         u"vv1.2.3"_s,
                          u"1..3"_s,           u".1.2"_s,      u"1.2."_s,
                          u"1.2.3 "_s,         u"１.２.３"_s,  u"1.2.3\0"_s,
                          u"0.0.0"_s,          u"00.00.00"_s,  u"000000000.0.0"_s,
                          u"0000000000.0.0"_s};
    out.append(test::differentialTexts(20261206, 80));
    QRandomGenerator random(20261206);
    static const QStringList digits = {u"0"_s,          u"1"_s, u"7"_s, u"9"_s,  u"12"_s,  u"123456789"_s,
                                       u"1234567890"_s, u"٣"_s, u"०"_s, u"０"_s, u"007"_s, u"99"_s};
    static const QStringList dots = {u"."_s, u"."_s, u"."_s, u".."_s, u","_s, u""_s, u"-"_s};
    static const QStringList prefixes = {u""_s, u""_s, u"v"_s, u"V"_s, u" "_s, u"vv"_s, u"ż"_s};
    static const QStringList suffixes = {u""_s, u""_s, u""_s, u" "_s, u"\n"_s, u"-rc.1"_s, u"+b"_s, u"."_s, u".4"_s};
    while (out.size() < count) {
        QString text = prefixes.at(random.bounded(qsizetype(prefixes.size())));
        const int parts = random.bounded(1, 5);
        for (int i = 0; i < parts; ++i) {
            if (i > 0)
                text += dots.at(random.bounded(qsizetype(dots.size())));
            text += digits.at(random.bounded(qsizetype(digits.size())));
        }
        text += suffixes.at(random.bounded(qsizetype(suffixes.size())));
        out.append(text);
    }
    out.resize(count);
    return out;
}

QList<QByteArray> releases(int count)
{
    static const QStringList flags = {u"false"_s,    u"false"_s, u"true"_s, u"null"_s, u"1"_s,  u"0"_s,
                                      u"\"true\""_s, u"[]"_s,    u"{}"_s,   u"\"\""_s, u"1.5"_s};
    static const QStringList tags = {u"\"v1.2.3\""_s,
                                     u"\"1.2.3\""_s,
                                     u"\"v0.36.8\""_s,
                                     u"\"v01.2.3\""_s,
                                     u"\"v1.2.3-rc.1\""_s,
                                     u"\"latest\""_s,
                                     u"\"\""_s,
                                     u"null"_s,
                                     u"1"_s,
                                     u"\"v\\u0031.2.3\""_s,
                                     u"\"v1.2.3\\n\""_s,
                                     u"\"\\u0661.2.3\""_s,
                                     u"[\"v1.2.3\"]"_s,
                                     u"\"v٣.2.3\""_s,
                                     u"\"v1.2.3\\u0000\""_s,
                                     u"{\"a\":1}"_s,
                                     u"\"żółw\""_s,
                                     u"\"v\\ud83d.2.3\""_s,
                                     u"\"v999999999.0.0\""_s,
                                     u"\"v1000000000.0.0\""_s};
    static const QStringList extras = {u""_s,
                                       u", \"name\": \"Brulion 1.2.3\""_s,
                                       u", \"tag_name\": \"v9.9.9\""_s,
                                       u", \"draft\": true"_s,
                                       u", \"assets\": [{\"name\": \"x\", \"size\": 1}]"_s,
                                       u", \"body\": \"Nowości: żółć ✓ 😀\""_s,
                                       u", \"x\": {\"tag_name\": \"v2.0.0\"}"_s,
                                       u", \"prerelease\": 1e0"_s};
    QList<QByteArray> out = {
            "{\"tag_name\": \"v0.6.3\", \"draft\": false, \"prerelease\": false}"_ba,
            "{\"tag_name\": \"v0.6.3\"}"_ba,
            "{\"tag_name\": \"v0.6.3\", \"draft\": true}"_ba,
            "{\"tag_name\": \"v0.6.3\", \"prerelease\": true}"_ba,
            "{\"tag_name\": \"nightly\"}"_ba,
            "{}"_ba,
            "[]"_ba,
            "[{\"tag_name\": \"v1.2.3\"}]"_ba,
            "\"v1.2.3\""_ba,
            "null"_ba,
            "tak"_ba,
            ""_ba,
            "{\"tag_name\": \"v0.6.3\""_ba,
            "\xEF\xBB\xBF{\"tag_name\": \"v1.2.3\"}"_ba,
            "{\"tag_name\": \"v1.2.3\"} x"_ba,
            "{\"tag_name\": \"v1.2.3\"}\n\n"_ba,
            "{\"tag_name\": \"v1.2.3\",}"_ba,
            "{\"tag_name\": \"v1.2.3\", \"tag_name\": \"v3.2.1\"}"_ba,
            QByteArray("{\"tag_name\": \"v1.2.3\"") + QByteArray(1, '\0') + QByteArray("}"),
    };
    QRandomGenerator random(20261207);
    while (out.size() < count) {
        QString json = u"{\"tag_name\": "_s + tags.at(random.bounded(qsizetype(tags.size())));
        if (random.bounded(4) != 0)
            json += u", \"draft\": "_s + flags.at(random.bounded(qsizetype(flags.size())));
        if (random.bounded(4) != 0)
            json += u", \"prerelease\": "_s + flags.at(random.bounded(qsizetype(flags.size())));
        json += extras.at(random.bounded(qsizetype(extras.size())));
        json += u"}"_s;
        QByteArray bytes = json.toUtf8();
        switch (random.bounded(10)) {
        case 0: bytes.truncate(random.bounded(0, int(bytes.size()) + 1)); break;
        case 1: bytes.prepend("\xEF\xBB\xBF"); break;
        case 2: bytes = u"  \n\t"_s.toUtf8() + bytes; break;
        case 3:
            if (!bytes.isEmpty())
                bytes[random.bounded(int(bytes.size()))] = char(random.bounded(256));
            break;
        default: break;
        }
        out.append(bytes);
    }
    out.resize(count);
    return out;
}

} // namespace

class TestAppUpdateDifferential : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void urls();
    void normalized();
    void newer();
    void release();
    void checkerFinishes();
    void checkerRequestAndLimit();
};

void TestAppUpdateDifferential::urls()
{
    QCOMPARE(appupdate::latestReleaseApiUrl(), OldCpp::latestReleaseApiUrl());
    QCOMPARE(bridge::toQString(rsa::latest_release_api_url()), OldCpp::latestReleaseApiUrl().toString());
    for (const QString &version : {u"0.6.3"_s, u"1.2.3"_s, QString(), u"żółw"_s, u"1.2.3/../x"_s}) {
        QCOMPARE(appupdate::releasePageUrl(version), OldCpp::releasePageUrl(version));
        const bridge::Utf8 utf8(version);
        QCOMPARE(QUrl(bridge::toQString(rsa::release_page_url(utf8.str()))), OldCpp::releasePageUrl(version));
    }
}

void TestAppUpdateDifferential::normalized()
{
    const QList<QString> inputs = versionTexts(900);
    const auto show = [](const QString &in) -> QString { return test::shown(in); };
    const auto oracle = [](const QString &in) { return OldCpp::normalizedVersion(carried(in)); };
    QVERIFY(test::agree("C++ / Rust", inputs, oracle, viaRustNormalized, show));
    QVERIFY(test::agree(
            "C++ / normalizedVersion", inputs, oracle,
            [](const QString &in) { return appupdate::normalizedVersion(in); }, show));
}

void TestAppUpdateDifferential::newer()
{
    const QList<QString> texts = versionTexts(160);
    QList<QPair<QString, QString>> pairs;
    for (qsizetype i = 0; i < texts.size(); ++i)
        for (qsizetype j = 0; j < texts.size(); j += 3)
            pairs.append({texts.at(i), texts.at((i * 7 + j) % texts.size())});
    for (const QString &version : {u"0.6.4"_s, u"0.10.0"_s, u"1.0.0"_s, u"0.6.3"_s, u"0.7.0"_s})
        for (const QString &other : {u"0.6.3"_s, u"0.9.0"_s, u"0.99.99"_s, u"v0.6.9"_s})
            pairs.append({version, other});
    const auto show = [](const QPair<QString, QString> &in) -> QString {
        return test::shown(in.first) + u" > "_s + test::shown(in.second);
    };
    const auto oracle = [](const QPair<QString, QString> &in) {
        return OldCpp::isNewerVersion(carried(in.first), carried(in.second));
    };
    QVERIFY(test::agree(
            "C++ / Rust", pairs, oracle,
            [](const QPair<QString, QString> &in) {
                const bridge::Utf8 candidate(in.first);
                const bridge::Utf8 current(in.second);
                return rsa::is_newer_version(candidate.str(), current.str());
            },
            show));
    QVERIFY(test::agree(
            "C++ / isNewerVersion", pairs, oracle,
            [](const QPair<QString, QString> &in) { return appupdate::isNewerVersion(in.first, in.second); }, show));
}

void TestAppUpdateDifferential::release()
{
    const QList<QByteArray> inputs = releases(900);
    const auto show = [](const QByteArray &in) -> QString { return test::shown(in); };
    const auto oracle = [](const QByteArray &in) { return OldCpp::versionFromRelease(in); };
    QVERIFY(test::agree(
            "C++ / Rust", inputs, oracle,
            [](const QByteArray &in) { return bridge::toQString(rsa::version_from_release(bridge::toSlice(in))); },
            show));
    QVERIFY(test::agree(
            "C++ / versionFromRelease", inputs, oracle,
            [](const QByteArray &in) { return appupdate::versionFromRelease(in); }, show));
}

namespace {

struct Reply {
    bool tooLarge;
    qint64 maxBytes;
    int status;
    bool hasError;
    QString error;
    QByteArray body;
};

} // namespace

void TestAppUpdateDifferential::checkerFinishes()
{
    QList<Reply> replies;
    const QList<QByteArray> bodies = releases(60);
    const QStringList errors = {u"Connection refused"_s, u"Host not found: żółw"_s, u"Operation canceled"_s, QString()};
    for (const int status : {0, 200, 201, 204, 301, 304, 403, 404, 429, 500, 503, 65535})
        for (const bool tooLarge : {false, true})
            for (const bool hasError : {false, true})
                for (qsizetype i = 0; i < bodies.size(); i += 7)
                    replies.append({tooLarge, status % 3 == 0 ? 1024 : appupdate::UpdateChecker::MaxBytes, status,
                                    hasError, errors.at((i + status) % errors.size()), bodies.at(i)});
    const auto show = [](const Reply &r) -> QString {
        return QStringLiteral("status %1, error %2 \"%3\", too large %4, max %5, %6")
                                      .arg(r.status)
                                      .arg(r.hasError)
                                      .arg(r.error)
                                      .arg(r.tooLarge)
                                      .arg(r.maxBytes)
                                      .arg(test::shown(r.body));
    };
    QVERIFY(test::agree(
            "C++ / Rust", replies,
            [](const Reply &r) {
                return OldCpp::outcome(r.tooLarge, r.maxBytes, r.status, r.hasError, carried(r.error), r.body);
            },
            [](const Reply &r) -> QString {
                rust::Box<rsa::Checker> checker = rsa::checker_new(rust::Str(""));
                checker->set_max_bytes(quint64(r.maxBytes));
                const bridge::Utf8 error(r.error);
                const rsa::Outcome outcome = checker->finish(quint16(r.status), r.hasError, error.str(),
                                                             bridge::toSlice(r.body), r.tooLarge);
                return (outcome.ok ? u"checked: "_s : u"failed: "_s) + bridge::toQString(outcome.text);
            },
            show));
}

void TestAppUpdateDifferential::checkerRequestAndLimit()
{
    rust::Box<rsa::Checker> checker = rsa::checker_new(rust::Str("http://127.0.0.1:1/latest"));
    QVERIFY(!checker->is_checking());
    const rsa::Check first = checker->check();
    QVERIFY(first.send);
    QCOMPARE(bridge::toQString(first.request.url), u"http://127.0.0.1:1/latest"_s);
    QCOMPARE(quint64(first.request.timeout_ms), quint64(appupdate::UpdateChecker::TimeoutMs));
    QVERIFY(checker->is_checking());
    QVERIFY(!checker->check().send); // (ignored while a check is running)
    QCOMPARE(first.request.headers.size(), std::size_t(3));
    QCOMPARE(bridge::toQString(first.request.headers.at(0).name), u"User-Agent"_s);
    QCOMPARE(bridge::toQString(first.request.headers.at(0).value), u"Brulion"_s);
    checker->set_max_bytes(100);
    QVERIFY(!checker->exceeds_limit(100));
    QVERIFY(checker->exceeds_limit(101));
    const rsa::Outcome done =
            checker->finish(200, false, rust::Str(""), bridge::toSlice("{\"tag_name\":\"v1.2.3\"}"_ba), false);
    QVERIFY(done.ok);
    QCOMPARE(bridge::toQString(done.text), u"1.2.3"_s);
    QVERIFY(!checker->is_checking());
}

QTEST_GUILESS_MAIN(TestAppUpdateDifferential)
#include "tst_appupdate_differential.moc"
