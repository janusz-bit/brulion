---
tags: [dokumentation]
brulion: document
---
# Links und Rückverweise

Links verknüpfen deine Notizen zu einem Netz. Jede Seite zeigt ihre **Rückverweise** im Seitenbereich (Abschnitt **Rückverweise**) und unter ihrem Inhalt: die Seiten und Blöcke, die zu ihr führen — mit einem Link oder einem [[Tags und Eigenschaften#Ein Tag ist ein Link zu einer Seite|Tag]] —, auch die, die nur ihren Namen ohne Link erwähnen (Abschnitt **Unverlinkte Erwähnungen**).

Der Seitenbereich ist in einklappbare Abschnitte gegliedert: für eine Seite **Gliederung**, **Rückverweise**, **Unverlinkte Erwähnungen** und **Lokaler Graph** (die Seiten, die mit ihr verlinkt sind — klicke eine an, um sie zu öffnen); für einen Tag im Journal **Tagesplan** (die Erinnerungen und Termine dieses Tages nach Uhrzeit), **Aufgaben** (unerledigte Aufgaben, die bis zu diesem Tag fällig sind, überfällige in Rot), **Vor einem Jahr** (das Journal desselben Tages im Vorjahr), **Rückverweise** und **Kalender**. Ein Klick auf den Titel eines Abschnitts klappt ihn ein oder aus. Am Computer steht der Bereich neben dem Text (die Bereichs-Schaltfläche in der oberen Leiste, `Ctrl+\`); auf dem Telefon gleitet er vom rechten Rand herein: Tippe auf den schmalen Griff am rechten Rand oder auf *Seitenbereich einblenden* im Menü **⋮**, und schließe ihn mit einem Tippen auf die abgedunkelte Seite, einer Wischbewegung nach rechts oder mit Zurück.

## Arten von Links
| Schreibweise | Bedeutung |
|---|---|
| `[[Seite]]` | Link zu einer Seite |
| `[[Ordner/Seite]]` | Link zu einer Seite in einem Ordner — jeder Teil des Pfads ist ein eigener Link |
| `[[Seite\|Beschriftung]]` | Link mit eigenem Text |
| `[[Seite#Überschrift]]` | Link zu einer Überschrift |
| `[[Seite#Kapitel#Überschrift]]` | Link zur Überschrift „Überschrift“ im Kapitel „Kapitel“ (wenn sich der Name wiederholt) |
| `[[#Überschrift]]` | Link zu einer Überschrift auf derselben Seite |
| `[[Seite#^id]]` | Link zum Block mit der ID `id` |
| `((id))` | Verweis auf einen Block, von jeder Seite aus — zeigt seinen Text |
| `[Text](https://adresse)` | gewöhnlicher Markdown-Link |
| `#seite`, `#[[Zwei Wörter]]` | Tag — führt zur Seite mit diesem Namen |

Beispiele: [[Inhalt|Inhalt]], [[Aufgaben#Wiederholung]] und eine Seite, die es noch nicht gibt: [[Noch zu erstellende Notiz]]. Ein Klick auf einen solchen Link erstellt die Seite.

**Linkmenü** — ein Rechtsklick auf einen Link (auf dem Telefon langes Drücken): „Öffnen“ (bei einer Seite, die es noch nicht gibt: „Seite erstellen“), „Im Seitenbereich öffnen“ (in einem breiten Fenster) und „Link kopieren“. Der kopierte Link benennt die Seite so, dass er in jeder Notiz funktioniert, in die du ihn einfügst (`[[Seite#Überschrift]]`). Bei einer Webadresse hat das Menü „Im Browser öffnen“ und „Adresse kopieren“. Ein Link zu einem Journaltag (`[[2026-10-20]]`) hat das Datumsmenü — siehe [[Journal, Kalender und Vorlagen#Journal|Journal]].

## Linkvorschau
Lass den Mauszeiger auf einem Link zu einer Seite (`[[Seite]]`, `[[Seite#Überschrift]]`, `[[Seite#^id]]`) oder auf einem Verweis `((id))` ruhen — nach einem Moment erscheint daneben ein Popup mit dem Inhalt der Seite, des Abschnitts oder des Blocks, ohne dass du deine Notiz verlässt. Das funktioniert auch in Rückverweisen, in **Aufgaben**, in eingebetteten Seiten, Tabellen und Abfrageergebnissen.
- Das Popup bleibt, solange der Zeiger auf dem Link oder auf dem Popup ist — längeren Inhalt scrollst du mit dem Mausrad. Es verschwindet einen Moment, nachdem der Zeiger beide verlassen hat, oder wenn du woandershin klickst.
- Ein Klick auf den Namen oben im Popup öffnet die Seite (mit `Ctrl` im Seitenbereich), und ein Klick auf einen Link im Popup führt dorthin, wohin dieser Link zeigt.
- Bei einer Seite, die es noch nicht gibt, sagt das Popup das — ein Klick auf den Namen erstellt sie. Bei einer fehlenden Überschrift oder einem fehlenden Block sagt es, dass nichts gefunden wurde.
- Das Popup zeigt nur an: Kontrollkästchen von Aufgaben und Daten darin ändern sich nicht. Links zu Anhängen (Bildern, PDFs) und Zeichnungen haben keine Vorschau.
- Auf Telefonen und Tablets gibt es keine Vorschau (ein Touchscreen kennt kein „Darüberfahren“); langes Drücken auf einen Link öffnet wie gewohnt sein Menü, und **Im Seitenbereich öffnen** zeigt die Seite auf einem breiten Bildschirm neben deiner Notiz.

## Wie Brulion eine Seite findet
Der Name in einem Link wird in dieser Reihenfolge mit den Dateien abgeglichen: der vollständige Pfad im Notizbuch, der Pfad relativ zum aktuellen Ordner, der Dateiname allein (ohne Rücksicht auf Groß-/Kleinschreibung) und zuletzt die Aliasse im Frontmatter einer Seite (`aliases: [Kurzname]`). Passen mehrere, gewinnt die Seite mit dem kürzesten Pfad. Haben zwei Seiten in verschiedenen Ordnern denselben Namen, verwende den Pfad: `[[Projekte/Haus]]`.

## Links zu Seiten in Ordnern
Ordner funktionieren wie Namensräume (wie in Logseq). In einem Link zu einer Seite in einem Ordner, z. B. `[[Firma/Max Mustermann]]`, ist jeder Teil des Pfads ein eigener Link — die Teile trennt ein grauer Schrägstrich:
- **Max Mustermann** (der letzte Teil) öffnet wie gewohnt die Seite `Firma/Max Mustermann`;
- **Firma** öffnet die Seite „Firma“ — die neben dem Ordner, in dem `Max Mustermann` liegt, oder, wenn es dort keine gibt, die Seite, die der Link `[[Firma]]` finden würde (über Pfad, Name oder Alias);
- gibt es keine solche Seite, enthält der Ordner **Firma** aber Seiten, öffnet sich die Liste seiner Seiten in **Alle Seiten**;
- gibt es weder eine Seite noch einen Ordner, erstellt ein Klick die Seite „Firma“ wie bei jedem Link zu einer Seite, die es nicht gibt.

Tiefere Pfade (`[[Projekte/Haus/Küche]]`) funktionieren genauso: **Haus** führt zur Seite oder zum Ordner `Projekte/Haus`. Der Teil unter dem Mauszeiger ist unterstrichen, auf dem Telefon der Teil unter deinem Finger — tippe einfach darauf. Ein Rechtsklick (auf dem Telefon langes Drücken) auf einen Teil öffnet sein Menü: **Öffnen** (bei einem Ordner **Ordner anzeigen**, bei einer fehlenden Seite **Seite erstellen**), **Im Seitenbereich öffnen** und **Link kopieren** (bei einem Ordner **Ordnerpfad kopieren**, z. B. `Projekte/Haus/` für den Filter `path:` in einer [[Abfragen|Abfrage]]; ein Name mit Leerzeichen wird in Anführungszeichen kopiert: `"Projekte/Mein Haus/"`).

Ein Link mit eigenem Text (`[[Firma/Max Mustermann|Max]]`) bleibt ein einziger Link. Während du einen Block bearbeitest, siehst du die einfache Link-Schreibweise, und die Datei ändert sich nicht. Links in Abfrageergebnissen, Tabellen, eingebetteten Seiten, Eigenschaften, **Aufgaben** und Rückverweisen funktionieren genauso. Mit der Tastatur: Setz im Block, den du bearbeitest, den Cursor auf einen Teil des Links und drück **Alt+Enter** (**Alt+Shift+Enter** öffnet ihn im Seitenbereich). Screenreader (TalkBack, Orca, NVDA) erkennen jeden Teil — und jeden Link im Text — als eigenen Link.

## Einbetten
Ein Ausrufezeichen vor einem Link fügt statt des Links den Inhalt ein:
- `![[Seite]]` — die ganze Seite, `![[Seite#Überschrift]]` — ein Abschnitt,
- `!((id))` — ein einzelner Block,
- `![[foto.png]]`, `![[dokument.pdf]]` — Anhänge.

Ein eingebettetes Fragment zeigt den aktuellen Text seiner Quelle; ändern kannst du ihn an der Quelle.

## Bilder aus dem Internet
Ein Bild von einer Webadresse fügst du wie in jedem Markdown ein: `![Beschreibung](https://example.com/katze.jpg)` (`![[https://example.com/katze.jpg]]` geht auch). Am einfachsten geht es mit dem `/`-Befehl → **Picture from the internet…**: Füge die Adresse ein, und die Option **Im Notizbuch speichern** lädt sofort eine Kopie herunter.

- **Erst fragen.** Normalerweise siehst du anstelle des Bildes den Namen der Website, von der es stammt, und eine Schaltfläche **Anzeigen**. Brulion lädt nichts herunter, bevor du darauf klickst, daher verrät allein das Öffnen einer Notiz aus einem Import oder aus der Synchronisierung keiner Website, dass du sie liest. Unter **Einstellungen → Editor** kannst du **Bilder aus dem Internet ohne Nachfrage anzeigen** einschalten. Auch dann warten Bilder aus deinem Heimnetz (z. B. von einem NAS unter `192.168.…` oder `nas.local`, vom Router `fritz.box`, von einer Tailscale-Adresse `100.…` oder von `localhost`) auf **Anzeigen**, und wenn du die Option ausschaltest, werden die Downloads gestoppt, die sie gestartet hat.
- **Cache.** Ein einmal heruntergeladenes Bild bleibt auf diesem Gerät (bis zu 200 MB; die am längsten nicht angesehenen fallen zuerst heraus) und erscheint auch ohne Netzwerk. In die Datei der Notiz wird nichts geschrieben. In der Browserversion fasst der Cache 50 MB und verschwindet, wenn du den Tab schließt — speichere ein Bild, das bleiben soll, im Notizbuch.
- **Vergrößern.** Ein Klick (Tippen) auf ein angezeigtes Bild öffnet es im ganzen Fenster, wie einen Anhang: an das Fenster angepasst, und ein weiterer Klick oder die Lupen-Schaltfläche zeigt es in seiner echten Größe, in der du es mit dem Finger oder der Maus verschiebst. Die Leiste zeigt, woher es stammt, und hat **Im Notizbuch speichern**, das Menü **⋯** und **Schließen** (oder `Esc`, auf Android die **Zurück**-Geste).
- **Im Notizbuch speichern** — eine Schaltfläche neben dem Bild, in der vergrößerten Ansicht, oder ein Eintrag im Menü, das du mit einem Rechtsklick oder langem Drücken auf ein angezeigtes Bild öffnest (oben im Menü steht, von welcher Website es stammt). Die Kopie kommt in den Anhangsordner, und der Link zeigt dann auf sie: `![Beschreibung](assets/katze.jpg)`. Ein solches Bild funktioniert offline, wird mit deinen Notizen synchronisiert und verschwindet nicht, wenn die Website es entfernt. Die Änderung machst du mit `Ctrl+Z` rückgängig. Die Befehlspalette (Ctrl+K) hat **Bilder aus dem Internet im Notizbuch speichern**, also alle Bilder der aktuellen Seite auf einmal — im Journal die des Tages, den du gerade bearbeitest (meist heute).
- Das Bildmenü hat außerdem **Bild ansehen**, **Im Browser öffnen** und **Bildadresse kopieren**.
- **Einfügen.** Wählst du im Webbrowser **Bildadresse kopieren** und fügst sie in eine Notiz ein (`Ctrl+V`), wird die reine Adresse eingefügt, und Brulion bietet **Im Notizbuch speichern** an: Die Adresse wird zu einem Bild, und seine Kopie kommt in den Anhangsordner. Fügst du einen Teil einer Webseite mit Bildern ein, werden die Bilder mit ihren Adressen eingefügt, und Brulion bietet an, alle im Notizbuch zu speichern. Heruntergeladen wird erst, wenn du es auswählst. **Bild kopieren** im Webbrowser wird sofort als Anhang eingefügt.
- **Export.** Der Export nach HTML und für Pandoc fragt, was mit Bildern aus dem Internet geschehen soll: **Adressen behalten** (die Bilder erscheinen nur mit Netzwerkzugang) oder **Kopien einbinden** (Brulion nimmt die Kopien aus dem Cache und lädt fehlende vorher herunter — außer Bildern aus deinem Heimnetz —, und ein Bild, das sich nicht herunterladen lässt, bleibt eine Adresse). Siehe [[Import und Export#Export|Export]].
- Brulion lädt nur `http://`- und `https://`-Adressen herunter, höchstens 20 MB, und prüft, ob es wirklich ein Bild ist (eine Anmeldeseite oder ein Fehler wird nicht angezeigt). Es sendet keine Cookies, keinen App-Namen und keine Gerätesprache und lehnt eine Weiterleitung aus dem Internet in dein Heimnetz ab. Klappt es nicht, siehst du anstelle des Bildes den Grund und eine Schaltfläche **Erneut versuchen**.
- In der Browserversion lassen viele Websites nicht zu, dass andere Websites ihre Bilder herunterladen (CORS) — lade das Bild dann auf einem Computer oder Telefon herunter, und die Kopie kommt ins Notizbuch. Ein unter einer `https://`-Adresse geöffnetes Brulion kann auch kein Bild von einer `http://`-Adresse herunterladen (der Browser erlaubt es nicht); in beiden Fällen siehst du anstelle des Bildes, warum. Seinen Namen und seine Sprache sendet der Browser ohnehin von selbst.

## Blockverweise
Um auf einen Block zu verweisen, gib `((` ein und fang an, seinen Inhalt zu tippen — Brulion gibt dem Block eine ID, also die Endung ` ^abc123`. Der Verweis `((abc123))` funktioniert im ganzen Notizbuch, daher macht es nichts kaputt, wenn du den Block auf eine andere Seite verschiebst. Der Link `[[Seite#^abc123]]` zeigt den Namen der Seite und den Anfang des Blocktexts.

## Einen Link zu einem Block oder einer Überschrift kopieren
Das Blockmenü hat einen Eintrag **Link kopieren**, der einen Link in die Zwischenablage legt — den fügst du dann in eine beliebige Notiz ein:
- **Blockverweis** — `((abc123))`: funktioniert im ganzen Notizbuch und zeigt den Text des Blocks,
- **Link zum Block** — `[[Seite#^abc123]]`: versteht auch Obsidian,
- **Link zur Überschrift** (nur bei Überschriften) — `[[Seite#Überschrift]]`: ändert die Datei nicht,
- **Einbettung** — `!((abc123))`, bei einer Überschrift `![[Seite#Überschrift]]`, also der ganze Abschnitt.

Das Blockmenü öffnest du mit einem Rechtsklick auf einen beliebigen Block (Text, Überschrift, Code, Tabelle, Zitat), durch langes Drücken auf den Aufzählungspunkt oder die Nummer des Listenpunkts und auf dem Telefon mit der Schaltfläche **Mehr** (⋯) in der Leiste über der Tastatur, während du einen Block oder eine Tabellenzelle bearbeitest. Mit der Tastatur kopiert **Ctrl+Shift+C** einen Verweis auf den bearbeiteten oder ausgewählten Block. Die Befehlspalette (Ctrl+K) hat „Link zur Seite kopieren“, „Blockverweis kopieren“, „Link zum Block kopieren“ und „Link zur Überschrift kopieren“ — für die Überschrift, unter der der Cursor steht. Im Seitenbereich kopiert auf dem Tab **Gliederung** ein Rechtsklick oder langes Drücken auf eine Überschrift einen Link zu ihr oder ihre Einbettung. Nach jedem Kopieren zeigt Brulion, was es kopiert hat.

- Ein Verweis, ein Link zu einem Block und ein eingebetteter Block fügen dem Block eine ID hinzu (` ^abc123`), falls er noch keine hatte — das ist eine Änderung, die Ctrl+Z rückgängig macht. Eine Logseq-ID (`id::`) wird unverändert verwendet.
- Ein Link zu einer Überschrift fügt nichts hinzu, führt aber nicht mehr zu seinem Ziel, wenn du den Text der Überschrift änderst. Ein Blockverweis übersteht sowohl eine Änderung der Überschrift als auch das Verschieben des Blocks.
- In einem Link zu einer Überschrift fallen Formatierung, die Rautezeichen von Tags und Zeichen weg, die Links stören (`#`, `|`, `^`, `:`, eckige Klammern): Aus „Plan: **September** #arbeit“ wird `[[Seite#Plan September arbeit]]`. Groß-/Kleinschreibung und Akzente spielen bei der Suche nach der Überschrift keine Rolle.
- Haben zwei Überschriften auf einer Seite denselben Text, kopiert Brulion wie Obsidian einen Pfad: `[[Seite#Kapitel#Überschrift]]`; wiederholt sich auch dieser, einen Link zum Block.
- Der Name der Seite in einem Link ist ihr Titel und, wenn mehrere Seiten denselben Titel haben, der kürzeste Pfad, der sie unterscheidet (`[[Projekte/Haus#^abc123]]`). „Link kopieren“ im Seitenmenü und im Ordnerbaum sowie `brulion-cli block link` benennen eine Seite genauso. Ein Journaltag heißt wie seine Datei: `[[2026-10-22#^abc123]]`.
- In dieser Dokumentation werden keine Blocklinks erstellt, weil sie ihre Seiten ändern würden; Links zu Überschriften und Seiten funktionieren.

Ein Klick auf einen Link zu einem Block oder einer Überschrift scrollt die Seite zum Ziel, wählt es aus und hebt es kurz hervor — auch wenn das Ziel auf derselben Seite oder im selben Journaltag liegt. Fehlt das Ziel, sagt Brulion das. Ein Link zu einem Block, der auf eine andere Seite verschoben wurde, öffnet die Seite, auf der der Block jetzt steht.

## Umbenennen und verschieben
Benennst du eine Seite um (F2), werden die Links zu ihr und die Tags, die sie benennen, in allen anderen Notizen angepasst. Dasselbe gilt, wenn du eine Seite, einen Anhang oder einen ganzen Ordner verschiebst („Verschieben nach…“, Ziehen im Ordnerbaum, ein Schrägstrich im neuen Namen im Umbenennen-Dialog): Jeder Link und jeder Tag führt weiterhin zur selben Seite, und der Verschieben-Dialog (und der Hinweis beim Ziehen) sagt dir vorher, wie viele davon sich ändern.
- Ein Link nur mit dem Namen bleibt, solange er auf diese Seite zeigt: `[[Haus]]` ändert sich nicht, wenn du die einzige Seite „Haus“ verschiebst.
- Würde der Name nach dem Verschieben auf eine andere Seite zeigen (z. B. weil das Notizbuch ein zweites „Haus“ mit kürzerem Pfad hat), bekommt der Link den kürzesten eindeutigen Pfad: `[[Projekte/Haus]]`. Tags ebenso: `#haus` → `#Projekte/Haus`.
- Links mit Pfad folgen der Seite: `[[Projekte/Haus]]` → `[[Archiv/Haus]]`; ebenso Bilder und Dateien aus einem verschobenen Ordner: `![[Projekte/plan.png]]`.
- [[Abfragen|Abfragen]] folgen Seiten und Ordnern ebenfalls: `ref:Haus`, `[[Haus]]`, `page:Haus`, `tag:haus` und `path:Projekte/` bekommen den neuen Namen oder Pfad (`path:Archiv/Projekte/`) und finden weiterhin dasselbe. Gehört der neue Name auch einer anderen Seite, bekommt `page:` eine Schreibweise, die nur auf eine von ihnen zeigt: Benennst du „Haus“ in „Wohnung“ um, während es schon eine Seite `Archiv/Wohnung` gibt, wird `page:Haus` zu `page:Wohnung.md` und `page:Wohnung` zu `page:Archiv/Wohnung`. `page:` mit einem Sternchen, `page:this` und ein Name, der mehrere Seiten zugleich meint (zwei Seiten „Haus“), bleiben unverändert. Der Umbenennen-Dialog zählt sie zusammen mit Links und Tags.
- Überschrift, Block und Beschriftung bleiben: `[[Haus#Küche|Küche]]` → `[[Projekte/Haus#Küche|Küche]]`.

Auch die `[[`-Vorschläge fügen einen Pfad ein, wenn es zur gewählten Seite in einem anderen Ordner eine gleichnamige Seite gibt. Mit dem Seitenverlauf und dem Papierkorb machst du Fehler rückgängig, und die Meldung nach dem Verschieben hat „Rückgängig“.

## Graph
Die Ansicht **Graph** zeichnet Seiten und Journaltage als Netz von Verbindungen: das ganze Notizbuch oder die Umgebung einer Seite (Tiefe 1–2). Ein Tag, der eine Seite benennt, ist mit ihr verbunden wie ein Link. Schalter blenden Tags ohne Seite, fehlende Seiten, Journale und Vorlagen aus.

Der Graph ordnet sich im Hintergrund an — du kannst ihn sofort verschieben, zoomen und Seiten ziehen, auch auf dem Telefon. Mit der Einstellung **Bewegung reduzieren** entfaltet sich der Graph nicht auf dem Bildschirm: Stattdessen dreht sich kurz ein Ladesymbol, und dann erscheint das fertige Layout.

Weiter: [[Tags und Eigenschaften|Tags und Eigenschaften]].
