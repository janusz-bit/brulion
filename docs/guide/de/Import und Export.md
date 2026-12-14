---
tags: [dokumentation]
brulion: document
---
# Import und Export

Die Ansicht **Import und Export** öffnest du über das Menü **Mehr** → **Notizbuch** oder über die Befehlspalette. Den Import gibt es außerdem auf der Startseite eines leeren Notizbuchs („Notizen importieren“).

## Import
Unterstützte Quellen: Obsidian, Logseq, Notion, Evernote, Google Keep, OneNote, Apple Notes, Microsoft To Do, Todoist, Joplin, Simplenote, Roam, Trilium, Bear, Airtable, Markdown-, TXT- und HTML-Dateien, Tabellenkalkulationen (CSV) und iCalendar-Kalender. Du kannst Dateien, ein ZIP-Archiv oder einen ganzen Ordner wählen.

1. Wähle die Quelle und die Dateien.
2. Sieh dir die **Vorschau** an: was angelegt wird, was übersprungen wird und warum.
3. Bestätige. Vor diesem Schritt wird nichts gespeichert.

Dateien und Ordner wählst du in der Dateiauswahl des Systems — unter Android auch aus Google Drive oder von einer SD-Karte. Im Browser kannst du ebenfalls mehrere Dateien auf einmal wählen (einen Ordner kannst du dort nicht wählen — pack ihn in ein ZIP); eine Datei über 512 MB wird mit einer Warnung in der Vorschau übersprungen, und wenn die gewählten Dateien zusammen 1,5 GB überschreiten, liest Brulion nur die, die hineinpassen, und sagt dir auch das — genau wie auf einem Computer.

Importierte Seiten überschreiben keine vorhandenen — wiederholt sich ein Name, bekommt die neue Seite die Endung ` 2`. Vor jeder Änderung kommen die vorherigen Versionen in den Verlauf.

Text aus Apps, die kein Markdown schreiben (HTML, Evernote, Google Keep, Notion-Datenbanken, Trilium, Kalender), bleibt Text: Zeichen, die in Brulion etwas bedeuten, bekommen einen Backslash. Dasselbe gilt für `$` — aber nur dort, wo zwei Dollarzeichen eine [[Mathematische Formeln|Formel]] ergeben würden (`Preis $10, Netflix 15$` wird als `Preis \$10, Netflix 15$` gespeichert); einzelne Preise wie `$5 und $10` bleiben unverändert.

Zeichnungen (*canvas*) aus Trilium werden zu [[Zeichnungen|Zeichnungen]] von Brulion: Jede ist eine SVG-Datei mit dem Bild aus Trilium und einer Excalidraw-Szene darin (eingefügte Bilder eingeschlossen), die du im Zeichen-Editor öffnest und weiter bearbeitest.

Brulion ist mit den Formaten von Obsidian und Logseq kompatibel, daher genügt es oft, ihren Ordner einfach als Notizbuch zu öffnen. Notizen aus Obsidian (Überschriften und Absätze) öffnen sich als Dokumente, die aus Logseq (nur Aufzählungspunkte) als Gliederungen. In Brulion ist ein Tag ein [[Tags und Eigenschaften#Ein Tag ist ein Link zu einer Seite|Link zu einer Seite]], wie in Logseq: Tag-Seiten aus Logseq verbinden sich mit ihren Tags. In Obsidian sind Tags und Seiten getrennt — ein Tag `#projekt` neben einer Seite „Projekt“ führt dann zu ihr.

### Microsoft To Do
Jede Aufgabenliste aus Microsoft To Do wird zu einer Seite mit [[Aufgaben|Aufgaben]]: Status, Wichtigkeit (`⏫`, `🔽`), Fälligkeitsdatum `📅`, Erinnerung `⏰`, Wiederholung `🔁`, Kategorien als Tags, die Notiz unter der Aufgabe, Schritte als Unterpunkte, Links und Dateien. Datumsangaben werden in die Zeitzone des Geräts umgerechnet. Es ist ein einmaliger Umzug, keine Synchronisierung.

**Bei Microsoft anmelden** lädt alles von selbst herunter, braucht aber deine eigene, kostenlose App-Registrierung in Microsoft Entra (einmalig):

1. Auf entra.microsoft.com: **App-Registrierungen → Neue Registrierung**, ein Name wie „Brulion“, Kontotyp: **Nur persönliche Microsoft-Konten** (für outlook.com und hotmail.com) oder Organisationskonten für ein Geschäftskonto. Lass die Umleitungs-URI leer.
2. **Authentifizierung → Öffentliche Clientflows zulassen: Ja** — ohne das endet die Anmeldung mit dem Fehler AADSTS7000218.
3. **API-Berechtigungen → Berechtigung hinzufügen → Microsoft Graph → Delegierte Berechtigungen → `Tasks.Read`**.
4. Kopiere die **Anwendungs-ID (Client)** und füge sie in Brulion ein (**Notizen importieren → Microsoft To Do**). Unter **Mehr** steht die Autorität: `consumers` (die Voreinstellung) für persönliche Konten, `organizations` für Geschäftskonten, `common` für beide.

Dann **Bei Microsoft anmelden**: Öffne microsoft.com/devicelogin (auch auf einem Telefon), gib den angezeigten Code ein und melde dich an. Brulion bittet nur um das Lesen von Aufgaben und hält das Anmeldetoken nur für die Dauer des Downloads im Speicher — es speichert nichts.

Ohne Registrierung: Melde dich im Graph Explorer (developer.microsoft.com/graph/graph-explorer) an, stimme `Tasks.Read` zu, führe `GET https://graph.microsoft.com/v1.0/me/todo/lists?$expand=tasks` aus, speichere die Antwort als `.json`-Datei und wähle sie mit dem Knopf **Dateien wählen…** — ohne Schritte und Dateien. Im Browser funktioniert nur dieser Weg.

### Tabellenkalkulationen (CSV) und Airtable
Eine als CSV gespeicherte Tabelle — aus Excel, LibreOffice, Google Tabellen, Numbers oder einer anderen App — wird zu **einer Seite pro Zeile**: Die Zellen kommen mit ihren Typen in die [[Tags und Eigenschaften|Eigenschaften]] der Seite (Zahlen, Datumsangaben, Kontrollkästchen, Listen, Tags, Links zu den Seiten anderer Zeilen), und eine Obsidian-Datenbank neben den Seiten zeigt sie alle als Tabelle ([[Abfragen#Datenbanken aus Obsidian (Bases)|Datenbanken]]). Oder wähle **Eine Seite mit der Tabelle**.

Vor dem Import zeigt die Karte **Spalten und Eigenschaften**, was Brulion gefunden hat, und lässt dich das ändern:
- **Seitentitel aus** einer Spalte (erkannt: *Name*, *Title*, *Tytuł*… oder die erste Spalte mit eindeutigen Werten) oder einer **Titelvorlage** wie `{{Autor}} – {{Titel}}`; **Unterordner** wie `{{Kategorie}}`;
- **Seitentext aus** einer Spalte (erkannt: eine lange Spalte *Notes* oder *Description*) — die anderen Spalten sind Eigenschaften;
- für jede Spalte ihr Eigenschaftsname und Typ oder **Auslassen**;
- unter **Kodierung, Trennzeichen, Kopfzeile…**: Polnische Exporte aus altem Excel (Windows-1250), `;` als Trennzeichen und Dateien ohne Kopfzeile werden von selbst erkannt und lassen sich von Hand wählen;
- die ersten Zeilen mit den Titeln, die ihre Seiten bekommen, und die erste Seite genau so, wie sie geschrieben wird.

**Airtable**: Lade eine Ansicht als CSV herunter (**••• → Download CSV**) und wähle sie — Anhänge („foto.jpg (https://…)“) lassen sich mit **Anhänge herunterladen** ins Notizbuch holen (die Links von Airtable laufen nach ein paar Stunden ab), und verknüpfte Datensätze werden zu Links zu den Seiten der Zeilen, die sie nennen. Oder verbinde dich mit einem **persönlichen Zugriffstoken** (erstelle es auf airtable.com/create/tokens mit den Scopes `data.records:read` und `schema.bases:read`): Wähle die Base und ihre Tabellen, und Brulion lädt sie mit ihren Feldtypen und Anhängen herunter. Das Token bleibt nur bis zum Ende des Downloads im Speicher.

### Todoist
Jedes Projekt wird zu einer Seite mit [[Aufgaben|Aufgaben]]: Abschnitte als Überschriften, Unteraufgaben eingerückt, Prioritäten (p1 `🔺`, p2 `⏫`, p3 `🔼`), Fälligkeitsdaten `📅` (mit einer Deadline: das Datum `⏳` und die Deadline `📅`), wiederkehrende Daten als `🔁`-Regeln, wo Brulion sie versteht („every monday“, „jeden Montag“, `every!` zählt ab der Erledigung), Labels als Tags, Beschreibungen und Kommentare unter der Aufgabe.
- **Mit dem API-Token** (Todoist: **Einstellungen → Integrationen → Entwickler**): Füge es ein, und Brulion lädt aktive und archivierte Projekte, offene und erledigte Aufgaben (`- [x] … ✅ Datum`), ihre Kommentare und deren angehängte Dateien herunter. Das Token wird nirgends gespeichert.
- **Ohne Token**: Exportiere ein Projekt als Vorlage (**••• → Als Vorlage exportieren**, CSV) oder lade ein Backup herunter (**Einstellungen → Backups**) und wähle die Dateien — mehrere Projekte oder ein ganzes Backup-ZIP auf einmal.

### OneNote
**Bei Microsoft anmelden** mit derselben kostenlosen App-Registrierung wie für Microsoft To Do (oben) — füge ihr die delegierte Berechtigung **`Notes.Read`** hinzu. Wähle nach der Anmeldung die Notizbücher; Brulion lädt ihre Abschnitte, Abschnittsgruppen und Seiten mit Bildern (in voller Auflösung) und angehängten Dateien herunter. Notizbücher, Abschnittsgruppen und Abschnitte werden zu Ordnern, die Unterseiten einer Seite zu einem Ordner daneben; To-do-Tags werden zu Aufgaben, andere Tags (`#important`…) zu Tags, Links zwischen Seiten zu Wiki-Links. OneNote lässt Apps nur wenige Seiten pro Minute herunterladen, daher dauert ein großes Notizbuch eine Weile. In der Browserversion lässt sich OneNote nicht importieren (Microsoft erlaubt diese Anmeldung von Webseiten aus nicht).

### Apple Notes
Apple Notes bewahrt seine Notizen in einer Datenbank auf dem Mac auf, die Brulion ohne den Mac liest:
1. Wähle auf dem Mac im Finder **Gehe zu → Gehe zu Ordner …** und gib `~/Library/Group Containers/group.com.apple.notes` ein.
2. Kopiere diesen ganzen Ordner (oder ein ZIP davon: Rechtsklick → **Komprimieren**) auf den Computer oder das Telefon mit Brulion.
3. **Notizen importieren → Apple Notes** und wähle den Ordner oder das ZIP.

Ordner bleiben Ordner (mehrere Accounts — je ein Ordner), die erste Zeile einer Notiz ist ihr Titel, und die Formatierung kommt mit: Überschriften, Fett, Kursiv, Durchgestrichen, Hervorhebungen, Listen, Checklisten, Code, Zitate, Tabellen, Links zwischen Notizen, `#tags`. Bilder und Dateien, Zeichnungen (als Bilder) und gescannte Dokumente (als PDF oder Bilder) werden zu Anhängen. Gesperrte Notizen und die unter *Zuletzt gelöscht* werden ausgelassen (die Vorschau sagt, wie viele); Anhänge, die nur in iCloud liegen, musst du zuerst auf dem Mac öffnen.

### Über die Befehlszeile
`brulion-cli import <file, folder or ZIP>` macht dasselbe wie dieser Bildschirm — mit `--dry-run` zeigt es nur, was geschrieben würde, `--from` wählt die App, und die Zuordnung von CSV hat eigene Optionen (`--title-template`, `--columns "Jahr=text; Preis=skip"`…). Siehe [[Befehlszeile und KI-Agenten]].

### Ein Obsidian-Vault ohne Import
Öffne einfach einen Obsidian-Ordner — auch einen mit Syncthing synchronisierten — auf jedem Gerät als Notizbuch (*Notizbuch wechseln → Anderes Notizbuch öffnen…*) und überlass die Synchronisierung Syncthing; schalte dafür nicht zusätzlich Nextcloud ein. Den Ordner `.obsidian/` zeigt Brulion nicht an und ändert ihn nie — es liest daraus nur die Einstellungen für Journal und Anhänge.

- Den Ordner, die Dateinamen (das Muster `DD.MM.YYYY` von Obsidian ist hier `dd.MM.yyyy`) und die Vorlage des Journals, den Vorlagenordner und den Anhangsordner übernimmt Brulion aus den Einstellungen von Obsidian, solange das Notizbuch keine Datei `.brulion/config.json` hat. **Einstellungen → Notizbuch** zeigt, was übernommen wurde; eine Änderung einer dieser Einstellungen oder der Knopf **Im Notizbuch speichern** speichert sie in `.brulion/config.json` — tu das, wenn du das Notizbuch auch im Browser über Nextcloud öffnest, das `.obsidian/` nicht überträgt. Ein Muster mit einer Wochennummer oder `Do` („27th“) oder Anhänge „neben der Notiz“ werden nicht übernommen — die Einstellungen zeigen eine Warnung, und dann trägst du es selbst ein. Ein Notizbuch, in dem Brulion schon Tage in `journals/` gespeichert hat (oder Anhänge in `assets/`), nutzt diese weiter.
- Verlinke Blöcke mit **Link zum Block kopieren** (`[[Seite#^id]]`) — einen Verweis `((id))` zeigt Obsidian als reinen Text. `⏰`-Erinnerungen sowie `calc`- und `query`-Blöcke sind Syntax von Brulion; Aufgaben des Tasks-Plugins funktionieren in beiden Apps, und die `dataview`-Blöcke von Dataview zeigen ihre Ergebnisse auch in Brulion ([[Abfragen#Dataview-Abfragen aus Obsidian|Dataview-Abfragen]]).
- Die Canvas-Dateien von Obsidian (`.canvas`) öffnen sich in der Canvas-Ansicht und bleiben nach dem Bearbeiten in Brulion für Obsidian lesbar ([[Canvas]]).
- Bearbeite nicht dieselbe Notiz im selben Moment in beiden Apps; Brulion übernimmt Änderungen auf der Festplatte, sobald sie passieren, und frühere Versionen bleiben im Verlauf.
- *Synchronisierungszentrale → Syncthing → .stignore erstellen* fügt Regeln hinzu, die das Fensterlayout von Obsidian (`.obsidian/workspace*.json`) und den Ordner `.trash` überspringen, damit diese Dateien keine Konflikte verursachen. Kopiere `.stignore` auf jedes Gerät — Syncthing überträgt die Datei nicht.

### Webseiten aus dem Browser (Web Clipper)
Die Erweiterung **Brulion Web Clipper** für Chrome, Chromium, Brave, Edge und Firefox speichert, was du liest: den **Artikel** einer Seite (ihren Text ohne Menüs und Werbung), die **Auswahl**, die **ganze Seite**, einen **Screenshot** des sichtbaren Teils oder nur den **Link** — als Markdown, mit den Bildern in den Anhängen des Notizbuchs und den mathematischen Formeln von Artikeln (KaTeX, MathJax, Wikipedia, MathML) als `$…$` und `$$…$$`.

1. Installiere die Erweiterung aus ihrem Paket unter den Dateien einer Version auf GitHub (`brulion-clipper-…-chrome.zip`, entpackt: in Chromium-Browsern *Erweiterungen → Entwicklermodus → Entpackte Erweiterung laden*; `brulion-clipper-…-firefox.xpi`, noch nicht von Mozilla signiert: in Firefox *about:debugging → Temporäres Add-on laden*).
2. Verbinde sie einmal mit Brulion: **Einstellungen → App → Browser-Erweiterung (Web Clipper) → Browser verbinden** (die Zeile jedes Browsers zeigt, ob er verbunden ist) oder im Terminal mit `brulion-cli clip install` (`brulion-cli clip status` prüft es; unter NixOS erledigt das das Modul).
3. Klick auf einer Seite auf den Knopf der Erweiterung (**Alt+Shift+B**): Wähle, was gespeichert wird, den Titel, **wohin** — eine neue Seite in einem Ordner (standardmäßig `Clippings`; wahlweise auch mit einem Link im heutigen Journal), das heutige [[Journal, Kalender und Vorlagen|Journal]] oder das Ende des Abschnitts einer Überschrift auf einer Seite („## Zu lesen“) —, die Vorlage, Tags und **Clip**. **Open in Brulion** zeigt das Ergebnis.

Ein Rechtsklick auf eine Seite, eine Auswahl, einen Link oder ein Bild speichert das Angeklickte mit den Voreinstellungen aus den Optionen, und **Alt+Shift+K** speichert die Auswahl oder den Artikel sofort. Vorlagen: die eigene von Brulion (Frontmatter mit Quelle, Autor, Datumsangaben und Tags), im Stil des Web Clippers von Obsidian und von Joplin, ein kurzes „Link und Auswahl“ für das Journal, eine Seite aus deinem Vorlagenordner oder ein eigener Text in den Optionen der Erweiterung — mit den Variablen der [[Journal, Kalender und Vorlagen|Vorlagen]] und `{{url}}`, `{{site}}`, `{{author}}`, `{{published}}`, `{{content}}`, `{{selection}}`, `{{tags}}`.

Es gibt keinen Server: Der Browser übergibt den Ausschnitt an `brulion-cli` auf demselben Computer, und die einzigen Anfragen gehen nach den Bildern des Ausschnitts, an deren eigene Websites — eine Seite aus dem Internet bringt den Computer nie dazu, etwas aus deinem Heimnetz abzurufen. Ohne diese Verbindung — auf dem Telefon, in der Browserversion — kopiert die Erweiterung die Seite **als formatierten Text**: Füge ihn in eine Notiz ein, und er wird zu Markdown; unter Android speichert **Teilen → Brulion** Titel und Adresse einer Seite. Die Dokumentation für Entwickler: docs/CLIPPER.md im Repository.

## Export
- ein **ZIP**-Archiv mit Markdown, auch im Aufbau von Obsidian oder Logseq,
- eine statische **HTML-Website** oder eine einzelne HTML-Datei (Mermaid-Diagramme und Diagramme aus Tabellen als Bilder, siehe [[Diagramme#Export|Diagramme]] und [[Tabellen und Diagramme|Tabellen und Diagramme]]),
- **PDF** und **Word (DOCX)** — fertig zum Drucken und Bearbeiten, von Brulion selbst erstellt, ohne Pandoc oder LaTeX, auch auf einem Telefon (siehe [[#Eine einzelne Seite|Eine einzelne Seite]]),
- **Pandoc Markdown** — ein Dokument, das sich in eine Word-, LibreOffice-, PDF- oder EPUB-Datei umwandeln lässt,
- **JSON** mit dem gesamten Inhalt,
- **iCalendar** — Aufgaben und Erinnerungen für einen Kalender,
- **OPML** — eine Gliederung,
- **CSV** — eine Aufgabenliste.

Eine einzelne Tabelle aus einer Notiz kopierst du oder speicherst sie über ihr Menü als CSV, und eine CSV-Datei fügst du mit dem Befehl `/Tabelle aus CSV…` als Tabelle ein — siehe [[Tabellen und Diagramme#CSV: Tabellenkalkulationen|Tabellen und Diagramme]].

Die fertige Datei speicherst du mit dem Knopf **Speichern…** im Speicherdialog des Systems; im Browser wird die Datei heruntergeladen (Chrome und Edge auf einem Computer fragen zuerst, wo sie gespeichert werden soll).

**Bilder aus dem Internet** (`![Beschreibung](https://…)`) beim Export nach HTML, PDF, DOCX und Pandoc: Wähle **Adressen behalten** — die Datei ist klein, aber die Bilder erscheinen nur mit Netzzugang — oder **Kopien einbinden**: Die Bilder kommen in den Export (in einer einzelnen HTML-Datei — in die Datei selbst, bei einer HTML-Website und einem Pandoc-Archiv — in den Ordner `assets/web`). Brulion nimmt die Kopien aus dem Cache des Geräts und lädt fehlende zuerst herunter; ein Bild, das sich nicht herunterladen lässt, bleibt eine Adresse, und der Bericht nach dem Export führt es auf. Bilder von diesem Gerät oder aus deinem Heimnetz (z. B. `192.168.…`, `nas.local`) lädt der Export nicht selbst herunter — er bindet sie ein, wenn du sie vorher in einer Notiz angezeigt hast. Die Kopien belegen zusammen höchstens 256 MB; weitere Bilder bleiben Adressen. Dieses Gerät merkt sich deine Wahl. Andere Formate lassen den Text deiner Notizen unverändert.

Beim HTML-Export führt ein Tag zu der Seite, die er nennt, und der Export nach Logseq schreibt `#[[Projekte/Zuhause]]`, wenn die Seite dort anders heißt als der Tag. Der Export nach Obsidian und Markdown lässt Tags unverändert.

### Ein Dokument für Pandoc
Das Format **Pandoc Markdown (ZIP)** ist ein Archiv mit einer `.md`-Datei und den Anhängen, zu denen ihre Links führen. Exportiere das ganze Notizbuch, einen Ordner oder eine einzelne Seite (dann ist das Dokument diese Seite). Entpacke das Archiv und führe in seinem Ordner [pandoc](https://pandoc.org) aus:

```
pandoc "Mein Notizbuch.md" -o "Mein Notizbuch.docx"
```

Statt `.docx` kannst du `.odt`, `.epub`, `.html` oder `.pdf` angeben (PDF braucht LaTeX). Jede Notiz ist ein Kapitel mit ihrem Titel als Überschrift. `[[…]]`-Links sowie Verweise auf Blöcke und Überschriften führen zu Stellen im Dokument, und Einbettungen werden eingefügt. Formeln (`$…$`, `$$…$$`, ein ` ```math `-Block) werden zu Formeln von pandoc, Callouts zu Kästen (`::: callout`) und Aufgaben zu Kontrollkästchen. Datumsangaben und Erinnerungen werden in Worten geschrieben („fällig: 2026-10-20“), weil Emoji nicht in jedem Format funktionieren. Text, den pandoc anders lesen würde als Brulion (HTML, `@`, `^`, `~`), bekommt einen Backslash davor.

### Eine einzelne Seite
Die geöffnete Seite exportierst du, ohne hierherzukommen: Wähle im Menü der Seite (⋮) **Seite exportieren…** oder **Drucken…** (auch über die Befehlspalette; auf einem Computer Ctrl+P). Die Formate für eine einzelne Seite:

- **Markdown** — die Datei der Notiz genau so, wie sie ist,
- **Markdown mit Anhängen** — ein ZIP-Archiv mit der Notiz und den Bildern und Dateien, auf die sie verlinkt,
- **HTML** — eine einzelne Webseite mit den Bildern darin,
- **PDF** — Seiten, fertig zum Drucken oder Versenden,
- **Word (DOCX)** — ein Dokument zum Weiterbearbeiten in Word, LibreOffice Writer oder Google Docs,
- **Pandoc Markdown** — ein Dokument für pandoc (siehe oben).

**Als Datei speichern…** öffnet den Speicherdialog des Systems (unter Android „Speichern unter“, und daneben gibt es auch **In Downloads speichern**); im Browser wird die Datei heruntergeladen. Markdown und HTML kannst du auch in die Zwischenablage kopieren.

PDF und DOCX erstellt Brulion selbst: Überschriften, Listen mit Kontrollkästchen für Aufgaben, Tabellen, Code, Formeln, an die Seite angepasste Bilder und [[Diagramme|Diagramme]] als Bilder. Fälligkeitsdaten und Erinnerungen werden in Worten geschrieben („fällig: 2026-11-20“), weil sich farbige Emoji nicht drucken lassen. Links auf Webseiten funktionieren, und Links auf andere Notizen sind reiner Text. Das PDF hat seine Schriften eingebettet, sodass Umlaute und Buchstaben mit Akzent auf jedem Gerät gleich aussehen. Das Papier ist A4 — oder Letter, wenn die Region des Geräts das verwendet (z. B. die USA, Kanada). Eine sehr große Tabelle (über 1500 Zeilen) kommt nur mit ihren ersten Zeilen aufs Papier, und Word nimmt höchstens 63 Spalten an — der Bericht nach dem Export führt das auf. Exportierst du ein ganzes Notizbuch oder einen Ordner nach PDF oder DOCX, beginnt jede Notiz auf einer neuen Seite.

**Drucken…** öffnet auf einem Computer den Druckdialog des Systems (Drucker, Anzahl der Kopien, Papiergröße), unter Android das Drucken des Systems mit seinen Druckern und der Option „Als PDF speichern“ und im Browser dessen eigenen Druckdialog.

**Mit einem Passwort schützen** (für HTML — hier und in **Import und Export** für **HTML-Dokument**) verschlüsselt die Datei so wie [[#Veröffentlichen|passwortgeschützte Seiten]]: Wer sie öffnet, sieht nur „Geschützte Seite“ mit einem Passwortfeld, und der Browser öffnet die Seite mit dem Passwort — auch direkt von der Festplatte oder aus einem E-Mail-Anhang, mit den Bildern darin. Ohne das Passwort ist nichts von der Notiz zu sehen, nicht einmal ihr Titel (nur der Name der Datei, den du beim Speichern wählst). Gib das Passwort zweimal ein; Brulion bewahrt es nicht auf, und ein vergessenes Passwort lässt sich nicht wiederherstellen. Wähle ein langes (mehrere Wörter): Jeder, der die Datei hat, kann Passwörter durchprobieren.

### Ein QR-Code
Der schnellste Weg, jemandem im selben Raum eine Notiz zu geben: **QR-Code…** im Menü der Seite (⋮), unter **Mehr** oder in der Befehlspalette („Als QR-Code teilen…“) zeigt die Notiz als QR-Code. Richte die Kamera eines anderen Telefons darauf, und der Text der Notiz erscheint dort — ohne Internet, ohne Konto und ohne App auf der anderen Seite. **QR-Code…** im Menü eines Blocks (oder unter **Mehr** einer Auswahl) macht dasselbe nur mit den gewählten Blöcken.

- **Markdown** gibt die Notiz genau so, wie sie geschrieben ist — eine andere Notiz-App (Brulion, Obsidian, Logseq) bekommt sie vollständig, mit Links und Aufgaben.
- **Reiner Text** gibt, was die Notiz zeigt, wie „Als reinen Text kopieren“: Aufzählungspunkte „•“, Aufgaben ☐ und ☑, Links als ihre Beschriftungen.
- **Titel einschließen** stellt den Titel der Seite an den Anfang (bei einer Tagesnotiz: ihren Tag); eine Notiz, die mit einem eigenen `# Titel` beginnt, hat schon einen.

Ein Code fasst etwa dreitausend Buchstaben (weniger mit Emoji und Umlauten). Eine längere Notiz wird in einige etwa gleich große Codes aufgeteilt — **Code 1 von 3**, mit ‹ › oder den Pfeiltasten: Scanne sie nacheinander und füge die Texte zusammen. Höchstens zwanzig Codes; wähle bei einer längeren Notiz den Teil aus, den du teilen willst.

## Veröffentlichen
**Veröffentlichen** — der dritte Tab von Import und Export — bringt Seiten mit einem Klick ins Web: als kostenlose Website auf **GitHub Pages**, als Ordner deiner **Nextcloud** mit einem öffentlichen Link (wenn du willst, mit Passwort und Ablaufdatum), als Ordner auf **deinem eigenen Server** (WebDAV) oder als **Ordner auf diesem Computer**, den ein Webserver oder eine Sync-App übernimmt. Dorthin kommst du auch mit **Veröffentlichen…** im Menü einer Seite (⋮), **Ordner veröffentlichen…** im Menü eines Ordners in der Seitenleiste, **Veröffentlichen…** in der Übersicht eines Tags und über die Befehlspalette.

1. **Neues Ziel…**: Wähle, wohin, gib ihm einen Namen und, was es braucht — das Repository (`owner/name`) für GitHub, Server, Benutzernamen, App-Passwort und Ordner für Nextcloud, die WebDAV-Adresse des Ordners für deinen eigenen Server. GitHub nutzt das Token, das du im Tab GitHub der Synchronisierungszentrale gespeichert hast (es braucht den Scope „repo“).
2. **Was veröffentlicht wird**: Füge eine Seite, einen Ordner, einen Tag oder das ganze Notizbuch hinzu (**Hinzufügen…**). Wähle, ob **auch die Seiten, auf die sie verlinken**, mitgehen, ob **nur mit `publish: true` markierte Seiten** gehen und ob **Erweiterungsseiten** und **Unterhaltungen mit KI** gehen dürfen (standardmäßig nicht). **Webseiten** ergeben eine kleine Website — eine Seite pro Notiz, ein Inhaltsverzeichnis, Tag-Seiten, Rückverweise und ein Suchfeld; **Ein Dokument** ergibt eine einzige Datei mit allem.
3. **Vorschau** zeigt, was eine Veröffentlichung tun würde — welche Dateien neu, geändert, unverändert oder zu entfernen sind — und jede **ausgelassene** Seite mit dem Grund, ohne etwas zu senden.
4. **Veröffentlichen**. Gesendet wird nur, was sich geändert hat (auf GitHub: ein Commit). Die Adresse wird mit **Öffnen** und **Link kopieren** angezeigt.

Nie veröffentlicht werden: Seiten mit `publish: false` (im Frontmatter, auch `publikuj: nie`), versteckte Ordner, Konfliktkopien, verschlüsselte Seiten und Dateien — und verschlüsselte Fragmente werden aus den veröffentlichten Seiten herausgeschnitten. Eine veröffentlichte Seite verlinkt nur auf andere veröffentlichte Seiten; Links auf den Rest sind reiner Text, und Rückverweise und Tag-Seiten führen nur veröffentlichte Seiten auf.

Hat jemand inzwischen eine veröffentlichte Datei am Ziel geändert, wird nichts ersetzt: Brulion führt diese Dateien auf, und **Ersetzen** veröffentlicht darüber. **Veröffentlichung zurückziehen…** (im Menü des Ziels) entfernt alles, was das Ziel veröffentlicht hat — auch den Nextcloud-Link — und lässt deine Notizen in Ruhe.

Ziele und ihre Passwörter bleiben auf diesem Gerät (nie im Notizbuch): Richte das Ziel auf einem anderen Gerät erneut ein; auf GitHub sendet die erste Veröffentlichung von dort trotzdem nur, was neu ist. Im Terminal geht dasselbe mit `brulion-cli publish …` (siehe [[Befehlszeile und KI-Agenten|Befehlszeile und KI-Agenten]]).

Nextcloud zeigt einen geteilten Ordner als Liste von Dateien: Man öffnet dort eine Seite oder lädt den Ordner herunter; für eine einzige Datei zum Lesen im Browser wähle **Ein Dokument**.

**Passwortgeschützte Seiten** (ein Schalter in den Einstellungen des Ziels, mit dem Passwort der Seiten) stellen jede Seite und jedes Bild verschlüsselt ins Web — auch auf GitHub Pages und deinem eigenen Server, die keine eigenen Passwörter haben. Wer die Website öffnet, sieht nur eine „Geschützte Seite“, die nach dem Passwort fragt; der Browser öffnet die Seite damit, und mit **Merken, bis der Browser geschlossen wird** öffnen sich die Links zu den anderen Seiten, ohne erneut zu fragen. Ohne das Passwort ist nichts von den Seiten zu sehen — weder ihre Titel noch die Namen von Seiten, Ordnern, Tags oder Bildern; die Website hat dann keine Suche. Das Passwort bleibt auf diesem Gerät, wie die anderen Passwörter. Wähle ein langes (mehrere Wörter): Jeder kann die verschlüsselten Dateien herunterladen und Passwörter durchprobieren. Der Browser braucht eine sichere Adresse (https), um sie zu öffnen, und eine aus einem Ordner auf der Festplatte geöffnete Website zeigt ihre Seiten ohne Bilder (**Ein Dokument** hat sie in sich). Schaltest du es für eine schon früher veröffentlichte Website ein, entfernt die nächste Veröffentlichung die unverschlüsselten Dateien, auf GitHub bleiben sie aber im Verlauf des Branches.

Weil deine Notizen gewöhnliche Dateien sind, ist die einfachste Sicherung, den Ordner des Notizbuchs zu kopieren.

Zurück zum [[Inhalt|Inhaltsverzeichnis]]. Wenn du verstehen willst, was in den Dateien steht, sieh dir [[Dateiformat|Dateiformat]] an.
