---
tags: [dokumentation]
brulion: document
---
# Journal, Kalender und Vorlagen

## Journal
Jeder Tag hat eine eigene Seite — eine Datei im Ordner `journals/`, benannt nach dem Datum (standardmäßig `2026-10-14.md`). Die Ansicht **Journal** (Ctrl+J) zeigt die Tage untereinander: heute ganz oben, frühere Tage weiter unten, und „Zu Tag springen…“ öffnet ein beliebiges Datum.

- Die Seite eines Tages entsteht mit deiner ersten Änderung. Bloßes Ansehen legt nichts an.
- Über den Tagen stehen die Zahl der Tage mit Notizen und „Zu Tag springen…“. Jeder Tag beginnt mit seinem Datum — heute mit dem Abzeichen **Heute**, gestern mit **Gestern** — und darunter folgen gleich seine Blöcke; eine dünne Linie trennt die Tage. Ein Klick auf das Datum oder **Als Seite öffnen** zeigt den Tag als gewöhnliche Seite. Plan und Aufgaben für heute stehen im Seitenbereich (Reiter **Tag**), die Wochen- und Monatsnotizen in der Befehlspalette.
- Ein Link zu einem Tag, z. B. `[[2026-10-14]]`, wird als lesbares Datum angezeigt („Mi., 14. Okt.“). Ein Rechtsklick darauf (auf dem Telefon langes Drücken) öffnet ein Menü: „Tag öffnen“, „Im Seitenbereich öffnen“, „Link kopieren“, „Datum ändern…“, „Heute“, „Morgen“, „Einen Tag später“, „Eine Woche später“. Nur das Datum im Link ändert sich (eine Beschriftung nach `|` bleibt), und mit `Ctrl+Z` machst du die Änderung rückgängig.
- Eine Schnellnotiz (Ctrl+Shift+N) wird am Ende des heutigen Journals angefügt.
- Text, einen Link oder eine `.md`-/`.txt`-Datei aus einer anderen App speicherst du über den Dialog **In Brulion speichern**: unter Android über **Teilen → Brulion**, auf einem Computer über **Öffnen mit → Brulion** im Windows-Explorer oder **Öffnen mit → Andere Anwendung → Brulion** in einem Dateimanager unter Linux, und in der als App installierten Browserversion (Chrome oder Edge unter Android) über **Teilen → Brulion** — Text und Links. Im Dialog kannst du den Text bearbeiten und **Heutiges Journal** wählen (ein Block am Ende des Tages; bei mehreren Dateien ein Block pro Datei) oder eine **Neue Seite** (Titel aus dem Dateinamen, Inhalt unverändert). Eine Datei von außerhalb des Notizbuchs wird kopiert, die Datei selbst bleibt unverändert; eine Datei, die schon im geöffneten Notizbuch liegt, öffnet sich einfach. Datumsangaben in geteiltem Text erzeugen keine Erinnerungen.
- Blöcke aus mehreren Tagen kannst du auf einmal auswählen und kopieren: mit Shift+Klick auf einen Block eines anderen Tages, durch Ziehen mit der Maus oder indem du mit Shift+Pfeiltasten über den Rand eines Tages hinausgehst (auf dem Telefon durch Tippen auf einen Block eines anderen Tages, während das Auswählen eingeschaltet ist). In der Zwischenablage beginnt jeder Tag mit einem Link zu ihm — siehe [[Dokument und Gliederung#Auswählen und kopieren|Auswählen und kopieren]].
- **Ctrl+F** im Journal durchsucht alle Tage auf einmal: Der Zähler („3 von 12 · 4 Tage“) umfasst jeden Tag, Enter und die Pfeiltasten springen zum nächsten Tag mit einem Treffer (das Journal scrollt von selbst dorthin), und die Treffer sind in jedem sichtbaren Tag hervorgehoben. **Ctrl+H** fügt das Ersetzen hinzu: „Alle ersetzen“ ändert alle Tage, und ein einziges **Rückgängig** stellt sie alle wieder her. Die Suche umfasst die letzten 1000 Tage; ältere findest du über „Im ganzen Notizbuch…“.
- Den Dateinamen und den Ordner des Journals änderst du unter *Einstellungen → Notizbuch*. **In eine Notiz verschieben** legt die Einstellungen des Notizbuchs dort auf eine eigene Seite — *Notebook settings* —, die du wie jede andere bearbeitest, mit eigenen Kommentaren; jedes Gerät des Notizbuchs liest sie.
- Einen Tag, der unter dem falschen Datum gespeichert ist, verschiebst oder benennst du um wie jede Datei: im Ordnerbaum, in der Liste **Alle Seiten** oder nach „Als Seite öffnen“ (F2, das Menü **Mehr**) — siehe [[Erste Schritte#Ordner|Ordner]].

## Wochen- und Monatsnotizen
Neben den Tagesseiten kannst du eine Seite für die **Woche** (ISO-Woche, beginnend am Montag) und für den **Monat** führen — für einen Plan, eine Zusammenfassung oder einen Rückblick. Standardmäßig liegen sie im Journal-Ordner und heißen wie in Obsidian: `2026-W45.md` (Woche 45 des Jahres 2026) und `2026-11.md`.

- Du öffnest sie mit **Ctrl+Alt+W** (diese Woche) und **Ctrl+Alt+M** (dieser Monat), über die Befehlspalette (Ctrl+K: „Wochennotiz dieser Woche“, „Wochennotiz der letzten Woche“, „Wochennotiz der nächsten Woche“) oder über den Kalender: Klick auf die **Wochennummer** links neben dem Monat (in der Wochenansicht — in der linken oberen Ecke) oder auf den **Namen des Monats** bzw. den Zeitraum der Woche in der Kopfzeile. Die Tasten **W** und **M** im Kalender öffnen die Woche und den Monat des ausgewählten Tages.
- Eine Wochennummer, zu der es schon eine Notiz gibt, ist fett und in der Akzentfarbe, und eine Kopfzeile mit Notiz bekommt ein kleines Buch.
- Wie die Seite eines Tages entsteht die Notiz mit deiner ersten Änderung — aus ihrer eigenen Vorlage: `templates/weekly.md` oder `templates/monthly.md`. Darin ist `{{date}}` der erste Tag des Zeitraums, `{{end}}` der letzte, `{{week}}` die Wochennummer und `{{month}}` der Name des Monats.
- Die Pfeile unter dem Titel führen zur vorigen und nächsten Woche bzw. zum vorigen und nächsten Monat.
- Vorsicht am Jahreswechsel: Der 1. Januar 2027 gehört zur Woche `2026-W53` und der 30. Dezember 2024 zu `2025-W01` — so zählt die ISO-Norm.
- Den Ordner, die Dateinamen und die Vorlagen änderst du unter *Einstellungen → Notizbuch*. Im Namen der Woche ist `yyyy` das Jahr der Woche und `ww` ihre Nummer, und wörtlicher Text steht in Apostrophen (`yyyy-'W'ww`); der Name des Monats ist ein gewöhnliches Datumsformat ohne Tag (`yyyy-MM`, `MMMM yyyy`).

## Kalender
Die Ansicht **Kalender** hat eine Monats-, Wochen- und Agenda-Darstellung. Sie zeigt:
- Fälligkeitsdaten 📅 und geplante Daten ⏳ von Aufgaben,
- Erinnerungen ⏰ und Alarme,
- Tage, an denen es einen Journaleintrag gibt.

Auf dem Telefon zeigt der Monat für jede Art offener Einträge ein kleines Symbol: ein rotes Ausrufezeichen — überfällig, eine bernsteinfarbene Glocke — eine Erinnerung oder ein Alarm, ein blauer Kalender — fällig, eine violette Sanduhr — geplant. Erledigte Einträge bekommen kein Symbol. Ein kurzer grauer Strich unter der Tageszahl bedeutet, dass der Tag einen Journaleintrag hat.

Ein Klick auf einen Tag — in der Agenda auf seine Kopfzeile — öffnet seinen Plan, in dem du eine Aufgabe oder Erinnerung hinzufügen kannst, ohne den Kalender zu verlassen. Ein Rechtsklick auf einen Eintrag (auf dem Telefon langes Drücken) öffnet das Menü seines Datums oder seiner Erinnerung — die Änderung landet in der Notiz, und die Benachrichtigung hat einen Knopf **Rückgängig**. Der Seitenbereich einer Journalseite hat außerdem einen kleinen Monatskalender.

### Andere Kalender: Abos und CalDAV
Der Kalender zeigt auch die Termine **anderer Kalender**, jeden in seiner eigenen Farbe: Feiertage, den Kalender einer Schule oder eines Teams, deinen Kalender bei Nextcloud, Fastmail oder iCloud. Du fügst sie in der *Synchronisierungszentrale → Kalender* hinzu (oder mit dem Kalenderknopf oben im Kalender → **Kalender verwalten…**):

- **Abonniere** einen Kalender über seine Adresse (`https://…` oder `webcal://…`): Seine Termine erscheinen im Kalender, schreibgeschützt, und Brulion ruft ihn alle paar Stunden erneut ab. Die „Privatadresse im iCal-Format“ von Google Kalender (Einstellungen → der Kalender → Kalender integrieren) funktioniert auf diese Weise.
- **Füge ein CalDAV-Konto hinzu** (Nextcloud, Fastmail, iCloud mit einem app-spezifischen Passwort, Radicale, Baïkal…): der Server, dein Benutzername und ein App-Passwort; **Kalender finden** listet sie auf. Für jeden Kalender wählst du **Termine im Kalender** und **Aufgaben in den Notizen**. Googles CalDAV braucht eine Google-Anmeldung, die Brulion nicht hat — abonniere stattdessen seine geheime iCal-Adresse.
- Der Kalenderknopf oben blendet jeden Kalender ein oder aus, und **Neuer Termin…** fügt einem CalDAV-Kalender einen Termin hinzu. Ein Klick auf einen Termin zeigt, wann und wo er stattfindet, seinen Kalender und seine Beschreibung; **Im Journal notieren** schreibt eine Zeile über ihn ins Journal dieses Tages, und in einem CalDAV-Kalender kannst du ihn **Bearbeiten** (bei einem wiederkehrenden Termin — diesen einen oder alle) und **Löschen**. Änderungen gehen sofort an den Server oder sobald es ein Netz gibt.
- **KI-Agenten und die Befehlszeile** können ebenfalls Termine eines CalDAV-Kalenders hinzufügen, verschieben und löschen (`brulion-cli calendar add`, `edit`, `delete` oder die gleichnamigen MCP-Werkzeuge — siehe [[Befehlszeile und KI-Agenten|Befehlszeile und KI-Agenten]]). Brulion übernimmt eine solche Änderung sofort, während es läuft (sonst, wenn es das Notizbuch das nächste Mal öffnet), zeigt sie im Kalender und schickt sie an den Server; wurde der Termin inzwischen auf dem Server gelöscht, meldet *Synchronisierungszentrale → Kalender → Was passiert ist*, dass die Änderung nicht vorgenommen werden konnte.
- **Einladungen** zeigen, wer sie organisiert, und alle Eingeladenen mit ihrer Antwort. Wenn du eingeladen bist, antwortet **Deine Antwort** — Zusagen, Vielleicht oder Absagen — für den ganzen Termin (eine Serie fragt nach: nur für dieses Treffen oder für jedes ihrer Treffen); mit der nächsten Synchronisierung schickt der Server deines Kalenders dem Organisator die Antwort (ein Server, der keine Antworten verschickt, behält deine Antwort, und der Dialog sagt, dass der Organisator sie nicht bekommt: Sag es ihm selbst). `brulion-cli calendar answer <uid> accept` macht dasselbe über die Befehlszeile.
- **Wer hat Zeit?** unter einem neuen oder bearbeiteten Termin eines CalDAV-Kalenders zeigt, wann dieser Kalender zwischen Beginn und Ende belegt ist — und für die E-Mail-Adressen, die du daneben eingibst, wann diese Personen belegt sind, so wie die Server ihrer Kalender es deinem mitteilen (Nextcloud, Fastmail, iCloud und andere mit Terminplanung). **Einladen**, darunter, macht sie zu Gästen des Termins: Der Server deines Kalenders schickt jedem eine Einladung, und ihre Antworten erscheinen im Termin (nur bei deinen eigenen Terminen; ausgeschaltet wird niemand eingeladen). `brulion-cli calendar add … --invite "ala@example.pl"` macht dasselbe.
- **Erinnerungen von Terminen** klingeln wie die aus deinen Notizen: Die Erinnerung eines Termins („15 Minuten vorher“ im Termindialog oder eine in einer anderen App gesetzte) zeigt eine Benachrichtigung, als Alarm, wenn der Alarm des Termins einen Ton hat, und wird auch unter Android gestellt. Im Tab *Synchronisierungszentrale → Kalender* hat jeder CalDAV-Kalender **Erinnerungen von Terminen klingeln lassen** (anfangs an), ebenso jedes Abo (anfangs aus: Es ist der Kalender von jemand anderem). Tippen auf die Benachrichtigung öffnet den Kalender an diesem Tag. Termine, die eine Serie „ab diesem“ geändert hat, werden so gezeigt, wie der Server sie führt.
- **Aufgaben** eines CalDAV-Kalenders werden zu gewöhnlichen Aufgabenzeilen auf seiner Seite (standardmäßig `Calendars/<name>.md`) und bleiben in beide Richtungen synchron: Hak eine ab, ändere ihr Datum, ihre Priorität oder Erinnerung, und die andere App sieht es — und umgekehrt. Eine neue offene Aufgabe, die du auf diese Seite schreibst, geht an den Server. Jede synchronisierte Zeile endet mit einer kurzen ID wie `^c8ox0d31vdpib` (in Brulion verborgen): Sie hält die Zeile mit ihrer Aufgabe verbunden, auch wenn du die Zeile auf eine andere Seite verschiebst. Mehr unter [[Aufgaben|Aufgaben]].
- Wenn eine Aufgabe sowohl hier als auch auf dem Server geändert wurde, entscheidet die Einstellung des Kontos: **Neuere behalten** oder **Beide behalten**. Jeder solche Fall steht in der *Synchronisierungszentrale → Kalender → Was passiert ist*.

Alles zu anderen Kalendern wird auf diesem Gerät gespeichert: Ein anderes Gerät desselben Notizbuchs fügt seine eigenen Abos und Konten hinzu.

### Kalender über das Symbol im Infobereich
Auf einem Computer (Windows und Linux) öffnest du einen kleinen Kalender, ohne das Fenster von Brulion hervorzuholen: über das Symbol von Brulion im Infobereich, neben der Uhr. Klick einfach auf das Symbol (oder wähle **Kalender** in seinem Menü, Rechtsklick). Das Fenster zeigt das heutige Datum, den Monat mit Punkten an Tagen mit Einträgen und die Liste der Aufgaben und Erinnerungen des ausgewählten Tages. Ein Klick auf eine Aufgabe oder auf **Journal öffnen** zeigt diesen Tag im Fenster von Brulion, und unten gibt es **Brulion öffnen** und **Schnellnotiz…**. Der Kalender verschwindet, wenn du woanders hinklickst, Escape drückst oder noch einmal auf das Symbol klickst.

Was ein Klick auf das Symbol tut, wählst du unter *Einstellungen → Anwendung → Klick auf das Symbol im Infobereich*: **Kalender** (die Voreinstellung) oder **Fenster**. Ein Doppelklick zeigt immer das Fenster. Den Kalender der Windows-Uhr ersetzt Brulion nicht — Windows lässt das nicht zu —, aber du kannst die Systemuhr ausblenden und das Symbol von Brulion an die Taskleiste anheften. Wie das geht, beschreibt `docs/WINDOWS.md` im Repository (Abschnitt „Tray calendar“).

Siehe [[Aufgaben|Aufgaben]] und [[Erinnerungen und Alarme|Erinnerungen und Alarme]].

## Vorlagen
Vorlagen sind gewöhnliche Notizen im Ordner `templates/`. Du fügst sie mit dem Befehl `/Vorlage…` ein. Die Variablen darin werden beim Einfügen ersetzt:

| Variable | Wert |
|---|---|
| `{{date}}` | das heutige Datum `YYYY-MM-DD`; `{{date:dd.MM.yyyy}}` — ein eigenes Format |
| `{{time}}` | die Uhrzeit `HH:MM` |
| `{{weekday}}` | der Name des Wochentags |
| `{{week}}` | die Wochennummer (ISO) |
| `{{month}}` | der Name des Monats („November“) |
| `{{end}}` | der letzte Tag der Woche oder des Monats in deren Notizen (anderswo — das Datum); `{{end:d MMMM}}` — ein eigenes Format |
| `{{title}}` | der Titel der Seite |
| `{{cursor}}` | wohin der Cursor nach dem Einfügen kommt |
| `{{erweiterung/name}}` | was eine [[Erweiterungen|Erweiterung]] dort hineinschreibt, z. B. `{{silownia/plan Beine}}` — das Training eines Plans |

Ein Makro, `{{ext:silownia/rekord Kniebeuge}}`, wird nicht ersetzt: Die aus der Vorlage erstellte Notiz zeigt seinen Wert, immer aktuell ([[Erweiterungs-API]]).

Die Datei `templates/journal.md` ist die Vorlage für einen **neuen Journaltag**: Ein leerer Tag zeigt sie als Anfangstext, und die Notiz entsteht mit deiner ersten Änderung. `templates/weekly.md` und `templates/monthly.md` funktionieren genauso für Wochen- und Monatsnotizen. Das Beispiel-Notizbuch hat fertige Vorlagen `journal` und `Besprechung`.

Zurück zum [[Inhalt|Inhaltsverzeichnis]].
