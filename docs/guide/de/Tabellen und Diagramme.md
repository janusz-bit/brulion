---
tags: [dokumentation]
aliases: [Tabellen, Diagramme, CSV, Tabellen sortieren, Tables and charts]
brulion: document
---
# Tabellen und Diagramme

Eine Tabelle in einer Notiz ist eine gewöhnliche Markdown-Tabelle, die Brulion wie eine Tabellenkalkulation anzeigt: mit Formeln (siehe [[Berechnungen#Tabellen mit Formeln|Berechnungen]]), Sortieren, Filtern, Austausch mit Tabellenkalkulationen per CSV und Diagrammen. In der Datei steht nur Text, lesbar in jeder App.

## Sortieren
Klick mit der rechten Maustaste auf eine Zelle oder einen Spaltenkopf (auf dem Telefon tippst du auf die Zelle und wählst **Mehr**), dann auf **Spalte → Aufsteigend sortieren** oder **Absteigend sortieren**. Probier es an dieser Tabelle aus:

| Obst | Preis pro kg | Gepflückt |
|---|--:|---|
| Pflaumen | 7,50 € | 15.09.2026 |
| Birnen | 9 € | 3. September 2026 |
| Preiselbeeren | 24 € | 2026-10-02 |
| Stachelbeeren | 12,80 € | 2026-07-10 |
| Aprikosen | 5 € | |
| **Summe** | =sum(above) | |

- Zahlen werden nach ihrem Wert geordnet (`9 €` vor `12,80 €`), Datumsangaben nach dem Tag — auch in Worten geschriebene — und Text alphabetisch, mit Zahlen in ihrer natürlichen Reihenfolge (`Raum 2` vor `Raum 10`) und polnischen Buchstaben in polnischer Reihenfolge (`Ł` nach `L`, `Ż` am Ende).
- Leere Zellen kommen immer ans Ende. Zeilen mit demselben Wert behalten ihre bisherige Reihenfolge.
- Eine Summenzeile (wie **Summe**, deren Formel die Spalte darüber addiert) bleibt unten.
- Das Sortieren ordnet die Zeilen in der Datei um — jede Zeile bleibt genau so, wie sie geschrieben wurde. Rückgängig machst du es mit **Ctrl+Z**.

## Filtern
**Zeilen filtern** im Tabellenmenü zeigt unter dem Kopf in jeder Spalte ein Feld. Zeilen, die nicht passen, verschwinden aus der Ansicht — in der Datei ändert sich nichts, und der Filter gilt, solange die Seite geöffnet ist. Eine Spalte mit Filter hat einen Trichter im Kopf, und unter der Tabelle siehst du, wie viele Zeilen angezeigt werden, dazu die Schaltfläche **Filter zurücksetzen**.

| Eingabe | Zeigt |
|---|---|
| `beer` | Zellen, die „beer“ enthalten (ohne Rücksicht auf Groß- und Kleinschreibung und Akzente) |
| `!beer` | Zellen ohne „beer“ |
| `> 10`, `<= 7,50`, `= 9` | Zahlen, die größer, kleiner oder gleich sind |
| `>= 2026-09-01` | Datumsangaben ab dem 1. September 2026 |
| `=` / `!=` | leere Zellen / Zellen mit Inhalt |

Die Summenzeile bleibt immer sichtbar und zählt alle Zeilen, auch die ausgeblendeten.

## Zwischen Zellen wechseln und sie auswählen
Mit der Tastatur funktioniert eine Tabelle wie eine Tabellenkalkulation:

- **Tab** und **Shift+Tab** gehen zur nächsten und zur vorherigen Zelle (**Tab** in der letzten Zelle fügt eine Zeile hinzu), **Enter** zur Zelle darunter (in der letzten Zeile fügt es eine hinzu), die **Pfeiltasten** zur benachbarten Zelle — **↑** und **↓** immer, **←** und **→**, wenn der Cursor am Rand des Zellentexts steht. **Home** und **End** gehen an den Anfang und das Ende des Texts. **Esc** verlässt die Zelle.
- **Shift+Pfeiltasten** oder **Shift+Klick** wählen ein Rechteck aus Zellen aus. **Ctrl+C** kopiert sie als Text für eine Tabellenkalkulation (Tabulatoren zwischen den Spalten, Formeln als ihre Ergebnisse), **Ctrl+X** schneidet sie aus, **Delete** leert sie, **Ctrl+V** fügt ein. Das Kontextmenü hat außerdem **Zellen als Markdown kopieren**.
- **Ctrl+V** in einer Zelle übernimmt Text aus einer Tabellenkalkulation (oder CSV, eine Markdown-Tabelle oder einfach Zeilen) und füllt damit die Zellen nach unten und nach rechts; fehlende Zeilen unten werden hinzugefügt, Spalten, die nicht hineinpassen, weggelassen. Ein einzelner Wert, der über eine Auswahl eingefügt wird, füllt sie ganz. Jede Änderung ist ein Schritt von **Ctrl+Z**.
- Sind Zellen ausgewählt, bearbeitet **Enter** oder **F2** die erste von ihnen, und ein getipptes Zeichen ersetzt ihren Text.
- Ändert eine Synchronisierung oder ein anderes Programm die Datei, während du in einer Zelle schreibst, landet dein Text trotzdem in seiner eigenen Zeile. Wurde genau diese Zelle auch geändert, bleibt beides: die Zeile aus der Datei und direkt darunter die Zeile mit deinem Text.

## CSV: Tabellenkalkulationen
- **Als CSV kopieren** im Tabellenmenü kopiert die Tabelle in die Zwischenablage, und **Als CSV speichern…** speichert sie in eine Datei, die du in Excel, LibreOffice oder Google Sheets öffnest. Formeln kommen als ihre Ergebnisse in die Datei.
- `/Tabelle aus CSV…` fügt eine Tabelle aus einer CSV-Datei ein. Brulion erkennt selbst, ob die Werte durch Kommas, Semikolons oder Tabulatoren getrennt sind, und kommt mit Anführungszeichen, Buchstaben mit Akzenten und Umlauten (auch in Dateien aus älteren Excel-Versionen) und Zeilenumbrüchen in Zellen zurecht. Werte kommen als Text an — auch solche, die in der Tabellenkalkulation Formeln waren.

## Diagramme
Ein `chart`-Block zeichnet ein Diagramm aus den Zahlen auf der Seite. Am einfachsten tippst du `/Tabellendiagramm` unter einer Tabelle:

| Monat | Umsatz | Kosten |
|---|--:|--:|
| Januar | 4200 | 3100 |
| Februar | 3900 | =B1-500 |
| März | 5100 | 3300 |
| Summe | =sum(above) | =sum(above) |

```chart
type: bar
title: Erstes Quartal
```

Das Diagramm nimmt die Tabelle direkt darüber: die Beschriftungen aus der ersten Spalte, die Werte aus den Spalten mit Zahlen (ohne die Summenzeile) und Formeln als ihre Ergebnisse. Änderst du eine Zahl in der Tabelle, ändert sich das Diagramm sofort. Klick auf das Diagramm, um seine Beschreibung zu bearbeiten.

| Schlüssel | Bedeutung |
|---|---|
| `type:` | `bar`, `line` oder `pie` |
| `table:` | `above` (Standard) oder die Nummer der Tabelle auf der Seite, z. B. `2` |
| `calc:` | Daten aus einem `calc`-Block: `above` oder seine Nummer |
| `query:` | Daten aus einer [[Abfragen|Abfrage]]: die Zahl der Ergebnisse in jeder Gruppe, z. B. `query: type:tasks tag:arbeit group:status` |
| `labels:` | die Spalte mit den Beschriftungen (Name im Kopf oder Buchstabe) |
| `values:` | die Spalten mit den Werten, durch Kommas getrennt: `Umsatz, Kosten` |
| `title:` | der Titel über dem Diagramm |

Die polnischen Schlüssel und Werte funktionieren auch (`typ: słupkowy`, `tabela: powyżej`…).

Ein Kreisdiagramm der Ausgaben aus einem Rechenblock:

```calc
Miete: 1800
Essen: 1200
Transport: 350
```

```chart
type: pie
calc: above
```

Brulion zeichnet Diagramme selbst, in den Farben des Designs — hell und dunkel —, ohne Internet und ohne etwas aus der Notiz auszuführen. Ein Bildschirmleser liest den Typ des Diagramms, seinen Titel und alle Werte vor. Im HTML-Export ist ein Diagramm ein Bild, und darunter kannst du seine Werte und seine Quelle aufklappen. Wenn etwas nicht passt (es gibt keine Tabelle, keine Spalte mit diesem Namen oder keine Zahlen), zeigt Brulion die Beschreibung des Diagramms und darunter, was fehlt.

Flussdiagramme, Sequenzdiagramme und Kreisdiagramme, die für sich stehen, ohne Tabelle, beschreibt die Seite [[Diagramme|Diagramme]].
