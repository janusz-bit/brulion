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
b.command("numbers", function(ctx)
    local projects = b.pages({ tag = "projekt" })
    local open = b.query("type:tasks status:open", 1)
    local overdue = b.query("type:tasks due:overdue", 1)
    local tasks = `{open.total} unerledigte Aufgaben ({overdue.total} überfällig)`
    return `{#b.pages()} Seiten, {#projects} Projekte, {tasks}`
end, { label = "Das Notizbuch in Zahlen" })
```

## Eine Aufgabe für morgen, eine Aufgabe einen Tag später
**Braucht: write.** Daten sind Texte, und `b.addDays` verschiebt ein Datum um einige Tage (`"2026-11-13"` und 1 ergeben `"2026-11-14"`; das Ende eines Monats und eines Jahres wird richtig behandelt). Der erste Befehl fragt nach einer Aufgabe und schreibt sie ins heutige Journal, fällig morgen; der zweite verschiebt das Fälligkeitsdatum der Aufgabe unter dem Cursor um einen Tag.

```luau
b.command("tomorrow", function(ctx)
    local text = b.ask("Eine Aufgabe für morgen")
    if text == "" then
        return nil
    end
    local due = b.addDays(b.today(), 1)
    b.appendToJournal(b.today(), `- [ ] {text} 📅 {due}`)
    return `Hinzugefügt, fällig am {due}`
end, { label = "Aufgabe für morgen" })

b.command("postpone", function(ctx)
    local block = ctx.block
    local due = block and block.text:match("📅 (%d%d%d%d%-%d%d%-%d%d)")
    if not due then
        return "Setz den Cursor in eine Aufgabe mit Fälligkeitsdatum."
    end
    local later = b.addDays(due, 1)
    local text = block.text:gsub("📅 %d%d%d%d%-%d%d%-%d%d", "📅 " .. later, 1)
    b.replaceBlock(block.ref, text, block.task)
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

b.command("new-note", function(ctx)
    local kind = b.choose("Was für eine Notiz?", { "Besprechung", "Buch", "Idee" })
    if kind == nil then
        return nil
    end
    local title = b.ask(`{kind}: welcher Titel?`)
    if title == "" then
        return nil
    end
    local name = `{KINDS[kind].folder}/{title}`
    if b.read(name) ~= nil then
        return `{name} gibt es schon`
    end
    b.write(name, table.concat({
        "---",
        `tags: [{KINDS[kind].tag}]`,
        `created: {b.today()}`,
        "---",
        `# {title}`,
        "",
        "- ",
    }, "\n") .. "\n")
    b.appendToJournal(b.today(), `- {kind}: [[{name}]]`)
    return `Erstellt: {name}`
end, { label = "Neue Notiz einer Art" })
```

## Was diese Woche fällig ist, mit Kontrollkästchen
**Braucht: write.** Eine Ansicht auf Grundlage einer Abfrage. Das Abhaken einer Aufgabe ruft die Aktion mit `ref` und `text` der Aufgabe auf; hat sich die Zeile inzwischen geändert, wird nichts geschrieben, und die Ansicht wird neu gezeichnet.

```luau
b.view("week", function(params)
    local result = b.query("type:tasks status:open due:<=+7d sort:due", 100)
    if #result.items == 0 then
        return b.ui.empty("Nichts fällig", "Keine unerledigte Aufgabe ist innerhalb einer Woche fällig.")
    end
    local lines = { b.ui.heading(`Innerhalb einer Woche fällig: {result.total}`) }
    for _, task in result.items do
        table.insert(lines, b.ui.row({
            b.ui.check(false, "done", { ref = task.ref, text = task.text }),
            b.ui.text(task.text),
            b.ui.link(task.page),
        }))
    end
    return b.ui.column(lines)
end, {
    done = function(args)
        b.replaceBlock(args.ref, args.text, "x")
    end,
}, { label = "Diese Woche fällig", icon = "calendar-check" })
```

## Projekte in einer Tabelle
Eine Ansicht mit einer Tabelle: jede Seite mit dem Tag `projekt`, ihre unerledigten Aufgaben und das nächste Fälligkeitsdatum.

```luau
b.view("projects", function(params)
    local rows = {}
    for _, name in b.pages({ tag = "projekt" }) do
        local open = b.query(`type:tasks status:open page:"{name}" sort:due`, 1)
        local first = open.items[1]
        table.insert(rows, { name, tostring(open.total), first and first.due or "—" })
    end
    if #rows == 0 then
        return b.ui.empty("Keine Projekte", "Gib einer Seite in ihren Eigenschaften den Tag projekt.")
    end
    local lines = {
        b.ui.heading("Projekte"),
        b.ui.table({ "Projekt", "Unerledigt", "Nächste Fälligkeit" }, rows),
    }
    for _, row in rows do
        table.insert(lines, b.ui.link(row[1]))
    end
    return b.ui.column(lines)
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

b.view("writing", function(params)
    local days = b.query("type:pages date:-13d..today sort:date", 14)
    local labels, counts = {}, {}
    for _, day in days.items do
        table.insert(labels, day.date:sub(6))
        table.insert(counts, words(b.read(day.page) or ""))
    end
    if #labels == 0 then
        return b.ui.empty("Keine Tagesnotizen", "In den letzten zwei Wochen wurde nichts geschrieben.")
    end
    return b.ui.column({
        b.ui.heading("Wörter pro Tag"),
        b.ui.chart({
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
b.view("counters", function(params)
    local rows = {}
    for _, block in b.blocks({ tag = "zähler" }) do
        local name, number = block.text:match("^(.-)%s+(%d+)%s+#zähler")
        if name then
            table.insert(rows, b.ui.row({
                b.ui.text(name),
                b.ui.stepper({
                    value = tonumber(number),
                    step = 1,
                    action = "set",
                    args = { ref = block.ref, name = name },
                }),
            }))
        end
    end
    if #rows == 0 then
        return b.ui.empty("Keine Zähler", "Schreib eine Zeile, die mit einer Zahl und dem Tag zähler endet.")
    end
    return b.ui.column(rows)
end, {
    set = function(args)
        b.replaceBlock(args.ref, `{args.name} {b.formatNumber(args.value, 0)} #zähler`)
    end,
}, { label = "Zähler", icon = "list-checks" })
```

## Ein Arbeitsprotokoll, das sich selbst führt
**Braucht: write.** Eine Reaktion auf das Speichern: Jede Seite, die du bearbeitest, landet einmal als Link im heutigen Journal.

```luau
b.on("save", function(e)
    local page = b.page(e.page)
    if not page or page.date then
        return                          -- inzwischen verschwunden oder selbst ein Tag des Journals
    end
    local link = `[[{e.page}]]`
    local today = b.read(b.today()) or ""
    if not today:find(link, 1, true) then
        b.appendToJournal(b.today(), `- Gearbeitet an {link}`)
    end
end)
```

## Eine Seite, die sich selbst schreibt
**Braucht: write.** Eine Reaktion auf Änderungen hält die Seite „Projektübersicht“ im Einklang mit den Seiten mit dem Tag `projekt`. Sie schreibt nur, wenn sich etwas unterscheidet, sodass eine Synchronisierung sonst nichts zu übertragen hat, und was eine Erweiterung schreibt, kommt nie als Änderung zu ihr zurück.

```luau
local function rebuild()
    local lines = { "Von einer Erweiterung geschrieben; Änderungen hier werden ersetzt.", "" }
    for _, name in b.pages({ tag = "projekt" }) do
        local open = b.query(`type:tasks status:open page:"{name}"`, 1).total
        table.insert(lines, `- [[{name}]] — unerledigte Aufgaben: {open}`)
    end
    local text = table.concat(lines, "\n") .. "\n"
    if b.read("Projektübersicht") ~= text then
        b.write("Projektübersicht", text)
    end
end

b.on("change", function(e)
    rebuild()
end)

b.command("rebuild", function(ctx)
    rebuild()
    return "Die Projektübersicht ist aktuell"
end, { label = "Projektübersicht neu aufbauen" })
```

## Der Wochenrückblick, von der KI
**Braucht: write, ai** (und ein unter **Einstellungen → Erweiterungen → KI** gewähltes Modell, siehe [[KI]]). Die diese Woche erledigten Aufgaben gehen an das Modell; seine Antwort kommt ins heutige Journal.

```luau
b.command("review", function(ctx)
    local done = b.query("type:tasks status:done done:this-week", 200)
    if #done.items == 0 then
        return "Diese Woche wurde keine Aufgabe erledigt."
    end
    local lines = {}
    for _, task in done.items do
        table.insert(lines, `- {task.text} ({task.page})`)
    end
    local answer = b.ai({
        system = "Du schreibst aus einer Liste erledigter Aufgaben einen kurzen, warmherzigen Rückblick auf eine Woche: "
            .. "drei Sätze, keine Liste.",
        prompt = table.concat(lines, "\n"),
        maxTokens = 600,
    })
    local line = answer:gsub("%s+", " ")
    b.appendToJournal(b.today(), `- Der Wochenrückblick: {line}`)
    return "Der Rückblick steht im heutigen Journal"
end, { label = "Meine Woche zusammenfassen (KI)" })
```

## Der Fortschritt eines Projekts in seinem eigenen Text
Schreib `{{ext:rezepte/progress}}` auf die Seite eines Projekts (oder `{{ext:rezepte/progress Garten}}` an eine beliebige Stelle): Das Makro zeigt, wie viele Aufgaben des Projekts erledigt sind, und geht mit, wenn du sie abhakst. Ersetze `rezepte` durch die ID deiner Erweiterung — den Titel ihrer Seite in Kleinbuchstaben.

```luau
b.macro("progress", function(ctx)
    local page = ctx.args[1] or ctx.page
    local open = b.query(`type:tasks status:open page:"{page}"`, 1).total
    local done = b.query(`type:tasks status:done page:"{page}"`, 1).total
    local all = open + done
    if all == 0 then
        return b.ui.text("keine Aufgaben", { muted = true })
    end
    local share = math.floor(done / all * 100 + 0.5)
    return b.ui.text(`{done} von {all} erledigt ({share} %)`, { tone = if open == 0 then "success" else "accent" })
end, { description = "Wie viele Aufgaben einer Seite erledigt sind", args = { "seite" }, example = "Dom" })
```

## Gute Gewohnheiten
- Prüfe, was fehlen kann: `b.read` und `b.page` geben `nil` für eine Seite, die es nicht gibt, `ctx.block` fehlt außerhalb eines Blocks, `ctx.page` ist außerhalb einer Seite ein leerer Text.
- Gib in einer Ansicht einem Steuerelement mit, was seine Aktion braucht (`ref`, `text`), statt es erneut nachzuschlagen: Eine Zeile, die sich geändert hat, wird dann abgelehnt statt überschrieben.
- Frag das Notizbuch nach weniger: Eine Abfrage mit Filtern und einem Limit ist schneller, als jede Seite zu lesen. Was lange zum Berechnen braucht, kann in einer Variablen warten, solange `b.revision()` gleich bleibt.
- Ändere einen einzelnen Block mit den Funktionen für Blöcke (`b.insertBlock`, `b.setTask`, `b.setProperty`, `b.removeBlock`) und ergänze eine Seite mit `b.appendToPage`, statt mit `b.read` und `b.write` die ganze Seite zu schreiben: Eine Änderung, die jemand inzwischen an einer anderen Stelle der Seite gemacht hat, bleibt erhalten.
- Vergleiche Texte mit `b.fold` und sortiere sie mit `b.sorted`, damit sich Umlaute und andere Buchstaben mit Akzent richtig verhalten.
- Bewahre, was bleiben muss, in Notizen auf. Variablen sind weg, wenn die Seite erneut gespeichert wird.
