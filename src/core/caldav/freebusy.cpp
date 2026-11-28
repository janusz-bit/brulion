#include "caldav/freebusy.h"

#include "io/ical.h"

#include <QRegularExpression>
#include <QUrl>
#include <QXmlStreamReader>

#include <algorithm>
#include <optional>

using namespace Qt::StringLiterals;

namespace brulion::caldav {

namespace {

namespace ical = io::ical;

/// "20261130T080000Z" (UTC only: RFC 5545 §3.8.2.6), nullopt otherwise.
std::optional<QDateTime> utcOf(QStringView text)
{
    static const QRegularExpression re(u"^(\\d{4})(\\d\\d)(\\d\\d)T(\\d\\d)(\\d\\d)(\\d\\d)Z$"_s);
    const auto m = re.matchView(text);
    if (!m.hasMatch())
        return std::nullopt;
    const QDate date(m.captured(1).toInt(), m.captured(2).toInt(), m.captured(3).toInt());
    const QTime time(m.captured(4).toInt(), m.captured(5).toInt(), m.captured(6).toInt());
    if (!date.isValid() || !time.isValid())
        return std::nullopt;
    return QDateTime(date, time, QTimeZone::UTC);
}

/// The end of a period "start/end" or "start/duration".
std::optional<QDateTime> endOf(const QDateTime &start, QStringView text)
{
    if (text.startsWith(u'P') || text.startsWith(u'+'))
        if (const std::optional<qint64> seconds = ical::parseDuration(text))
            return start.addSecs(*seconds);
    return utcOf(text);
}

/// FBTYPE as one of the three busy kinds ("" for FREE); an unknown one is busy (RFC 5545 §3.2.9).
QString typeOf(const QString &fbtype)
{
    const QString t = fbtype.toUpper();
    if (t == u"FREE")
        return {};
    if (t == u"BUSY-TENTATIVE" || t == u"BUSY-UNAVAILABLE")
        return t;
    return u"BUSY"_s;
}

void addPeriods(const ical::Property &p, QList<BusyPeriod> &out, int maxPeriods)
{
    const QString type = typeOf(p.param(u"FBTYPE"_s));
    if (type.isEmpty())
        return;
    for (QStringView period : QStringView(p.value).split(u',')) {
        if (out.size() >= maxPeriods)
            return;
        const qsizetype slash = period.indexOf(u'/');
        const std::optional<QDateTime> start = slash < 0 ? std::nullopt : utcOf(period.left(slash).trimmed());
        const std::optional<QDateTime> end = start ? endOf(*start, period.mid(slash + 1).trimmed()) : std::nullopt;
        if (end && *end > *start)
            out.append({*start, *end, type});
    }
}

void collect(const ical::Component &c, QList<BusyPeriod> &out, int maxPeriods)
{
    if (c.name == u"VFREEBUSY") {
        for (const ical::Property &p : c.properties) {
            if (p.name == u"FREEBUSY")
                addPeriods(p, out, maxPeriods);
        }
    }
    for (const ical::Component &child : c.children)
        collect(child, out, maxPeriods);
}

bool byStart(const BusyPeriod &a, const BusyPeriod &b)
{
    return a.start < b.start;
}

/// "mailto:x" of an address given with or without its scheme.
QString mailto(const QString &address)
{
    const QString a = address.trimmed();
    return a.startsWith(u"mailto:"_s, Qt::CaseInsensitive) ? a : u"mailto:"_s + a;
}

/// An address without "mailto:" (any case) and percent-encoding.
QString addressOf(const QString &href)
{
    QString a = QUrl::fromPercentEncoding(href.trimmed().toUtf8());
    if (a.startsWith(u"mailto:"_s, Qt::CaseInsensitive))
        a = a.mid(7);
    return a;
}

/// One <response> of a schedule-response, the reader at its start element.
AttendeeBusy recipientOf(QXmlStreamReader &xml)
{
    AttendeeBusy out;
    while (xml.readNextStartElement()) {
        const QStringView name = xml.name();
        if (name == u"recipient") {
            while (xml.readNextStartElement())
                if (xml.name() == u"href")
                    out.address = addressOf(xml.readElementText());
                else
                    xml.skipCurrentElement();
        } else if (name == u"request-status") {
            out.status = xml.readElementText().trimmed();
        } else if (name == u"calendar-data") {
            out.periods = parseFreeBusy(xml.readElementText().toUtf8());
        } else {
            xml.skipCurrentElement();
        }
    }
    out.known = out.status.startsWith(u"2."_s) || out.status == u"2";
    if (!out.known)
        out.periods.clear();
    return out;
}

} // namespace

QByteArray freeBusyQueryBody(const QDateTime &from, const QDateTime &to)
{
    return "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n"
           "<C:free-busy-query xmlns:C=\"urn:ietf:params:xml:ns:caldav\">\n"
           "  <C:time-range start=\""
           + ical::formatUtc(from).toLatin1() + "\" end=\"" + ical::formatUtc(to).toLatin1()
           + "\"/>\n</C:free-busy-query>\n";
}

QByteArray freeBusyRequest(const QString &organizer, const QStringList &attendees, const QDateTime &from,
                           const QDateTime &to, const QString &uid, const QDateTime &stamp)
{
    ical::Writer w;
    w.begin(u"VCALENDAR");
    w.property(u"VERSION", u"2.0");
    w.property(u"PRODID", u"-//Brulion//CalDAV//EN");
    w.property(u"METHOD", u"REQUEST");
    w.begin(u"VFREEBUSY");
    w.property(u"UID", uid);
    w.property(u"DTSTAMP", ical::formatUtc(stamp));
    w.property(u"DTSTART", ical::formatUtc(from));
    w.property(u"DTEND", ical::formatUtc(to));
    w.property(u"ORGANIZER", mailto(organizer));
    for (const QString &a : attendees)
        w.property(u"ATTENDEE", mailto(a));
    w.end(u"VFREEBUSY");
    w.end(u"VCALENDAR");
    return w.data();
}

QList<AttendeeBusy> parseScheduleResponse(QByteArrayView data, int maxRecipients)
{
    QList<AttendeeBusy> out;
    QXmlStreamReader xml(data.toByteArray());
    if (!xml.readNextStartElement() || xml.name() != u"schedule-response")
        return out;
    while (xml.readNextStartElement() && out.size() < maxRecipients) {
        if (xml.name() == u"response")
            out.append(recipientOf(xml));
        else
            xml.skipCurrentElement();
    }
    return out;
}

QList<BusyPeriod> parseFreeBusy(QByteArrayView ics, int maxPeriods)
{
    QList<BusyPeriod> out;
    for (const ical::Component &c : ical::parse(ics))
        collect(c, out, maxPeriods);
    std::stable_sort(out.begin(), out.end(), byStart);
    return out;
}

QList<BusyPeriod> mergedBusy(QList<BusyPeriod> periods)
{
    std::stable_sort(periods.begin(), periods.end(), byStart);
    QList<BusyPeriod> out;
    for (const BusyPeriod &p : std::as_const(periods)) {
        if (!out.isEmpty() && p.start <= out.last().end)
            out.last().end = std::max(out.last().end, p.end);
        else
            out.append(p);
    }
    return out;
}

} // namespace brulion::caldav
