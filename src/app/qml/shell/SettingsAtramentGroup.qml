pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsAtramentGroup — a group of SettingsView's setting rows drawn by Atrament
// (AppSettings.viewsAtrament, Settings → Editor, or `--atrament-views`; docs/ATRAMENT.md "The
// views in Atrament (M3)", step 9; views/atrament/settingsview.h) in a SettingsGroup's place: the
// heading, a note and the card of `rows` ({key, kind, title, description} and the kind's own:
// "switch" {on}, "choice" {options: [{value, text}], value}, "button" {text, icon, ghost}; another
// kind titles the rows after it). As tall as its rows (the view tells its height). What a control
// asks (viewAction: toggle {key, on}, choose {key, value}, click {key}) goes to SettingsView's
// atramentSettingsAction(), which sets the setting; the new rows come back through `rows`.
AtramentView {
    id: group

    /// SettingsView (an Item: its function is called by name).
    property Item settingsView
    property string heading
    property string note
    property list<var> rows: []

    view: "settings"
    implicitHeight: contentHeight
    backgroundColor: Theme.bg
    viewLook: ({
        text: Theme.fg,
        muted: Theme.fgMuted,
        card: Theme.bgElevated,
        border: Theme.border,
        divider: Theme.borderSubtle,
        focusRing: Theme.focusRing,
        hover: Theme.bgHover,
        pressed: Theme.bgPressed,
        buttonBorder: Theme.borderStrong,
        trackOff: Theme.borderControl,
        trackOn: Theme.link,
        knob: Theme.switchThumb,
        band: Theme.bgSunken,
        bandBorder: Theme.borderSubtle,
        raised: Theme.bgElevated,
        raisedBorder: Theme.border,
        textSize: Theme.textBase,
        smallSize: Theme.textSm,
        headingSize: Theme.textXl,
        radius: Theme.radius,
        cardRadius: Theme.radiusLg,
        leading: Theme.lineHeight,
        buttonHeight: Theme.controlHeightSm,
        iconSize: Theme.iconSizeSm,
        compact: Theme.compact,
        touch: Theme.touchUi,
        uiFamily: Theme.fontUi,
        heading: group.heading,
        note: group.note,
        rows: group.rows
    })
    Accessible.role: Accessible.Grouping
    Accessible.name: group.heading
    onViewAction: (action, args) => QmlCall.call2(group.settingsView, "atramentSettingsAction", action, args)
}
