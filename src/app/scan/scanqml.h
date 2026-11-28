// QML registration of the photo and scan area (library brulion_scan, scan/area.cmake) in the app's
// QML module "Brulion" (the src/app/ui pattern: the classes know nothing about QML):
//
//   ScanSession  creatable — ScanSession { id: scan }: one scan of one or more pages
//                (qml/scan/ScanView.qml)
#pragma once

#include "scansession.h"

#include <QtQml/qqmlregistration.h>

namespace brulion::scan {

struct ScanSessionForeign {
    Q_GADGET
    QML_FOREIGN(brulion::scan::ScanSession)
    QML_NAMED_ELEMENT(ScanSession)
};

} // namespace brulion::scan
