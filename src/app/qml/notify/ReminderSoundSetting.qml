pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// ReminderSoundSetting — the sound of ⏰ reminders or ⏰! alarms in Settings → Reminders, over the
// ReminderSounds singleton (src/app/notify/remindersounds.h):
//
//   * the choice: Default (the system's sound) / Ringtone / Vibrate (Android) / Silent — only
//     what this platform offers (ReminderSounds.modes);
//   * "Choose ringtone…": Android opens the system's ringtone picker; the desktop a menu of
//     sound-theme sounds (Windows: its notification sounds) and "Sound file…" (FilePicker; not on
//     Windows, whose toasts cannot play files). "Ringtone" without a ringtone chosen
//     yet does the same instead of selecting nothing;
//   * "Play sample" (Android: the sound for three seconds; desktop: a sample notification).
//
// Laid out like ShellSettingRow: the text on the left, the choice and the buttons on the right;
// on compact windows everything below each other, the choice as wide as the card.
//
//   ReminderSoundSetting { kind: "alarm"; title: qsTr("Alarm sound") }
GridLayout {
    id: setting

    /// "reminder" | "alarm"
    required property string kind
    property string title

    /// { mode, uri, title } (ReminderSounds.reminder / alarm).
    readonly property var choice: kind === "alarm" ? ReminderSounds.alarm : ReminderSounds.reminder
    readonly property string _mode: UiModels.stringField(choice, "mode")
    readonly property string mode: _mode !== "" ? _mode : "default"
    /// The custom sound's uri ("" for none).
    readonly property string choiceUri: UiModels.stringField(choice, "uri")
    readonly property string choiceTitle: UiModels.stringField(choice, "title")
    readonly property bool hasCustom: choiceUri !== ""
    readonly property bool offersCustom: ReminderSounds.modes.indexOf("custom") >= 0
    /// The modes this platform offers, as BSegmented's rows.
    readonly property list<var> modeRows: UiModels.rowsByKey(allModeRows, "value", ReminderSounds.modes)
    readonly property list<var> allModeRows: [
        { value: "default", text: modeLabel("default") },
        { value: "custom", text: modeLabel("custom") },
        { value: "vibrate", text: modeLabel("vibrate") },
        { value: "silent", text: modeLabel("silent") }
    ]

    function modeLabel(m: string): string {
        switch (m) {
        case "custom": return qsTr("Ringtone")
        case "vibrate": return qsTr("Vibrate")
        case "silent": return qsTr("Silent")
        default: return qsTr("Default")
        }
    }
    function themeSoundLabel(name: string): string {
        switch (name) {
        case "message-new-instant": return qsTr("New message")
        case "bell": return qsTr("Bell")
        case "complete": return qsTr("Completed")
        case "alarm-clock-elapsed": return qsTr("Alarm clock")
        case "phone-incoming-call": return qsTr("Incoming call")
        // Windows' notification sounds (ms-winsoundevent:Notification.<name>, toastxml.h).
        case "Default": return qsTr("Notification")
        case "IM": return qsTr("Instant message")
        case "Mail": return qsTr("Mail")
        case "Reminder": return qsTr("Reminder")
        case "SMS": return qsTr("Text message")
        default: {
            const looping = setting.loopingParts(name)
            if (looping.length > 0) {
                const sound = looping[1]
                const digits = looping[2]
                const number = digits === "" ? 1 : Js.toNumber(digits)
                return sound === "Alarm" ? qsTr("Alarm %1").arg(number) : qsTr("Call %1").arg(number)
            }
            return name
        }
        }
    }
    /// Windows' looping sound `name` ("Looping.Alarm3"): [name, "Alarm" | "Call", number or ""];
    /// [] for any other name.
    function loopingParts(name: string): list<string> {
        return Js.match(name, "^Looping\\.(Alarm|Call)(\\d*)$", "")
    }
    /// The shown name of the custom sound: the ringtone's title or file name, else the theme sound's.
    function customName(): string {
        return choiceTitle !== "" ? choiceTitle : themeSoundLabel(choiceUri)
    }
    readonly property string summary: {
        switch (mode) {
        case "custom":
            return qsTr("Ringtone: %1").arg(customName())
        case "vibrate":
            return qsTr("Vibration only, no sound")
        case "silent":
            return AppController.isAndroid ? qsTr("No sound and no vibration") : qsTr("No sound")
        default:
            if (kind === "alarm")
                return AppController.isAndroid ? qsTr("The phone's alarm sound")
                     : AppController.isWasm ? qsTr("A beeping tone while Brulion is open in the browser")
                     : AppController.platform === "windows" ? qsTr("Windows' alarm sound, repeated until you answer")
                     : qsTr("Alarm clock, from the desktop's sound theme")
            return AppController.isAndroid ? qsTr("The phone's notification sound")
                 : AppController.isWasm ? qsTr("The browser's notification sound")
                 : AppController.platform === "windows" ? qsTr("Windows' notification sound")
                 : qsTr("As the desktop's notifications sound")
        }
    }

    function selectMode(m: string): void {
        // "Ringtone" with none chosen yet: choose one first (the selection stays meanwhile).
        if (m === "custom" && !hasCustom)
            chooseSound()
        else
            ReminderSounds.setMode(kind, m)
    }
    function chooseSound(): void {
        setting.chooseSoundAt(pickButton, 0, pickButton.height)
    }
    /// The ringtone chosen: the system's picker, or the menu of sounds at `x`, `y` in `item` (the
    /// row drawn by Atrament asks with its own place: SettingsView's Reminders group).
    function chooseSoundAt(item: Item, x: real, y: real): void {
        if (ReminderSounds.systemPicker)
            ReminderSounds.pick(kind)
        else
            soundMenu.popup(item, x, y)
    }
    /// The mode `m` picked where the menu of sounds, if it opens, opens at `x`, `y` in `item`.
    function selectModeAt(m: string, item: Item, x: real, y: real): void {
        if (m === "custom" && !hasCustom)
            setting.chooseSoundAt(item, x, y)
        else
            ReminderSounds.setMode(kind, m)
    }

    objectName: kind + "SoundSetting"
    Layout.fillWidth: true
    columns: Theme.compact ? 1 : 2
    columnSpacing: Theme.space4
    rowSpacing: Theme.space2

    ColumnLayout {
        Layout.row: 0
        Layout.column: 0
        Layout.fillWidth: true
        Layout.alignment: Qt.AlignVCenter
        spacing: 2
        BText {
            Layout.fillWidth: true
            text: setting.title
            variant: "label"
            wrapMode: Text.Wrap
        }
        BText {
            objectName: setting.kind + "SoundSummary"
            Layout.fillWidth: true
            text: setting.summary
            variant: "muted"
            font.pixelSize: Theme.textSm
            wrapMode: Text.Wrap
        }
    }

    BSegmented {
        id: modeControl
        objectName: setting.kind + "SoundMode"
        Layout.row: Theme.compact ? 1 : 0
        Layout.column: Theme.compact ? 0 : 1
        Layout.alignment: Theme.compact ? Qt.AlignLeft : (Qt.AlignRight | Qt.AlignVCenter)
        Layout.fillWidth: Theme.compact
        fill: Theme.compact
        accessibleName: setting.title
        model: setting.modeRows
        currentValue: setting.mode
        // A choice that does not happen (no ringtone yet, the picker open) is not shown: the
        // selection only follows the setting.
        controlled: true
        onActivated: (value) => setting.selectMode(value)
    }

    Flow {
        Layout.row: Theme.compact ? 2 : 1
        Layout.column: Theme.compact ? 0 : 1
        Layout.alignment: Theme.compact ? Qt.AlignLeft : Qt.AlignRight
        Layout.fillWidth: Theme.compact
        spacing: Theme.space2
        BButton {
            id: pickButton
            objectName: setting.kind + "SoundPick"
            visible: setting.offersCustom
            size: "small"
            iconName: "music"
            text: qsTr("Choose ringtone…")
            onClicked: setting.chooseSound()
        }
        BButton {
            objectName: setting.kind + "SoundPreview"
            size: "small"
            variant: "ghost"
            iconName: "play"
            text: qsTr("Play sample")
            enabled: setting.mode !== "silent"
            onClicked: ReminderSounds.preview(setting.kind)
        }
    }

    // Desktop: the sound-theme sounds and a sound file (Android uses the system's picker).
    BMenu {
        id: soundMenu
        objectName: setting.kind + "SoundMenu"
        BMenuSeparator {}
        BMenuItem {
            objectName: setting.kind + "SoundFile"
            enabled: ReminderSounds.soundFiles
            iconName: "file"
            text: qsTr("Sound file…")
            onTriggered: soundFileDialog.open()
        }
    }
    Instantiator {
        model: ReminderSounds.themeSounds
        delegate: BMenuItem {
            id: themeItem
            required property string modelData
            objectName: setting.kind + "ThemeSound_" + modelData
            text: setting.themeSoundLabel(modelData)
            checkable: true
            readonly property bool current: setting.mode === "custom" && setting.choiceUri === modelData
            // (A Binding: a click toggles `checked`, which would end a plain binding.)
            Binding on checked {
                value: themeItem.current
            }
            onTriggered: {
                ReminderSounds.setCustom(setting.kind, themeItem.modelData, "")
                // A click toggled `checked`: follow the setting again.
                themeItem.checked = themeItem.current
            }
        }
        onObjectAdded: (index, object) => soundMenu.insertItem(index, object as Item)
        onObjectRemoved: (index, object) => soundMenu.removeItem(object as Item)
    }
    FilePicker {
        id: soundFileDialog
        objectName: setting.kind + "SoundFileDialog"
        title: qsTr("Choose a sound file")
        fileMode: FilePicker.OpenFile
        dark: Theme.dark
        colors: Theme.colors
        nameFilters: [qsTr("Sound files (*.oga *.ogg *.wav)"), qsTr("All files (*)")]
        onAccepted: ReminderSounds.setCustom(setting.kind, "" + soundFileDialog.selectedFile, "")
    }
}
