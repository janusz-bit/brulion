---
tags: [dokumentation]
brulion: document
---
# Aufgaben

Eine Aufgabe ist ein Listenpunkt mit einem Kontrollkästchen. Die Schreibweise ist mit dem Obsidian-Plugin Tasks kompatibel, sodass Aufgaben auch in anderen Apps lesbar bleiben.

## Status
| Schreibweise | Status |
|---|---|
| `- [ ]` | offen |
| `- [/]` | in Arbeit |
| `- [x]` | erledigt |
| `- [-]` | abgebrochen |
| `- [>]` | wartend (aufgeschoben) |

**Ctrl+Enter** in einem Block schaltet den Status der Reihe nach weiter (keiner → offen → in Arbeit → erledigt → keiner). Ein Klick auf das Kontrollkästchen hakt die Aufgabe ab oder macht sie wieder offen. Logseq-Markierungen (`TODO`, `DOING`, `DONE`, `LATER`, `NOW`, `WAITING`, `CANCELED`) sind ebenfalls Aufgaben.

## Einen Status wählen
Du kannst jeden Status direkt auswählen, auf drei Wegen:

- **Statusmenü** — Rechtsklick auf das Kontrollkästchen oder langes Drücken darauf. Das Menü enthält Offen, In Arbeit, Erledigt, Wartend, Abgebrochen und Kein Status; der aktuelle Status ist markiert. Es funktioniert überall, wo du ein Kontrollkästchen einer Aufgabe siehst: in einer Notiz und im Journal, in den Ergebnissen von [[Abfragen|Abfragen]], in eingebetteten Blöcken, in den Rückverweisen, auf Tag-Seiten, im Kalender und in der Aufgabenansicht.
- **Tastatur** — **Ctrl+Shift+Enter** im bearbeiteten (oder ausgewählten) Block öffnet dasselbe Menü; die Pfeiltasten wählen den Status, Enter bestätigt, Escape schließt.
- **`/`-Befehl** — tippe in einem Block `/` und den Anfang des Namens: „Aufgabe: offen“, „Aufgabe: in Arbeit“, „Aufgabe: erledigt“, „Aufgabe: wartend“, „Aufgabe: abgebrochen“, „Aufgabe: ohne Status“. Auch Wörter wie `/fertig`, `/zurückgestellt`, `/abgesagt`, `/todo`, `/doing`, `/done` funktionieren. Der Text des Befehls verschwindet; der Rest des Blocks und der Cursor bleiben.

Auf dem Telefon drückst du lange auf die Schaltfläche **Aufgabe** in der Leiste über der Tastatur — das Statusmenü öffnet sich (ein kurzes Tippen schaltet den Status der Reihe nach weiter).

Ein Block, der keine Aufgabe war, wird zu einer Aufgabe. **Kein Status** entfernt das Kontrollkästchen (und das Datum ✅ oder ❌), und der Text bleibt ein gewöhnlicher Listenpunkt. Aufgaben mit Logseq-Markierungen behalten ihren Stil: Aus `TODO` wird `DOING`, aus `LATER` — `NOW`, wartend ist `WAITING`. Eine Statusänderung in einer geöffneten Notiz machst du mit Ctrl+Z rückgängig, in der Aufgabenansicht und im Kalender mit der Schaltfläche „Rückgängig“ in der Benachrichtigung.

## Fälligkeit und andere Datumsangaben
Die Markierungen können irgendwo in der ersten Zeile einer Aufgabe stehen:

| Markierung | Bedeutung |
|---|---|
| `📅 2026-10-20` | Fälligkeitsdatum (Deadline) |
| `⏳ 2026-10-18` | für einen Tag geplant |
| `🛫 2026-10-16` | Beginn |
| `✅ 2026-10-14` | Erledigungsdatum (wird automatisch hinzugefügt) |
| `➕ 2026-10-10` | Erstellungsdatum |
| `⏰ 2026-10-19 18:00` | Erinnerung — siehe [[Erinnerungen und Alarme|Erinnerungen und Alarme]] |

Hinter dem Fälligkeits-, dem Plan- und dem Beginndatum kannst du eine Uhrzeit ergänzen: `📅 2026-10-20 15:00`.

**Schnell ein Datum hinzufügen** — eine Aufgabe ohne Fälligkeitsdatum hat am Ende ihrer Zeile eine kleine Kalenderschaltfläche: Auf einem Computer erscheint sie, wenn du auf die Aufgabe zeigst oder sie bearbeitest, auf einem Telefon, während du die Aufgabe bearbeitest. Sie öffnet ein Menü mit **Heute**, **Morgen** und **Nächste Woche** (jeweils mit ihrem Datum) und **Datum wählen…** für den Kalender. Das Datum wird als `📅 2026-10-20` ans Ende der ersten Zeile der Aufgabe geschrieben, und `Ctrl+Z` nimmt es wieder weg. In der Ansicht **Aufgaben** öffnet sich dasselbe Menü über den Chip **Datum hinzufügen** unter einer solchen Aufgabe. Bei einer Aufgabe, die schon ein Datum hat, ist die Schaltfläche ein **+**: Sie öffnet das Datumsfenster, bereit, eine Erinnerung oder einen Alarm hinzuzufügen, und das Datum bleibt.

**Ein Datum ändern, ohne es im Text zu suchen** — klick (auf dem Telefon tippe) auf eine Datumsmarkierung (📅, ⏳, 🛫, ✅, ➕, ❌): Das Datumsfenster öffnet sich auf diesem Datum, mit einem Kalender und einer Uhrzeit — auch in Abfrageergebnissen, eingebetteten Blöcken, Tabellen und der Ansicht **Aufgaben**. Das **+** neben **Erinnerung** und **Alarm** fügt stattdessen eine eigene Erinnerung oder einen eigenen Alarm hinzu, direkt hinter das Datum geschrieben, das bleibt (eine Aufgabe hat nur ein Fälligkeitsdatum, daher wird kein zweites angeboten). Ein Rechtsklick auf die Markierung oder langes Drücken darauf öffnet ihr Menü: „Datum ändern…“, „Heute“, „Morgen“, „Einen Tag später“, „Eine Woche später“ und „Datum entfernen“. Nur dieses Datum ändert sich — der Rest der Zeile bleibt, wie er war, und du kannst die Änderung rückgängig machen (`Ctrl+Z`). Um den Text zu bearbeiten, klick neben die Markierung.

Das Menü funktioniert überall, wo du eine Markierung siehst: in einer Notiz und im Journal, in Tabellenzellen, in den Ergebnissen von [[Abfragen|Abfragen]] und in eingebetteten Blöcken (die Änderung geht dann in die Notiz, in der die Aufgabe steht, und die Benachrichtigung hat eine Schaltfläche **Rückgängig**), in der Ansicht **Aufgaben** (an den Markierungen unter einer Aufgabe) und im Kalender (an einem Eintrag des Tages).

Die Markierungen sind gewöhnliche Emoji. Hat das System keine Emoji-Schrift (Brulion im Browser, manche Linux-Systeme), zeichnet Brulion sie mit seiner eigenen Schrift — einfarbig, in der Textfarbe.

Du musst diese Markierungen nicht auswendig kennen. Nachdem du `📅` getippt hast (oder „Due date…“ im `/`-Menü gewählt hast), schreib einfach in deiner Sprache oder auf Englisch: „morgen“, „Freitag“, „in 3 Tagen“, „15. Oktober“, „15.10. 18:30“. Brulion fügt das Datum als `JJJJ-MM-TT` ein — die Datei enthält immer ein Datum, nie Wörter.

## Prioritäten
`🔺` höchste, `⏫` hohe, `🔼` mittlere, `🔽` niedrige, `⏬` niedrigste. Ohne Markierung ist die Priorität normal. Auch Logseqs `[#A]`, `[#B]`, `[#C]` werden verstanden.

Die Priorität änderst du über ein Menü: Ein Rechtsklick auf die Prioritätsmarkierung (auf dem Telefon langes Drücken) bietet „Höchste“ … „Niedrigste“ und „Keine Priorität“; die aktuelle ist markiert. Ein Logseq-`[#B]` bleibt in Logseq-Schreibweise (`[#A]`, `[#B]`, `[#C]`).

## Wiederholung
Die Markierung `🔁` mit einer Regel: `🔁 every week`, `🔁 every 2 days`, `🔁 every month on the 15th`, `🔁 every weekday`, `🔁 every year`. Der Zusatz `when done` zählt das nächste Datum ab dem Tag, an dem die Aufgabe erledigt wurde, nicht ab dem ursprünglichen Datum.

Regeln kannst du auch anders schreiben, z. B. „every day“, „every 3 days“, „every week on Monday, Friday“, „every month on the last“, „every year when done“ — und auf Deutsch („täglich“, „alle 3 Tage“, „jede Woche am Montag, Freitag“, „monatlich am letzten Tag“, „jedes Jahr nach Erledigung“). Brulion speichert sie in kanonischer Form.

Wenn du eine wiederkehrende Aufgabe abhakst, fügt Brulion ihr nächstes Vorkommen über der erledigten ein.

Die Regel änderst du über ein Menü: Ein Rechtsklick auf die Markierung 🔁 (auf dem Telefon langes Drücken) bietet „Regel ändern…“, fertige Regeln („Täglich“, „An Werktagen“, „Wöchentlich“, „Alle 2 Wochen“, „Monatlich“, „Jährlich“), den Schalter „Ab dem Erledigungsdatum“ (`when done`) und „Nicht wiederholen“. Nur die Regel ändert sich — in `🔁 every week Milch kaufen` bleibt der Text „Milch kaufen“ stehen.

## Abhängigkeiten zwischen Aufgaben
Eine Aufgabe kann auf eine andere warten — geschrieben wie im Obsidian-Plugin Tasks: Die Aufgabe, auf die gewartet wird, hat die ID `🆔 fund01`, und die wartende Aufgabe `⛔ fund01` (mehrere IDs durch Kommas getrennt: `⛔ fund01,waende`).

```
- [ ] Fundament gießen 🆔 fund01
- [ ] Wände hochziehen ⛔ fund01 📅 2026-11-20
```

Eine Aufgabe ist **blockiert**, solange eine der Aufgaben, auf die sie wartet (in einer beliebigen Notiz), weder erledigt noch abgebrochen ist. In einer Notiz, in Abfrageergebnissen und in der Aufgabenansicht zeigt die Markierung `⛔` den Text der Aufgabe, auf die gewartet wird — rot, bis sie erledigt ist; ein Klick wählt diese Aufgabe in der Liste aus (oder öffnet ihre Notiz, wenn die Liste sie nicht zeigt). In der Aufgabenansicht ist eine erledigte oder abgebrochene Aufgabe nie blockiert und meldet kein Problem. Eine ID, die keine Aufgabe hat, blockiert nichts (die Markierung bekommt ein Fragezeichen, die Aufgabenansicht meldet „Fehlende Abhängigkeit“); Aufgaben, die aufeinander warten, werden als „Zyklische Abhängigkeit“ markiert. Das nächste Vorkommen einer wiederkehrenden Aufgabe übernimmt ihre ID nicht: Ist die Aufgabe erledigt, wird frei, was auf sie gewartet hat.

Eine Abhängigkeit fügst du hinzu, ohne Markierungen zu tippen: Wähle im Statusmenü der Aufgabe (Rechtsklick oder langes Drücken auf das Kontrollkästchen) **Abhängigkeit hinzufügen…** und such die Aufgabe, auf die diese warten soll. Brulion gibt ihr selbst eine ID (sechs Zeichen) und schreibt die Markierungen in der Reihenfolge von Obsidian Tasks. Dasselbe gibt es in der Befehlspalette (**Ctrl+K**: „Abhängigkeit der Aufgabe hinzufügen…“).

In [[Abfragen|Abfragen]] wählt `is:blocked` blockierte Aufgaben aus, und `-is:blocked` die, die du sofort erledigen kannst.

## Unteraufgaben
Eine Aufgabe mit darunter eingerückten Aufgaben zeigt einen Fortschrittszähler, z. B. **3/5**: erledigte Unteraufgaben von allen (in beliebiger Tiefe). Abgebrochene Unteraufgaben zählen nicht — weder als erledigt noch als wartend. Den Zähler siehst du in einer Notiz, in Abfrageergebnissen und in der Aufgabenansicht.

In der Ansicht **Aufgaben** stehen Unteraufgaben unter ihrer Aufgabe, nach Tiefe eingerückt und in der Reihenfolge der Notiz (auch erledigte), im Abschnitt dieser Aufgabe. Eine Unteraufgabe, die dringender ist als dieser Abschnitt — überfällig unter einer Aufgabe für später oder offen unter einer erledigten Aufgabe —, steht für sich in ihrem eigenen Abschnitt. Filter gelten für Unteraufgaben wie für jede Aufgabe. Eine Aufgabe mit Unteraufgaben klappt sie ein: Klick auf den Pfeil vor ihrem Zähler (**3/5**) oder drück Left / Right. Das Einklappen betrifft nur die Ansicht — nichts wird in die Datei geschrieben. Das Widget auf dem Startbildschirm von Android bleibt eine flache Liste.

## Zeiterfassung
Das Statusmenü der Aufgabe hat **Timer starten** (und **Timer stoppen**, während er läuft); die Befehlspalette hat „Timer der Aufgabe starten oder stoppen“ und „Timer der Aufgabe stoppen“. Es läuft immer nur ein Timer: Wenn du einen neuen startest, stoppt der vorige. Die Zeit kommt in die Datei, in eine `:LOGBOOK:`-Schublade unter der Aufgabe, in Logseqs Schreibweise — deshalb übersteht der Timer das Schließen der App und erreicht deine anderen Geräte:

```
- [ ] Bericht schreiben
  :LOGBOOK:
  CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00
  :END:
```

Die Zeiten sind lokal (wie auf der Uhr). Eine Aufgabe zeigt ihre Gesamtzeit, z. B. „⏱ 1 h 05 min“, und bei laufendem Timer „ab 10:00“. **Aufgewendete Zeit** in der Aufgabenansicht summiert die Zeit der sichtbaren Aufgaben (Filter gelten) für heute, diese Woche, diesen Monat oder insgesamt — nach Tagen, Seiten, Tags oder Aufgaben.

**Statusverlauf** — unter *Einstellungen → Editor* kannst du „Statusänderungen von Aufgaben festhalten“ umschalten (standardmäßig eingeschaltet). Jede Statusänderung fügt `:LOGBOOK:` eine Zeile mit der Uhrzeit hinzu, z. B. `State "DONE" from "DOING" [2026-11-03 Tue 10:25]`, und der Status **In Arbeit** startet den Timer und stoppt ihn beim Wechsel zu einem anderen Status — wie in Logseq.

Ein **Import aus Logseq** behält die `:LOGBOOK:`-Schubladen der Aufgaben, sodass ihre Zeit und ihr Statusverlauf mitkommen. Ein **Export nach Obsidian** lässt die Schubladen weg (Obsidian würde sie als Text anzeigen).

## Aufgaben aus CalDAV-Kalendern
Die Aufgaben eines CalDAV-Kalenders (Nextcloud Tasks, Thunderbird, Tasks.org über DAVx⁵, Apple Erinnerungen…) können als gewöhnliche Aufgabenzeilen in den Notizen leben — siehe [[Journal, Kalender und Vorlagen#Andere Kalender: Abos und CalDAV|Andere Kalender]]. Sie landen auf der Seite des Kalenders (`Calendars/Arbeit.md`), eine Unteraufgabe unter ihrer Aufgabe:

```markdown
- [ ] Milch kaufen #einkaufen ⏫ 📅 2026-11-21 ⏰ 2026-11-21 17:30 ^c8ox0d31vdpib
  Vollmilch, zwei Packungen
```

- Der Status, der Text, das Fälligkeitsdatum 📅, das Plandatum ⏳, die Priorität, das Erledigungsdatum ✅, die Wiederholung 🔁, die Erinnerungen ⏰, die **Tags am Ende** des Texts (die Kategorien der anderen App) und die Zeilen unter der Aufgabe (ihre Beschreibung) gehen in beide Richtungen.
- Das `^…` am Ende hält die Zeile mit ihrer Aufgabe im Kalender verbunden. Entferne es nicht; die Zeile kannst du an jede beliebige Stelle im Notizbuch verschieben.
- Eine neue offene Aufgabe, die auf der Seite des Kalenders steht, geht in den Kalender. Eine in der anderen App gelöschte Aufgabe verschwindet von der Seite, und eine Zeile, die du löschst, wird dort gelöscht — es sei denn, die andere Seite hat sie inzwischen geändert: Dann kommt sie zurück.
- Das Erledigen einer wiederkehrenden Aufgabe schreibt wie immer ihr nächstes Vorkommen darüber; die Aufgabe im Kalender rückt auf das nächste Datum vor.
- Verschiebst du eine Unteraufgabe unter eine andere synchronisierte Aufgabe (oder hinaus auf die oberste Ebene), folgt die Aufgabe im Kalender mit der nächsten Synchronisierung — und umgekehrt: Eine Aufgabe, die eine andere App unter eine andere verschoben hat, wandert auch in der Notiz mit (wenn beide Aufgaben auf derselben Seite stehen).

## Die Aufgabenansicht
Die Ansicht **Aufgaben** sammelt Aufgaben aus dem ganzen Notizbuch: ein Feld zum schnellen Hinzufügen, Filter und die Abschnitte Überfällig, Heute, Morgen, Diese Woche, Später, Kein Datum, Erledigt. Was du in das Feld zum schnellen Hinzufügen tippst, bleibt dort, bis du es hinzufügst oder Brulion beendest. Am Computer fragt die App vor dem Beenden nach. „Als Abfrage anzeigen“ macht aus den aktuellen Filtern einen Block mit einer [[Abfragen|Abfrage]], den du in eine Notiz einfügen kannst. Ein Klick auf einen Tag in einer Aufgabe filtert die Liste nach diesem Tag; Ctrl+Klick öffnet die Seite des Tags und ein Rechtsklick (auf dem Telefon langes Drücken) das Tag-Menü: „Nach Tag filtern“, „Tag-Seite öffnen“, „Tag-Übersicht“, „Im Seitenbereich öffnen“, „Tag kopieren“. Ein Rechtsklick oder langes Drücken auf eine Markierung unter einer Aufgabe (fällig, geplant, Beginn, Erinnerung, Wiederholung, Priorität) öffnet ihr Menü; die Änderung machst du mit der Schaltfläche **Rückgängig** in der Benachrichtigung rückgängig. Unter einer Aufgabe siehst du außerdem, worauf sie wartet („Wartet auf: …“ — ein Klick öffnet diese Aufgabe), wie viele Aufgaben auf sie warten, den Fortschritt ihrer Unteraufgaben und die erfasste Zeit.

Aufgaben mit Datum zeigt auch der Kalender ([[Journal, Kalender und Vorlagen|Journal, Kalender und Vorlagen]]).

**Die Aufgaben einer Seite ignorieren** — wenn die Kontrollkästchen einer Seite nicht deine Aufgaben sind (eine Checkliste zum Kopieren, eine Packliste, Notizen zu einem Buch), wähle **Aufgaben auf dieser Seite ignorieren** im Menü der Seite (**⋯**, auf dem Telefon **⋮**). Die Seite bekommt die Eigenschaft `tasks: ignore` (`zadania: ignoruj` bei polnischer Oberfläche), und ihre Aufgaben erscheinen nicht mehr in **Aufgaben**, im Kalender, in Aufgabenabfragen und in Widgets; auf der Seite funktionieren sie wie bisher, und ihre Erinnerungen klingeln weiterhin. **Aufgaben dieser Seite in Aufgaben anzeigen** im selben Menü holt sie zurück. Eine Abfrage, die die Seite nennt (`page:`), zeigt sie trotzdem.

## Android-Widgets
Du kannst Brulion-Widgets auf den Startbildschirm des Telefons legen (lange auf eine freie Stelle drücken → **Widgets** → **Brulion**):

- **Aufgaben — Mein Tag** — überfällige und heutige Aufgaben wie in der Aufgabenansicht; ein größeres Widget zeigt auch die von morgen. Ein Tippen auf eine Aufgabe öffnet die Notiz an dieser Zeile.
- **Kalender** — der Monat mit Punkten und die Agenda des ausgewählten Tages: Einträge mit Uhrzeit zuerst. Ein flaches Widget zeigt nur die Agenda.
- **Notizen** — **Heutiges Journal**, **Schnellnotiz**, favorisierte und zuletzt verwendete Seiten.

Die Schaltfläche **+** fügt eine Aufgabe hinzu, ohne die App zu öffnen: Tippe den Text, wähle **Heute**, **Morgen**, **Kein Datum** oder **Datum…**, optional **Uhrzeit…** (eine Erinnerung) und **Alarm**, und tippe auf **Hinzufügen**. Die Aufgabe kommt ans Ende des heutigen Journals — genau wie aus der App, zum Beispiel `- [ ] Cheddar kaufen 📅 2026-10-28` —, und zwar sofort, auch wenn Brulion geschlossen ist. Wörter im Text sind hier keine Datumsangaben: „morgen um 9“ bleibt Text, und Tag und Uhrzeit wählst du mit den Schaltflächen. Wenn der Eintrag nicht sofort gespeichert werden kann (zum Beispiel weil der Ordner des Notizbuchs gerade nicht verfügbar ist), wartet er, und Brulion fügt ihn nach dem Öffnen hinzu — nichts, was du tippst, geht verloren.

Die Widgets zeigen den Stand von dem Moment, als Brulion zuletzt geöffnet war: Änderungen von anderen Geräten erscheinen, nachdem du die App geöffnet hast. Um Mitternacht verschieben sie die Aufgaben von selbst auf den neuen Tag. Eine Aufgabe hakst du in der App ab, mit der Schaltfläche **Erledigt** in der Benachrichtigung einer Erinnerung oder durch Tippen auf den Kreis daneben im Widget **Aufgaben**: sie verschwindet sofort aus dem Widget, und die Notiz wird geändert, wenn du Brulion das nächste Mal öffnest.
