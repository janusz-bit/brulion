---
tags: [dokumentation]
brulion: document
---
# Tags und Eigenschaften

## Tags
Ein Tag beginnt mit `#`: `#projekt`, `#projekt/haus` (verschachtelt), `#[[zu lesen]]` (mit Leerzeichen). Ein Tag kann Buchstaben (auch Umlaute und Buchstaben mit Akzenten), Ziffern, `_`, `-` und `/` enthalten, aber nicht nur aus Ziffern bestehen (`#1` ist kein Tag). Auch eine Überschrift `# Titel` ist kein Tag. Groß-/Kleinschreibung spielt keine Rolle.

Tags funktionieren überall in einer Notiz und auch im Frontmatter der Seite: `tags: [dokumentation, hilfe]`. Die Ansicht **Tags** in der Seitenleiste listet alle Tags mit der Anzahl ihrer Verwendungen. Der Filter `tag:projekt` in [[Abfragen|Abfragen]] erfasst auch `projekt/haus`.

## Ein Tag ist ein Link zu einer Seite
Ein Tag benennt eine Seite, wie in Logseq: Ein Klick auf `#arbeit` öffnet die Seite „arbeit“. Gibt es sie noch nicht, öffnet sie sich leer und wird angelegt, sobald du etwas schreibst — ein verschachtelter Tag `#arbeit/berichte` kommt in den Ordner `arbeit`, und ein Tag mit einem Datum (`#2026-10-13`) öffnet diesen Journaltag. Ein Tag findet seine Seite genauso wie ein [[Links und Rückverweise|Link]], der im obersten Ordner des Notizbuchs steht: über den vollständigen Pfad (`#Projekte/Haus`), über den Namen (bei mehreren gleichnamigen Seiten die mit dem kürzesten Pfad) oder über einen Alias. Groß-/Kleinschreibung zählt nicht, Akzente und Umlaute schon: `#cafe` ist nicht `Café`, `#bucher` nicht `Bücher`.

- Ein **verschachtelter Tag** ist eine einzige Markierung, aber jeder seiner Teile lässt sich einzeln anklicken: In `#arbeit/berichte` öffnet ein Klick auf `#arbeit` den Tag `arbeit` und ein Klick auf `berichte` den ganzen Tag `arbeit/berichte`.
- **Rückverweise** unter einer Seite zeigen die Blöcke mit ihrem Tag neben den Blöcken, die auf sie verlinken, und Seiten, die als Ganzes getaggt sind (im Frontmatter), als „ganze Seite“. Unter-Tags (`#arbeit/berichte`) sind eigene Seiten.
- Die **Tag-Übersicht** — alles, was den Tag trägt, Unter-Tags eingeschlossen — findest du unter der Schaltfläche **#** neben dem Seitentitel („Tag-Übersicht“) und in der Ansicht **Tags** (die Schaltfläche am Ende einer Zeile; die Zeile selbst öffnet die Seite). „Aufgaben mit diesem Tag“ steht im Seitenmenü **⋯**, die Unter-Tags stehen unter dem Seitentitel.
- **Benennst du eine Seite um**, werden auch die Tags korrigiert, die sie benennen (`#alt` → `#Neu` oder `#[[Neuer Name]]`), auch in `tags::` und im Frontmatter der Seite; Unter-Tags bleiben unverändert. Ebenso die Filter `tag:alt` und `#alt` in [[Abfragen|Abfragen]] (`tag:alt/x` bleibt).
- Nachdem du `#` eingegeben hast, zeigen die Vorschläge Tags und Seiten; einen Namen mit Leerzeichen oder mit Zeichen, die in einem Tag nicht stehen dürfen, schreibt Brulion als `#[[Max Mustermann]]`.
- **Tag-Menü** — ein Rechtsklick auf einen Tag (auf dem Telefon langes Drücken): „Tag-Seite öffnen“, „Im Seitenbereich öffnen“, „Tag-Übersicht“, „Aufgaben mit diesem Tag“, „Tag kopieren“.
- In der Ansicht **Aufgaben** filtert ein Klick auf einen Tag die Liste; Ctrl+Klick öffnet seine Seite, und ein Rechtsklick (auf dem Telefon langes Drücken) öffnet das Tag-Menü mit „Nach Tag filtern“ ganz oben.

Diese Seite hat den Tag #dokumentation — klick ihn an, um seine Seite zu sehen und darunter alles, was diesen Tag trägt.

## Seiteneigenschaften
Ganz am Anfang einer Datei kann ein YAML-Kopf (Frontmatter) stehen:

```
---
tags: [projekt]
aliases: [Renovierung]
status: in Arbeit
brulion: outline
---
```

- `tags` — Tags der ganzen Seite,
- `aliases` — weitere Namen, unter denen die Seite auf Links reagiert,
- `brulion` — der Modus der Notiz ([[Dokument und Gliederung|Dokument oder Gliederung]]),
- `icon`, `banner`, `banner_y` — [[#Seitensymbol und Titelbild|Seitensymbol und Titelbild]],
- beliebige eigene Schlüssel, z. B. `status` — Brulion zeigt sie im Bereich **Eigenschaften** über dem Inhalt.

Andere Apps sehen dieselben Einträge als gewöhnliche Eigenschaften. Statt mit dem YAML-Kopf kannst du eine Seite auch mit `key:: value`-Zeilen beginnen (im Stil von Logseq).

### Bearbeiten im Eigenschaftenbereich
Eigenschaften änderst du, ohne YAML zu schreiben: Klick auf die Überschrift **Eigenschaften** über dem Inhalt, um den Bereich aufzuklappen (er bleibt aufgeklappt, bis du ihn wieder einklappst). Jede Eigenschaft bekommt ein Feld passend zum Typ ihres Werts:

- **Text** — klick auf den Wert, um ihn zu ändern; Links wie `[[Seite]]` und `#tags` im Text funktionieren. Gib `[[` ein, und Brulion schlägt Seiten vor,
- **Zahl** — akzeptiert auch „3,5“ und „1 200“ (und schreibt `3.5` und `1200`),
- **Kontrollkästchen** — `true` oder `false`, ein einziger Klick,
- **Datum** und **Datum und Uhrzeit** — ein Fenster mit einem Kalender; du kannst „morgen“ oder „Freitag 9:00“ eingeben,
- **Liste**, **Tags** und **Aliasse** — Chips; „+“ fügt einen weiteren hinzu (Enter oder ein Komma), Backspace in einem leeren Feld entfernt den letzten. Am Computer entfernst du einen Chip mit seinem ×, auf dem Telefon über sein Menü: Drück lange auf den Chip (bei einem gewöhnlichen Listeneintrag oder Alias genügt ein Tippen) und wähle **Entfernen** — wie bei den Chips unter dem Seitentitel. Ein Tag und eine `[[Seite]]` öffnen beim Tippen ihre Seite.

Den Typ musst du nicht festlegen: Brulion erkennt ihn am Wert, und ein leerer Wert bekommt den Typ, den dieser Schlüssel auf anderen Seiten des Notizbuchs am häufigsten hat.

Eine neue Eigenschaft fügst du mit der Schaltfläche **Eigenschaft hinzufügen** unten im Bereich, im Seitenmenü oder mit **Ctrl+;** hinzu (auch auf einer Seite, die noch keine Eigenschaften hat). Die Vorschläge zeigen die im ganzen Notizbuch verwendeten Schlüssel und auf wie vielen Seiten sie vorkommen. Einen Schlüssel, den die Seite schon hat, kannst du nicht ein zweites Mal hinzufügen (auch nicht in anderer Groß-/Kleinschreibung) — Brulion sagt dir, dass es diese Eigenschaft schon gibt, und ihr Wert bleibt unverändert. Das Typsymbol neben einer Eigenschaft (oder ein Rechtsklick, auf dem Telefon langes Drücken) öffnet ein Menü: **Typ** (den Typ ändern — lässt sich der Wert nicht umwandeln, wird er geleert, und du kannst das rückgängig machen), **Umbenennen**, **Wert kopieren** und **Entfernen**. Jede Änderung lässt sich rückgängig machen (Ctrl+Z oder „Rückgängig“ in der Meldung).

Tastatur im Bereich: Die Pfeiltasten ↑ und ↓ wechseln zwischen den Eigenschaften, → oder Enter ändert den Wert, ← oder F2 benennt um, Delete löscht, Alt+↓ springt zum ersten Block, Esc kehrt zum Editor zurück.

Brulion ändert nur diese eine Eigenschaft — der Rest des Kopfs (Kommentare, Reihenfolge, Anführungszeichen, Zeilenenden) bleibt, wie er war. Das funktioniert in einem YAML-Kopf genauso wie in `key:: value`-Zeilen; in Letzteren darf ein Schlüssel nur die Buchstaben a–z, Ziffern, `-` und `_` enthalten. Einen Kopf, der sich in Feldern nicht sicher ändern lässt (zum Beispiel einen eingerückten), zeigt der Bereich nur zum Lesen an — du änderst ihn mit der Schaltfläche **Als Text bearbeiten**. Das Menü einer Eigenschaft, mit der die Felder nicht zurechtkommen (zum Beispiel einer verschachtelten Map), hat denselben Befehl. Ein Wert, den du in einem Feld öffnest und nicht änderst, wird genau so gespeichert, wie er war.

### Eigenschaften in Abfragen und Tabellen
[[Abfragen|Abfragen]] filtern nach Eigenschaften mit zwei Doppelpunkten: `status::"in Arbeit"`, `kosten::>100`, `due::this-week`, `verantwortlich::[[Max Mustermann]]`, `due::none`. Die eigenen `key:: value`-Zeilen eines Blocks gelten für ihn und die Blöcke darunter, daher findet `type:tasks phase::einkauf` die Aufgaben einer Seite oder Liste mit `phase:: einkauf`. Eine Abfrage mit `view:table` zeigt Eigenschaften als Spalten, die du direkt dort bearbeiten kannst — Brulion schreibt sie genauso wie der Eigenschaftenbereich: Nur diese Eigenschaft ändert sich, und ihr Typ bleibt erhalten —, und mit `view:board` verschiebst du eine Seite von einem `status` in einen anderen, indem du ihre Karte ziehst.

### Tags und Aliasse im Seitenkopf
Die Tags und Aliasse einer Seite stehen auch unter ihrem Titel. Ein Rechtsklick auf einen Chip (auf dem Telefon langes Drücken) öffnet ein Menü: Einen Tag kannst du öffnen oder von dieser Seite entfernen, einen Alias kopieren oder entfernen. Die Schaltfläche „+“ am Ende fügt einen Tag oder Alias hinzu, ohne den Bereich zu öffnen. Solange der Bereich **Eigenschaften** aufgeklappt ist, werden diese Chips unter dem Titel nicht angezeigt — dieselben Tags und Aliasse (mit „+“, am Computer auch mit ×, auf dem Telefon mit demselben Chip-Menü) stehen dann direkt darunter im Bereich; sobald du ihn einklappst, sind sie wieder da.

## Seitensymbol und Titelbild
Eine Seite kann ein **Symbol** haben — ein Emoji oder eines der Symbole der App — und ein **Titelbild**, also ein Bild oben auf der Seite. Du legst sie im Seitenmenü **⋯** fest: **Symbol hinzufügen…** und **Titelbild hinzufügen…** (später „Symbol ändern…“ bzw. „Titelbild ändern…“). Das Symbol kannst du auch ändern, indem du es neben dem Titel anklickst.

- **Symbol**: Gib ein beliebiges Emoji ein oder füge es ein (auf dem Telefon über die Emoji-Tastatur), wähle eines der beliebten oder ein Symbol der App. Es erscheint vor dem Titel, im Ordnerbaum der Seitenleiste, in den Favoriten und zuletzt verwendeten Seiten, in **Alle Seiten**, im Schnellwechsler (Ctrl+O) und vor jedem Link auf diese Seite.
- **Titelbild**: Wähle ein Bild aus dem Notizbuch (Miniaturen mit einer Suche nach Namen), **Aus Datei…** (das Bild kommt in den Anhangsordner) oder gib die Adresse eines Bildes im Internet an. Ein Bild aus dem Internet lädt Brulion erst herunter, wenn du auf dem Titelbild auf **Anzeigen** klickst (oder wenn du solche Bilder in den Einstellungen ohne Nachfrage erlaubst), und behält es auf diesem Gerät. Mit der Schaltfläche **Neu positionieren** auf dem Titelbild ziehst du das Bild nach oben oder unten, damit sein wichtigerer Teil zu sehen ist; **Position speichern** merkt sich das.

Beides sind gewöhnliche Seiteneigenschaften, sie wandern also mit der Datei auf andere Geräte und in andere Apps — in den Schlüsseln, die die Obsidian-Plugins Iconize und Banners sowie Logseq lesen:

```
---
icon: 🚀
banner: "![[berge.jpg]]"
banner_y: 0.3
---
```

Ein Symbol der App wird wie in Iconize gespeichert, z. B. `icon: LiBookOpen`. Entfernst du das Symbol oder das Titelbild in seinem Fenster, verschwinden diese Schlüssel (beim Titelbild zusammen mit `banner_y`); den Rest des Kopfs lässt Brulion unverändert. Jede Änderung lässt sich rückgängig machen.

## Blockeigenschaften
Im Stil von Logseq/Dataview: eine `key:: value`-Zeile direkt in einem Block.

Voraussichtliche Kosten:: 1200 €

Eine Liste von Werten, die als Links oder Tags geschrieben sind (`autor:: [[Max]], [[Anna]]`), versteht Brulion als Liste. Numerische Seiteneigenschaften kannst du auch als Variablen in [[Berechnungen|Berechnungen]] verwenden.

## Nach Eigenschaften suchen
Werte von Eigenschaften sind Teil des Blocktexts, daher findest du sie mit einer gewöhnlichen Suche und in Abfragen mit einem Textfilter.
