---
tags: [dokumentation]
aliases: [Mermaid, Mermaid-Diagramme, Flussdiagramme, Diagrams]
brulion: document
---
# Diagramme

Ein Flussdiagramm, den Ablauf eines Gesprächs zwischen Menschen oder Programmen oder ein Kreisdiagramm kannst du in einer Notiz als Text schreiben, in der Syntax von [Mermaid](https://mermaid.js.org) — derselben, die Obsidian, GitHub und GitLab kennen. Brulion zeichnet daraus sofort ein Diagramm, in den Farben des Designs, hell oder dunkel. Die Datei enthält nur den Quelltext, die Notiz bleibt also reines Markdown.

Brulion zeichnet Diagramme selbst, ohne Internet und ohne irgendetwas aus der Notiz auszuführen. Deshalb ist ein Diagramm aus einer Notiz, die über die Synchronisierung oder einen Import gekommen ist, sicher: Links und `click`-Befehle werden übergangen, und Stile akzeptieren nur Farben, Linienstärken und gestrichelte Linien.

## Ein Diagramm einfügen
Tippe `/Diagramm` am Anfang eines Blocks — es erscheint ein kleines Diagramm, das du umarbeiten kannst. Du kannst den Block auch selbst schreiben:

```mermaid
flowchart LR
    A[Idee] --> B{Lohnt es sich?}
    B -->|Ja| C[Machen]
    B -->|Nein| D([Aufschieben])
    C -.-> E[(Notizen)]
```

Klick auf das Diagramm, um seinen Quelltext zu sehen und zu korrigieren — das geänderte Diagramm erscheint direkt darunter. Wenn etwas nicht stimmt, zeigt Brulion den Quelltext und darunter die Zeile mit dem Fehler. Ein Diagramm, das breiter als die Spalte der Notiz ist, wird verkleinert, und wenn es dadurch zu klein zum Lesen würde, ziehst du es mit dem Finger oder der Maus seitwärts.

## Flussdiagramme
Die erste Zeile ist `flowchart` (oder `graph`) und die Richtung: `TD` — von oben nach unten, `LR` — von links nach rechts, `BT` und `RL` — andersherum.

```mermaid
flowchart TD
    start([Aufwachen]) --> kaffee[[Kaffee]]
    kaffee --> wetter{Regnet es?}
    wetter -->|Ja| schirm[/Schirm mitnehmen/]
    wetter -->|Nein| rad((Fahrrad))
    schirm & rad --> arbeit[(Arbeit)]
```

**Formen der Knoten:** `A[Rechteck]`, `A(abgerundet)`, `A([Stadion])`, `A[[Unterprogramm]]`, `A[(Datenbank)]`, `A((Kreis))`, `A(((Doppelkreis)))`, `A>Fahne]`, `A{Raute}`, `A{{Sechseck}}`, `A[/Parallelogramm/]`, `A[\umgekehrt\]`, `A[/Trapez\]`, `A[\umgekehrtes Trapez/]`. Text mit Klammern oder einem Semikolon setzt du in Anführungszeichen: `A["Phase 1 (Probe)"]`; `<br>` bricht eine Zeile um.

**Verbindungen:** `-->` Pfeil, `---` Linie, `-.->` gepunktet, `A ==> B` dick, `--o` mit einem Kreis, `--x` mit einem Kreuz, `<-->` in beide Richtungen, `~~~` unsichtbar (ordnet das Layout). Ein längerer Pfeil (`--->`) rückt Knoten weiter auseinander. Text an einer Verbindung: `A -->|ja| B` oder `A -- ja --> B`. Mehrere auf einmal: `A --> B --> C` und `A & B --> C`.

**Gruppen** (Subgraphen) mit einem Titel — auch verschachtelt und mit eigener Richtung:

```mermaid
flowchart LR
    subgraph haus [Haus]
        direction TB
        Küche --> Wohnzimmer
    end
    subgraph garten [Garten]
        Beete --> Gewächshaus
    end
    haus --> garten
```

**Farben:** `classDef wichtig fill:#f96,stroke:#333` und `class A wichtig` (oder `A:::wichtig`), `style A fill:#bbf`, `linkStyle 0 stroke:red`. Farben schreibst du als `#f96`, `#ff9966`, `rgb(255,153,102)` oder mit Namen (`red`, `lightblue`). Ein Knoten mit eigener Füllung bekommt dunklen oder hellen Text, je nachdem, was besser zu sehen ist.

## Sequenzdiagramme
Wer wem schreibt, und in welcher Reihenfolge:

```mermaid
sequenceDiagram
    autonumber
    actor K as Kunde
    participant S as Shop
    K->>+S: Bestellung
    S-->>-K: Bestätigung
    loop Jeden Tag
        S->>K: Versandstatus
    end
    alt zugestellt
        K->>S: Bewertung
    else verloren
        K-xS: Reklamation
    end
    Note over K,S: Rückgabefrist: 14 Tage
```

Teilnehmer sind `participant` (ein Rechteck) und `actor` (ein Strichmännchen), mit einem Namen nach `as`; ein Teilnehmer, den du nicht ankündigst, erscheint bei seiner ersten Nachricht. Pfeile: `->>` einfach, `-->>` gepunktet, `->` und `-->` ohne Pfeilspitze, `-x` mit einem Kreuz, `-)` offen, `<<->>` in beide Richtungen. `+` und `-` nach einem Pfeil (oder `activate` und `deactivate`) zeigen, wer gerade beschäftigt ist. Notizen: `Note left of A`, `Note right of A`, `Note over A,B`. Blöcke: `loop`, `alt`/`else`, `opt`, `par`/`and`, `critical`/`option`, `break` und `rect` mit einer Hintergrundfarbe; `box` gruppiert Teilnehmer, `autonumber` nummeriert die Nachrichten.

## Kreisdiagramme
```mermaid
pie showData title Ausgaben im Oktober
    "Wohnen" : 2100
    "Essen" : 1250.50
    "Verkehr" : 340
    "Bücher" : 120
```

Jedes Segment ist `"Name" : Wert` (Dezimalzahlen mit Punkt). `showData` fügt die Werte zur Legende hinzu. Null und negative Werte werden übergangen.

## Was Brulion noch nicht zeichnet
Andere Arten von Mermaid-Diagrammen — `classDiagram`, `stateDiagram`, `erDiagram`, `gantt`, `mindmap`, `timeline`, `gitGraph` und die übrigen — erkennt Brulion zwar, zeigt sie aber als Quelltext mit dem Hinweis, dass es sie noch nicht zeichnet. Nichts geht verloren: Obsidian und GitHub zeichnen sie aus derselben Datei.

```mermaid
gantt
    title Renovierung
    section Badezimmer
    Fliesen :a1, 2026-11-10, 5d
```

Die Anordnung der Knoten ähnelt der von Obsidian, ist aber nicht pixelgenau gleich. Sehr große Diagramme (über 1000 Knoten, 3000 Verbindungen, 100 kB Text oder eine Zeichnung, die länger als 50.000 Pixel ist) werden nicht gezeichnet — Brulion zeigt dann den Quelltext und erklärt, warum.

## Export
Der HTML-Export (eine Website und eine einzelne Datei) enthält ein Diagramm als SVG-Bild, das zusammen mit dem dunklen Design des Browsers dunkel wird, mit dem eingeklappten Quelltext darunter. Beim Export nach Markdown, Obsidian, Logseq und Pandoc bleibt der Quelltext erhalten (Pandoc zeichnet ihn mit dem Zusatz `mermaid-filter` ebenfalls). Ein kopierter Block landet als Quelltext in der Zwischenablage.

Siehe auch [[Mathematische Formeln|Mathematische Formeln]] — auch dort schreibst du Text, und Brulion zeichnet die Formel.
