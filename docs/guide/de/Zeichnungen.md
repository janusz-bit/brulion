---
tags: [dokumentation]
aliases: [Zeichnung, Zeichnen, Handschriftliche Notizen, Skizzen, Formen, Notizen auf Folien, Unterlage, Drawings]
brulion: document
---
# Zeichnungen

In einer Notiz kannst du zeichnen und von Hand schreiben — mit einem Eingabestift auf dem Tablet, mit dem Finger auf dem Telefon oder mit der Maus am Computer — und auch Diagramme aus Rechtecken, Ellipsen, Linien, Pfeilen und Text zeichnen. Eine Zeichnung ist ein ganz normales Bild im Notizbuch, du siehst sie also auch in Obsidian, im Webbrowser und im Dateimanager, und Syncthing synchronisiert sie wie jede andere Datei.

## Neue Zeichnung
Gib in einem Block `/Zeichnung` ein und drück Enter, oder wähle **Zeichnung einfügen** im Blockmenü (Rechtsklick oder langes Drücken auf den Aufzählungspunkt). Auf dem Telefon gibt es außerdem die Schaltfläche **Zeichnung** in der Leiste über der Tastatur. Das Zeichenbrett öffnet sich. **Zeichnung speichern** legt die Zeichnung in den Ordner `assets` und fügt sie, wenn **In aktuelle Notiz einbetten** angehakt ist, als `![[…svg]]` in die Notiz ein.

Eine Notiz zeigt die Zeichnung als Bild. Um weiterzuzeichnen, öffne das Zeichenbrett und wähle die Zeichnung unter **Gespeicherte SVGs**, oder klicke auf einen Link zu ihrer Datei (`[[…svg]]`): Der Link öffnet das Zeichenbrett mit der Zeichnung.

## Werkzeuge
- **Auswählen** (V) — wähle **Rechteckauswahl** oder **Lasso** im Modus-Umschalter, siehe unten [[#Lasso-Auswahl|Lasso-Auswahl]].
- **Hand** (H) — verschiebt das Blatt ohne zu zeichnen.
- **Stift** (P) — die Linie wird dicker, je fester du den Eingabestift aufdrückst. Mit Maus und Finger reagiert die Linie dynamisch wie echte Tinte.
- **Textmarker** (M) — eine breite, halbtransparente Linie, z. B. um Stellen in Vorlesungsnotizen zu markieren.
- **Formen** — **Rechteck** (R), **Ellipse** (O), **Linie** (L) und **Pfeil** (A), siehe unten [[#Formen und Pfeile|Formen und Pfeile]].
- **Text** (T) — siehe unten [[#Text|Text]].
- **Radierer** (E) — entfernt jede Linie, Form oder jeden Text, den er berührt. Das andere Ende des Eingabestifts (der Radierer am Stift) oder eine gedrückte Stifttaste radiert immer, ohne dass du das Werkzeug wechselst.
- **Stilbereich** (Schaltfläche mit Schiebereglern) — Kontur- und Füllfarben, Strichstärke (1–24 px), Linienart (durchgezogen, gestrichelt, gepunktet), Deckkraft (5–100 %), Druckempfindlichkeit und Handballenerkennung (Nur-Stift-Modus).
- **Papier** — blanko, gepunktet, kariert, liniert oder isometrisch, mit einstellbarem Abstand.
- **Zeichnungshintergrund** — helles oder dunkles Blatt, siehe unten [[#Heller und dunkler Hintergrund|Heller und dunkler Hintergrund]].
- **Rückgängig** und **Wiederholen** (`Ctrl+Z`, `Ctrl+Shift+Z`) — für Linien, Formen, Text, Radieren, Änderungen an der Auswahl (Verschieben, Größe, Drehung, Stil, Gruppieren, Duplizieren, Löschen) sowie Papier- und Hintergrundwechsel.
- **Ansicht / Zoom** und **Fertig** — zurück zur Notiz.

## Formen und Pfeile
Wähle **Rechteck** (R), **Ellipse** (O), **Linie** (L) oder **Pfeil** (A) in der Werkzeugleiste:
- Zieh über das Papier — die Form wächst mit der Bewegung von Eingabestift, Finger oder Maus. Mit gedrückter `Shift`-Taste wird ein Rechteck zum Quadrat, eine Ellipse zum Kreis, und eine Linie oder ein Pfeil rastet in Winkeln ein.
- Konturfarbe, Füllfarbe, Strichstärke, Linienart und Deckkraft kommen aus dem Stilbereich.
- Das Werkzeug bleibt ausgewählt, du kannst also mehrere Formen nacheinander zeichnen; den Stift wählst du wieder mit P.
- Vorhandene Excalidraw-Zeichnungen mit Rauten oder geschlossenen Polygonen lassen sich weiterhin verlustfrei öffnen, anzeigen und speichern.

## Text
- Wähle **Text** (T) und tippe auf das Papier — ein Eingabefeld erscheint. `Enter` beginnt eine neue Zeile.
- Ein Klick neben das Feld, `Esc` oder `Ctrl+Enter` beendet die Eingabe. Leerer Text verschwindet.
- Tippe auf vorhandenen Text, um ihn zu korrigieren (oder doppelklicke mit **Auswählen**).
- Ein Feld, das du ohne Änderungen schließt, ändert nichts an der Zeichnung — Text aus Excalidraw bleibt genau so, wie er war.
- Auf dem Telefon passt sich die Ansicht so an, dass der Text über der Tastatur bleibt.

## Lasso-Auswahl
Wähle **Auswählen** (V) und umkreise mit Eingabestift, Finger oder Maus, was du auswählen willst — ausgewählt wird alles, was mindestens zur Hälfte innerhalb liegt. Klicke noch einmal auf **Auswählen**, wenn es schon gewählt ist (auch hier zeigt ein kleiner Pfeil in der Ecke die Liste), um die Art zu wählen: **Lasso** oder **Rechteckauswahl** (du ziehst ein Rechteck auf, statt zu umkreisen). Brulion merkt sich die Wahl auf diesem Gerät. Ein Tippen wählt ein einzelnes Element aus, ein Tippen auf eine leere Stelle hebt die Auswahl auf, und `Shift` erweitert die Auswahl (mit der Maus).
- **Zieh** innerhalb des Auswahlrahmens, um die Auswahl zu verschieben. Pfeile, die an den verschobenen Formen hängen, folgen ihnen.
- Über der Auswahl, oder darunter, wenn dort kein Platz ist, erscheint eine Leiste: **Gruppieren** (`Ctrl+G`), **Gruppierung aufheben** (`Ctrl+Shift+G`), **Ganz nach vorn**, **Eine Ebene nach vorn**, **Eine Ebene nach hinten**, **Ganz nach hinten**, **Duplizieren** (`Ctrl+D`) und **Löschen** (`Delete`). Eine Gruppe wird als Ganzes ausgewählt und verschoben.
- Tasten: Die Pfeiltasten verschieben die Auswahl (mit `Shift` zehnmal so weit), `Esc` hebt sie auf.
- Gruppen aus Excalidraw werden als Ganzes ausgewählt. In Excalidraw gesperrte Elemente — und Text in gesperrten Formen — lassen sich nicht auswählen, radieren oder ändern.
- Ist **Mit dem Finger zeichnen** ausgeschaltet, verschiebt ein Finger nur das Papier — eine Hand, die auf der Auswahl ruht, verschiebt sie nicht.

## Größe ändern und drehen
Eine Auswahl hat Griffe an ihrem Rahmen — zieh sie mit dem Eingabestift, der Maus oder einem Finger (bei eingeschaltetem **Mit dem Finger zeichnen**):
- **Quadrate in den Ecken und in der Mitte der Seiten** ändern die Größe, die gegenüberliegende Ecke oder Seite bleibt an ihrem Platz. `Shift` behält die Proportionen bei. Die Linienstärke ändert sich nicht.
- **Der Kreis über dem Rahmen** (unter dem Rahmen, wenn darüber kein Platz ist) dreht die Auswahl; mit `Shift` in 15°-Schritten. Der Rahmen eines einzelnen Elements dreht sich mit.
- Bilder und Text behalten ihre Proportionen (ein Bild verliert sie mit `Shift`), und größerer Text hat einfach größere Buchstaben. Mehrere ausgewählte Elemente werden gemeinsam von den Ecken des Rahmens aus skaliert, immer mit gleichbleibenden Proportionen.
- Text in einer Form wird neu umbrochen, und die Form wird nicht kleiner, als nötig ist, um ihn aufzunehmen. Pfeile, die an der Form hängen, folgen ihr.
- `Esc` während des Ziehens bricht die Änderung ab.

## Stil der Auswahl
Der Stilbereich links auf dem Zeichenbrett ändert auch, was ausgewählt ist: **Kontur** und **Füllung** (die Farbe), **Stärke**, die Linienart (durchgezogen, gestrichelt, gepunktet) und **Deckkraft**. Ist er nicht zu sehen, blendet ihn die Schaltfläche mit den Schiebereglern in der Werkzeugleiste ein. Jede Wahl ist ein Rückgängig-Schritt.

## Heller und dunkler Hintergrund
Die Schaltfläche **Zeichnungshintergrund** (Sonne mit Mond, Sonne oder Mond in der Werkzeugleiste) bietet drei Möglichkeiten:
- **Wie die App** (Standard) — die Zeichnung ist im hellen Design von Brulion hell und im dunklen dunkel, und sie wechselt sofort, wenn du das Design umschaltest (auch abends, wenn das Design dem System folgt);
- **Hell** — immer ein weißes Blatt (oder eines in der gewählten Hintergrundfarbe);
- **Dunkel** — immer ein dunkles Blatt, auch im hellen Design.

Die Wahl wird in der Zeichnungsdatei gespeichert, daher zeigt jedes Gerät die Zeichnung gleich an. Sie gilt im Zeichnungseditor, in der Vorschau in einer Notiz und in der Ansicht des Bildes allein.

Auf einem dunklen Blatt werden die Farben genauso angepasst wie im dunklen Modus von Excalidraw: Tinte wird hellgrau, Blau, Rot und Violett werden heller, die Papierlinien dunkler. Der Textmarker behält seine Farbe, nur etwas kräftiger, damit er auf dem dunklen Hintergrund sichtbar ist und die Schrift darunter lesbar bleibt. Die Farben in der Datei ändern sich nicht: Schaltest du zurück auf den hellen Hintergrund, siehst du genau das, was du gezeichnet hast.

In anderen Apps:
- eine Zeichnung mit dem Hintergrund **Dunkel** ist überall dunkel;
- eine Zeichnung mit dem Hintergrund **Wie die App** ist in Obsidian mit einem dunklen Design dunkel (auf einem Computer sogar dann, wenn das System hell ist), ebenso in Webbrowsern und meist auch auf GitHub, wenn sie ein dunkles Design verwenden — die Datei enthält eine Beschreibung der dunklen Farben für Browser (`prefers-color-scheme`). Eine App, die das nicht versteht, zeigt eine helle Zeichnung;
- **excalidraw.com** zeigt die Zeichnung in seinem eigenen Design, unabhängig von dieser Wahl.

## Notizen auf Folien und PDFs
Eine Zeichnung kann über einem Bild, einer als Bild exportierten Folie oder einer PDF-Seite liegen — dann schreibst du direkt auf die Vorlesungsfolien. Ein solches Bild unter einer Zeichnung ist die **Unterlage**.

**Aus einer Notiz einfügen.** Gib in einem Block `/Zeichnung auf einem Bild oder PDF…` ein (oder kürzer `/folie`, `/pdf`, `/vorlesung`) oder wähle im Blockmenü **Zeichnung auf einem Bild oder PDF einfügen…** und such dir eine Datei aus:
- ein **Bild** (ein Foto einer Tafel, eine als PNG oder JPEG gespeicherte Folie) — es entsteht eine Zeichnung „Folie (Zeichnung).svg“, die sich sofort zum Zeichnen öffnet; sie beginnt mit einem **hellen** Hintergrund, weil das Foto seine eigenen Farben hat;
- ein **PDF** — es öffnet sich ein Fenster mit den Seiten der Datei als Miniaturen. Tippe auf die gewünschten Seiten (ein zweites Tippen hebt die Auswahl wieder auf), wähle **Alle** oder **Keine**, oder gib sie im Feld **Seiten** ein, z. B. `1-3, 7` (Miniaturen und Feld ändern sich gemeinsam). Mit der Tastatur: `Tab` springt zu den Miniaturen, die Pfeiltasten wechseln zwischen ihnen, `Space` wählt eine Seite aus. **Zeichnungen einfügen (N)** erstellt eine Zeichnung pro Seite — „Vorlesung 3 S. 4.svg“ —, die erste an der Cursorposition, die anderen der Reihe nach in eigenen Blöcken darunter. Du kannst höchstens 60 Seiten auf einmal einfügen. Das Vorbereiten der Seiten dauert einen Moment (ein Fortschrittsbalken, „Seite 3 von 12…“); **Abbrechen** stoppt es. Eine einzelne Zeichnung öffnet sich sofort; mehrere bleiben in der Notiz. Ein einziges `Ctrl+Z` macht das ganze Einfügen rückgängig (die Zeichnungsdateien bleiben in den Anhängen, wie bei `/Drawing`).

**Auf dieser Seite zeichnen** im PDF-Betrachter (siehe [[Dokument und Gliederung#PDFs|PDFs]]) erstellt eine Zeichnung auf der Seite, die du gerade liest — „Vorlesung 3 S. 4.svg“ —, und öffnet sie sofort. Die Zeichnung kommt in die Notiz, aus der das PDF geöffnet wurde, als eigener Block direkt unter dem Block mit dem PDF (auch wenn sich das PDF inzwischen in der Notiz verschoben hat); bei einem PDF, das ohne Notiz aus dem Ordnerbaum oder dem Schnellwechsler geöffnet wurde, kommt die Zeichnung ins heutige Journal (Brulion sagt dir das). **Zurück** im Zeichnungseditor führt zum Betrachter auf derselben Seite, ein weiteres **Zurück** zur Notiz, in der die Zeichnung schon unter dem PDF steht. Hat diese Notiz bereits eine Zeichnung auf dieser Seite, bietet die Schaltfläche zuerst an, sie zu öffnen (**Zeichnung „…“ öffnen**) oder eine **Neue Zeichnung auf dieser Seite** zu erstellen — so entsteht nicht versehentlich eine zweite Datei.

Eine Datei von außerhalb des Notizbuchs kopiert Brulion in den Anhangsordner, wie Bilder. Eine Datei, die schon im Notizbuch liegt (z. B. ein PDF, das in den Ordner der Vorlesung synchronisiert wurde), bleibt, wo sie ist — auch auf Android, wenn du sie im Telefonspeicher, auf einer Speicherkarte oder unter Downloads auswählst —, und dieselbe Datei wird beim zweiten Auswählen nicht noch einmal kopiert. Entsteht aus der gewählten Datei keine Zeichnung (du brichst die Seitenauswahl ab, das PDF ist passwortgeschützt oder beschädigt, das Bild lässt sich nicht anzeigen), wird die kopierte Datei wieder aus den Anhängen entfernt.

**Unterlage im Zeichnungseditor.** Öffne die Schaltfläche **Unterlage** in der Werkzeugleiste, um ein Bild oder einen PDF-Anhang aus dem Notizbuch zu wählen, die PDF-Seitenzahl festzulegen, die Deckkraft einzustellen, die Sichtbarkeit umzuschalten oder die Unterlage zu entfernen.

Die Unterlage bleibt hinter deinen Strichen und ist gesperrt: Der Radierer radiert sie nicht weg, die Auswahl erfasst sie nicht, und **In den Hintergrund** legt Elemente darüber.

**Wo PDF funktioniert.** PDF-Seiten als Unterlage funktionieren in der Desktop- und Android-App. Die Browserversion rendert keine PDF-Seiten inline (ein PDF öffnet sich dort in einem neuen Tab) — dort kann eine Unterlage ein Bild sein, während Zeichnungen von anderen Geräten ihre gespeicherte Szene behalten und sich normal bearbeiten lassen.

## Elemente duplizieren und Excalidraw-Dateien
Verwende **Duplizieren** (`Ctrl+D` oder die Schaltfläche in der Auswahlleiste), um ausgewählte Elemente innerhalb der Zeichnung zu kopieren. Zum Austausch mit **excalidraw.com** oder dem Excalidraw-Plugin für Obsidian öffne oder importiere `.svg`-Dateien (mit eingebetteter Szene), `.excalidraw`- oder `.excalidraw.md`-Dateien direkt im Notizbuch — siehe unten [[#Zeichnungen und andere Apps|Zeichnungen und andere Apps]].

## Stift, Finger und Maus
- Der **Eingabestift** zeichnet. **Finger** zeichnen dann nicht, sie verschieben nur das Papier (ein Finger) und zoomen (zwei Finger) — du kannst also deine Hand auf dem Bildschirm ablegen. Solange der Eingabestift den Bildschirm berührt, ändert deine Hand nichts: Sie verschiebt das Papier nicht und unterbricht die Linie nicht.
- Auf einem Telefon ohne Eingabestift **zeichnet der Finger**, und du verschiebst und zoomst das Papier mit zwei Fingern. Sobald Brulion zum ersten Mal einen Eingabestift erkennt, schaltet es auf Zeichnen mit dem Eingabestift um. Selbst einstellen kannst du das mit dem Schalter **Mit dem Finger zeichnen**.
- In der Browserversion funktioniert der Eingabestift genauso — mit Druckstärke und dem anderen Ende als Radierer —, sofern der Browser den Stiftdruck an die Seite weitergibt (unter anderem Chrome und Edge tun das).
- Mit der **Maus** zeichnest du bei gedrückter linker Taste. Das Papier verschiebst du mit der mittleren oder rechten Taste, mit dem Mausrad oder bei gedrückter Leertaste, und du zoomst mit `Ctrl` und dem Mausrad oder mit einer Touchpad-Geste.

## Speichern und Synchronisierung
**Zeichnung speichern** speichert die Zeichnung, und eine Notiz mit ihrem SVG-Bild zeigt das neue Aussehen. Schließt du eine nicht gespeicherte Zeichnung oder beendest du Brulion am Computer, bevor sie gespeichert ist, fragt Brulion, bevor es deine Änderungen verwirft.

Die Ansicht **Canvas** hat ein kleines Zeichenbrett für eine schnelle Zeichnung: **Skizze / Zeichnen**. **Im Notizbuch speichern** macht daraus eine Zeichnungsdatei, die so aussieht, wie du sie gezeichnet hast, und sich auf dem Zeichenbrett öffnet. Eine nicht gespeicherte Skizze ist wieder da, wenn du in diese Ansicht zurückkehrst, bis du Brulion beendest; am Computer fragt Brulion vorher.

Neben dem Dateinamen wählst du das Format: **SVG-Bild** oder **Excalidraw-Notiz** (`.excalidraw.md`), die das Excalidraw-Plugin für Obsidian öffnet. Ein SVG kommt immer in den Ordner `assets`, eine Excalidraw-Notiz in den Ordner, den du eingibst; ohne Ordner kommt auch sie in `assets`. Gibst du nur einen Ordner ein (`Skizzen/`), bekommt die Zeichnung darin einen Namen aus Datum und Uhrzeit. Eine aus einer Excalidraw-Datei geöffnete Zeichnung wird in dieser Datei gespeichert.

**In aktuelle Notiz einbetten** ist für ein SVG angehakt. Für eine Excalidraw-Notiz hakst du es selbst an, denn in Brulion zeigt die Notiz eine solche Zeichnung als Karte mit Text, nicht als Bild.

Ändert sich dieselbe Zeichnung auf einem anderen Gerät (Syncthing, Nextcloud) oder in einer anderen App, während du sie geöffnet hast, ersetzt Brulion die geänderte Datei nicht. Es sagt dir das beim Speichern, und deine Zeichnung bleibt geöffnet: Gib ihr einen anderen Namen und speichere noch einmal. Dann hast du beide Zeichnungen. Auch eine andere Zeichnung ersetzt es nicht, wenn du ihren Namen eintippst.

Ändert sich eine Zeichnung auf zwei Geräten, bevor sie sich synchronisiert haben, **führt Nextcloud sie selbst zusammen**: Was auf beiden hinzugekommen ist, bleibt, und was radiert wurde, verschwindet. Eine Zeichnung wird nie zeilenweise zusammengesetzt, daher kann sie auf diese Weise nicht kaputtgehen.

Hinterlässt **Syncthing** eine Konfliktkopie einer Zeichnung (`Zeichnung.sync-conflict-….svg`) — oder konnte Nextcloud eine Zeichnung nicht selbst zusammenführen, zum Beispiel eine mit einem Rahmen aus excalidraw.com —, siehst du unter **Synchronisierungszentrale → Konflikte** beide Versionen und das zusammengeführte Ergebnis, jeweils mit der Anzahl der Elemente. **Zeichnungen zusammenführen** vereint die Linien und Formen beider Versionen: Deine Version bleibt, wie sie war, und was nur in der Kopie ist, kommt hinzu. Linien, die nur auf einem Gerät radiert wurden, kommen zurück — radiere sie noch einmal. Die vorherige Version der Zeichnung bleibt im Versionsverlauf (auch eine sehr große, mit eingefügten Fotos), und die Kopie kommt in den Papierkorb, daher lässt sich alles rückgängig machen. Eine Zeichnung, die Brulion nicht zusammenführt (mit einem Rahmen oder einer eingebetteten Seite), behältst du in einer ihrer Versionen: **Meine behalten** oder **Kopie behalten**.

Eine Zeichnungsdatei, die sich nicht lesen lässt — beschädigt, durch eine unterbrochene Synchronisierung abgeschnitten, größer als 16 MB oder ein SVG-Bild ohne Zeichnung darin — ersetzt Brulion nie. Es nennt sie und den Grund, und was du dann zeichnest, wird als neue Zeichnung gespeichert. Auch der Import einer Excalidraw-Datei ersetzt nichts: Ist der Name vergeben, bekommt die neue Zeichnung eine Nummer, z. B. „plan 2.svg“.

## Zeichnungen und andere Apps
Eine Zeichnungsdatei ist ein SVG-Bild, in dem eine Excalidraw-Szene steckt:
- **Obsidian**, **Logseq**, Webbrowser und Dateimanager zeigen sie als gewöhnliches Bild;
- **excalidraw.com** öffnet sie zum Bearbeiten (zieh die Datei auf die Seite) — Formen, Pfeile und Text aus Brulion sind dort gewöhnliche Excalidraw-Elemente;
- eine Zeichnung aus Excalidraw, die als SVG mit der Option **Embed scene** exportiert wurde, kann Brulion ebenfalls öffnen, und du kannst sie weiterbearbeiten: Handschrift, Formen, Pfeile, Text und eingefügte Bilder. Brulion zeichnet sie glatt — der „handgezeichnete“ Look von Excalidraw bleibt in der Datei erhalten, aber in Brulion sind die Striche gerade — und zeigt Text in seiner eigenen Schrift, daher kann er etwas über sein Feld hinausragen. Gewinkelte Pfeile (Elbow Arrows) führt Brulion nicht neu, es verschiebt sie nur;
- *Canvas*-Zeichnungen aus **Trilium** speichert der Import als ebensolche SVG-Dateien: das von Trilium gezeichnete Bild mit der Excalidraw-Szene darin und den in die Zeichnung eingefügten Bildern — du öffnest sie im Zeichnungseditor wie jede andere Zeichnung (siehe [[Import und Export|Import und Export]]);
- das Zeichenbrett zeigt die Bilder in einer Zeichnung; eines, das nicht angezeigt werden kann, hat dort einen Rahmen, der das sagt, und bleibt in der Datei;
- **Rahmen** und **eingebettete Webseiten** sind nicht auf dem Zeichenbrett von Brulion, bleiben aber in der Datei, wenn du die Zeichnung speicherst (ändern kannst du sie in excalidraw.com). Im dunklen Design wird auch eine solche Zeichnung dunkel, wie im dunklen Modus von Excalidraw, und eingefügte Fotos und Emoji behalten ihre Farben.

**`.excalidraw`**-Dateien (excalidraw.com: „Save to disk“, die Excalidraw-Plugins für Logseq und Obsidian im Kompatibilitätsmodus) öffnet und bearbeitet Brulion ebenfalls — es speichert sie weiterhin als `.excalidraw` und ändert darin nur, was du geändert hast.

## Zeichnungen aus Obsidian (Excalidraw)
Zeichnungen des **Excalidraw-Plugins für Obsidian** sind `*.excalidraw.md`-Dateien (zum Beispiel `Drawing 2026-10-28 14.32.05.excalidraw.md`) — Notizen, deren Kopf (Frontmatter) den Schlüssel `excalidraw-plugin` hat. Brulion erkennt sie an diesem Schlüssel, auch wenn der Name nicht auf `.excalidraw.md` endet.
- **In einer Notiz** erscheint `![[Drawing.excalidraw.md]]` als Karte mit dem Text dieser Datei, nicht als Bild. Ein Klick auf den Titel der Karte öffnet den Zeichnungseditor. Obsidian und Brulions Exporte zeigen dort das Bild.
- **Aus der Seitenliste, über einen Link oder die Suche** öffnet sich eine solche Datei auf dem Zeichenbrett. Die Notizen „hinter“ der Zeichnung sind dort nicht zu sehen: Du bearbeitest sie in Obsidian.
- **Bearbeiten:** Handschrift, Formen, Pfeile, Text und Auswahl funktionieren genau wie in Brulions Zeichnungen.
- **Speichern im selben Format:** Brulion ändert nur, was du im Block `## Drawing` mit der Szene geändert hast (komprimiert — `compressed-json` — bleibt komprimiert, `json` bleibt JSON), und die Einträge unter „Text Elements“ für Texte, die du geändert oder gelöscht hast (Text, der nur verschoben, umgefärbt oder zusammen mit seiner Form verschoben wurde, behält seine Links). Das Frontmatter, die Notizen hinter der Zeichnung, Element-Links („Element Links“), eingebettete Dateien („Embedded Files“) und `%%`-Markierungen bleiben Byte für Byte erhalten. Obsidian öffnet die Zeichnung weiterhin, und was du in Brulion radiert hast, verschwindet auch in Obsidian, selbst wenn die Zeichnung dort geöffnet ist.
- **In Obsidian eingefügte Bilder** (der Abschnitt „Embedded Files“, z. B. `Pasted Image ….png`) bleiben in ihren eigenen Dateien; die Zeichnung enthält nur Links darauf, wie in Obsidian. Das Zeichenbrett zeigt sie. Ein Bild, das nicht im Notizbuch liegt, eine LaTeX-Formel und eine Adresse haben dort einen Rahmen, der das sagt, und bleiben in der Zeichnung, wenn du sie speicherst. Speicherst du die Zeichnung als SVG oder als `.excalidraw`-Datei, sucht Brulion die Bilder so, wie Obsidian Links in dieser Zeichnung auflöst, und legt sie in die neue Datei. LaTeX-Formeln und Adressen aus diesem Abschnitt sowie ein Bild, das nicht im Notizbuch liegt, sind dort graue Rechtecke.
- **Export:** Beim Export nach HTML (Website und Dokument) und für Pandoc ist eine solche Zeichnung ein Bild — eingefügt in eine Notiz, verlinkt mit `![[Drawing.excalidraw]]` und auf ihrer eigenen Seite —, nicht der Text des Plugins. Brulion nimmt den Export des Plugins, der daneben liegt (`Drawing.excalidraw.svg` oder `.png`), und wenn es keinen gibt, erstellt es selbst ein SVG-Bild aus der Zeichnung (mit den eingefügten Bildern).
- **Einschränkungen:** Ein Link in einem Text, den du in Brulion geändert hast, wird zu reinem Text. **Rahmen** und **eingebettete Seiten** bleiben in der Datei, ändern kannst du sie aber nur in Obsidian; als Vorschau einer solchen Zeichnung dient der Export des Plugins daneben (`Drawing.excalidraw.svg` oder `.png`), und wenn es keinen gibt, die Zeichnung mit gestrichelten Rahmen anstelle dieser Elemente. Eine Zeichnung in einem sehr alten Format des Plugins (ohne Codeblock) lässt sich nicht an ihrem Ort speichern: Öffne sie einmal in Obsidian oder speichere sie unter einem anderen Namen (die Kopie behält die Notizen und die Links zu den Bildern).
- **Synchronisierung:** Ändert sich eine solche Zeichnung gleichzeitig auf zwei Geräten, führt Nextcloud sie Element für Element zusammen, wie Brulions Zeichnungen, und setzt sie nie zeilenweise zusammen. Die Notizen hinter der Zeichnung und das Frontmatter stammen aus der Version, in der sie geändert wurden; wurden sie auf beiden Geräten geändert, behält Nextcloud beide Versionen (eine Konfliktkopie).
- **Eine Konfliktkopie mit anderen Notizen:** Hat eine Kopie einer solchen Zeichnung (von Syncthing oder Nextcloud) andere Notizen als deine Zeichnung — Frontmatter, Notizen dahinter, Links, eingebettete Dateien —, nennt die Synchronisierungszentrale sie nie „gleich“ oder „älter“. **Zeichnungen zusammenführen** vereint die Elemente beider Versionen in deiner Zeichnung (mit deinen Notizen), und die Kopie bleibt, wo sie ist. Die Zentrale zeigt dann „Nur die Notizen rund um die Zeichnung unterscheiden sich“ und einen Vergleich der Notizen beider Versionen: Übernimm in Obsidian, was du brauchst, und wähle erst dann **Kopie entfernen**. Ist die Zeichnung in Brulion geöffnet, wird die Version vom anderen Gerät Strich für Strich mit deiner zusammengeführt.
- Eine neue Zeichnung ist ein SVG, außer du wählst beim Speichern **Excalidraw-Notiz**.

Siehe auch [[Dateiformat|Dateiformat]] und [[Links und Rückverweise|Links und Rückverweise]].
