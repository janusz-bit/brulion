// RenderedTextRef — a shared, immutable markdown::RenderedText as a value (BlockListModel's
// `renderedText` role, RenderedTextItem's property, the Atrament editor's rows): copied by pointer,
// compared by content. Its own header so the editor's model and PageView reach it without the Qt
// Quick item that paints it (docs/ATRAMENT.md "M5, step 2").
#pragma once

#include "markdown/renderedtext.h"

#include <QObject>
#include <QString>

#include <memory>

namespace brulion::editor {

/// A shared, immutable RenderedText as a QML value (`renderedText`): copied by pointer.
struct RenderedTextRef {
    Q_GADGET
    /// The item can draw it (markdown::RenderedText::drawable); false for none.
    Q_PROPERTY(bool drawable READ drawable FINAL)
    /// The shown text (plain).
    Q_PROPERTY(QString text READ text FINAL)
    Q_PROPERTY(bool isNull READ isNull FINAL)
public:
    std::shared_ptr<const markdown::RenderedText> d;
    bool drawable() const { return d && d->valid && d->drawable; }
    QString text() const { return d ? d->text : QString(); }
    bool isNull() const { return !d; }
    bool operator==(const RenderedTextRef &other) const { return d == other.d || (d && other.d && *d == *other.d); }
};

} // namespace brulion::editor
