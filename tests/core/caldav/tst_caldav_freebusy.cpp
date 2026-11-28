#include "caldav/freebusy.h"

#include <QTest>

using namespace Qt::StringLiterals;
using namespace brulion::caldav;

namespace {

QDateTime utc(int y, int mo, int d, int h, int mi = 0)
{
    return QDateTime(QDate(y, mo, d), QTime(h, mi), QTimeZone::UTC);
}

QByteArray calendar(const QByteArray &lines)
{
    return "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//test//PL\r\nBEGIN:VFREEBUSY\r\n"
           "DTSTART:20261130T000000Z\r\nDTEND:20261201T000000Z\r\n"
           + lines + "END:VFREEBUSY\r\nEND:VCALENDAR\r\n";
}

} // namespace

class TestCalDavFreeBusy : public QObject {
    Q_OBJECT

private Q_SLOTS:
    void queryBody()
    {
        // Local times go out in UTC (RFC 4791 §9.9).
        const QDateTime from(QDate(2026, 11, 30), QTime(9, 0), QTimeZone(QByteArrayLiteral("Europe/Warsaw")));
        const QByteArray body = freeBusyQueryBody(from, from.addSecs(8 * 3600));
        QVERIFY2(body.contains("<C:free-busy-query xmlns:C=\"urn:ietf:params:xml:ns:caldav\">"), body.constData());
        QVERIFY2(body.contains("<C:time-range start=\"20261130T080000Z\" end=\"20261130T160000Z\"/>"), body.constData());
        QVERIFY(body.startsWith("<?xml version=\"1.0\" encoding=\"utf-8\"?>"));
    }

    void periods_data()
    {
        QTest::addColumn<QByteArray>("lines");
        QTest::addColumn<QList<BusyPeriod>>("expected");
        QTest::newRow("start and end") << "FREEBUSY:20261130T080000Z/20261130T090000Z\r\n"_ba
                                       << QList<BusyPeriod>{{utc(2026, 11, 30, 8), utc(2026, 11, 30, 9), u"BUSY"_s}};
        QTest::newRow("a duration, a type") << "FREEBUSY;FBTYPE=BUSY-TENTATIVE:20261130T100000Z/PT1H30M\r\n"_ba
                                            << QList<BusyPeriod>{{utc(2026, 11, 30, 10), utc(2026, 11, 30, 11, 30),
                                                                  u"BUSY-TENTATIVE"_s}};
        QTest::newRow("several in a line, sorted")
                << "FREEBUSY;FBTYPE=BUSY-UNAVAILABLE:20261130T150000Z/PT1H,20261130T070000Z/PT30M\r\n"_ba
                << QList<BusyPeriod>{{utc(2026, 11, 30, 7), utc(2026, 11, 30, 7, 30), u"BUSY-UNAVAILABLE"_s},
                                     {utc(2026, 11, 30, 15), utc(2026, 11, 30, 16), u"BUSY-UNAVAILABLE"_s}};
        QTest::newRow("free is left out") << "FREEBUSY;FBTYPE=FREE:20261130T080000Z/PT1H\r\n"_ba << QList<BusyPeriod>{};
        QTest::newRow("folded") << "FREEBUSY:20261130T080000Z/2026\r\n 1130T090000Z\r\n"_ba
                                << QList<BusyPeriod>{{utc(2026, 11, 30, 8), utc(2026, 11, 30, 9), u"BUSY"_s}};
        QTest::newRow("lower-case type") << "FREEBUSY;FBTYPE=busy-tentative:20261130T080000Z/PT1H\r\n"_ba
                                         << QList<BusyPeriod>{{utc(2026, 11, 30, 8), utc(2026, 11, 30, 9),
                                                               u"BUSY-TENTATIVE"_s}};
        QTest::newRow("an unknown type is busy") << "FREEBUSY;FBTYPE=X-POZA-BIUREM:20261130T080000Z/PT1H\r\n"_ba
                                                 << QList<BusyPeriod>{{utc(2026, 11, 30, 8), utc(2026, 11, 30, 9),
                                                                       u"BUSY"_s}};
        QTest::newRow("malformed ones skipped")
                << "FREEBUSY:20261130T080000/PT1H,nic,20261130T090000Z/20261130T080000Z,20261130T090000Z/P,"
                   "20261130T100000Z/PT0S,20261199T100000Z/PT1H,20261130T120000Z/PT1H\r\n"_ba
                << QList<BusyPeriod>{{utc(2026, 11, 30, 12), utc(2026, 11, 30, 13), u"BUSY"_s}};
        QTest::newRow("seconds") << "FREEBUSY:20261130T080030Z/20261130T090045Z\r\n"_ba
                                 << QList<BusyPeriod>{{utc(2026, 11, 30, 8).addSecs(30), utc(2026, 11, 30, 9).addSecs(45),
                                                       u"BUSY"_s}};
        QTest::newRow("an hour that is none") << "FREEBUSY:20261130T250000Z/PT1H,20261130T080000Z/20261130T086000Z\r\n"_ba
                                              << QList<BusyPeriod>{};
        QTest::newRow("none") << QByteArray() << QList<BusyPeriod>{};
    }
    void periods()
    {
        QFETCH(QByteArray, lines);
        QFETCH(QList<BusyPeriod>, expected);
        QCOMPARE(parseFreeBusy(calendar(lines)), expected);
    }

    void boundedAndHostile()
    {
        QByteArray many = "FREEBUSY:";
        for (int i = 0; i < 50; ++i)
            many += "20261130T" + QByteArray::number(10 + i % 10) + "0000Z/PT1M,";
        many += "\r\n";
        QCOMPARE(parseFreeBusy(calendar(many), 7).size(), 7);
        QVERIFY(parseFreeBusy("to nie jest kalendarz").isEmpty());
        QVERIFY(parseFreeBusy(QByteArray(100'000, 'x')).isEmpty());
        // Every VFREEBUSY of the answer.
        const QByteArray two = calendar("FREEBUSY:20261130T080000Z/PT1H\r\n")
                               + calendar("FREEBUSY:20261130T060000Z/PT1H\r\n");
        QCOMPARE(parseFreeBusy(two).size(), 2);
        QCOMPARE(parseFreeBusy(two).first().start, utc(2026, 11, 30, 6));
    }

    // RFC 6638 §5: the organizer asks the outbox for the attendees' free/busy.
    void attendeesRequest()
    {
        const QByteArray ics = freeBusyRequest(u"jan@example.pl"_s, {u"ala@example.pl"_s, u"mailto:Ola@Example.pl"_s},
                                               utc(2026, 11, 30, 8), utc(2026, 11, 30, 16), u"fb-1"_s, utc(2026, 11, 28, 12));
        const QString text = QString::fromUtf8(ics);
        QVERIFY2(text.startsWith(u"BEGIN:VCALENDAR\r\n"_s), qPrintable(text));
        for (const QString &line : {u"METHOD:REQUEST"_s, u"BEGIN:VFREEBUSY"_s, u"UID:fb-1"_s,
                                    u"DTSTAMP:20261128T120000Z"_s, u"DTSTART:20261130T080000Z"_s,
                                    u"DTEND:20261130T160000Z"_s, u"ORGANIZER:mailto:jan@example.pl"_s,
                                    u"ATTENDEE:mailto:ala@example.pl"_s, u"ATTENDEE:mailto:Ola@Example.pl"_s,
                                    u"END:VFREEBUSY"_s})
            QVERIFY2(text.contains(line + u"\r\n"_s), qPrintable(line));
    }

    void scheduleResponse()
    {
        const QByteArray xml = R"(<?xml version="1.0" encoding="utf-8"?>
<C:schedule-response xmlns:D="DAV:" xmlns:C="urn:ietf:params:xml:ns:caldav">
 <C:response>
  <C:recipient><D:href>mailto:ala@example.pl</D:href></C:recipient>
  <C:request-status>2.0;Success</C:request-status>
  <C:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
METHOD:REPLY
BEGIN:VFREEBUSY
FREEBUSY:20261130T090000Z/PT1H
END:VFREEBUSY
END:VCALENDAR
</C:calendar-data>
 </C:response>
 <C:response>
  <C:recipient><D:href>MAILTO:nikt@example.pl</D:href></C:recipient>
  <C:request-status>3.7;Invalid calendar user</C:request-status>
 </C:response>
 <x:response xmlns:x="urn:ietf:params:xml:ns:caldav"><x:recipient><D:href>mailto:żółw@example.pl</D:href></x:recipient><x:request-status>2.0</x:request-status><x:calendar-data/></x:response>
</C:schedule-response>)";
        const QList<AttendeeBusy> got = parseScheduleResponse(xml);
        QCOMPARE(got.size(), 3);
        QCOMPARE(got[0].address, u"ala@example.pl"_s);
        QVERIFY(got[0].known);
        QCOMPARE(got[0].periods, (QList<BusyPeriod>{{utc(2026, 11, 30, 9), utc(2026, 11, 30, 10), u"BUSY"_s}}));
        QCOMPARE(got[1].address, u"nikt@example.pl"_s);
        QVERIFY(!got[1].known);
        QCOMPARE(got[1].status, u"3.7;Invalid calendar user"_s);
        QVERIFY(got[1].periods.isEmpty());
        QCOMPARE(got[2].address, u"żółw@example.pl"_s);
        QVERIFY(got[2].known);
        QVERIFY(parseScheduleResponse("<nie-xml").isEmpty());
        QVERIFY(parseScheduleResponse("").isEmpty());
    }

    void merged()
    {
        const QList<BusyPeriod> m = mergedBusy({{utc(2026, 11, 30, 10), utc(2026, 11, 30, 11), u"BUSY"_s},
                                                {utc(2026, 11, 30, 8), utc(2026, 11, 30, 9), u"BUSY-TENTATIVE"_s},
                                                {utc(2026, 11, 30, 9), utc(2026, 11, 30, 9, 30), u"BUSY"_s},
                                                {utc(2026, 11, 30, 10, 30), utc(2026, 11, 30, 10, 45), u"BUSY"_s}});
        QCOMPARE(m.size(), 2);
        QCOMPARE(m[0].start, utc(2026, 11, 30, 8));
        QCOMPARE(m[0].end, utc(2026, 11, 30, 9, 30));
        QCOMPARE(m[1].start, utc(2026, 11, 30, 10));
        QCOMPARE(m[1].end, utc(2026, 11, 30, 11));
        QVERIFY(mergedBusy({}).isEmpty());
    }
};

QTEST_GUILESS_MAIN(TestCalDavFreeBusy)
#include "tst_caldav_freebusy.moc"
