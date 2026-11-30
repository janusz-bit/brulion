// QmlVimSession — the QML type VimSession (editorforeign.h): VimSession with source mode's TextEdit
// (SourceEditor sets `sourceEdit` while it exists) as its source text, through VimSourceBuffer.
// The session itself is the editor's model's (no Qt Quick: docs/ATRAMENT.md "M5, step 2").
#pragma once

#include "vimsession.h"
#include "vimsourcebuffer.h"

#include <QPointer>
#include <QQuickItem>

namespace brulion::editor {

class QmlVimSession : public VimSession {
    Q_OBJECT
    /// Source mode's TextEdit (SourceEditor sets it while it exists).
    Q_PROPERTY(QQuickItem *sourceEdit READ sourceEdit WRITE setSourceEdit NOTIFY sourceEditChanged FINAL)
public:
    explicit QmlVimSession(QObject *parent = nullptr) : VimSession(parent) { attachSource(&m_buffer); }
    // (The buffer goes before the session: the engine must not reach it after.)
    ~QmlVimSession() override { attachSource(nullptr); }

    QQuickItem *sourceEdit() const { return m_edit; }
    void setSourceEdit(QQuickItem *edit)
    {
        if (m_edit == edit)
            return;
        m_edit = edit;
        m_buffer.setEdit(edit);
        setSourceShown(edit != nullptr);
        Q_EMIT sourceEditChanged();
    }
    // Tests.
    VimSourceBuffer *sourceBuffer() { return &m_buffer; }

Q_SIGNALS:
    void sourceEditChanged();

private:
    VimSourceBuffer m_buffer;
    QPointer<QQuickItem> m_edit;
};

} // namespace brulion::editor
