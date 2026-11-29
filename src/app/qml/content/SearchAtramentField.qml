pragma ComponentBehavior: Bound

import QtQuick
import Brulion

// SearchAtramentField — SearchView's field drawn by Atrament (AppSettings.viewsAtrament or
// `--atrament-views`; docs/ATRAMENT.md "The views in Atrament (M3)", Search, the field;
// views/atrament/searchfield.h): one TextInput with the search icon and its clear button, the
// keyboard and the input method its own. SearchView loads it by file name where Atrament is built,
// in BSearchField's place; what it asks (viewAction: the text, ↓ ↑, Enter) goes to SearchView's
// fieldAction().
AtramentView {
    id: field

    /// SearchView (an Item: its function is called by name).
    property Item searchView
    /// The text SearchView shows (BSearchField's), the placeholder.
    property string text: ""
    property string placeholder: ""

    view: "searchfield"
    viewLook: ({
        background: Theme.bgElevated,
        text: Theme.fg,
        query: field.text,
        muted: Theme.fgMuted,
        border: Theme.border,
        focusRing: Theme.accent,
        caret: Theme.accent,
        selection: Theme.alpha(Theme.accent, 0.25),
        textSize: Theme.textBase,
        height: Theme.controlHeight,
        radius: Theme.radius,
        uiFamily: Theme.fontUi,
        placeholder: field.placeholder,
        label: qsTr("Search")
    })
    Accessible.role: Accessible.EditableText
    Accessible.name: qsTr("Search")
    onViewAction: (action, args) => QmlCall.call2(field.searchView, "fieldAction", action, args)
}
