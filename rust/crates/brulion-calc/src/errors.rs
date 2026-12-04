//! Calculation errors with Polish, English and German messages (`calc/errors.h`).

use crate::CalcLocale;

/// What went wrong while evaluating an expression. Most codes take one argument
/// ([`CalcError::arg`]): a name, an operator, a fragment of the input, a cell name, …
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CalcErrorCode {
    #[default]
    None,
    Generic,
    /// arg: the variable's name.
    UndefinedSymbol,
    /// arg: the function's name.
    UndefinedFunction,
    UnitsMismatch,
    UnexpectedEnd,
    /// arg: the missing bracket.
    ParenExpected,
    ValueExpected,
    /// arg: the operator.
    UnexpectedOperator,
    /// arg: the fragment.
    UnexpectedPart,
    /// arg: the name.
    CannotAssign,
    /// arg: the text.
    NotANumber,
    /// arg: the function or operator name.
    WrongType,
    /// arg: the function name.
    TooManyArgs,
    /// arg: the function name.
    TooFewArgs,
    Recursion,
    TooLong,
    /// arg: the limit.
    TooLarge,
    TooComplex,
    TooBig,
    /// arg: the name.
    NotAFunction,
    CurrencyConversion,
    NoValues,
    Cycle,
    /// arg: the cell's name ("B1").
    RefError,
    /// arg: the reference as written ("A99").
    RefOutside,
    /// `REF!`: the row or column it named was deleted.
    RefDeleted,
    /// arg: the function's name.
    Domain,
    UnterminatedString,
    /// arg: the name.
    NotAUnit,
    ListNotAllowed,
    /// arg: the function's name (`round(2,5)`: a decimal comma as well as an argument separator).
    AmbiguousComma,
}

/// An evaluation error: a code plus an optional argument, translated on demand.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct CalcError {
    pub code: CalcErrorCode,
    pub arg: String,
}

impl CalcError {
    pub fn new(code: CalcErrorCode, arg: impl Into<String>) -> Self {
        CalcError {
            code,
            arg: arg.into(),
        }
    }

    pub fn code(code: CalcErrorCode) -> Self {
        CalcError {
            code,
            arg: String::new(),
        }
    }

    pub fn is_error(&self) -> bool {
        self.code != CalcErrorCode::None
    }

    /// The short, user-facing message ("Nieznana zmienna: x" / "Unknown variable: x").
    pub fn message(&self, locale: CalcLocale) -> String {
        let (pl, en, de) = message_for(self.code);
        let words = match locale {
            CalcLocale::Polish => pl,
            CalcLocale::German => de,
            CalcLocale::English => en,
        };
        if words.contains("%1") {
            words.replace("%1", &self.arg)
        } else {
            words.to_string()
        }
    }
}

// Polish typographic quotes „…”, English “…” and German „…“ around user text.
fn message_for(code: CalcErrorCode) -> (&'static str, &'static str, &'static str) {
    use CalcErrorCode::*;
    match code {
        None => ("", "", ""),
        Generic => ("Błąd obliczenia", "Calculation error", "Rechenfehler"),
        UndefinedSymbol => (
            "Nieznana zmienna: %1",
            "Unknown variable: %1",
            "Unbekannte Variable: %1",
        ),
        UndefinedFunction => (
            "Nieznana funkcja: %1",
            "Unknown function: %1",
            "Unbekannte Funktion: %1",
        ),
        UnitsMismatch => (
            "Niezgodne jednostki",
            "Units do not match",
            "Einheiten passen nicht zusammen",
        ),
        UnexpectedEnd => (
            "Niedokończone wyrażenie",
            "Unexpected end of expression",
            "Unvollständiger Ausdruck",
        ),
        ParenExpected => ("Brakuje nawiasu „%1”", "Missing “%1”", "„%1“ fehlt"),
        ValueExpected => ("Brakuje wartości", "Value expected", "Wert erwartet"),
        UnexpectedOperator => (
            "Nieoczekiwany operator „%1”",
            "Unexpected operator “%1”",
            "Unerwarteter Operator „%1“",
        ),
        UnexpectedPart => (
            "Nieoczekiwany fragment „%1”",
            "Unexpected “%1”",
            "Unerwartetes „%1“",
        ),
        CannotAssign => (
            "Nie można przypisać do „%1”",
            "Cannot assign to “%1”",
            "„%1“ kann nichts zugewiesen werden",
        ),
        NotANumber => (
            "Nie można zamienić „%1” na liczbę",
            "Cannot convert “%1” to a number",
            "„%1“ lässt sich nicht in eine Zahl umwandeln",
        ),
        WrongType => (
            "Nieprawidłowy typ argumentu: %1",
            "Wrong argument type: %1",
            "Falscher Argumenttyp: %1",
        ),
        TooManyArgs => (
            "Za dużo argumentów funkcji %1",
            "Too many arguments for %1",
            "Zu viele Argumente für %1",
        ),
        TooFewArgs => (
            "Za mało argumentów funkcji %1",
            "Too few arguments for %1",
            "Zu wenige Argumente für %1",
        ),
        Recursion => (
            "Zbyt głęboka rekurencja",
            "Recursion too deep",
            "Zu tiefe Rekursion",
        ),
        TooLong => (
            "Wyrażenie jest za długie",
            "Expression is too long",
            "Der Ausdruck ist zu lang",
        ),
        TooLarge => (
            "Wynik jest za duży (limit %1)",
            "Result is too large (limit %1)",
            "Das Ergebnis ist zu groß (Grenze %1)",
        ),
        TooComplex => (
            "Obliczenie jest zbyt złożone",
            "Calculation is too complex",
            "Die Berechnung ist zu komplex",
        ),
        TooBig => (
            "Liczba jest za duża",
            "Number is too large",
            "Die Zahl ist zu groß",
        ),
        NotAFunction => (
            "„%1” nie jest funkcją",
            "“%1” is not a function",
            "„%1“ ist keine Funktion",
        ),
        CurrencyConversion => (
            "Przeliczanie walut nie jest obsługiwane",
            "Currency conversion is not supported",
            "Währungen umzurechnen wird nicht unterstützt",
        ),
        NoValues => (
            "Brak wartości liczbowych",
            "No numeric values",
            "Keine Zahlenwerte",
        ),
        Cycle => ("Cykliczne odwołanie", "Circular reference", "Zirkelbezug"),
        RefError => (
            "Błąd w komórce %1",
            "Error in cell %1",
            "Fehler in Zelle %1",
        ),
        RefOutside => (
            "Odwołanie poza tabelą: %1",
            "Reference outside the table: %1",
            "Bezug außerhalb der Tabelle: %1",
        ),
        RefDeleted => (
            "Odwołanie do usuniętego wiersza lub kolumny",
            "Reference to a deleted row or column",
            "Bezug auf eine gelöschte Zeile oder Spalte",
        ),
        Domain => (
            "Argument poza dziedziną funkcji %1",
            "Argument out of range for %1",
            "Argument außerhalb des Definitionsbereichs von %1",
        ),
        UnterminatedString => (
            "Brakuje cudzysłowu zamykającego",
            "Missing closing quote",
            "Schließendes Anführungszeichen fehlt",
        ),
        NotAUnit => (
            "„%1” nie jest jednostką",
            "“%1” is not a unit",
            "„%1“ ist keine Einheit",
        ),
        ListNotAllowed => (
            "Zakres lub lista może być tylko argumentem funkcji",
            "A range or list can only be a function argument",
            "Ein Bereich oder eine Liste kann nur Argument einer Funktion sein",
        ),
        AmbiguousComma => (
            "Niejednoznaczny przecinek w %1(…): ułamek zapisz z kropką, a argumenty rozdziel średnikiem",
            "Ambiguous comma in %1(…): write decimals with a dot or separate arguments with “;”",
            "Mehrdeutiges Komma in %1(…): schreib Dezimalzahlen mit Punkt oder trenne Argumente mit „;“",
        ),
    }
}

/// The localised word for a boolean value ("prawda"/"fałsz", "true"/"false", "wahr"/"falsch").
pub fn boolean_word(value: bool, locale: CalcLocale) -> &'static str {
    match (locale, value) {
        (CalcLocale::Polish, true) => "prawda",
        (CalcLocale::Polish, false) => "fałsz",
        (CalcLocale::German, true) => "wahr",
        (CalcLocale::German, false) => "falsch",
        (CalcLocale::English, true) => "true",
        (CalcLocale::English, false) => "false",
    }
}
