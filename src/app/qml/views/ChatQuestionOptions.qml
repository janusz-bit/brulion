pragma ComponentBehavior: Bound
import QtQuick
import Brulion

// ChatQuestionOptions — the options of an approval card (ChatView's question card; DESIGN.md
// "Approval card"): one button each, the first filled coral, the others outlined, a refusal
// ("Reject", "Deny" …) outlined too with a crimson tint on hover and focus; each with its key cap
// inside the button (its digit while the card has the keyboard, Alt+digit from the field; none on
// touch screens). UX benchmark round 3: "Reject is plain text next to two bordered buttons" and "the
// number badges beside the buttons read like counters".
//
//   ChatQuestionOptions { options: ["Allow once", "Always allow", "Reject"]; onAnswered: (i) => … }
Flow {
    id: flow

    property list<string> options
    /// The card has the keyboard: the plain digits answer.
    property bool cardFocused: false

    signal answered(int index)

    /// An option that refuses (its words), drawn as the destructive one.
    function refuses(text: string): bool {
        return Js.test(Js.trim(text), "^(reject|deny|decline|refuse|don't|do not|no\\b|cancel|odrzuć|odmów|nie\\b|ablehnen|verweigern|nein\\b|abbrechen)", "i")
    }

    spacing: Theme.space2

    Repeater {
        model: flow.options
        delegate: BButton {
            id: option
            required property int index
            required property string modelData
            objectName: "chatQuestionOption"
            text: option.modelData
            variant: option.index === 0 ? "primary" : "secondary"
            destructive: option.index > 0 && flow.refuses(option.modelData)
            keyHint: option.index < 9 ? (flow.cardFocused ? "" + (option.index + 1) : "Alt+" + (option.index + 1)) : ""
            Accessible.description: option.keyHint
            onClicked: flow.answered(option.index)
        }
    }
}
