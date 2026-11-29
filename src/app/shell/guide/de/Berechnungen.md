---
tags: [dokumentation]
brulion: document
---
# Berechnungen

Brulion hat einen eigenen Rechner, der direkt in deinen Notizen rechnet. In der Datei bleibt nur, was du eingetippt hast; die Ergebnisse werden laufend berechnet und daneben angezeigt, im Zahlenformat der App-Sprache (auf Deutsch `42,5`, auf Englisch `42.5`).

## `calc`-Blöcke
Ein Block mit der Sprache `calc` rechnet Zeile für Zeile, mit gemeinsamen Variablen:

```calc
preis = 12,50
stückzahl = 4
preis * stückzahl
rabatt = 15%
ans - rabatt
5 km in mi
20% von 150
```

- `name = ausdruck` legt eine Variable an (Namen dürfen Umlaute und andere Buchstaben mit Akzent enthalten), `f(x) = x^2` — eine Funktion.
- `ans` ist das vorherige Ergebnis.
- Prozente: `x + 10%`, `x - 10%`, `20% von x` (auch `of`), `x as % of y`.
- Einheiten: `5 km`, `3 h + 20 min` (oder `3 Stunden + 20 Minuten`), `100 km / 2 h`, `20°C in °F`; umgerechnet wird mit dem Wort `in` oder `to`.
- Währungen sind Beschriftungen, die durch die Rechnung mitgehen: `12 € + 5 €`, `$10`, `12 zł`. Zwischen verschiedenen Währungen rechnet Brulion nie um.
- `#` und `//` leiten einen Kommentar ein. Text vor einem Doppelpunkt ist eine Beschriftung: `Miete: 1200 €`.
- Das Dezimalkomma funktioniert wie der Punkt: `12,50` ist 12,5. In einem Funktionsaufruf trennst du die Argumente mit einem Semikolon — dann ist ein Komma in einer Zahl immer ein Dezimalkomma: `round(2,345; 2)`, `max(1,5; 2)`. Ohne Semikolon trennt ein Komma zwischen Ziffern die Argumente (`pow(2,5)` ist 2⁵), es sei denn, die eingebaute Funktion bekäme dann zu viele Argumente — dann ist es ein Dezimalkomma (`sqrt(2,25)` ist 1,5). Passen beide Lesarten, wie in `round(2,5)` oder `runden(netto * 1,23)`, zeigt Brulion einen Fehler, statt zu raten: Setz ein Semikolon oder nimm einen Punkt.
- Funktionen: `sum`/`summe`, `avg`/`average`/`durchschnitt`/`mittelwert`, `min`, `max`, `count`/`anzahl`, `median`, `round`/`runden`, `floor`, `ceil`, `abs`, `sqrt`/`wurzel`, `pow`/`potenz`, `exp`, `ln`, `log`, Trigonometrie, `if`/`wenn`. Auch die polnischen Namen (`suma`, `średnia`, `zaokr`, `jeśli`) und die polnischen Wörter `z`, `od`, `jako`, `na`, `w` funktionieren.

### Summen
Das Wort `summe` (oder `gesamt`, `total`) allein in einer Zeile addiert die Ergebnisse darüber, bis hinauf zu einer Leerzeile, und `durchschnitt` bildet ihren Mittelwert:

```calc
Miete: 1200 €
Strom: 180 €
Internet: 60 €
summe
```

## Berechnungen im Text
Inline-Code, der mit `=` beginnt, zeigt ein Ergebnis. Ein Jahr hat in vollen Wochen `= 52 * 7` Tage. Variablen aus früheren `calc`-Blöcken derselben Seite stehen zur Verfügung, ebenso die Zahleneigenschaften der Seite. Was der Rechner nicht ausrechnen kann, wird als [[Abfragen#Dataview-Abfragen aus Obsidian|Dataview-Inline-Abfrage]] gelesen (`= this.file.name`).

## Tabellen mit Formeln
Eine Tabellenzelle, die mit `=` beginnt, ist eine Formel:

| Produkt | Preis | Menge | Gesamt |
|---|---:|---:|---:|
| Heft | 8,50 | 3 | =[Preis]*[Menge] |
| Stift | 3 | 10 | =[Preis]*[Menge] |
| Mappe | 12 | 2 | =[Preis]*[Menge] |
| **Gesamt** | | | =summe(above) |

Bezüge:

| Schreibweise | Bedeutung |
|---|---|
| `[Preis]` | die Zelle in derselben Zeile, in der Spalte mit der Überschrift „Preis“ |
| `A1`, `C3` | eine Zelle: der Buchstabe der Spalte und die Nummer der Datenzeile (1 = die erste unter der Überschrift) |
| `A1:A5`, `B:B` | ein Bereich, eine ganze Spalte |
| `above`, `below`, `left`, `right` | alle Zahlen darüber, darunter, links, rechts |

Gewöhnliche Zellen werden so gelesen, wie man sie schreibt: `12,50 €`, `23%`. Ein Fehler in einer Formel erscheint als `#ERR` (fahr mit der Maus darüber, um den Grund zu sehen), eine Schleife als `#CYCLE`. Du bearbeitest die Tabelle wie eine Tabellenkalkulation, und Brulion schreibt sie als Markdown zurück.

Zeilen und Spalten änderst du im Zellenmenü: Klick mit der rechten Maustaste auf die Zelle (auf dem Telefon tippst du auf die Zelle und wählst **Mehr** in der Leiste über der Tastatur). Unter **Zeile** und **Spalte** kannst du eine neue einfügen, sie verschieben oder löschen und die Ausrichtung einer Spalte festlegen. Auch in einer Zelle funktionieren Tastenkürzel: **Ctrl+Enter** fügt darunter eine Zeile ein, **Alt+↑/↓** verschiebt die Zeile und **Alt+←/→** die Spalte. Jede Änderung machst du mit **Ctrl+Z** rückgängig.

Formeln zeigen weiterhin auf dieselben Zellen: Fügst du über der Zelle `B2` eine Zeile ein, ändert sich der Bezug in einer Formel zu `B3`. Löschst du eine Zeile oder Spalte, auf die sich eine Formel bezieht, erscheint in ihrem Text `REF!` und in der Zelle `#ERR`.

Eine Tabelle sortierst und filterst du über das Spaltenmenü, tauschst sie per CSV mit einer Tabellenkalkulation aus und zeigst ihre Zahlen in einem Diagramm — siehe [[Tabellen und Diagramme|Tabellen und Diagramme]].

Eine Tabelle oder einen Rechenblock fügst du mit den Befehlen `/Tabelle` und `/Berechnung` ein. Siehe auch [[Tags und Eigenschaften|Eigenschaften]], mit deren Werten du rechnen kannst.

Mathematische Formeln sind etwas anderes als Berechnungen: Brulion setzt sie in deinen Notizen, berechnet aber nicht ihren Wert — siehe [[Mathematische Formeln|Mathematische Formeln]].
