---
tags: [dokumentation]
aliases: [Whiteboard, Whiteboards, Obsidian Canvas, JSON Canvas, Mindmap, Board, Pinnwand]
brulion: document
---
# Canvas

Ein **Canvas** ist ein Whiteboard: Karten, frei auf einer endlosen Fläche verteilt und mit Linien verbunden. Eine Karte kann ein kurzer Text (Markdown) sein, eine deiner Notizen, eine andere Datei des Notizbuchs oder eine Webadresse. Gruppen fassen mehrere Karten in einem Rahmen mit einer Beschriftung zusammen. Nutze es, um ein Projekt zu planen, für Mindmaps, Moodboards, eine Übersicht, wie deine Notizen zusammenhängen, oder eine Wand voller Haftnotizen vor einer Prüfung.

Ein Canvas ist eine `.canvas`-Datei im offenen Format **JSON Canvas** — demselben, das Obsidian Canvas verwendet. Ein in Obsidian erstelltes Canvas lässt sich in Brulion öffnen und bearbeiten, und umgekehrt; Brulion ändert nur, was du änderst, und lässt alles andere in der Datei Byte für Byte, wie es ist (auch Einstellungen von Obsidian-Plugins, die es nicht kennt).

## Ein neues Canvas
- In der Ansicht **Canvas** legt **Neues Board** ein leeres Canvas im Hauptordner des Notizbuchs an und öffnet es. Seine Datei bekommt einen Namen mit einer Nummer (`canvas-….canvas`). In der Seitenliste der Seitenleiste stehen Canvas nicht: Zum Umbenennen benenne die Datei im Ordner des Notizbuchs oder in Obsidian um.
- Ein Canvas öffnet sich aus der Liste oben in der Ansicht **Canvas**, über einen Link `[[Plan.canvas]]`, aus der Suche und aus dem Schnellwechsler (`Ctrl+O`). Eines, das ein anderes Programm oder die Synchronisierung hinzufügt, erscheint dort von selbst.

## Karten hinzufügen
- **Karte hinzufügen** legt eine Textkarte auf das Canvas; doppelklicke sie, um zu schreiben. Der Text ist Markdown: Überschriften, Listen, `**fett**`, `[[Links]]`, `#Tags`, Aufgaben.
- Mit **Notiz hinzufügen** wählst du eine Seite des Notizbuchs, **Weblink hinzufügen** nimmt eine Adresse an, und **Gruppe hinzufügen** fügt einen Rahmen mit einer Beschriftung hinzu.
- Um zwei Karten zu verbinden, wähle eine aus, drücke **Verbinden** und klicke auf die andere.

## Was Karten zeigen
- Eine **Textkarte** zeigt ihr Markdown formatiert.
- Eine **Notizkarte** zeigt den Titel der Seite, ihre ersten Tags und Eigenschaften und den Anfang ihres Texts. Doppelklicke sie oder klicke auf ihren Titel, um die Seite zu öffnen.
- Bilder, Zeichnungen, PDFs und andere Dateien auf einem in Obsidian erstellten Canvas zeigen ihren Namen. Weblinks zeigen die Adresse, und ein Klick öffnet sie.

## Navigieren
- **Das Canvas verschieben**: Halte die Leertaste (`Space`) gedrückt und ziehe, oder ziehe mit der mittleren Maustaste. Auf einem Touchscreen ziehst du mit einem Finger.
- **Vergrößern** und **Verkleinern** sind in der Werkzeugleiste, und **Einpassen** zeigt das ganze Canvas, soweit es bei 35 % Platz hat.
- Auf einem Telefon zeigt **Werkzeuge** in der Werkzeugleiste die Schaltflächen für Rückgängig, Raster, Export und Zoom.

## Auswählen und bearbeiten
- Klicke auf eine Karte oder eine Linie, um sie auszuwählen; `Shift`+Klick fügt eine Karte der Auswahl hinzu. Ziehe mit der Maus auf einer leeren Stelle, um mehrere Karten mit einem Rechteck auszuwählen; `Ctrl+A` wählt alle aus.
- Ziehe ausgewählte Karten, um sie zu verschieben. Ziehe an der rechten unteren Ecke einer Karte, um ihre Größe zu ändern. **Am Raster ausrichten** richtet die Karten dabei aus.
- Doppelklicke auf eine Textkarte oder eine Gruppe, um ihren Text zu bearbeiten; `Esc` oder ein Klick daneben beendet die Bearbeitung.
- Ist eine Karte ausgewählt, hat die Werkzeugleiste **Verbinden**, Farben und **Karte löschen**. Ist eine Linie ausgewählt, hat sie ein Feld für die Beschriftung, Farben und **Löschen**.
- Sind mehrere Karten ausgewählt, kannst du sie mit einer Leiste auf dem Canvas ausrichten, gleichmäßig verteilen, färben, duplizieren oder löschen.
- **Rückgängig** und **Wiederholen** (`Ctrl+Z`, `Ctrl+Shift+Z`) gelten für jede Änderung außer der Beschriftung und der Farbe einer Linie. `Ctrl+D` dupliziert die ausgewählten Karten, `Del` löscht sie.
- Die Pfeiltasten verschieben die ausgewählten Karten um einen Punkt, mit `Shift` um zehn und bei eingeschaltetem Raster um einen Rasterschritt; `Esc` hebt die Auswahl auf.

## Links, Suche und Umbenennen
- Notizen auf einem Canvas und `[[Links]]` in seinen Textkarten zählen als Links: Die **Rückverweise** der Notiz zeigen das Canvas (ein Klick öffnet es), ebenso der Graph.
- Die **Suche** findet Canvas anhand des Texts ihrer Karten; ein Ergebnis öffnet das Canvas.
- Wenn du eine Seite oder eine Datei **umbenennst oder verschiebst**, zieht jedes Canvas nach, das sie zeigt oder auf sie verlinkt: Brulion schreibt den Pfad in der Canvas-Datei neu.
- Aufgaben und Erinnerungen auf einer Canvas-Karte sind dort nur Text: Sie erscheinen nicht unter **Aufgaben** und klingeln nie.
- **Advanced-Canvas-Portale** aus Obsidian (`portal`, `interdimensionalEdges`) zeigen eine schreibgeschützte Miniaturvorschau des Ziel-Canvas mit Klick zum Öffnen, schützen vor fehlenden oder zyklischen Verweisen und bewahren alle Plugin-Felder beim Speichern verlustfrei.

## Speichern, Synchronisierung und Export
- Ein Canvas speichert sich kurz nach jeder Änderung von selbst. Ändert ein anderes Gerät oder Obsidian es, während du es offen hast, werden beide Versionen Karte für Karte zusammengeführt. Ist seine Datei beschädigt oder erst teilweise synchronisiert, bleibt sie, wie sie ist: Brulion sagt es, behält deine Änderungen und speichert sie, sobald die Datei wieder lesbar ist.
- Hat sich dasselbe Canvas auf zwei Geräten geändert, führt die Synchronisierung es Karte für Karte zusammen (eine Karte, die auf dem einen Gerät verschoben und auf dem anderen bearbeitet wurde, behält beide Änderungen). Wenn das nicht geht, wählst du unter **Synchronisationskonflikte**, welche Version du behältst. **Beide behalten** legt die Karten beider auf ein Canvas; ist eine der Dateien beschädigt, lässt sich nur eine Version behalten.
- **Exportieren** in der Werkzeugleiste → **PNG exportieren** oder **SVG exportieren** lädt ein Bild des ganzen Canvas herunter, oder **Nur ausgewählte Karten**.

> [!example] Ausprobieren
> Drücke in der Ansicht **Canvas** auf **Neues Board**, dann zweimal auf **Karte hinzufügen**, ziehe die Karten auseinander und verbinde sie.
