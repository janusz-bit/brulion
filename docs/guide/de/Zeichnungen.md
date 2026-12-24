---
tags: [dokumentation]
aliases: [Zeichnung, Zeichnen, Handschriftliche Notizen, Skizzen, Formen, Notizen auf Folien, Unterlage, Drawings]
brulion: document
---
# Zeichnungen

In einer Notiz kannst du zeichnen und von Hand schreiben — mit einem Eingabestift auf dem Tablet, mit dem Finger auf dem Telefon oder mit der Maus am Computer — und auch Diagramme zeichnen: Rechtecke, Ellipsen, Rauten, Linien, Pfeile, Dreiecke, Sterne, Sprechblasen, Wolken und andere Formen, dazu Text. Eine Zeichnung ist ein ganz normales Bild im Notizbuch, du siehst sie also auch in Obsidian, im Webbrowser und im Dateimanager, und Syncthing synchronisiert sie wie jede andere Datei.

## Neue Zeichnung
Gib in einem Block `/Zeichnung` ein (oder `/skizze`, `/zeichnen`) und drück Enter. Auf dem Telefon gibt es außerdem die Schaltfläche **Zeichnung** in der Leiste über der Tastatur und im Blockmenü (Rechtsklick oder langes Drücken auf den Aufzählungspunkt) den Eintrag **Zeichnung einfügen**. Brulion speichert eine leere Zeichnung `Zeichnung 2026-10-27 14.32.svg` im Anhangsordner, fügt sie als `![[Zeichnung 2026-10-27 14.32.svg]]` in die Notiz ein und öffnet sie sofort zum Zeichnen.

Eine Zeichnung in einer Notiz hat in ihrer Ecke ein Stiftsymbol. Klicke oder tippe darauf, um weiterzuzeichnen. In der Ansicht des Bildes allein (ein Link auf die Datei) gibt es die Schaltfläche **Zeichnung bearbeiten**.

## Werkzeuge
- **Stift** (Taste P) — die Linie wird dicker, je fester du den Eingabestift aufdrückst. Mit der Maus und dem Finger wird die Linie dünner, je schneller du ziehst, wie bei echter Tinte.
- **Textmarker** (H) — eine breite, halbtransparente Linie, z. B. um Stellen in Vorlesungsnotizen zu markieren.
- **Radierer** (E) — entfernt jede Linie, Form oder jeden Text, den er berührt (eine Form samt dem Text darin). Das andere Ende des Eingabestifts (der Radierer am Stift) oder eine gedrückte Stifttaste radiert immer, ohne dass du das Werkzeug wechselst.
- **Auswählen** (V, ein Symbol mit Lasso oder gestricheltem Quadrat) — mit einem Lasso oder einem Rechteck, siehe unten [[#Lasso-Auswahl|Lasso-Auswahl]].
- **Formen** — Rechteck (R), Ellipse (O), Raute (D), Linie (L), Pfeil (A) und elf weitere in der Liste, siehe unten [[#Formen und Pfeile|Formen und Pfeile]].
- **Text** (T) — siehe unten [[#Text|Text]].
- **Farben und Stärken** — sechs Stiftfarben (Tinte, Blau, Rot, Grün, Orange, Violett), fünf Textmarkerfarben und jeweils drei Stärken; für Text vier Größen: klein, mittel, groß und sehr groß. Auf dem Telefon findest du sie unter dem Kreis mit der aktuellen Farbe. Brulion merkt sich die letzte Wahl auf diesem Gerät.
- **Papier** — blanko, liniert oder kariert (auf dem Telefon im Menü **Mehr**).
- **Zeichnungshintergrund** — hell oder dunkel, siehe unten [[#Heller und dunkler Hintergrund|Heller und dunkler Hintergrund]] (auf dem Telefon im Menü **Mehr**).
- **Rückgängig** und **Wiederholen** (`Ctrl+Z`, `Ctrl+Shift+Z`) — für Linien, Formen, Text, Radieren, jede Änderung einer Auswahl (Verschieben, Größe, Drehung, Spiegeln, Farbe, Stil, Kopie, Gruppieren, Löschen) und Änderungen an Papier und Hintergrund.
- **Ganze Zeichnung anzeigen** (`Ctrl+0`) und **Fertig** — zurück zur Notiz.

Auf dem Telefon liegt die Werkzeugleiste unten am Bildschirm. Hältst du das Telefon hochkant, hat die Leiste zwei Zeilen: oben die Werkzeuge und den Farbkreis, darunter **Rückgängig**, **Wiederholen**, **Mehr** und **Fertig** — so sind alle Schaltflächen auf dem Bildschirm.

## Formen und Pfeile
Die Formen-Schaltfläche in der Werkzeugleiste zeigt die zuletzt verwendete Form (der kleine Pfeil in ihrer Ecke zeigt, dass dahinter eine Liste liegt); klickst du sie noch einmal an, während die Form ausgewählt ist, klappt die Liste auf: **Rechteck** (R), **Ellipse** (O), **Raute** (D), **Linie** (L), **Pfeil** (A) und darunter **Dreieck**, **Rechtwinkliges Dreieck**, **Parallelogramm**, **Trapez**, **Fünfeck**, **Sechseck**, **Stern**, **Blockpfeil**, **Sprechblase**, **Herz** und **Wolke**.
- Zieh über das Papier — die Form wächst mit der Bewegung von Eingabestift, Finger oder Maus. Mit gedrückter `Shift`-Taste wird ein Rechteck zum Quadrat, eine Ellipse zum Kreis, und eine Linie oder ein Pfeil dreht sich in 15°-Schritten; die übrigen Formen werden dann in einem Quadrat gezeichnet.
- Eine Form hat die Farbe des Stifts und die doppelte Stärke (fein, mittel, dick). Rechtecke haben abgerundete Ecken, wie in Excalidraw.
- Das Werkzeug bleibt ausgewählt, du kannst also mehrere Formen nacheinander zeichnen. Den Stift wählst du mit der Taste P.
- Die Formen aus dem unteren Teil der Liste sind in der Datei gewöhnliche geschlossene Excalidraw-Linien, daher zeigen excalidraw.com und Obsidian sie ebenfalls an und lassen dich sie bearbeiten. Sie können Text enthalten, genau wie ein Rechteck (siehe [[#Text|Text]]): excalidraw.com kennt Text nur in einem Rechteck, einer Ellipse, einer Raute und an Pfeilen, deshalb speichert Brulion den Text in einem Dreieck oder Stern als Text, der mit der Form gruppiert ist — in excalidraw.com erscheint er an derselben Stelle und bewegt sich mit der Form.

## Text
- Wähle **Text** (T) und tippe auf das Papier — ein Eingabefeld erscheint. `Enter` beginnt eine neue Zeile.
- Ein Klick neben das Feld, `Esc`, `Ctrl+Enter` oder die Schaltfläche ✓ (auf einem Touchscreen) beendet die Eingabe. Leerer Text verschwindet.
- Tippe auf vorhandenen Text, um ihn zu korrigieren. Tippe in die Mitte eines Rechtecks, einer Ellipse oder einer Raute, um eine Beschriftung hineinzuschreiben: zentriert und umbrochen wie in Excalidraw — in einer Ellipse und einer Raute schmaler, damit sie hineinpasst. Genauso in einem Dreieck, einem Stern, einer Sprechblase und den übrigen Formen der Liste: Der Text steht dort, wo die Form am breitesten ist (in einem Dreieck weiter unten, in einer Sprechblase in ihrer „Blase“). Passt der Text nicht hinein, wächst die Form. Die Beschriftung wird zusammen mit der Form verschoben, gedreht und gelöscht.
- Ein Feld, das du ohne Änderungen schließt, ändert nichts an der Zeichnung — Text aus Excalidraw bleibt genau so, wie er war.
- Mit dem Werkzeug **Auswählen** erreichst du dasselbe mit einem Doppelklick (oder zweimal Tippen).
- Auf dem Telefon verschiebt sich das Papier so, dass der Text, den du schreibst, über der Tastatur liegt.

## Lasso-Auswahl
Wähle **Auswählen** (V) und umkreise mit Eingabestift, Finger oder Maus, was du auswählen willst — ausgewählt wird alles, was mindestens zur Hälfte innerhalb liegt. Klicke noch einmal auf **Auswählen**, wenn es schon gewählt ist (auch hier zeigt ein kleiner Pfeil in der Ecke die Liste), um die Art zu wählen: **Lasso** oder **Rechteckauswahl** (du ziehst ein Rechteck auf, statt zu umkreisen). Brulion merkt sich die Wahl auf diesem Gerät. Ein Tippen wählt ein einzelnes Element aus, ein Tippen auf eine leere Stelle hebt die Auswahl auf, und `Shift` erweitert die Auswahl (mit der Maus).
- **Zieh** innerhalb des Auswahlrahmens, um die Auswahl zu verschieben. Pfeile, die an den verschobenen Formen hängen, folgen ihnen.
- Über der Auswahl erscheint eine Leiste: **Farben** (Farbe ändern), **Stil** (siehe unten [[#Stil der Auswahl|Stil der Auswahl]]), **Duplizieren** (`Ctrl+D`), **In den Vordergrund** (`Ctrl+Shift+]`), **In den Hintergrund** (`Ctrl+Shift+[`), **Mehr** und **Löschen** (`Delete`). Auf dem Telefon liegen **In den Vordergrund** und **In den Hintergrund** unter **Mehr**.
- **Mehr** enthält außerdem **Kopieren** (`Ctrl+C`), **Ausschneiden** (`Ctrl+X`), **Um 90° drehen**, **Horizontal spiegeln** (`Shift+H`), **Vertikal spiegeln** (`Shift+V`), **Gruppieren** (`Ctrl+G`) und **Gruppierung aufheben** (`Ctrl+Shift+G`). Text bleibt beim Spiegeln lesbar — nur seine Position ändert sich. Eine Gruppe wird als Ganzes ausgewählt und verschoben.
- Tasten: `Ctrl+A` wählt alles aus, die Pfeiltasten verschieben die Auswahl (mit `Shift` zehnmal so weit), `Ctrl+]` und `Ctrl+[` verschieben sie eine Ebene nach oben bzw. unten, `Ctrl+Shift+←`, `→`, `↑`, `↓` richten links, rechts, oben und unten aus, `Alt+H` und `Alt+V` verteilen gleichmäßig horizontal bzw. vertikal, `Esc` hebt die Auswahl auf.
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
Die Schaltfläche **Stil** in der Leiste über der Auswahl zeigt, was die ausgewählten Elemente haben:
- **Füllung** und **Füllmuster** (voll, schraffiert, kreuzschraffiert) — Formen;
- **Linienstärke** (fein, mittel, dick) — alles, was mit einer Linie gezeichnet ist;
- **Linienart** (durchgezogen, gestrichelt, gepunktet) — Formen, Linien und Pfeile;
- **Ecken** (spitz, abgerundet) — Rechtecke, Rauten und bei Linien und Pfeilen ein sanfter Bogen statt scharfer Knicke;
- **Linienanfang** und **Linienende** (ohne, Pfeilspitze, Dreieck, Kreis, Strich, Raute) — Linien und Pfeile;
- **Textgröße**;
- **Ausrichten** — wenn mindestens zwei Dinge ausgewählt sind: linksbündig, horizontal zentrieren, rechtsbündig, oben ausrichten, vertikal zentrieren, unten ausrichten; bei drei oder mehr auch **Horizontal verteilen** und **Vertikal verteilen** (die äußersten bleiben an ihrem Platz, die anderen bekommen gleiche Abstände). Eine Gruppe, eine Form mit Text und jedes andere Element bewegen sich als Ganzes, nach dem Rahmen, den sie einnehmen — ein gedrehtes Element nach seinem gedrehten Umriss. Pfeile, die an Formen hängen, folgen ihnen;
- **Deckkraft** (100, 75, 50, 25 %).

Jede Wahl ist ein Rückgängig-Schritt. Der Bereich bleibt offen, du kannst also mehrere Dinge nacheinander ändern.

## Heller und dunkler Hintergrund
Die Schaltfläche **Zeichnungshintergrund** (Sonne mit Mond, Sonne oder Mond in der Werkzeugleiste) bietet drei Möglichkeiten:
- **Wie die App** (Standard) — die Zeichnung ist im hellen Design von Brulion hell und im dunklen dunkel, und sie wechselt sofort, wenn du das Design umschaltest (auch abends, wenn das Design dem System folgt);
- **Hell** — immer ein weißes Blatt (oder eines in der gewählten Hintergrundfarbe);
- **Dunkel** — immer ein dunkles Blatt, auch im hellen Design.

Die Wahl wird in der Zeichnungsdatei gespeichert, daher zeigt jedes Gerät die Zeichnung gleich an. Sie gilt im Zeichnungseditor, in der Vorschau in einer Notiz und in der Ansicht des Bildes allein.

Auf einem dunklen Blatt werden die Farben genauso angepasst wie im dunklen Modus von Excalidraw: Tinte wird hellgrau, Blau, Rot und Violett werden heller, die Papierlinien dunkler. Der Textmarker behält seine Farbe, nur etwas kräftiger, damit er auf dem dunklen Hintergrund sichtbar ist und die Schrift darunter lesbar bleibt. Die Farben in der Datei ändern sich nicht: Schaltest du zurück auf den hellen Hintergrund, siehst du genau das, was du gezeichnet hast. Die Farbkreise in der Werkzeugleiste zeigen die Farben so, wie sie auf dem aktuellen Blatt aussehen.

**Eigene Hintergrundfarbe.** Im selben Menü kannst du mit **Hintergrundfarbe…** (auf dem Telefon unter **Mehr**) die Farbe des Blatts aus einem Raster wählen oder eine beliebige Farbe eingeben, z. B. `#fff9db`; Weiß bringt das gewöhnliche Blatt zurück. Die Vorschau zeigt Tinte auf dieser Farbe, und wäre die Tinte schlecht zu sehen, warnt dich das Fenster — schon gezeichnete Linien ändern ihre Farbe nicht, aber du kannst eine andere Stiftfarbe wählen. Linien und Karos des Papiers passen sich der Farbe des Blatts an. Auf einem dunklen Blatt (**Dunkel** oder **Wie die App** im dunklen Design) ändert sich die Hintergrundfarbe genauso wie die anderen Farben, z. B. wird Creme zu Dunkelbraun; um genau die gewählte Farbe zu sehen, stell **Hell** ein. Die Hintergrundfarbe wird in der Zeichnung gespeichert und lässt sich rückgängig machen; Excalidraw und Obsidian sehen sie ebenfalls.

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

**Unterlage im Zeichnungseditor.** Im Menü **Papier** (auf dem Telefon unter **Mehr**):
- **Unterlage aus einem Bild oder PDF…** — legt ein Bild oder eine PDF-Seite unter eine vorhandene Zeichnung (oder ändert die Unterlage, die schon da ist);
- **Andere PDF-Seite…** — eine andere Seite desselben PDFs (wenn die Unterlage eine PDF-Seite ist); liegt die Datei nicht mehr im Notizbuch (verschoben, gelöscht), sagt Brulion das — die Zeichnung enthält das Bild der Seite aber weiterhin und sieht unverändert aus;
- **Vorherige PDF-Seite** und **Nächste PDF-Seite** (`PgUp`, `PgDown`) — wechseln zur Zeichnung auf der benachbarten Seite desselben PDFs, ohne zur Notiz zurückzukehren. Brulion sucht sie in der Notiz, die die aktuelle Zeichnung enthält: Hat die Notiz schon eine Zeichnung auf dieser Seite, öffnet es sie; wenn nicht, erstellt es eine neue („Vorlesung 3 S. 5.svg“) und fügt sie in einem eigenen Block direkt nach der aktuellen Zeichnung (nächste Seite) oder direkt davor (vorherige Seite) in die Notiz ein, sodass die Zeichnungen in der Notiz der Reihe nach stehen. Die aktuelle Zeichnung wird zuerst gespeichert, und **Zurück** führt zur Notiz. Bei einer Zeichnung, die in keiner Notiz steht, kommt die neue ins heutige Journal;
- **Unterlage entfernen** — lässt nur die Schrift übrig.

Jede Änderung der Unterlage lässt sich rückgängig machen. Die Unterlage ist gesperrt: Der Radierer radiert sie nicht weg, das Lasso und `Ctrl+A` wählen sie nicht aus, und **In den Hintergrund** legt Elemente direkt über sie.

**Dunkler Hintergrund.** Auf einem dunklen Blatt wird auch die Unterlage dunkel — wie im Nachtmodus eines PDF-Readers: Eine weiße Seite wird dunkelgrau, schwarzer Text hell —, sodass helle Schrift gut zu sehen bleibt. Eine Zeichnung auf einer PDF-Seite beginnt mit dem Hintergrund **Wie die App** (sie wird zusammen mit Brulion dunkel), eine Zeichnung auf einem Bild mit **Hell**; beides kannst du mit der Schaltfläche **Zeichnungshintergrund** ändern. Eine Zeichnung mit dem Hintergrund **Dunkel** hat auch in Obsidian und im Webbrowser eine dunkle Unterlage.

**Wo PDF funktioniert.** PDF-Seiten fügst du — über die Seitenauswahl und mit der Schaltfläche **Auf dieser Seite zeichnen** im PDF-Betrachter — in der App für Android, Windows und Linux (Nix-Paket und AppImage) ein. Die Browserversion hat keine PDFs (die Browser-Variante von Qt kann sie nicht darstellen; dort öffnet sich ein PDF in einem neuen Tab) — dort kann eine Unterlage ein Bild sein, und Zeichnungen auf PDF-Seiten, die auf einem anderen Gerät erstellt wurden, sehen normal aus und lassen sich normal bearbeiten, weil das Bild der Seite in der Zeichnungsdatei steckt.

**In der Datei.** Das Bild der Unterlage steckt in der Zeichnung selbst (höchstens 2400 Pixel an der längeren Seite und 4 MB), daher sieht die Zeichnung auf jedem Gerät, in Obsidian, im Webbrowser und auf excalidraw.com gleich aus — dort ist die Unterlage ein gewöhnliches gesperrtes Bild ganz unten. Das Bild steht zweimal in der Datei (in der Szene und im Bild selbst), daher ist eine Zeichnung mit einer Folie meist zwischen 0,5 und 1,7 MB groß.

## Kopieren und einfügen (auch mit excalidraw.com)
Eine Auswahl kopierst du mit `Ctrl+C` (oder **Kopieren** unter **Mehr** über der Auswahl), schneidest sie mit `Ctrl+X` aus und fügst sie mit `Ctrl+V` oder **Einfügen** im Menü **Papier** ein (auf dem Telefon unter **Mehr**). Eingefügte Elemente erscheinen unter dem Mauszeiger (oder in der Mitte der Ansicht), bereits ausgewählt — du kannst sie verschieben; ein einziges `Ctrl+Z` macht das ganze Einfügen rückgängig.

Brulion kopiert im selben Format wie Excalidraw, deshalb klappt es in beide Richtungen: In Brulion kopierte Elemente lassen sich in **excalidraw.com** (und in eine andere Brulion-Zeichnung) einfügen, und in excalidraw.com kopierte Elemente in Brulion. Du kannst auch den ganzen Inhalt einer `.excalidraw`-Datei einfügen, den du als Text kopiert hast. Rahmen und eingebettete Webseiten aus Excalidraw zeichnet Brulion nicht — beim Einfügen lässt es sie aus und sagt dir, wie viele es waren. Reiner Text aus der Zwischenablage wird als neuer Text in die Zeichnung eingefügt.

## Stift, Finger und Maus
- Der **Eingabestift** zeichnet. **Finger** zeichnen dann nicht, sie verschieben nur das Papier (ein Finger) und zoomen (zwei Finger) — du kannst also deine Hand auf dem Bildschirm ablegen. Solange der Eingabestift den Bildschirm berührt, ändert deine Hand nichts: Sie verschiebt das Papier nicht und unterbricht die Linie nicht.
- Auf einem Telefon ohne Eingabestift **zeichnet der Finger**, und du verschiebst und zoomst das Papier mit zwei Fingern. Sobald Brulion zum ersten Mal einen Eingabestift erkennt, schaltet es auf Zeichnen mit dem Eingabestift um. Selbst einstellen kannst du das mit dem Schalter **Mit dem Finger zeichnen**.
- In der Browserversion funktioniert der Eingabestift genauso — mit Druckstärke und dem anderen Ende als Radierer —, sofern der Browser den Stiftdruck an die Seite weitergibt (unter anderem Chrome und Edge tun das).
- Mit der **Maus** zeichnest du bei gedrückter linker Taste. Das Papier verschiebst du mit der mittleren oder rechten Taste, mit dem Mausrad oder bei gedrückter Leertaste, und du zoomst mit `Ctrl` und dem Mausrad oder mit einer Touchpad-Geste.

## Speichern und Synchronisierung
**Zeichnung speichern** speichert die Zeichnung, und eine Notiz mit ihrem SVG-Bild zeigt das neue Aussehen. Schließt du eine nicht gespeicherte Zeichnung oder beendest du Brulion am Computer, bevor sie gespeichert ist, fragt Brulion, bevor es deine Änderungen verwirft.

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
- **Rahmen** und **eingebettete Webseiten** sind nicht auf dem Zeichenbrett von Brulion, bleiben aber in der Datei, wenn du die Zeichnung speicherst (ändern kannst du sie in excalidraw.com). Im dunklen Design wird auch eine solche Zeichnung dunkel, wie im dunklen Modus von Excalidraw, und eingefügte Fotos und Emoji behalten ihre Farben.

**`.excalidraw`**-Dateien (excalidraw.com: „Save to disk“, die Excalidraw-Plugins für Logseq und Obsidian im Kompatibilitätsmodus) öffnet und bearbeitet Brulion ebenfalls — es speichert sie weiterhin als `.excalidraw` und ändert darin nur, was du geändert hast.

## Zeichnungen aus Obsidian (Excalidraw)
Zeichnungen des **Excalidraw-Plugins für Obsidian** sind `*.excalidraw.md`-Dateien (zum Beispiel `Drawing 2026-10-28 14.32.05.excalidraw.md`) — Notizen, deren Kopf (Frontmatter) den Schlüssel `excalidraw-plugin` hat. Brulion erkennt sie an diesem Schlüssel, auch wenn der Name nicht auf `.excalidraw.md` endet.
- **In einer Notiz** erscheint `![[Drawing.excalidraw.md]]` als Karte mit dem Text dieser Datei, nicht als Bild. Ein Klick auf den Titel der Karte öffnet den Zeichnungseditor. Obsidian und Brulions Exporte zeigen dort das Bild.
- **Aus der Seitenliste, über einen Link oder die Suche** öffnet sich eine solche Datei als Bild der Zeichnung mit der Schaltfläche „Zeichnung bearbeiten“. „Als Text anzeigen“ zeigt ihr Markdown (nur zum Lesen) — die Notizen „hinter“ der Zeichnung bearbeitest du nicht in Brulion, sondern nur in Obsidian.
- **Bearbeiten:** Handschrift, Formen, Pfeile, Text und Auswahl funktionieren genau wie in Brulions Zeichnungen.
- **Speichern im selben Format:** Brulion ändert nur, was du im Block `## Drawing` mit der Szene geändert hast (komprimiert — `compressed-json` — bleibt komprimiert, `json` bleibt JSON), und die Einträge unter „Text Elements“ für Texte, die du geändert oder gelöscht hast (Text, der nur verschoben, umgefärbt oder zusammen mit seiner Form verschoben wurde, behält seine Links). Das Frontmatter, die Notizen hinter der Zeichnung, Element-Links („Element Links“), eingebettete Dateien („Embedded Files“) und `%%`-Markierungen bleiben Byte für Byte erhalten. Obsidian öffnet die Zeichnung weiterhin, und was du in Brulion radiert hast, verschwindet auch in Obsidian, selbst wenn die Zeichnung dort geöffnet ist.
- **In Obsidian eingefügte Bilder** (der Abschnitt „Embedded Files“, z. B. `Pasted Image ….png`) bleiben in ihren eigenen Dateien; die Zeichnung enthält nur Links darauf, wie in Obsidian. Der Zeichnungseditor zeigt sie nicht an, aber sie bleiben in der Zeichnung, wenn du sie speicherst. Speicherst du die Zeichnung als SVG oder als `.excalidraw`-Datei, sucht Brulion die Bilder so, wie Obsidian Links in dieser Zeichnung auflöst, und legt sie in die neue Datei. LaTeX-Formeln und Adressen aus diesem Abschnitt sowie ein Bild, das nicht im Notizbuch liegt, sind dort graue Rechtecke.
- **Export:** Beim Export nach HTML (Website und Dokument) und für Pandoc ist eine solche Zeichnung ein Bild — eingefügt in eine Notiz, verlinkt mit `![[Drawing.excalidraw]]` und auf ihrer eigenen Seite —, nicht der Text des Plugins. Brulion nimmt den Export des Plugins, der daneben liegt (`Drawing.excalidraw.svg` oder `.png`), und wenn es keinen gibt, erstellt es selbst ein SVG-Bild aus der Zeichnung (mit den eingefügten Bildern).
- **Einschränkungen:** Ein Link in einem Text, den du in Brulion geändert hast, wird zu reinem Text. **Rahmen** und **eingebettete Seiten** bleiben in der Datei, ändern kannst du sie aber nur in Obsidian; als Vorschau einer solchen Zeichnung dient der Export des Plugins daneben (`Drawing.excalidraw.svg` oder `.png`), und wenn es keinen gibt, die Zeichnung mit gestrichelten Rahmen anstelle dieser Elemente. Eine Zeichnung in einem sehr alten Format des Plugins (ohne Codeblock) lässt sich nicht an ihrem Ort speichern: Öffne sie einmal in Obsidian oder speichere sie unter einem anderen Namen (die Kopie behält die Notizen und die Links zu den Bildern).
- **Synchronisierung:** Ändert sich eine solche Zeichnung gleichzeitig auf zwei Geräten, führt Nextcloud sie Element für Element zusammen, wie Brulions Zeichnungen, und setzt sie nie zeilenweise zusammen. Die Notizen hinter der Zeichnung und das Frontmatter stammen aus der Version, in der sie geändert wurden; wurden sie auf beiden Geräten geändert, behält Nextcloud beide Versionen (eine Konfliktkopie).
- **Eine Konfliktkopie mit anderen Notizen:** Hat eine Kopie einer solchen Zeichnung (von Syncthing oder Nextcloud) andere Notizen als deine Zeichnung — Frontmatter, Notizen dahinter, Links, eingebettete Dateien —, nennt die Synchronisierungszentrale sie nie „gleich“ oder „älter“. **Zeichnungen zusammenführen** vereint die Elemente beider Versionen in deiner Zeichnung (mit deinen Notizen), und die Kopie bleibt, wo sie ist. Die Zentrale zeigt dann „Nur die Notizen rund um die Zeichnung unterscheiden sich“ und einen Vergleich der Notizen beider Versionen: Übernimm in Obsidian, was du brauchst, und wähle erst dann **Kopie entfernen**. Ist die Zeichnung in Brulion geöffnet, wird die Version vom anderen Gerät Strich für Strich mit deiner zusammengeführt.
- Eine neue Zeichnung ist ein SVG, außer du wählst beim Speichern **Excalidraw-Notiz**.

Siehe auch [[Dateiformat|Dateiformat]] und [[Links und Rückverweise|Links und Rückverweise]].
