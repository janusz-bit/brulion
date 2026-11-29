#include "calc/errors.h"

namespace brulion::calc {

namespace {

struct Message {
    const char16_t *pl;
    const char16_t *en;
    const char16_t *de;
};

// Polish typographic quotes „…”, English “…” and German „…“ around user text.
Message messageFor(CalcErrorCode code)
{
    switch (code) {
    case CalcErrorCode::None:
        return {u"", u"", u""};
    case CalcErrorCode::Generic:
        return {u"Błąd obliczenia", u"Calculation error", u"Rechenfehler"};
    case CalcErrorCode::UndefinedSymbol:
        return {u"Nieznana zmienna: %1", u"Unknown variable: %1", u"Unbekannte Variable: %1"};
    case CalcErrorCode::UndefinedFunction:
        return {u"Nieznana funkcja: %1", u"Unknown function: %1", u"Unbekannte Funktion: %1"};
    case CalcErrorCode::UnitsMismatch:
        return {u"Niezgodne jednostki", u"Units do not match", u"Einheiten passen nicht zusammen"};
    case CalcErrorCode::UnexpectedEnd:
        return {u"Niedokończone wyrażenie", u"Unexpected end of expression", u"Unvollständiger Ausdruck"};
    case CalcErrorCode::ParenExpected:
        return {u"Brakuje nawiasu „%1”", u"Missing “%1”", u"„%1“ fehlt"};
    case CalcErrorCode::ValueExpected:
        return {u"Brakuje wartości", u"Value expected", u"Wert erwartet"};
    case CalcErrorCode::UnexpectedOperator:
        return {u"Nieoczekiwany operator „%1”", u"Unexpected operator “%1”", u"Unerwarteter Operator „%1“"};
    case CalcErrorCode::UnexpectedPart:
        return {u"Nieoczekiwany fragment „%1”", u"Unexpected “%1”", u"Unerwartetes „%1“"};
    case CalcErrorCode::CannotAssign:
        return {u"Nie można przypisać do „%1”", u"Cannot assign to “%1”", u"„%1“ kann nichts zugewiesen werden"};
    case CalcErrorCode::NotANumber:
        return {u"Nie można zamienić „%1” na liczbę", u"Cannot convert “%1” to a number", u"„%1“ lässt sich nicht in eine Zahl umwandeln"};
    case CalcErrorCode::WrongType:
        return {u"Nieprawidłowy typ argumentu: %1", u"Wrong argument type: %1", u"Falscher Argumenttyp: %1"};
    case CalcErrorCode::TooManyArgs:
        return {u"Za dużo argumentów funkcji %1", u"Too many arguments for %1", u"Zu viele Argumente für %1"};
    case CalcErrorCode::TooFewArgs:
        return {u"Za mało argumentów funkcji %1", u"Too few arguments for %1", u"Zu wenige Argumente für %1"};
    case CalcErrorCode::Recursion:
        return {u"Zbyt głęboka rekurencja", u"Recursion too deep", u"Zu tiefe Rekursion"};
    case CalcErrorCode::TooLong:
        return {u"Wyrażenie jest za długie", u"Expression is too long", u"Der Ausdruck ist zu lang"};
    case CalcErrorCode::TooLarge:
        return {u"Wynik jest za duży (limit %1)", u"Result is too large (limit %1)", u"Das Ergebnis ist zu groß (Grenze %1)"};
    case CalcErrorCode::TooComplex:
        return {u"Obliczenie jest zbyt złożone", u"Calculation is too complex", u"Die Berechnung ist zu komplex"};
    case CalcErrorCode::TooBig:
        return {u"Liczba jest za duża", u"Number is too large", u"Die Zahl ist zu groß"};
    case CalcErrorCode::NotAFunction:
        return {u"„%1” nie jest funkcją", u"“%1” is not a function", u"„%1“ ist keine Funktion"};
    case CalcErrorCode::CurrencyConversion:
        return {u"Przeliczanie walut nie jest obsługiwane", u"Currency conversion is not supported", u"Währungen umzurechnen wird nicht unterstützt"};
    case CalcErrorCode::NoValues:
        return {u"Brak wartości liczbowych", u"No numeric values", u"Keine Zahlenwerte"};
    case CalcErrorCode::Cycle:
        return {u"Cykliczne odwołanie", u"Circular reference", u"Zirkelbezug"};
    case CalcErrorCode::RefError:
        return {u"Błąd w komórce %1", u"Error in cell %1", u"Fehler in Zelle %1"};
    case CalcErrorCode::RefOutside:
        return {u"Odwołanie poza tabelą: %1", u"Reference outside the table: %1", u"Bezug außerhalb der Tabelle: %1"};
    case CalcErrorCode::RefDeleted:
        return {u"Odwołanie do usuniętego wiersza lub kolumny", u"Reference to a deleted row or column", u"Bezug auf eine gelöschte Zeile oder Spalte"};
    case CalcErrorCode::Domain:
        return {u"Argument poza dziedziną funkcji %1", u"Argument out of range for %1", u"Argument außerhalb des Definitionsbereichs von %1"};
    case CalcErrorCode::UnterminatedString:
        return {u"Brakuje cudzysłowu zamykającego", u"Missing closing quote", u"Schließendes Anführungszeichen fehlt"};
    case CalcErrorCode::NotAUnit:
        return {u"„%1” nie jest jednostką", u"“%1” is not a unit", u"„%1“ ist keine Einheit"};
    case CalcErrorCode::ListNotAllowed:
        return {u"Zakres lub lista może być tylko argumentem funkcji",
                u"A range or list can only be a function argument",
                u"Ein Bereich oder eine Liste kann nur Argument einer Funktion sein"};
    case CalcErrorCode::AmbiguousComma:
        return {u"Niejednoznaczny przecinek w %1(…): ułamek zapisz z kropką, a argumenty rozdziel średnikiem",
                u"Ambiguous comma in %1(…): write decimals with a dot or separate arguments with “;”",
                u"Mehrdeutiges Komma in %1(…): schreib Dezimalzahlen mit Punkt oder trenne Argumente mit „;“"};
    }
    return {u"Błąd obliczenia", u"Calculation error", u"Rechenfehler"};
}

} // namespace

QString CalcError::message(CalcLocale locale) const
{
    const Message m = messageFor(code);
    const char16_t *words = m.en;
    switch (locale) {
    case CalcLocale::Polish:
        words = m.pl;
        break;
    case CalcLocale::German:
        words = m.de;
        break;
    case CalcLocale::English:
        break;
    }
    QString text = QString::fromUtf16(words);
    if (text.contains(u"%1"))
        text = text.arg(arg);
    return text;
}

QString booleanWord(bool value, CalcLocale locale)
{
    switch (locale) {
    case CalcLocale::Polish:
        return value ? QStringLiteral("prawda") : QStringLiteral("fałsz");
    case CalcLocale::German:
        return value ? QStringLiteral("wahr") : QStringLiteral("falsch");
    case CalcLocale::English:
        break;
    }
    return value ? QStringLiteral("true") : QStringLiteral("false");
}

} // namespace brulion::calc
