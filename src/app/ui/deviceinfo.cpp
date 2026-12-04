#include "deviceinfo.h"

#include "platform.h"
#include "themepalette.h"
#include "uifonts.h"

#include <QFontDatabase>
#include <QGuiApplication>
#include <QInputDevice>
#include <QInputMethod>
#include <QQuickWindow>

#include <algorithm>
#include <utility>

using namespace Qt::StringLiterals;

namespace brulion::ui {

DeviceInfo::DeviceInfo(QObject *parent)
    : QObject(parent)
    , m_accessible(QAccessible::isActive())
    , m_simulated(qEnvironmentVariableIntValue("BRULION_SIMULATE_SCREEN_READER") == 1)
{
    QAccessible::installActivationObserver(this);
    if (QInputMethod *im = QGuiApplication::inputMethod())
        connect(im, &QInputMethod::visibleChanged, this, &DeviceInfo::inputMethodVisibleChanged);
}

bool DeviceInfo::inputMethodVisible() const
{
    const QInputMethod *im = QGuiApplication::inputMethod();
    return im && im->isVisible();
}

void DeviceInfo::hideInputMethod() const
{
    if (QInputMethod *im = QGuiApplication::inputMethod())
        im->hide();
}

void DeviceInfo::showInputMethod() const
{
    ++m_inputMethodRequests;
    Q_EMIT inputMethodRequested();
    if (QInputMethod *im = QGuiApplication::inputMethod())
        im->show();
}

DeviceInfo::~DeviceInfo()
{
    QAccessible::removeActivationObserver(this);
}

void DeviceInfo::accessibilityActiveChanged(bool active)
{
    const bool before = screenReader();
    m_accessible = active;
    if (screenReader() != before)
        Q_EMIT screenReaderChanged();
}

void DeviceInfo::setSimulateScreenReader(bool on)
{
    if (m_simulated == on)
        return;
    m_simulated = on;
    Q_EMIT screenReaderChanged();
}

QString DeviceInfo::platform() const
{
    return brulion::platform::targetName();
}

bool DeviceInfo::mobile() const
{
#if defined(Q_OS_ANDROID) || defined(Q_OS_IOS)
    return true;
#else
    return false;
#endif
}

QString DeviceInfo::systemFontFamily() const
{
    return QFontDatabase::systemFont(QFontDatabase::GeneralFont).family();
}

QString DeviceInfo::fixedFontFamily() const
{
    return QFontDatabase::systemFont(QFontDatabase::FixedFont).family();
}

QString DeviceInfo::defaultUiFamily() const
{
    const QString bundled = QString::fromUtf16(kBundledUiFamily);
    return QFontDatabase::hasFamily(bundled) ? bundled : systemFontFamily();
}

QString DeviceInfo::defaultSerifFamily() const
{
    const QString bundled = QString::fromUtf16(kBundledSerifFamily);
    // "serif": fontconfig / Android map it to the system's serif.
    return QFontDatabase::hasFamily(bundled) ? bundled : u"serif"_s;
}

QString DeviceInfo::defaultMonoFamily() const
{
    const QString bundled = QString::fromUtf16(kBundledMonoFamily);
    return QFontDatabase::hasFamily(bundled) ? bundled : fixedFontFamily();
}

QStringList DeviceInfo::fontFamilies(bool fixedOnly) const
{
    QStringList &cache = fixedOnly ? m_fixedFamilies : m_families;
    if (cache.isEmpty()) {
        QStringList all = QFontDatabase::families();
        if (fixedOnly) {
            all.removeIf([](const QString &f) { return !QFontDatabase::isFixedPitch(f); });
            // Some systems report their fixed font without the fixed-pitch flag.
            const QString fixed = fixedFontFamily();
            if (!fixed.isEmpty() && !all.contains(fixed))
                all.append(fixed);
        }
        cache = filterFontFamilies(all);
    }
    return cache;
}

bool DeviceInfo::hasFontFamily(const QString &family) const
{
    const QString name = family.trimmed();
    return !name.isEmpty() && QFontDatabase::hasFamily(name);
}

bool DeviceInfo::hasTouchScreen() const
{
    const auto devices = QInputDevice::devices();
    return std::ranges::find(devices, QInputDevice::DeviceType::TouchScreen, &QInputDevice::type) != devices.end();
}

bool DeviceInfo::atrament() const
{
#ifdef BRULION_HAS_ATRAMENT_EDITOR
    return true;
#else
    return false;
#endif
}

namespace {

/// The item of the topmost popup that takes the keyboard focus shown in `item`'s window, or null.
QQuickItem *shownFocusPopupItem(QQuickItem *item)
{
    QQuickWindow *window = item ? item->window() : nullptr;
    if (!window)
        return nullptr;
    // Shown popups have their items in the window's overlay (QQuickOverlay, a child of the root
    // item); the popup is the item's QObject parent (a toast host there is no popup). The overlay's
    // children are in stacking order: the last one found is on top.
    QQuickItem *found = nullptr;
    const QList<QQuickItem *> rootChildren = window->contentItem()->childItems();
    for (QQuickItem *overlay : rootChildren) {
        if (!overlay->inherits("QQuickOverlay"))
            continue;
        QList<QQuickItem *> shown = overlay->childItems();
        std::ranges::stable_sort(shown, {}, &QQuickItem::z);
        for (QQuickItem *popupItem : std::as_const(shown)) {
            const QObject *popup = popupItem->parent();
            if (popupItem->isVisible() && popup && popup->inherits("QQuickPopup")
                && popup->property("focus").toBool())
                found = popupItem;
        }
    }
    return found;
}

} // namespace

bool DeviceInfo::focusPopupShown(QQuickItem *item) const
{
    return shownFocusPopupItem(item) != nullptr;
}

bool DeviceInfo::focusShownPopup(QQuickItem *item) const
{
    QQuickItem *popupItem = shownFocusPopupItem(item);
    if (!popupItem)
        return false;
    // (The popup's item is a focus scope: the field that had the focus inside it gets it again.)
    if (!popupItem->hasActiveFocus())
        popupItem->forceActiveFocus(Qt::PopupFocusReason);
    return true;
}

} // namespace brulion::ui
