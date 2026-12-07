---
tags: [dokumentation]
aliases: [Luau-Rezepte, Skript-Beispiele, Extension recipes]
brulion: document
---
# Rezepte für Erweiterungen

Fertige Bausteine für deine eigenen [[Erweiterungen|Erweiterungen]]. Um einen davon zu behalten, leg mit **Neue Erweiterung** (in der Befehlspalette) eine Seite an und füge den Code in ihren `luau`-Block ein; wo ein Rezept **Braucht: write** sagt, ergänze `permissions: [write]` in den Eigenschaften der Seite. Um einen nur auszuprobieren, setz den Cursor hier in seinen Code und wähle **Luau-Block ausführen** — sein Befehl oder seine Ansicht steht dann in der Befehlspalette, bis die Erweiterungen neu geladen werden. Jede hier verwendete Funktion erklärt die [[Erweiterungs-API]].

## Das Notizbuch in Zahlen
Ein Befehl, der nur liest und mit einer Meldung antwortet.

```luau
brulion.command("numbers", function(ctx)
    local projects = brulion.pages({ tag = "projekt" })
    local open = brulion.query("type:tasks status:open", 1)
    local overdue = brulion.query("type:tasks due:overdue", 1)
    local tasks = `{open.total} unerledigte Aufgaben ({overdue.total} überfällig)`
    return `{#brulion.pages()} Seiten, {#projects} Projekte, {tasks}`
end, { label = "Das Notizbuch in Zahlen" })
```

## Eine Aufgabe für morgen, eine Aufgabe einen Tag später
**Braucht: write.** Daten sind Texte, und `brulion.addDays` verschiebt ein Datum um einige Tage (`"2026-11-13"` und 1 ergeben `"2026-11-14"`; das Ende eines Monats und eines Jahres wird richtig behandelt). Der erste Befehl fragt nach einer Aufgabe und schreibt sie ins heutige Journal, fällig morgen; der zweite verschiebt das Fälligkeitsdatum der Aufgabe unter dem Cursor um einen Tag.

```luau
brulion.command("tomorrow", function(ctx)
    local text = brulion.ask("Eine Aufgabe für morgen")
    if text == "" then
        return nil
    end
    local due = brulion.addDays(brulion.today(), 1)
    brulion.appendToJournal(brulion.today(), `- [ ] {text} 📅 {due}`)
    return `Hinzugefügt, fällig am {due}`
end, { label = "Aufgabe für morgen" })

brulion.command("postpone", function(ctx)
    local block = ctx.block
    local due = block and block.text:match("📅 (%d%d%d%d%-%d%d%-%d%d)")
    if not due then
        return "Setz den Cursor in eine Aufgabe mit Fälligkeitsdatum."
    end
    local later = brulion.addDays(due, 1)
    local text = block.text:gsub("📅 %d%d%d%d%-%d%d%-%d%d", "📅 " .. later, 1)
    brulion.replaceBlock(block.ref, text, block.task)
    return `Fällig am {later}`
end, { label = "Aufgabe um einen Tag verschieben", block = true })
```

## Eine Notiz aus ein paar Fragen
**Braucht: write.** Eine Liste zur Auswahl, eine Frage, eine neue Seite in einem Ordner und ein Link darauf im heutigen Journal.

```luau
local KINDS = {
    ["Besprechung"] = { folder = "Besprechungen", tag = "besprechung" },
    ["Buch"] = { folder = "Bücher", tag = "buch" },
    ["Idee"] = { folder = "Ideen", tag = "idee" },
}

brulion.command("new-note", function(ctx)
    local kind = brulion.choose("Was für eine Notiz?", { "Besprechung", "Buch", "Idee" })
    if kind == nil then
        return nil
    end
    local title = brulion.ask(`{kind}: welcher Titel?`)
    if title == "" then
        return nil
    end
    local name = `{KINDS[kind].folder}/{title}`
    if brulion.read(name) ~= nil then
        return `{name} gibt es schon`
    end
    brulion.write(name, table.concat({
        "---",
        `tags: [{KINDS[kind].tag}]`,
        `created: {brulion.today()}`,
        "---",
        `# {title}`,
        "",
        "- ",
    }, "\n") .. "\n")
    brulion.appendToJournal(brulion.today(), `- {kind}: [[{name}]]`)
    return `Erstellt: {name}`
end, { label = "Neue Notiz einer Art" })
```

## Was diese Woche fällig ist, mit Kontrollkästchen
**Braucht: write.** Eine Ansicht auf Grundlage einer Abfrage. Das Abhaken einer Aufgabe ruft die Aktion mit `ref` und `text` der Aufgabe auf; hat sich die Zeile inzwischen geändert, wird nichts geschrieben, und die Ansicht wird neu gezeichnet.

```luau
brulion.view("week", function(params)
    local result = brulion.query("type:tasks status:open due:<=+7d sort:due", 100)
    if #result.items == 0 then
        return brulion.ui.empty("Nichts fällig", "Keine unerledigte Aufgabe ist innerhalb einer Woche fällig.")
    end
    local lines = { brulion.ui.heading(`Innerhalb einer Woche fällig: {result.total}`) }
    for _, task in result.items do
        table.insert(lines, brulion.ui.row({
            brulion.ui.check(false, "done", { ref = task.ref, text = task.text }),
            brulion.ui.text(task.text),
            brulion.ui.link(task.page),
        }))
    end
    return brulion.ui.column(lines)
end, {
    done = function(args)
        brulion.replaceBlock(args.ref, args.text, "x")
    end,
}, { label = "Diese Woche fällig", icon = "calendar-check" })
```

## Projekte in einer Tabelle
Eine Ansicht mit einer Tabelle: jede Seite mit dem Tag `projekt`, ihre unerledigten Aufgaben und das nächste Fälligkeitsdatum.

```luau
brulion.view("projects", function(params)
    local rows = {}
    for _, name in brulion.pages({ tag = "projekt" }) do
        local open = brulion.query(`type:tasks status:open page:"{name}" sort:due`, 1)
        local first = open.items[1]
        table.insert(rows, { name, tostring(open.total), first and first.due or "—" })
    end
    if #rows == 0 then
        return brulion.ui.empty("Keine Projekte", "Gib einer Seite in ihren Eigenschaften den Tag projekt.")
    end
    local lines = {
        brulion.ui.heading("Projekte"),
        brulion.ui.table({ "Projekt", "Unerledigt", "Nächste Fälligkeit" }, rows),
    }
    for _, row in rows do
        table.insert(lines, brulion.ui.link(row[1]))
    end
    return brulion.ui.column(lines)
end, nil, { label = "Projekte", icon = "folder" })
```

## Wörter pro Tag
Ein Diagramm des Journals: die Tagesnotizen von zwei Wochen über eine Abfrage, ihre Wörter gezählt.

```luau
local function words(text)
    local n = 0
    for _ in text:gmatch("%S+") do
        n += 1
    end
    return n
end

brulion.view("writing", function(params)
    local days = brulion.query("type:pages date:-13d..today sort:date", 14)
    local labels, counts = {}, {}
    for _, day in days.items do
        table.insert(labels, day.date:sub(6))
        table.insert(counts, words(brulion.read(day.page) or ""))
    end
    if #labels == 0 then
        return brulion.ui.empty("Keine Tagesnotizen", "In den letzten zwei Wochen wurde nichts geschrieben.")
    end
    return brulion.ui.column({
        brulion.ui.heading("Wörter pro Tag"),
        brulion.ui.chart({
            kind = "bar",
            labels = labels,
            series = { { name = "Wörter", values = counts } },
        }),
    })
end, nil, { label = "Wörter pro Tag", icon = "chart-column" })
```

## Zähler mit − und +
**Braucht: write.** Zeilen wie `- Gläser Wasser 3 #zähler` irgendwo im Notizbuch werden zu einer Ansicht mit je einem Zähler; ein Tippen schreibt die Zahl in ihrer Zeile neu.

```luau
brulion.view("counters", function(params)
    local rows = {}
    for _, block in brulion.blocks({ tag = "zähler" }) do
        local name, number = block.text:match("^(.-)%s+(%d+)%s+#zähler")
        if name then
            table.insert(rows, brulion.ui.row({
                brulion.ui.text(name),
                brulion.ui.stepper({
                    value = tonumber(number),
                    step = 1,
                    action = "set",
                    args = { ref = block.ref, name = name },
                }),
            }))
        end
    end
    if #rows == 0 then
        return brulion.ui.empty("Keine Zähler", "Schreib eine Zeile, die mit einer Zahl und dem Tag zähler endet.")
    end
    return brulion.ui.column(rows)
end, {
    set = function(args)
        brulion.replaceBlock(args.ref, `{args.name} {brulion.formatNumber(args.value, 0)} #zähler`)
    end,
}, { label = "Zähler", icon = "list-checks" })
```

## Ein Arbeitsprotokoll, das sich selbst führt
**Braucht: write.** Eine Reaktion auf das Speichern: Jede Seite, die du bearbeitest, landet einmal als Link im heutigen Journal.

```luau
brulion.on("save", function(e)
    local page = brulion.page(e.page)
    if not page or page.date then
        return                          -- inzwischen verschwunden oder selbst ein Tag des Journals
    end
    local link = `[[{e.page}]]`
    local today = brulion.read(brulion.today()) or ""
    if not today:find(link, 1, true) then
        brulion.appendToJournal(brulion.today(), `- Gearbeitet an {link}`)
    end
end)
```

## Eine Seite, die sich selbst schreibt
**Braucht: write.** Eine Reaktion auf Änderungen hält die Seite „Projektübersicht“ im Einklang mit den Seiten mit dem Tag `projekt`. Sie schreibt nur, wenn sich etwas unterscheidet, sodass eine Synchronisierung sonst nichts zu übertragen hat, und was eine Erweiterung schreibt, kommt nie als Änderung zu ihr zurück.

```luau
local function rebuild()
    local lines = { "Von einer Erweiterung geschrieben; Änderungen hier werden ersetzt.", "" }
    for _, name in brulion.pages({ tag = "projekt" }) do
        local open = brulion.query(`type:tasks status:open page:"{name}"`, 1).total
        table.insert(lines, `- [[{name}]] — unerledigte Aufgaben: {open}`)
    end
    local text = table.concat(lines, "\n") .. "\n"
    if brulion.read("Projektübersicht") ~= text then
        brulion.write("Projektübersicht", text)
    end
end

brulion.on("change", function(e)
    rebuild()
end)

brulion.command("rebuild", function(ctx)
    rebuild()
    return "Die Projektübersicht ist aktuell"
end, { label = "Projektübersicht neu aufbauen" })
```

## Der Wochenrückblick, von der KI
**Braucht: write, ai** (und ein unter **Einstellungen → KI** gewähltes Modell, siehe [[KI]]). Die diese Woche erledigten Aufgaben gehen an das Modell; seine Antwort kommt ins heutige Journal.

```luau
brulion.command("review", function(ctx)
    local done = brulion.query("type:tasks status:done done:this-week", 200)
    if #done.items == 0 then
        return "Diese Woche wurde keine Aufgabe erledigt."
    end
    local lines = {}
    for _, task in done.items do
        table.insert(lines, `- {task.text} ({task.page})`)
    end
    local answer = brulion.ai({
        system = "Du schreibst aus einer Liste erledigter Aufgaben einen kurzen, warmherzigen Rückblick auf eine Woche: "
            .. "drei Sätze, keine Liste.",
        prompt = table.concat(lines, "\n"),
        maxTokens = 600,
    })
    local line = answer:gsub("%s+", " ")
    brulion.appendToJournal(brulion.today(), `- Der Wochenrückblick: {line}`)
    return "Der Rückblick steht im heutigen Journal"
end, { label = "Meine Woche zusammenfassen (KI)" })
```

## Der Fortschritt eines Projekts in seinem eigenen Text
Schreib `{{ext:rezepte/progress}}` auf die Seite eines Projekts (oder `{{ext:rezepte/progress Garten}}` an eine beliebige Stelle): Das Makro zeigt, wie viele Aufgaben des Projekts erledigt sind, und geht mit, wenn du sie abhakst. Ersetze `rezepte` durch die ID deiner Erweiterung — den Titel ihrer Seite in Kleinbuchstaben.

```luau
brulion.macro("progress", function(ctx)
    local page = ctx.args[1] or ctx.page
    local open = brulion.query(`type:tasks status:open page:"{page}"`, 1).total
    local done = brulion.query(`type:tasks status:done page:"{page}"`, 1).total
    local all = open + done
    if all == 0 then
        return brulion.ui.text("keine Aufgaben", { muted = true })
    end
    local share = math.floor(done / all * 100 + 0.5)
    return brulion.ui.text(`{done} von {all} erledigt ({share} %)`, { tone = if open == 0 then "success" else "accent" })
end, { description = "Wie viele Aufgaben einer Seite erledigt sind", args = { "seite" }, example = "Dom" })
```

## Gute Gewohnheiten
- Prüfe, was fehlen kann: `brulion.read` und `brulion.page` geben `nil` für eine Seite, die es nicht gibt, `ctx.block` fehlt außerhalb eines Blocks, `ctx.page` ist außerhalb einer Seite ein leerer Text.
- Gib in einer Ansicht einem Steuerelement mit, was seine Aktion braucht (`ref`, `text`), statt es erneut nachzuschlagen: Eine Zeile, die sich geändert hat, wird dann abgelehnt statt überschrieben.
- Frag das Notizbuch nach weniger: Eine Abfrage mit Filtern und einem Limit ist schneller, als jede Seite zu lesen. Was lange zum Berechnen braucht, kann in einer Variablen warten, solange `brulion.revision()` gleich bleibt.
- Ändere einen einzelnen Block mit den Funktionen für Blöcke (`brulion.insertBlock`, `brulion.setTask`, `brulion.setProperty`, `brulion.removeBlock`) und ergänze eine Seite mit `brulion.appendToPage`, statt mit `brulion.read` und `brulion.write` die ganze Seite zu schreiben: Eine Änderung, die jemand inzwischen an einer anderen Stelle der Seite gemacht hat, bleibt erhalten.
- Vergleiche Texte mit `brulion.fold` und sortiere sie mit `brulion.sorted`, damit sich Umlaute und andere Buchstaben mit Akzent richtig verhalten.
- Bewahre, was bleiben muss, in Notizen auf. Variablen sind weg, wenn die Seite erneut gespeichert wird.
