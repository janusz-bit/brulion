---
tags: [dokumentation]
brulion: document
---
# Gewohnheiten

Eine Gewohnheit ist ein Punkt, den du regelmäßig abhaken möchtest: Meditation, Laufen, Lesen. Brulion zählt deine Serie von Tagen ohne Unterbrechung, zeigt, wie oft es klappt, und zeichnet einen Monatskalender. Alles bleibt in gewöhnlichen Notizen: Eine Gewohnheit ist ein Listenpunkt mit einer Eigenschaft, und jedes Abhaken ist eine Aufgabe im Journal des jeweiligen Tages — sie wird also wie jede Notiz synchronisiert und ist in Obsidian und Logseq lesbar.

Gewohnheiten sind eine in Brulion eingebaute kompilierte WebAssembly-[[Erweiterungen|Erweiterung]] (`nawyki`), die von Anfang an eingeschaltet ist. **Einstellungen → Erweiterungen → Gewohnheiten** schaltet sie aus (die Gewohnheiten in der Seitenleiste und der Befehl in der Palette verschwinden mit ihnen, deine Notizen bleiben, wie sie sind) und wieder ein; du kannst sie mit einem eigenen WASM-Plugin unter `Erweiterungen/` und `overrides: nawyki` überschreiben ([[Erweiterungen#Eingebaute Plugins: Training, Gewohnheiten, Lernkarten und Assistent]]).

## Die Gewohnheitenansicht
Öffne **Gewohnheiten** in der Seitenleiste (unter Aufgaben) oder über die Befehlspalette (Ctrl+K, „Gewohnheiten“). Oben steht, wie viele der heutigen Gewohnheiten erledigt sind („2 von 3 heute erledigt“), und jede Gewohnheit hat eine Karte:

- der **Kreis** links hakt die Gewohnheit für heute ab; ein zweiter Klick macht das rückgängig. Ein Rechtsklick oder langes Drücken öffnet ein Menü: **Heute erledigt**, **Heute überspringen** — ein entschuldigter Tag, der die Serie nicht unterbricht (Krankheit, Reise) —, **Heute kein Häkchen**, **Definition öffnen** (die Seite, auf der die Gewohnheit steht, an ihrer Zeile) und **Heutiges Journal öffnen**. Die Schaltfläche **„⋯“** der Karte hat dasselbe Menü;
- neben dem Namen steht der **Zeitplan** in Worten;
- eine Flamme zeigt die **Serie** (wie oft es hintereinander geklappt hat), die längste Serie, die **Erfüllungsquote** in Prozent und bei Gewohnheiten „N-mal pro Woche“ den Fortschritt der Woche, z. B. „2 von 3 diese Woche“;
- der **Monatskalender**: Grüne Tage sind erledigt, rote verpasst, durchgestrichene übersprungen; ein Tag, an dem die Gewohnheit fällig ist, hat einen dünnen Rand und der heutige einen Ring. Ein Klick auf einen vergangenen Tag hakt ihn ab oder nimmt das Häkchen zurück (wenn du vergessen hast, gestern einzutragen); ein Rechtsklick oder langes Drücken auf einen Tag bietet erledigt, übersprungen (die Serie bleibt), kein Häkchen, das Journal dieses Tages und die Definition der Gewohnheit an. Die Pfeile über den Karten (oder ← und →, PgUp und PgDn) wechseln den Monat, und **Dieser Monat** kehrt zurück.

Jedes Abhaken in der Ansicht lässt sich mit der Schaltfläche **Rückgängig** in der Benachrichtigung zurücknehmen. Eine Gewohnheit, deren Zeitplan Brulion nicht versteht oder die zweimal eingetragen ist, hat eine Karte, die das sagt, mit einem Link zu der Stelle, an der sie steht.

## Neue Gewohnheit
Die Schaltfläche **Gewohnheit hinzufügen** (oder die Taste N in der Ansicht) fragt nach einem Namen und danach, wie oft — „täglich“, „Mo, Mi, Fr“, „3-mal pro Woche“; bleibt das Feld leer, ist es jeden Tag. Wenn Brulion den Zeitplan nicht versteht oder es schon eine Gewohnheit mit diesem Namen gibt, sagt es das und fragt noch einmal, mit dem, was du eingegeben hast. Die Gewohnheit kommt auf die Seite mit deiner ersten Gewohnheit, und wenn es noch keine gibt — auf eine neue Seite „Habits“; die Schaltfläche **Öffnen** in der Benachrichtigung bringt dich dorthin. Fügst du eine früher gelöschte Gewohnheit wieder hinzu und stehen ihre Zeilen noch in einer Notiz, ändert die Gewohnheitenansicht diese auf den neuen Zeitplan und entfernt ihr `start::`, statt die Gewohnheit ein zweites Mal einzutragen. Im Frontmatter einer Seite ändert sich nur der Wert: stünde ein `start:` oder ein Kommentar im Weg oder ist der Zeitplan als Liste geschrieben, bleibt die Seite, wie sie ist, und die Gewohnheit behält deine Wahl.

Du kannst eine Gewohnheit auch selbst schreiben, in jeder beliebigen Notiz: Es ist ein Listenpunkt mit der Eigenschaft `habit::` (oder `nawyk::`), deren Wert der Zeitplan ist. Diese drei Punkte zum Beispiel sind echte Gewohnheiten dieses Notizbuchs — wirf einen Blick in die Gewohnheitenansicht:

- Meditation
  habit:: every day
- Laufen #gesundheit
  habit:: mon, wed, fri
- Lesen
  habit:: 3 times a week

Der Name ist der Text des Punkts (Tags und Linkklammern zählen nicht, Groß- und Kleinschreibung auch nicht). Eine ganze Seite machst du zur Gewohnheit, indem du `habit: every day` in ihren YAML-Frontmatter schreibst — der Name ist dann der Titel der Seite. Eine Eigenschaft `start::` mit einem Datum (`start:: 2026-11-01`) gibt an, ab wann gezählt wird; ohne sie beginnt die Zählung am ersten Tag mit einem beliebigen Eintrag der Gewohnheit (auch einem offenen `[ ]` aus der Journalvorlage oder einem Teilwert unter dem Ziel), und das Zurücknehmen des frühesten Häkchens verschiebt den Start nicht.

## Zeitpläne
| Schreibweise | Wann |
|---|---|
| `every day`, `daily`, `every 2 days` | jeden Tag, jeden zweiten Tag |
| `mon, wed, fri`, `monday and thursday`, `every weekday` | an diesen Wochentagen |
| `every 2 weeks on Monday` | jeden zweiten Montag |
| `every month on the 15th`, `every month on the last` | an diesem Tag des Monats |
| `3 times a week`, `once a week`, `twice a month`, `every week` | an beliebigen Tagen, Hauptsache so oft pro Woche (Monat) |

Auch deutsche und polnische Schreibweisen werden verstanden: `täglich`, `Mo, Mi, Fr`, `werktags`, `3-mal pro Woche`, `einmal im Monat`; `codziennie`, `pn, śr, pt`, `3 razy w tygodniu`. Einen Zeitplan, den Brulion nicht versteht (z. B. „every other tuesday“), zählt die Karte nicht — sie zeigt eine Warnung, damit du ihn korrigieren kannst.

## Abhaken im Journal
Ein Abhaken ist eine Aufgabe im Journal mit dem Tag `#habit` (oder `#nawyk`) und dem Namen der Gewohnheit:

```markdown
- [x] Meditation #habit ✅ 2026-11-03
- [-] Laufen #habit ❌ 2026-11-03
- [ ] Lesen #habit
```

`[x]` heißt erledigt, `[-]` (abgebrochen) — übersprungen, und `[ ]` — noch nicht. Die Gewohnheitenansicht schreibt genau solche Zeilen — sie hakt die Zeile der Gewohnheit an diesem Tag ab, wenn es eine gibt, und fügt sonst `- [x] Meditation #habit ✅` mit dem heutigen Datum neben den anderen Häkchen des Tages hinzu —, aber du kannst sie auch selbst im Journal schreiben und abhaken — sie zählen genauso. Hat ein Tag zwei Notizen im Journal (etwa eine Kopie, die eine Synchronisierung hinterlassen hat), zählen die Häkchen beider, und die Ansicht schaut in beide, bevor sie schreibt. Praktisch ist es, deine Gewohnheiten in die Journalvorlage aufzunehmen (siehe [[Journal, Kalender und Vorlagen|Journal, Kalender und Vorlagen]]): Jeder neue Tag beginnt dann mit einer Liste von `- [ ] Meditation #habit` zum Abhaken, und das erste Häkchen in der Ansicht, das die Notiz des Tages anlegt, hakt die Zeile aus der Vorlage ab.

Die Ansicht folgt der Notiz: Ein Häkchen, das du im Journal löschst oder wieder öffnest, verschwindet auch aus der Ansicht, ebenso wenn ein anderes Programm oder eine Synchronisierung die Notiz geändert hat. Ein Tag, der in einer älteren Version von Brulion abgehakt wurde, die nicht ins Journal schrieb, bleibt erledigt, auch wenn die Zeile in seiner Notiz offen oder übersprungen (`[-]`) ist; um ihn zurückzunehmen, klicke den Tag in der Ansicht an. Wenn du die Notiz eines Tages in Brulion löschst, umbenennst oder verschiebst, bleiben ihre Häkchen in der Ansicht. Ein Tag, dessen Notiz verschlüsselt ist, behält seine Häkchen, und du kannst sie in der Ansicht weiterhin ändern: Brulion bewahrt sie in der eigenen Datei des Notizbuchs, `.brulion/habits.json`, auf, und die ist nicht verschlüsselt. Ist diese Datei beschädigt, lässt Brulion sie, wie sie ist, und ändert keine Gewohnheit, bis du sie aus einer Sicherung wiederherstellst oder umbenennst.

## Wie die Serie gezählt wird
- Bei Gewohnheiten an bestimmten Tagen zählen nur diese Tage. Ein Tag, an dem die Gewohnheit geplant war, aber nicht abgehakt wurde — auch ein Tag **ohne Notiz im Journal** —, unterbricht die Serie. Der heutige Tag unterbricht sie nicht, solange er dauert.
- Bei Gewohnheiten „N-mal pro Woche“ zählen ganze Wochen (Monate): Eine Woche mit mindestens N Häkchen verlängert die Serie. Jeder übersprungene Tag senkt die nötige Anzahl um eins. Die erste, unvollständige Woche zählt nur, wenn sie geklappt hat.
- Übersprungene Tage (`[-]`) unterbrechen die Serie nicht und senken die Erfüllungsquote nicht.
- Ein zusätzliches Häkchen an einem Tag, an dem die Gewohnheit nicht geplant war, erscheint im Kalender, ändert die Serie aber nicht.

> [!tip] Über die Befehlszeile
> `brulion-cli habit list` zeigt deine Gewohnheiten mit ihren Serien, und `brulion-cli habit tick Meditation` hakt eine Gewohnheit für heute ab — siehe [[Befehlszeile und KI-Agenten|Befehlszeile und KI-Agenten]].
