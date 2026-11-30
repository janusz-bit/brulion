#pragma once
// What the drag and drop tests on a real display (sway, Xvfb) share: a window's drag callbacks
// logged, answering as an element under the point would; the dragged data with Polish letters.
#include "ui/platform.h"

#include <QDir>
#include <QStringList>

#include <string>
#include <vector>

namespace brulion::atrament::test {

struct DragLog {
    int entered = 0;
    int moved = 0;
    int left = 0;
    int dropped = 0;
    DragOffer offer;
    DragData data;
    DropAction action = DropAction::None;
    Point at;
    DropAction answer = DropAction::Copy; // what the element under the point would do
    bool take = true;                     // whether it takes the drop
    // As the drag's origin: its ends and the last one's action.
    int ended = 0;
    DropAction endedWith = DropAction::None;
};

// The file descriptors this process has open (a drop's pipes closed after it: as many as before).
inline int openFds()
{
    return int(QDir(QStringLiteral("/proc/self/fd")).entryList(QDir::NoDotAndDotDot | QDir::System).size());
}

// The window's drag callbacks log into `log` (its other callbacks kept).
inline void logDrags(PlatformWindow &host, DragLog &log)
{
    PlatformWindow::Callbacks cb = host.callbacks();
    cb.dragEntered = [&log](Point at, const DragOffer &offer) {
        ++log.entered;
        log.offer = offer;
        log.at = at;
        return log.answer;
    };
    cb.dragMoved = [&log](Point at) {
        ++log.moved;
        log.at = at;
        return log.answer;
    };
    cb.dragLeft = [&log] { ++log.left; };
    cb.dragEnded = [&log](DropAction action) {
        ++log.ended;
        log.endedWith = action;
    };
    cb.dropped = [&log](Point at, const DragData &data, DropAction action) {
        ++log.dropped;
        log.at = at;
        log.data = data;
        log.action = action;
        return log.take;
    };
    host.setCallbacks(std::move(cb));
}

inline DragData draggedPolish()
{
    DragData d;
    d.texts = {{"text/plain", u"przeciągnięty tekst: żółć"}};
    d.files = {"/tmp/zażółć gęślą.txt"};
    return d;
}

inline QStringList qtList(const std::vector<std::string> &v)
{
    QStringList out;
    for (const std::string &s : v)
        out << QString::fromStdString(s);
    return out;
}

} // namespace brulion::atrament::test
