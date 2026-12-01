pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SettingsAtramentGroup — a group of SettingsView's setting rows drawn by Atrament
// (AppSettings.viewsAtrament, Settings → Editor, or `--atrament-views`; docs/ATRAMENT.md "The
// views in Atrament (M3)", step 9; views/atrament/settingsview.h) in a SettingsGroup's place: the
// heading, a note and the card of `rows` ({key, kind, title, description} and the kind's own:
// "switch" {on}, "choice" {options: [{value, text}], value}, "button" {text, icon, variant}; another
// kind titles the rows after it). As tall as its rows (the view tells its height). What a control
// asks (viewAction — settingsview.h) goes to SettingsView: what may open something at a place in
// this group (choose, click, slot, reveal) to its groupAction() with the group, the rest (toggle,
// edit, move) to atramentSettingsAction(); the new rows come back through `rows`.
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
        // (A primary button's: BButton's; a field's error; BBadge's tones.)
        primary: Theme.buttonPrimary,
        primaryHover: Theme.buttonPrimaryHover,
        primaryPressed: Theme.buttonPrimaryPressed,
        onPrimary: Theme.buttonPrimaryFg,
        field: Theme.bgElevated,
        danger: Theme.dangerText,
        dangerBg: Theme.dangerBg,
        checkFill: Theme.newLook ? Theme.primary : Theme.link,
        checkMark: Theme.newLook ? Theme.primaryFg : Theme.dark ? Theme.bg : "#ffffff",
        successBg: Theme.successBg,
        successFg: Theme.successText,
        warningBg: Theme.warningBg,
        warningFg: Theme.warningText,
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
        controlHeight: Theme.controlHeight,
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
    // (A place in this group — a row to show, a slot's menu — goes with the group itself.)
    onViewAction: (action, args) => {
        if (action === "reveal" || action === "slot" || action === "click" || action === "choose")
            QmlCall.call3(group.settingsView, "groupAction", action, args, group)
        else
            QmlCall.call2(group.settingsView, "atramentSettingsAction", action, args)
    }
}
