---
tags: [dokumentation]
brulion: document
---
# Training

Training ist ein Trainingstagebuch in deinem Journal: Die Sätze schreibst du als gewöhnliche Notizen, und Brulion führt einen Plan, legt Gewicht nach, wenn du so weit bist, misst die Pause zwischen den Sätzen und zeichnet den Fortschritt jeder Übung auf. Schalte es unter **Einstellungen → Erweiterungen → Training** ein; dann erscheint **Training** in der Seitenleiste und in der Befehlspalette (Ctrl+K).

## Ein Training notieren
Ein Training ist ein Eintrag mit dem Tag `#workout` (oder `#trening`) im Journal eines Tages, mit einer Übung pro Untereintrag:

```markdown
- Workout A #workout
  - [x] [[Squat]] 100 kg 5×5
  - [x] [[Bench press]] 60 kg × 10; 80 kg × 5, 5, 4 @9
  - [x] [[Pull-up]] BW × 10, 8, 6
  - [ ] [[Dip]] BW+10 kg 3×8
  - [[Plank]] 3×60 s
- [[Running]] 5 km 27:30 #workout
```

- `100 kg 5×5` — 5 Sätze zu je 5 Wiederholungen mit 100 kg; `80 kg × 5, 5, 4` — drei Sätze mit ihren Wiederholungen; Gruppen mit anderem Gewicht folgen nach `;`.
- `BW` (oder polnisch `MC`) — Körpergewicht, `BW+10 kg` mit Zusatzgewicht, `BW-20 kg` mit Unterstützung; `3×60 s`, `10 min` — Sätze auf Zeit; `5 km 27:30` — Strecke und Zeit; `@8` — RPE.
- Auf dem Telefon darfst du tippen, wie es bequem ist: `100kg 3x5`, `× 5,5,4`, `4x8 60kg` werden verstanden, und **Training: Sätze aufräumen** (Palette, Cursor in der Zeile) schreibt die Zeile in Brulions Schreibweise. Kommentare bleiben: `(Knie tut weh)`, `— leichter`. Ohne Einheit gelten `60 5×5`, `5×5 60`, `72,5 × 5` und `60 × 5, 5` (wenn die erste ganze Zahl mindestens 10 beträgt und größer als jede Wiederholung ist) als Gewicht; nach `;` hinter einem Gewicht lesen `72,5 × 5; 75 × 5` und `2,5 × 15; 5 × 12` die nächste Zahl als Gewicht, während eine ganze Zahl unter 10 nach gezählten Sätzen (`4 kg 3×12; 4×10`, `100 kg 5×5; 3×8`) eine Satzanzahl bleibt; ohne vorheriges Gewicht bleibt `60 × 5` weiterhin 60 Sätze zu je 5 Wiederholungen.
- Eine erledigte Aufgabe oder ein einfacher Eintrag ist Verlauf; eine offene Aufgabe `[ ]` ist ein Plan für heute.
- **Satz eintragen** in der Seitenleiste (dort, solange sie das Training selbst nicht zeigt) fragt nach der Übung und dem Satz, schlägt den letzten vor und trägt ihn ins heutige Training ein. Der erste solche Satz hakt eine geplante Übung ab, und ihr Plan bleibt als Kommentar stehen: `80 kg × 5 (Plan: 80 kg 3×5)`.

Eine Übung ist die Seite, auf die sie verlinkt. Ihre Muskeln (für das Volumen) erkennt Brulion an einem englischen oder polnischen Namen aus dem Katalog; eine Übung mit deutschem Namen bekommt sie über `catalog::` oder `muscles::` auf ihrer Seite (siehe unten).

## Pläne
Ein Plan ist eine Seite mit dem Tag `workout-plan` (oder `plan-treningowy`) mit den Übungen ohne Gewichte:

```markdown
tags:: workout-plan
rest:: 3 min

- [[Squat]] 3×5
- [[Deadlift]] 1×5
  progression:: +5 kg
```

**Training starten** (die Schaltfläche der Trainingsansicht oder in der Palette „Training: Training starten“) fragt nach dem Plan und schreibt ihn als Aufgaben in die heutige Notiz, jede mit dem Gewicht der letzten Einheit — 2,5 kg schwerer (5 lb oder das `progression::` der Zeile), wenn dort jeder geplante Satz mit den geplanten Wiederholungen geschafft wurde. Die Kontrollkästchen der Übungen sind Sätze, keine Aufgaben zum Erledigen: Die Ansicht Aufgaben lässt sie weg (eine Abfrage mit `tag:trening` zeigt sie).

## Die Trainingsansicht
- **Heute**: die heutigen Übungen als Karten — hake eine ab, ändere Gewicht und Wiederholungen des letzten Satzes mit − / + oder tippe sie ein (tippe auf die Zahl, gib `32,5` ein, dann Enter oder tippe daneben), füge einen Satz hinzu oder entferne einen. Jede Änderung schreibt nur diese eine Zeile der Notiz neu. Das Hinzufügen eines Satzes startet den **Pausentimer** (`rest::` des Trainings, sonst das `rest::` seines Plans, sonst die Pausenzeit des Trainings — 2 Minuten, bis du sie änderst; ein Tipp auf eine andere Zeit am Timer ändert sie) mit einer Benachrichtigung, wenn er abgelaufen ist — auf Android kommt sie auch bei geschlossenem Brulion.
- **Fortschritt**: jede Übung mit ihrem Rekord (dem geschätzten Maximum für eine Wiederholung) und der Anzahl der Einheiten; eine einzelne Übung hat ein Diagramm ihres Fortschritts und all ihre Einheiten.
- **Volumen**: Sätze × Wiederholungen × Gewicht für jeden Muskel, Woche für Woche — diese Woche gegenüber dem Durchschnitt der Wochen davor, ein Diagramm der Wochen und eine Heatmap: eine Zeile pro Muskel, ein Quadrat pro Woche, umso kräftiger, je mehr Arbeit (tippe auf ein Quadrat, um die Zahlen zu sehen). Die Hauptmuskeln einer Übung bekommen ihr ganzes Volumen, die Hilfsmuskeln die Hälfte; Sätze mit Körpergewicht zählen mit dem Körpergewicht aus deinem Protokoll (siehe unten).
- **Gewicht**: das Protokoll deines Körpergewichts. Tippe eine Messung ein — `82.5`, `82.5 kg 18% morning` — und drücke Enter: `- 82.5 kg 18% morning #weight` kommt in die heutige Notiz. Das Diagramm zeigt die Messungen und den Trend (einen um 10 % pro Tag geglätteten Durchschnitt), die Kacheln die letzte Messung, den Trend und seine Änderung über 7 und 30 Tage.

Ob kg oder lb und wie lang die Pause ist, wählst du unter **Einstellungen → Erweiterungen → Training → Einstellungen**; der Schalter kg / lb der Ansicht und die Zeiten ihres Pausentimers setzen dieselben beiden Einstellungen auf diesem Gerät. Gewichte ohne Einheit richten sich nach diesem Schalter. Ein Wechsel der Einheit schreibt nichts um: Deine Zeilen behalten die Einheit, in der sie geschrieben wurden.

## Körpergewicht
Eine Messung ist ein gewöhnlicher Journaleintrag mit dem Tag `#weight` (oder `#waga`):

```markdown
- 82.5 kg 18% morning #weight
```

Das Gewicht mit `kg` oder `lb` (eine Zahl allein: die Einheit aus den Einstellungen), auf Wunsch der Körperfettanteil in Prozent, alle übrigen Wörter sind eine Notiz (hier „morning“, morgens). Mehrere Messungen an einem Tag: Die letzte zählt. **Training: Körpergewicht eintragen** in der Palette schreibt ebenfalls eine, und `{{ext:silownia/waga}}` in einer beliebigen Notiz zeigt die letzte Messung und den Trend.

## Der Übungskatalog
Der **Übungskatalog** (eine Schaltfläche unter Heute oder die Palette) enthält über 870 Übungen: die 51 von Brulion und die ganze free-exercise-db (gemeinfrei). Suche nach dem Namen — auf Englisch oder Polnisch, Groß-/Kleinschreibung egal — und grenze nach Muskel, Ausrüstung oder Art ein. Eine Übung zeigt ihre Muskeln, zwei Bilder der Bewegung (wo sie beginnt und wo sie endet) und ihre Anleitung (auf Englisch aus free-exercise-db, auf Polnisch bei polnischer Oberfläche); füge sie zum heutigen Training hinzu oder erstelle ihre Seite:

```markdown
catalog:: back-squat
muscles:: quadriceps
secondary-muscles:: calves, glutes, hamstrings, lower back
equipment:: barbell
```

Die Bilder sind nicht Teil der App: Sie stammen aus dem festgelegten free-exercise-db-Stand auf GitHub über `https://` und werden nach dem ersten Anzeigen für die Offline-Nutzung auf diesem Gerät gespeichert — im Gerätestatus-Ordner der App auf Desktop und Android (außerhalb deines Notizbuchs, nie synchronisiert, auf 100 MB begrenzt mit Verdrängung der am längsten ungenutzten Bilder) oder im Cache Storage des Browsers in der Web-Ausgabe. Wie Bilder aus dem Internet in Notizen folgen sie **Bilder aus dem Web anzeigen** unter **Einstellungen → Editor**: Ist es aus, warten sie, bis du auf **Fotos laden** tippst. Den belegten Speicher siehst und leerst du unter **Einstellungen → Editor → Gespeicherte Übungsfotos**.

Die Muskeln auf der Seite einer Übung (`muscles::`, `secondary-muscles::`) zählen im Volumen vor denen des Katalogs — so bekommt deine eigene Übung ihre Muskeln. **Training: Übung aus dem Katalog** in der Palette fragt nach einem Namen und erstellt die Seite sofort.

## Fotos und Videos der Übungen
Übungen aus dem Katalog zeigen ihre zwei Fotos aus free-exercise-db: ein kleines in der Zeile des Katalogs und in den Details der Übung ein großes mit **Beginn** / **Ende**, um zwischen Anfang und Ende der Bewegung zu wechseln, **Animieren**, um beide abwechselnd zu zeigen, und Vergrößern per Tippen (← und → wechseln zwischen den Fotos). Ohne Internet oder wenn ein Foto fehlt, sagt eine ruhige Kachel stattdessen, dass es nicht verfügbar ist.

Eigene Fotos und Videos kommen auf die Seite der Übung — mit ihrem Namen oder mit `catalog::`, das die Übung des Katalogs nennt. Nenne sie in einer Eigenschaft `video::` oder `media::` oder bette sie wie in jeder Notiz in die Seite ein:

```markdown
catalog:: back-squat
video:: [[kniebeuge-seite.mp4]], https://youtu.be/…
media:: fotos/kniebeuge-fuesse.jpg

- Knie nach außen, Fersen am Boden. ![[kniebeuge-vorne.webm]]
```

Dateien deines Notizbuchs (`.mp4`, `.webm`, `.mov`, `.jpg`, `.png`, `.webp` …) werden direkt abgespielt und angezeigt; die Adresse einer Videoseite öffnet sich im Browser; eine Datei, die die Seite nennt, die es im Notizbuch aber nicht gibt, wird als fehlend aufgeführt. Verwendet werden nur Dateien aus dem Notizbuch und `https://`-Adressen. Du siehst sie in den Details des Katalogs und während des Trainings hinter der kleinen Foto-Schaltfläche in der Zeile der Übung — ein Blick auf die Technik ist nur ein Tippen entfernt.

Alles bleibt einfaches Markdown: Obsidian und Logseq zeigen die Trainings als gewöhnliche Gliederung mit Links und Aufgaben. Training wird als integriertes kompiliertes WebAssembly-Plugin (`silownia`) über dieselbe `brulion`-API ausgeliefert — du kannst es mit einer eigenen Plugin-Notiz unter `Erweiterungen/` und `overrides: silownia` überschreiben (siehe [[Erweiterungen]]).
