---
tags: [dokumentation]
brulion: document
---
# Abfragen

Ein Block mit der Sprache `query` sammelt Aufgaben, Blöcke, Seiten oder Erinnerungen aus dem ganzen Notizbuch und zeigt sie live an. Aufgaben kannst du direkt in den Ergebnissen abhaken. Hier sind die Seiten mit dem Tag #dokumentation, also alle Seiten dieses Notizbuchs:

```query
type:pages tag:dokumentation sort:page
```

Füge eine Abfrage mit dem Befehl `/Abfrage` oder mit der Schaltfläche „Als Abfrage anzeigen“ in der Ansicht [[Aufgaben|Aufgaben]] ein. Standardmäßig hat das Ergebnis höchstens 500 Einträge; füge `limit:20` hinzu, um es zu kürzen.

## Syntax
- Trenne Bedingungen durch Leerzeichen oder Zeilenumbrüche. **Alle** Bedingungen müssen erfüllt sein; durch Kommas getrennte Werte bedeuten „oder“ (`status:todo,doing`).
- Ein Minus vor einer Bedingung kehrt sie um: `-tag:privat`, `-kaufen`.
- `//` leitet einen Kommentar bis zum Zeilenende ein, und eine Zeile, die mit `# ` beginnt, ist ein Kommentar (zum Beispiel der Titel der Abfrage).
- Kurzformen: Ein einfaches Wort durchsucht den Text, `#arbeit` steht für `tag:arbeit`, `[[Seite]]` für `ref:Seite`.
- Schlüssel und Werte hängen nicht von Groß-/Kleinschreibung oder Akzenten ab, und es gibt sie auf Englisch, auf Deutsch und auf Polnisch: `art:aufgaben status:offen priorität:hoch` ist `type:tasks status:open priority:high`, und `stan:otwarte priorytet:wysoki` ebenso, daher funktionieren auch Abfragen aus englischen und polnischen Notizen. Umlaute darfst du ausschreiben (`faellig:` ist `fällig:`, `prioritaet:hoechste` ist `priorität:höchste`), und die Sprachen lassen sich in einer Abfrage mischen. Die Tabelle unten nennt die deutschen Wörter in Klammern.
- Auch Datumsangaben in Bedingungen funktionieren auf Englisch, Deutsch und Polnisch (`fällig:heute`, `fällig:überfällig`, `erinnerung:diese-woche`, ebenso ausgeschrieben `faellig:ueberfaellig`, `naechsten-monat`) — siehe unten.
- Wenn du eine Seite umbenennst oder eine Seite oder einen Ordner verschiebst, ändern sich die Filter `tag:`, `ref:`, `[[…]]`, `page:` und `path:`, die sie nennen, mit (ein Name mit Leerzeichen kommt in `[[…]]`: `tag:[[Mein Haus]]`).

## Die wichtigsten Schlüssel
| Schlüssel | Was er tut |
|---|---|
| `type:` (`art:`, `typ:`) | `tasks` (`aufgaben`), `blocks` (`blöcke`), `pages` (`seiten`, `notizen`), `reminders` (`erinnerungen`) |
| `status:` (`zustand:`) | `todo` (`zu-erledigen`), `doing` (`in-arbeit`), `done` (`erledigt`, `fertig`), `cancelled` (`abgebrochen`, `storniert`), `deferred` (`zurückgestellt`, `verschoben`, `wartet`), `open` (`offen`: todo + doing), `closed` (`geschlossen`, `abgeschlossen`: done + cancelled), `all` (`alle`). Wörter mit Leerzeichen in Anführungszeichen: `status:"in Arbeit"` |
| `priority:` (`priorität:`, `prio:`) | `highest` (`höchste`), `high` (`hoch`), `medium` (`mittel`), `low` (`niedrig`), `lowest` (`niedrigste`), `none` (`keine`, `normal`) |
| `tag:` (`tags:`) | ein Tag; `projekt` erfasst auch `projekt/haus` |
| `page:` (`seite:`) | eine Seite nach Titel, Pfad oder Alias; `this` (`diese`, `aktuelle`, `hier`) ist die Seite mit der Abfrage |
| `path:` (`pfad:`, `ordner:`) | der Anfang eines Pfads, z. B. `Projekte/` |
| `ref:` (`verweis:`, `link:`) | Elemente, die auf eine Seite verlinken oder ihren Tag tragen (`ref:Haus` erfasst auch `#haus`) |
| `due:` (`fällig:`, `frist:`, `termin:`), `scheduled:` (`geplant:`), `start:` (`beginn:`, `anfang:`), `done:` (`erledigt:`), `created:` (`erstellt:`) | eine Bedingung für ein Datum einer Aufgabe |
| `remind:` (`erinnerung:`) | eine Bedingung für das Datum einer Erinnerung |
| `date:` (`datum:`) | eine Bedingung für ein Journaldatum (`tag:` meint immer das Schlagwort einer Notiz, nie den Kalendertag) |
| `is:` (`ist:`) | `blocked` (`blockiert`) — die Aufgabe wartet auf eine Aufgabe, die nicht erledigt ist (`⛔`), `blocking` (`blockierend`) — eine andere Aufgabe wartet auf sie, `running` (`läuft`, `laufend`) — ihr Timer läuft, `tracked` (`erfasst`) — für sie ist Zeit erfasst; `-is:blocked` sind die Aufgaben, die nicht blockiert sind |
| `sort:` (`sortieren:`) | z. B. `sort:due,-priority` oder `sortieren:fällig,-priorität`; ein Minus kehrt die Reihenfolge um. Wörter: `due` (`fällig`, `frist`), `scheduled` (`geplant`), `start` (`beginn`), `done` (`erledigt`), `created` (`erstellt`), `remind` (`erinnerung`), `date` (`datum`), `priority` (`priorität`), `status`, `page` (`seite`, `titel`), `path` (`pfad`); jedes andere Wort ist eine Eigenschaft: `sort:-kosten` |
| `group:` (`gruppieren:`) | `page` (`seite`), `due` (`fällig`, `frist`), `scheduled` (`geplant`), `date` (`datum`), `tag`, `status`, `priority` (`priorität`) oder eine Eigenschaft: `group:phase` |
| `limit:` | die höchste Anzahl an Ergebnissen |
| `key::value` | eine Eigenschaft — siehe unten |
| `view:` (`ansicht:`) | `table` (`tabelle`), `board` (`kanban`), `gallery` (`galerie`, `karten`), `calendar` (`kalender`), `list` (`liste`) — siehe unten |
| `columns:` (`spalten:`), `summary:` (`zusammenfassung:`) | die Spalten einer Ansicht und ihre Summen, Durchschnitte… — siehe unten |

Heißt eine deiner Eigenschaften wie eines dieser Wörter (`datum`, `titel`, `frist`…), meinen `sort:`, `group:` und `columns:` das eingebaute Feld; zwei Doppelpunkte hinter dem Namen meinen immer deine Eigenschaft: `sortieren:datum::`, `spalten:titel,frist::`.

## Datumsangaben in Bedingungen
Die Operatoren `<`, `<=`, `>`, `>=` stehen vor dem Ausdruck; ohne Operator muss das Datum in den angegebenen Tag oder Zeitraum fallen. Alle Ausdrücke funktionieren auf Englisch, Deutsch und Polnisch (Umlaute darfst du ausschreiben, z. B. `ueberfaellig`, `naechste-woche`, `uebermorgen`; Leerzeichen in Anführungszeichen oder `_` ersetzen `-`):

- Tage: `heute` (`today`), `morgen` (`tomorrow`), `gestern` (`yesterday`), `übermorgen`, `vorgestern`, `2026-10-15`,
- Wochentage: `montag`…`sonntag` (`sonnabend`, auch `monday`…`sunday`), allein für das nächste Vorkommen nach heute oder mit `diesen-`/`nächsten-`/`letzten-` (`fällig:freitag`, `fällig:nächsten-montag`),
- Verschiebungen: `+7d` / `+7tage` (`+1tag`, `-2tagen`), `-2w` / `-2wochen`, `+1m` / `+1monat`, `+1y` / `+1j` / `+1jahr` (`+2t` bleibt polnisch für Wochen),
- Zeiträume: `diese-woche` (`this-week`, `woche`), `nächste-woche` (`next-week`), `letzte-woche` (`last-week`, `vorwoche`), `dieser-monat` / `nächsten-monat` / `letzter-monat` (`this-month`, `next-month`, `last-month`, `vormonat`), `dieses-jahr` / `nächstes-jahr` / `letztes-jahr` (`vorjahr`)…,
- ein Bereich: `heute..+7tage`, `today..+7d`, `heute..nächste-woche`,
- Wörter (ohne Operator): `überfällig` (`overdue`, `verspätet`), `keine` / `ohne` (`none`), `beliebig` / `vorhanden` (`any`).

Beispiel: `due:<=+7d` — oder `fällig:<=+7tage` — bedeutet „innerhalb einer Woche fällig, überfällige eingeschlossen“; `fällig:überfällig` zeigt offene überfällige Aufgaben.

## Beispiele
- `type:tasks status:open tag:arbeit due:<=+7d sort:due` — unerledigte Aufgaben mit dem Tag #arbeit für die kommende Woche,
- `art:aufgaben status:offen tag:arbeit fällig:<=+7tage sortieren:fällig` — dieselbe Abfrage mit deutschen Wörtern,
- `status:"in Arbeit",wartet priorität:höchste,hoch gruppieren:seite` — was läuft oder wartet und wichtig ist, nach Seiten,
- `remind:this-week` (oder `erinnerung:diese-woche`) — Erinnerungen für diese Woche,
- `type:pages tag:projekt sort:page` — Projektseiten,
- `ref:this` — Blöcke, die auf diese Seite verlinken oder ihren Tag tragen,
- `type:tasks ref:this status:open group:page` — unerledigte Aufgaben, die mit dieser Seite zu tun haben, gruppiert,
- `status:open -is:blocked sort:due` — was du jetzt sofort erledigen kannst (ohne Aufgaben, die auf etwas warten).

Siehe auch [[Erinnerungen und Alarme|Erinnerungen und Alarme]]. Enthält eine Abfrage einen Fehler, erscheint anstelle der Ergebnisse eine Beschreibung dessen, was zu korrigieren ist.

## Eigenschaften
Zwei Doppelpunkte filtern nach einer Eigenschaft — einer Seite (ihr Frontmatter oder `key:: value`-Zeilen am Anfang) oder eines Blocks (seine eigenen `key:: value`-Zeilen, sonst die seines übergeordneten Blocks, sonst die seiner Seite):

- `status::erledigt`, `status::"in Arbeit"` — Text (Groß-/Kleinschreibung und Akzente spielen keine Rolle); eine Liste passt, wenn eines ihrer Elemente passt,
- `kosten::>100`, `kosten::<=1200`, `kosten::100..200` — Zahlen als Zahlen,
- `due::<today`, `due::this-week`, `due::today..+7d` (auch `frist::<heute`, `frist::diese-woche`, `frist::überfällig`) — Daten, wie bei den Datumsbedingungen oben,
- `verantwortlich::[[Max Mustermann]]` — ein Link zu dieser Seite (ein Alias funktioniert auch),
- `dringend::ja`, `dringend::nein` (auch `wahr` / `falsch`, `true` / `false`, `yes` / `no`, `tak` / `nie`) — ein Kontrollkästchen,
- `name::*haus*` — ein Muster,
- `due::none` (`keine`, `leer`) — keine solche Eigenschaft (oder eine leere), `bewertung::any` (`beliebig`, `vorhanden`) — die Eigenschaft ist vorhanden; in Anführungszeichen ist es immer der Text selbst: `status::"keine"`,
- `-status::erledigt` — alles andere; Werte nach einem Komma bedeuten „oder“: `status::geplant,"in Arbeit"`.

Ein Schlüssel hängt nicht von Groß-/Kleinschreibung oder Akzenten ab (`gebuhr::` findet `Gebühr`); einer mit Leerzeichen kommt in Anführungszeichen: `"Abgabe am"::2026-11-01`. Bei Seiten nehmen `sort:` und `group:` auch Namen von Eigenschaften (`type:pages sort:-kosten group:status`); `status::` mit zwei Doppelpunkten meint immer die Eigenschaft, auch bei Aufgaben.

```text
type:pages tag:projekt status::"in Arbeit",geplant kosten::>100 sort:-kosten
type:tasks phase::einkauf status:open
```

## Ansichten: Tabellen, Boards, Galerien, Kalender
`view:` zeigt die Ergebnisse anders an — und lässt dich sie direkt dort ändern:

- `view:table` — eine Tabelle: `columns:` wählt ihre Spalten (`title`, `status`, `due`, `tags`, `path`, `folder`, `mtime`, `size`, `date`… — auf Deutsch `titel`, `zustand`, `fällig`, `pfad`, `ordner`, `geändert`, `größe`, `datum` — oder eine beliebige Eigenschaft), und eine Spalte `"Brutto = kosten * 1.23"` ist eine Formel (die Funktionen von Dataview: `round`, `dateformat`, `length`…). `summary:kosten=sum,bewertung=average` fügt unter den Spalten Ergebnisse hinzu (auch `min`, `max`, `median`, `count`, `unique`, `earliest`, `latest`…; auf Deutsch `summe`, `durchschnitt`, `anzahl`, `eindeutig`, `früheste`, `späteste`…). Klick auf eine Zelle, um sie zu ändern: Brulion schreibt diese eine Eigenschaft in die Seite (oder in die `key::`-Zeile einer Aufgabe) und lässt alles andere, wie es ist; Ctrl+Z macht das auf dieser Seite rückgängig, und die Änderung einer anderen Seite hat **Rückgängig** in ihrer Meldung. Ein Klick auf den Kopf einer Spalte sortiert nach ihr; ihr Menü (Rechtsklick, langes Drücken) verschiebt sie oder blendet sie aus; **Spalten** fügt eine hinzu. Das ändert `sort:` und `columns:` der Abfrage selbst.
- `view:board` — ein Board: Spalten nach `group:` (Aufgaben standardmäßig nach Status), Karten, die du mit der Maus in eine andere Spalte ziehst — auf dem Telefon, nachdem du einen Finger auf der Karte gehalten hast. Lässt du eine Karte los, wird der Wert der Spalte geschrieben: der Status der Aufgabe oder die Eigenschaft (`group:phase`). **+** in einer Spalte fügt eine Seite (oder eine Aufgabe) mit diesem Wert hinzu.
- `view:gallery` — Karten mit dem Titelbild jeder Seite oder ihrem ersten Bild.
- `view:calendar` — ein Monat mit den Zeilen an ihren Daten (Aufgaben nach ihrem Fälligkeitsdatum, Seiten nach einer Datumseigenschaft oder `group:date-property`); zieh einen Eintrag auf einen anderen Tag, um ihn zu verschieben; die Pfeile wechseln den Monat.
- `view:list` — eine Zeile pro Eintrag.

**+** oben legt eine neue Zeile an: eine Seite im Ordner aus dem `path:` der Abfrage, mit ihrem `tag:` und den Werten ihrer `key::value`-Filter — oder, bei Aufgaben, eine Aufgabe auf dieser Seite.

Probier es aus: Das Board unten zeigt die Aufgaben dieser Seite nach Status — zieh eine Karte nach „Erledigt“:

```query
type:tasks page:this view:board
```

- [ ] Über Ansichten lesen
- [/] Ein Board ausprobieren
- [ ] Eine Tabelle meiner Projekte anlegen

```text
type:pages tag:projekt view:table sort:-kosten
columns:title,status,kosten,due,"Brutto = kosten * 1.23"
summary:kosten=sum
```

## Datenbanken aus Obsidian (Bases)
Eine `.base`-Datei aus Obsidian öffnet sich in Brulion als Seite mit ihren Ansichten (Tabelle, Karten, Liste, Kanban-Board sowie einer interaktiven Offline-Karte für Notizen mit `coordinates` oder `latitude`/`longitude`). Ihre Filter (`file.hasTag("buch")`, `file.inFolder("Bücher")`, `status != "erledigt"`), Formeln (`preis.toFixed(2)`, `if(…)`), Anzeigenamen, Sortierung, Gruppen, Limits und Zusammenfassungen funktionieren wie in Obsidian. Eine Notiz zeigt die Ansicht einer Datenbank dort, wo sie sie einbettet — `![[Bücher.base]]` oder `![[Bücher.base#Aktuelle Lektüre]]` für die Ansicht mit diesem Namen —, und ein Codeblock mit der Sprache `base` zeigt das YAML einer Datenbank direkt in einer Notiz. Das Bearbeiten einer Zelle oder Ziehen einer Karte schreibt die Eigenschaft der Notiz, und eine Änderung der Sortierung oder der Spalten wird in die Datenbank zurückgeschrieben — nur diese Zeilen ändern sich. Reguläre Ausdrücke und Funktionen von Plugins melden, dass sie nicht unterstützt werden, statt zu scheitern.

## Datenbank-Tabelle mit der Tastatur
Die Tabelle einer Datenbank ist ein Raster aus Zellen, in dem du ohne Maus arbeitest, wie in einer Tabellenkalkulation. Klicke eine Zelle an oder erreiche die Tabelle mit Tab: Diese Zelle trägt den **Zellcursor**, einen blauen Rahmen innerhalb der Zelle. Unter macOS drückst du überall Cmd statt Ctrl; alle Tasten stehen in den [[Tastenkürzel#Datenbank-Tabelle|Tastenkürzeln]].

- **Bewegen:** Die Pfeiltasten gehen von Zelle zu Zelle und halten am Rand der Tabelle an; **Home** / **End** gehen zur ersten / letzten Zelle der Zeile, **Ctrl+Home** / **Ctrl+End** zur ersten / letzten Zelle der Tabelle. **Tab** / **Shift+Tab** gehen zur nächsten / vorherigen Zelle und weiter in die nächste / vorherige Zeile; nach der letzten Zelle (vor der ersten) verlässt der Fokus die Tabelle, die Tastatur bleibt also nie darin hängen.
- **Auswählen:** Halte **Shift** mit den Pfeiltasten, Home oder End gedrückt — oder klicke eine Zelle mit Shift an —, um das Rechteck zwischen der Zelle, bei der du anfängst, und dem Cursor auszuwählen; **Ctrl+A** wählt alle Zellen aus, **Esc** kehrt zu der einen Zelle mit dem Cursor zurück. Eine Auswahl aus mehreren Zellen ist mit der Auswahlfarbe gefüllt.
- **Bearbeiten:** **Enter** oder **F2** öffnet die Zelle, ebenso das Tippen — was du tippst, ersetzt den Wert der Zelle (eine Datumszelle öffnet sich mit ihrem Datum). Im Feld speichert **Enter**, **Tab** / **Shift+Tab** speichern und gehen zur nächsten / vorherigen Zelle, **Esc** verwirft das Getippte, und ein Klick woandershin speichert. Ein Kontrollkästchen aktivierst oder deaktivierst du mit der **Leertaste** oder **Enter**; auf dem Link der ersten Spalte öffnet **Enter** die Notiz der Zeile. **Delete** oder **Backspace** leert die ausgewählten Zellen (ein Kontrollkästchen wird deaktiviert).
- **Kopieren und Einfügen:** **Ctrl+C** kopiert die ausgewählten Zellen als tabulatorgetrennten Text, **Ctrl+X** schneidet sie aus — füge sie in eine Tabellenkalkulation ein (Excel, LibreOffice, Google Tabellen), und sie landen in Zellen; dort kopierte Zellen lassen sich zurück in die Tabelle einfügen. **Ctrl+V** füllt Zellen ab der linken oberen Zelle der Auswahl, so weit der kopierte Block und die Tabelle reichen; über den Rand der Tabelle hinaus wird nichts geschrieben. Ein einzelner kopierter Wert füllt die ganze Auswahl, und ein Block wiederholt sich in einer Auswahl, die ein ganzes Vielfaches von ihm ist. Zellen, die sich nicht bearbeiten lassen (eine Formel, ein Feld der Datei wie ihr Name), bleiben, wie sie sind; ein Kontrollkästchen nimmt `true` / `false`, `1` / `0`, `yes` / `no` oder `x`.
- **Rückgängig:** **Ctrl+Z** nimmt den letzten Schritt zurück, **Ctrl+Y** (oder Ctrl+Shift+Z) wiederholt ihn. Ein Einfügen, ein Ausschneiden oder Delete über viele Zellen ist ein Schritt: ein Ctrl+Z — oder **Rückgängig** in der Benachrichtigung, die dann erscheint — holt alle diese Zellen zurück. Die Tabelle merkt sich ihre letzten 100 Schritte, solange die Datenbank geöffnet bleibt.
- **Beim Speichern:** Eine Zelle, die gerade geschrieben wird, ist kurz ausgegraut; eine Zelle, deren Änderung sich nicht speichern ließ, bekommt einen roten Rahmen, und eine Benachrichtigung sagt, wie viele Zellen nicht geändert wurden.

Gruppenüberschriften und die Zusammenfassungszeile sind keine Zellen des Rasters, und die Zeilen einer eingeklappten Gruppe werden übersprungen.

## Dataview-Abfragen aus Obsidian
Ein mit Obsidian geteilter Vault enthält oft Abfragen des Plugins Dataview. Brulion zeigt auch deren Ergebnisse: Ein Codeblock mit der Sprache `dataview` listet Seiten, eine Tabelle oder Aufgaben auf, nur zum Lesen — abhaken lassen sich nur die Aufgaben.

```text
TABLE status, budget AS "Budget" FROM #projekt WHERE status != "erledigt" SORT budget DESC
```

- `LIST`, `TABLE` (Spalten mit `AS "Name"`, `WITHOUT ID` blendet die Seitenspalte aus), `TASK` und `CALENDAR` (unten),
- `FROM #tag`, `FROM "Ordner"`, `FROM [[Seite]]` (Seiten, die darauf verlinken), kombiniert mit `AND`, `OR` und `-`,
- `WHERE`, `SORT … DESC`, `GROUP BY`, `FLATTEN`, `LIMIT`,
- Felder aus dem Frontmatter und aus `key:: value`-Zeilen sowie `file.name`, `file.mtime`, `file.tags`, `file.tasks`…,
- Datumsangaben wie `date(today) + dur(7 days)` und die Funktionen von Dataview (`contains`, `length`, `round`, `dateformat`…).

`CALENDAR termin` zeigt einen Monat mit einem Punkt für jede Seite am Tag ihres Datums (hier das Feld `termin`; `file.day` ist das Datum einer Tagesnotiz). Die Pfeile wechseln den Monat; tippe auf einen Tag, um seine Seite zu öffnen oder eine seiner Seiten auszuwählen.

Eine **Inline-Abfrage** ist Inline-Code, der mit `=` beginnt, wie in Dataview: Diese Seite heißt `= this.file.name`, und in einer Woche ist `= date(today) + dur(1 week)`. Sie zeigt den Wert, und in der Datei bleibt die Abfrage stehen. Derselbe Code ist auch eine [[Berechnungen#Berechnungen im Text|Berechnung im Text]]: Hat der Rechner ein Ergebnis (`= 52 * 7`), wird dieses Ergebnis angezeigt; Dataview liest nur, was der Rechner nicht kann.

Brulion liest diese Abfragen selbst und führt nie Skripte aus: `dataviewjs`-Blöcke und `$= …`-Abfragen bleiben Code (sie sind JavaScript), und Funktionen mit regulären Ausdrücken melden, dass sie nicht unterstützt werden.
