// SearchFieldView — the Search view's field drawn by Atrament (docs/ATRAMENT.md "The views in
// Atrament (M3)", Search, the field): BSearchField's search icon, one TextInput (the placeholder
// and the name for screen readers from the look) and its clear button while it has text. The field
// keeps its window's focus, so the AtramentView's Qt focus (and the input method) is the field's.
//
// The view does nothing itself: what is typed is told as `onAction("text", {text})` (committed
// text only: a word an input method composes once it is committed), ↓ ↑ PageDown PageUp as
// `move` {by: ±1, ±8}, Enter as `accept` {newTab} (Ctrl+Enter: true), Escape clears the text or,
// in an empty field, asks `escape`. The look's `query` (the text the host shows) is put into the
// field when it differs, never told back.
#pragma once

#include "partrecorder.h"
#include "ui/atrament.h"

#include <QObject>
#include <QString>
#include <QVariantMap>

#include <functional>
#include <optional>
#include <string>

namespace brulion::views::atr {

struct SearchFieldLook {
    atrament::Color background = atrament::rgb(0xffffff); // Theme.bgElevated
    atrament::Color text = atrament::rgb(0x1f2328);
    atrament::Color muted = atrament::rgb(0x6e7781);
    atrament::Color border = atrament::rgba(0x8c959f59);
    atrament::Color focusRing = atrament::rgb(0x3b5bdb);
    atrament::Color caret = atrament::rgb(0x3b5bdb);
    atrament::Color selection = atrament::rgba(0x3b5bdb40);
    float textSize = 15;
    float height = 40;
    float radius = 10;
    std::u16string uiFamily;
    QString placeholder; // "Search in all notes…"
    QString label;       // "Search"
    QString query;       // the text the host shows
    // From AtramentView.viewLook: the colours and sizes above by name, uiFamily, placeholder,
    // label, query.
    static SearchFieldLook fromMap(const QVariantMap &look);
};

class SearchFieldView {
public:
    using Look = SearchFieldLook;
    enum class Part { Field, Clear };
    static Part partNamed(const QString &name);

    // (`model`: none — AtramentView's model-less kind.)
    SearchFieldView(atrament::Context<SearchFieldView> &cx, QObject *model);
    SearchFieldView(const SearchFieldView &) = delete;
    SearchFieldView &operator=(const SearchFieldView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<SearchFieldView> &cx);
    void setLook(SearchFieldLook look, atrament::Context<SearchFieldView> &cx);
    const SearchFieldLook &look() const { return m_look; }
    const atrament::Entity<atrament::TextInput> &input() const { return m_input; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;

    // AtramentView's views: where a part was drawn (row 0), no rows.
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }
    int currentRow() const { return -1; }
    void revealRow(int, atrament::Context<SearchFieldView> &) { }

private:
    void textChanged(atrament::Context<SearchFieldView> &cx);
    bool keyDown(const atrament::Keystroke &k, atrament::Context<SearchFieldView> &cx);
    void setText(const QString &text, atrament::Context<SearchFieldView> &cx);
    void act(const QString &action, const QVariantMap &args) const;

    atrament::EntityId m_id;
    atrament::Entity<atrament::TextInput> m_input;
    atrament::Subscription m_changed;
    SearchFieldLook m_look;
    QString m_told; // the text last told or given (no echo)
    PartRecorder<Part> m_parts;
};

} // namespace brulion::views::atr
