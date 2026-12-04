#include "bridge/translate.h"

#include <QByteArray>
#include <QCoreApplication>

namespace brulion::rs::tr {

rust::String qt_translate(rust::Str context, rust::Str text, rust::Str disambiguation)
{
    // QCoreApplication::translate takes NUL-terminated strings; a rust::Str is not.
    const QByteArray c(context.data(), qsizetype(context.size()));
    const QByteArray t(text.data(), qsizetype(text.size()));
    const QByteArray d(disambiguation.data(), qsizetype(disambiguation.size()));
    // A text with NUL in it cannot be looked up (nor written in a catalog): it stays as it is.
    if (c.contains('\0') || t.contains('\0') || d.contains('\0'))
        return rust::String(text.data(), text.size());
    const QByteArray translated =
            QCoreApplication::translate(c.constData(), t.constData(), d.isEmpty() ? nullptr : d.constData()).toUtf8();
    return rust::String(translated.constData(), std::size_t(translated.size()));
}

} // namespace brulion::rs::tr
