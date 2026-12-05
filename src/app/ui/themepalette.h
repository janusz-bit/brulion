// ThemePalette — the colours of Theme.qml that the appearance settings change (Settings →
// Appearance, docs/UI.md "Look & feel"): the surfaces (light "paper" | "white", dark "graphite" —
// the default: layered greys — | "ink", warm charcoal layers with warm text (the "Papier i atrament" look)
// | "black" for OLED screens, the "Nocny" look | "slate"), the accent colour (presets "coral" —
// the default, #ff7a66 in dark and #c4422f in light —, "red" — the logo's margin red —, "blue",
// "green", "teal", "violet", "graphite", or "custom" with any "#rrggbb"),
// and the text colours, kept here so the tests check every one of them on every surface.
// "New look" (AppSettings.newLook, DESIGN.md "Nocny 2"): the looks "nocny2" (dark) and "papier2"
// (light) replace the chosen surfaces and text colours, coral gets the look's own shades, and the
// tokens Theme.qml keeps for itself (danger, focus, selection, chips' tints…) come as the look's
// built-in overrides (newLookTokens(): below a theme page's or an extension's own).
// QML singleton `ThemePalette` (registered by qmlforeign.h); Theme.qml reads the colours from a
// `ThemeColors` object (below: the same map as `ThemePalette.colors(dark, lightSurface, darkSurface,
// accent, customAccent)`, as typed properties for compiled QML).
//
// Contrast (WCAG 2): a custom colour stays readable by itself — deriveAccent() moves its HSL
// lightness (darker on light surfaces, lighter on dark ones) until the accent as a mark reaches
// 3:1 on the page, cards and wells of the mode (bg, bgElevated, bgSunken), the accent as text
// 4.5:1 on each of them and on the accent's own tint (accentBg), and the solid fill 4.5:1 under
// its text (onAccent: white, or dark ink on the bright dark-mode coral). The presets go through
// the same derivation from a base colour; "red" keeps its hand-picked values (the default look
// before "coral"). Unknown names and malformed colours give the defaults: settings files come
// from anywhere.
//
// GUI-free (QtCore only; colours are "#rrggbb" strings), unit-tested in tests/app
// (tst_ui_themepalette). Also the font family filter of the font pickers (DeviceInfo).
#pragma once

#include <QObject>
#include <QString>
#include <QStringList>
#include <QVariantMap>

#include <optional>

namespace brulion::ui {

/// An opaque sRGB colour.
struct Rgb {
    int r = 0;
    int g = 0;
    int b = 0;
    friend bool operator==(const Rgb &, const Rgb &) = default;
};

/// "#rgb" or "#rrggbb" (any case, surrounding spaces allowed); nullopt for anything else.
std::optional<Rgb> parseColor(QStringView text);
/// "#rrggbb", lower case.
QString toHex(const Rgb &c);
/// WCAG 2 relative luminance, 0 … 1.
double relativeLuminance(const Rgb &c);
/// WCAG 2 contrast ratio, 1 … 21.
double contrast(const Rgb &a, const Rgb &b);
/// `fg` with opacity `alpha` composited over `bg` (rounded to 8 bits, as drawn).
Rgb over(const Rgb &fg, double alpha, const Rgb &bg);

/// The surface colours of one background variant.
struct Surface {
    Rgb bg, bgElevated, bgElevated2, bgSunken;
    Rgb border, borderSubtle, borderStrong, borderControl;
    /// The new look's panes (DESIGN.md Layer 0: the rail, the status bar; Layer 1: the page tree,
    /// the tab strip); bgSunken in the other looks, so a pane drawn in them looks as before.
    Rgb bgRail, bgPane;
};
/// "paper" | "white" (light) or "graphite" | "ink" | "black" | "slate" (dark), and the new look's
/// "papier2" / "nocny2" (newLookSurface(), not among surfaceNames()); unknown → "paper" / "graphite".
Surface surface(QStringView name, bool dark);
/// The new look's surface of a mode: "nocny2" (dark) or "papier2" (light).
QString newLookSurface(bool dark);
/// Known names of the light (`dark` false) or dark surfaces, the default first.
QStringList surfaceNames(bool dark);

/// The accent family (accentBg is the accent with accentBgAlpha()).
struct Accent {
    Rgb accent;      ///< marks: today's date, the tab underline, drop targets (≥ 3:1 on bg)
    Rgb accentHover;
    Rgb accentText;  ///< text on any surface and on accentBg (≥ 4.5:1)
    Rgb accentSolid; ///< fill under onAccent text (≥ 4.5:1)
    Rgb onAccent = {255, 255, 255}; ///< text on accentSolid: white, dark ink on dark-mode coral
};
/// Opacity of accentBg over the surface.
constexpr double accentBgAlpha(bool dark)
{
    return dark ? 0.18 : 0.12;
}
/// The presets, the default ("coral") first; "custom" is not among them.
QStringList accentNames();
/// The base colour of a preset in a mode (what deriveAccent() starts from); "red" → #e2574c,
/// "coral" → #ff7a66 in dark, #c4422f in light (the other presets have one base for both).
Rgb accentBase(QStringView name, bool dark = false);
/// A readable accent family from any colour on surface `s` of the mode.
Accent deriveAccent(const Rgb &base, bool dark, const Surface &s);
/// The accent family of preset `name` ("custom": `custom`, "#rrggbb"; malformed or unknown →
/// "coral", the default). `newLook`: coral is the new look's (night #ff7a66 under dark ink, its
/// text #ff8a78; paper #b8461c under white, its text #a63f19), the others derived on its surface.
Accent accent(QStringView name, QStringView custom, bool dark, const Surface &s, bool newLook = false);

/// The text colours (they do not depend on the surface; checked on each of them).
struct TextColors {
    Rgb fg, fgMuted, fgFaint, link, linkMissing, tagFg;
    Rgb dangerText, warningText, successText;
    Rgb chipDueFg, chipScheduledFg, chipReminderFg, chipRecurrenceFg;
};
/// The text colours of the mode; "ink" has warm ones of its own, "nocny2" / "papier2" the new
/// look's (crimson danger, violet tags, neutral due chips).
TextColors textColors(bool dark, QStringView surfaceName = {});

/// The new look's roles beside the text colours (every look has them: the margin, the agents).
struct Roles {
    Rgb tickReminder;      ///< a block with a reminder or an alarm (amber)
    Rgb tickOverdue;       ///< an overdue task (crimson; dangerText in the other looks)
    Rgb tickAgent;         ///< changed by an agent since last seen (violet)
    Rgb tickConflict;      ///< a sync conflict in the block (link blue)
    Rgb tickEdit;          ///< the edited block's dot (the accent)
    Rgb agent;             ///< AI agents: their spinner, state icon and chip text (violet)
};
/// agentBg's opacity in a mode (agent's tint, like the tags').
constexpr double agentBgAlpha(bool dark)
{
    return dark ? 0.13 : 0.10;
}
/// The roles of a look (`surfaceName` as textColors()), with its accent `a`.
Roles roles(bool dark, QStringView surfaceName, const Accent &a, const TextColors &t);

/// Syntax colours of code (DESIGN.md "Syntax"): the same in every look of a mode, each ≥ 4.5:1 on
/// every surface text sits on; comments take fgFaint, a diff's lines the diff tokens.
struct SyntaxColors {
    Rgb keyword;  ///< keywords (violet)
    Rgb type;     ///< types, shell variables (cyan)
    Rgb function; ///< functions, builtins, keys and properties (blue)
    Rgb string;   ///< strings (green)
    Rgb number;   ///< numbers and constants (amber)
    Rgb meta;     ///< preprocessor, decorators, markup tags (rose)
};
SyntaxColors syntaxColors(bool dark);

/// The new look's values of the tokens Theme.qml keeps for itself (danger and its fill, the focus
/// ring, the selection, hover and pressed shades, the chips' and states' tints, the diff's
/// colours…), by Theme.qml's names, "#rrggbb" / "#aarrggbb": applied as the look's overrides.
QVariantMap newLookTokens(bool dark);

/// A translucent colour (a scrim over the page).
struct Scrim {
    Rgb color;
    double alpha = 0;
};
/// The scrim behind centred modal surfaces (the floating command palette and quick switcher, a
/// centred dialog): the page recedes rather than darkens, so the panel holds the eye while the
/// page stays readable as context. Light: a wash of the page colour tinted 22 % toward the text
/// (fg) at 54 % — page text falls from about 7:1 to about 3:1 while the panel's bgElevated stands
/// out by its lighter fill (≥ 1.25:1); dark: the ink of Theme.scrim at 60 % (page text about
/// 3.5:1). UX benchmark round 6: the darker 62 % / 72 % read as "the dimmed page behind very dark,
/// almost black" (j03, j04, j05, j08 — of T3 Code's too). Bottom sheets, the full-screen palette
/// and the drawer keep Theme.scrim (an edge sheet dims the page).
Scrim modalScrim(bool dark, const Surface &s, const TextColors &t);
/// "#aarrggbb" (QML's colour string with alpha), lower case.
QString toHexArgb(const Rgb &c, double alpha);

/// Every token above by its Theme.qml name, as "#rrggbb" (scrimModal, agentBg:
/// "#aarrggbb"; onAccent as "accentOn"). `newLook`: the new look's surfaces and colours, whatever
/// surfaces are chosen.
QVariantMap paletteMap(bool dark, QStringView lightSurface, QStringView darkSurface, QStringView accentName,
                       QStringView customAccent, bool newLook = false);

/// The families a font picker offers: no private ones ("." first), none for emoji, symbols or
/// mathematics (no text in them — the app's own fallback fonts are among them), no duplicates,
/// sorted for Polish readers ("Łato" after "Lato", case-insensitive).
QStringList filterFontFamilies(const QStringList &families);

class ThemePalette : public QObject {
    Q_OBJECT

public:
    explicit ThemePalette(QObject *parent = nullptr);

    /// paletteMap(): { bg, bgElevated, …, accent, accentText, …, fg, fgMuted, … } as colour strings.
    Q_INVOKABLE QVariantMap colors(bool dark, const QString &lightSurface, const QString &darkSurface,
                                   const QString &accent, const QString &customAccent, bool newLook = false) const;
    /// accentNames().
    Q_INVOKABLE QStringList accentNames() const;
    /// The accent (marks) of preset `name` on `surfaceName` of the mode — a settings swatch
    /// (`newLook`: on the new look's surface, coral its own).
    Q_INVOKABLE QString accentSwatch(const QString &name, const QString &customAccent, bool dark,
                                     const QString &surfaceName, bool newLook = false) const;
    /// "#rrggbb" of a typed colour ("#ABC" → "#aabbcc"), "" when it is not one.
    Q_INVOKABLE QString normalizeColor(const QString &text) const;
    /// Contrast ratio of two colours ("#rrggbb"); 0 when one is malformed.
    Q_INVOKABLE double contrastRatio(const QString &a, const QString &b) const;
    /// String(c) of a QML colour from its channels (c.r, c.g, c.b, c.a, 0 … 1): "#rrggbb", or
    /// "#aarrggbb" when it is translucent — for compiled QML, where a colour does not convert to
    /// text.
    Q_INVOKABLE QString colorText(double r, double g, double b, double a) const;
};

/// The theme's overrides in force (docs/EXTENSIONS.md "The app (`brulion.app`)": extensions' brulion.app.theme
/// and live clients', merged by the app's AppScripting): tokens by Theme.qml's names, for each
/// mode — colours as "#rrggbb" / "#aarrggbb", sizes as numbers, fonts as family names. One per
/// process (instance()); every ThemeColors follows it, and Theme.qml's tokens read it through
/// ThemeColors.overrides (pickText(), pickNumber()). Empty by default: the theme is exactly the palette's.
class ThemeOverrides : public QObject {
    Q_OBJECT
public:
    static ThemeOverrides *instance();
    /// The tokens of each mode (an empty map: none); changed() when they differ.
    void setTokens(const QVariantMap &light, const QVariantMap &dark);
    QVariantMap tokens(bool dark) const { return dark ? m_dark : m_light; }
    int revision() const { return m_revision; }

Q_SIGNALS:
    void changed();

private:
    using QObject::QObject;
    QVariantMap m_light;
    QVariantMap m_dark;
    int m_revision = 0;
};

/// The colours of paletteMap() for the inputs below, as FINAL properties that compiled QML can read
/// (Theme.qml: `readonly property ThemeColors palette: ThemeColors { dark: theme.dark; … }` and
/// `readonly property color bg: palette.bg`). QML type `ThemeColors` (qmlforeign.h).
class ThemeColors : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool dark READ dark WRITE setDark NOTIFY inputsChanged FINAL)
    Q_PROPERTY(QString lightSurface READ lightSurface WRITE setLightSurface NOTIFY inputsChanged FINAL)
    Q_PROPERTY(QString darkSurface READ darkSurface WRITE setDarkSurface NOTIFY inputsChanged FINAL)
    Q_PROPERTY(QString accentName READ accentName WRITE setAccentName NOTIFY inputsChanged FINAL)
    Q_PROPERTY(QString customAccent READ customAccent WRITE setCustomAccent NOTIFY inputsChanged FINAL)
    /// The new look (AppSettings.newLook): its surfaces and colours, and newLookTokens() under the
    /// theme's overrides.
    Q_PROPERTY(bool newLook READ newLook WRITE setNewLook NOTIFY inputsChanged FINAL)
    /// paletteMap() of the inputs (what ThemePalette.colors() returns).
    Q_PROPERTY(QVariantMap map READ map NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString bg READ bg NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString bgElevated READ bgElevated NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString bgElevated2 READ bgElevated2 NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString bgSunken READ bgSunken NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString border READ border NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString borderSubtle READ borderSubtle NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString borderStrong READ borderStrong NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString borderControl READ borderControl NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString accent READ accent NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString accentHover READ accentHover NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString accentText READ accentText NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString accentSolid READ accentSolid NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString accentOn READ accentOn NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString fg READ fg NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString fgMuted READ fgMuted NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString fgFaint READ fgFaint NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString link READ link NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString linkMissing READ linkMissing NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString tagFg READ tagFg NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString dangerText READ dangerText NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString warningText READ warningText NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString successText READ successText NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString chipDueFg READ chipDueFg NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString chipScheduledFg READ chipScheduledFg NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString chipReminderFg READ chipReminderFg NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString chipRecurrenceFg READ chipRecurrenceFg NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString scrimModal READ scrimModal NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString bgRail READ bgRail NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString bgPane READ bgPane NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString marginTickReminder READ marginTickReminder NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString marginTickOverdue READ marginTickOverdue NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString marginTickAgent READ marginTickAgent NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString marginTickConflict READ marginTickConflict NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString marginTickEdit READ marginTickEdit NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString agent READ agent NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString agentBg READ agentBg NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString syntaxKeyword READ syntaxKeyword NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString syntaxType READ syntaxType NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString syntaxFunction READ syntaxFunction NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString syntaxString READ syntaxString NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString syntaxNumber READ syntaxNumber NOTIFY colorsChanged FINAL)
    Q_PROPERTY(QString syntaxMeta READ syntaxMeta NOTIFY colorsChanged FINAL)
    /// ThemeOverrides' tokens of this mode (the palette's tokens above already have them) over the
    /// new look's (newLookTokens(), when it is on): what Theme.qml's other tokens pick from (its
    /// `_pick()`, pickText(), pickNumber()).
    Q_PROPERTY(QVariantMap overrides READ overrides NOTIFY colorsChanged FINAL)

public:
    explicit ThemeColors(QObject *parent = nullptr);

    QVariantMap overrides() const { return m_overrides; }
    /// A size of `overrides` (a number) when it holds `token`, else `fallback` (Theme.qml: the
    /// token's own value). `overrides` is passed in so a
    /// binding follows it.
    Q_INVOKABLE int pickNumber(const QVariantMap &overrides, const QString &token, int fallback) const;
    /// … and a font family ("" in the overrides: the fallback, the app's default).
    Q_INVOKABLE QString pickText(const QVariantMap &overrides, const QString &token, const QString &fallback) const;

    bool dark() const { return m_dark; }
    void setDark(bool dark) { setInput(m_dark, dark); }
    QString lightSurface() const { return m_lightSurface; }
    void setLightSurface(const QString &name) { setInput(m_lightSurface, name); }
    QString darkSurface() const { return m_darkSurface; }
    void setDarkSurface(const QString &name) { setInput(m_darkSurface, name); }
    QString accentName() const { return m_accentName; }
    void setAccentName(const QString &name) { setInput(m_accentName, name); }
    QString customAccent() const { return m_customAccent; }
    void setCustomAccent(const QString &color) { setInput(m_customAccent, color); }
    bool newLook() const { return m_newLook; }
    void setNewLook(bool on) { setInput(m_newLook, on); }

    QVariantMap map() const { return m_map; }
    QString bg() const { return token(u"bg"); }
    QString bgElevated() const { return token(u"bgElevated"); }
    QString bgElevated2() const { return token(u"bgElevated2"); }
    QString bgSunken() const { return token(u"bgSunken"); }
    QString border() const { return token(u"border"); }
    QString borderSubtle() const { return token(u"borderSubtle"); }
    QString borderStrong() const { return token(u"borderStrong"); }
    QString borderControl() const { return token(u"borderControl"); }
    QString accent() const { return token(u"accent"); }
    QString accentHover() const { return token(u"accentHover"); }
    QString accentText() const { return token(u"accentText"); }
    QString accentSolid() const { return token(u"accentSolid"); }
    QString accentOn() const { return token(u"accentOn"); }
    QString fg() const { return token(u"fg"); }
    QString fgMuted() const { return token(u"fgMuted"); }
    QString fgFaint() const { return token(u"fgFaint"); }
    QString link() const { return token(u"link"); }
    QString linkMissing() const { return token(u"linkMissing"); }
    QString tagFg() const { return token(u"tagFg"); }
    QString dangerText() const { return token(u"dangerText"); }
    QString warningText() const { return token(u"warningText"); }
    QString successText() const { return token(u"successText"); }
    QString chipDueFg() const { return token(u"chipDueFg"); }
    QString chipScheduledFg() const { return token(u"chipScheduledFg"); }
    QString chipReminderFg() const { return token(u"chipReminderFg"); }
    QString chipRecurrenceFg() const { return token(u"chipRecurrenceFg"); }
    QString scrimModal() const { return token(u"scrimModal"); }
    QString bgRail() const { return token(u"bgRail"); }
    QString bgPane() const { return token(u"bgPane"); }
    QString marginTickReminder() const { return token(u"marginTickReminder"); }
    QString marginTickOverdue() const { return token(u"marginTickOverdue"); }
    QString marginTickAgent() const { return token(u"marginTickAgent"); }
    QString marginTickConflict() const { return token(u"marginTickConflict"); }
    QString marginTickEdit() const { return token(u"marginTickEdit"); }
    QString agent() const { return token(u"agent"); }
    QString agentBg() const { return token(u"agentBg"); }
    QString syntaxKeyword() const { return token(u"syntaxKeyword"); }
    QString syntaxType() const { return token(u"syntaxType"); }
    QString syntaxFunction() const { return token(u"syntaxFunction"); }
    QString syntaxString() const { return token(u"syntaxString"); }
    QString syntaxNumber() const { return token(u"syntaxNumber"); }
    QString syntaxMeta() const { return token(u"syntaxMeta"); }

Q_SIGNALS:
    void inputsChanged();
    void colorsChanged();

private:
    /// `input` = `value`: a change emits inputsChanged, then the colours follow (update()).
    template<typename T>
    void setInput(T &input, const T &value)
    {
        if (input == value)
            return;
        input = value;
        Q_EMIT inputsChanged();
        update();
    }
    QString token(QStringView name) const;
    void update();

    bool m_dark = false;
    QString m_lightSurface;
    QString m_darkSurface;
    QString m_accentName;
    QString m_customAccent;
    bool m_newLook = false;
    QVariantMap m_map;
    QVariantMap m_overrides;
};

} // namespace brulion::ui
