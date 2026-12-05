#include "bridge/logsink.h"

#include "log/categories.h"
#include "log/logger.h"

#include <QByteArray>
#include <QLoggingCategory>
#include <QMutex>
#include <QString>

#include <map>
#include <memory>

namespace brulion::rs::log {

namespace {

/// A category made for a name Rust uses (QLoggingCategory keeps the pointer to its name).
struct OwnCategory {
    explicit OwnCategory(QByteArray categoryName) : name(std::move(categoryName)), category(name.constData()) { }
    QByteArray name;
    QLoggingCategory category;
};

/// The category named `name`: Brulion's own where it has one (log/categories.h, one object per
/// name), else one made once and kept for the process's life.
const QLoggingCategory &categoryFor(rust::Str name)
{
    const QByteArray key(name.data(), qsizetype(name.size()));
    using namespace brulion::logging;
    for (const QLoggingCategory *known :
         {&lcApp(), &lcSync(), &lcNet(), &lcVault(), &lcIndex(), &lcReminders(), &lcIo(), &lcPlatform()}) {
        if (key == known->categoryName())
            return *known;
    }
    static QMutex mutex;
    static std::map<QByteArray, std::unique_ptr<OwnCategory>> made;
    const QMutexLocker locker(&mutex);
    std::unique_ptr<OwnCategory> &slot = made[key];
    if (!slot)
        slot = std::make_unique<OwnCategory>(key);
    return slot->category;
}

QString text(rust::Str message)
{
    return QString::fromUtf8(message.data(), qsizetype(message.size()));
}

} // namespace

bool log_enabled(std::uint8_t level, rust::Str category)
{
    const QLoggingCategory &c = categoryFor(category);
    switch (level) {
    case 1: return c.isCriticalEnabled();
    case 2: return c.isWarningEnabled();
    case 3: return c.isInfoEnabled();
    default: return c.isDebugEnabled();
    }
}

void log_write(std::uint8_t level, rust::Str category, rust::Str message)
{
    const QLoggingCategory &c = categoryFor(category);
    switch (level) {
    case 1: qCCritical(c).noquote() << text(message); break;
    case 2: qCWarning(c).noquote() << text(message); break;
    case 3: qCInfo(c).noquote() << text(message); break;
    default: qCDebug(c).noquote() << text(message); break;
    }
}

void log_panic(rust::Str message)
{
    qCCritical(categoryFor(rust::Str("brulion.rust"))).noquote() << text(message);
    if (logging::Logger *logger = logging::Logger::instance())
        logger->flush();
}

} // namespace brulion::rs::log
