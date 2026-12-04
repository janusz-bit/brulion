---
tags: [documentation]
aliases: [Luau recipes, Scripting examples]
brulion: document
---
# Extension recipes

Ready pieces for your own [[Extensions|extensions]]. To keep one, make a page with **New extension** (the palette) and put the code into its `luau` block; where a recipe says **Needs: write**, add `permissions: [write]` to the page's properties. To only try one, put the cursor in its code here and choose **Run Luau block** — its command or view is then in the palette until the extensions are loaded again. Every function used here is explained in [[Extension API]].

## The notebook in numbers
A command that only reads and answers with a message.

```luau
brulion.command("numbers", function(ctx)
    local projects = brulion.pages({ tag = "project" })
    local open = brulion.query("type:tasks status:open", 1)
    local overdue = brulion.query("type:tasks due:overdue", 1)
    local tasks = `{open.total} open tasks ({overdue.total} overdue)`
    return `{#brulion.pages()} pages, {#projects} projects, {tasks}`
end, { label = "The notebook in numbers" })
```

## A task for tomorrow, a task a day later
**Needs: write.** Dates are texts, and `brulion.addDays` moves one by some days (`"2026-11-13"` and 1 give `"2026-11-14"`; the end of a month and of a year are handled). The first command asks for a task and writes it into today's journal, due tomorrow; the second moves the due date of the task under the cursor by a day.

```luau
brulion.command("tomorrow", function(ctx)
    local text = brulion.ask("A task for tomorrow")
    if text == "" then
        return nil
    end
    local due = brulion.addDays(brulion.today(), 1)
    brulion.appendToJournal(brulion.today(), `- [ ] {text} 📅 {due}`)
    return `Added, due {due}`
end, { label = "Task for tomorrow" })

brulion.command("postpone", function(ctx)
    local block = ctx.block
    local due = block and block.text:match("📅 (%d%d%d%d%-%d%d%-%d%d)")
    if not due then
        return "Put the cursor in a task with a due date."
    end
    local later = brulion.addDays(due, 1)
    local text = block.text:gsub("📅 %d%d%d%d%-%d%d%-%d%d", "📅 " .. later, 1)
    brulion.replaceBlock(block.ref, text, block.task)
    return `Due {later}`
end, { label = "Postpone the task by a day", block = true })
```

## A note from a few questions
**Needs: write.** A list to pick from, a question, a new page in a folder and a link to it in today's journal.

```luau
brulion.command("new-note", function(ctx)
    local kind = brulion.choose("What kind of note?", { "Meeting", "Book", "Idea" })
    if kind == nil then
        return nil
    end
    local title = brulion.ask(`{kind}: its title?`)
    if title == "" then
        return nil
    end
    local name = `{kind}s/{title}`
    if brulion.read(name) ~= nil then
        return `{name} is there already`
    end
    brulion.write(name, table.concat({
        "---",
        `tags: [{kind:lower()}]`,
        `created: {brulion.today()}`,
        "---",
        `# {title}`,
        "",
        "- ",
    }, "\n") .. "\n")
    brulion.appendToJournal(brulion.today(), `- New {kind:lower()}: [[{name}]]`)
    return `Created {name}`
end, { label = "New note from a kind" })
```

## What is due this week, with checkboxes
**Needs: write.** A view over a query. Ticking a task calls the action with the task's `ref` and `text`; if the line has changed in the meantime, nothing is written and the view is drawn again.

```luau
brulion.view("week", function(params)
    local result = brulion.query("type:tasks status:open due:<=+7d sort:due", 100)
    if #result.items == 0 then
        return brulion.ui.empty("Nothing due", "No open task is due within a week.")
    end
    local lines = { brulion.ui.heading(`Due within a week: {result.total}`) }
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
}, { label = "Due this week", icon = "calendar-check" })
```

## Projects in a table
A view with a table: every page tagged `project`, its open tasks and the nearest due date.

```luau
brulion.view("projects", function(params)
    local rows = {}
    for _, name in brulion.pages({ tag = "project" }) do
        local open = brulion.query(`type:tasks status:open page:"{name}" sort:due`, 1)
        local first = open.items[1]
        table.insert(rows, { name, tostring(open.total), first and first.due or "—" })
    end
    if #rows == 0 then
        return brulion.ui.empty("No projects", "Give a page the project tag in its properties.")
    end
    local lines = {
        brulion.ui.heading("Projects"),
        brulion.ui.table({ "Project", "Open", "Next due" }, rows),
    }
    for _, row in rows do
        table.insert(lines, brulion.ui.link(row[1]))
    end
    return brulion.ui.column(lines)
end, nil, { label = "Projects", icon = "folder" })
```

## Words per day
A chart of the journal: the daily notes of two weeks through a query, their words counted.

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
        return brulion.ui.empty("No daily notes", "Nothing was written in the last two weeks.")
    end
    return brulion.ui.column({
        brulion.ui.heading("Words per day"),
        brulion.ui.chart({
            kind = "bar",
            labels = labels,
            series = { { name = "Words", values = counts } },
        }),
    })
end, nil, { label = "Words per day", icon = "chart-column" })
```

## Counters with − and +
**Needs: write.** Lines such as `- Glasses of water 3 #counter` anywhere in the notebook become a view with a stepper each; a tap rewrites the number in its line.

```luau
brulion.view("counters", function(params)
    local rows = {}
    for _, block in brulion.blocks({ tag = "counter" }) do
        local name, number = block.text:match("^(.-)%s+(%d+)%s+#counter")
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
        return brulion.ui.empty("No counters", "Write a line that ends with a number and the counter tag.")
    end
    return brulion.ui.column(rows)
end, {
    set = function(args)
        brulion.replaceBlock(args.ref, `{args.name} {brulion.formatNumber(args.value, 0)} #counter`)
    end,
}, { label = "Counters", icon = "list-checks" })
```

## A work log by itself
**Needs: write.** A reaction to saves: every page you edit lands once in today's journal as a link.

```luau
brulion.on("save", function(e)
    local page = brulion.page(e.page)
    if not page or page.date then
        return                          -- gone in the meantime, or a day of the journal itself
    end
    local link = `[[{e.page}]]`
    local today = brulion.read(brulion.today()) or ""
    if not today:find(link, 1, true) then
        brulion.appendToJournal(brulion.today(), `- Worked on {link}`)
    end
end)
```

## A page that writes itself
**Needs: write.** A reaction to changes keeps the page "Project index" in step with the pages tagged `project`. It writes only when something is different, so a sync has nothing to carry otherwise, and what an extension writes never comes back to it as a change.

```luau
local function rebuild()
    local lines = { "Written by an extension; changes here are replaced.", "" }
    for _, name in brulion.pages({ tag = "project" }) do
        local open = brulion.query(`type:tasks status:open page:"{name}"`, 1).total
        table.insert(lines, `- [[{name}]] — open tasks: {open}`)
    end
    local text = table.concat(lines, "\n") .. "\n"
    if brulion.read("Project index") ~= text then
        brulion.write("Project index", text)
    end
end

brulion.on("change", function(e)
    rebuild()
end)

brulion.command("rebuild", function(ctx)
    rebuild()
    return "The project index is up to date"
end, { label = "Rebuild the project index" })
```

## The week in review, by AI
**Needs: write, ai** (and a model chosen in **Settings → AI**, see [[AI]]). The tasks finished this week go to the model; its answer goes into today's journal.

```luau
brulion.command("review", function(ctx)
    local done = brulion.query("type:tasks status:done done:this-week", 200)
    if #done.items == 0 then
        return "No task was finished this week."
    end
    local lines = {}
    for _, task in done.items do
        table.insert(lines, `- {task.text} ({task.page})`)
    end
    local answer = brulion.ai({
        system = "You write a short, warm review of a week from a list of finished tasks: "
            .. "three sentences, no list.",
        prompt = table.concat(lines, "\n"),
        maxTokens = 600,
    })
    local line = answer:gsub("%s+", " ")
    brulion.appendToJournal(brulion.today(), `- The week in review: {line}`)
    return "The review is in today's journal"
end, { label = "Review my week (AI)" })
```

## A project's progress in its own text
Write `{{ext:recipes/progress}}` on a project's page (or `{{ext:recipes/progress Garden}}` anywhere): it shows how many of its tasks are done, and follows them as you tick them off. Replace `recipes` with your extension's id — its page's title in small letters.

```luau
brulion.macro("progress", function(ctx)
    local page = ctx.args[1] or ctx.page
    local open = brulion.query(`type:tasks status:open page:"{page}"`, 1).total
    local done = brulion.query(`type:tasks status:done page:"{page}"`, 1).total
    local all = open + done
    if all == 0 then
        return brulion.ui.text("no tasks", { muted = true })
    end
    local share = math.floor(done / all * 100 + 0.5)
    return brulion.ui.text(`{done} of {all} done ({share} %)`, { tone = if open == 0 then "success" else "accent" })
end, { description = "How many of a page's tasks are done", args = { "page" }, example = "Dom" })
```

## Good habits
- Check what may be missing: `brulion.read` and `brulion.page` give `nil` for a page that is not there, `ctx.block` is not there outside a block, `ctx.page` is an empty text outside a page.
- In a view, give a control what its action needs (`ref`, `text`) instead of looking it up again: a line that changed is then refused, not overwritten.
- Ask the notebook for less: a query with filters and a limit is faster than reading every page. What takes long to work out can wait in a variable while `brulion.revision()` stays the same.
- Change one block with the functions for blocks (`brulion.insertBlock`, `brulion.setTask`, `brulion.setProperty`, `brulion.removeBlock`) and add to a page with `brulion.appendToPage`, instead of `brulion.read` and `brulion.write` of the whole page: a change someone made elsewhere on the page meanwhile stays.
- Compare texts with `brulion.fold` and sort them with `brulion.sorted`, so that Polish letters behave.
- Keep what must stay in notes. Variables are gone when the page is saved again.
