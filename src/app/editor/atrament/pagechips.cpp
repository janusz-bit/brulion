// PageView's reminder chips while a block is edited (docs/ATRAMENT.md "The block editor in Atrament
// (M2)", step 2; InlineEditor.qml's chips over MarkdownHighlighter::reminderChips): every ⏰ / ⏰!
// token the highlighter's rules find in the edited text (markdownstyles.h's LineChip, labelled by
// markdown::reminderChipLabel()) is an inline object of the field's spans — its room the width of
// its words ("⏰ jutro 18:00") in the field's font, the pill of the rendered chip's colours drawn
// 2 px beyond it on each side, the words on the line's baseline — while the text keeps the token
// byte for byte. The caret treats it as one unit (TextInput's caret stops; a caret put inside goes
// to its end); a click opens the reminder's dialog, a right-click or a finger held on it its menu,
// neither moving the caret.
#include "pageview.h"

#include "blocklistmodel.h"
#include "editorhost.h"
#include "pagecontroller.h"
#include "text/fonts.h"
#include "text/textlayout.h"
#include "text/textsystem.h"

#include <algorithm>

namespace brulion::editor::atr {

namespace at = brulion::atrament;
using namespace Qt::StringLiterals;

namespace {

// How far the pill reaches beyond the chip's room on each side (InlineEditor.chipPadding).
constexpr float kChipPadding = 2;
// The size the chip's words are measured at (its room is in ems of the field's font).
constexpr float kMeasureSize = 16;

std::shared_ptr<const at::TextLayout> labelLayout(at::App &app, std::u16string_view label, const std::u16string &family,
                                                  float size)
{
    at::TextStyle style;
    style.fontFamily = family;
    style.fontSize = size;
    at::FontRun run;
    run.face = at::resolveFace(app, style);
    run.fontSize = size;
    run.length = int(label.size());
    return app.textSystem().layout(label, std::span<const at::FontRun>(&run, 1), at::ParagraphStyle{});
}

// The chip a caret at `offset` is strictly inside (none: null).
const LineChip *chipAround(const std::vector<LineChip> &chips, int offset)
{
    const auto it = std::find_if(chips.begin(), chips.end(),
                                 [offset](const LineChip &c) { return offset > c.from && offset < c.to; });
    return it != chips.end() ? &*it : nullptr;
}

// The selection `sel` snapped out of `chip`: a caret to the chip's end (where it is drawn); a
// selection's moving end over the whole chip, away from its anchor (InlineEditor.chipSnap()).
at::InputHandler::Selection snapped(at::InputHandler::Selection sel, const LineChip &chip)
{
    const int focus = sel.anchor <= sel.focus ? chip.to : chip.from;
    return {sel.anchor == sel.focus ? focus : sel.anchor, focus};
}

} // namespace

void PageView::setReminderChips(bool on, at::Context<PageView> &cx)
{
    if (m_reminderChips == on)
        return;
    m_reminderChips = on;
    applyEditStyler(cx);
    applyCellStyler(cx);
    cx.notify();
}

EditStyler::Extras PageView::chipExtras() const
{
    EditStyler::Extras extras;
    extras.chips = m_reminderChips;
    if (m_controller) {
        extras.chipLocale = m_controller->locale() == u"en" ? dates::UiLocale::English : dates::UiLocale::Polish;
        extras.chipToday = m_model ? m_model->today() : QDate();
    }
    return extras;
}

std::vector<at::TextSpan> PageView::highlighted(std::u16string_view text, MarkdownMode mode, bool luau,
                                                EditStyler::Extras *extras) const
{
    if (m_styles)
        return m_styles->spans(text, mode, luau, extras);
    std::vector<at::TextSpan> spans;
    if (m_editStyler && mode != MarkdownMode::Code)
        spans = m_editStyler(text);
    if (extras) {
        // The lines' prose and chips by the same rules, without a palette's colours.
        static const EditStyler plain(QVariantMap{}, std::u16string());
        (void)plain.spans(text, mode, luau, extras);
    }
    return spans;
}

void PageView::appendEditChips(ChipField field, const std::vector<LineChip> &chips, std::vector<at::TextSpan> &spans)
{
    chipsOf(field).chips = chips;
    if (chips.empty() || !m_app)
        return;
    at::App *app = m_app;
    const at::EntityId self = m_selfId;
    const std::u16string family = m_palette.bodyFamily;
    at::TextStyle measured;
    measured.fontFamily = family;
    measured.fontSize = kMeasureSize;
    const at::FontMetrics metrics = app->textSystem().fonts().metrics(at::resolveFace(*app, measured));
    for (const LineChip &chip : chips) {
        const std::u16string label(u16View(chip.label));
        const auto measure = labelLayout(*app, label, family, kMeasureSize);
        at::InlineObject object;
        object.size = at::InlineObjectSize{measure->size().width / kMeasureSize, metrics.ascent, metrics.descent, true};
        const at::Color background = m_styles ? m_styles->chipBackground(chip.alarm) : at::rgba(0xf2b33d38);
        const at::Color ink = m_styles ? m_styles->chipText(chip.alarm) : at::rgb(0x7a4f00);
        object.paint = [app, label, family, background, ink](const at::InlineObjectPaint &p, at::Window &w) {
            // The pill around the room (RichTextPills' radius: half its height), then the words.
            const at::Rect pill = at::Rect::fromXYWH(p.bounds.left() - kChipPadding, p.bounds.top(),
                                                     p.bounds.width() + 2 * kChipPadding, p.bounds.height());
            w.paintQuad(pill, at::Background::solid(background), {}, at::transparent(),
                        at::Corners::all(pill.height() / 2));
            const auto words = labelLayout(*app, label, family, p.fontSize > 0 ? p.fontSize : kMeasureSize);
            if (words->lines().empty())
                return;
            const at::TextPaintStyle style{ink, std::nullopt, false, std::nullopt};
            w.paintText(*words, at::Point{p.bounds.left(), p.baseline - words->lines().front().baseline},
                        std::span<const at::TextPaintStyle>(&style, 1));
        };
        const int from = chip.from;
        const int to = chip.to;
        object.onClick = [app, self, field, from, to](const at::ClickEvent &click, at::Rect, at::Window &) {
            const bool menu = click.up.button == at::MouseButton::Right;
            const at::Point where = click.up.position;
            app->updateEntity<PageView>(self, [&](PageView &v, at::Context<PageView> &c) {
                v.chipActivated(field, from, to, menu, where, c);
            });
        };
        object.onLongPress = [app, self, field, from, to](at::Point where, at::Rect, at::Window &) {
            app->updateEntity<PageView>(self, [&](PageView &v, at::Context<PageView> &c) {
                v.chipActivated(field, from, to, true, where, c);
            });
        };
        spans.push_back(at::TextSpan{at::Range{from, to}, {}, std::move(object)});
    }
}

void PageView::chipActivated(ChipField field, int from, int to, bool menu, at::Point where, at::Context<PageView> &cx)
{
    if (field == ChipField::Cell) {
        // The cell left first (its text is the page's cell: the dialog or the menu rewrites the
        // token there), then asked as the cell's rendered chip asks.
        const TableCell cell = editedCell();
        const auto &ask = menu ? onCellLinkMenu : onCellLink;
        if (!ask)
            return;
        stopEditingCell(cx);
        ask(cell.row, cell.tableRow, cell.column, u"date:%1-%2"_s.arg(from).arg(to), where);
        return;
    }
    const int row = editedRow();
    if (row < 0 || !onReminderChip)
        return;
    // A word the keyboard is still composing becomes text first (the dialog or the menu rewrites
    // the block's text).
    commitComposition(cx);
    onReminderChip(row, from, to, menu, where);
}

std::optional<at::Rect> PageView::cellChipBounds(int index) const
{
    if (!m_cellInput || !m_app || index < 0 || std::size_t(index) >= m_cellChips.chips.size())
        return std::nullopt;
    const at::TextInput &field = m_cellInput->read(*m_app);
    const at::TextLayout *layout = field.layout();
    if (!layout)
        return std::nullopt;
    const int from = m_cellChips.chips[std::size_t(index)].from;
    const auto boxes = layout->inlineBoxes();
    const auto it =
            std::find_if(boxes.begin(), boxes.end(), [from](const at::PlacedInlineBox &b) { return b.start == from; });
    return it != boxes.end() ? std::optional(it->bounds.translated(field.bounds().value_or(at::Rect{}).origin))
                             : std::nullopt;
}

void PageView::findChips(FieldChips &found, std::u16string_view text) const
{
    EditStyler::Extras extras = chipExtras();
    static const EditStyler plain(QVariantMap{}, std::u16string());
    (void)plain.spans(text, MarkdownMode::Inline, false, &extras);
    found.chips = std::move(extras.chipsFound);
    found.text.assign(text);
}

bool PageView::snapCaretOutOfChips(ChipField field, at::Context<PageView> &cx)
{
    const std::optional<at::Entity<at::TextInput>> &entity = field == ChipField::Cell ? m_cellInput : m_input;
    FieldChips &found = chipsOf(field);
    if (!entity || !found.on || entity->read(cx.app()).markedRange())
        return false;
    const at::TextInput &input = entity->read(cx.app());
    if (input.text() != found.text)
        findChips(found, input.text()); // (it came from the controller, or was typed)
    const LineChip *chip = chipAround(found.chips, input.selection().focus);
    if (!chip)
        return false;
    const at::InputHandler::Selection to = snapped(input.selection(), *chip);
    entity->update(cx.app(),
                   [&to](at::TextInput &t, at::Context<at::TextInput> &c) { t.setSelection(to.anchor, to.focus, c); });
    return true;
}

} // namespace brulion::editor::atr
