---
tags: [dokumentation]
brulion: document
---
# Dokument und Gliederung

Jede Notiz hat einen von zwei Modi. **Der Inhalt der Datei ist derselbe** — es ändert sich nur, wie er angezeigt und bearbeitet wird.

| Modus | Sieht aus wie | Gut für |
|---|---|---|
| **Dokument** (wie Obsidian) | fortlaufender Text: Überschriften, Absätze, gewöhnliche Listen | Beschreibungen, Artikel, Besprechungsnotizen |
| **Gliederung** (wie Logseq) | ein Aufzählungspunkt für jeden Block, Einrückung, Einklappen, Hineinzoomen | das Journal, Gedankenlisten, Planung |

Diese Seite ist ein Dokument, [[Aufgaben|Aufgaben]] ebenso. Das Journal ist standardmäßig eine Gliederung.

## Den Modus wählen und wechseln
- Eine neue Seite (Ctrl+N) bekommt den zuletzt gewählten Modus; „Neue Seite in einem Ordner…“ in der Befehlspalette fragt danach.
- Später wechselst du ihn auf einem Computer mit dem Symbol neben dem Titel und überall im Seitenmenü **⋯** („Zum Dokument wechseln“ / „Zur Gliederung wechseln“) oder mit dem Befehl „Notizmodus umschalten“ in der Palette; auf einem Telefon gibt es kein Symbol neben dem Titel — dort änderst du den Modus im Seitenmenü.
- Die Standardmodi neuer Seiten und des Journals legst du unter *Einstellungen → Notizbuch* fest. Ein Notizbuch, das Brulion anlegt, schreibt neue Seiten so wie sein Journal: Die Einführung fragt einmal danach, und das Beispiel-Notizbuch legt neue Seiten als Gliederungen an.
- Die Wahl wird in der Notiz selbst als Eigenschaft `brulion: document` oder `brulion: outline` gespeichert, sodass sie auf jedem Gerät gleich aussieht.
- Notizen ohne diesen Schlüssel erraten den Modus aus ihrem Inhalt: Eine Seite, die nur aus Aufzählungspunkten besteht, öffnet sich als Gliederung, eine Seite aus Überschriften und Absätzen als Dokument.

## Notizoptionen
Seitenmenü **⋯** → **Notizoptionen…** legt fest, wie diese eine Notiz angezeigt wird, egal was in den Einstellungen des Geräts steht:
- **Aufgaben in „Aufgaben“ und im Kalender** — aus: Die Kontrollkästchen bleiben auf der Seite, aber ihre Aufgaben fehlen in den Aufgabenlisten (eine Packliste, eine Checkliste zum Kopieren).
- **Zeilennummern in Codeblöcken**, **Rahmen um Bilder**, **Heller Hintergrund unter Bildern** (in einem dunklen Design) — Wie in den Einstellungen, An oder Aus.
- **Textbreite** — Wie in den Einstellungen, Schmal, Normal, Breit oder Voll.

Die Auswahl wird in der Notiz als Eigenschaften gespeichert (`line-numbers: true`, `picture-frames: false`, `picture-backing: false`, `text-width: wide`, `tasks: ignore`; mit der polnischen Oberfläche `numery-linii`, `ramki`, `jasne-tlo`, `szerokosc-tekstu`, `zadania: ignoruj`), sodass die Notiz auf jedem Gerät gleich aussieht. „Wie in den Einstellungen“ entfernt die Eigenschaft wieder.

## Blöcke
Ein Block ist jeder Listenpunkt und außerhalb von Listen jeder Absatz, jede Überschrift, jede Tabelle, jedes Zitat und jeder Codeblock. Klick auf einen Block, um ihn zu bearbeiten; solange du ihn nicht bearbeitest, siehst du ihn formatiert.

| Tasten | Aktion |
|---|---|
| Enter | den Block am Cursor teilen (neuer Block); am Anfang des Texts: ein leerer Block darüber (bei einer Aufgabe eine leere Aufgabe — der Text behält seinen Status und seine Unterpunkte) |
| Shift+Enter | neue Zeile innerhalb des Blocks |
| Tab / Shift+Tab | den Block mit seinen Unterblöcken einrücken / ausrücken |
| Alt+↑ / Alt+↓ | den Block mit seinen Unterblöcken verschieben |
| Ctrl+. | die Unterblöcke einklappen / ausklappen (Gliederung) |
| Esc | das Bearbeiten beenden und den Block auswählen |
| Shift+↑ / Shift+↓ | mehrere Blöcke auswählen (aus dem bearbeiteten heraus: sobald die Textauswahl den Rand des Blocks erreicht) |
| Ctrl+A zweimal | erst der Text des Blocks, dann alle Blöcke |
| Ctrl+C / Ctrl+X / Ctrl+V | kopieren / ausschneiden / einfügen — die ausgewählten Blöcke oder den Text im Block |
| Ctrl+Enter | den Aufgabenstatus ändern |

In einer Gliederung klickst du auf den Aufzählungspunkt eines Blocks, um in ihn **hineinzuzoomen** — du siehst dann nur diesen Block und seine Unterblöcke. Der Pfeil über dem Block oder Zurück unter Android zoomt eine Ebene heraus. Enter in einem hineingezoomten Listenpunkt fügt einen neuen Unterpunkt hinzu, der sichtbar bleibt. Eine Überschrift oder ein Absatz hat keine Unterblöcke: Enter in einer hineingezoomten Überschrift oder einem hineingezoomten Absatz (außer an seinem Anfang) beendet den Zoom und fügt darunter einen neuen Block hinzu — Ctrl+Z kehrt zum Zoom zurück. In einem Dokument beendet Enter auf einem leeren Listenpunkt die Liste, und Tab wirkt nur auf Listenpunkte.

**Codeblöcke:** Tippe `` ``` `` mit dem Namen einer Sprache (z. B. `` ```js ``) und drück Enter. In einem Codeblock siehst du nur den Code — die Begrenzungszeilen und die Block-ID (`^id`) darunter sind ausgeblendet. Eine `` ``` ``-Zeile, die du im Code tippst, bleibt Code: Brulion verlängert die Begrenzung von selbst. Beginnst du Code mit einer `` ``` ``-Zeile in einem Absatz oder Listenpunkt, fügt Brulion am Ende des Blocks die schließende Zeile hinzu, damit der Code nicht die folgenden Blöcke verschluckt. Eine einzelne öffnende Zeile (z. B. `` ```js `` ohne Enter) schließt Brulion, wenn du zu einem anderen Block wechselst — übrig bleibt ein leerer Codeblock. Enter und Einfügen zwischen diesen Zeilen funktionieren wie in einem Codeblock. **Einstellungen → Editor → Zeilennummern in Codeblöcken** nummeriert links die Zeilen jedes Codeblocks (eine umbrochene Zeile bekommt eine Nummer); die Nummern sind nicht Teil des Texts, deshalb lässt das Kopieren des Codes sie weg.

## Auswählen und kopieren
Im Block, den du bearbeitest, wählst du Text wie gewohnt aus. Eine Auswahl, die über den Block hinausgeht, umfasst **ganze Blöcke** samt ihren Unterblöcken (auch eingeklappten) — gleichermaßen in einem Dokument (Absätze, Überschriften, Listenpunkte) und in einer Gliederung.

- **Tastatur:** Esc wählt den bearbeiteten Block aus, Shift+↑ / Shift+↓ vergrößert und verkleinert die Auswahl, Ctrl+A zweimal wählt alle Blöcke aus.
- **Maus:** Shift+Klick wählt vom bearbeiteten (oder ausgewählten) Block bis zum angeklickten aus — auch Berechnungen, eine Tabelle, eine Abfrage, ein Bild oder einen Aufzählungspunkt; Ziehen von einem Block zu einem anderen wählt alle Blöcke dazwischen aus, und nahe am Fensterrand scrollt die Seite von selbst. Ziehen mit der Maus scrollt die Seite nicht mehr — das tun das Mausrad und das Touchpad. Ctrl+Klick fügt der Auswahl einen einzelnen Block hinzu oder nimmt ihn heraus — so wählst du zum Beispiel die Punkte 1, 3 und 5 mit Lücken dazwischen aus; Shift+Klick wählt danach wieder eine Reihe von Blöcken aus, ab dem zuletzt hinzugefügten.
- **Telefon:** Drück lange auf einen Block (einen, den du nicht bearbeitest: auf seinen Text, Berechnungen, eine Tabellenzelle, eine Abfrage) — der Block wird ausgewählt, die Tastatur verschwindet, und unten erscheinen die Auswahlwerkzeuge. Beweg den Finger, ohne ihn anzuheben, um mehr auszuwählen. Danach verschiebt ein Tippen auf einen anderen Block das Ende der Auswahl, und mit zwei runden Griffen am Anfang und am Ende der Auswahl passt du sie an. Die Schaltfläche „Einzeln“ in den Auswahlwerkzeugen sorgt dafür, dass ein Tippen einzelne Blöcke hinzufügt oder entfernt (mit Lücken, ohne Griffe); ein erneutes Tippen darauf schaltet das aus. „Fertig“ oder Zurück beendet das Auswählen. Die Schaltfläche „Auswählen“ gibt es auch in der Leiste über der Tastatur und im Menü des (lange gedrückten) Aufzählungspunkts. Innerhalb des Blocks, den du bearbeitest, wählt ein langes Drücken weiterhin ein Wort mit den Griffen des Systems aus.
- **Was du mit einer Auswahl tun kannst:** Kopieren, Ausschneiden, Löschen (Ctrl+Z oder „Rückgängig“ in der Benachrichtigung „… gelöscht“ / „… ausgeschnitten“ holt sie zurück), Einrücken und Ausrücken, nach oben und unten verschieben, Aufgabenstatus — alles auf einmal. Eine Auswahl mit Lücken wird genauso kopiert, ausgeschnitten und gelöscht, Einrücken und Verschieben funktionieren dagegen nur bei Blöcken, die ohne Lücken ausgewählt sind — Brulion sagt dir dann, warum nichts passiert ist. Ist ein einzelner Block mit Unterblöcken ausgewählt, ändert Ctrl+Enter nur den Status dieses Blocks. Auf einem Computer erscheint oben eine Leiste mit diesen Schaltflächen, sobald zwei oder mehr Blöcke ausgewählt sind; ein Rechtsklick auf einen ausgewählten Block öffnet ein Menü, das auf die ganze Auswahl wirkt. Ctrl+V ersetzt die ausgewählten Blöcke durch den Inhalt der Zwischenablage.
- **Was in die Zwischenablage kommt:** Blöcke als Markdown — in Brulion, Obsidian oder ein einfaches Textfeld eingefügt, bleiben sie eine eingerückte Liste, und in einer E-Mail oder einer Textverarbeitung kommen sie formatiert an (Liste, Überschriften, Kontrollkästchen von Aufgaben). „Als reinen Text kopieren“ (das Menü *Mehr* der Auswahl, das Blockmenü) liefert reinen Text: Aufzählungszeichen •, ☐ und ☑ statt Kontrollkästchen, kein Markup. Eine zu große Auswahl (über etwa 800 KB) wird nicht kopiert — Brulion sagt dir das, statt den Text abzuschneiden.
- **Mehrere Journaltage auf einmal:** In der Ansicht **Journal** kann eine Auswahl die Blöcke mehrerer Tage umfassen. Wähle einen Block an einem Tag aus und klick mit Shift auf einen Block eines anderen Tages, zieh mit der Maus von einem Tag zum nächsten oder geh mit Shift+↓ / Shift+↑ über den letzten / ersten Block eines Tages hinaus; auf einem Telefon tippst du bei eingeschaltetem Auswählen auf einen Block eines anderen Tages. Die Tage dazwischen werden vollständig ausgewählt. Eine solche Auswahl lässt sich nur **kopieren** (Kopieren, Ctrl+C, „Als reinen Text kopieren“): Die Blöcke jedes Tages kommen hinter einem Link zu diesem Tag in die Zwischenablage (`[[2026-10-27]]`, in reinem Text hinter dem Datum, z. B. „Dienstag, 27. Oktober 2026“). Ausschneiden, Löschen, Einrücken und Verschieben sind dann ausgegraut und sagen „Über mehrere Tage hinweg funktioniert nur das Kopieren“. Ein Klick auf einen Block, Esc oder „Fertig“ beendet die Auswahl an allen Tagen. Ziehen mit der Maus scrollt das Journal etwa einen Bildschirm über den Tag hinaus, an dem die Auswahl begann — eine längere Auswahl machst du mit dem Mausrad und Shift+Klick.
- **Einfügen:** Markdown mit mehreren Blöcken wird zu Blöcken, deren Einrückung erhalten bleibt; ein einzelner kopierter Listenpunkt, den du in einen leeren Punkt einfügst, bekommt keine zweite Markierung (eine Aufgabe bleibt eine Aufgabe); Text, der von einer Webseite oder aus einer Textverarbeitung kopiert wurde, kommt als Markdown an (Listen, Überschriften, Links, Fettdruck). Eingefügte Block-IDs (`^abc123`), die es anderswo im Notizbuch schon gibt, werden weggelassen, damit `((Verweise))` nicht auf zwei Blöcke zeigen — nach Ausschneiden und Einfügen (einem Verschieben) bleiben sie erhalten.

**Teile mehrerer Absätze** (das Ende des einen und der Anfang des nächsten): Wähle die ganzen Blöcke aus und kopiere sie, oder schalte die Seite auf den Markdown-Quelltext um (Ctrl+E, Menü *Mehr* → *Modus* → „Quelltext“) und wähle dort genau diese Zeichen aus — durch Ziehen mit der Maus oder auf einem Telefon durch langes Drücken auf ein Wort.

## Das `/`-Menü
Tippe `/` am Anfang eines Blocks, und die Liste aller Befehle erscheint — scroll durch sie oder tippe ein paar Buchstaben, um sie einzugrenzen. Sie beginnt mit den meistgenutzten: Aufgabe, Überschriften, Tabelle, Erinnerung, Fälligkeitsdatum, Datei und Bild; weiter unten folgen Codeblock, Zitat, Callout, Trennlinie, Alarm, Wiederholung, Datumsangaben, Bild aus dem Internet, Foto, Dokument scannen, Zeichnung, Einbettung, Blockverweis, Vorlage, Tabelle aus CSV, Berechnung, Abfrage, Mermaid-Diagramm, Diagramm aus Zahlen, mathematische Formel und die übrigen Aufgabenstatus. Akzente sind im Filter optional, und die polnischen Namen der Befehle funktionieren auch.

## Vorschläge beim Tippen
- `[[` — Seiten; wenn es den getippten Namen im Notizbuch noch nicht gibt, fügt der erste Eintrag, **Seite „…“ erstellen**, einen Link zu einer neuen Seite mit diesem Namen ein. Enter wählt den hervorgehobenen Eintrag: die am besten passende vorhandene Seite (mit der Pfeiltaste nach oben kommst du zur neuen) oder die neue Seite, wenn nichts passt,
- `((` — Blöcke aus dem ganzen Notizbuch,
- `#` — Tags,
- nach `📅`, `⏳`, `⏰` oder `@` — Datumsangaben in Worten: „morgen um 9“, „Freitag 18:00“.

## Callouts, Hervorhebungen, Kommentare
> [!note] Callout
> Arten: `note`, `tip`, `warning`, `danger`, `info`, `todo`, `quote`. Du tippst `> [!tip] Titel` und in den folgenden Zeilen `> Inhalt`.

==Hervorhebungen== stehen zwischen doppelten Gleichheitszeichen, ~~Durchgestrichenes~~ zwischen `~~Tilden~~` und ein Kommentar, der nur beim Bearbeiten sichtbar ist, zwischen `%%Prozentzeichen%%`.

### Farbige Hervorhebungen
Eine Hervorhebung kann eine Farbe haben: <mark style="background: #FF5582A6;">rot</mark>, <mark style="background: #BBFABBA6;">grün</mark>, <mark style="background: #ADCCFFA6;">blau</mark> und andere. Wähle in dem Block, den du bearbeitest, Text aus, klick mit der rechten Maustaste darauf und wähle **Hervorheben…** (auf einem Telefon die Schaltfläche mit dem Textmarker in der Leiste über der Tastatur), dann eine Farbe. Steht der Cursor oder die Auswahl in einer Hervorhebung, ändert dieselbe Wahl ihre Farbe, und **Hervorhebung entfernen** nimmt sie weg. Jede Änderung kannst du rückgängig machen (Ctrl+Z).

In der Datei sieht eine farbige Hervorhebung so aus, wie das Highlightr-Plugin für Obsidian sie schreibt: `<mark style="background: #FF5582A6;">Text</mark>` — so zeigen Obsidian, GitHub und Pandoc sie auch ohne Brulion an. Brulion liest auch `<mark class="hltr-red">` und andere Farben, zeigt sie aber immer in einer der neun Farben seiner eigenen Palette: Nichts vom Aussehen, das in der Notiz gespeichert ist (Stil, Skript), gelangt in die App. Die Standardfarbe ist die einfache Hervorhebung zwischen doppelten Gleichheitszeichen.

## Quelltextmodus
**Ctrl+E** zeigt die ganze Datei als rohes Markdown mit Syntaxhervorhebung. Das ist praktisch für Änderungen in großem Umfang; ein erneutes Drücken kehrt zu den Blöcken zurück. Auf einem Telefon scrollst du den Text mit dem Finger, ein Tippen setzt den Cursor, und ein langes Drücken wählt ein Wort aus. (Um Teile mehrerer Blöcke zu kopieren, brauchst du den Quelltext nicht mehr: siehe [[#Auswählen und kopieren|Auswählen und kopieren]].)

## Statistik und Fokusmodus
In der rechten unteren Ecke einer Seite (in einem breiten Fenster) siehst du, wie viele Wörter und Zeichen sie hat und wie lange das Lesen dauert — sind Text oder Blöcke ausgewählt, gelten die Zahlen für die Auswahl. Fahr mit dem Mauszeiger darüber, um auch die Zahl der Zeichen ohne Leerzeichen zu sehen. Dasselbe steht immer oben im Seitenmenü (**⋯** neben dem Titel), auch auf einem Telefon. Den Zähler schaltest du unter *Einstellungen → Editor → Wortanzahl* aus.

Brulion zählt, was ein Leser sieht: ohne Markdown-Markup, YAML-Frontmatter und `key:: value`-Eigenschaften, Block-IDs, Datumsangaben von Aufgaben und Erinnerungen, `%%…%%`-Kommentare, Bilder und Einbettungen; ein Link zählt als sein Text (`[[Seite|Beschriftung]]` ist „Beschriftung“), und Code-, Abfrage-, Berechnungs- und Diagrammblöcke sowie Formeln in `$$` zählen gar nicht. Ein Wort ist alles zwischen Leerzeichen, das mindestens einen Buchstaben oder eine Ziffer enthält: „deutsch-polnisch“, „usw.“, „3,14“ und eine Webadresse sind je ein Wort, ein einzelner Gedankenstrich „—“ oder ein Emoji dagegen keines. Ein geschütztes Leerzeichen nach einem kurzen Wort (wie es die polnische Typografie nach „w“ oder „i“ setzt) trennt Wörter, zwischen Ziffern („1 000 000“) aber nicht. Die Lesezeit wird mit 200 Wörtern pro Minute berechnet.

Der **Fokusmodus** (F8, „Fokusmodus“ in der Palette oder *Einstellungen → Editor*) blendet die Seitenleiste, die obere Leiste, den Seitenbereich und die untere Navigation aus — auf einer Seite und im Journal bleibt nur der Text, in der Mitte des Bildschirms. Du verlässt ihn mit F8, Esc (wenn der Editor die Taste nicht mehr braucht, um Vorschläge oder eine Auswahl zu schließen), der Schaltfläche in der rechten oberen Ecke oder der Zurück-Geste auf einem Telefon. Brulion merkt ihn sich auf diesem Gerät, auch nach einem Neustart; andere Ansichten (Aufgaben, Kalender, Einstellungen) zeigen ihre Leisten wie gewohnt.

**Schreibmaschinen-Scrollen** (*Einstellungen → Editor* oder „Schreibmaschinen-Scrollen“ in der Palette) hält die Zeile, in der du tippst, in der Mitte des Bildschirms — auch im Quelltextmodus und im Journal. Unter dem letzten Block ist dann etwas Platz, damit auch die letzte Zeile in der Mitte stehen kann.

## Lesemodus
Der **Lesemodus** zeigt Seiten und das Journal nur zum Lesen: Ein Tippen oder Klicken folgt Links, öffnet Bilder, PDFs und eingebettete Notizen, klappt ein und zoomt hinein — beginnt aber nie mit dem Bearbeiten, sodass auf einem Telefon beim Lesen nicht die Tastatur aufspringt und nichts versehentlich eine Notiz ändert. Du schaltest ihn mit der Schaltfläche mit dem **Auge** in der oberen Leiste um, mit „Lesemodus“ im Seitenmenü (**⋯**) oder in der Palette, mit **Ctrl+Shift+E** oder unter *Einstellungen → Editor*. Brulion merkt ihn sich auf diesem Gerät, für alle Seiten und das Journal.

Beim Lesen kannst du weiterhin Blöcke auswählen und kopieren (auch „Link kopieren“ — außer einem Link zu einem Block, der noch keine ID hat, denn das würde der Notiz eine hinzufügen), die Notiz mit Ctrl+F durchsuchen, eine Tabelle filtern, den Versionsverlauf ansehen, exportieren und drucken. Alles, was die Notiz ändern würde — ein Tippen auf den Text oder ein Kontrollkästchen, das Menü des Aufgabenstatus, Delete, Ctrl+V, Ctrl+Z, Ctrl+E —, zeigt stattdessen eine Benachrichtigung mit **Bearbeiten**, das den Lesemodus ausschaltet. Eine Zeichnung öffnet sich als Bild; „Zeichnung bearbeiten“ öffnet sie dort zum Zeichnen. Änderungen aus der Synchronisierung und von anderen Geräten erscheinen trotzdem sofort.

## Bilder und Dateien
Füge ein Bild ein (Ctrl+V), zieh Dateien auf die Seite oder verwende `/Bild…` — die Dateiauswahl nimmt mehrere Bilder auf einmal an, auch im Browser. Die Dateien kommen in den Anhangsordner (`assets/`) und werden als `![[Datei.png]]` eingebettet.

In einem dunklen Design liegt ein Bild auf einem hellen Hintergrund, damit ein Diagramm oder ein Scan mit dunklen Linien auf transparentem Hintergrund nicht in der dunklen Seite verschwindet; Fotos sehen gleich aus. **Einstellungen → Editor → Heller Hintergrund unter Bildern in einem dunklen Design** schaltet das aus (z. B. für weiße Logos, die für dunkle Seiten gemacht sind), und **Notizoptionen…** (siehe oben) legt es für eine einzelne Notiz fest. Zeichnungen haben eine eigene dunkle Version und bekommen ihn nie.

Eine Datei beliebigen Typs fügst du mit dem Befehl `/Datei…` als Link ein: Im Text erscheint `[[Bericht.docx]]` (mehrere gewählte Dateien — mehrere Links). Eine Datei von außerhalb des Notizbuchs kommt in den Anhangsordner, eine Datei, die schon im Notizbuch liegt, bleibt, wo sie ist. Eine Notiz, ein Bild, ein PDF, eine Aufnahme und ein Video öffnen sich beim Anklicken wie gewohnt; andere Dateien öffnen sich in Brulion schreibgeschützt als Text.

Ein Klick auf ein eingebettetes Bild zeigt das Bild allein, an die Ansicht angepasst (ein kleines Bild bleibt in seiner natürlichen Größe, ohne unscharfes Vergrößern). Ist das Bild größer als die Ansicht, zeigt ein Klick darauf oder die Schaltfläche „Originalgröße“ (auf einem Telefon und in einer schmalen Ansicht das Lupensymbol) es in seiner natürlichen Größe, und du kannst es herumziehen. Unter dem Bild stehen die Notizen, die es einbetten oder darauf verlinken (auf einem breiten Bildschirm auch im Seitenbereich, im Tab Links).

„Als Text anzeigen“ in der Leiste oder im Menü Mehr (oder Ctrl+E) zeigt die Datei als Text — schreibgeschützt, nützlich bei SVG-Dateien (der Inhalt eines binären Bildes sind unlesbare Zeichen; von einer großen Datei siehst du die ersten 200 KB; eine Änderung der Datei, z. B. durch die Synchronisierung, erscheint hier sofort); „Bild anzeigen“ oder noch einmal Ctrl+E kehrt zum Bild zurück. Hat das Gerät für ein Format keinen Decoder (z. B. WebP oder AVIF auf einem Telefon oder im Browser), sagt Brulion das, statt einen Fehler anzuzeigen — auch bei einem Bild, das in eine Notiz eingebettet ist.

Aufnahmen und Videos sind Player — siehe [[Audio, Video und Sprachnotizen]]. Andere Dateien, die keine Notiz, kein Bild, kein PDF, keine Aufnahme und kein Video sind (z. B. DOCX oder ZIP), öffnen sich schreibgeschützt als Text — nichts, was du tippst, überschreibt sie.

### Fotos und Scans
`/Foto` (oder `/kamera`) nimmt mit der Kamera des Telefons ein Foto auf und setzt es an der Stelle des Cursors in die Notiz (`![[photo-….jpg]]`, im Anhangsordner); auf einem Computer ohne Kamera fragt es stattdessen nach einer Bilddatei.

`/Dokument scannen` (oder `/scan`, `/beleg`) macht aus Fotos von Papier ein einziges PDF: Fotografiere die Seite (auf einem Computer: wähle ein Bild davon), und Brulion findet das Blatt darauf und markiert seine vier Ecken. Zieh eine Ecke, die falsch liegt, an ihren Platz — **Ganzes Foto** setzt sie an die Ränder des Fotos, **Gefundene Ecken** zurück dorthin, wo Brulion sie gesehen hat. Wähle, wie die Seite aussehen soll: **Original**, **Dokument** (Graustufen, der Schatten einer Lampe ausgeglichen, das Papier weiß — die Vorgabe) oder **Schwarzweiß**, dann **Fertig**: Die Seite wird begradigt, als hätte sie flach in einem Scanner gelegen. **Seite hinzufügen** nimmt das nächste Foto auf; eine Seite, die dir nicht gefällt, entfernst du mit ihrer Papierkorb-Schaltfläche. **PDF speichern** fasst alle Seiten in einem PDF zusammen, `![[Scan 2026-11-28 10.15.pdf]]` an der Stelle, an der du den Befehl getippt hast — jede Seite so groß, wie A4 es für ihre Form erlaubt. Schließt du einen Scan mit Seiten, fragt Brulion zuerst nach.

Wenn das Telefon Brulion schließt, während die Kamera offen ist (es braucht vielleicht den Speicher), geht nichts verloren: Ein Foto kommt ans Ende seiner Notiz, und ein Scan öffnet sich mit seinen Seiten wieder, sobald Brulion zurück ist.

## PDFs
Ein PDF, das in eine Notiz eingebettet ist (`![[Vorlesung.pdf]]`, genau wie ein Bild: eingefügt, hineingezogen oder mit `/Bild…` gewählt), zeigt eine **Miniatur der ersten Seite** — ein weißes Blatt in einem dünnen Rahmen, auch im dunklen Design — und darunter den Dateinamen und die Seitenzahl. `![[Vorlesung.pdf#page=3]]` (die Schreibweise von Obsidian) zeigt die dritte Seite. Die Miniatur wird einmal gezeichnet und im Cache des Geräts aufbewahrt, sodass das Journal flüssig scrollt und sie nach einem Neustart sofort erscheint.

Ein Klick auf die Miniatur, ein Link `[[Vorlesung.pdf]]` (oder `[[Vorlesung.pdf#page=3]]` — direkt auf der dritten Seite) oder eine im Dateibaum oder im Schnellwechsler gewählte Datei öffnet den **PDF-Betrachter**:
- du scrollst senkrecht durch die Seiten; sie werden erst gezeichnet, wenn du zu ihnen kommst, sodass sich selbst ein dickes Skript sofort öffnet;
- **Zoomen**: mit zwei Fingern, `Ctrl` + Mausrad, den Schaltflächen **+** und **−** oder der Prozentangabe in der Leiste (z. B. 100 %, 200 %, **An Breite anpassen**); ein doppeltes Tippen wechselt zwischen Seitenbreite und doppelter Vergrößerung; eine vergrößerte Seite verschiebst du mit dem Finger oder der Maus;
- **„Seite 3 von 12“** in der Leiste (auf einem Telefon „3/12“) — tippe darauf, um zu einer Seite zu springen;
- **Suche** (Lupe, `Ctrl+F`) ignoriert Akzente und Groß-/Kleinschreibung: „cafe“ findet „Café“; Treffer werden hervorgehoben, und `Enter` / die Pfeile gehen zum nächsten. Ein Scan (ein PDF ohne Textebene) hat nichts zum Durchsuchen — Brulion sagt dir das. Unter Android funktioniert die Suche ab Version 15; bei älteren Versionen gibt es keine Lupe;
- **Text auswählen**: Zieh die Maus über die Seite (der Mauszeiger wird zu einem senkrechten Strich) oder drück lange auf ein Wort — das ganze Wort wird ausgewählt — und zieh weiter, ohne den Finger anzuheben. **Kopieren** über der Auswahl, `Ctrl+C` oder ein Rechtsklick kopiert den Text in die Zwischenablage, **Hervorheben** daneben markiert ihn im PDF selbst (auch andere PDF-Apps sehen das), `Ctrl+A` wählt die ganze aktuelle Seite aus, `Esc` oder ein Tippen daneben beendet die Auswahl. Eine Auswahl umfasst eine Seite. Ein Scan (ohne Textebene) hat nichts zum Auswählen; unter Android gibt es das Auswählen noch nicht;
- **Inhaltsverzeichnis** — eine Schaltfläche mit einer Liste in der Leiste, wenn das PDF eines hat (Lesezeichen): Sie zeigt die Kapitel mit Seitenzahlen, markiert das, in dem du gerade bist, und ein Tippen bringt dich zum Kapitel. Unter Android gibt es die Schaltfläche noch nicht;
- **Links im PDF**: Ein Link zu einer anderen Seite desselben PDFs (z. B. im Inhaltsverzeichnis auf der ersten Seite) bringt dich dorthin, und eine Web- oder E-Mail-Adresse öffnet sich im Browser oder in der E-Mail-App — genau wie Links in Notizen, nur `http`, `https` und `mailto`; Skripte und das Starten von Programmen aus einem PDF funktionieren nie. Fahr mit der Maus darüber, um zu sehen, wohin ein Link führt;
- **zwei Seiten nebeneinander** (das Zoom-Menü, auf einem Telefon **⋯**) — wie ein aufgeschlagenes Buch; mit **Titelseite einzeln** steht die erste Seite für sich, danach 2–3, 4–5 … Brulion merkt sich diese Wahl auf dem Gerät;
- **Anmerkungen**, die im PDF gespeichert sind (Hervorhebungen, Notizen, Stempel), sind auf den Seiten sichtbar; Hervorhebungen fügst du mit **Hervorheben** an einer Auswahl hinzu, eine Notiz mit **Hier eine Notiz hinzufügen…** im Rechtsklickmenü (dort, wo du geklickt hast) oder mit **Notiz** neben einer Auswahl; ein Rechtsklick (oder langes Drücken mit dem Finger) auf eine Anmerkung bearbeitet den Text einer Notiz oder entfernt sie; andere Arten fügst du in einer anderen App hinzu (**In anderer App öffnen**);
- **Auf dieser Seite zeichnen** — legt eine Zeichnung mit der aktuellen Seite als Unterlage an (siehe [[Zeichnungen#Notizen auf Folien und PDFs|Notizen auf Folien und PDFs]]);
- **In anderer App öffnen** (im Menü **⋯** oder **Mehr**) — gibt das PDF an die PDF-App des Systems weiter, z. B. um es zu drucken oder Anmerkungen hinzuzufügen;
- **Zurück**, `Esc` oder `Alt+←` schließt den Betrachter. Unter der letzten Seite stehen die Notizen, die das PDF einbetten oder darauf verlinken.

Ein **passwortgeschütztes** PDF zeigt ein Vorhängeschloss, den Namen und die Größe der Datei und ein Passwortfeld: Gib das Passwort ein und tippe auf **PDF öffnen** (oder drück `Enter`). Bei einem falschen Passwort fragt Brulion erneut. Es speichert das Passwort nie — du gibst es bei jedem Öffnen des PDFs neu ein —, deshalb bleibt die Miniatur eines solchen PDFs in einer Notiz ein Vorhängeschloss, und **Auf dieser Seite zeichnen** steht dafür nicht zur Verfügung. Unter Android kann das PDF-Modul des Systems passwortgeschützte Dateien noch nicht öffnen: Dort bekommst du die Meldung „Dieses PDF ist passwortgeschützt: Brulion kann es nicht öffnen.“, und **In anderer App öffnen** gibt die Datei an eine App weiter, die das kann. Ein beschädigtes PDF zeigt so viel, wie es kann, und eine Seite, die sich nicht zeichnen lässt, sagt das, statt die App einfrieren zu lassen.

**Andere Anhänge** — Word- und LibreOffice-Dokumente, Tabellendokumente, Präsentationen, E-Books, Text- und CSV-Dateien (`.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp`, `.epub`, `.doc`, `.xls`, `.ppt`, `.rtf`, `.txt`, `.csv`, `.tsv`) — zeigt Brulion schreibgeschützt als Text, und die Schaltfläche **In anderer App öffnen** in der Leiste (und im Menü **Mehr**) gibt sie an eine App weiter, die sie öffnet. Brulion prüft dabei nicht nur den Namen, sondern auch den Anfang der Datei: Ein Programm, ein Skript, eine Webseite oder ein Archiv — selbst wenn es in `.docx` umbenannt wurde — wird nie an eine andere App weitergegeben.

**Im Browser** zeichnet Brulion keine PDFs: Ein eingebettetes PDF ist eine Dateikachel, und ein Klick darauf oder auf einen Link öffnet das PDF in einem **neuen Tab**, wo dir der eingebaute PDF-Betrachter des Browsers Scrollen, Zoomen und Suche bietet. Blockiert der Browser den neuen Tab, wird das PDF heruntergeladen, und Brulion sagt dir das.

Siehe auch: [[Links und Rückverweise|Links und Rückverweise]], [[Tastenkürzel|Tastenkürzel]].
