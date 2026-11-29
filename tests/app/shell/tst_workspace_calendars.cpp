// Workspace.calendars (workspacecalendars.h) on a real notebook against an in-memory CalDAV server
// and a feed: a subscription (webcal://) fetched, its events in eventsBetween() with its colour,
// hidden and removed; an account found by discovery and added with its password in an owner-only
// file, its tasks on the calendar's page, its events shown; an event created, one occurrence of a
// series left out or changed alone, the journal's line about an event; errors said in words; the
// changes brulion-cli leaves in the inbox taken at once (shown, sent; a refused one in the log).
#include "workspace.h"

#include "caldav/caldav.h"
#include "dates/format.h"
#include "fakecaldav.h"
#include "reminders/notifications.h"

#include <QDir>
#include <QFile>
#include <QScopeGuard>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>
#include <QTimer>

using namespace Qt::StringLiterals;
using namespace brulion;
using brulion::shell::Workspace;
using brulion::shell::WorkspaceCalendars;
using caldavtest::FakeCalDav;

namespace {

/// A feed server answering from memory.
class Feeds : public sync::HttpTransport {
public:
    QByteArray body;
    int status = 200;
    int asked = 0;
    void send(const sync::HttpRequest &, sync::HttpCallback done) override
    {
        ++asked;
        sync::HttpResponse r;
        r.status = status;
        r.body = body;
        r.headers.insert("etag", "\"f1\"");
        QTimer::singleShot(0, [r, done = std::move(done)] { done(r); });
    }
};

const QByteArray Feed = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Święta\r\nBEGIN:VEVENT\r\nUID:s1\r\n"
                        "DTSTART;VALUE=DATE:20261111\r\nRRULE:FREQ=YEARLY\r\nSUMMARY:Święto Niepodległości\r\n"
                        "BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT15H\r\nEND:VALARM\r\n"
                        "BEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER:-PT16H\r\nEND:VALARM\r\nEND:VEVENT\r\n"
                        "END:VCALENDAR\r\n";

QByteArray vevent(const QString &uid, const QString &lines)
{
    return (u"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:"_s + uid + u"\r\n"_s + lines
            + u"END:VEVENT\r\nEND:VCALENDAR\r\n"_s)
            .toUtf8();
}

QByteArray vtodo(const QString &uid, const QString &lines)
{
    return (u"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTODO\r\nUID:"_s + uid + u"\r\n"_s + lines
            + u"END:VTODO\r\nEND:VCALENDAR\r\n"_s)
            .toUtf8();
}

} // namespace

class TestWorkspaceCalendars : public QObject {
    Q_OBJECT
private Q_SLOTS:
    void init();
    void cleanup();
    void subscription();
    void accountTasksAndEvents();
    void changesFromTheCommandLine();
    void inboxOfTheOpenNotebook();
    void noNotebook();
    void busyInTheEventDialog();
    void answerOneOccurrence();
    void answerWithoutScheduling();
    void invitePeople();
    void discoveryAndAccounts();

private:
    void waitIdle();
    /// An account with the server's "praca" holding `member` as stand.ics (its events shown): the
    /// calendar's id.
    QString addPraca(const QByteArray &member);
    std::unique_ptr<QTemporaryDir> m_dir;
    std::unique_ptr<Workspace> m_ws;
    FakeCalDav m_server;
    Feeds m_feeds;
};

void TestWorkspaceCalendars::init()
{
    if (!QTimeZone("Europe/Warsaw").isValid())
        QSKIP("no time zone database");
    m_dir = std::make_unique<QTemporaryDir>();
    QDir().mkpath(m_dir->filePath(u"notes"_s));
    m_ws = std::make_unique<Workspace>();
    m_ws->setClock([] { return QDateTime(QDate(2026, 11, 20), QTime(10, 0), QTimeZone("Europe/Warsaw")); });
    WorkspaceCalendars *cal = m_ws->calendars();
    cal->setTransports(&m_server, &m_feeds);
    cal->setSecretsFolder(m_dir->filePath(u"secrets"_s));
    cal->setAutomatic(false);
    cal->setOnlineCheck([] { return true; });
    cal->setZone(QTimeZone("Europe/Warsaw"));
    cal->setLanguage(u"pl"_s);
    QVERIFY(m_ws->open(m_dir->filePath(u"notes"_s), m_dir->filePath(u"state"_s)));
    QVERIFY(cal->available());
}

void TestWorkspaceCalendars::cleanup()
{
    m_ws.reset();
    m_dir.reset();
}

void TestWorkspaceCalendars::waitIdle()
{
    WorkspaceCalendars *cal = m_ws->calendars();
    QTRY_VERIFY_WITH_TIMEOUT(!cal->running(), 10'000);
    QTest::qWait(20);
    QTRY_VERIFY_WITH_TIMEOUT(!cal->running(), 10'000);
}

void TestWorkspaceCalendars::subscription()
{
    WorkspaceCalendars *cal = m_ws->calendars();
    m_feeds.body = Feed;
    QSignalSpy errors(cal, &WorkspaceCalendars::errorOccurred);
    QVERIFY(cal->addSubscription(u"ftp://zle"_s, {}, {}).isEmpty());
    QCOMPARE(errors.size(), 1);
    QSignalSpy events(cal, &WorkspaceCalendars::eventsChanged);
    const QString id = cal->addSubscription(u"webcal://example.pl/swieta.ics"_s, {}, {});
    QVERIFY(!id.isEmpty());
    // Before its first fetch: named by its host, said to be waiting.
    QCOMPARE(cal->subscriptions().first().toMap().value(u"name"_s).toString(), u"example.pl"_s);
    QCOMPARE(cal->subscriptions().first().toMap().value(u"statusText"_s).toString(), u"Not fetched yet"_s);
    waitIdle();
    QVERIFY(cal->addSubscription(u"https://example.pl/swieta.ics"_s, {}, {}).isEmpty()); // the same again
    QTRY_VERIFY(!events.isEmpty());
    const QList<planning::ExternalEvent> list = cal->eventsBetween(QDate(2026, 11, 1), QDate(2026, 11, 30));
    QCOMPARE(list.size(), 1);
    QCOMPARE(list.first().title, u"Święto Niepodległości"_s);
    QCOMPARE(list.first().calendarName, u"Święta"_s);
    QVERIFY(list.first().allDay);
    QVERIFY(list.first().readOnly);
    QCOMPARE(list.first().color, WorkspaceCalendars::palette().first());
    const QVariantMap details = cal->eventDetails(list.first().key);
    QCOMPARE(details.value(u"title"_s).toString(), u"Święto Niepodległości"_s);
    QVERIFY(!details.value(u"canEdit"_s).toBool());
    QVERIFY(details.value(u"readOnly"_s).toBool());
    QCOMPARE(details.value(u"rule"_s).toString(), u"every year"_s);
    // Not to be edited or deleted: refused without a word (the dialog offers neither).
    QSignalSpy refused(cal, &WorkspaceCalendars::errorOccurred);
    QVariantMap edit = details;
    edit.insert(u"title"_s, u"Inne święto"_s);
    QVERIFY(!cal->saveEvent(edit));
    QVERIFY(!cal->deleteEvent(list.first().key, false));
    QVERIFY(!cal->deleteEvent(u"nie-klucz"_s, false));
    QVERIFY(refused.isEmpty());
    QCOMPARE(cal->journalLine(list.first().key), u"- Święto Niepodległości (Święta)"_s);
    QCOMPARE(cal->calendars().size(), 1);
    QVERIFY(!cal->calendars().first().toMap().value(u"statusText"_s).toString().isEmpty());
    // Hidden: no events; colour; removed.
    cal->setCalendarVisible(id, false);
    QVERIFY(cal->eventsBetween(QDate(2026, 11, 1), QDate(2026, 11, 30)).isEmpty());
    cal->setCalendarVisible(id, true);
    QVERIFY(cal->updateSubscription(id, {{u"color"_s, u"#123456"_s}}));
    QCOMPARE(cal->eventsBetween(QDate(2026, 11, 1), QDate(2026, 11, 30)).first().color, u"#123456"_s);
    // Its events' VALARMs ring once asked for (someone else's calendar: off at first).
    const QDateTime eve(QDate(2026, 11, 10), QTime(0, 0));
    const QDateTime eveEnd(QDate(2026, 11, 10), QTime(23, 59));
    QVERIFY(cal->eventAlarmsBetween(eve, eveEnd).isEmpty());
    const QVariantMap subRow = cal->subscriptions().first().toMap();
    QVERIFY(!subRow.value(u"alarms"_s).toBool());
    QVERIFY(subRow.value(u"readOnly"_s).toBool());
    QVERIFY(subRow.value(u"events"_s).toBool());
    QVERIFY(!subRow.value(u"tasks"_s).toBool());
    QCOMPARE(subRow.value(u"refreshMinutes"_s).toInt(), 360);
    QVERIFY(cal->updateSubscription(id, {{u"alarms"_s, true}}));
    QVERIFY(cal->subscriptions().first().toMap().value(u"alarms"_s).toBool());
    const QList<ScheduledNotification> ring = cal->eventAlarmsBetween(eve, eveEnd);
    QCOMPARE(ring.size(), 2);
    QCOMPARE(ring.at(0).at, QDateTime(QDate(2026, 11, 10), QTime(8, 0))); // (in time order)
    QVERIFY(ring.at(0).alarm);
    QCOMPARE(ring.at(1).title, u"Święto Niepodległości"_s);
    QCOMPARE(ring.at(1).at, QDateTime(QDate(2026, 11, 10), QTime(9, 0)));
    QVERIFY(!ring.at(1).alarm);
    QCOMPARE(ring.at(1).body, u"Święta · jutro"_s); // (the notebook's language)
    QCOMPARE(ring.at(1).path, u"calendar:2026-11-11"_s);
    QVERIFY(cal->updateSubscription(id, {{u"alarms"_s, false}}));
    QVERIFY(cal->eventAlarmsBetween(eve, eveEnd).isEmpty());
    // Another address: refused when it is none (said), else fetched from there; the same one
    // fetches nothing again.
    QSignalSpy badAddress(cal, &WorkspaceCalendars::errorOccurred);
    QVERIFY(!cal->updateSubscription(id, {{u"url"_s, u"ftp://zle"_s}}));
    QCOMPARE(badAddress.size(), 1);
    QCOMPARE(cal->subscriptions().first().toMap().value(u"url"_s).toString(), u"https://example.pl/swieta.ics"_s);
    const int fetched = m_feeds.asked;
    QVERIFY(cal->updateSubscription(id, {{u"url"_s, u"webcal://example.pl/swieta.ics"_s}}));
    waitIdle();
    QCOMPARE(m_feeds.asked, fetched);
    QVERIFY(cal->updateSubscription(id, {{u"url"_s, u"https://example.pl/inne.ics"_s}}));
    waitIdle();
    QCOMPARE(cal->subscriptions().first().toMap().value(u"url"_s).toString(), u"https://example.pl/inne.ics"_s);
    QTRY_VERIFY(m_feeds.asked > fetched);
    QTRY_COMPARE(cal->eventsBetween(QDate(2026, 11, 1), QDate(2026, 11, 30)).size(), 1);
    QVERIFY(!cal->updateSubscription(u"s-nie-ma"_s, {{u"alarms"_s, true}}));
    // Its name (spaces tidied) and how often (clamped to a quarter of an hour at least).
    QVERIFY(cal->updateSubscription(id, {{u"name"_s, u"  Święta   szkolne "_s}, {u"refreshMinutes"_s, 1}}));
    QCOMPARE(cal->subscriptions().first().toMap().value(u"name"_s).toString(), u"Święta szkolne"_s);
    QCOMPARE(cal->subscriptions().first().toMap().value(u"refreshMinutes"_s).toInt(), 15);
    // A server error: said in words, the copy stays.
    m_feeds.status = 404;
    cal->refresh(id);
    waitIdle();
    const QVariantMap row = cal->subscriptions().first().toMap();
    QCOMPARE(row.value(u"error"_s).toString(), u"not-found"_s);
    QVERIFY(!row.value(u"errorText"_s).toString().isEmpty());
    QCOMPARE(cal->eventsBetween(QDate(2026, 11, 1), QDate(2026, 11, 30)).size(), 1);
    QVERIFY(!cal->log().isEmpty());
    QVERIFY(cal->removeCalendar(id));
    QVERIFY(!cal->hasCalendars());
    QVERIFY(cal->eventsBetween(QDate(2026, 11, 1), QDate(2026, 11, 30)).isEmpty());
}

// Free/busy in the event dialog: the calendar's own busy times and each invitee's, in words,
// in the device's zone; the account's outbox kept from its discovery.
void TestWorkspaceCalendars::busyInTheEventDialog()
{
    WorkspaceCalendars *cal = m_ws->calendars();
    FakeCalDav::Calendar praca;
    praca.name = u"Praca"_s;
    m_server.addCalendar(u"praca"_s, praca);
    QSignalSpy found(cal, &WorkspaceCalendars::discovered);
    cal->discover(m_server.url(u"/"_s), u"jan"_s, m_server.options().password);
    QTRY_COMPARE(found.size(), 1);
    const QString url = found.first().at(2).toList().first().toMap().value(u"url"_s).toString();
    QVERIFY(!cal->addAccount(m_server.url(u"/"_s), u"jan"_s, m_server.options().password, {url}, {}).isEmpty());
    // Asked again without a password: the account's saved one is used.
    cal->discover(m_server.url(u"/"_s), u" jan "_s, QString());
    QTRY_COMPARE(found.size(), 2);
    QVERIFY2(found.last().at(0).toBool(), qPrintable(found.last().at(1).toString()));
    const QString calendarId =
            cal->accounts().first().toMap().value(u"calendars"_s).toList().first().toMap().value(u"id"_s).toString();
    m_server.hook = [](const brulion::sync::HttpRequest &request, const QString &path) -> std::optional<brulion::sync::HttpResponse> {
        brulion::sync::HttpResponse r;
        r.status = 200;
        if (request.method == "REPORT" && request.body.contains("free-busy-query")) {
            r.body = "BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\nFREEBUSY:20261130T080000Z/PT1H30M\r\nEND:VFREEBUSY\r\n"
                     "END:VCALENDAR\r\n";
            return r;
        }
        if (request.method == "POST" && path.contains(u"/outbox/"_s)) {
            r.body = "<C:schedule-response xmlns:D=\"DAV:\" xmlns:C=\"urn:ietf:params:xml:ns:caldav\">"
                     "<C:response><C:recipient><D:href>mailto:ala@example.pl</D:href></C:recipient>"
                     "<C:request-status>2.0</C:request-status><C:calendar-data>BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\n"
                     "FREEBUSY:20261130T120000Z/PT1H\r\nEND:VFREEBUSY\r\nEND:VCALENDAR\r\n</C:calendar-data></C:response>"
                     "<C:response><C:recipient><D:href>mailto:ola@example.pl</D:href></C:recipient>"
                     "<C:request-status>2.0</C:request-status><C:calendar-data>BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\n"
                     "END:VFREEBUSY\r\nEND:VCALENDAR\r\n</C:calendar-data></C:response>"
                     "<C:response><C:recipient><D:href>mailto:nikt@example.pl</D:href></C:recipient>"
                     "<C:request-status>3.7;Invalid calendar user</C:request-status></C:response></C:schedule-response>";
            return r;
        }
        return std::nullopt;
    };
    QSignalSpy checked(cal, &WorkspaceCalendars::busyChecked);
    cal->checkBusy(calendarId, u"ala@example.pl, ola@example.pl; nikt@example.pl"_s, u"2026-11-30"_s, u"08:00"_s,
                   u"2026-11-30"_s, u"18:00"_s, false);
    QTRY_COMPARE(checked.size(), 1);
    const QString text = checked.first().at(0).toString();
    QVERIFY2(text.contains(u"Praca is busy 09:00–10:30."_s), qPrintable(text));
    QVERIFY2(text.contains(u"ala@example.pl: busy 13:00–14:00."_s), qPrintable(text));
    QVERIFY2(text.contains(u"ola@example.pl: free."_s), qPrintable(text));
    QVERIFY2(text.contains(u"nikt@example.pl: unknown (3.7;Invalid calendar user)."_s), qPrintable(text));
    // No one invited, an all-day event: the calendar alone, the whole day.
    cal->checkBusy(calendarId, QString(), u"2026-11-30"_s, QString(), u"2026-11-30"_s, QString(), true);
    QTRY_COMPARE(checked.size(), 2);
    QCOMPARE(checked.last().at(0).toString(), u"Praca is busy 09:00–10:30."_s);
    // An unknown calendar: said.
    cal->checkBusy(u"brak"_s, QString(), u"2026-11-30"_s, u"08:00"_s, u"2026-11-30"_s, u"09:00"_s, false);
    QTRY_COMPARE(checked.size(), 3);
    QVERIFY(!checked.last().at(0).toString().isEmpty());
    // The outbox refuses: the calendar's busy times still, and why the invitees' are missing.
    m_server.hook = [](const brulion::sync::HttpRequest &request, const QString &path) -> std::optional<brulion::sync::HttpResponse> {
        brulion::sync::HttpResponse r;
        r.status = request.method == "POST" && path.contains(u"/outbox/"_s) ? 403 : 200;
        if (r.status == 403)
            return r;
        if (request.method == "REPORT" && request.body.contains("free-busy-query")) {
            r.body = "BEGIN:VCALENDAR\r\nBEGIN:VFREEBUSY\r\nEND:VFREEBUSY\r\nEND:VCALENDAR\r\n";
            return r;
        }
        return std::nullopt;
    };
    cal->checkBusy(calendarId, u"ala@example.pl"_s, u"2026-11-30"_s, u"08:00"_s, u"2026-11-30"_s, u"18:00"_s, false);
    QTRY_COMPARE(checked.size(), 4);
    QVERIFY2(checked.last().at(0).toString().contains(u"The invitees' free/busy could not be asked ("_s),
             qPrintable(checked.last().at(0).toString()));
    m_server.hook = {};
}

// An invitation to a series answered for one occurrence (the dialog's "This event"): the server
// gets that occurrence's override with the account's answer, the series still unanswered.
void TestWorkspaceCalendars::answerOneOccurrence()
{
    WorkspaceCalendars *cal = m_ws->calendars();
    FakeCalDav::Calendar praca;
    praca.name = u"Praca"_s;
    m_server.addCalendar(u"praca"_s, praca);
    m_server.putMember(u"praca"_s, u"seria.ics"_s,
                       vevent(u"seria"_s, u"DTSTART;TZID=Europe/Warsaw:20261123T100000\r\n"
                                          u"DTEND;TZID=Europe/Warsaw:20261123T110000\r\nRRULE:FREQ=WEEKLY;COUNT=3\r\n"
                                          u"SUMMARY:Planowanie\r\nORGANIZER:mailto:lucja@example.pl\r\n"
                                          u"ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\n"_s));
    QSignalSpy found(cal, &WorkspaceCalendars::discovered);
    cal->discover(m_server.url(u"/"_s), u"jan"_s, m_server.options().password);
    QTRY_COMPARE(found.size(), 1);
    const QString url = found.first().at(2).toList().first().toMap().value(u"url"_s).toString();
    QVERIFY(!cal->addAccount(m_server.url(u"/"_s), u"jan"_s, m_server.options().password, {url}, {}).isEmpty());
    waitIdle();
    const QList<planning::ExternalEvent> second = cal->eventsBetween(QDate(2026, 11, 30), QDate(2026, 11, 30));
    QCOMPARE(second.size(), 1);
    QVERIFY(cal->answerEvent(second.first().key, u"declined"_s, true));
    QCOMPARE(cal->eventDetails(second.first().key).value(u"myAnswer"_s).toString(), u"declined"_s);
    QVERIFY(cal->eventDetails(second.first().key).value(u"answerReachesOrganizer"_s).toBool());
    const QList<planning::ExternalEvent> first = cal->eventsBetween(QDate(2026, 11, 23), QDate(2026, 11, 23));
    QCOMPARE(cal->eventDetails(first.first().key).value(u"myAnswer"_s).toString(), u"needs-action"_s);
    waitIdle();
    QTRY_VERIFY(m_server.member(u"praca"_s, u"seria.ics"_s)->data.contains("RECURRENCE-ID"));
    const QByteArray stored = m_server.member(u"praca"_s, u"seria.ics"_s)->data;
    QCOMPARE(stored.count("PARTSTAT=DECLINED"), 1);
    QCOMPARE(stored.count("PARTSTAT=NEEDS-ACTION"), 1);
}

// A server without scheduling (no schedule-outbox-URL, RFC 6638): the answer is still kept on the
// server, but the dialog is told the organizer will not get it.
void TestWorkspaceCalendars::answerWithoutScheduling()
{
    WorkspaceCalendars *cal = m_ws->calendars();
    m_server.options().outbox = false;
    const auto restore = qScopeGuard([this] { m_server.options().outbox = true; });
    FakeCalDav::Calendar praca;
    praca.name = u"Praca"_s;
    m_server.addCalendar(u"praca"_s, praca);
    m_server.putMember(u"praca"_s, u"raz.ics"_s,
                       vevent(u"raz"_s, u"DTSTART;TZID=Europe/Warsaw:20261124T100000\r\n"
                                        u"SUMMARY:Spotkanie\r\nORGANIZER:mailto:lucja@example.pl\r\n"
                                        u"ATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:jan@example.pl\r\n"_s));
    QSignalSpy found(cal, &WorkspaceCalendars::discovered);
    cal->discover(m_server.url(u"/"_s), u"jan"_s, m_server.options().password);
    QTRY_COMPARE(found.size(), 1);
    const QString url = found.first().at(2).toList().first().toMap().value(u"url"_s).toString();
    QVERIFY(!cal->addAccount(m_server.url(u"/"_s), u"jan"_s, m_server.options().password, {url}, {}).isEmpty());
    waitIdle();
    const QList<planning::ExternalEvent> events = cal->eventsBetween(QDate(2026, 11, 24), QDate(2026, 11, 24));
    QCOMPARE(events.size(), 1);
    const QVariantMap details = cal->eventDetails(events.first().key);
    QVERIFY(details.value(u"canAnswer"_s).toBool());
    QVERIFY(details.contains(u"answerReachesOrganizer"_s));
    QVERIFY(!details.value(u"answerReachesOrganizer"_s).toBool());
    QVERIFY(cal->answerEvent(events.first().key, u"accepted"_s));
    waitIdle();
    QTRY_VERIFY(m_server.member(u"praca"_s, u"raz.ics"_s)->data.contains("PARTSTAT=ACCEPTED"));
    // Someone else's event: nobody to invite from here, and saving it (the dialog's switch off)
    // leaves its invitation alone.
    QVERIFY(!details.value(u"canInvite"_s).toBool());
    QVariantMap edited = cal->eventDetails(events.first().key);
    edited.insert(u"title"_s, u"Spotkanie (moje)"_s);
    edited.insert(u"invite"_s, false);
    QVERIFY(cal->saveEvent(edited));
    waitIdle();
    QTRY_VERIFY(m_server.member(u"praca"_s, u"raz.ics"_s)->data.contains("Spotkanie (moje)"));
    QVERIFY(m_server.member(u"praca"_s, u"raz.ics"_s)->data.contains("ORGANIZER"));
}

// People invited from the event dialog ("Invite them"): the account its organizer, the people
// on the server asked for an answer; the dialog shows whom it invites; switched off, nobody is.
void TestWorkspaceCalendars::invitePeople()
{
    WorkspaceCalendars *cal = m_ws->calendars();
    FakeCalDav::Calendar praca;
    praca.name = u"Praca"_s;
    m_server.addCalendar(u"praca"_s, praca);
    QSignalSpy found(cal, &WorkspaceCalendars::discovered);
    cal->discover(m_server.url(u"/"_s), u"jan"_s, m_server.options().password);
    QTRY_COMPARE(found.size(), 1);
    const QString url = found.first().at(2).toList().first().toMap().value(u"url"_s).toString();
    QVERIFY(!cal->addAccount(m_server.url(u"/"_s), u"jan"_s, m_server.options().password, {url}, {}).isEmpty());
    waitIdle();
    const QString calendarId = cal->writableCalendars().first().toMap().value(u"id"_s).toString();
    QVERIFY(cal->canInvite(calendarId));
    QVERIFY(!cal->canInvite(u"brak"_s));
    const QVariantMap values{{u"calendarId"_s, calendarId},  {u"title"_s, u"Przegląd"_s},
                             {u"startDate"_s, u"2026-11-30"_s}, {u"startTime"_s, u"10:00"_s},
                             {u"endDate"_s, u"2026-11-30"_s},   {u"endTime"_s, u"11:00"_s},
                             {u"invite"_s, true},               {u"invitees"_s, u"Ala@example.pl; ola@example.pl"_s}};
    QVERIFY(cal->saveEvent(values));
    const QList<planning::ExternalEvent> monday = cal->eventsBetween(QDate(2026, 11, 30), QDate(2026, 11, 30));
    QCOMPARE(monday.size(), 1);
    QVariantMap details = cal->eventDetails(monday.first().key);
    QCOMPARE(details.value(u"invitees"_s).toString(), u"ala@example.pl, ola@example.pl"_s);
    QVERIFY(details.value(u"canInvite"_s).toBool());
    QCOMPARE(details.value(u"organizer"_s).toString(), u"jan.kowalski@example.pl"_s);
    waitIdle();
    const auto stored = [this] {
        for (const QString &name : m_server.memberNames(u"praca"_s))
            return m_server.member(u"praca"_s, name)->data;
        return QByteArray();
    };
    QTRY_VERIFY(stored().contains("ATTENDEE"));
    QVERIFY(stored().contains("ORGANIZER:mailto:jan.kowalski@example.pl"));
    QCOMPARE(stored().count("ATTENDEE"), 2);
    // Switched off: nobody invited any more.
    QVariantMap off = details;
    off.insert(u"invite"_s, false);
    QVERIFY(cal->saveEvent(off));
    waitIdle();
    QTRY_VERIFY(!stored().contains("ATTENDEE"));
    QVERIFY(!stored().contains("ORGANIZER"));
    QCOMPARE(cal->eventDetails(monday.first().key).value(u"invitees"_s).toString(), QString());
}

void TestWorkspaceCalendars::accountTasksAndEvents()
{
    WorkspaceCalendars *cal = m_ws->calendars();
    FakeCalDav::Calendar praca;
    praca.name = u"Praca"_s;
    praca.color = u"#e53935"_s;
    m_server.addCalendar(u"praca"_s, praca);
    FakeCalDav::Calendar zakupy;
    zakupy.name = u"Zakupy"_s;
    zakupy.components = {u"VTODO"_s};
    m_server.addCalendar(u"zakupy"_s, zakupy);
    m_server.putMember(u"praca"_s, u"standup.ics"_s,
                       vevent(u"standup"_s, u"DTSTART;TZID=Europe/Warsaw:20261116T093000\r\n"
                                            u"DTEND;TZID=Europe/Warsaw:20261116T094500\r\nRRULE:FREQ=DAILY;COUNT=10\r\n"
                                            u"SUMMARY:Stand-up\r\n"_s));
    m_server.putMember(u"praca"_s, u"zaproszenie.ics"_s,
                       vevent(u"zaproszenie"_s, u"DTSTART;TZID=Europe/Warsaw:20261126T150000\r\n"
                                                u"DTEND;TZID=Europe/Warsaw:20261126T160000\r\nSUMMARY:Planowanie\r\n"
                                                u"ORGANIZER;CN=Łucja Żółć:mailto:lucja@example.pl\r\n"
                                                u"ATTENDEE;CN=Łucja Żółć;PARTSTAT=ACCEPTED;ROLE=CHAIR:mailto:lucja@example.pl\r\n"
                                                u"ATTENDEE;CN=Jan;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:jan@example.pl\r\n"
                                                u"ATTENDEE;PARTSTAT=DECLINED:mailto:ola@example.pl\r\n"_s));
    m_server.putMember(u"zakupy"_s, u"mleko.ics"_s, vtodo(u"mleko"_s, u"SUMMARY:Mleko\r\nDUE;VALUE=DATE:20261121\r\n"_s));
    // Discovery with a wrong password: said in words.
    QSignalSpy found(cal, &WorkspaceCalendars::discovered);
    cal->discover(m_server.url(u"/"_s), u"jan"_s, u"złe"_s);
    QTRY_COMPARE(found.size(), 1);
    QVERIFY(!found.first().at(0).toBool());
    QVERIFY(!found.first().at(1).toString().isEmpty());
    cal->discover(m_server.url(u"/"_s), u"jan"_s, m_server.options().password);
    QTRY_COMPARE(found.size(), 2);
    QVERIFY(found.last().at(0).toBool());
    const QVariantList calendars = found.last().at(2).toList();
    QCOMPARE(calendars.size(), 2);
    QCOMPARE(cal->defaultChoice(calendars, false).size(), 1); // Praca: events
    QCOMPARE(cal->defaultChoice(calendars, true).size(), 1);  // Zakupy: tasks only
    const QString pracaUrl = calendars.at(0).toMap().value(u"url"_s).toString();
    const QString zakupyUrl = calendars.at(1).toMap().value(u"url"_s).toString();
    QCOMPARE(calendars.at(1).toMap().value(u"taskPage"_s).toString(), u"Kalendarze/Zakupy.md"_s);
    const QString account = cal->addAccount(m_server.url(u"/"_s), u"jan"_s, m_server.options().password, {pracaUrl},
                                            {zakupyUrl});
    QVERIFY(!account.isEmpty());
    // How invitations name the account: kept from the discovery (an answer finds its attendee).
    {
        QFile settingsFile(m_dir->filePath(u"state/calendars/calendars.json"_s));
        QVERIFY(settingsFile.open(QIODevice::ReadOnly));
        QVERIFY(settingsFile.readAll().contains("jan.kowalski@example.pl"));
    }
    QCOMPARE(cal->accounts().first().toMap().value(u"calendars"_s).toList().first().toMap().value(u"statusText"_s).toString(),
             u"Not synced yet"_s);
    // The password: owner-only, not in the settings.
    const QString secret = m_dir->filePath(u"secrets/caldav-"_s + account);
    QVERIFY(QFile::exists(secret));
#ifndef Q_OS_WIN // (NTFS rights, which QFile's permission bits do not show)
    QCOMPARE(QFile::permissions(secret) & (QFile::ReadGroup | QFile::ReadOther), QFile::Permissions());
#endif
    QVERIFY(!QFile(m_dir->filePath(u"state/calendars/calendars.json"_s)).readAll().contains("hasło"));
    waitIdle();
    QTRY_VERIFY(QFile::exists(m_dir->filePath(u"notes/Kalendarze/Zakupy.md"_s)));
    QVERIFY(m_ws->read(u"Kalendarze/Zakupy.md"_s).startsWith(u"- [ ] Mleko 📅 2026-11-21 ^c"_s));
    QCOMPARE(cal->accounts().size(), 1);
    QVERIFY(cal->accounts().first().toMap().value(u"hasPassword"_s).toBool());
    QCOMPARE(cal->writableCalendars().size(), 1);
    // The calendars' rows: what each holds and counts, the account's interval.
    QVariantMap pracaRow;
    QVariantMap zakupyRow;
    for (const QVariant &v : cal->accounts().first().toMap().value(u"calendars"_s).toList()) {
        const QVariantMap m = v.toMap();
        (m.value(u"name"_s).toString() == u"Praca"_s ? pracaRow : zakupyRow) = m;
    }
    QCOMPARE(pracaRow.value(u"kind"_s).toString(), u"caldav"_s);
    QVERIFY(pracaRow.value(u"holdsEvents"_s).toBool());
    QVERIFY(pracaRow.value(u"holdsTasks"_s).toBool()); // (it names no components: it holds both)
    QCOMPARE(pracaRow.value(u"eventCount"_s).toInt(), 2); // (the stand-up, the invitation)
    QCOMPARE(pracaRow.value(u"taskCount"_s).toInt(), 0);
    QCOMPARE(pracaRow.value(u"outbox"_s).toInt(), 0);
    QVERIFY(!pracaRow.value(u"cors"_s).toBool());
    QCOMPARE(pracaRow.value(u"refreshMinutes"_s).toInt(), cal->accounts().first().toMap().value(u"intervalMinutes"_s).toInt());
    QCOMPARE(pracaRow.value(u"statusText"_s).toString().isEmpty(), false);
    QVERIFY(!zakupyRow.value(u"holdsEvents"_s).toBool());
    QVERIFY(zakupyRow.value(u"holdsTasks"_s).toBool());
    QCOMPARE(zakupyRow.value(u"eventCount"_s).toInt(), 0);
    QCOMPARE(zakupyRow.value(u"taskCount"_s).toInt(), 1);
    // An invitation: who organizes it and who is invited, with their answers; the account answers
    // it (its attendee found by the account's addresses), shown at once and sent to the server.
    const QList<planning::ExternalEvent> thursday = cal->eventsBetween(QDate(2026, 11, 26), QDate(2026, 11, 26));
    const auto invitation = std::ranges::find(thursday, u"Planowanie"_s, &planning::ExternalEvent::title);
    QVERIFY(invitation != thursday.end());
    QVariantMap invited = cal->eventDetails(invitation->key);
    QCOMPARE(invited.value(u"organizer"_s).toString(), u"Łucja Żółć"_s);
    const QVariantList people = invited.value(u"attendees"_s).toList();
    QCOMPARE(people.size(), 3);
    QCOMPARE(people.at(0).toMap().value(u"name"_s).toString(), u"Łucja Żółć"_s);
    QCOMPARE(people.at(0).toMap().value(u"answer"_s).toString(), u"accepted"_s);
    QVERIFY(!people.at(0).toMap().value(u"me"_s).toBool());
    QVERIFY(people.at(1).toMap().value(u"me"_s).toBool());
    QCOMPARE(people.at(2).toMap().value(u"name"_s).toString(), u"ola@example.pl"_s); // (no CN: the address)
    QCOMPARE(people.at(2).toMap().value(u"answer"_s).toString(), u"declined"_s);
    QVERIFY(invited.value(u"canAnswer"_s).toBool());
    QCOMPARE(invited.value(u"myAnswer"_s).toString(), u"needs-action"_s);
    QVERIFY(!cal->answerEvent(invitation->key, u"może"_s));
    QVERIFY(cal->answerEvent(invitation->key, u"accepted"_s));
    QCOMPARE(cal->eventDetails(invitation->key).value(u"myAnswer"_s).toString(), u"accepted"_s);
    waitIdle();
    QTRY_VERIFY(m_server.member(u"praca"_s, u"zaproszenie.ics"_s)->data.contains("PARTSTAT=ACCEPTED:mailto:jan@example.pl"));
    // An event without an invitation: nothing to answer.
    const QVariantMap standupDetails = cal->eventDetails(cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 16)).first().key);
    QVERIFY(!standupDetails.value(u"canAnswer"_s).toBool());
    QVERIFY(standupDetails.value(u"attendees"_s).toList().isEmpty());
    QVERIFY(!cal->answerEvent(cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 16)).first().key, u"accepted"_s));
    // The stand-up's occurrences, in its calendar's colour.
    QList<planning::ExternalEvent> week = cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 22));
    QCOMPARE(week.size(), 7);
    QCOMPARE(week.first().color, u"#e53935"_s);
    QCOMPARE(week.first().start, QTime(9, 30));
    QCOMPARE(week.first().end, QTime(9, 45));
    QVERIFY(week.first().recurring);
    QVERIFY(!week.first().readOnly);
    // One occurrence left out: the series gets an EXDATE on the server.
    QVERIFY(cal->deleteEvent(week.at(2).key, true));
    QCOMPARE(cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 22)).size(), 6);
    waitIdle();
    QTRY_VERIFY(m_server.member(u"praca"_s, u"standup.ics"_s)->data.contains("EXDATE;TZID=Europe/Warsaw:20261118T093000"));
    // A new event: shown at once, on the server after the run.
    const QString calendarId = cal->writableCalendars().first().toMap().value(u"id"_s).toString();
    QVERIFY(cal->saveEvent({{u"calendarId"_s, calendarId},
                            {u"title"_s, u"Obiad z Zosią"_s},
                            {u"location"_s, u"Kraków"_s},
                            {u"startDate"_s, u"2026-11-21"_s},
                            {u"startTime"_s, u"13:00"_s},
                            {u"endDate"_s, u"2026-11-21"_s},
                            {u"endTime"_s, u"14:30"_s},
                            {u"reminderMinutes"_s, 15}}));
    QList<planning::ExternalEvent> saturday = cal->eventsBetween(QDate(2026, 11, 21), QDate(2026, 11, 21));
    QCOMPARE(saturday.size(), 2);
    // Its reminder rings (the reminder scheduler's extra source) — and not once the calendar's
    // alarms are off.
    const QDateTime dayStart(QDate(2026, 11, 21), QTime(0, 0));
    const QDateTime dayEnd(QDate(2026, 11, 21), QTime(23, 59));
    QList<ScheduledNotification> ring = cal->eventAlarmsBetween(dayStart, dayEnd);
    QCOMPARE(ring.size(), 1);
    QCOMPARE(ring.first().title, u"Obiad z Zosią"_s);
    QCOMPARE(ring.first().at, QDateTime(QDate(2026, 11, 21), QTime(12, 45)));
    QVERIFY(ring.first().body.startsWith(u"Praca"_s));
    QVERIFY(ring.first().body.endsWith(u"Kraków"_s));
    QCOMPARE(ring.first().path, u"calendar:2026-11-21"_s);
    QVERIFY(cal->eventAlarmsBetween(dayStart, QDateTime(QDate(2026, 11, 21), QTime(12, 44))).isEmpty());
    const QDateTime ringAt(QDate(2026, 11, 21), QTime(12, 45));
    QCOMPARE(cal->eventAlarmsBetween(ringAt, ringAt).size(), 1); // (both ends included)
    QVERIFY(cal->eventAlarmsBetween(dayEnd, dayStart).isEmpty());
    const QVariantMap row = cal->calendars().first().toMap();
    QVERIFY(row.value(u"alarms"_s).toBool());
    QSignalSpy alarmSignals(cal, &WorkspaceCalendars::eventsChanged);
    QVERIFY(cal->updateCalendar(calendarId, {{u"alarms"_s, false}}));
    QTRY_VERIFY(!alarmSignals.isEmpty());
    QVERIFY(cal->eventAlarmsBetween(dayStart, dayEnd).isEmpty());
    QVERIFY(!cal->calendars().first().toMap().value(u"alarms"_s).toBool());
    QVERIFY(cal->updateCalendar(calendarId, {{u"alarms"_s, true}}));
    QCOMPARE(cal->eventAlarmsBetween(dayStart, dayEnd).size(), 1);
    waitIdle();
    bool onServer = false;
    for (const QString &name : m_server.memberNames(u"praca"_s)) {
        const QByteArray data = m_server.member(u"praca"_s, name)->data;
        if (data.contains("SUMMARY:Obiad z Zosią")) {
            onServer = true;
            QVERIFY(data.contains("DTSTART;TZID=Europe/Warsaw:20261121T130000"));
            QVERIFY(data.contains("TRIGGER:-PT15M"));
            QVERIFY(data.contains("LOCATION:Kraków"));
        }
    }
    QVERIFY(onServer);
    // Its details, edited for all: the server's copy changes.
    saturday = cal->eventsBetween(QDate(2026, 11, 21), QDate(2026, 11, 21));
    QString key;
    for (const planning::ExternalEvent &e : saturday) {
        if (e.title == u"Obiad z Zosią")
            key = e.key;
    }
    const QVariantMap details = cal->eventDetails(key);
    QCOMPARE(details.value(u"startTime"_s).toString(), u"13:00"_s);
    QCOMPARE(details.value(u"reminderMinutes"_s).toInt(), 15);
    QVERIFY(details.value(u"canEdit"_s).toBool());
    QCOMPARE(cal->journalLine(key), u"- 13:00–14:30 Obiad z Zosią (Praca)\n  location:: Kraków"_s);
    QVariantMap edit = details;
    edit.insert(u"title"_s, u"Obiad z Zosią i Kubą"_s);
    QVERIFY(cal->saveEvent(edit));
    waitIdle();
    bool changed = false;
    for (const QString &name : m_server.memberNames(u"praca"_s))
        changed = changed || m_server.member(u"praca"_s, name)->data.contains("SUMMARY:Obiad z Zosią i Kubą");
    QVERIFY(changed);
    // An event needs a title.
    QSignalSpy errors(cal, &WorkspaceCalendars::errorOccurred);
    QVERIFY(!cal->saveEvent({{u"calendarId"_s, calendarId}, {u"startDate"_s, u"2026-11-21"_s}}));
    QCOMPARE(errors.size(), 1);
    // The account goes with its password.
    QVERIFY(cal->removeAccount(account));
    QVERIFY(!QFile::exists(secret));
    QVERIFY(cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 22)).isEmpty());
    // The notes stay.
    QVERIFY(m_ws->read(u"Kalendarze/Zakupy.md"_s).contains(u"Mleko"_s));
}

QString TestWorkspaceCalendars::addPraca(const QByteArray &member)
{
    WorkspaceCalendars *cal = m_ws->calendars();
    FakeCalDav::Calendar praca;
    praca.name = u"Praca"_s;
    m_server.addCalendar(u"praca"_s, praca);
    m_server.putMember(u"praca"_s, u"stand.ics"_s, member);
    QSignalSpy found(cal, &WorkspaceCalendars::discovered);
    cal->discover(m_server.url(u"/"_s), u"jan"_s, m_server.options().password);
    [&found] { QTRY_COMPARE(found.size(), 1); }();
    const QString url = found.last().at(2).toList().value(0).toMap().value(u"url"_s).toString();
    const QString account = cal->addAccount(m_server.url(u"/"_s), u"jan"_s, m_server.options().password, {url}, {});
    waitIdle();
    return cal->writableCalendars().value(0).toMap().value(u"id"_s).toString();
}

void TestWorkspaceCalendars::changesFromTheCommandLine()
{
    WorkspaceCalendars *cal = m_ws->calendars();
    const QString calendarId = addPraca(vevent(u"stand"_s, u"DTSTART;TZID=Europe/Warsaw:20261116T093000\r\n"
                                                           u"DTEND;TZID=Europe/Warsaw:20261116T094500\r\n"
                                                           u"RRULE:FREQ=DAILY;COUNT=10\r\nSUMMARY:Stand-up\r\n"_s));
    QVERIFY(!calendarId.isEmpty());
    // The dialog: one occurrence changed alone — an exception of its own, the others as they were.
    QList<planning::ExternalEvent> week = cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 22));
    QCOMPARE(week.size(), 7);
    QVariantMap edit = cal->eventDetails(week.at(1).key);
    QCOMPARE(edit.value(u"startTime"_s).toString(), u"09:30"_s);
    edit.insert(u"startTime"_s, u"11:00"_s);
    edit.insert(u"endTime"_s, u"11:30"_s);
    edit.insert(u"title"_s, u"Stand-up — później"_s);
    edit.insert(u"scope"_s, u"this"_s);
    QVERIFY(cal->saveEvent(edit));
    week = cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 18));
    QCOMPARE(week.size(), 3);
    QCOMPARE(week.at(1).title, u"Stand-up — później"_s);
    QCOMPARE(week.at(1).start, QTime(11, 0));
    QCOMPARE(week.at(2).start, QTime(9, 30));
    waitIdle();
    QVERIFY(m_server.member(u"praca"_s, u"stand.ics"_s)
                    ->data.contains("RECURRENCE-ID;TZID=Europe/Warsaw:20261117T093000"));
    // All of them renamed from the fourth: the series still starts on the 16th; a repeat chosen
    // for one occurrence alone is no change of it.
    week = cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 22));
    QVariantMap all = cal->eventDetails(week.at(3).key);
    all.insert(u"title"_s, u"Poranny stand-up"_s);
    all.insert(u"scope"_s, u"all"_s);
    QVERIFY(cal->saveEvent(all));
    week = cal->eventsBetween(QDate(2026, 11, 16), QDate(2026, 11, 22));
    QCOMPARE(week.first().date, QDate(2026, 11, 16));
    QCOMPARE(week.first().title, u"Poranny stand-up"_s);
    QVariantMap one = cal->eventDetails(week.at(4).key);
    one.insert(u"rule"_s, u"every day"_s);
    one.insert(u"location"_s, u"Sala Żółta"_s);
    one.insert(u"scope"_s, u"this"_s);
    QVERIFY(cal->saveEvent(one));
    QCOMPARE(cal->eventDetails(cal->eventsBetween(QDate(2026, 11, 20), QDate(2026, 11, 20)).first().key)
                     .value(u"location"_s)
                     .toString(),
             u"Sala Żółta"_s);
    // A new weekly event without a reminder; an edit to no title is said in words.
    QVERIFY(cal->saveEvent({{u"calendarId"_s, calendarId},
                            {u"title"_s, u"Basen"_s},
                            {u"startDate"_s, u"2026-11-22"_s},
                            {u"startTime"_s, u"07:00"_s},
                            {u"endDate"_s, u"2026-11-22"_s},
                            {u"endTime"_s, u"08:00"_s},
                            {u"rule"_s, u"every week"_s}}));
    QString basen;
    for (const planning::ExternalEvent &e : cal->eventsBetween(QDate(2026, 11, 22), QDate(2026, 11, 22))) {
        if (e.title == u"Basen")
            basen = e.key;
    }
    QVariantMap swim = cal->eventDetails(basen);
    QCOMPARE(swim.value(u"rule"_s).toString(), u"every week"_s);
    QCOMPARE(swim.value(u"reminderMinutes"_s).toInt(), -1);
    QSignalSpy said(cal, &WorkspaceCalendars::errorOccurred);
    swim.insert(u"title"_s, u"  "_s);
    QVERIFY(!cal->saveEvent(swim));
    QCOMPARE(said.size(), 1);
    // Several days: when it is says both ends.
    m_server.putMember(
            u"praca"_s, u"urlop.ics"_s,
            vevent(u"urlop"_s, u"DTSTART;VALUE=DATE:20261123\r\nDTEND;VALUE=DATE:20261126\r\nSUMMARY:Urlop\r\n"_s));
    m_server.putMember(u"praca"_s, u"noc.ics"_s,
                       vevent(u"noc"_s, u"DTSTART;TZID=Europe/Warsaw:20261127T220000\r\n"
                                        u"DTEND;TZID=Europe/Warsaw:20261128T020000\r\nSUMMARY:Nocny dyżur\r\n"_s));
    cal->refresh(calendarId);
    waitIdle();
    QString urlop;
    QString noc;
    for (const planning::ExternalEvent &e : cal->eventsBetween(QDate(2026, 11, 23), QDate(2026, 11, 27))) {
        if (e.title == u"Urlop")
            urlop = e.key;
        if (e.title == u"Nocny dyżur")
            noc = e.key;
    }
    const auto day = [](int d) { return dates::formatDateShort(QDate(2026, 11, d), dates::UiLocale::Polish, 2026); };
    QCOMPARE(cal->eventDetails(urlop).value(u"whenText"_s).toString(), day(23) + u" – "_s + day(25));
    QCOMPARE(cal->eventDetails(noc).value(u"whenText"_s).toString(), day(27) + u", 22:00–"_s + day(28) + u" 02:00"_s);
    // brulion-cli left a meeting and a change that cannot be made: the app takes them at once,
    // shows the meeting, sends it, and says in the log what was refused.
    caldav::EventIntent create;
    create.kind = caldav::EventIntent::Kind::Create;
    create.calendarId = calendarId;
    create.uid = caldav::newEventUid();
    create.at = QDateTime(QDate(2026, 11, 20), QTime(9, 0), QTimeZone::UTC);
    create.id = caldav::newIntentId(create.at);
    create.patch.title = u"Obiad z Zosią"_s;
    create.patch.times.start = caldav::EventMoment(DateSpec{QDate(2026, 11, 21), QTime(13, 0)});
    caldav::EventIntent missing = create;
    missing.kind = caldav::EventIntent::Kind::Change;
    missing.uid = u"brak"_s;
    missing.id = caldav::newIntentId(create.at.addSecs(1));
    const QString folder = m_dir->filePath(u"state/calendars"_s);
    QSignalSpy logged(cal, &WorkspaceCalendars::logChanged);
    QVERIFY(caldav::postIntent(folder, create));
    QVERIFY(caldav::postIntent(folder, missing));
    QTRY_COMPARE(cal->eventsBetween(QDate(2026, 11, 21), QDate(2026, 11, 21)).size(), 2);
    QTRY_VERIFY(caldav::pendingIntents(folder).isEmpty());
    QTRY_VERIFY(!logged.isEmpty());
    QVariantMap refused;
    for (const QVariant &row : cal->log()) {
        if (row.toMap().value(u"kind"_s) == u"error"_s)
            refused = row.toMap();
    }
    QVERIFY(!refused.isEmpty());
    QCOMPARE(refused.value(u"name"_s).toString(), u"Praca"_s);
    QVERIFY(!refused.value(u"text"_s).toString().contains(u"cli-change"_s)); // said in words
    QVERIFY(refused.value(u"detail"_s).toString().contains(u"brak"_s));
    waitIdle();
    QVERIFY(m_server.member(u"praca"_s, create.uid + u".ics"_s));
    QVERIFY(m_server.member(u"praca"_s, create.uid + u".ics"_s)->data.contains("SUMMARY:Obiad z Zosią"));
}

void TestWorkspaceCalendars::inboxOfTheOpenNotebook()
{
    // Two notebooks with calendars, one after the other: the inbox watched is the open one's.
    WorkspaceCalendars *cal = m_ws->calendars();
    addPraca(vevent(u"stand"_s, u"DTSTART;TZID=Europe/Warsaw:20261116T093000\r\nSUMMARY:Stand-up\r\n"_s));
    const QString first = cal->writableCalendars().value(0).toMap().value(u"id"_s).toString();
    QDir().mkpath(m_dir->filePath(u"drugi"_s));
    QVERIFY(m_ws->open(m_dir->filePath(u"drugi"_s), m_dir->filePath(u"state-drugi"_s)));
    QSignalSpy found(cal, &WorkspaceCalendars::discovered);
    cal->discover(m_server.url(u"/"_s), u"jan"_s, m_server.options().password);
    QTRY_COMPARE(found.size(), 1);
    const QString url = found.last().at(2).toList().value(0).toMap().value(u"url"_s).toString();
    QVERIFY(!cal->addAccount(m_server.url(u"/"_s), u"jan"_s, m_server.options().password, {url}, {}).isEmpty());
    waitIdle();
    QVERIFY(m_ws->open(m_dir->filePath(u"notes"_s), m_dir->filePath(u"state"_s)));
    waitIdle();
    caldav::EventIntent create;
    create.kind = caldav::EventIntent::Kind::Create;
    create.calendarId = first;
    create.uid = caldav::newEventUid();
    create.at = QDateTime(QDate(2026, 11, 20), QTime(9, 0), QTimeZone::UTC);
    create.id = caldav::newIntentId(create.at);
    create.patch.title = u"Znowu w pierwszym"_s;
    create.patch.times.start = caldav::EventMoment(DateSpec{QDate(2026, 11, 24), QTime(8, 0)});
    const QString folder = m_dir->filePath(u"state/calendars"_s);
    QVERIFY(caldav::postIntent(folder, create));
    QTRY_VERIFY(caldav::pendingIntents(folder).isEmpty());
    const QList<planning::ExternalEvent> day = cal->eventsBetween(QDate(2026, 11, 24), QDate(2026, 11, 24));
    QCOMPARE(day.size(), 1);
    QCOMPARE(day.first().title, u"Znowu w pierwszym"_s);
}

void TestWorkspaceCalendars::noNotebook()
{
    WorkspaceCalendars alone;
    QVERIFY(!alone.saveEvent({{u"title"_s, u"Nigdzie"_s}, {u"startDate"_s, u"2026-11-21"_s}}));
    QVERIFY(!alone.deleteEvent(u"a\x1f"
                               u"b\x1f"_s,
                               false));
    QVERIFY(alone.eventDetails(u"a\x1f"
                               u"b\x1f"_s)
                    .isEmpty());
}

QTEST_MAIN(TestWorkspaceCalendars)
#include "tst_workspace_calendars.moc"

// Discovery: each calendar without its own colour gets one of the palette not in use yet (all of
// them used: the palette again); a server without calendars refused. Adding the account twice keeps
// one account and its calendars once; another server with the same user is another account.
void TestWorkspaceCalendars::discoveryAndAccounts()
{
    FakeCalDav server;
    WorkspaceCalendars *cal = m_ws->calendars();
    cal->setTransports(&server, &m_feeds);
    QSignalSpy found(cal, &WorkspaceCalendars::discovered);
    cal->discover(server.url(u"/"_s), u"jan"_s, server.options().password);
    QTRY_COMPARE(found.size(), 1);
    QVERIFY(!found.last().at(0).toBool());
    QVERIFY(!found.last().at(1).toString().isEmpty());

    // Two calendars without a colour, the palette's third used: its first two, one each.
    const QStringList palette = WorkspaceCalendars::palette();
    QVERIFY(!cal->addSubscription(u"https://example.pl/swieta.ics"_s, u"Święta"_s, palette.at(2)).isEmpty());
    const auto named = [](const QString &name) {
        FakeCalDav::Calendar c;
        c.name = name;
        return c;
    };
    server.addCalendar(u"jeden"_s, named(u"Jeden"_s));
    server.addCalendar(u"dwa"_s, named(u"Dwa"_s));
    const auto colorsFound = [&] {
        cal->discover(server.url(u"/"_s), u"jan"_s, server.options().password);
        const int before = int(found.size());
        [&] { QTRY_COMPARE(found.size(), before + 1); }();
        QStringList colors;
        for (const QVariant &v : found.last().at(2).toList())
            colors << v.toMap().value(u"color"_s).toString();
        std::ranges::sort(colors);
        return colors;
    };
    QStringList expected{palette.at(0), palette.at(1)};
    std::ranges::sort(expected);
    QCOMPARE(colorsFound(), expected);
    // A calendar with its own colour (the palette's first) and one without a name: neither colour
    // given twice, whichever comes first; the nameless one named by its address.
    FakeCalDav::Calendar own = named(u"Własny"_s);
    own.color = palette.at(0);
    server.addCalendar(u"wlasny"_s, own);
    server.addCalendar(u"bez-nazwy"_s, named(QString()));
    expected = {palette.at(0), palette.at(1), palette.at(3), palette.at(4)};
    std::ranges::sort(expected);
    QCOMPARE(colorsFound(), expected);
    QStringList names;
    for (const QVariant &v : found.last().at(2).toList())
        names << v.toMap().value(u"name"_s).toString();
    QVERIFY2(names.contains(u"bez-nazwy"_s), qPrintable(names.join(u", "_s)));
    server.removeCalendar(u"wlasny"_s);
    server.removeCalendar(u"bez-nazwy"_s);
    // More calendars than colours: every unused one, then the palette again from its start.
    for (int i = 0; i < palette.size() - 1; ++i)
        server.addCalendar(u"k%1"_s.arg(i), named(u"K%1"_s.arg(i)));
    expected = palette;
    expected.removeAt(2);
    expected << palette.at(0) << palette.at(1);
    std::ranges::sort(expected);
    QCOMPARE(colorsFound(), expected);
    QVERIFY(found.last().at(0).toBool());
    QStringList urls;
    for (const QVariant &v : found.last().at(2).toList())
        urls << v.toMap().value(u"url"_s).toString();

    const QString first = cal->addAccount(server.url(u"/"_s), u"jan"_s, server.options().password, urls.mid(0, 2), {});
    QVERIFY(!first.isEmpty());
    QCOMPARE(cal->addAccount(server.url(u"/"_s), u"jan"_s, QString(), urls.mid(1, 2), {}), first);
    QCOMPARE(cal->accounts().size(), 1);
    QCOMPARE(cal->accounts().first().toMap().value(u"calendars"_s).toList().size(), 3);
    const QString other = server.url(u"/"_s) + u"?inny"_s;
    const QString second = cal->addAccount(other, u"jan"_s, server.options().password, {}, {});
    QVERIFY(!second.isEmpty() && second != first);
    QCOMPARE(cal->accounts().size(), 2);
    cal->setTransports(&m_server, &m_feeds);
}
