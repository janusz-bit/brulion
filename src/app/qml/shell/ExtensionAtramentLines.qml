pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// ExtensionAtramentLines — an extension's view drawn by Atrament (AppSettings.viewsAtrament,
// Settings → Editor, or `--atrament-views`; docs/EXTENSIONS.md "Views drawn by Atrament"): the
// lines of ShellExtensionView's ExtensionView model as an Atrament list
// (extensionviews/atrament/extensionpageview.h). ShellExtensionView loads it by file name where
// Atrament is built and shows it under its header in place of its delegates; a tap goes to the
// model itself, what opens over the page (viewAction "menu") to ShellExtensionView's openMenu; a
// heat cell's tooltip ("tip") shows here.
AtramentView {
    id: lines

    /// ShellExtensionView (an Item: its function is called by name).
    property Item extensionView
    /// The lines' widest (ShellExtensionView.maximumWidth).
    property real maximumWidth: 720
    /// The list's name for screen readers.
    property string label
    /// A ```view block's or a side panel's (ShellExtensionView.embedded): every line at once, as tall
    /// as they are — told to ShellExtensionView (its `atramentHeight`), which is as tall.
    property bool embedded: false

    view: "extension"
    focus: true
    textColor: Theme.fg
    mutedColor: Theme.fgMuted
    linkColor: Theme.link
    backgroundColor: Theme.bg
    viewLook: ({
        fg: Theme.fg,
        muted: Theme.fgMuted,
        faint: Theme.fgFaint,
        link: Theme.link,
        accent: Theme.accent,
        accentSolid: Theme.accentSolid,
        accentBg: Theme.accentBg,
        onAccent: Theme.fgOnAccent,
        background: Theme.bg,
        card: Theme.bgElevated,
        cardBorder: Theme.borderSubtle,
        border: Theme.border,
        focusRing: Theme.focusRing,
        hover: Theme.bgHover,
        pressed: Theme.bgPressed,
        sunken: Theme.bgSunken,
        // (brulion.ui.tabs: BSegmented's thumb and frames.)
        segment: Theme.dark ? Theme.bgElevated2.tint(Theme.fg.alpha(0.12)) : Theme.bgElevated,
        segmentBorder: Theme.dark ? Theme.borderControl : Theme.border,
        segmentTrack: Theme.dark ? Theme.borderSubtle.alpha(0) : Theme.borderSubtle,
        successText: Theme.successText,
        successBg: Theme.successBg,
        dangerText: Theme.dangerText,
        dangerBg: Theme.dangerBg,
        warningText: Theme.warningText,
        warningBg: Theme.warningBg,
        infoText: Theme.infoText,
        infoBg: Theme.infoBg,
        track: Theme.fg.alpha(Theme.dark ? 0.10 : 0.08),
        buttonBorder: Theme.borderStrong,
        buttonBorderHover: Theme.borderControl,
        switchOff: Theme.borderControl,
        switchKnob: Theme.switchThumb,
        skippedBg: Theme.chipDoneBg,
        boxOpen: Theme.borderStrong,
        boxClosed: Theme.accent,
        boxMark: Theme.bg,
        textSize: Theme.textBase,
        smallSize: Theme.textSm,
        captionSize: Theme.textXs,
        titleSize: Theme.textLg,
        headingSize: Theme.textXl,
        lineHeight: Theme.lineHeight,
        tightLineHeight: Theme.lineHeightTight,
        radius: Theme.radius,
        smallRadius: Theme.radiusSm,
        cardRadius: Theme.radiusLg,
        controlHeight: Theme.touchUi ? Theme.touchTarget : Theme.controlHeight,
        iconSize: Theme.iconSizeSm,
        menuIconSize: Theme.iconSize,
        smallButtonHeight: Theme.controlHeightSm,
        spacing: Theme.space2,
        cardPad: Theme.narrow ? Theme.space3 : Theme.space4,
        inset: lines.embedded ? 0 : Theme.narrow ? Theme.space3 : Theme.space6,
        maximumWidth: lines.embedded ? 1e6 : lines.maximumWidth, // (embedded: as wide as it is)
        touch: Theme.touchUi,
        dark: Theme.dark,
        reducedMotion: Theme.reducedMotion,
        embedded: lines.embedded,
        today: DatesHelper.today,
        weekStart: DatesHelper.weekStart,
        weekdays: DatesHelper.weekdayNamesFrom(DatesHelper.weekStart, "short", ""),
        label: lines.label,
        uiFamily: Theme.fontUi,
        editorFamily: Theme.fontEditor
    })
    onContentHeightChanged: QmlCall.set(lines.extensionView, "atramentHeight", lines.contentHeight)
    Accessible.role: Accessible.List
    Accessible.name: lines.label
    onViewAction: (action, args) => {
        if (action !== "tip") {
            QmlCall.call2(lines.extensionView, "atramentAction", action, args)
            return
        }
        // A heat cell's words over it (HeatLine's BToolTip); "": none.
        tipArgs.map = args
        tipAnchor.x = AppController.routeInt(tipArgs.map, "x", 0)
        tipAnchor.y = AppController.routeInt(tipArgs.map, "y", 0)
        tipAnchor.width = AppController.routeInt(tipArgs.map, "width", 0)
        tipAnchor.height = AppController.routeInt(tipArgs.map, "height", 0)
        heatTip.text = AppController.routeText(tipArgs.map, "text")
    }
    MapHolder {
        id: tipArgs
    }
    Item {
        id: tipAnchor
        BToolTip {
            id: heatTip
            visible: text !== ""
        }
    }
}
