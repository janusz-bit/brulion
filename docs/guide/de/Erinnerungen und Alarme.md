---
tags: [dokumentation]
brulion: document
---
# Erinnerungen und Alarme

Eine Erinnerung ist eine `⏰`-Markierung mit Datum und Uhrzeit in einem beliebigen Block — nicht nur in einer Aufgabe.

| Schreibweise | Wirkung |
|---|---|
| `⏰ 2026-10-20 09:00` | eine Benachrichtigung zu diesem Zeitpunkt |
| `⏰ 2026-10-20` | eine Benachrichtigung zur Standardzeit aus den Einstellungen |
| `⏰! 2026-10-20 06:30` | ein **Alarm** — laut, mit hoher Priorität, hört nicht auf, bis du ihn ausschaltest |

Die Uhrzeit ist Ortszeit und wird ohne Zeitzone geschrieben; „9:00“ bedeutet 9:00, wo auch immer du gerade bist.

## Hinzufügen
- Tippe `⏰` und schreib den Zeitpunkt so, wie du ihn sagen würdest: „morgen um 7:30“, „in 2 Stunden“, „Freitag 18:00“.
- Oder verwende „Reminder…“ bzw. „Alarm…“ aus dem `/`-Menü: ein Dialog mit Schnellauswahl, einem Kalender, einer Uhrzeit, einem Alarmschalter und Wiederholung.
- Ein Datum kann zu einer Erinnerung werden: Der Datumsdialog (ein Klick auf ein Datum, die Kalender-Schaltfläche einer Aufgabe, „Datum wählen…“, „Datum ändern…“ eines Datums-Chips) hat über dem Kalender **Erinnerung** und **Alarm**. Sie fragen nach einer Uhrzeit und schreiben `⏰` oder `⏰!` anstelle des Datums 📅 ⏳ 🛫.
- Um das Datum zu behalten und eine Erinnerung danebenzusetzen, drückst du das **+** neben den beiden: Das Fenster sagt, dass das Datum bleibt, und **Hinzufügen** schreibt das `⏰` oder `⏰!` direkt dahinter. Eine Aufgabe mit Datum hat dafür am Ende ihrer Zeile ein **+**.
- Ein Klick auf das Zeichen ⏰ in einer Notiz öffnet einen Dialog, in dem du die Erinnerung ändern, schlummern lassen oder löschen kannst. Sie bleibt ein hervorgehobener Chip, auch während du ihre Zeile bearbeitest, und zeigt dieselben Wörter („heute 18:00“, „morgen 07:30“), während die Notiz das genaue Datum und die genaue Uhrzeit behält: Klicke darauf (auf einem Telefon tippe darauf), um ein anderes Datum und eine andere Uhrzeit zu wählen; der Cursor bleibt, wo er war. Ein Rechtsklick darauf (auf einem Telefon langes Drücken) öffnet das unten beschriebene Menü. Für die Tastatur ist der Chip ein einziges Stück: Die Pfeiltasten springen über ihn hinweg, Shift mit einer Pfeiltaste wählt ihn ganz aus, Backspace und Delete entfernen ihn ganz. Der Markdown-Quelltext (Ctrl+E) zeigt ihn als denselben Chip, mit demselben Klick, demselben Menü und denselben Tasten; um ihn von Hand neu zu schreiben, entferne ihn mit Backspace und tippe ein neues `⏰ …`.
- Ein Rechtsklick auf das Zeichen ⏰ (auf einem Telefon langes Drücken) öffnet ein Menü: „Datum und Uhrzeit ändern…“, „Eine Stunde später“, „Morgen um diese Zeit“, „Eine Woche später“, den Schalter „Alarm“, das Untermenü **Wiederholung** (fertige Regeln, „Regel ändern…“, „Nicht wiederholen“) und — bei einer Aufgabe — **Priorität**, dazu „Erinnerung löschen“. Jede Änderung kannst du rückgängig machen (`Ctrl+Z`). Dasselbe Menü gibt es in Abfrageergebnissen, in eingebetteten Blöcken, in Tabellen, in der Aufgabenansicht und im Kalender.
- Im Kalender erscheint eine wiederkehrende Erinnerung an jedem Tag ihrer Serie. Das Menü eines solchen Tages ändert die ganze Serie („Ganze Serie ändern…“). Ist dieser eine Termin schon vorbei, verschieben „Eine Stunde später“ und „Morgen um diese Zeit“ nur ihn — genau wie **Schlummern** in der Benachrichtigung. Bei einem Termin, der noch bevorsteht, hat das Menü diese Einträge nicht, weil die Erinnerung ohnehin klingeln würde.
- Eine 🔁-Regel zu ändern ändert nur die Regel selbst: Wörter, die danach stehen, bleiben. Wenn du nur die Uhrzeit änderst, bleibt die Regel so geschrieben, wie sie war (z. B. „jede Woche“).
- In einer Schnellnotiz (Ctrl+Shift+N) genügt es, das Datum in den Text zu schreiben.

## Wiederholung
Hat der Block außerdem eine `🔁`-Regel (siehe [[Aufgaben|Aufgaben]]), wiederholt sich die Erinnerung mit ihr. Eine Erinnerung an einer erledigten oder abgebrochenen Aufgabe klingelt nicht.

## Benachrichtigungen
- Ein Tippen auf eine Benachrichtigung öffnet die Notiz am richtigen Block.
- Der Titel der Benachrichtigung ist der Text des Blocks ohne Markierungen.
- Eine Erinnerung an einer Aufgabe hat in ihrer Benachrichtigung eine Schaltfläche **Erledigt** (neben **Schlummern** und **OK**): Sie markiert die Aufgabe als erledigt — `[x]` mit einem `✅`-Datum —, ohne die Notiz zu öffnen, genau wie eine Statusänderung im Editor. Eine wiederkehrende Aufgabe bekommt sofort ihr nächstes Datum. Hast du diese Erinnerung oder Aufgabe inzwischen geändert (auch auf einem anderen Gerät), ändert Brulion nichts und sagt dir das. Die Schaltfläche gibt es in Benachrichtigungen unter Linux, Windows und Android — dort auch auf dem Alarmbildschirm.
- Unter Android funktioniert **Erledigt** auch, wenn Brulion im Hintergrund läuft oder geschlossen ist: Die Änderung kommt in die Notiz, wenn du zu Brulion zurückkehrst, oder beim nächsten Start, sobald das Notizbuch mit dieser Aufgabe geladen ist (es zeigt dann eine Meldung), und das `✅`-Datum ist der Tag, an dem du auf die Schaltfläche getippt hast. Bis dahin wartet das Tippen auf dem Telefon, es geht also nicht verloren, auch wenn du Brulion vorher schließt oder zuerst ein anderes Notizbuch öffnest. Bis dahin sehen andere Geräte die Aufgabe als offen.
- Unter Android funktionieren Erinnerungen und Alarme bei geschlossener App, auch nach einem Neustart des Telefons; sie brauchen die Berechtigungen für Benachrichtigungen und für genaue Alarme, um die die App dich bittet.
- Auf einem Computer läuft Brulion im Infobereich, wenn du den Autostart einschaltest, und benachrichtigt dich von dort.
- Unter Windows sind Erinnerungen und Alarme Windows-Benachrichtigungen mit den Schaltflächen **Schlummern** und **OK** (bei einer Aufgabe auch **Erledigt**); ein Klick öffnet die Notiz. Ein Alarm bleibt auf dem Bildschirm, und sein Ton wiederholt sich, bis du reagierst (höchstens für die Klingeldauer des Alarms). Den Ton wählst du aus den Benachrichtigungstönen von Windows in *Einstellungen → Erinnerungen*. Benachrichtigungen funktionieren, solange Brulion läuft — auch nachdem du das Fenster geschlossen hast, im Infobereich. Wenn du Brulions Benachrichtigungen in den Windows-Einstellungen ausschaltest, zeigt das Symbol im Infobereich die Erinnerungen.
- Unter Windows startet *Einstellungen → Anwendung → Beim Anmelden starten* Brulion versteckt im Infobereich, gleich nachdem du dich angemeldet hast, damit Erinnerungen vom Beginn des Tages an klingeln. Das Installationsprogramm bietet dasselbe an.
- Erinnerungen, die vergangen sind, während das Gerät aus war, warten im Journal, wo ein Banner die noch zu erledigenden Erinnerungen zeigt: **Öffnen**, **Schlummern**, bei einer Aufgabe **Erledigt**, und Verwerfen.

## Die Liste der Benachrichtigungen
Die Glocke in der oberen Leiste (auf einem Telefon ist sie zu sehen, solange etwas ungelesen ist; sonst **Mehr → Benachrichtigungen** oder *Benachrichtigungen* in der Befehlspalette) öffnet, was Brulion dir in diesem Notizbuch mitgeteilt hat: Erinnerungen, die geklingelt haben, Antworten, Fehler und Fragen des [[KI|KI-Chats]] und was dir KI-Agenten, Erweiterungen und deine Skripte mitgeteilt haben — das Neueste zuerst, unter einer Überschrift pro Tag. Was kam, während Brulion im Hintergrund war, ist **ungelesen**: ein Punkt in der Akzentfarbe und eine Zahl auf der Glocke. Ein Klick markiert einen Eintrag als gelesen und öffnet seine Notiz oder Unterhaltung; **×** entfernt einen, **Alle als gelesen markieren** und **Leeren** wirken auf alle. **Ungelesen** zeigt nur diese. Die Liste wird 30 Tage lang auf diesem Gerät aufbewahrt (höchstens 200 Einträge), nie im Notizbuch.

## Erinnerungen von anderen Geräten
Eine auf einem Computer hinzugefügte Erinnerung (oder eine, die ein KI-Agent mit `brulion-cli` hinzugefügt hat) erreicht das Telefon zusammen mit der Notiz, über Syncthing oder Nextcloud. Unter Android klingelt sie auch, wenn Brulion geschlossen ist: Von Zeit zu Zeit prüft das Telefon die Notizen selbstständig im Hintergrund — mit Nextcloud synchronisiert es sie vorher — und stellt ein, was es findet. Neue Erinnerungen kommen hinzu, und solche, die auf dem Computer gelöscht oder verschoben wurden, verschwinden oder werden ebenfalls verschoben.
- Wie oft, wählst du in *Einstellungen → Erinnerungen → Notizen im Hintergrund prüfen*: alle 15 Minuten, alle 30 Minuten (Standard), jede Stunde oder nie. Unter dieser Einstellung siehst du, wann die letzte Prüfung war.
- Android kann die Prüfung aufschieben oder Erinnerungen verzögern, wenn das Telefon lange unbenutzt herumgelegen hat (sogar um eine Stunde oder mehr), sodass es eine Erinnerung „in 10 Minuten“ womöglich nicht rechtzeitig schafft, eine für morgen früh aber schon. *Einstellungen → Erinnerungen* (unter **Zustellung**) und *Einstellungen → Android → Hintergrunddienste* zeigen den Status der **Akkuoptimierung** von Brulion (**Nicht eingeschränkt** oder **Optimiert**) sowie die Schaltfläche **Akkueinstellungen**, die Androids Liste der Akkuoptimierungen öffnet, damit du Brulion auf „Uneingeschränkt“ stellen kannst.
- Wenn das Notizbuch nicht gelesen werden kann (z. B. weil die Speicherkarte entfernt wurde), bleiben die bereits eingestellten Erinnerungen unverändert.

## Welches Notizbuch dich erinnert
Erinnerungen und Alarme kommen aus dem geöffneten Notizbuch. Wenn du zu einem anderen deiner Notizbücher wechselst, zählt Brulion nur noch dessen Erinnerungen herunter, und die des vorherigen Notizbuchs warten, bis du zu ihm zurückkehrst:
- unter Android werden die Alarme des vorherigen Notizbuchs ausgeschaltet, und solche, deren Zeit vergeht, bevor du zurückkehrst, gehen verloren — sie klingeln nicht und erscheinen auch später nicht;
- auf einem Computer erscheinen bei der Rückkehr sofort die Erinnerungen, die höchstens 6 Stunden zu spät sind, und die Alarme, die nicht mehr als die Klingeldauer eines Alarms zu spät sind; ältere kommen in die Liste der verpassten.

Die Ausnahme ist diese Dokumentation: Sie hat keine eigenen Erinnerungen, daher klingeln unter Android die Alarme deines Notizbuchs weiter, während du sie liest, und ein Tippen auf eine Benachrichtigung öffnet die Notiz in deinem Notizbuch. Auf einem Computer erscheinen Erinnerungen, die in der Zwischenzeit vergangen sind, bei der Rückkehr, wie oben beschrieben.

## Wo du sie findest
Erinnerungen und Alarme erscheinen im **Kalender** (Monat, Woche, Agenda) und in Abfragen: `type:reminders remind:this-week` — siehe [[Abfragen|Abfragen]]. Die Standardzeit legst du in *Einstellungen → Notizbuch* fest.
