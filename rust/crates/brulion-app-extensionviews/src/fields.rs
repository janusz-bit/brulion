//! Interactive field state and display helpers (`extensionfields.cpp`): text inputs, steppers,
//! selects, sliders, date pickers, and toggles.

use brulion_extensions::viewtree::{Control, DateField, Select, Slider, snapped};
use brulion_tr::tr;

/// Width of a text field inside a multi-control row (`kInputWidth`).
pub const INPUT_WIDTH: f32 = 260.0;
/// Width of a slider inside a multi-control row (`kSliderWidth`).
pub const SLIDER_WIDTH: f32 = 240.0;

/// Text/metadata synced from the script's control to an input widget (`ExtensionPageView::FieldWords`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldWords {
    pub text: String,
    pub placeholder: String,
    pub label: String,
    pub multiline: bool,
}

/// Extracts [`FieldWords`] for a text input or stepper control (`ExtensionPageView::fieldWords`).
pub fn field_words(control: &Control, format_number: &dyn Fn(f64) -> String) -> Option<FieldWords> {
    match control {
        Control::Input(input) => Some(FieldWords {
            text: input.value.clone(),
            placeholder: input.placeholder.clone(),
            label: if input.label.is_empty() {
                input.placeholder.clone()
            } else {
                input.label.clone()
            },
            multiline: input.multiline,
        }),
        Control::Stepper(stepper) => Some(FieldWords {
            text: format_number(stepper.value),
            placeholder: String::new(),
            label: if stepper.unit.is_empty() {
                tr!("ShellExtensionView", "Number")
            } else {
                tr!("ShellExtensionView", "Number (%1)", stepper.unit)
            },
            multiline: false,
        }),
        _ => None,
    }
}

/// Persistent per-`(row, control)` state for a text input or stepper number field
/// (`ExtensionPageView::Field`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FieldState {
    pub text: String,
    pub placeholder: String,
    pub label: String,
    pub multiline: bool,
    /// The text the script gave this field on the previous frame.
    pub shown: String,
}

impl FieldState {
    /// Synchronizes script-provided [`FieldWords`] into this field (`ExtensionPageView::keepField`).
    ///
    /// While `editing` is `true`, user edits stay intact even if `words.text` differs from `shown`.
    /// If `multiline` changes, the field resets (matching C++ recreating the `TextInput` entity).
    /// Returns `true` if any visible field property changed.
    pub fn sync(&mut self, words: &FieldWords, editing: bool) -> bool {
        let mut changed = false;
        if self.multiline != words.multiline {
            self.multiline = words.multiline;
            self.shown.clear();
            changed = true;
        }
        let update_text = !editing && self.shown != words.text;
        if self.placeholder != words.placeholder {
            self.placeholder = words.placeholder.clone();
            changed = true;
        }
        if self.label != words.label {
            self.label = words.label.clone();
            changed = true;
        }
        if update_text {
            self.text = words.text.clone();
            changed = true;
        }
        self.shown = words.text.clone();
        changed
    }
}

/// Active slider drag state held until the pointer is released (`ExtensionPageView::Slide`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlideState {
    pub row: usize,
    pub control: usize,
    pub value: f64,
}

/// Visible label of a text field's submit button (`"Add"` when empty).
pub fn submit_button_label(label: &str) -> String {
    if label.is_empty() {
        tr!("ShellExtensionView", "Add")
    } else {
        label.to_owned()
    }
}

/// Formatted stepper value with optional unit (`"90 kg"` or `"90"`).
pub fn stepper_display(value: f64, unit: &str, format_number: &dyn Fn(f64) -> String) -> String {
    let number = format_number(value);
    if unit.is_empty() {
        number
    } else {
        format!("{number} {unit}")
    }
}

/// Screen-reader name for a stepper's `−` button (`"Less: 90 kg"`).
pub fn stepper_less_label(display: &str) -> String {
    tr!("ShellExtensionView", "Less: %1", display)
}

/// Screen-reader name for a stepper's `+` button (`"More: 90 kg"`).
pub fn stepper_more_label(display: &str) -> String {
    tr!("ShellExtensionView", "More: %1", display)
}

/// Resolved presentation of a `Select` control (`extensionfields.cpp:373-386`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectPresentation {
    pub shown: String,
    pub aria_label: String,
    pub enabled: bool,
}

/// Computes shown label, screen-reader name, and enabled flag for a `Select` control.
pub fn select_presentation(s: &Select) -> SelectPresentation {
    let enabled = !s.options.is_empty() && !s.action.name.is_empty();
    let shown = usize::try_from(s.selected)
        .ok()
        .and_then(|idx| s.options.get(idx))
        .map_or_else(|| tr!("ShellExtensionView", "Choose…"), |o| o.label.clone());
    let aria_label = if s.label.is_empty() {
        shown.clone()
    } else {
        format!("{}: {shown}", s.label)
    };
    SelectPresentation {
        shown,
        aria_label,
        enabled,
    }
}

/// Resolved presentation of a `DateField` control (`extensionfields.cpp:388-400`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatePresentation {
    pub shown: String,
    pub aria_label: String,
}

/// Computes shown text and screen-reader name for a `DateField` control.
pub fn date_presentation(
    d: &DateField,
    format_date: Option<&dyn Fn(&str) -> String>,
) -> DatePresentation {
    let shown = if d.value.is_empty() {
        tr!("ShellExtensionView", "No date")
    } else if let Some(fmt) = format_date {
        fmt(&d.value)
    } else {
        d.value.clone()
    };
    let aria_label = if d.label.is_empty() {
        shown.clone()
    } else {
        format!("{}: {shown}", d.label)
    };
    DatePresentation { shown, aria_label }
}

/// Formatted slider value (snapped onto its step grid, with optional unit)
/// (`extensionfields.cpp:436-437`).
pub fn slider_display(
    s: &Slider,
    active_value: f64,
    format_number: &dyn Fn(f64) -> String,
) -> String {
    let shown = format_number(snapped(s, active_value));
    if s.unit.is_empty() {
        shown
    } else {
        format!("{shown} {}", s.unit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brulion_extensions::viewtree::{SelectOption, ViewAction, format_number};
    use brulion_extensions::vtext;

    #[test]
    fn field_state_preserves_typing_while_focused() {
        let mut state = FieldState::default();
        let w1 = FieldWords {
            text: "80".into(),
            placeholder: String::new(),
            label: "Number (kg)".into(),
            multiline: false,
        };
        assert!(state.sync(&w1, false));
        assert_eq!(state.text, "80");

        // User starts typing; script redraws with old value -> keep user's text.
        state.text = "90,5".into();
        assert!(!state.sync(&w1, true));
        assert_eq!(state.text, "90,5");

        // Script updates while user is still editing -> still keep user's text.
        let w2 = FieldWords {
            text: "82,5".into(),
            ..w1.clone()
        };
        assert!(!state.sync(&w2, true));
        assert_eq!(state.text, "90,5");

        // Next script change while not editing updates the text.
        let w3 = FieldWords {
            text: "85".into(),
            ..w1
        };
        assert!(state.sync(&w3, false));
        assert_eq!(state.text, "85");
    }

    #[test]
    fn select_and_date_presentations() {
        let empty = Select {
            options: Vec::new(),
            selected: -1,
            label: "Pusto".into(),
            action: ViewAction {
                name: "field".into(),
                args: Default::default(),
            },
        };
        let p = select_presentation(&empty);
        assert!(!p.enabled);
        assert_eq!(p.shown, "Choose…");
        assert_eq!(p.aria_label, "Pusto: Choose…");

        let filled = Select {
            options: vec![SelectOption {
                label: "Słońce".into(),
                value: vtext("sun"),
            }],
            selected: 0,
            label: "Pogoda".into(),
            action: empty.action,
        };
        let p2 = select_presentation(&filled);
        assert!(p2.enabled);
        assert_eq!(p2.aria_label, "Pogoda: Słońce");

        let df = DateField {
            value: String::new(),
            label: "Dzień".into(),
            action: Default::default(),
        };
        let dp = date_presentation(&df, None);
        assert_eq!(dp.shown, "No date");
        assert_eq!(dp.aria_label, "Dzień: No date");

        let s = Slider {
            value: 5.0,
            min: 0.0,
            max: 10.0,
            step: 2.5,
            unit: "kg".into(),
            label: "Poziom".into(),
            action: Default::default(),
        };
        assert_eq!(
            slider_display(&s, 7.4, &|v| format_number(v, true)),
            "7,5 kg"
        );
    }
}
