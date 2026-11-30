// VimSourceText — what a VimSession needs of source mode's text as a Vim buffer: the QML editor's
// VimSourceBuffer over its TextEdit; none where nothing edits the source as text (the editor drawn
// by Atrament). The session gives it its callbacks (attachSource) and the lines a screen shows,
// and shows its visual block. Its own header so the session is the editor's model's, without Qt
// Quick (docs/ATRAMENT.md "M5, step 2").
#pragma once

#include "vim/vim.h"

#include <QList>

#include <functional>

namespace brulion::editor {

class VimSourceText : public vim::Buffer {
public:
    std::function<void(vim::Mode mode)> onMode;
    std::function<void(bool force)> onQuit;
    std::function<bool()> onSave;
    std::function<void(int position, vim::ScrollTo where)> onScroll;
    /// The text positions of the view's first and last lines (H M L); false when not known.
    std::function<bool(int &first, int &last)> onView;

    virtual void setPageLines(int lines) = 0;
    /// Vim's visual block while shown: the text positions [from, to) of each of its lines, one
    /// after another.
    virtual QList<int> blockSelection() const = 0;
};

} // namespace brulion::editor
