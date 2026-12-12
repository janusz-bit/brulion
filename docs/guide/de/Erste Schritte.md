---
tags: [dokumentation]
brulion: document
---
# Erste Schritte

## Notizbücher und Ordner
Brulion speichert deine Notizen als einfache `.md`-Dateien in einem Ordner, den du wählst — dieser Ordner ist dein **Notizbuch**. Es gibt kein Konto und keine Datenbank; eine Sicherung machst du, indem du den Ordner kopierst, und denselben Ordner kannst du in Obsidian oder Logseq öffnen.

Beim ersten Start fragt der **Startbildschirm** nach einem Notizbuch: Unter **Notizbuch öffnen oder erstellen** wählst du einen Ordner — einen neuen, einen, den du mit Syncthing synchronisierst, oder einen Obsidian-Vault, der sich so öffnet, wie er ist — und klickst auf **Notizbuch öffnen** (ein Ordner, den es noch nicht gibt, wird erstellt). Darunter **Andere Wege zum Start**: **Notizen importieren** aus einer anderen App, **Von GitHub öffnen…** und **Beispiel-Notizbuch ausprobieren** — das „Beispiel-Notizbuch“ mit Notizen zum Ausprobieren.

Kehrst du zum Startbildschirm zurück (kein Notizbuch geöffnet oder „Anderes Notizbuch öffnen…“), kommt zuerst die Liste **Zuletzt verwendete Notizbücher**: jedes mit seinem Ordner und dem Zeitpunkt, an dem du es zuletzt geöffnet hast; ein Klick oder Enter öffnet es. Ein Notizbuch, dessen Ordner fehlt — gelöscht, verschoben, auf einem nicht angeschlossenen Laufwerk —, ist als „Ordner nicht gefunden“ markiert (oder als „Nicht verfügbar“, wenn ein Netzwerkordner nicht antwortet); dort wird nichts erstellt, und **Aus der Liste entfernen** (das × der Zeile oder Delete) nimmt es aus der Liste — der Ordner selbst wird nie angerührt. Schließ das Laufwerk wieder an, und das Notizbuch ist zurück. Ein Notizbuch aus einem temporären Ordner, der bereits aufgeräumt wurde, verschwindet von selbst aus der Liste.

Du verwaltest deine Notizbücher im Dialog **Notizbücher** — öffne ihn über die Notizbuch-Schaltfläche ganz oben in der linken Seitenleiste (auf dem Telefon: im Navigationsmenü), unter *Einstellungen → Notizbuch* oder über „Notizbuch wechseln“ in der Befehlspalette (`Ctrl+K`). Dort kannst du:
- **Ein neues Notizbuch hinzufügen** — gib Name und Ordnerpfad ein (auf dem Computer kannst du mit **Ordner öffnen…** auch einen vorhandenen Ordner wählen und auf Android zum geteilten Syncthing-Ordner wechseln).
- **Ein Notizbuch löschen** — klicke auf das Papierkorb-Symbol neben dem Notizbuch und wähle **Nur aus Liste entfernen** (Dateien auf der Festplatte bleiben unberührt) oder **Ordner von Festplatte löschen** (löscht den Ordner samt aller Notizen endgültig; in der Browser-App wird das Notizbuch aus dem Browserspeicher gelöscht). Beim Löschen des aktiven Notizbuchs wechselt Brulion automatisch zum nächsten verfügbaren.
- **Die Brulion-Dokumentation öffnen** — die eingebaute Offline-Anleitung in jeder App (Desktop, Android und Browser). Du kannst sie auch über das Hilfe-Symbol in der Seitenleiste, das mobile Menü, *Einstellungen → Über*, die Befehlspalette oder mit **Ctrl+Shift+B** öffnen und wieder schließen.

## Dein erster Eintrag
1. Öffne das **Journal** (Ctrl+J) — das ist die Seite für heute.
2. Fang an zu tippen. Jede Zeile, die mit einem Bindestrich beginnt, ist ein eigener Block.
3. Änderungen werden automatisch gespeichert; es gibt keine Schaltfläche „Speichern“. Ändert ein anderes Gerät oder Programm genau den Block, in dem du gerade schreibst, bleibt beides erhalten: der geänderte Block und direkt darunter dein Text — und Brulion sagt es dir.

Die Seite des Tages wird erst mit deiner ersten Änderung angelegt — bloßes Ansehen erstellt nichts.

## Schreiben auf dem Telefon
Während du tippst, sitzt die Werkzeugleiste direkt über der Tastatur — im Journal und auf jeder Seite, auch während du scrollst. Sie enthält Einrücken, Verschieben von Blöcken, Aufgabe, Link `[[`, Tag `#`, Befehle `/`, Fälligkeitsdatum, Erinnerung, Bild, Rückgängig und Wiederholen sowie **Mehr** (⋯) — das Blockmenü, z. B. mit dem Kopieren eines Links zum Block; gibt es mehr Schaltflächen, als auf den Bildschirm passen, wische die Werkzeugleiste zur Seite. Die untere Navigation verschwindet, solange die Tastatur offen ist; die Seitenleiste öffnet sich mit dem runden Knopf des Notizbuchs (seinem ersten Buchstaben) oben links, der immer da ist.

- **Tastatur ausblenden** (die letzte Schaltfläche der Werkzeugleiste) beendet das Tippen: Sie blendet Tastatur und Werkzeugleiste aus, und die untere Navigation kommt zurück.
- Blendest du die Tastatur mit der Zurück-Taste oder einer Taste auf der Tastatur selbst aus, kommt die untere Navigation (Journal, Seiten, Suche…) zurück, und die Werkzeugleiste bleibt mit all ihren Werkzeugen direkt darüber — tippe auf den Text, und die Tastatur kehrt zurück. Eine Navigationsschaltfläche beendet das Tippen und öffnet ihre Ansicht.
- In einer Tabellenzelle hat die Werkzeugleiste Rückgängig, Wiederholen, **Nächste Zelle** und Tastatur ausblenden; im Markdown-Quelltext (Mehr → Modus → Quelltext) — `[[`, `#`, `/`, Rückgängig, Wiederholen und Tastatur ausblenden.
- Dialoge, die von unten hereingleiten (Schnellnotiz, Erinnerung, Umbenennen), Vorschläge beim Tippen und Formularfelder (z. B. in den Einstellungen) bleiben ebenfalls immer über der Tastatur.

## Neue Seite
- **Ctrl+N**, die Stift-Schaltfläche neben dem Namen des Notizbuchs oder „+“ neben dem Bereich **Seiten** in der Seitenleiste (→ „Neue Seite“) legen die Seite sofort an: „Unbenannt“, der Titel markiert — tippe den Namen und drücke Enter, um in der Seite weiterzuschreiben. Bist du auf einer Seite in einem Ordner, kommt die neue Seite in denselben Ordner. Sie bekommt den Modus, den du zuletzt gewählt hast (Dokument oder Gliederung, siehe [[Dokument und Gliederung|Dokument und Gliederung]]).
- Noch schneller: **Ctrl+K**, tippe `neue Seite Ideen`, Enter — die Seite „Ideen“ entsteht und öffnet sich mit dem Cursor darin.
- Um zuerst Ordner und Modus zu wählen: **Neue Seite in einem Ordner…** in der Befehlspalette (oder Neue Seite mit Shift+Enter). Der Dialog zeigt den Ordner als „Im Ordner: Projekte“; das × daneben oder „Ändern…“ wählt einen anderen Ort. Der Name kann auch `/` enthalten, dann kommt die Seite in einen Ordner: `Projekte/Haus`.
- Abkürzung: Tippe in einer beliebigen Notiz `[[Name einer neuen Seite]]` und klicke auf den Link — die Seite wird erstellt.

## Schnellnotiz
**Ctrl+Shift+N** oder **Schnellnotiz** in der Befehlspalette (auf dem Telefon: Brulions Symbol gedrückt halten → **Schnellnotiz** oder seine Kachel in den Schnelleinstellungen) öffnet ein einzelnes Textfeld. Was du tippst, kommt ans Ende des heutigen Journals (aus der Dokumentation kehrt Brulion zuerst zu deinem eigenen Notizbuch zurück). Datumsangaben darin werden zu Fälligkeitsdaten und Erinnerungen: „Anna morgen um 9 anrufen“.

## Suche und Navigation
- **Ctrl+O** oder das Feld **Suchen oder Befehl eingeben…** in der oberen Leiste — zu einer Seite springen, indem du ein paar Buchstaben ihres Namens tippst. Der letzte Eintrag der Liste sucht die getippten Wörter im Text aller Notizen, und ein `>` am Anfang wechselt zu den Befehlen (wie die Befehlspalette).
- **Ctrl+Shift+F** — den Text aller Notizen durchsuchen, auch den der PDFs, Dokumente und Bilder des Notizbuchs ([[Suche]]); Akzente und Umlaute kannst du weglassen („cafe“ findet „café“, „Muller“ findet „Müller“). Immer wenn sich die Suche öffnet, ist ihr Feld bereit zum Tippen: Die vorherige Suchanfrage ist ausgewählt, sodass Tippen sie ersetzt. Auf dem Telefon wartet die Tastatur, bis du auf das Feld tippst, daher zeigt **Suche** in der unteren Navigation zuerst deine letzten Suchen.
- **Ctrl+F** — in der geöffneten Notiz suchen (auf dem Telefon: Seitenmenü → **Suchen und ersetzen…**), **Ctrl+H** — direkt zum Suchen und Ersetzen. Akzente und Groß-/Kleinschreibung lassen sich ignorieren; die Schaltflächen „Aa“, „ąa“ und „Wort“ grenzen die Ergebnisse ein. Die Suche umfasst den Markdown-Text der Notiz, einschließlich der Adressen von Links. Ein einziges **Ctrl+Z** macht „Alle ersetzen“ rückgängig. Im Journal-Strom suchst du in dem Tag, in dem du gerade schreibst.
- **Im Notizbuch ersetzen** (das Menü **Mehr** → **Notizbuch**, die Befehlspalette, „Ersetzen…“ in der Suche) — in allen Notizen ersetzen. Zuerst siehst du jeden Treffer als „vorher → nachher“; entferne den Haken bei dem, was du nicht ändern willst. Ein Treffer innerhalb eines Links ist markiert, weil der Link sonst woandershin zeigen würde: Um eine Seite samt ihren Links umzubenennen, benenne sie stattdessen um. Nach dem Ersetzen stellt die Schaltfläche **Rückgängig** die Notizen wieder her, und der **Versionsverlauf** bewahrt den alten Text jeder einzelnen ebenfalls auf. Papierkorb, Zeichnungen und andere Dateien werden übersprungen.
- **Ctrl+K** — Befehlspalette. Bevor du tippst, zeigt sie die zuletzt ausgeführten Befehle und einige häufige (Gehe zu, Erstellen, Darstellung); Tippen durchsucht alle Befehle.
- **Alt+←** / **Alt+→** — zurück und vorwärts, wie in einem Browser.

## Seitenleiste
Am linken Fensterrand verläuft eine schmale Symbolleiste: oben das Notizbuch (sein erster Buchstabe — Notizbücher wechseln), darunter Journal, Kalender, Aufgaben, Gewohnheiten, Alle Seiten, Tags, Graph und Suche in Gruppen, die dünne Linien trennen, und unten der Synchronisierungsstatus (ein Klick öffnet die Synchronisierungszentrale) und die Einstellungen. Daneben liegt der Seitenbereich: der Name des Notizbuchs mit einer Schaltfläche für eine neue Seite und die Bereiche **Seiten** (der Ordnerbaum), **Favoriten** und **Zuletzt verwendet**. **Favoriten** erscheint, sobald du deine erste Seite mit einem Stern markierst (der Stern im Seitenkopf, das Menü **Mehr** oder das Menü der Seite im Baum), und **Zuletzt verwendet**, sobald du eine weitere Seite öffnest (die geöffnete Seite steht dort nicht; der Baum zeigt sie). Die Reihenfolge der Bereiche änderst du unter *Einstellungen → Darstellung → Layout*, z. B. Favoriten und zuletzt verwendete Seiten über dem Baum; *Als Text bearbeiten…* schreibt dort das ganze Layout in ein paar Zeilen — auch Reihenfolge und Gruppen der Symbolleiste: `#rail(tasks, journals, |, search, -graph)` stellt Aufgaben an den Anfang, beginnt eine Gruppe mit der Suche und blendet den Graph aus, `#tabs(-bar)` blendet die Tableiste aus (der Tab-Umschalter in der oberen Leiste zeigt die Tabs dann an), und `#more(-qrCode, -history)` blendet Einträge des Menüs ⋮ aus. In einem `brulion-layout`-Block der Einstellungsnotiz des Notizbuchs geschrieben, ist es das Layout des Notizbuchs: Jedes Gerät, auf dem *Layout des Notizbuchs verwenden* eingeschaltet ist, zeigt es. Lass den Mauszeiger auf der Symbolleiste ruhen, und sie verbreitert sich über den Seitenbereich mit dem Namen jedes Symbols (und dem Tastenkürzel unter dem Zeiger); bewegst du den Zeiger weg, wird sie wieder schmal. Wenn dir Tooltips lieber sind, schalte *Namen neben den Symbolen der Ansichten* unter *Einstellungen → Darstellung → Layout* aus. Die Schaltfläche links in der oberen Leiste blendet den Seitenbereich aus — die Symbolleiste bleibt. Auf dem Telefon öffnet sich die Seitenleiste mit dem runden Knopf des Notizbuchs oben links oder durch Wischen vom linken Bildschirmrand — eine Liste zum Scrollen: die Zeile des Notizbuchs (ein Tippen wechselt das Notizbuch), die Ansichten, die die untere Leiste nicht hat, jede mit ihrem Namen, dann die Seiten; unten der Sync-Status, Design und Einstellungen; die schwebende Leiste unten enthält die Ansichten, die du am häufigsten nutzt: Journal, Seiten (alle Seiten und Ordner), Suche, Aufgaben und Kalender, wobei die, in der du gerade bist, ihren Namen neben dem Symbol zeigt (langes Drücken auf ein Symbol zeigt seinen Namen). Auf Android hat die obere Leiste keinen Zurück-Pfeil: Die Zurück-Taste oder -Geste des Systems geht zur vorherigen Ansicht zurück.

## Ordner
Ordner organisieren Seiten wie Verzeichnisse auf der Festplatte: Die Seite `Projekte/Haus` ist die Datei `Haus.md` im Ordner `Projekte`.
- **Neuer Ordner**: „+“ neben dem Bereich **Seiten** → „Neuer Ordner“ (im obersten Ordner des Notizbuchs) oder das Menü des Ordners → „Neuer Ordner…“ (darin). Namen mit unerlaubten Zeichen werden korrigiert, und versteckte (die mit einem Punkt beginnen, z. B. `.privat`) werden abgelehnt.
- Das **Menü** einer Seite oder eines Ordners im Baum öffnet sich mit einem Rechtsklick oder langem Drücken; auf dem Telefon auch mit der Schaltfläche „⋯“ in jeder Zeile. Bei einem Ordner enthält es unter anderem „Seiten des Ordners anzeigen“, „Im Ordner suchen“ und „Ordner exportieren…“; bei einer Seite — „Link kopieren“.
- **Verschieben**: „Verschieben nach…“ (im Menü des Baums, im Menü **Mehr** einer Seite, in der Liste **Alle Seiten** und in der Befehlspalette) zeigt die Ordner mit einem Suchfeld, und die letzte Zeile, „Neuer Ordner „…““, erstellt sofort einen Ordner mit dem getippten Namen. Vor dem Verschieben siehst du, wie viele Links sich ändern werden. Auf einem Computer kannst du eine Seite oder einen Ordner auch mit der Maus auf einen anderen Ordner ziehen (ein geschlossener öffnet sich nach einem Moment) oder auf die Überschrift **Seiten** — in den obersten Ordner; Esc bricht das Ziehen ab. Ein Schrägstrich im Umbenennen-Dialog (F2) verschiebt ebenfalls: „Archiv/Haus“ (im Titel, der im Seitenkopf bearbeitet wird, ist ein Schrägstrich ein gewöhnliches Zeichen des Titels).
- Links und Tags führen immer weiter zur selben Seite (siehe [[Links und Rückverweise#Umbenennen und verschieben|Umbenennen und verschieben]]). Das Verschieben des Journal-, Vorlagen- oder Anhangsordners aktualisiert auch die Einstellungen des Notizbuchs.
- Ein Tag im Journal ist ebenfalls eine gewöhnliche Datei: Im Baum, in der Liste **Alle Seiten**, mit F2 und im Menü **Mehr** eines als Seite geöffneten Tages („Als Seite öffnen“) kannst du ihn umbenennen oder verschieben — z. B. einen Eintrag, der unter dem falschen Datum gespeichert wurde. Die Ansicht **Journal** zeigt Tage nach Datum und hat diese Befehle nicht.
- Der Baum zeigt die geöffnete Seite von selbst an und hebt sie hervor (ausschalten im Menü „+“ → „Geöffnete Seite anzeigen“), und „Alle zuklappen“ schließt alle Ordner. Der Journal-Ordner steht oben, die Tage mit dem neuesten zuerst.
- **Alle Seiten** in einem Ordner („Seiten des Ordners anzeigen“ oder die Pfadleiste über einer Seite) zeigen seine Unterordner über seinen Seiten — so durchstöberst du das Notizbuch Ordner für Ordner, auch auf dem Telefon. „Mit Unterordnern“ entscheidet, ob die Liste auch die Seiten der Unterordner enthält.

Ansichten ohne eigene Schaltfläche — die Synchronisierungszentrale, Import und Export, der Papierkorb, Aufräumen — stehen im Menü **Mehr** (⋯, auf dem Telefon ⋮) → **Notizbuch** und in der Befehlspalette; die **Einstellungen** gibt es außerdem unten in der Symbolleiste. Oben hat das Menü **Mehr** Aktionen der Seite als Symbole (Favorit, Umbenennen, Verschieben, Verlauf), den Umschalter **Modus** (Dokument, Gliederung, Quelltext) und — auf einem Computer — **Öffnen in** (Neuer Tab, Fenster, Seitenbereich, Aufteilen). Das Ereignisprotokoll findest du unter *Einstellungen → App* und in der Palette.

## Darstellung
Unter *Einstellungen → Darstellung* passt du Brulion an dich an — auf jedem Gerät getrennt (ein Design aus dem Notizbuch legt sich darüber, siehe unten):
- **Neues Aussehen** — Brulions Neugestaltung, die gerade entsteht: echtes Schwarz bei Nacht und kühles Papier bei Tag, Ebenen statt Linien, Notizen in der Serifenschrift Literata und ein **Rand** links vom Text, dessen Marken zeigen, was in der Notiz auf dich wartet — Bernstein eine Erinnerung, Karmin eine überfällige Aufgabe (am Computer mit der Uhrzeit oder der Zahl der Tage; ein Klick öffnet die Erinnerung oder den Termin). Jede Farbe hat eine Aufgabe: Koralle heißt „hier bist du“ und die Hauptschaltfläche, Karmin Überfälliges und Löschen, Bernstein Erinnerungen, Violett Tags und Agenten. Das neue Aussehen ersetzt die Wahl des Hintergrunds; **Gliederungsstil → Linien** zeichnet die Punkte als Ringe, die Linien verbinden, wie Haltestellen auf einem Straßenbahnplan. Die Ansichten wechseln nacheinander dorthin; ausgeschaltet kehrt das bisherige Aussehen zurück.
- **Design**: hell, dunkel oder dem System folgend — drei Karten, jede ein kleines Bild der Seite in diesem Design mit deinem Akzent; **Akzentfarbe** (Koralle — der Standard —, Rot, Blau, Grün, Petrol, Violett, Graphit oder **Benutzerdefiniert…** — eine beliebige Farbe aus dem Raster oder als `#3b7dd8` eingegeben). Der Akzent hebt den heutigen Tag, den aktuellen Tab und Auswahlen hervor; wo die gewählte Farbe schlecht lesbar wäre, nimmt Brulion von selbst einen helleren oder dunkleren Ton davon. Warnungen und Löschen bleiben rot, Erinnerungen und Alarme bernsteinfarben.
- **Heller Hintergrund**: Papier oder Weiß; **dunkler Hintergrund**: Graphit (der Standard: Schichten von Grau), Tinte (warme, anthrazitfarbene Schichten mit warmem Text), Blaugrau oder Schwarz (spart Akku auf OLED-Bildschirmen).
- **Textgröße**, **Schrift der Oberfläche** (Inter, eingebaut, oder jede installierte Schrift) und **Dichte** — Kompakt bringt mehr auf einen Computerbildschirm (auf dem Telefon bleiben die Schaltflächen groß).
- **Layout**: welche Einträge und Bereiche die Seitenleiste zeigt, in welcher Reihenfolge Seiten, Favoriten und Zuletzt verwendet erscheinen, und welche fünf Ansichten die untere Navigation auf dem Telefon hat. Ausgeblendete Ansichten bleiben in der Befehlspalette und unter ihren Tastenkürzeln erreichbar.

Die Schrift der Notizen (serifenlos — Inter, der Standard —, mit Serifen — Literata — oder **Andere…**), die Schrift für Code (JetBrains Mono), die Textgröße und der **Zeilenabstand** stehen unter *Einstellungen → Editor*. „Standard-Aussehen wiederherstellen“ kehrt zu den ursprünglichen Farben und Schriften zurück. Brulion bringt diese drei Schriften mit, sodass Notizen auf jedem Gerät gleich aussehen. Im Browser gibt es keine Auswahl an Schriften — nur die eingebauten funktionieren.

### Designs
Ein **Design** ist eine Seite des Notizbuchs mit dem Tag `#theme` und einem `theme`-Block: Brulions Farben für den hellen und den dunklen Modus, seine Schriften, wie rund seine Ecken sind und wie viel Platz zwischen den Dingen ist — als Daten geschrieben, nichts darin wird ausgeführt. *Einstellungen → Darstellung → Designs* listet die Designseiten des Notizbuchs neben **Keins** auf, jede mit ihren Farben in beiden Modi; ein Klick schaltet eines sofort ein und legt es über die Einstellungen oben. Das gewählte Design gehört zum Notizbuch: Jedes Gerät, das dem Notizbuch folgt, zeigt es nach einer Synchronisierung. **Nur auf diesem Gerät** behält stattdessen die eigene Wahl dieses Geräts — ein Telefon darf ein dunkleres tragen.

````markdown
---
tags: [theme]
description: Papier bei Tag, Meeresgrün immer.
---
```theme
accent: #1f8a80
radius: 9
light:
  bg: #f4ecd8
dark:
  bg: #14110c
```
````

Bearbeite die Seite, und das Design folgt sofort. Eine Zeile, die Brulion nicht verwenden kann — ein falsch geschriebener Name, eine Farbe, die keine ist, eine Schrift, die dieses Gerät nicht hat —, wird weggelassen, und der Rest gilt; ein dezenter Hinweis unten auf der Seite sagt, welche Zeile und warum. **Aussehen als Designseite speichern** schreibt dein aktuelles Aussehen in eine neue Seite: Um ein Design zu teilen, kopiere die Datei seiner Seite in ein anderes Notizbuch oder verschicke sie. Die Namen der Farben sind die von [[Erweiterungs-API#Die App|brulion.app.theme]].

Auf einem Computer verläuft unten im Fenster eine dünne **Statusleiste**: links der Synchronisierungsstatus (grünes „synchronisiert“; ein Klick öffnet die Synchronisierungszentrale), rechts der bearbeitete Block („Block 3 von 12“), die Wortanzahl und die Taste der Befehlspalette.

## Geschwindigkeit und Speicher
Brulion hält jede Ansicht der Navigation sofort bereit: Einen Moment nach dem Öffnen des Notizbuchs baut es im Hintergrund das Journal, Aufgaben, den Kalender, Alle Seiten, Suche, Tags, den Graph, die Einstellungen und den Code-Modus auf und behält sie, auch während du in einer anderen App bist oder das Fenster verborgen ist. Wechselst du zu einer davon oder kehrst zu Brulion zurück, ist sie daher sofort da, dorthin gescrollt, wo du sie verlassen hast. Das kostet mehr Arbeitsspeicher. Auf einem Gerät mit wenig davon schalte **Einstellungen → App → Speicher sparen** ein: Ansichten, Menüs und Dialoge, die du nicht verwendest, werden dann freigegeben und neu erstellt, wenn du sie brauchst, und eine Weile nachdem du Brulion verlassen hast, gibt es zurück, was es belegt. So oder so gibt Brulion das Verborgene frei, wenn das System meldet, dass der Speicher knapp wird (Android).

## Neue Version
Auf Android und Windows fragt Brulion einmal am Tag bei GitHub nach der neuesten Version. Gibt es eine neuere, erscheint unter der oberen Leiste eine Meldung, und **Auf GitHub ansehen** öffnet die Seite der Version, wo du sie herunterladen kannst. Das × blendet die Meldung bis zur nächsten Version aus. GitHub sieht die Adresse des Geräts; über deine Notizen wird nichts gesendet. Ausschalten kannst du das unter **Einstellungen → App → Nach neuen Versionen suchen**.

## Wie es weitergeht
- [[Dokument und Gliederung|Dokument und Gliederung]]
- [[Links und Rückverweise|Links und Rückverweise]]
- [[Inhalt|Inhalt]]
