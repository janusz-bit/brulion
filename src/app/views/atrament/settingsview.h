// SettingsView — a group of SettingsView.qml's setting rows drawn by Atrament (docs/ATRAMENT.md
// "The views in Atrament (M3)", step 9): the heading, a note and a card of rows, each a title, a
// description and its control at the end — a switch (the whole row), a choice of segments, a
// button — or a heading row titling the rows after it. AtramentView's model-less kind "settings":
// the look's map is all it is given, the rows parsed once as they come in (SettingRow::fromMap).
//
// The view does nothing itself: a control asks through `onAction` — `toggle` {key, on} (a check box
// of several: {key, value, on}), `choose` {key, value, x, y} (the option's value, the pointer's
// place), `click` {key, x, y} (an extra's: {key, row, x, y}), `move` {key, value, by} (an item of a list in order),
// `slot` {key, index, x, y} (a button of a row of them: its menu at the pointer) — and the host gives the new rows; a
// control reached by Tab asks `reveal` {top, bottom} (its row in the group: the page scrolls); a text field's editing
// finished (Enter, the focus elsewhere) asks `edit` {key, text}. Tab / Shift+Tab move between the controls. Its height
// (the rows') is told through `onContentHeight`, so the host's item is as tall.
#pragma once

#include "partrecorder.h"
#include "ui/atrament.h"
#include "ui/controls.h"

#include <QObject>
#include <QString>
#include <QVariantList>
#include <QVariantMap>

#include <functional>
#include <map>
#include <optional>
#include <string>
#include <variant>
#include <vector>

namespace brulion::views::atr {

// A row's control (none: a heading row, titling the rows after it; or a row of words only).
struct SettingHeading { };
struct SettingWords {
    bool danger = false; // its words in the error's colour (a backup that failed)
};
struct SettingSwitch {
    bool on = false;
    QString icon; // before its words ("": none)
};
struct SettingChoice {
    std::vector<std::u16string> options; // the segments' words
    std::vector<QString> icons;          // each one's icon before its word ("": none)
    QVariantList values;                 // what each one sets
    int selected = -1;                   // the row's value among them (−1: none)
};
// Round colour buttons (the accent's presets, "Custom…"): BColorSwatch's.
struct SettingSwatch {
    QVariant value;
    std::optional<atrament::Color> colour; // none: `icon` on the sunken surface ("Custom…" without one)
    QString label;                         // the radio button's name
    QString icon;
};
struct SettingSwatches {
    std::vector<SettingSwatch> options;
    int selected = -1;
};
// BButton's variants: framed on the card (the default, also for a word none has), without a frame,
// on the accent, a destructive action (its words in the error's colour on its tint: Unpair).
enum class ButtonVariant { Secondary, Ghost, Primary, Danger };
ButtonVariant buttonVariantNamed(const QString &word); // "secondary", "ghost", "primary", "danger"
struct SettingButton {
    QString text;
    QString icon; // a page icon's name ("": none)
    ButtonVariant variant = ButtonVariant::Secondary;
};
// The Layout group's rows: what each holds stands below its words.
// Check boxes (the sidebar's entries): each its value, words and state.
struct SettingCheck {
    QVariant value;
    QString text;
    bool checked = false;
};
struct SettingChecks {
    std::vector<SettingCheck> options;
    // In one line, wrapping (a device's scopes: Settings → AI → Devices; compact: a column of
    // touch-high rows with nothing between them) instead of two columns.
    bool inLine = false;
};
// An item of a list in order (the sidebar's sections) or of a row of buttons (the bottom
// navigation's slots).
struct SettingItem {
    QVariant value;
    QString text;
    QString icon;
    static SettingItem fromMap(const QVariantMap &item); // {value, text, icon}
};
struct SettingOrder {
    std::vector<SettingItem> items;
};
struct SettingSlots {
    std::vector<SettingItem> items;
};
// A status at a row's end (a permission's "Allowed"): BBadge's pill in its tone.
struct SettingBadge {
    QString text;
    QString tone; // "success" | "warning" (another: neutral)
};
// A shortcut's keys as BKbd's caps ("Ctrl", "K"); `none` (muted) when it has none.
struct SettingKeys {
    std::vector<QString> keys;
    QString none;
};
// A text field (a ConfigField): the host's text, its placeholder and leading icon, the host's error.
struct SettingField {
    QString text;
    QString placeholder;
    QString icon;
    QString error; // "": none
    bool multiline = false; // several lines below the words, as wide as the row; Enter breaks a line
    bool password = false;  // drawn as dots, never copied (an API key)
};
using SettingControl =
        std::variant<SettingHeading, SettingWords, SettingSwitch, SettingChoice, SettingButton, SettingSwatches,
                     SettingChecks, SettingOrder, SettingSlots, SettingField, SettingBadge, SettingKeys>;

// How many swatches `swatchWidth` wide a line holds in `room`: all of them when they fit, else the
// same number on each line (8 in two lines: 4 + 4, not 7 + 1) — ShellSettingRow.evenWrapWidth's.
int swatchesPerLine(int count, float swatchWidth, float room);

// A button after a row's control: icon-only (its button's `text` "": "Choose another font" beside
// the font's choice) or BButton's small one with words in its variant ("Choose ringtone…").
struct SettingExtra {
    QString key;   // what its click asks for
    QString label; // an icon-only one's name for screen readers
    SettingButton button;
    bool disabled = false;                                 // faded, asking nothing
    static SettingExtra fromMap(const QVariantMap &extra); // {key, label, text, icon, variant, disabled}
};

struct SettingRow {
    QString key;
    QString title;
    QString description;
    SettingControl control;
    std::vector<SettingExtra> extras; // after its control
    bool disabled = false;            // drawn faded, asking nothing (a choice, a switch, a button)
    std::optional<float> progress;    // a bar under the row, its share (0–1) filled
    bool busy = false;                // BSpinner at its end, turning
    QString icon;                     // before its title ("": none; a device's kind)
    std::optional<atrament::Color> dot; // before its description (a device's connection)
    // From one of the look's `rows`: {key, title, description, kind} and the kind's own — "switch"
    // {on}, "choice" {options: [{value, text, icon}], value}, "button" {text, icon, variant} (without
    // a title: the button alone), "swatches" {options: [{value, colour, label, icon}], value},
    // "checks" {options: [{value, text}], checked: [values] or unchecked: [values]}, "order" {items:
    // [{value, text, icon}]},
    // "slots" {items: [{value, text, icon}]}, "field" {text, placeholder, icon, error, multiline, password}, "text"
    // (its words only, {tone: "danger"}; its extras at its end), "keys" {keys: [words], none}; any other kind a
    // heading; any kind's `progress` (0–1), `busy`; any kind's `extra` {key, icon, label}: an icon button after it;
    // any kind's `icon` before its title and `dot` (a colour) before its description.
    static SettingRow fromMap(const QVariantMap &row);
};

struct SettingsLook {
    atrament::Color text = atrament::rgb(0x1f2328);         // Theme.fg
    atrament::Color muted = atrament::rgb(0x6e7781);        // Theme.fgMuted
    atrament::Color card = atrament::rgb(0xffffff);         // Theme.bgElevated
    atrament::Color border = atrament::rgb(0xd0d7de);       // the card's: Theme.border
    atrament::Color divider = atrament::rgb(0xeaeef2);      // between rows: Theme.borderSubtle
    atrament::Color focusRing = atrament::rgb(0x3b5bdb);    // Theme.focusRing
    atrament::Color hover = atrament::rgba(0x8c959f1f);     // a button's: Theme.bgHover
    atrament::Color pressed = atrament::rgba(0x8c959f33);   // Theme.bgPressed
    atrament::Color buttonBorder = atrament::rgb(0x8c959f); // Theme.borderStrong
    atrament::Color field = atrament::rgb(0xffffff);        // a text field's: Theme.bgElevated
    atrament::Color danger = atrament::rgb(0xcf222e);       // an error's: Theme.danger
    atrament::Color dangerBg = atrament::rgba(0xcf222e1f);  // a destructive button's tint: Theme.dangerBg
    // A checked box's fill and its mark (BCheckBox's: Theme.link and white; the new look's ink,
    // Theme.primary under Theme.primaryFg — the focus blue is the focus ring's alone).
    atrament::Color checkFill = atrament::rgb(0x3b5bdb);
    atrament::Color checkMark = atrament::rgb(0xffffff);
    atrament::Color successBg = atrament::rgba(0x1a7f3726); // BBadge's tones: Theme.successBg / successText
    atrament::Color successFg = atrament::rgb(0x1a7f37);
    atrament::Color warningBg = atrament::rgba(0x9a670026); // Theme.warningBg / warningText
    atrament::Color warningFg = atrament::rgb(0x9a6700);
    atrament::Color primary = atrament::rgb(0x3b5bdb); // a primary button's: Theme.buttonPrimary, its hover, its press
    atrament::Color primaryHover = atrament::rgb(0x3451c6);
    atrament::Color primaryPressed = atrament::rgb(0x2c46ad);
    atrament::Color onPrimary = atrament::rgb(0xffffff);    // Theme.buttonPrimaryFg
    float textSize = 14;                                    // Theme.textBase
    float smallSize = 12;                                   // Theme.textSm
    float headingSize = 20;                                 // Theme.textXl
    float radius = 8;                                       // Theme.radius
    float cardRadius = 12;                                  // the card's: Theme.radiusLg (BCard)
    float leading = 1.5;                                    // the rows' line height: Theme.lineHeight
    float buttonHeight = 28;                                // Theme.controlHeightSm
    float iconSize = 14;                                    // Theme.iconSizeSm
    bool compact = false;                                   // Theme.compact: a flat card
    std::u16string uiFamily;
    atrament::ControlLook controls; // the switches' and choices' colours (their own keys)
    QString heading;
    QString note;
    std::vector<SettingRow> rows;
    // From AtramentView.viewLook: the colours and sizes above by name, ControlLook's (trackOff,
    // trackOn, knob, band, bandBorder, raised, raisedBorder), compact, touch, uiFamily, heading,
    // note, rows.
    static SettingsLook fromMap(const QVariantMap &look);
};

class SettingsView {
public:
    using Look = SettingsLook;
    // A part of a row the last frame drew: the row, its words, its control, an option of its
    // control (a check box, a slot: `index` from 0).
    struct Part {
        enum Kind { Row, Text, Control, Option } kind = Row;
        int index = 0;
        constexpr Part(Kind k = Row, int i = 0) : kind(k), index(i) { }
        bool operator==(const Part &) const = default;
    };
    // A part by its name: "text", "control", "option 2"; anything else: the row.
    static Part partNamed(const QString &name);

    // (`model`: none — AtramentView's model-less kind.)
    SettingsView(atrament::Context<SettingsView> &cx, QObject *model);
    SettingsView(const SettingsView &) = delete;
    SettingsView &operator=(const SettingsView &) = delete;

    atrament::AnyElement render(atrament::Window &window, atrament::Context<SettingsView> &cx);
    void setLook(SettingsLook look, atrament::Context<SettingsView> &cx);
    const SettingsLook &look() const { return m_look; }

    std::function<void(const QString &action, const QVariantMap &args)> onAction;
    std::function<void(float height)> onContentHeight;

    // AtramentView's views: where a row's parts were drawn; the row whose control has the focus
    // (−1: none) and that control focused.
    std::optional<atrament::Rect> partBounds(int row, Part part) const { return m_parts.bounds(row, part); }
    // The rows drawn in the last frame (each once).
    int drawnRows() const { return m_parts.rows(); }
    int currentRow() const { return m_focusedRow; }
    // The text in row `row`'s field ("" none).
    std::u16string fieldText(int row) const;
    // A field of a password (`key`'s).
    bool isSecret(const QString &key) const;
    void revealRow(int row, atrament::Context<SettingsView> &cx);

private:
    atrament::Div::StyleRefinement focusRingStyle() const;
    void noteFocus(atrament::Window &window);
    atrament::Div card(atrament::Context<SettingsView> &cx);
    atrament::AnyElement rowElement(int row, atrament::Context<SettingsView> &cx);
    atrament::AnyElement control(int row, atrament::Context<SettingsView> &cx);
    atrament::Div button(int row, const SettingButton &b);
    atrament::Div buttonLook(const QString &text, const QString &icon, ButtonVariant variant) const;
    atrament::AnyElement withProgress(int row, atrament::AnyElement element) const;
    atrament::AnyElement spinner() const;
    // What a badge or a shortcut's keys show at the row's end (another kind: none).
    std::optional<atrament::AnyElement> shownElement(const SettingControl &control) const;
    atrament::AnyElement keyCaps(const SettingKeys &k) const;
    atrament::Length fieldWidth(const SettingField &f) const;
    // While a row is busy the view is drawn again every 33 ms (its spinner turns).
    void keepTurning(atrament::Context<SettingsView> &cx);
    atrament::AnyElement checks(int row, const SettingChecks &c, atrament::Context<SettingsView> &cx);
    atrament::AnyElement order(int row, const SettingOrder &o);
    atrament::AnyElement orderItem(int row, int index, const SettingItem &item, int count);
    atrament::AnyElement moveButton(const QString &key, const SettingItem &item, int by, bool enabled);
    atrament::AnyElement slots(int row, const SettingSlots &s);
    atrament::AnyElement below(int row, atrament::AnyElement content);
    atrament::AnyElement fieldElement(int row, const SettingField &f);
    void keepFields(atrament::Context<SettingsView> &cx);
    void finishField(const QString &key);
    bool fieldKey(const atrament::Keystroke &k, atrament::Context<SettingsView> &cx);
    const atrament::FocusHandle &rowFocus(int row) const;
    atrament::Div words(int row);
    atrament::Length textBasis(const SettingControl &control) const;
    std::optional<atrament::AnyElement> heldBelow(int row, atrament::Context<SettingsView> &cx);
    atrament::AnyElement switchRow(int row, const SettingSwitch &sw, atrament::Context<SettingsView> &cx);
    atrament::AnyElement extraButton(const SettingExtra &e, const QString &rowKey);
    atrament::Div withExtras(atrament::Div control, const SettingRow &r);
    atrament::Div choiceControl(int row, const SettingChoice &choice, atrament::Context<SettingsView> &cx);
    atrament::AnyElement badge(const SettingBadge &b) const;
    atrament::AnyElement swatches(int row, const SettingSwatches &s, atrament::Context<SettingsView> &cx);
    atrament::AnyElement swatch(int row, int index, const SettingSwatch &s, bool selected);
    atrament::SegmentIcon choiceIcons(const SettingChoice &choice) const;
    bool tabKey(const atrament::Keystroke &k, atrament::Window &window, atrament::Context<SettingsView> &cx);
    void focusRow(int row, atrament::Window &window, atrament::Context<SettingsView> &cx);
    void tellHeight(float height);
    void act(const QString &action, const QVariantMap &args) const;

    atrament::EntityId m_id;
    SettingsLook m_look;
    std::vector<atrament::FocusHandle> m_focus; // each row's control's (a heading's unused)
    atrament::FocusHandle m_root;
    atrament::Subscription m_turn; // the next frame of a busy row's spinner               // the group's own while no
                                   // control has it (Tab)
    // Each text field row's TextInput, by the row's key (kept while the rows change): the text the
    // host gave it last, whether it had the keys in the last frame.
    struct FieldInput {
        atrament::Entity<atrament::TextInput> input;
        atrament::Subscription submitted;
        QString hostText;
        bool focused = false;
    };
    std::map<QString, FieldInput> m_fields;
    atrament::App *m_app = nullptr; // (the fields' entities read outside a context)
    int m_focusedRow = -1;
    bool m_keysRing = true; // the focus ring shown: the keys moved the focus last, not a press
    float m_toldHeight = -1;
    float m_viewWidth = 0; // the window's, for the swatches' even lines
    PartRecorder<Part> m_parts;
};

} // namespace brulion::views::atr
