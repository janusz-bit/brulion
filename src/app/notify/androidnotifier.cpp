#include "androidnotifier.h"

#include "androidpayload.h"

#include "android/androidbridge.h"

#include <QCoreApplication>
#include <QDateTime>
#include <QJsonObject>
#include <QLoggingCategory>

#include <algorithm>

namespace brulion::notify {

Q_LOGGING_CATEGORY(lcAndroidNotify, "brulion.notify.android")

namespace {

int kindCode(SoundKind kind)
{
    return kind == SoundKind::Alarm ? 1 : 0;
}

} // namespace

AndroidNotifier::AndroidNotifier(QObject *parent) : Notifier(parent)
{
    auto *bridge = platform::AndroidBridge::instance();
    connect(bridge, &platform::AndroidBridge::activated, this, &AndroidNotifier::activated);
    connect(bridge, &platform::AndroidBridge::soundPicked, this, [this](int kind, const QJsonObject &answer) {
        bool ok = false;
        const SoundChoice picked = androidPickedSound(answer, &ok);
        if (!ok) {
            qCWarning(lcAndroidNotify) << "Ringtone picker:" << answer.value(QStringLiteral("error")).toString();
            Q_EMIT errorOccurred(soundText(SoundText::NoPicker));
            return;
        }
        Q_EMIT soundPicked(kind == 1 ? SoundKind::Alarm : SoundKind::Reminder, picked);
    });
    // Taps queued while Brulion was closed are taken once a notebook is ready (setDoneTarget()).
    connect(bridge, &platform::AndroidBridge::doneRequestsQueued, this, &AndroidNotifier::takeDoneRequests);
}

void AndroidNotifier::setDoneTarget(const QString &vault)
{
    m_doneTarget = vault;
    takeDoneRequests();
}

void AndroidNotifier::takeDoneRequests()
{
    if (m_doneTarget.isEmpty())
        return; // kept in the persisted queue until a notebook can write them
    const QList<AndroidDoneRequest> requests =
            androidDoneRequests(platform::AndroidBridge::instance()->takeDoneRequests(m_doneTarget));
    for (const AndroidDoneRequest &request : requests) {
        qCInfo(lcAndroidNotify) << "Done tapped for" << request.notification.path << "on" << request.day;
        Q_EMIT doneRequested(request.notification, request.day);
    }
}

void AndroidNotifier::setBackgroundCheck(const QJsonObject &target)
{
    if (m_backgroundTarget == target)
        return;
    const QJsonObject answer = platform::AndroidBridge::instance()->setBackgroundCheck(target);
    if (answer.isEmpty() || answer.contains(QStringLiteral("error"))) {
        qCWarning(lcAndroidNotify) << "Could not set up the background check:" << answer;
        return; // tried again with the next change
    }
    m_backgroundTarget = target;
    const int interval = answer.value(QStringLiteral("interval")).toInt();
    if (interval > 0)
        qCInfo(lcAndroidNotify).noquote() << QStringLiteral("Background check of the notes every %1 min").arg(interval);
    else
        qCInfo(lcAndroidNotify) << "Background check of the notes off";
}

QJsonObject AndroidNotifier::backgroundCheckStatus() const
{
    return platform::AndroidBridge::instance()->backgroundCheckStatus();
}

AndroidNotifier::~AndroidNotifier() = default;

QString AndroidNotifier::backend() const
{
    return QStringLiteral("android");
}

bool AndroidNotifier::canShow() const
{
    return platform::AndroidBridge::instance()->notificationPermission();
}

void AndroidNotifier::schedule(const QList<ScheduledNotification> &notifications)
{
    Notifier::schedule(notifications);
    arm(notifications);
}

void AndroidNotifier::showNow(const ScheduledNotification &notification)
{
    ScheduledNotification now = notification;
    const QDateTime soon = QDateTime::currentDateTime().addSecs(2);
    if (!now.at.isValid() || now.at < soon)
        now.at = soon;
    if (now.nativeId <= 0)
        now.nativeId = nativeIdFor(now.id);
    QList<ScheduledNotification> all = m_scheduled;
    all.removeIf([&](const ScheduledNotification &n) { return n.nativeId == now.nativeId; });
    all.append(now);
    arm(all);
}

void AndroidNotifier::showMessage(const ScheduledNotification &notification)
{
    ScheduledNotification now = notification;
    now.at = QDateTime::currentDateTime().addSecs(1);
    if (now.nativeId <= 0)
        now.nativeId = nativeIdFor(now.id);
    const platform::ScheduleResult result = platform::AndroidBridge::instance()->scheduleTimer(androidMessageItem(now));
    if (!result.ok) {
        qCWarning(lcAndroidNotify) << "Could not show the message as a timer's end:" << result.error;
        showNow(notification);
    }
}

bool AndroidNotifier::armTimer(const ScheduledNotification &notification)
{
    Notifier::armTimer(notification);
    const platform::ScheduleResult result =
            platform::AndroidBridge::instance()->scheduleTimer(androidTimerItem(notification));
    if (!result.ok) {
        qCWarning(lcAndroidNotify) << "Could not arm the timer's notification:" << result.error;
        return false; // the app shows it when the timer ends, if it still runs then
    }
    if (!result.exact)
        qCInfo(lcAndroidNotify) << "Timer" << notification.id << "armed inexactly (no exact-alarm permission)";
    // Inexact (the permission is off): the app, while it runs, shows it on time itself and
    // cancels the late one; closed, the late one comes at least.
    return result.scheduled == 1 && result.exact;
}

void AndroidNotifier::cancelTimer(const QString &id)
{
    const auto it = std::ranges::find(m_timers, id, &ScheduledNotification::id);
    const int nativeId = it == m_timers.cend() ? nativeIdFor(id) : (it->nativeId > 0 ? it->nativeId : nativeIdFor(id));
    Notifier::cancelTimer(id);
    platform::AndroidBridge::instance()->cancelTimer(nativeId);
}

QList<SoundChoice::Mode> AndroidNotifier::soundModes() const
{
    return {SoundChoice::Mode::Default, SoundChoice::Mode::Custom, SoundChoice::Mode::VibrateOnly,
            SoundChoice::Mode::Silent};
}

bool AndroidNotifier::pickSound(SoundKind kind)
{
    return platform::AndroidBridge::instance()->pickSound(kindCode(kind), androidSoundItem(sound(kind)));
}

bool AndroidNotifier::previewSound(SoundKind kind, const SoundChoice &choice)
{
    if (platform::AndroidBridge::instance()->previewSound(androidSoundPreview(kind, choice)))
        return true;
    if (choice.mode != SoundChoice::Mode::Silent)
        Q_EMIT errorOccurred(soundText(SoundText::CannotPlay));
    return false;
}

bool AndroidNotifier::openSystemSoundSettings(SoundKind kind)
{
    platform::AndroidBridge::instance()->openSoundSettings(kindCode(kind));
    return true;
}

void AndroidNotifier::soundsChanged()
{
    const QJsonObject answer =
            platform::AndroidBridge::instance()->setReminderSounds(androidSoundSettings(m_reminderSound, m_alarmSound));
    if (answer.isEmpty() || answer.contains(QStringLiteral("error"))) {
        qCWarning(lcAndroidNotify) << "Could not apply the reminder sounds:" << answer;
        Q_EMIT errorOccurred(soundText(SoundText::CannotApply));
        return;
    }
    qCInfo(lcAndroidNotify) << "Notification channels:" << answer;
}

void AndroidNotifier::arm(const QList<ScheduledNotification> &notifications)
{
    const platform::ScheduleResult result =
            platform::AndroidBridge::instance()->scheduleReminders(androidReminderPayload(notifications));
    if (!result.ok) {
        qCWarning(lcAndroidNotify) << "Could not arm reminders:" << result.error;
        Q_EMIT errorOccurred(QCoreApplication::translate("brulion::notify::AndroidNotifier",
                                                         "Could not schedule reminders: %1")
                                     .arg(result.error));
    }
}

} // namespace brulion::notify
