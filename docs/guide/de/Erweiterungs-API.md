---
tags: [dokumentation]
aliases: [Luau-API, Skript-API, Extension API]
brulion: document
---
# Erweiterungs-API

Alles, was der Code einer [[Erweiterungen|Erweiterung]] mit deinem Notizbuch tun kann, ist eine Funktion einer einzigen Tabelle, `brulion`. (Code, der vor diesem Namen geschrieben wurde, ruft sie `b`: dieselbe Tabelle, und das funktioniert weiter.) Diese Seite listet sie alle auf; [[Rezepte für Erweiterungen]] zeigt sie bei der Arbeit. Um eine auszuprobieren, öffne die **Luau-Konsole** (über die Befehlspalette) und tippe sie ein — `brulion.today()`, `#brulion.pages()` — oder setze den Cursor in eines der Beispiele unten und wähle **Luau-Block ausführen**: Was das Beispiel zurückgibt, erscheint als Meldung, und ein Befehl oder eine Ansicht, die es definiert, steht in der Befehlspalette, bis die Erweiterungen neu geladen werden.

## Begriffe auf dieser Seite
- Eine **Seite** wird so benannt wie in einem Link: mit ihrem Titel, einem Alias oder einem Pfad (`Projekte/Haus`). Ein Tag des Journals wird mit seinem Datum benannt: `2026-11-13`.
- Ein **Datum** ist ein Text wie `2026-11-13`; mit Uhrzeit `2026-11-13 09:00`.
- Was nicht da ist, ist `nil`: `brulion.read` einer Seite, die es nicht gibt. Ein Versehen — ein falsches Argument, eine fehlende Berechtigung, eine Zeile, die sich inzwischen geändert hat — ist ein **Fehler**: Der Befehl bricht ab und sagt, warum (siehe „Fehler“ am Ende).
- Was eine Funktion dir gibt, ist eine Kopie. Sie zu ändern, ändert nichts an deinen Notizen.

## Lesen
Lesen braucht keine Berechtigung.

| Funktion | Was du bekommst |
|---|---|
| `brulion.pages()` | die Namen aller Seiten, auch die der Journaltage, in alphabetischer Reihenfolge |
| `brulion.pages({ tag = "projekt" })` | nur die Seiten, die diesen Tag unter ihren eigenen Tags haben (`tags: [projekt]` in den Eigenschaften der Seite) |
| `brulion.pages({ prop = "habit" })` | nur die Seiten, die diese Eigenschaft unter ihren eigenen haben (`habit: every day` in den Eigenschaften der Seite); `prop = { "habit", "nawyk" }` nimmt jede der beiden, und ein `tag` kann hinzukommen |
| `brulion.pages({ paths = true })` | dieselben Seiten als ihre Dateien im Notizbuch (`Projekte/Haus.md`): Zwei Seiten namens „Haus“ in verschiedenen Ordnern sind in der Liste der Namen ein Name, hier zwei Pfade. Jede Funktion, die eine Seite nimmt, nimmt auch einen solchen Pfad |
| `brulion.page(name)` | `{ name, path, tags, props, date }`: die Datei der Seite im Notizbuch (`Projekte/Haus.md`), ihre eigenen Tags und Eigenschaften und ihr Tag, wenn sie eine Journalseite ist; `nil`, wenn es keine solche Seite gibt |
| `brulion.read(name)` | den ganzen Text der Seite oder `nil` |
| `brulion.blocks({ page = name })` | die Blöcke der Seite von oben an, jeder mit den Blöcken darunter |
| `brulion.blocks({ tag = "idee" })` | jeden Block, der den Tag selbst trägt; mit `journal = true`, `from = "2026-11-01"` oder `to = "2026-11-30"` nur Blöcke des Journals |
| `brulion.blocks({ prop = "habit" })` | jeden Block mit dieser Eigenschaft darunter (`habit:: every day`); mit einem `tag` die Blöcke, die beides haben, mit einer `page` nur die dieser Seite (auch tiefer liegende Blöcke) |
| `brulion.search(text, limit)` | was die Suchansicht findet: ein Treffer pro Seite, der beste zuerst (20 ohne `limit`, höchstens 200) |
| `brulion.query(text, limit, offset)` | eine Abfrage in der Sprache von [[Abfragen]]: `{ total, items }` (50 Einträge ohne `limit`, höchstens 1000; `offset` überspringt so viele am Anfang, sodass du beliebig viele durchgehen kannst — `total` zählt sie alle). Wochen beginnen mit dem ersten Wochentag deines Notizbuchs |
| `brulion.lines(name)` | die Zeilen der Seite genau so, wie sie geschrieben sind, jede als `{ text, ref }` — auch Zeilen, die kein eigener Block sind (die zweite Zeile eines Absatzes, ein Kommentar): Ihr `ref` geht an `brulion.replaceLine`, `brulion.insertLine` und `brulion.removeLine`; `nil`, wenn es keine solche Seite gibt |
| `brulion.attachments()` | die Dateien des Notizbuchs, die keine Notizen sind — Bilder, PDFs —, als Pfade: `assets/quittung.jpg` |
| `brulion.links()` | alle aufgelösten Links zwischen Notizen aus dem Index, paarweise zusammengefasst und nach `source`, dann `target` sortiert: jeder Eintrag ist `{ source, target, count }` (beide Pfade im Notizbuch, z. B. `Projekte/Haus.md`); fehlende Seiten, Anhänge, Überschriften-Links derselben Seite und Links im Code fehlen |
| `brulion.revision()` | eine Zahl, die sich ändert, sobald sich eine Notiz ändert: Was dein Code aus den Notizen ermittelt hat, stimmt noch, solange sie gleich bleibt |
| `brulion.checkExtension(name, text)` | probiert `text` als die Erweiterungsseite `name` aus, ohne ihn zu speichern oder dich zu fragen: `{ ok, commands, views, hooks, … }` oder `ok = false` mit dem `error` und der Zeile der Seite, `line`. Es schreibt nichts; so prüft der KI-Assistent eine Erweiterung, bevor er sie schreibt |

```luau
local soon = brulion.query("type:tasks status:open due:<=+7d sort:due")
local lines = { soon.total .. " Aufgaben sind innerhalb einer Woche fällig" }
for _, task in soon.items do
    table.insert(lines, task.due .. "  " .. task.text)
end
return table.concat(lines, "\n")
```

`brulion.blocks({ tag = … })` findet die Blöcke, die den Tag selbst tragen. Das `tag:` einer Abfrage findet auch, was unter einem getaggten Block oder auf einer getaggten Seite steht, und `tag:projekt` erfasst auch `projekt/haus`.

## Ein Block
Ein Block ist ein Listeneintrag, ein Absatz oder eine Überschrift. `brulion.blocks`, `brulion.search`, `brulion.query` und `ctx.block` beschreiben ihn auf dieselbe Weise:

| Feld | Was es ist |
|---|---|
| `text` | die erste Zeile des Blocks, so wie du sie geschrieben hast, ohne Aufzählungszeichen und Kontrollkästchen; Tags, Datumsangaben und Links sind noch darin |
| `plain` | nur seine Wörter: eine Aufgabe ohne ihre Datumsangaben, die Tags weggelassen, Links als ihre Namen — `Miete zahlen` |
| `task` | bei einer Aufgabe das Zeichen in ihrem Kontrollkästchen: `" "` offen, `"x"` erledigt, `"/"` in Arbeit, `"-"` abgebrochen, `">"` wartend; `nil` bei einem Block, der keine Aufgabe ist |
| `page`, `date` | die Seite, auf der er steht, und der Tag, wenn das eine Journalseite ist |
| `tags` | die eigenen Tags des Blocks, in Kleinbuchstaben, ohne Raute |
| `props` | seine Eigenschaften: `{ autor = "Theodor Fontane" }` für eine Zeile `autor:: Theodor Fontane` darunter |
| `children` | die Blöcke darunter (aus `brulion.blocks` und `ctx.block`) |
| `ref` | wo der Block steht. Gib ihn an `brulion.replaceBlock` und die anderen Schreibfunktionen, um den Block zu ändern; er funktioniert nicht mehr, sobald sich die Zeile ändert |
| `path`, `line` | aus `brulion.blocks` und `ctx.block`: die Datei der Seite und die Zeile des Blocks darin, ab 1 gezählt — `brulion.ui.link(block.page, nil, block.line)` öffnet ihn dort |
| `line`, `excerpt` | aus `brulion.search`: die Zeile, die am besten passt — mit den meisten der gesuchten Wörter —, ab 1 gezählt, und der Text um sie herum |
| `due`, `scheduled`, `start`, `reminder` | aus `brulion.query`: die Datumsangaben einer Aufgabe und die Uhrzeit einer Erinnerung |

```luau
-- Die Seite „Aufgaben“ als Gliederung: jeder Block, die Blöcke darunter eingerückt.
local lines = {}
local function show(blocks, indent)
    for _, block in blocks do
        table.insert(lines, indent .. block.text)
        show(block.children, indent .. "  ")
    end
end
show(brulion.blocks({ page = "Aufgaben" }), "")
return table.concat(lines, "\n")
```

## Schreiben
Um Notizen zu ändern, braucht die Seite der Erweiterung `permissions: [write]` in ihren Eigenschaften. Die Konsole darf immer schreiben.

| Funktion | Was sie tut |
|---|---|
| `brulion.appendToJournal(date, text)` | fügt den Text am Ende der Notiz dieses Tages an; eine fehlende Notiz wird aus deiner Journalvorlage erstellt. Der Text kommt so hinein, wie er geschrieben ist: Beginne einen Eintrag mit `- `. Ist die Seite dieses Tages verschlüsselt, gibt es einen Fehler, und nichts wird geschrieben |
| `brulion.appendToPage(name, text)` | dasselbe am Ende einer beliebigen Seite; eine Seite, die es nicht gibt, wird angelegt |
| `brulion.write(name, text)` | legt die Seite an oder ersetzt ihren **ganzen** Text; `"Besprechungen/Budget"` legt auch den Ordner an. Eine Seite, die inzwischen jemand geändert hat, wird nicht überschrieben: Der Fehler enthält `stale:` |
| `brulion.replaceBlock(ref, text, task)` | gibt der ersten Zeile eines Blocks den neuen Text; mit `task` (`"x"`, `" "`, `"/"`, `"-"`) setzt es auch das Kontrollkästchen so, wie ein Klick es tut (eine erledigte Aufgabe bekommt ihr Datum). Gibt den neuen `ref` des Blocks zurück |
| `brulion.insertBlock(ref, text, where)` | setzt neue Zeilen neben einen Block: `"after"` hinter ihn und die Blöcke darunter (ohne `where`), `"before"` vor ihn oder als letzten Block unter ihn, `"child"` — passend eingerückt. Gibt den `ref` der ersten neuen Zeile zurück |
| `brulion.removeBlock(ref)` | entfernt den Block und die Blöcke darunter |
| `brulion.setTask(ref, status)` | nur das Kontrollkästchen, wie ein Klick es setzt: `"x"` erledigt (mit dem heutigen Datum), `" "` offen, `"/"` in Arbeit, `"-"` abgebrochen. Gibt den `ref` des Blocks zurück |
| `brulion.setProperty(ref, key, value)` | die Eigenschaft `key:: value` des Blocks: geändert, wenn sie da ist, sonst unter dem Block hinzugefügt; `nil` oder `""` entfernt sie. Gibt den `ref` des Blocks zurück |
| `brulion.setProperties(ref, { { key, value }, … })` | mehrere Eigenschaften des Blocks in einem Schreibvorgang (neue in dieser Reihenfolge). Gibt den `ref` des Blocks zurück |
| `brulion.replaceLine(ref, text)` | die ganze Zeile wird zu `text`, genau wie angegeben — samt Einrückung. Gibt den neuen `ref` der Zeile zurück |
| `brulion.insertLine(ref, text, where)` | setzt die Zeilen von `text`, so wie sie geschrieben sind, hinter diese Zeile (`"before"`: davor). Gibt den `ref` der ersten neuen Zeile zurück |
| `brulion.removeLine(ref)` | entfernt genau diese eine Zeile |

`brulion.replaceBlock` behält das Aufzählungszeichen, die Einrückung und die Datumsangaben der Aufgabe (wo auch immer sie in der Zeile stehen), außer der neue Text hat eigene Datumsangaben. Diese Funktion und die anderen, die einen `ref` nehmen, **verweigern** das Schreiben, wenn sich die Zeile geändert hat, seit dein Code sie gelesen hat — eine Synchronisierung kam an, du hast dort getippt —, sodass nie etwas über eine Änderung geschrieben wird, die der Code nicht gesehen hat. Der Fehler enthält `stale`; lies den Block erneut. Zeilen, die oberhalb eines Blocks hinzugefügt oder entfernt werden, spielen keine Rolle.

```luau
brulion.command("done", function(ctx)
    local block = ctx.block
    if not block or not block.task then
        return "Setze den Cursor in eine Aufgabe."
    end
    brulion.replaceBlock(block.ref, block.text, "x")
    return "Erledigt: " .. block.text
end, { label = "Aufgabe als erledigt markieren", block = true })
```

```luau
-- Ein erster Schritt unter der Aufgabe am Cursor, schon in Arbeit, und eine Notiz, wann.
brulion.command("split", function(ctx)
    local block = ctx.block
    if not block or not block.task then
        return "Setze den Cursor in eine Aufgabe."
    end
    local step = brulion.insertBlock(block.ref, "- [ ] Der erste Schritt", "child")
    brulion.setTask(step, "/")
    brulion.setProperty(block.ref, "aufgeteilt", brulion.today())
    return `Ein erster Schritt unter „{block.plain}“`
end, { label = "Aufgabe aufteilen", block = true })

-- Die erledigten Aufgaben der angezeigten Seite wandern auf die Seite „Archiv“.
brulion.command("archive", function(ctx)
    if ctx.page == "" then
        return "Öffne zuerst eine Seite."
    end
    local moved = 0
    for _, block in brulion.blocks({ page = ctx.page }) do
        if block.task == "x" and #block.children == 0 then
            brulion.appendToPage("Archiv", `- [x] {block.text} (aus [[{ctx.page}]])`)
            brulion.removeBlock(block.ref)
            moved += 1
        end
    end
    return `{moved} erledigte Aufgaben sind in [[Archiv]]`
end, { label = "Erledigte Aufgaben archivieren" })
```

## Hilfsfunktionen

| Funktion | Was du bekommst |
|---|---|
| `brulion.today()` | das heutige Datum: `2026-11-13` |
| `brulion.now()` | Datum und Uhrzeit von jetzt: `2026-11-13 09:05` |
| `brulion.daysBetween(a, b)` | wie viele Tage von Datum `a` bis Datum `b` vergehen |
| `brulion.addDays(date, n)`, `brulion.addMonths(date, n)` | das Datum `n` Tage oder Monate später (früher, wenn `n` negativ ist): `brulion.addDays("2026-12-31", 1)` ist `2027-01-01`, `brulion.addMonths("2026-01-31", 1)` ist `2026-02-28` |
| `brulion.weekday(date)` | den Wochentag: 1 ist Montag, 7 Sonntag |
| `brulion.weekStart()` | den ersten Wochentag aus den Einstellungen deines Notizbuchs, genauso gezählt |
| `brulion.weekdayName(n, form)`, `brulion.monthName(n, form)` | den Namen eines Wochentags (1–7) oder eines Monats (1–12) in der Sprache der Oberfläche; `form` ist `"full"` (ohne Angabe), `"short"` (`Mon`) oder `"of"` (die polnische Form nach einer Tageszahl: `listopada`) |
| `brulion.sorted(list)` | die Texte in alphabetischer Reihenfolge, polnische Buchstaben an ihrem Platz und `Kapitel 2` vor `Kapitel 10` |
| `brulion.fold(text)` | den Text in Kleinbuchstaben und ohne diakritische Zeichen (`Äpfel` ergibt `apfel`): zum Vergleichen und Suchen |
| `brulion.lower(text)` | den Text in Kleinbuchstaben, diakritische Zeichen bleiben (`ÄPFEL` ergibt `äpfel`, was `string.lower` nicht kann) |
| `brulion.plain(text)` | die Wörter einer Zeile: Tags weggelassen, Links als ihre Namen (`Lesen [[Bücher/Dune]] #abends` ergibt `Lesen Dune`) |
| `brulion.parseRecurrence(text)` | wie Brulion eine Wiederholung liest („alle 2 Wochen am Montag“, „every month on the 15th“): `{ every = "week", interval = 2, weekdays = { 1 } }` oder `nil` |
| `brulion.parseWeekdays(text)` | eine Liste von Wochentagen, `"Mo, Mi und Fr"` ergibt `{ 1, 3, 5 }`; `nil`, wenn es keine ist |
| `brulion.formatRecurrence(rule, lang)` | eine solche Wiederholung in Worten, auf `"en"` oder `"pl"`: `every week on Monday, Friday` |
| `brulion.formatNumber(n, decimals)` | eine Zahl als Text, in einem polnischen Notizbuch mit Dezimalkomma: `82,5` |
| `brulion.toUtc(datetime)`, `brulion.fromUtc(text)` | ein lokales Datum mit Uhrzeit als den UTC-Zeitpunkt, den andere Apps schreiben (`2026-11-20 18:30` ergibt im November in Deutschland `2026-11-20T17:30:00.000Z`), und zurück; `brulion.fromUtc` gibt `nil` für alles, was kein solcher Zeitpunkt ist |
| `brulion.lang()`, `brulion.uiLang()` | die Sprache der Notizen und die der Oberfläche: `"pl"` oder `"en"` |
| `brulion.log(text)`, `print(…)` | eine Zeile in der Luau-Konsole |
| `brulion.status(text)` | sagt, was ein Befehl, der auf eine Antwort wartet, gerade tut („Lese ‚Haus‘…“); der KI-Chat zeigt es unter den Punkten der KI, `brulion.status("")` löscht es |
| `brulion.timer(seconds, { label = "Tee", message = "Der Tee ist fertig." })` | startet den eigenen Timer der Erweiterung (unten, „Timer“) |
| `brulion.stopTimer()` | hält ihn an |
| `brulion.notify(text, { title = "…", page = "…" })` | zeigt dir eine Benachrichtigung der Erweiterung (unten, „Benachrichtigungen“): `true`, wenn sie gezeigt wurde, sonst `false` und der Grund |
| `brulion.data(name)`, `brulion.data(name, key)` | Daten, die mit einer eingebauten Erweiterung kommen (der Übungskatalog des Trainings, die Referenz des KI-Assistenten zum Schreiben von Erweiterungen); mit `key` ein Eintrag daraus (die Anleitung des Trainings zu einer Übung: `brulion.data("instructions", "back-squat")`); in deinen eigenen `nil` |

## Befehle
`brulion.command(name, function(ctx) … end, { label = "…", block = true })` stellt einen Befehl unter seinem `label` in die Befehlspalette.

- `ctx.page` ist der Name der angezeigten Seite, ein leerer Text, wenn keine angezeigt wird.
- Die Befehlspalette (Strg+K) zeigt ihn mit dem Namen der Erweiterung darunter, solange die Erweiterung an ist, ihr Code die von dir freigegebene Version ist und der **Eingeschränkte Modus** auf der Seite **Erweiterungen** aus ist. Das Label ist eine Zeile mit höchstens 100 Zeichen.
- Mit `block = true` arbeitet der Befehl mit dem Block unter dem Cursor, `ctx.block`. Die Befehlspalette hat keinen Block für ihn und bietet ihn noch nicht an. Prüfe, ob `ctx.block` da ist.
- Mit `palette = false` bietet die Befehlspalette ihn nicht an: Die Schaltfläche einer Ansicht (`brulion.ui.run`) oder die App führt ihn aus — so führt der KI-Chat den `chat` des KI-Assistenten aus.
- `ctx.folder`, `ctx.path` und `ctx.shared` kommen von Einträgen im Menü des Ordnerbaums und von den Teilen-Dialogen (unten, „Die App“).
- `ctx.selection` ist das, was du in der Notiz ausgewählt hast, bevor du den Befehl gewählt hast: der Text, den du im bearbeiteten Block (oder im Markdown-Quelltext) ausgewählt hast, oder die ausgewählten Blöcke als Markdown — dasselbe, womit auch die KI im Editor arbeitet; ein leerer Text, wenn nichts ausgewählt ist.
- Mit `key = "Ctrl+Alt+W"` schlägt der Befehl ein Tastenkürzel vor; er bekommt es nur, solange keiner von Brulions eigenen Befehlen es hat. Jeder Befehl einer Erweiterung steht unter **Einstellungen → Tastenkürzel**, wo du ihm ein beliebiges Tastenkürzel geben kannst.
- Mit `chat = true` ist er ein **Gesprächspartner**: Der KI-Chat bietet ihn als den an, der in einer Unterhaltung antwortet. Er bekommt `ctx.messages` (die Unterhaltung, die Nachricht des Nutzers zuletzt; Bilder als `images`) und `ctx.omitted` (wie viele der ersten Nachrichten nicht ins Modell gepasst haben), und was er zurückgibt, ist seine Nachricht in der Unterhaltung. Mehr unter [[KI]].
- `ctx.args` ist das, was der Aufrufer dem Befehl mitgegeben hat: die Schaltfläche einer Meldung (unten) oder `brulion-cli extension run … --args '{"page": "Haus"}'`; `{}`, wenn nichts mitgegeben wurde (schreib `ctx.args or {}`: Eine Runde des KI-Chats hat keine).
- Ein Text, den die Funktion zurückgibt, wird als Meldung angezeigt. Nichts zurückzugeben ist in Ordnung. Eine Tabelle `{ message = "…", tone = "success", button = { label = "Öffnen", page = "Haus" } }` ist ebenfalls eine Meldung: `tone` ist `"success"`, `"warning"` oder `"error"`, und die Schaltfläche öffnet eine Seite, führt einen der Befehle der Erweiterung aus (`command = "…"`, seine `args` als `ctx.args`) oder — in dem, was die Aktion einer Ansicht zurückgibt — noch einmal die Aktion dieser Ansicht (`action = "…"`, `args`): ein **Rückgängig**.

## Ansichten
`brulion.view(name, function(params) … end, actions, { label = "…", icon = "…" })` fügt eine Ansicht hinzu. Ihre Funktion gibt zurück, was gezeigt werden soll, gebaut aus den Bausteinen unten; mit einem `label` steht die Ansicht in der Befehlspalette. `icon` ist der Name eines von Brulions Symbolen, zum Beispiel `folder`, `star`, `calendar-check`, `chart-column`, `list-checks`.

| Baustein | Was er zeigt |
|---|---|
| `brulion.ui.column({ … })` | die Bausteine untereinander: der übliche äußerste Baustein |
| `brulion.ui.card({ … })` | die Bausteine in einer Karte |
| `brulion.ui.heading(text)` | eine Überschrift |
| `brulion.ui.text(text, muted)` | einen Absatz; mit `true` als zweitem Argument in einer zurückhaltenderen Farbe, mit `{ muted = true, icon = "flame", tone = "success" }` außerdem mit einem Symbol davor und in einer Farbe (`"success"`, `"danger"`, `"accent"`) |
| `brulion.ui.link(page, label, line)` | einen Link zu einer Seite; mit einer `line` (ab 1 gezählt) öffnet er die Seite dort |
| `brulion.ui.button(label, action, args, options)` | eine Schaltfläche, die eine der Aktionen der Ansicht aufruft; `options` kann ihr ein Tastenkürzel geben (`key = "space"`, `"1"`, `"u"`), sie zur Hauptschaltfläche machen (`primary = true`), sie einfärben (`tone = "success"`, `"danger"`, `"warning"`, `"info"`), eine zweite Zeile unter ihre Beschriftung setzen (`hint = "4 Tage"`) oder ein `icon` hinzufügen |
| `brulion.ui.markdown(text, options)` | Markdown, wie eine Notiz es zeigt — fett, Links, die ihre Seiten öffnen, Hervorhebungen, Listen; `{ size = "large" }` macht es größer, `{ muted = true }` zurückhaltender |
| `brulion.ui.stats({ { label = "Fällig", value = 12, tone = "accent" }, … })` | Zahlen nebeneinander, jede mit ihrer Beschriftung darunter |
| `brulion.ui.divider()` | eine dünne Linie quer über die Ansicht |
| `brulion.ui.menu(items, label)` | eine „⋯“-Schaltfläche mit einem Menü (die Einträge unten) |
| `brulion.ui.row({ … })` | eine Reihe: eine Karte mit Bedienelementen nebeneinander — Kontrollkästchen, Stepper, Texte, Links, Schaltflächen, Menüs |
| `brulion.ui.check(checked, action, args, { menu = …, label = … })` | das Kontrollkästchen einer Aufgabe: `checked` ist `true`, `false` oder `"skipped"` (durchgestrichen); `menu` öffnet sich mit einem Rechtsklick oder langem Drücken. Nur innerhalb einer Reihe |
| `brulion.ui.stepper({ value = 3, step = 1, unit = "kg", action = "set", args = { … } })` | eine Zahl mit − und +, die man auch eintippen kann; die Aktion bekommt die neue Zahl als `args.value`. Nur innerhalb einer Reihe |
| `brulion.ui.table(columns, rows)` | eine Tabelle: eine Liste von Überschriften und eine Liste von Zeilen, jede eine Liste von Texten. Am besten mit bis zu vier Spalten |
| `brulion.ui.chart({ kind = "line", labels = { … }, series = { { name = "…", values = { … } } } })` | ein Diagramm, `"line"` oder `"bar"`, eine Zahl pro Beschriftung |
| `brulion.ui.month({ month = "2026-11", days = { ["2026-11-03"] = { state = "done", action = "…", args = { … }, menu = { … } } } })` | einen Monat als Kalender, ein Quadrat für jeden Tag: `"done"` grün, `"missed"` rot, `"skipped"` durchgestrichen, `"due"` umrandet, `"future"` blass, `"rest"` schlicht; ein Tippen auf einen Tag mit einer `action` ruft sie auf, ein Rechtsklick oder langes Drücken öffnet sein `menu`. Die Wochen beginnen mit dem ersten Wochentag deines Notizbuchs, heute hat einen Ring |
| `brulion.ui.heatmap({ columns = { "3.11", "10.11" }, rows = { { label = "Brust", values = { 4200, 3900 }, texts = { … }, note = "3900 kg" } } })` | ein Raster aus Quadraten, eine Zeile pro Sache und eine Spalte pro Zeitraum (das Volumen des Trainings pro Muskel und Woche), jedes Quadrat umso kräftiger, je größer sein Wert im Vergleich zum größten der Zeile ist (`scale = "all"`: zum größten des ganzen Rasters); `nil` oder 0 ist ein leeres Quadrat. `texts` sind das, was ein Quadrat sagt, wenn du darauf zeigst oder tippst, `note` ein kurzer Text am Ende der Zeile |
| `brulion.ui.pictures({ "assets/katze.jpg", { src = "https://example.com/dog.jpg", alt = "Ein Hund auf einer Wiese", caption = "Rex" } }, { label = "Haustiere" })` | Bilder nebeneinander (bis zu acht): ein Bild deines Notizbuchs über seinen Pfad, so wie `brulion.attachments()` ihn nennt, oder eines aus dem Internet über seine Adresse. Die aus dem Internet erscheinen wie in Notizen — aus dem Cache dieses Geräts, heruntergeladen, sobald du auf **Bilder anzeigen** tippst oder wenn „Bilder aus dem Internet ohne Nachfrage anzeigen“ eingeschaltet ist. `alt` beschreibt ein Bild für einen Screenreader, `caption` steht darunter |
| `brulion.ui.empty(title, text, icon)` | was gezeigt wird, wenn es nichts zu zeigen gibt, mit einem Symbol deiner Wahl |
| `brulion.ui.open(label, view, params, options)` | öffnet eine andere Ansicht der Erweiterung, mit `params` für ihre Funktion; mit `options` wie bei einer Schaltfläche (`{ primary = true, icon = "play" }`) sieht es wie eine Schaltfläche aus |
| `brulion.ui.run(label, command)` oder `brulion.ui.run("Hinzufügen", "add", { icon = "plus" })` | eine Schaltfläche, die einen der Befehle der Erweiterung ausführt, mit einem Symbol, wenn du eins angibst |
| `brulion.ui.input({ placeholder = "…", label = "…", action = "add", submit = "Hinzufügen" })` | ein Textfeld mit einer Schaltfläche: Enter oder die Schaltfläche gibt der Aktion das Eingetippte als `args.value`, dann leert sich das Feld (`keep = true` behält den Text). `multiline = true` macht es mehrzeilig: dann Ctrl+Enter oder die Schaltfläche |
| `brulion.ui.select({ options = { "A", { label = "B", value = "b" } }, value = "b", action = "pick" })` | eine Schaltfläche mit der gewählten Option; ihr Menü listet alle auf, und eine Wahl gibt der Aktion den `value` der Option |
| `brulion.ui.slider({ value = 3, min = 1, max = 5, step = 1, unit = "", action = "set" })` | eine Zahl, auf einer Linie gewählt und daneben angezeigt; die Aktion bekommt sie als `args.value`, wenn du loslässt (oder eine Pfeiltaste drückst) |
| `brulion.ui.date({ value = "2026-11-21", action = "move" })` | einen Tag auf einer Schaltfläche, die einen Kalender öffnet; die Aktion bekommt den gewählten Tag — oder `""` für „Kein Datum“ |
| `brulion.ui.toggle(on, action, args, { label = "…" })` | einen Schalter; ein Tippen gibt der Aktion `args.value`, `true` oder `false` |
| `brulion.ui.progress(value, max, label)` oder `brulion.ui.progress({ value = 3, max = 4, label = "3 von 4", tone = "success" })` | einen Fortschrittsbalken, gefüllt bis `value` von `max` (1, wenn du es weglässt), mit seiner Beschriftung darüber; ein `tone` (`"success"`, `"danger"`, `"warning"`) färbt Beschriftung und Balken |
| `brulion.ui.header("Fitness", { text = "Trainings in deinem Tagebuch", button = brulion.ui.run("Training starten", "start") })` | die Kopfzeile deiner Seite: ihr Titel, eine leisere Zeile darunter und ein Knopf an ihrem Ende (`brulion.ui.button`, `brulion.ui.run` oder `brulion.ui.open`) |
| `brulion.ui.tabs({ { label = "Heute", view = "today", icon = "dumbbell" }, { label = "Fortschritt", view = "progress" } }, { selected = "today" })` | die Ansichten deiner Erweiterung als Reiter; der ausgewählte (`selected`) ist hervorgehoben (ohne ihn: die Ansicht, in der du bist), ein Tippen öffnet die Ansicht des Reiters |
| `brulion.ui.timer({ stop = "Überspringen" })` | der laufende Timer deiner Erweiterung (`brulion.timer`): seine Beschriftung, die verbleibende Zeit und ein Balken sowie ein Knopf, der ihn anhält; nichts, solange keiner läuft |
| `brulion.ui.pager("Woche 48", { previous = { label = "Vorige Woche", params = { week = 47 } }, next = { label = "Nächste Woche", params = { week = 49 } }, reset = { label = "Diese Woche", params = {} } })` | Pfeile um den Titel eines Zeitraums (wie der Monat der Gewohnheiten): jeder zeichnet deine Ansicht neu mit seinen `params`, `reset` ist ein leiser Knopf zurück zur Gegenwart (gib ihn nur an, solange ein anderer Zeitraum zu sehen ist); ← und → (Bild auf, Bild ab) wirken wie die Pfeile |
| `brulion.ui.builtinSlot(slot, ersatztext)` | fügt in einem `wrap`-Dekorator den eingebauten Inhalt des Platzes `slot` ein (bis zu 4 verschachtelte Dekoratoren, mit automatischem Rückfall auf die eingebaute Ansicht bei Fehlern); eigenständig angezeigt erscheint `ersatztext` |

Die sechs von `brulion.ui.input` bis `brulion.ui.progress` können in einer Reihe stehen oder allein auf einer eigenen Zeile, die sie dann ausfüllen.

Eine eigene Seite — eine Kopfzeile, Reiter zwischen deinen Ansichten und dein Timer:

```luau
brulion.view("heute", function(params)
    return brulion.ui.column({
        brulion.ui.header("Atmen", { text = "Vier Sekunden ein, vier aus", button = brulion.ui.run("Starten", "atmen") }),
        brulion.ui.tabs({ { label = "Heute", view = "heute", icon = "timer" }, { label = "Verlauf", view = "verlauf" } }),
        brulion.ui.timer({ stop = "Anhalten" }),
        brulion.ui.text("Drück Starten und atme mit dem Balken."),
    })
end, nil, { label = "Atmen", icon = "timer" })

brulion.view("verlauf", function(params)
    local week = params.week or 48
    return brulion.ui.column({
        brulion.ui.tabs({ { label = "Heute", view = "heute" }, { label = "Verlauf", view = "verlauf" } }),
        brulion.ui.pager(`Woche {week}`, {
            previous = { label = "Vorige Woche", params = { week = week - 1 } },
            next = { label = "Nächste Woche", params = { week = week + 1 } },
        }),
        brulion.ui.empty("Noch nichts", "Hier erscheinen deine Sitzungen.", "timer"),
    })
end)

brulion.command("atmen", function(ctx)
    brulion.timer(4 * 60, { label = "Atmen" })
    return "Atme"
end)
```

Ein **Menü** ist eine Liste von Einträgen: `{ label = "…", action = "…", args = { … } }` ruft eine der Aktionen der Ansicht auf, `{ label = "…", page = "…", line = 5 }` öffnet eine Seite, `{ label = "…", view = "…", params = { … } }` öffnet eine andere Ansicht der Erweiterung, `{ label = "…", journal = "2026-11-03" }` öffnet diesen Tag des Journals.

Die Funktion der Ansicht muss einen Baustein zurückgeben (eine Liste von Bausteinen wird als Spalte gezeigt): Eine Ansicht, die nichts zurückgibt, sagt das, statt leer zu bleiben. Einen Baustein, der nicht immer da ist, kannst du als `condition and brulion.ui.text("…") or nil` schreiben — ein `nil` in einer Spalte oder einer Reihe wird übersprungen, und eine `nil`-Zelle einer Tabelle bleibt leer.

**Aktionen** sind die Funktionen im dritten Argument, nach ihrem Namen. Eine Schaltfläche, ein Kontrollkästchen oder ein Stepper nennt eine davon und trägt `args` für sie — leg dort ab, was die Aktion braucht, etwa den `ref` und den `text` eines Blocks. Die Ansicht wird nach jeder Aktion neu gezeichnet und immer dann, wenn sich eine Notiz ändert; ihre Funktion sollte das Notizbuch daher jedes Mal neu lesen und nie fragen oder schreiben. Die Ansicht unten hat eine Aktion, die schreibt, also braucht ihre Seite `permissions: [write]`.

```luau
brulion.view("ideas", function(params)
    local rows = { brulion.ui.heading("Ideen") }
    for _, block in brulion.blocks({ tag = "idea" }) do
        table.insert(rows, brulion.ui.row({
            brulion.ui.text(block.text),
            brulion.ui.link(block.page),
            brulion.ui.button("Zu heute", "copy", { text = block.text, page = block.page }),
        }))
    end
    if #rows == 1 then
        return brulion.ui.empty("Noch keine Ideen", "Versieh eine Zeile mit dem Tag idea.")
    end
    return brulion.ui.column(rows)
end, {
    copy = function(args)
        brulion.appendToJournal(brulion.today(), `- {args.text} (aus [[{args.page}]])`)
    end,
}, { label = "Ideen", icon = "star" })
```

```luau
-- Der Monat des Journals: Tage mit einer Notiz sind grün, vergangene ohne Notiz rot. Jede offene
-- Aufgabe, die diesen Monat fällig ist, hat ein Menü, und ein Abhaken meldet sich mit Rückgängig.
brulion.view("journal-month", function(params)
    local today = brulion.today()
    local month = params.month or today:sub(1, 7)
    local days, written, day = {}, 0, month .. "-01"
    while day:sub(1, 7) == month do
        local state = if day > today then "future" elseif brulion.page(day) then "done" else "missed"
        written += if state == "done" then 1 else 0
        days[day] = { state = state, menu = { { label = "Journal öffnen", journal = day } } }
        day = brulion.addDays(day, 1)
    end
    local lines = {
        brulion.ui.heading(`{brulion.monthName(tonumber(month:sub(6, 7)))} {month:sub(1, 4)}`),
        brulion.ui.card({
            brulion.ui.text(`{written} Tage geschrieben`, { icon = "book-open", tone = "accent" }),
            brulion.ui.month({ month = month, days = days }),
        }),
    }
    local last = brulion.addDays(brulion.addMonths(month .. "-01", 1), -1)
    for _, task in brulion.query(`type:tasks status:open due:{month}-01..{last} sort:due`, 20).items do
        table.insert(lines, brulion.ui.row({
            brulion.ui.check(false, "set", { ref = task.ref, status = "x" }, {
                label = task.plain,
                menu = { { label = "Abbrechen", action = "set", args = { ref = task.ref, status = "-" } } },
            }),
            brulion.ui.text(task.plain),
            brulion.ui.text(task.due, { muted = true, icon = "calendar" }),
            brulion.ui.menu({ { label = "Ihre Seite öffnen", page = task.page } }),
        }))
    end
    return brulion.ui.column(lines)
end, {
    set = function(args)
        local ref = brulion.setTask(args.ref, args.status)
        return {
            message = if args.status == "x" then "Erledigt" else "Abgebrochen",
            tone = "success",
            button = { label = "Rückgängig", action = "set", args = { ref = ref, status = " " } },
        }
    end,
}, { label = "Der Monat im Journal", icon = "calendar" })
```

Wenn die Funktion viel zu berechnen hat, kann sie das Ergebnis zusammen mit `brulion.revision()` in einer Variablen aufbewahren und es erst dann neu berechnen, wenn sich diese Zahl geändert hat — die [[Gewohnheiten]] machen es so.

Die Ansicht unten nimmt, was du eingibst und auswählst: einen Schieberegler, eine Auswahl, eine Notiz, einen Tag und einen Schalter. Mit `panel = "journal"` ist sie außerdem ein Abschnitt des Seitenbereichs neben jedem Tag des Journals.

```luau
local mood = { level = 3, weather = "sonnig", walked = false }

brulion.view("mood", function(params)
    return brulion.ui.column({
        brulion.ui.heading(`Wie geht es dir am {params.date or brulion.today()}?`),
        brulion.ui.slider({ value = mood.level, min = 1, max = 5, step = 1, label = "Stimmung", action = "level" }),
        brulion.ui.select({
            options = { { label = "Sonne", value = "sonnig" }, { label = "Regen", value = "regnerisch" }, "Schnee" },
            value = mood.weather, label = "Wetter", action = "weather",
        }),
        brulion.ui.input({ placeholder = "Woran lag es?", action = "note", submit = "Aufschreiben" }),
        brulion.ui.row({
            brulion.ui.date({ value = params.date or brulion.today(), label = "Tag", action = "day" }),
            brulion.ui.toggle(mood.walked, "walked", nil, { label = "Ein Spaziergang" }),
        }),
        brulion.ui.progress({ value = mood.level, max = 5, label = `{mood.level} von 5`, tone = "accent" }),
    })
end, {
    level = function(args) mood.level = args.value end,
    weather = function(args) mood.weather = args.value end,
    walked = function(args) mood.walked = args.value end,
    day = function(args) mood.day = args.value end,
    note = function(args)
        local walk = if mood.walked then ", ein Spaziergang" else ""
        brulion.appendToJournal(mood.day or brulion.today(), `- Stimmung {mood.level}/5, {mood.weather}{walk}: {args.value}`)
        return "Notiert"
    end,
}, { label = "Stimmung", icon = "heart", panel = "journal" })
```

## Ansichten in einer Seite und im Seitenbereich
Eine Ansicht kann **innerhalb einer Seite** gezeichnet werden: Schreib einen `view`-Codeblock, dessen erste Zeile sie benennt — die ID der Erweiterung, ein Schrägstrich, der Name der Ansicht — und dessen weitere Zeilen ihre Parameter sind, `name: value`. Das `/`-Menü bietet jede Ansicht mit einem Label als **View: …** an, was den Block für dich schreibt. Die Ansicht funktioniert dort genauso wie für sich allein: Ihre Schaltflächen, Kontrollkästchen und Felder wirken, und sie folgt deinen Notizen. Unter ihren Parametern bekommt sie außerdem `page`, `path` und `date` der Seite. Ein Klick neben ihre Bedienelemente bearbeitet den Text des Blocks.

````markdown
```view
docs/mood
```
````

`panel = true` im letzten Argument einer Ansicht macht sie zu einem Abschnitt des **Seitenbereichs** neben jeder Seite und jedem Tag; `panel = "page"` nur neben Seiten, `panel = "journal"` nur neben Tagen des Journals. Auf einem Telefon ist der Seitenbereich die Schublade am rechten Rand. `panel = "sidebar"` setzt sie stattdessen in die **Seitenleiste** links, unter **Favoriten** und **Zuletzt verwendet**.

## Makros
`brulion.macro(name, function(ctx) … end, { description = "…", args = { "…" }, example = "…" })` gibt deinen Notizen ein **Makro**: `{{ext:<erweiterung>/<name> argumente}}` irgendwo in einer Notiz zeigt dort im Text, was die Funktion zurückgibt, immer aktuell. Die Erweiterung wird über ihre ID benannt (den Titel ihrer Seite in Kleinbuchstaben, ohne polnische Buchstaben und Umlaute, mit `-` statt Leerzeichen: „Wörter zählen“ wird zu `worter-zahlen`). Wenn du in einer Notiz `{{` tippst, werden die Makros mit ihren Beschreibungen angeboten.

- `ctx.args` ist die Liste der Argumente, durch Kommas getrennt: `{{ext:a/b Kniebeuge, 30}}` ergibt `{ "Kniebeuge", "30" }`; `ctx.text` sind sie so, wie sie geschrieben sind.
- `ctx.page` und `ctx.path` benennen die Notiz, in der das Makro steht, `ctx.date` ihren Tag, wenn sie ein Tag des Journals ist.
- Gib einen Text zurück, eine Zahl, `brulion.ui.text` (zurückhaltend oder in einer Farbe), `brulion.ui.link`, `brulion.ui.heading` (fett) — oder eine Liste davon. Es wird immer als Text gezeigt, nie als HTML.
- Ein Makro wird von selbst neu berechnet, wenn sich eine Notiz ändert, die es gelesen hat, und wenn sich eine der Einstellungen seiner Erweiterung ändert. Es darf weder eine Frage stellen noch etwas ändern — nichts schreiben, keine Einstellungen setzen, keine Timer, keine Benachrichtigungen —, und es hat eine Viertelsekunde Zeit.
- Ein Makro einer Erweiterung, die auf diesem Gerät noch nicht gelaufen ist, zeigt ein Schloss: Ein Klick zeigt den Code der Erweiterung, damit du ihn liest, bevor du ihn ausführst.
- Der Wert erscheint überall, wo der Text der Notiz erscheint: unter **Aufgaben**, in den Rückverweisen, den Ergebnissen einer Abfrage und den Zellen einer Datenbankansicht und in Blöcken, die du kopierst und in eine Mail oder ein Office-Programm einfügst. Exporte nach HTML, PDF und Word zeigen ihn ebenfalls; Markdown-Exporte und kopiertes Markdown behalten das Makro so, wie es geschrieben ist.

```luau
brulion.macro("words", function(ctx)
    local name = ctx.args[1] or ctx.page
    local n = 0
    for _ in (brulion.read(name) or ""):gmatch("%S+") do
        n += 1
    end
    return { brulion.ui.heading(tostring(n)), " Wörter in ", brulion.ui.link(name) }
end, { description = "Wie viele Wörter eine Seite hat", args = { "Seite" }, example = "Dom" })
```

## Vorlagenvariablen
`brulion.variable(name, function(ctx) … end, { description = "…" })` gibt deinen [[Journal, Kalender und Vorlagen|Vorlagen]] eine Variable: `{{<erweiterung>/<name>}}` in einer Vorlage wird durch das ersetzt, was die Funktion zurückgibt, wenn die Vorlage verwendet wird — Markdown, so viele Zeilen du willst. `ctx.date` ist der Tag, für den die Vorlage ausgefüllt wird. Anders als bei einem Makro wird der Wert einmal in die Notiz geschrieben.

```luau
brulion.variable("agenda", function(ctx)
    local day = ctx.date or brulion.today()
    local lines = {}
    for _, task in brulion.query("type:tasks status:open sort:due", 50).items do
        if task.due and task.due <= day then
            table.insert(lines, `- [ ] {task.plain} ([[{task.page}]])`)
        end
    end
    return if #lines > 0 then table.concat(lines, "\n") else "- Nichts fällig"
end, { description = "Offene Aufgaben, die bis zum Tag der Notiz fällig sind" })
```

## Reaktionen
`brulion.on(event, function(e) … end)` führt die Funktion aus, wenn etwas passiert:

| Ereignis | Wann | `e` |
|---|---|---|
| `"save"` | gleich nachdem dieses Gerät eine Seite gespeichert hat | `page`, `path` |
| `"change"` | nachdem sich irgendwo Notizen geändert haben — durch dein Tippen, eine Synchronisierung, ein anderes Programm, **eine andere Erweiterung** —, sobald sich die Änderungen gesetzt haben | `pages` (ihre Namen; auch eine gelöschte Seite), `paths`, `by` (die anderen Erweiterungen, die geschrieben haben), `sources` (`"app"`, `"extension"`, `"sync"`, `"other"`) |
| `"task"` | eine Aufgabe wurde abgehakt, wieder geöffnet, abgebrochen oder in Arbeit gesetzt | die Aufgabe als Block, mit `task` (ihr Status jetzt), `previous`, `source` und `by` |
| `"journal"` | die Notiz eines Tages wurde angelegt: mit der ersten Zeile, die hineingeschrieben wird, nicht schon beim Öffnen des Tages | `date`, `page`, `path`, `source`, `by` |
| `"open"` | das Notizbuch wurde geöffnet (einmal, nachdem die Erweiterungen geladen wurden) | `date` |
| `"day"` | ein neuer Tag hat begonnen, während Brulion läuft | `date`, `previous` |
| `"timer"` | der eigene Timer der Erweiterung ist abgelaufen, auch während Brulion geschlossen war (`late`) | `label`, `seconds`, `late` |
| `"route"` | der Bildschirm zeigt etwas anderes: eine Seite, einen Tag, eine Ansicht | `view`, `page`, `path`, `date`, `previous`, `extension`, `name` |

Eine Reaktion hört nie, was ihre eigene Erweiterung geschrieben hat — so antwortet sie nie sich selbst —, aber sie hört jede andere Erweiterung: Eine Aufgabe, die in der Ansicht einer Erweiterung abgehakt wird, erreicht die Seite, die eine andere führt. Erweiterungen, die einander antworten, hören nach vier Runden auf. Eine Synchronisierung bringt, was die Erweiterungen eines anderen Geräts geschrieben haben, mit `source = "sync"`, über Syncthing oder ein anderes Programm mit `"other"`: Eine Reaktion, die bei jedem Ereignis etwas hinzufügt, sollte nur auf `"app"` und `"extension"` antworten, sonst kommt die Zeile einmal von jedem Gerät. Eine Reaktion kann keine Frage stellen (eine Benachrichtigung darf sie zeigen), und eine, die dreimal hintereinander fehlschlägt, wird abgeschaltet, bis die Erweiterung neu geladen wird.

Wie viel sich auch auf einmal ändert: Eine Reaktion bekommt ein `"change"` mit allen Seiten und höchstens 200 der anderen Ereignisse, nach einer ersten Synchronisierung tausender Notizen also die neuesten 200 Tage, und die Konsole sagt, dass es mehr waren. Die Reaktionen einer Erweiterung schreiben höchstens 5000 Mal und fügen höchstens 4 MB in einer Stunde hinzu, fragen das Modell höchstens 30 Mal und zeigen höchstens 10 Meldungen, und von einer Seite, die sie und ein anderes Gerät abwechselnd ändern, erfahren sie 30 Mal. Wollen sie mehr schreiben oder fragen oder legen sie als Antwort auf ein anderes Gerät immer neue Seiten an (mehr als 100 Mal ohne eine Stunde Pause; Male mit weniger als 30 Sekunden Abstand zählen als eines, das kann also auch eine Synchronisierung auslösen, die länger als 50 Minuten Seiten bringt), schaltet Brulion die Reaktionen dieser Erweiterung auf diesem Gerät aus und sagt dir, warum. Ihre Befehle laufen weiter. Eine elfte Meldung in einer Stunde wird nur nicht gezeigt. Zwei Geräte, die unter diesen Grenzen bleiben und nur vorhandene Seiten ändern, bemerkt Brulion nicht. Damit die Reaktionen wieder laufen, schalte die Erweiterung auf der Seite **Erweiterungen** aus und wieder ein. Das Tippen wartet nie auf eine Reaktion. Keine läuft, während Brulion gesperrt ist (was inzwischen geschah, erfährt sie nach dem Entsperren), im **Eingeschränkten Modus** oder für eine Erweiterung, die ausgeschaltet ist oder deren Code du hier nicht freigegeben hast. Die Browser-Version führt keine Reaktionen aus, auch nicht die von WASM-Plugins.

```luau
local hier = { app = true, extension = true }   -- "sync" und "other" können ein anderes Gerät sein

-- Eine Zeile im heutigen Journal für jede Aufgabe, die auf diesem Gerät erledigt wird.
brulion.on("task", function(e)
    if e.task == "x" and hier[e.source] then
        brulion.appendToJournal(brulion.today(), `- Erledigt: {e.plain} ([[{e.page}]])`)
    end
end)

-- Die Notiz eines neuen Tages bekommt eine Zeile, mit der sie anfängt.
brulion.on("journal", function(e)
    if hier[e.source] then
        brulion.appendToPage(e.path, "- Drei Dinge für heute:")
    end
end)
```

## Fragen

| Funktion | Was du bekommst |
|---|---|
| `brulion.ask(question)` | eine Zeile Text, die du eingetippt hast; einen leeren Text, wenn du das Fenster geschlossen hast |
| `brulion.choose(question, { "A", "B" })` | die Option, auf die du getippt hast; `nil`, wenn du das Fenster geschlossen hast |
| `brulion.form(title, fields)` | Zahlen, jede mit − und +, und Textzeilen: `{ key = Zahl oder Text }`; `nil`, wenn du das Fenster geschlossen hast |

Ein Zahlenfeld eines Formulars ist `{ key = "reps", label = "Wiederholungen", value = 8, step = 1, unit = "" }`, ein Textfeld `{ key = "name", label = "Name", kind = "text", value = "", placeholder = "z. B. Meditation" }` — der Platzhalter ist das graue Beispiel im leeren Feld. Fragen funktionieren in Befehlen und in Aktionen, nicht in Ansichten oder Reaktionen und nicht, während die Seite lädt. Ein Dialog zeigt höchstens die ersten 10 000 Zeichen des Texts einer Frage; `brulion.choose` nimmt bis zu 500 Optionen und `brulion.form` bis zu 50 Felder.

```luau
brulion.command("walk", function(ctx)
    local answer = brulion.form("Ein Spaziergang", {
        { key = "km", label = "Strecke", value = 3, step = 0.5, unit = "km" },
        { key = "min", label = "Zeit", value = 40, step = 5, unit = "min" },
        { key = "where", label = "Wo", kind = "text", value = "", placeholder = "z. B. im Park" },
    })
    if answer == nil then
        return nil
    end
    local km, min = brulion.formatNumber(answer.km), brulion.formatNumber(answer.min)
    local where = if answer.where ~= "" then ` ({answer.where})` else ""
    brulion.appendToJournal(brulion.today(), `- Spaziergang: {km} km in {min} min{where}`)
    return "Der Spaziergang steht im heutigen Journal"
end, { label = "Spaziergang eintragen" })
```

## Einstellungen
`brulion.settings({ … })` gibt der Erweiterung eigene Einstellungen und Schaltflächen daneben: **Einstellungen → Erweiterungen** zeigt sie unter der Erweiterung, wo du sie änderst (dasselbe unter **Einstellungen** in der Ecke ihrer Seite). `brulion.setting(key)` liest eine; `brulion.setSetting(key, value)` ändert eine aus dem Code heraus. Sie werden auf diesem Gerät gespeichert, nicht im Notizbuch: Ein Telefon und ein Computer können jeweils eigene haben.

| Eine Einstellung | Was sie ist |
|---|---|
| `{ key = "budget", label = "Monatsbudget", value = 2000, step = 100, unit = "€" }` | eine Zahl mit − und +, die man auch eintippen kann |
| `{ key = "currency", label = "Währung", value = "€" }` | eine Zeile Text |
| `{ key = "cents", label = "Cent anzeigen", value = false }` | ein Schalter |
| `{ key = "period", label = "Zeitraum", options = { "Monat", "Woche" } }` | eine der Optionen |
| `{ key = "days", label = "Tage zurück", value = 7, min = 1, max = 31 }` | eine Zahl, die zwischen `min` und `max` bleibt |
| `{ key = "list", label = "Läden", value = "", multiline = true }` | mehrere Zeilen Text |
| `{ key = "token", label = "Token", value = "", secret = true }` | eine Zeile Text, beim Tippen verborgen |
| `{ key = "now", kind = "button", label = "Jetzt zählen", command = "count", button = "Zählen" }` | eine Schaltfläche, die einen Befehl der Erweiterung ausführt (auch `icon = "…"`, `tone = "accent"` oder `"danger"`) |
| `{ key = "more", kind = "heading", label = "Mehr" }` | eine Überschrift über den Einstellungen danach |

`value` ist ihr Wert, bis du ihn änderst, `description = "…"` ein Satz darunter. Eine Schaltfläche und eine Überschrift haben keinen Wert. Das [[Training]] hat auch eine: die Pause zwischen den Sätzen.

```luau
brulion.settings({
    { key = "glass", label = "Ein Glas", value = 250, step = 50, unit = "ml" },
    { key = "goal", label = "Tagesziel", value = 2000, step = 250, unit = "ml" },
    { key = "drink", kind = "button", label = "Jetzt ein Glas", command = "water", button = "Trinken", icon = "plus" },
})

brulion.command("water", function(ctx)
    local glass, goal = brulion.setting("glass"), brulion.setting("goal")
    brulion.appendToJournal(brulion.today(), `- Wasser: {glass} ml`)
    local drunk = 0
    for _, block in brulion.blocks({ page = brulion.today() }) do
        drunk += tonumber(block.text:match("^Wasser: (%d+) ml")) or 0
    end
    return `Heute {drunk} von {goal} ml`
end, { label = "Ein Glas Wasser" })
```

## Timer
`brulion.timer(seconds, { label = "Tee", message = "Der Tee ist fertig." })` startet den eigenen Timer der Erweiterung: Sein Countdown erscheint in jeder Ansicht unter der oberen Leiste (mit ×, um ihn anzuhalten), und wenn die Zeit um ist, sagt eine Benachrichtigung „Tee ist vorbei“ mit deiner Nachricht. Jede Erweiterung hat einen Timer — ein neuer ersetzt ihn —, `brulion.stopTimer()` hält ihn an, und `brulion.on("timer", function(e) … end)` läuft, wenn er endet (`e.label`, `e.seconds`, `e.late`).

Unter Android kommt die Benachrichtigung auch, wenn Brulion geschlossen ist: Das Ende des Timers wird beim Start als Alarm gestellt (und beim Anhalten zurückgenommen). Auf einem Computer kommt sie, solange Brulion läuft — auch im Infobereich bei geschlossenem Fenster —, im Browser, solange sein Tab offen ist. Wird Brulion während eines Timers neu gestartet, zählt er weiter; ein Timer, der in der Zwischenzeit abgelaufen ist, führt seine `"timer"`-Reaktionen aus, wenn das Notizbuch geöffnet wird, mit `e.late` gleich true.

```luau
brulion.command("tea", function(ctx)
    brulion.timer(4 * 60, { label = "Tee", message = "Der Tee ist fertig: Nimm den Beutel heraus." })
    return "Vier Minuten"
end, { label = "Tee-Timer" })

brulion.on("timer", function(e)
    brulion.appendToJournal(brulion.today(), `- {os.date("%H:%M")} {e.label} ({e.seconds // 60} min)`)
end)
```

## Benachrichtigungen
`brulion.notify("Der Bericht ist morgen fällig.", { title = "Bericht", page = "Arbeit" })` zeigt dir eine Benachrichtigung: eine Systembenachrichtigung oder, während Brulion im Vordergrund ist, eine Meldung in der App, mit dem Namen der Erweiterung im Titel. `title` sagt, worum es geht, `page` ist eine Seite, die sich öffnet, wenn du darauf tippst; beides kann wegfallen. Eine Erweiterung braucht dafür keine Berechtigung — eine Benachrichtigung ändert keine Notiz.

Sie gibt `true` zurück, wenn die Benachrichtigung gezeigt wurde, sonst `false` und den Grund: `"turned off"`, wenn du Benachrichtigungen von Erweiterungen unter **Einstellungen → Erweiterungen** ausgeschaltet hast, `"too many: at most 10 an hour"` (eine Erweiterung zeigt höchstens 10 pro Stunde), `"empty"` für einen Text aus nichts als Leerzeichen, `"not available here"`, wo keine App sie zeigt (die Befehlszeile). Ein Makro, eine Vorlagenvariable und der Code einer Erweiterung, während sie lädt, bekommen ebenfalls `false`: Benachrichtige aus einem Befehl, der Aktion einer Ansicht oder einer Reaktion. Der Text wird auf 1000 Zeichen gekürzt, der Titel auf 80.

```luau
brulion.command("due-soon", function(ctx)
    local due = brulion.query("type:tasks status:open due:today..+3d", 20)
    if due.total == 0 then
        return "In den nächsten drei Tagen ist nichts fällig"
    end
    local shown, why = brulion.notify(`{due.total} Aufgaben sind in den nächsten drei Tagen fällig`, { title = "Bald fällig" })
    return if shown then "Benachrichtigt" else `Nicht benachrichtigt: {why}`
end, { label = "Sag mir, was bald fällig ist" })
```

## Gemeinsamer Code
`brulion.require("Shared helpers")` gibt, was der Code einer anderen Erweiterungsseite zurückgibt — meist eine Tabelle von Funktionen, die mehrere Erweiterungen verwenden, damit nicht jede ihre eigene Kopie mitbringen muss. Diese Seite ist eine Erweiterung wie jede andere (mit dem Tag `extension`, ihr Code in `luau`-Blöcken, am Ende ein `return`), und sie läuft erst, wenn du sie auf diesem Gerät freigegeben hast. Jede Erweiterung, die sie verwendet, bekommt eine eigene Kopie davon, mit ihren eigenen Berechtigungen: Gemeinsamer Code kann nie mehr tun, als die Erweiterung darf, die ihn verwendet. Wenn sich die gemeinsame Seite ändert, werden die Erweiterungen, die sie verwenden, neu geladen.

```luau
-- Die Seite „Shared helpers“ endet mit `return M`: einer Tabelle von Funktionen.
local shared = brulion.require("Shared helpers")

brulion.command("open-tasks", function(ctx)
    return shared.count(brulion.query("type:tasks status:open", 1).total, "offene Aufgabe", "offene Aufgaben")
end, { label = "Wie viele offene Aufgaben" })
```

## KI
`brulion.ai("Frage")` fragt das Modell, das unter **Einstellungen → KI** gewählt ist, und gibt seine Antwort als Text zurück; eine Tabelle fügt `system`, `model`, `maxTokens`, `effort`, `thoughts = true` hinzu (die `thoughts` der Antwort: was das Modell gedacht hat — Claudes Zusammenfassung seines Nachdenkens, das Reasoning eines Servers, die Gedanken des Modells auf dem Gerät), `images` (Bilder des Notizbuchs für ein Modell, das sehen kann: `brulion.ai({ prompt = "Was steht da?", images = { "quittung.jpg" } })`), `messages` für eine Unterhaltung und `tools`, die das Modell aufrufen darf. Die Seite braucht die Berechtigung `ai`. Ohne Anbieter in den Einstellungen oder wenn er mit einem Fehler antwortet, ist der Aufruf ein Fehler, den dein Code mit `pcall` abfangen kann; eine Antwort darf bis zu 5 Minuten dauern, und die Anfrage endet, wenn du die App sperrst, die Erweiterung ausschaltest oder ein anderes Notizbuch öffnest. Bilder lassen sich noch nicht senden: Eine Anfrage mit `images` ist ein Fehler. Die Browser-Version fragt kein Modell. Mehr unter [[KI]].

`brulion.aiModel()` sagt, welches Modell das ist — `{ provider, model, name, onDevice, small, trained, … }` oder `nil`, wenn keines eingerichtet ist —, damit dein Code ein kleines Modell auf dem Gerät um weniger bitten kann: `local m = brulion.aiModel(); if m and m.onDevice then … end`.

## Die App
`brulion.app` ist Brulion selbst: was es zeigt, seine Befehle, die Einstellungen dieses Geräts und die des Notizbuchs, seine Farben und seine Werkzeugleiste, Statusleiste und Menüs. Lesen braucht nichts; Ändern braucht die Berechtigung `app` (`permissions: [app]`). Was es ändert, ist die App auf diesem Gerät — wie die Einstellungen, die du von Hand änderst —, und was eine Erweiterung in die App gesetzt hat, verschwindet, wenn sie ausgeschaltet wird.

| Funktion | Was sie tut |
|---|---|
| `brulion.app.state()` | was auf dem Bildschirm ist: `view` (`"journals"`, `"page"`, `"calendar"` …), `page`, `date`, `dark`, `touch`, `narrow`, `width`, `height`, `platform`, `language` |
| `brulion.app.commands()` | die Befehle der Befehlspalette, jeder als `{ id, title, shortcut, enabled }` |
| `brulion.app.run(id)` | führt einen davon aus: `brulion.app.run("go.calendar")`, `brulion.app.run("theme.toggle")` |
| `brulion.app.settings()` | die Einstellungen, die eine Erweiterung ändern darf, mit ihren Werten und dem, was sie annehmen: die dieses Geräts (`scope = "device"`), dann die eigenen des Notizbuchs (`scope = "notebook"`, in `.brulion/config.json` gespeichert und synchronisiert: `journalsFolder`, `journalFileFormat`, `journalTemplate`, `templatesFolder`, `newPagesFolder`, `weekStartsOn`, `defaultReminderTime`, bei den Lernkarten `flashcards.tags`, `flashcards.clozeBold` …, `themePage`) |
| `brulion.app.get(key)`, `brulion.app.set(key, value)` | eine Einstellung: `brulion.app.set("density", "compact")`, `brulion.app.set("focusMode", true)`, `brulion.app.set("editorFontSize", 18)`; die des Notizbuchs für alle seine Geräte: `brulion.app.set("journalsFolder", "Tagebuch")`, `brulion.app.set("weekStartsOn", "sunday")`, `brulion.app.set("themePage", "Designs/Sepia.md")`; `brulion-cli extension run` liest nur die des Notizbuchs (`brulion.app.get("journalsFolder")`) |
| `brulion.app.navigate(view)` | zeigt eine Ansicht: `"calendar"`, `"tasks"`, `{ view = "tasks", query = "status:open" }` |
| `brulion.app.open(page, { line = 12, side = true })` | öffnet eine Seite, an einer Zeile, im Seitenbereich |
| `brulion.app.back()` | geht zurück |
| `brulion.app.toast(text, { tone = "success", button = { label = "Rückgängig", command = "undo" } })` | eine Meldung, mit einer Schaltfläche, die einen der Befehle der Erweiterung ausführt |
| `brulion.app.theme({ … })` | Brulions Farben, Ecken und Schriften, solange die Erweiterung läuft (unten) |
| `brulion.app.contribute(place, item)` | setzt eine Schaltfläche oder einen Eintrag in die App (unten) |
| `brulion.app.remove(place, id)`, `brulion.app.contributions()` | nimmt einen wieder weg; listet die aller Erweiterungen auf |
| `brulion.app.inputRule({ match = "->", replace = "→" })`, `brulion.app.inputRules()` | Text, der beim Tippen ersetzt wird (unten); die Regeln aller Erweiterungen |
| `brulion.app.tagStyle({ tag = "dringend", tint = "danger" })`, `brulion.app.tagStyles()` | Blöcke mit einem Tag, in einer Farbe gezeichnet (unten); die Stile aller Erweiterungen |
| `brulion.app.replaceView("tasks", "board")`, `brulion.app.replacedViews()` | eine deiner Ansichten, gezeigt anstelle einer eingebauten (unten); die Ersetzungen aller Erweiterungen |
| `brulion.app.decorate(spec)`, `brulion.app.decorators(slot)` | umhüllt oder erweitert einen Platz (`page.header`, `page.footer`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer`, `agents.mentionProvider` oder eine eingebaute Ansicht) mit `brulion.ui`-Bausteinen und `brulion.ui.builtinSlot`; listet aktive Dekoratoren auf |

Navigieren (`navigate`, `open`, `back`, `run`) und Meldungen geschehen nach dem Aufruf — in Befehlen, Aktionen und Reaktionen, nicht während die Seite lädt. `"route"` unter den Reaktionen läuft, wenn der Bildschirm etwas anderes zeigt: `e.view`, `e.page`, `e.date`.

**Farben.** `brulion.app.theme` nimmt die Namen von Brulions Design-Tokens: `bg`, `bgElevated`, `bgSunken` (die Flächen), `fg`, `fgMuted` (Text), `accent`, `link`, `tagFg`, `border`, `selection`, `mark` (Hervorhebungen), `danger`, `warning`, `success` und weitere, die Ecken `radius`, `radiusSm`, `radiusLg`, den Abstand zwischen den Dingen `space` (3 bis 6, normalerweise 4) und die Schriften `fontUi`, `fontSans`, `fontSerif`, `fontMono`. Eine Farbe ist `"#rrggbb"`; Farben für nur einen Modus kommen in `dark = { … }` oder `light = { … }`. Ein falsch geschriebener Name ist ein Fehler, der den richtigen nennt. Dieselben Namen, als einfache Zeilen in einem `theme`-Block, ergeben eine Design-Seite, die gar keinen Code braucht ([[Erste Schritte#Designs|Designs]]); die Farben einer Erweiterung legen sich darüber.

```luau
-- Sepia: papierfarbene Seiten im hellen Modus, ein Akzent in Petrol, rundere Ecken.
brulion.app.theme({
    accent = "#1f8a80",
    radius = 9,
    light = { bg = "#f4ecd8", bgElevated = "#fbf5e6", bgSunken = "#ebe1c8", fg = "#3b2f20" },
    dark = { bg = "#14110c" },
})
```

**Schaltflächen, Einträge und Platz-Dekoratoren.** `brulion.app.contribute(place, item)` setzt einen Eintrag an einen von fünfzehn Orten: `"toolbar"` (eine Schaltfläche der oberen Leiste), `"statusbar"` (ein Text am unteren Fensterrand), `"sidebar"` (ein Eintrag der Seitenleiste), `"pageMenu"` (das Menü einer Seite), `"blockMenu"` (das Menü eines Blocks), `"slash"` (das `/`-Menü), `"tabMenu"` (das Menü eines Tabs), `"folderMenu"` (das Menü einer Zeile im Ordnerbaum), `"bottomNav"` (eine Schaltfläche der unteren Navigation auf dem Telefon), `"keyboardToolbar"` (eine Schaltfläche der Bearbeitungsleiste über der Tastatur des Telefons), `"share"` (eine Aktion der Teilen-Dialoge), `"page.header"` (im Seitenkopf), `"page.footer"` (in der Seitenfußzeile auf Desktop und Telefon), `"agents.composer.controls"` (in der Steuerleiste des Agenten-Eingabefelds) und `"agents.composer.below"` (unter dem Agenten-Eingabefeld). Ein Eintrag hat eine `id`, ein `label`, ein `icon` und sagt, was er tut: `command` (einer der Befehle der Erweiterung), `view`, `page`, `run` (ein Befehl der Befehlspalette) oder, im `/`-Menü, `insert` (Text, der geschrieben wird). Dieselbe `id` noch einmal ersetzt den Eintrag — ein Text in der Statusleiste, der etwas zählt, trägt sich einfach erneut ein. Das Label ist dein Text: Brulion übersetzt es nicht.

`brulion.app.decorate(spec)` registriert einen typisierten Platz-Dekorator in fünf Modi (`single`, `list`, `keyed`, `chain`, `wrap`) — darunter `page.header`, `page.footer`, `agents.composer.below`, `agents.toolCard` (nach Werkzeugart oder Titel), `note.blockRenderer` (nach eigener Codeblock-Sprache, ohne eingebaute `calc`, `dataview`, `mermaid`, `chart`, `base` oder `view` zu überschreiben), `agents.mentionProvider` (`@`-Erwähnungen bei Agenten) sowie eingebaute Ansichten. `wrap`-Dekoratoren zeigen den eingebauten Inhalt über `brulion.ui.builtinSlot` bis zu 4 Ebenen tief an und fallen bei Fehlern automatisch auf die eingebaute Oberfläche zurück; Einstellungen und Erweiterungen sind geschützt und können nie umhüllt oder ersetzt werden.

Was ein Befehl bekommt, hängt davon ab, wo er gewählt wurde: die Seite eines Tabs als `ctx.page`; im Ordnerbaum den Pfad der Zeile als `ctx.path` und den Ordner als `ctx.folder` oder die Seite als `ctx.page`; in der Leiste über der Tastatur den Block, den du bearbeitest, `ctx.block`, und was darin ausgewählt ist, `ctx.selection`; in einem Teilen-Dialog das Geteilte, `ctx.shared` — `text`, `title`, `incoming` (`true`, wenn eine andere App es mit Brulion geteilt hat, `false` für eine Seite, die über Brulions „Seite exportieren“ geteilt wird) und, bei Dateien, `files`. Eine Teilen-Aktion führt nur einen Befehl aus, und sie übernimmt das Geteilte: Brulion speichert dann selbst nichts. Die untere Navigation und die Leiste über der Tastatur zeigen nur Symbole, daher brauchen ihre Schaltflächen ein `icon`. Auf der unteren Navigation ist Platz für 2 Schaltflächen aller Erweiterungen zusammen — sie kommen nach ihren Ansichten und nehmen nie den Platz einer davon ein —, in der Leiste über der Tastatur für 4 Schaltflächen einer Erweiterung (8 insgesamt), für 4 Teilen-Aktionen (8 insgesamt), in `page.header` und `page.footer` für je 4 pro Erweiterung (12 insgesamt), in `agents.composer.controls` für 2 (6 insgesamt) und in `agents.composer.below` für 2 (4 insgesamt); jeder andere Ort nimmt 16 Einträge einer Erweiterung.

```luau
-- Die heute fälligen offenen Aufgaben in der Statusleiste, immer aktuell, und ein `/`-Eintrag für eine Besprechung.
local function count()
    local due = brulion.query("type:tasks status:open due:<=today", 1).total
    brulion.app.contribute("statusbar", {
        id = "due",
        label = if due == 0 then "Nichts fällig" else `{due} heute fällig`,
        icon = "calendar-check",
        run = "go.tasks",
    })
end

count()
brulion.on("change", function(e)
    count()
end)

brulion.app.contribute("slash", {
    id = "meeting",
    label = "Besprechungsnotizen",
    insert = "## Besprechung\n- Wer:\n- Entscheidungen:\n- [ ] Nächster Schritt",
})
```

```luau
-- Alles Geteilte als Lesezeichen gespeichert, und eine Schaltfläche über der Tastatur des Telefons,
-- die den Block, den du bearbeitest, als wichtig markiert.
brulion.command("bookmark", function(ctx)
    if not ctx.shared then
        return
    end
    brulion.appendToPage("Lesezeichen", `- {ctx.shared.title}: {ctx.shared.text:sub(1, 200)}`)
    return "Als Lesezeichen gespeichert"
end, { palette = false })

brulion.command("important", function(ctx)
    if ctx.block then
        brulion.setProperty(ctx.block.ref, "wichtig", "ja")
    end
end, { palette = false })

brulion.app.contribute("share", { id = "bookmark", label = "Lesezeichen", icon = "bookmark", command = "bookmark" })
brulion.app.contribute("keyboardToolbar", { id = "important", label = "Wichtig", icon = "flag", command = "important" })
```

**Beim Tippen.** `brulion.app.inputRule({ match, replace })` ersetzt Text in dem Moment, in dem du ihn tippst: `->` wird zu `→`, wenn du das `>` tippst. Ein Ctrl+Z holt zurück, was du getippt hast. Mit `word = true` wird nur ein ganzes Wort ersetzt, sobald du danach ein Leerzeichen oder ein Satzzeichen tippst. Das funktioniert auch im Quelltextmodus. Nichts wird ersetzt in Code, Formeln, Linkzielen, Webadressen oder dem Frontmatter, und auch nicht beim Einfügen. Brulion bringt keine eigenen Regeln mit — eine Erweiterung deklariert die, die du willst —, und `brulion.app.remove("inputRule", "->")` nimmt eine wieder weg.

```luau
-- Pfeile und Gedankenstriche beim Tippen und ein korrigiertes Wort.
brulion.app.inputRule({ match = "->", replace = "→" })
brulion.app.inputRule({ match = "<-", replace = "←" })
brulion.app.inputRule({ match = "--", replace = "–" })
brulion.app.inputRule({ match = "...", replace = "…" })
brulion.app.inputRule({ match = "nciht", replace = "nicht", word = true })
```

**Blöcke nach Tag.** `brulion.app.tagStyle({ tag, tint })` zeichnet jeden Block mit diesem Tag auf einem farbigen Hintergrund mit einem Balken am linken Rand. Der `tint` ist eine der Farben des Designs — `"accent"`, `"success"`, `"danger"`, `"warning"`, `"info"`, `"neutral"`, die dem hellen und dem dunklen Modus folgen — oder eine Farbe `"#rrggbb"`. `fill = false` behält nur den Balken, `bar = false` nur den Hintergrund. Ein Stil für `projekt` färbt auch `#projekt/haus`. Exporte nach HTML, PDF und Word zeigen die Farben ebenfalls (PDF und Word: den Hintergrund).

```luau
-- Dringende Blöcke auf Rot, wartende mit einem bernsteinfarbenen Balken.
brulion.app.tagStyle({ tag = "dringend", tint = "danger" })
brulion.app.tagStyle({ tag = "wartet", tint = "warning", fill = false })
brulion.app.tagStyle({ tag = "idee", tint = "#8e6cd8" })
```

**Deine eigene Ansicht statt einer eingebauten.** `brulion.app.replaceView("tasks", "board")` zeigt deine Ansicht `board` überall dort, wo sonst Aufgaben erscheinen würde — über die untere Navigation, die Symbolleiste, einen Link. Die Ansichten, die du ersetzen kannst: `"journals"`, `"tasks"`, `"calendar"`, `"habits"`, `"graph"`, `"allPages"`, `"tags"`, `"search"`. Die Ansicht bekommt die eigenen Parameter der Route (die `query` eines Aufgaben-Links), und ihr Kopf hat **Integrierte Ansicht**, um die eigene Ansicht der App zu öffnen. Schalte die Erweiterung aus, und die eingebaute Ansicht ist wieder da.

```luau
-- Aufgaben als eigenes Board.
brulion.view("board", function(params)
    return brulion.ui.heading(`Offene Aufgaben: {brulion.query("type:tasks status:open").total}`)
end, nil, { label = "Board" })
brulion.app.replaceView("tasks", "board")
```

Ein KI-Agent, mit dem du arbeitest, kann all das in der laufenden App auf einmal tun, ohne eine Seite — und du kannst es im Menü **Live** der oberen Leiste rückgängig machen. Siehe [[Erweiterungen]] und die Referenz für Entwickler.

## Luau in Kürze
- Texte werden mit `..` verbunden oder mit Backticks und geschweiften Klammern geschrieben: `` `{n} Seiten` ``. Eine Liste ist `{ "a", "b" }` und zählt ab 1; `#list` ist ihre Länge; `for i, item in list do … end` geht sie durch.
- `local` legt eine Variable an, `function … end` eine Funktion, `--` beginnt einen Kommentar, `~=` heißt „ungleich“, `nil` heißt „nichts“.
- Namen von Variablen und Funktionen schreibst du ohne Umlaute und ß (`zaehle`, nicht `zähle`); in Texten in Anführungszeichen sind sie kein Problem.
- Ein Text zählt seine Bytes, nicht seine Buchstaben: `#"Grüße"` ist 7. Nimm `utf8.len(text)` für Buchstaben, `brulion.fold` zum Vergleichen, `brulion.sorted` zum Sortieren.
- Eine Zahl wird mit Punkt geschrieben: `82.5`. Zeig sie mit `brulion.formatNumber` an.
- `brulion.now()` ist Datum und Uhrzeit von jetzt, `os.date("%H:%M")` nur die Uhrzeit.
- Es gibt keine Dateien, kein Netzwerk und keine anderen Programme: nur `brulion`.

## Grenzen
Ein Aufruf in der App darf 5 Sekunden dauern (2 Sekunden in der Luau-Konsole; die Zeit, in der du eine Frage beantwortest, zählt nicht) — ein Makro eine Viertelsekunde, eine Vorlagenvariable eine Sekunde —, und alle Erweiterungen zusammen haben 64 MB Speicher; wird eins davon überschritten, wird der Aufruf abgebrochen, und der Rest läuft weiter. Ein Makro zeigt höchstens 400 Zeichen; die Makros einer Seite haben zusammen 2 Sekunden. Eine Ansicht zeigt bis zu 2000 Zeilen, eine Reihe bis zu 24 Bedienelemente; `brulion.blocks` gibt bis zu 20 000 Blöcke; eine Anfrage an ein Modell hat bis zu 200 000 Zeichen. Der Text einer Frage zeigt bis zu 10 000 Zeichen, `brulion.choose` bis zu 500 Optionen, `brulion.form` bis zu 50 Felder; die Beschriftung eines Timers 100 Zeichen; der Text einer Benachrichtigung 1000 Zeichen, 10 pro Stunde von einer Erweiterung; die Einstellungen einer Erweiterung 64 KB; `brulion.require` geht bis zu 16 Seiten tief.

## Fehler
Die Meldungen der Engine sind meist englisch:

| Meldung | Was sie bedeutet |
|---|---|
| `permission denied: write` | die Seite hat kein `permissions: [write]` in ihren Eigenschaften |
| `permission denied: ai` | dasselbe für `ai` |
| `stale: the block changed since it was read` | die Zeile ist nicht mehr das, was der Code gelesen hat: lies sie erneut |
| `not a block reference` | `brulion.replaceBlock` (oder `brulion.insertBlock`, `brulion.removeBlock`, `brulion.setTask`, `brulion.setProperty`) hat etwas bekommen, das nicht der `ref` eines Blocks ist: Gib den `ref` so weiter, wie `brulion.blocks`, `brulion.query`, `brulion.search` oder `ctx.block` ihn geliefert hat |
| `the task status must be one character` | `brulion.setTask` oder `brulion.replaceBlock` hat `"done"` bekommen: Schreib `"x"` |
| `cannot set the property` | der Name einer Eigenschaft darf nur Buchstaben, Ziffern, `-` und `_` haben |
| `must be one line` | die Zeile eines Blocks oder der Wert einer Eigenschaft enthält einen Zeilenumbruch |
| `attempt to index nil` | etwas war nicht da: eine Seite, die es nicht gibt, ein Block ohne Aufgabe, `ctx.block` außerhalb eines Blocks |
| `argument 1 must be a string` | eine Funktion hat etwas anderes bekommen, als sie nimmt; die Zahl sagt, welches Argument |
| `invalid date` | ein Datum ist nicht als `2026-11-13` geschrieben, oder es gibt diesen Tag nicht |
| `the query needs a page, a tag or a prop` | `brulion.blocks` hat nichts davon bekommen |
| `argument 1 must be a table` | `brulion.pages("projekt")`: Schreib `brulion.pages({ tag = "projekt" })` |
| `the view "…" returned nothing` | die Funktion einer Ansicht endete, ohne zurückzugeben, was gezeigt werden soll |
| `Eine Ansicht kann nicht auf eine Frage oder auf die KI warten` | die Funktion einer Ansicht hat gefragt: Frag in einem Befehl oder einer Aktion |
| `a hook cannot ask a question` | eine Reaktion hat gefragt |
| `cannot wait for an answer here` | eine Frage oder `brulion.ai` innerhalb einer Funktion, die `table.sort` oder `string.gsub` aufruft |
| `an extension cannot ask a question while it loads` | eine Frage außerhalb einer Funktion: Frag innerhalb eines Befehls |
| `brulion.require: … waits for approval on this device` | der gemeinsame Code hat sich anderswo geändert oder ist neu: Gib seine Seite frei |
| `brulion.require: no page named …`, `… is no extension page` | die Seite, die verwendet werden soll, ist nicht da oder hat nicht den Tag `extension` |
| `brulion.require: a cycle` | zwei Seiten verlangen einander |
| `brulion.setSetting: "…" is a number` | ein Wert einer anderen Art als seine Einstellung |
| `brulion.choose: at most 500 options` | zu viele Optionen für eine Frage: Frag in mehreren Schritten |
| `timeout: the extension ran too long` | ein Aufruf hat zu lange gedauert (5 Sekunden in der App, 2 Sekunden in der Konsole) |
| `a macro or a template variable cannot change notes` (oder `… settings or timers`) | ein Makro oder eine Variable hat geschrieben, eine Einstellung oder einen Timer gesetzt: Tu das in einem Befehl oder einer Aktion |
| `a macro returns a text, a number, brulion.ui.text, brulion.ui.link or a list of them` | ein Makro hat etwas zurückgegeben, das es nicht zeigen kann |

`pcall` fängt einen Fehler ab, sodass der Code weiterlaufen kann: `local ok, message = pcall(brulion.write, name, text)`. `error("…", 0)` beendet den Befehl mit einer eigenen Meldung.

## Was in der App funktioniert und bekannte Lücken

Einige der oben beschriebenen Funktionen sind in der aktuellen Desktop-App noch nicht angebunden (sie funktionieren in der Erweiterungs-Engine oder in der Befehlszeile und sind für künftige Updates vorgemerkt):

* **Ein neuer Tag** — die Reaktion `"day"` läuft, ist aber noch nicht durch eine automatisierte App-Prüfung abgedeckt.
* **Timer und Benachrichtigungen** — `brulion.timer`, `brulion.stopTimer` und `brulion.notify` funktionieren in der Desktop-App (Countdown-Leiste unter der oberen Leiste in jeder Ansicht, Stopp-Schaltfläche, Erhalt über Neustarts hinweg, Abschlussbenachrichtigung und `"timer"`-Reaktion, Begrenzung und Seitenlink). `brulion.timer.list`, `brulion.ui.timerBanner`, `brulion.ui.grid`, `brulion.ui.mutedText` und `brulion.ui.styledText` haben noch keine eigenen automatisierten Desktop-Prüfungen.
* **Plätze in der Oberfläche: Kontext, Telefon und Teilen** — alle fünfzehn Beitragsplätze und typisierten Platz-Dekoratoren (`brulion.app.decorate`, `brulion.app.decorators` und `brulion.ui.builtinSlot` über die Modi `single`, `list`, `keyed`, `chain` und `wrap`, darunter `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer` und `agents.mentionProvider`) funktionieren in der Desktop-App, ein Eintrag mit `run` führt diesen Befehl der Befehlspalette aus, und ein vorgeschlagenes `key` funktioniert, solange nichts anderes es belegt, und steht in Einstellungen → Tastenkürzel. In der Desktop- und Android-App erfährt ein Befehl, der von einem Eintrag ausgeführt wird, weiterhin nur die Seite, auf der er benutzt wurde (`ctx.page`): `ctx.block`, `ctx.selection`, `ctx.path`, `ctx.folder` und `ctx.shared` erreichen nur die Befehle, die die Browser-Ausgabe ausführt. `bottomNav` und `keyboardToolbar` sind noch nicht durch eine automatisierte App-Prüfung bei Telefonbreite abgedeckt, `share` nicht unter Android; das Teilen von Dateien übergibt nur ihren Text (kein `ctx.shared.files`), und das Teilen-Ziel des Browsers und „Öffnen mit“ zeigen keine Teilen-Aktionen.
* **Makros, Vorlagenvariablen, Ansichtsblöcke und Seitenbereich-Ansichten** — Plugin-Makros zeigen berechnete Werte (sowie Fehler oder fehlende Freigabe), Vorlagenvariablen werden in Vorlagen aufgelöst, Ansichtsblöcke für Erweiterungen stellen ihre Ansichten dar, und Seitenbereich-Ansichten erscheinen im Inspektor. Keine automatisierte Prüfung der Desktop-App deckt sie bisher ab.
* **Eingaberegeln, Tag-Farben und ersetzte Ansichten** — `brulion.app.inputRule` (neben den 9 eingebauten Eingaberegeln), `brulion.app.tagStyle` (im Editor, in der Leseansicht und beim Export einzelner Seiten), `brulion.app.replaceView("journals", ...)` sowie die Parameter ersetzter Ansichten funktionieren in der Desktop-App.
* **Weitere fehlende App-Funktionen** — Luau-Scripting wurde entfernt; Plugins laufen als WebAssembly-Module (Blood oder Rust). Das Erstellen eines neuen Plugins aus der Befehlspalette, das Kopieren in ein anderes Notizbuch, Chat-Partner (`chat = true`) sowie Einstellungen für eigene Plugins stehen in der Desktop-App noch nicht bereit. `brulion.checkExtension` hat noch keine eigene automatisierte Desktop-Prüfung.
* **Statuszeile (`brulion.status`)** — von einer Erweiterung gesendeter Statustext wird in der Desktop-App derzeit ignoriert.
