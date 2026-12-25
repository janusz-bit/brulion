---
tags: [dokumentation]
aliases: [Whiteboard, Whiteboards, Obsidian Canvas, JSON Canvas, Mindmap, Board, Pinnwand]
brulion: document
---
# Canvas

Ein **Canvas** ist ein Whiteboard: Karten, frei auf einer endlosen Fläche verteilt und mit Linien verbunden. Eine Karte kann ein kurzer Text (Markdown) sein, eine deiner Notizen (die ganze Seite oder nur ein Abschnitt), ein Bild, eine Zeichnung, ein PDF, ein anderes Canvas, eine beliebige andere Datei oder eine Webadresse. Gruppen fassen mehrere Karten in einem Rahmen mit einer Beschriftung zusammen. Nutze es, um ein Projekt zu planen, für Mindmaps, Moodboards, eine Übersicht, wie deine Notizen zusammenhängen, oder eine Wand voller Haftnotizen vor einer Prüfung.

Ein Canvas ist eine `.canvas`-Datei im offenen Format **JSON Canvas** — demselben, das Obsidian Canvas verwendet. Ein in Obsidian erstelltes Canvas lässt sich in Brulion öffnen und bearbeiten, und umgekehrt; Brulion ändert nur, was du änderst, und lässt alles andere in der Datei Byte für Byte, wie es ist (auch Einstellungen von Obsidian-Plugins, die es nicht kennt).

## Ein neues Canvas
- In der Ansicht **Canvas** legt **Neues Board** ein leeres Canvas im Hauptordner des Notizbuchs an und öffnet es. Seine Datei bekommt einen Namen mit einer Nummer (`canvas-….canvas`). In der Seitenliste der Seitenleiste stehen Canvas nicht: Zum Umbenennen benenne die Datei im Ordner des Notizbuchs oder in Obsidian um.
- Ein Canvas öffnet sich aus der Liste oben in der Ansicht **Canvas**, über einen Link `[[Plan.canvas]]`, aus der Suche und aus dem Schnellwechsler (`Ctrl+O`). Eines, das ein anderes Programm oder die Synchronisierung hinzufügt, erscheint dort von selbst.

## Karten hinzufügen
- **Doppelklicke** (tippe doppelt) auf eine leere Stelle — dort erscheint eine Textkarte, und du kannst sofort schreiben. Der Text ist Markdown: Überschriften, Listen, `**fett**`, `[[Links]]`, `#Tags`, Aufgaben.
- Die Werkzeugleiste: **Karte hinzufügen**, **Notiz hinzufügen…** (wähle eine Seite oder gib einen neuen Namen ein, um sie anzulegen), **Datei hinzufügen…** (ein Bild, ein PDF oder eine beliebige Datei — sie wird in die Anhänge des Notizbuchs kopiert), **Webadresse hinzufügen…**, **Gruppe** (um die ausgewählten Karten). Auf einem Telefon findest du sie unter **+**.
- **Ziehe eine Seite** aus der Seitenleiste auf das Canvas — sie wird dort, wo du sie ablegst, zu einer Notizkarte. Aus einer anderen App hereingezogene Dateien werden ebenfalls hinzugefügt.
- **Einfügen** (`Ctrl+V`): auf einem Canvas kopierte Karten (auch aus Obsidian), ein Bild, kopierte Dateien, eine Webadresse (eine Linkkarte) oder beliebiger Text (eine Textkarte).
- **Von der Seite einer Karte ziehen**: Wenn der Zeiger über einer Karte ist, erscheinen an ihren Seiten vier kleine Kreise. Ziehe einen davon auf eine andere Karte, um die beiden zu verbinden; lass ihn auf einer leeren Stelle los, und dort erscheint eine neue, verbundene Karte.

## Was Karten zeigen
- Eine **Textkarte** zeigt ihr Markdown formatiert; doppelklicke sie, um sie zu bearbeiten (`Esc` oder ein Klick daneben beendet die Bearbeitung, die Karte wächst mit dem Text).
- Eine **Notizkarte** zeigt die Seite so, wie sie im Editor aussieht, oder nur den Abschnitt oder Block, auf den sie zeigt (`#Überschrift`, `#^block`). Eine lange Notiz scrollst du mit dem Mausrad, während die Karte ausgewählt ist. Doppelklicke, um die Notiz zu öffnen.
- **Bilder**, **Zeichnungen** (im Design der App), **PDFs** (die erste Seite) und **Canvas** (ihr Gesamtbild) zeigen ein Bild; andere Dateien ihren Namen. Links zu Webadressen zeigen die Adresse — Brulion lädt die Seite selbst nie.
- Wenn du weit herauszoomst, zeigen Karten nur noch ihren Titel in großen Buchstaben, sodass du dich auch auf einem großen Canvas noch zurechtfindest.

## Navigieren
- **Das Canvas verschieben**: das Mausrad oder zwei Finger auf dem Touchpad, die mittlere Maustaste, oder halte die Leertaste (`Space`) gedrückt und ziehe. Auf einem Touchscreen ziehst du mit einem Finger.
- **Zoomen**: `Ctrl` + Mausrad, Finger auf dem Touchpad oder dem Bildschirm zusammen- oder auseinanderziehen, `Ctrl+=` / `Ctrl+-`, `Ctrl+0` für 100 %. **Das ganze Canvas anzeigen**: `Shift+1`; die Auswahl: `Shift+2`.

## Auswählen und bearbeiten
- Klicke auf eine Karte oder eine Linie, um sie auszuwählen; `Shift`+Klick fügt sie der Auswahl hinzu. Ziehe auf einer leeren Stelle, um mehrere Karten mit einem Rechteck auszuwählen. Auf einem Telefon schaltest du dafür in der Werkzeugleiste **Mehrere auswählen** ein.
- Ziehe ausgewählte Karten, um sie zu verschieben — eine Gruppe bewegt sich zusammen mit den Karten darin. Ziehe an einer Ecke oder einer Seite einer ausgewählten Karte, um ihre Größe zu ändern.
- Die Leiste über der Auswahl: **Farbe** (sechs Farben wie in Obsidian), **Text bearbeiten**, **Öffnen**, **Pfeilspitzen** von Linien (keine, in eine Richtung, in beide Richtungen, umkehren), **Duplizieren** (`Ctrl+D`), **Gruppieren** / **Gruppierung aufheben** (`Ctrl+G` / `Ctrl+Shift+G`), **Ausrichten** und **gleichmäßig verteilen**, **Anordnen** (in den Vordergrund, in den Hintergrund), **Löschen** (`Del`).
- Doppelklicke auf eine **Linie**, um ihr eine Beschriftung zu geben, auf eine **Gruppe**, um sie umzubenennen.
- Ein Rechtsklick (langes Drücken) öffnet das Menü mit denselben und weiteren Befehlen: Kopieren, Ausschneiden, Einfügen, In neuem Tab öffnen.
- **Rückgängig** und **Wiederholen** (`Ctrl+Z`, `Ctrl+Shift+Z`) gelten für jede Änderung.
- Die Pfeiltasten verschieben die ausgewählten Karten (mit `Shift` um einen Punkt), `Enter` bearbeitet die ausgewählte Karte, `Esc` hebt die Auswahl auf.

## Links, Suche und Umbenennen
- Notizen auf einem Canvas und `[[Links]]` in seinen Textkarten zählen als Links: Die **Rückverweise** der Notiz zeigen das Canvas (ein Klick öffnet es an dieser Karte), ebenso der Graph.
- Die **Suche** findet Canvas anhand des Texts ihrer Karten; ein Ergebnis öffnet das Canvas, auf die Karte gezoomt.
- Wenn du eine Seite oder eine Datei **umbenennst oder verschiebst**, zieht jedes Canvas nach, das sie zeigt oder auf sie verlinkt: Brulion schreibt den Pfad in der Canvas-Datei neu.
- Aufgaben und Erinnerungen auf einer Canvas-Karte sind dort nur Text: Sie erscheinen nicht unter **Aufgaben** und klingeln nie.
- **Advanced-Canvas-Portale** aus Obsidian (`portal`, `interdimensionalEdges`) zeigen eine schreibgeschützte Miniaturvorschau des Ziel-Canvas mit Klick zum Öffnen, schützen vor fehlenden oder zyklischen Verweisen und bewahren alle Plugin-Felder beim Speichern verlustfrei.

## Speichern, Synchronisierung und Export
- Ein Canvas speichert sich kurz nach jeder Änderung von selbst. Ändert ein anderes Gerät oder Obsidian es, während du es offen hast, werden beide Versionen Karte für Karte zusammengeführt. Ist seine Datei beschädigt oder erst teilweise synchronisiert, bleibt sie, wie sie ist: Brulion sagt es, behält deine Änderungen und speichert sie, sobald die Datei wieder lesbar ist.
- Hat sich dasselbe Canvas auf zwei Geräten geändert, führt die Synchronisierung es Karte für Karte zusammen (eine Karte, die auf dem einen Gerät verschoben und auf dem anderen bearbeitet wurde, behält beide Änderungen). Wenn das nicht geht, zeigt die **Synchronisierungszentrale** beide Versionen als Bilder und die Schaltfläche **Canvas zusammenführen**.
- **Mehr** → **Als PNG-Bild exportieren** oder **Als SVG-Bild exportieren** speichert ein Bild des ganzen Canvas daneben. Ein HTML-Export des Notizbuchs zeigt Canvas als Bilder.

> [!example] Ausprobieren
> Das Beispiel-Notizbuch (*Einstellungen → Über → Beispiel-Notizbuch*) enthält ein Canvas, *Renovierungsplan.canvas* — öffne es aus der Liste in der Ansicht **Canvas** und verschiebe ein paar Karten.
