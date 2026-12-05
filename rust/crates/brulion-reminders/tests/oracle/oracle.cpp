// The C++ reminders module for the Rust port's differential test (tests/oracle/generate.py,
// tests/qt_oracle.rs). Build with tests/oracle/build.sh (inside `nix develop`, against a build
// folder holding brulion_core_reminders). Run with TZ=Europe/Warsaw. Each stdin line is the hex of
// one session (records joined by U+001E, fields by U+001F); each output line the hex of the
// session's dump (one item per record that asks something, joined by U+001E):
//   N path content                     index.update
//   X path                             index.remove
//   U now horizon max locale           upcomingNotifications (+ dropped)
//   B from to locale                   notificationsBetween
//   C from to                          calendarItems
//   D from to day                      dayPlan(calendarItems(from, to), day)
//   Z content line newAt               snoozeReminder
//   P markdown                         plainText(markdown, &index)
//   K native steps                     a ReminderScheduler over the index, an in-memory store and a
//                                      recording sink, driven by steps (joined by U+001D):
//                                      t<time> sets the clock, s start, x stop, r refresh, c
//                                      checkNow, h<n> horizon, m<n> max, a<n> ring minutes, l<n>
//                                      locale, d dismiss the first missed, q clear missed,
//                                      e<path>U+001C<content> index.update, o<path> index.remove;
//                                      then its state.
// Times are local "yyyy-MM-ddTHH:mm:ss"; locales 0 Polish, 1 English, 2 German.
#include "reminders/reminders.h"
#include "reminders/reminders_p.h"
#include "vault/localstore.h"

#include <QCoreApplication>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonArray>
#include <QStringList>

#include <iostream>
#include <string>

using namespace brulion;
using namespace Qt::StringLiterals;

namespace {

const QChar F(0x1f);
const QChar R(0x1e);
const QChar I(0x1d);
const QChar J(0x1c);

QDateTime parseTime(const QString &s)
{
    return QDateTime::fromString(s, u"yyyy-MM-ddTHH:mm:ss"_s);
}

QDate parseDay(const QString &s)
{
    return QDate::fromString(s, u"yyyy-MM-dd"_s);
}

dates::UiLocale localeOf(const QString &s)
{
    return dates::UiLocale(s.toInt());
}

QString stampOf(const QDateTime &t)
{
    if (!t.isValid())
        return u"-"_s;
    return reminders_detail::formatStamp(t) + u'@' + QString::number(t.toMSecsSinceEpoch());
}

QString dumpN(const ScheduledNotification &n)
{
    return QStringList{stampOf(n.at),
                       n.id,
                       QString::number(n.nativeId),
                       n.title,
                       n.body,
                       QString::number(int(n.alarm)),
                       QString::number(n.ringMinutes),
                       n.path,
                       QString::number(n.line),
                       QString::number(n.taskLine)}
            .join(J);
}

QString dumpList(const QList<ScheduledNotification> &list)
{
    QStringList out;
    for (const ScheduledNotification &n : list)
        out.append(dumpN(n));
    return out.join(I);
}

QString timeOf(const std::optional<QTime> &t)
{
    return t ? t->toString(u"HH:mm"_s) : u"-"_s;
}

QString dumpItem(const CalendarItem &i)
{
    return QStringList{i.date.toString(Qt::ISODate),
                       timeOf(i.time),
                       QString::number(int(i.kind)),
                       i.title,
                       i.path,
                       QString::number(i.line),
                       i.status ? QString::number(int(*i.status)) : u"-"_s,
                       QString::number(int(i.recurring)),
                       QString::number(int(i.alarm)),
                       i.written ? i.written->toString() : u"-"_s,
                       i.rule,
                       QString::number(int(i.priority))}
            .join(J);
}

QString dumpEntry(const DayPlanEntry &e)
{
    return QStringList{timeOf(e.time),
                       e.title,
                       e.path,
                       QString::number(e.line),
                       e.status ? QString::number(int(*e.status)) : u"-"_s,
                       QString::number(int(e.due)) + QString::number(int(e.scheduled)) + QString::number(int(e.reminder))
                               + QString::number(int(e.alarm)) + QString::number(int(e.recurring))}
            .join(J);
}

class Sink : public NotificationSink {
public:
    explicit Sink(bool native) : m_native(native) { }
    bool firesWhenClosed() const override { return m_native; }
    void schedule(const QList<ScheduledNotification> &list) override { scheduled.append(dumpList(list)); }
    void showNow(const ScheduledNotification &n) override { shown.append(dumpN(n)); }
    QStringList scheduled;
    QStringList shown;

private:
    bool m_native;
};

QString json(const QJsonValue &v)
{
    if (v.isUndefined())
        return u"-"_s;
    if (v.isObject())
        return QString::fromUtf8(QJsonDocument(v.toObject()).toJson(QJsonDocument::Compact));
    if (v.isArray())
        return QString::fromUtf8(QJsonDocument(v.toArray()).toJson(QJsonDocument::Compact));
    return v.toString();
}

QString runScheduler(VaultIndex &index, bool native, const QString &script)
{
    Sink sink(native);
    LocalStore store{QString()};
    QDateTime now = QDateTime(QDate(2026, 10, 14), QTime(8, 0));
    ReminderScheduler s(&index, &sink, &store, [&now] { return now; });
    QStringList fired;
    QObject::connect(&s, &ReminderScheduler::fired, [&fired](const ScheduledNotification &n) { fired.append(n.id); });
    int missedChanged = 0;
    int upcomingChanged = 0;
    QObject::connect(&s, &ReminderScheduler::missedChanged, [&missedChanged] { ++missedChanged; });
    QObject::connect(&s, &ReminderScheduler::upcomingChanged, [&upcomingChanged] { ++upcomingChanged; });
    QStringList nexts;
    for (const QString &step : script.split(I, Qt::SkipEmptyParts)) {
        const QChar c = step.at(0);
        const QString arg = step.sliced(1);
        if (c == u't')
            now = parseTime(arg);
        else if (c == u's')
            s.start();
        else if (c == u'x')
            s.stop();
        else if (c == u'r')
            s.refresh();
        else if (c == u'c')
            s.checkNow();
        else if (c == u'h')
            s.setHorizonDays(arg.toInt());
        else if (c == u'm')
            s.setMaxScheduled(arg.toInt());
        else if (c == u'a')
            s.setAlarmRingMinutes(arg.toInt());
        else if (c == u'l')
            s.setLocale(localeOf(arg));
        else if (c == u'd') {
            if (!s.missed().isEmpty())
                s.dismissMissed(s.missed().first().id);
        } else if (c == u'q')
            s.clearMissed();
        else if (c == u'e') {
            const qsizetype j = arg.indexOf(J);
            index.update(arg.first(j), arg.sliced(j + 1));
        } else if (c == u'o')
            index.remove(arg);
        nexts.append(stampOf(s.nextFireTime()));
    }
    s.stop();
    return QStringList{sink.scheduled.join(u'\n'),
                       sink.shown.join(I),
                       dumpList(s.missed()),
                       dumpList(s.upcoming()),
                       QString::number(s.droppedCount()),
                       nexts.join(I),
                       fired.join(I),
                       QString::number(missedChanged) + u'/' + QString::number(upcomingChanged),
                       json(store.get(u"reminders/lastSeen"_s)),
                       json(store.get(u"reminders/handled"_s)),
                       json(store.get(u"reminders/missed"_s))}
            .join(F);
}

QString session(const QString &script)
{
    VaultIndex index;
    QStringList out;
    for (const QString &record : script.split(R)) {
        const QStringList f = record.split(F);
        const QString &kind = f.at(0);
        if (kind == u"N") {
            index.update(f.at(1), f.at(2));
        } else if (kind == u"X") {
            index.remove(f.at(1));
        } else if (kind == u"U") {
            int dropped = -1;
            const auto list = upcomingNotifications(index, parseTime(f.at(1)), f.at(2).toInt(), f.at(3).toInt(),
                                                    &dropped, localeOf(f.at(4)));
            out.append(dumpList(list) + F + QString::number(dropped));
        } else if (kind == u"B") {
            out.append(dumpList(notificationsBetween(index, parseTime(f.at(1)), parseTime(f.at(2)), localeOf(f.at(3)))));
        } else if (kind == u"C") {
            QStringList items;
            for (const CalendarItem &i : calendarItems(index, parseDay(f.at(1)), parseDay(f.at(2))))
                items.append(dumpItem(i));
            out.append(items.join(I));
        } else if (kind == u"D") {
            QStringList entries;
            const auto items = calendarItems(index, parseDay(f.at(1)), parseDay(f.at(2)));
            for (const DayPlanEntry &e : dayPlan(items, parseDay(f.at(3))))
                entries.append(dumpEntry(e));
            out.append(entries.join(I));
        } else if (kind == u"Z") {
            out.append(snoozeReminder(f.at(1), f.at(2).toInt(), parseTime(f.at(3))));
        } else if (kind == u"P") {
            out.append(reminders_detail::plainText(f.at(1), &index));
        } else if (kind == u"K") {
            out.append(runScheduler(index, f.at(1) == u"1", f.at(2)));
        }
    }
    return out.join(R);
}

} // namespace

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    std::string line;
    while (std::getline(std::cin, line)) {
        const QByteArray script = QByteArray::fromHex(QByteArray::fromStdString(line));
        const QByteArray dump = session(QString::fromUtf8(script)).toUtf8();
        std::cout << dump.toHex().toStdString() << '\n';
        std::cout.flush();
    }
    return 0;
}
