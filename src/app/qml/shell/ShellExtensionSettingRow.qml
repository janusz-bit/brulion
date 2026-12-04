pragma ComponentBehavior: Bound
import QtQuick
import QtQuick.Layouts
import Brulion

// ShellExtensionSettingRow — one of an extension's own settings (brulion.settings, docs/EXTENSIONS.md
// "Settings") as a row of a settings card: a switch; a number with − / + and typing ("82,5"),
// within its min and max; a line of text (hidden as typed for a secret) or several lines; one of a
// few choices; a button that runs one of the extension's commands; a heading over the settings
// after it. Each change is kept at once on this device (Workspace.extensions.setSetting), and the
// extension reads it with brulion.setting. A delegate of Workspace.extensions.settingsOf(extension):
// in Settings → Extensions under the extension's row, and in its settings dialog
// (ShellExtensionSettings).
//
//   Repeater { model: Workspace.extensions.settingsOf("silownia")
//              delegate: ShellExtensionSettingRow { extension: "silownia" } }
ColumnLayout {
    id: field

    /// The extension whose setting this is.
    required property string extension
    required property string key
    required property string label
    required property string kind
    required property string description
    required property real step
    required property string unit
    required property list<string> options
    required property string placeholder
    required property bool multiline
    required property bool secret
    required property bool hasMin
    required property bool hasMax
    required property real min
    required property real max
    required property string command
    required property string buttonText
    required property string icon
    required property string tone
    required property string currentText
    required property real currentNumber
    required property bool currentOn
    required property string display

    /// A number one step from the current one (`by`: −1 or +1), within the setting's bounds (never
    /// below 0 without a min).
    function stepped(by: int): real {
        let value = field.currentNumber + by * field.step
        value = Math.max(field.hasMin ? field.min : 0, value)
        if (field.hasMax)
            value = Math.min(field.max, value)
        return value
    }
    function save(value: var): void {
        Workspace.extensions.setSetting(field.extension, field.key, value)
    }

    objectName: "extensionSetting"
    Layout.fillWidth: true
    spacing: 0

    BSwitch {
        objectName: "extensionSettingToggle"
        Layout.fillWidth: true
        visible: field.kind === "toggle"
        text: field.label
        description: field.description
        checked: field.currentOn
        onToggled: field.save(checked)
    }

    // A heading: the title of the settings below it, no control of its own.
    ColumnLayout {
        Layout.fillWidth: true
        visible: field.kind === "heading"
        spacing: 2
        BText {
            objectName: "extensionSettingHeading"
            Layout.fillWidth: true
            text: field.label
            variant: "caption"
            font.capitalization: Font.AllUppercase
            wrapMode: Text.Wrap
            Accessible.role: Accessible.Heading
        }
        BText {
            Layout.fillWidth: true
            visible: field.description !== ""
            text: field.description
            variant: "muted"
            font.pixelSize: Theme.textSm
            wrapMode: Text.Wrap
        }
    }

    ShellSettingRow {
        visible: field.kind !== "toggle" && field.kind !== "heading"
        title: field.label
        description: field.description

        RowLayout {
            visible: field.kind === "number"
            spacing: Theme.space2
            BIconButton {
                focusPolicy: Qt.StrongFocus // (The focus taken: the number typed is the setting before the step.)
                label: qsTr("Less")
                iconName: "minus"
                enabled: field.stepped(-1) !== field.currentNumber
                onClicked: field.save(field.stepped(-1))
            }
            BTextField {
                objectName: "extensionSettingNumber"
                Layout.preferredWidth: 96
                text: field.display
                horizontalAlignment: TextInput.AlignHCenter
                inputMethodHints: Qt.ImhFormattedNumbersOnly
                accessibleName: field.label
                onEditingFinished: field.save(text)
            }
            BText {
                visible: field.unit !== ""
                text: field.unit
                variant: "muted"
            }
            BIconButton {
                focusPolicy: Qt.StrongFocus // (The focus taken: the number typed is the setting before the step.)
                label: qsTr("More")
                iconName: "plus"
                enabled: field.stepped(1) !== field.currentNumber
                onClicked: field.save(field.stepped(1))
            }
        }
        BTextField {
            objectName: "extensionSettingText"
            Layout.preferredWidth: Theme.compact ? -1 : 260
            Layout.fillWidth: Theme.compact
            visible: field.kind === "text" && !field.multiline
            text: field.currentText
            echoMode: field.secret ? TextInput.Password : TextInput.Normal
            placeholderText: field.placeholder
            accessibleName: field.label
            inputMethodHints: field.secret ? Qt.ImhHiddenText | Qt.ImhSensitiveData | Qt.ImhNoPredictiveText : Qt.ImhNone
            onEditingFinished: field.save(text)
        }
        BTextArea {
            id: area
            objectName: "extensionSettingTextArea"
            Layout.fillWidth: true
            Layout.preferredWidth: 320
            Layout.preferredHeight: Math.max(implicitHeight, 72)
            visible: field.kind === "text" && field.multiline
            placeholderText: field.placeholder
            accessibleName: field.label
            // (The stored text while it is not being edited: a change elsewhere shows.)
            Binding on text { value: field.currentText; when: !area.activeFocus }
            onActiveFocusChanged: {
                if (!activeFocus && text !== field.currentText)
                    field.save(text)
            }
        }
        Flow {
            Layout.fillWidth: true
            visible: field.kind === "choice"
            spacing: Theme.space2
            Repeater {
                model: field.options
                delegate: BChip {
                    required property string modelData
                    objectName: "extensionSettingChoice"
                    text: modelData
                    interactive: true
                    selected: modelData === field.currentText
                    onClicked: field.save(modelData)
                }
            }
        }
        BButton {
            objectName: "extensionSettingButton"
            visible: field.kind === "button"
            size: "small"
            text: field.buttonText !== "" ? field.buttonText : qsTr("Run")
            iconName: field.icon
            variant: field.tone === "accent" ? "primary" : field.tone === "danger" ? "danger" : "secondary"
            onClicked: Workspace.extensions.runCommand(field.extension, field.command)
        }
    }
}
