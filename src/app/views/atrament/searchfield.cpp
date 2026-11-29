#include "searchfield.h"

#include "lookmap.h"
#include "pageicons.h"
#include "renderedspans.h"

#include <QCoreApplication>

namespace brulion::views::atr {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;
using editor::atr::u16View;

namespace {

constexpr ColorField<SearchFieldLook> kColors[] = {
        {"background", &SearchFieldLook::background}, {"text", &SearchFieldLook::text},
        {"muted", &SearchFieldLook::muted},           {"border", &SearchFieldLook::border},
        {"focusRing", &SearchFieldLook::focusRing},   {"caret", &SearchFieldLook::caret},
        {"selection", &SearchFieldLook::selection}};
constexpr SizeField<SearchFieldLook> kSizes[] = {{"textSize", &SearchFieldLook::textSize},
                                                 {"height", &SearchFieldLook::height},
                                                 {"radius", &SearchFieldLook::radius}};

// The look's words beyond its colours and sizes: the placeholder, the name, the query shown.
constexpr std::pair<const char *, QString SearchFieldLook::*> kWords[] = {
        {"placeholder", &SearchFieldLook::placeholder},
        {"label", &SearchFieldLook::label},
        {"query", &SearchFieldLook::query}};

SearchFieldLook withWords(SearchFieldLook look, const QVariantMap &map)
{
    for (const auto &[key, field] : kWords)
        look.*field = map.value(QString::fromLatin1(key)).toString();
    return look;
}

QString qstr(std::u16string_view s)
{
    return QString(reinterpret_cast<const QChar *>(s.data()), qsizetype(s.size()));
}

// The keys that ask the view: ↓ ↑ PageDown PageUp (`move` by), Enter / Ctrl+Enter (`accept`).
struct FieldKey {
    std::u16string_view key;
    const char16_t *action;
    int by;
    bool newTab;
};
constexpr FieldKey kKeys[] = {{u"down", u"move", 1, false},     {u"up", u"move", -1, false},
                              {u"pagedown", u"move", 8, false}, {u"pageup", u"move", -8, false},
                              {u"enter", u"accept", 0, false},  {u"ctrl-enter", u"accept", 0, true}};

} // namespace

SearchFieldLook SearchFieldLook::fromMap(const QVariantMap &look)
{
    return withWords(lookFrom(look, kColors, kSizes), look);
}

SearchFieldView::Part SearchFieldView::partNamed(const QString &name)
{
    return partByName(name, {{u"clear"_s, Part::Clear}}, Part::Field);
}

SearchFieldView::SearchFieldView(at::Context<SearchFieldView> &cx, QObject *) : m_id(cx.entityId())
{
    at::TextInputOptions options;
    options.caretColor = m_look.caret;
    options.selectionColor = m_look.selection;
    m_input = cx.newEntity<at::TextInput>(std::move(options));
    m_changed =
            cx.subscribe<at::TextInput::Changed>(m_input, [](SearchFieldView &v, const at::TextInput::Changed &,
                                                             at::Context<SearchFieldView> &c) { v.textChanged(c); });
}

void SearchFieldView::setLook(SearchFieldLook look, at::Context<SearchFieldView> &cx)
{
    m_look = std::move(look);
    const QString placeholder = m_look.placeholder, label = m_look.label;
    m_input.update(cx.app(), [&](at::TextInput &t, at::Context<at::TextInput> &c) {
        t.setColors(m_look.caret, m_look.selection, c);
        t.setPlaceholder(u16View(placeholder), c);
        t.setLabel(u16View(label), c);
    });
    // (The host's query into the field — a recent search, a route — never told back.)
    if (m_look.query != qstr(m_input.read(cx.app()).text()) && !m_input.read(cx.app()).markedRange()) {
        m_told = m_look.query;
        setText(m_look.query, cx);
    }
    cx.notify();
}

// What the field holds now, told when it changed (not while a word is being composed).
void SearchFieldView::textChanged(at::Context<SearchFieldView> &cx)
{
    const at::TextInput &input = m_input.read(cx.app());
    cx.notify(); // (the clear button)
    if (input.markedRange())
        return;
    const QString text = qstr(input.text());
    if (text == m_told)
        return;
    m_told = text;
    act(u"text"_s, {{u"text"_s, text}});
}

void SearchFieldView::setText(const QString &text, at::Context<SearchFieldView> &cx)
{
    const std::u16string value(u16View(text));
    m_input.update(cx.app(), [&value](at::TextInput &t, at::Context<at::TextInput> &c) {
        t.setText(value, c); // (the caret at its end)
    });
}

bool SearchFieldView::keyDown(const at::Keystroke &k, at::Context<SearchFieldView> &cx)
{
    if (m_input.read(cx.app()).markedRange())
        return false; // (the input method's keys)
    const std::u16string name = k.toString();
    for (const FieldKey &f : kKeys)
        if (name == f.key) {
            act(QString::fromUtf16(f.action),
                f.by ? QVariantMap{{u"by"_s, f.by}} : QVariantMap{{u"newTab"_s, f.newTab}});
            return true;
        }
    if (name != u"escape")
        return false;
    // Escape: the text cleared, or in an empty field the view's own Escape.
    if (m_input.read(cx.app()).text().empty())
        act(u"escape"_s, {});
    else
        setText(QString(), cx);
    return true;
}

void SearchFieldView::act(const QString &action, const QVariantMap &args) const
{
    if (onAction)
        onAction(action, args);
}

at::AnyElement SearchFieldView::render(at::Window &window, at::Context<SearchFieldView> &cx)
{
    m_parts.clear();
    // (The field keeps its window's focus: the item's keys and input method are its own.)
    const at::TextInput &input = m_input.read(cx.app());
    if (!input.focusHandle().isFocused(window))
        input.focusHandle().focus(window);
    const bool empty = input.text().empty();
    const at::EntityId id = m_id;
    const QString clear = QCoreApplication::translate("BSearchField", "Clear");
    return at::div()
            .sizeFull()
            .flexRow()
            .itemsCenter()
            .gap(8)
            .px(12)
            .h(m_look.height)
            .bg(m_look.background)
            .border(1)
            .borderColor(m_look.focusRing)
            .rounded(m_look.radius)
            .textSize(m_look.textSize)
            .textColor(m_look.text)
            .when(!m_look.uiFamily.empty(), [this](at::Div &&d) { return std::move(d).fontFamily(m_look.uiFamily); })
            .captureKeyDown([id](const at::KeyDownEvent &e, at::Window &w, at::App &a) {
                bool handled = false;
                a.updateEntity<SearchFieldView>(id, [&](SearchFieldView &v, at::Context<SearchFieldView> &c) {
                    handled = v.keyDown(e.keystroke, c);
                });
                if (handled)
                    w.stopPropagation();
            })
            .child(editor::atr::iconElement(u"search"_s, 16, m_look.muted))
            .child(at::div().flex1().minW(0).relative().child(m_input).child(m_parts.tracker(0, Part::Field, true)))
            .when(!empty, [this, id, &clear](at::Div &&d) {
                return std::move(d).child(at::div()
                                                  .relative()
                                                  .size(24)
                                                  .flexRow()
                                                  .itemsCenter()
                                                  .justifyCenter()
                                                  .roundedFull()
                                                  .cursorPointer()
                                                  .role(at::Role::Button)
                                                  .ariaLabel(u16View(clear))
                                                  .textColor(m_look.muted)
                                                  .child(at::text(u"×"))
                                                  .child(m_parts.tracker(0, Part::Clear, false))
                                                  .onClick([id](const at::ClickEvent &, at::Window &, at::App &a) {
                                                      a.updateEntity<SearchFieldView>(
                                                              id,
                                                              [](SearchFieldView &v, at::Context<SearchFieldView> &c) {
                                                                  v.setText(QString(), c);
                                                              });
                                                  }));
            });
}

} // namespace brulion::views::atr
