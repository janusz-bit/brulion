// Free/busy (RFC 4791 §7.10): the busy periods of a calendar between two moments, as the server
// tells them to a CALDAV:free-busy-query REPORT — a VFREEBUSY whose FREEBUSY periods are in UTC
// (the protocol's; callers show them in local wall-clock time). The answer comes from the server,
// so it is bounded and every malformed period is skipped. Part of the caldav module — see caldav/caldav.h.
#pragma once

#include <QByteArray>
#include <QByteArrayView>
#include <QDateTime>
#include <QList>
#include <QString>

namespace brulion::caldav {

struct BusyPeriod {
    QDateTime start; ///< UTC
    QDateTime end;   ///< UTC, after start
    QString type;    ///< FBTYPE: "BUSY", "BUSY-TENTATIVE" or "BUSY-UNAVAILABLE"
    friend bool operator==(const BusyPeriod &, const BusyPeriod &) = default;
};

/// The REPORT body asking `[from, to)` (sent in UTC).
QByteArray freeBusyQueryBody(const QDateTime &from, const QDateTime &to);

/// The busy periods of a VFREEBUSY answer (every VFREEBUSY of it; FBTYPE=FREE left out), by start,
/// at most `maxPeriods`. A period is "start/end" or "start/duration", both UTC (RFC 5545 §3.3.9).
QList<BusyPeriod> parseFreeBusy(QByteArrayView ics, int maxPeriods = 10'000);

/// `periods` of any type merged where they overlap or touch, by start (what "busy" shows).
QList<BusyPeriod> mergedBusy(QList<BusyPeriod> periods);

} // namespace brulion::caldav
