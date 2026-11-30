#include "io/papersize.h"

namespace brulion::io {

using namespace Qt::StringLiterals;

PaperSize paperSizeFor(const QLocale &locale)
{
    switch (locale.territory()) {
    case QLocale::UnitedStates:
    case QLocale::Canada:
    case QLocale::Mexico:
    case QLocale::Philippines:
    case QLocale::Chile:
    case QLocale::Colombia:
    case QLocale::Venezuela:
    case QLocale::CostaRica:
    case QLocale::Guatemala:
    case QLocale::ElSalvador:
    case QLocale::PuertoRico:
    case QLocale::DominicanRepublic: return PaperSize::Letter;
    default: return PaperSize::A4;
    }
}

QString paperSizeId(PaperSize size)
{
    return size == PaperSize::Letter ? u"letter"_s : u"a4"_s;
}

PaperSize paperSizeFromId(QStringView id)
{
    return id.compare(u"letter", Qt::CaseInsensitive) == 0 ? PaperSize::Letter : PaperSize::A4;
}

} // namespace brulion::io
