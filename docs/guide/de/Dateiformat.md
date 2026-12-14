---
tags: [dokumentation]
brulion: document
---
# Dateiformat

Brulion hat kein eigenes Format. Es ist CommonMark mit den GFM-Erweiterungen (Tabellen, Aufgabenlisten, Durchstreichen) plus ein paar Erweiterungen, die mit Obsidian (dem Tasks-Plugin) kompatibel und in Logseq lesbar sind. Alles, was Brulion speichert, lässt sich in jedem Texteditor lesen.

## Ordnerstruktur
```
brulion/
  journals/2026-10-14.md    Journaltage
  Projekte/Zuhause.md       Seiten (Ordner = Namensräume)
  assets/                   Anhänge
  templates/                Vorlagen (journal.md = ein neuer Tag)
  .brulion/config.json      Einstellungen, die alle Geräte teilen
  .trash/                   Papierkorb
```

- Der Titel einer Seite ist der Dateiname ohne `.md`.
- Namen, die sich nur in der Groß- und Kleinschreibung unterscheiden, sind eine Seite — Brulion legt nie solche Zwillinge an.
- Auf dem Computer und auf Android liegen die Arbeitsdaten des Geräts (App-Sperre, Versionsverlauf, Spuren der Synchronisierung, der Index) außerhalb des Ordners, in den privaten Daten der App — unter Linux `~/.local/share/Brulion/Brulion/vaults/<id>`, unter Windows `%LOCALAPPDATA%\Brulion\Brulion\vaults\<id>`, unter macOS `~/Library/Application Support/Brulion/Brulion/vaults/<id>` und auf Android unter `<app data>/vaults/<id>` (ausgeschlossen von Android-Backup und Geräteübertragung) —, sodass keine Synchronisierung sie überträgt. Auf dem Computer nutzen die App und `brulion-cli` denselben Ort, sodass jedes die Versionen zeigt, die das andere gespeichert hat. Frühere Versionen der App legten diese Daten in `.brulion/state/` des Notizbuchs ab: Brulion verschiebt sie beim nächsten Öffnen des Notizbuchs.
- In der Browserversion liegen diese Daten in `.brulion/state/` des Notizbuchs. Brulions eigene Synchronisierung überspringt `.brulion/state/`, und mit Syncthing lässt die empfohlene `.stignore`-Datei eventuelle ältere oder temporäre Dateien auf dem Gerät.
- Dazu gehört ein fertiger Index des Notizbuchs (`index-cache.bin`), mit dem sich ein großes Notizbuch beim nächsten Mal schneller öffnet. Du kannst ihn gefahrlos löschen — Brulion baut ihn neu auf.
- `.brulion/`, `.trash/`, `.git/`, `.obsidian/`, `logseq/` und die temporären Dateien der Synchronisierung werden übersprungen.

## Syntax auf einen Blick
| Schreibweise | Bedeutung |
|---|---|
| `[[Seite]]`, `![[Seite]]` | Link, Einbettung |
| `((id))`, ` ^id` | Blockverweis, Block-ID |
| `#tag`, `#[[zwei Wörter]]` | Tag |
| `- [ ]`, `- [x]` | Aufgabe |
| `📅 ⏳ 🛫 ✅ ➕` | Datumsangaben einer Aufgabe |
| `🔁 every week` | Wiederholung |
| `⏰ YYYY-MM-DD HH:MM`, `⏰!` | Erinnerung, Alarm |
| `key:: value` | Blockeigenschaft |
| `> [!tip] Titel` | Callout |
| doppeltes `=` um den Text, `%%Kommentar%%` | Hervorhebung, versteckter Kommentar |
| `<mark style="background: #FF5582A6;">Text</mark>`, `<mark class="hltr-red">` | farbige Hervorhebung (wie beim Highlightr-Plugin für Obsidian; siehe [[Dokument und Gliederung#Farbige Hervorhebungen|Farbige Hervorhebungen]]) |
| `icon: 🚀`, `banner: "![[Bild.jpg]]"`, `banner_y: 0.3` | Seitensymbol und Titelbild (wie bei Iconize und Banners; siehe [[Tags und Eigenschaften#Seitensymbol und Titelbild|Seitensymbol und Titelbild]]) |
| ein Block mit der Sprache `calc` oder `query` | Berechnung, Abfrage |
| `$…$`, `$$…$$`, ein Block mit der Sprache `math` | mathematische Formel (LaTeX) |
| ein Block mit der Sprache `mermaid` | Mermaid-Diagramm (siehe [[Diagramme]]) |
| ein Block mit der Sprache `chart` | ein Diagramm aus einer Tabelle, einem `calc`-Block oder einer Abfrage (siehe [[Tabellen und Diagramme]]) |
| eine Zelle, die mit `=` beginnt | eine Formel in einer Tabelle |
| `![[Datei.pdf]]`, `![[Datei.pdf#page=3]]`, `[[Datei.pdf#page=3]]` | eine Miniatur der ersten (dritten) Seite eines PDFs, ein Link, der den PDF-Betrachter auf dieser Seite öffnet — Schreibweise wie in Obsidian (siehe [[Dokument und Gliederung#PDFs|PDFs]]) |
| `![[Aufnahme.m4a]]`, `![[Video.mp4#t=83]]`, `[[Vorlesung.mp3#t=1:23]]` | ein Player für Ton oder Video (ab diesem Zeitpunkt), ein Link, der die Player-Ansicht an diesem Zeitpunkt öffnet — die Zeit wie in Webbrowsern und Obsidian (siehe [[Audio, Video und Sprachnotizen]]); eine Sprachnotiz ist `Aufnahme 2026-11-20 18.30.m4a` im Anhangsordner, ihr Transkript ein Block direkt darunter |
| `![[Zeichnung ….svg]]` | eine Zeichnung (siehe [[Zeichnungen]]): ein SVG-Bild mit einer Excalidraw-Szene darin; die Szene enthält auch das Papier (`brulionBackground`), die Hintergrundfarbe (`viewBackgroundColor`), einen hellen oder dunklen Hintergrund (`brulionTheme`: `light`, `dark`, ohne Schlüssel — wie das Design) und die Unterlage — ein Bild oder eine PDF-Seite unter der Schrift: ein gesperrtes `image`-Element ganz unten mit `customData.brulionBackdrop` (`path` — der Pfad der Datei im Notizbuch, `page` — die PDF-Seite, 0 bei einem Bild), sein Bild in der Szene (`files`) und im SVG selbst |
| `![[Skizze.excalidraw]]`, `*.excalidraw.md` | eine Zeichnung des Excalidraw-Plugins für Obsidian (Frontmatter `excalidraw-plugin`, die Szene im Block `## Drawing`: `compressed-json` oder `json`) oder eine `.excalidraw`-Datei — Brulion bearbeitet sie und speichert sie im selben Format; dabei ändert es nur die Szene und die Einträge geänderter Texte |
| `Plan.canvas`, `[[Plan.canvas]]` | ein Canvas (siehe [[Canvas]]) im offenen Format JSON Canvas, so wie Obsidian Canvas es schreibt: Text-, Datei-, Link- und Gruppenkarten mit ihrer Position, Größe und Farbe (`1`–`6` oder `#rrggbb`) und die Linien zwischen ihnen; Schlüssel, die Brulion nicht kennt, bleiben in der Datei |

Dateien enthalten nie Datumsangaben in Worten („morgen“) — nur `YYYY-MM-DD` und `HH:MM`. HTML in einer Notiz wird als Text angezeigt und nie ausgeführt — außer den `<mark>`-Tags farbiger Hervorhebungen, denen Brulion nur die Farbe entnimmt (immer eine der Farben seiner eigenen Palette).

## Was unverändert bleibt
Brulion schreibt nur neu, was du geändert hast: Der Rest der Datei, einschließlich Zeilenenden und Formatierung, bleibt Byte für Byte gleich. Deshalb bleiben Diffs in einer Versionsverwaltung klein.

Die vollständige Spezifikation für Entwickler: `docs/SYNTAX.md` im Repository. Ein Überblick über die Funktionen: [[Inhalt|Inhalt]].
