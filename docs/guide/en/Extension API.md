---
tags: [documentation]
aliases: [Luau API, Scripting API]
brulion: document
---
# Extension API

Everything the code of an [[Extensions|extension]] can do with your notebook is a function of one table, `brulion`. (Code written before it had this name calls it `b`: the same table, and that still works.) This page lists them all; [[Extension recipes]] shows them at work. To try one, open the **Luau console** (the palette) and type it — `brulion.today()`, `#brulion.pages()` — or put the cursor in an example below and choose **Run Luau block**: what the example returns shows as a message, and a command or view it defines is in the palette until the extensions are loaded again.

## Words used here
- A **page** is named as in a link: its title, an alias or a path (`Projects/Home`). A day of the journal is named by its date: `2026-11-13`.
- A **date** is a text like `2026-11-13`; with a time, `2026-11-13 09:00`.
- What is not there is `nil`: `brulion.read` of a page that does not exist. A mistake — a wrong argument, a missing permission, a line that changed in the meantime — is an **error**: the command stops and says why (see Errors at the end).
- What a function gives you is a copy. Changing it changes nothing in your notes.

## Reading
Reading needs no permission.

| Function | What you get |
|---|---|
| `brulion.pages()` | the names of all pages, the journal's days too, in alphabetical order |
| `brulion.pages({ tag = "project" })` | only the pages with that tag among their own tags (`tags: [project]` in the page's properties) |
| `brulion.pages({ prop = "habit" })` | only the pages with that property among their own (`habit: every day` in the page's properties); `prop = { "habit", "nawyk" }` takes either, and a `tag` may be added |
| `brulion.pages({ paths = true })` | the same pages as their files in the notebook (`Projects/Home.md`): two pages called "Home" in different folders are one name in the list of names, two paths here. Every function that takes a page takes such a path too |
| `brulion.page(name)` | `{ name, path, tags, props, date }`: the page's file in the notebook (`Projects/Home.md`), its own tags and properties, and its day when it is a journal page; `nil` when there is no such page |
| `brulion.read(name)` | the page's whole text, or `nil` |
| `brulion.blocks({ page = name })` | the page's blocks from the top, each with the blocks under it |
| `brulion.blocks({ tag = "idea" })` | every block that carries the tag itself; with `journal = true`, `from = "2026-11-01"` or `to = "2026-11-30"` only blocks of the journal |
| `brulion.blocks({ prop = "habit" })` | every block with that property under it (`habit:: every day`); with a `tag` the blocks that have both, with a `page` only that page's (also blocks deeper down) |
| `brulion.search(text, limit)` | what the search view finds: one hit per page, the best first (20 without a `limit`, 200 at most) |
| `brulion.query(text, limit, offset)` | a query in the language of [[Queries]]: `{ total, items }` (50 items without a `limit`, 1000 at most; `offset` skips that many first, so you can go through any number of them — `total` counts them all). Weeks start on your notebook's first day of the week |
| `brulion.lines(name)` | the page's lines exactly as written, each `{ text, ref }` — also lines that are no block of their own (a paragraph's second line, a comment): their `ref` goes to `brulion.replaceLine`, `brulion.insertLine` and `brulion.removeLine`; `nil` when there is no such page |
| `brulion.attachments()` | the notebook's files that are no notes — pictures, PDFs — as paths: `assets/receipt.jpg` |
| `brulion.links()` | every resolved link between notes in the index, grouped per pair and sorted by `source`, then `target`: each item is `{ source, target, count }` (both paths in the notebook, e.g. `Projects/Home.md`); missing pages, attachments, same-page heading links and links inside code are omitted |
| `brulion.revision()` | a number that changes whenever a note changes: what your code worked out from the notes is still right while it stays the same |
| `brulion.checkExtension(name, text)` | tries `text` as the extension page `name` without saving it or asking you: `{ ok, commands, views, hooks, … }`, or `ok = false` with the `error` and the page's `line`. It writes nothing; this is how the AI assistant checks an extension before it writes one |

```luau
local soon = brulion.query("type:tasks status:open due:<=+7d sort:due")
local lines = { soon.total .. " tasks are due within a week" }
for _, task in soon.items do
    table.insert(lines, task.due .. "  " .. task.text)
end
return table.concat(lines, "\n")
```

`brulion.blocks({ tag = … })` finds the blocks that carry the tag themselves. A query's `tag:` also finds what is under a tagged block or on a tagged page, and `tag:project` catches `project/home` too.

## A block
A block is a list item, a paragraph or a heading. `brulion.blocks`, `brulion.search`, `brulion.query` and `ctx.block` describe one the same way:

| Field | What it is |
|---|---|
| `text` | the block's first line as you wrote it, without the bullet and the checkbox; tags, dates and links are still in it |
| `plain` | its words alone: a task without its dates, the tags left out, links as their names — `Pay the rent` |
| `task` | for a task, the character in its checkbox: `" "` open, `"x"` done, `"/"` in progress, `"-"` cancelled, `">"` deferred; `nil` for a block that is no task |
| `page`, `date` | the page it is on, and the day when that is a journal page |
| `tags` | the block's own tags, in lower case, without the hash |
| `props` | its properties: `{ author = "Bolesław Prus" }` for a line `author:: Bolesław Prus` under it |
| `children` | the blocks under it (from `brulion.blocks` and `ctx.block`) |
| `ref` | where the block is. Give it to `brulion.replaceBlock` and the other writing functions to change the block; it stops working when the line changes |
| `path`, `line` | from `brulion.blocks` and `ctx.block`: the page's file and the block's line in it, counted from 1 — `brulion.ui.link(block.page, nil, block.line)` opens it there |
| `line`, `excerpt` | from `brulion.search`: the line that matches best — the most of the words you searched for — counted from 1, and the text around it |
| `due`, `scheduled`, `start`, `reminder` | from `brulion.query`: a task's dates and a reminder's time |

```luau
-- The page "Tasks" as an outline: every block, the blocks under it indented.
local lines = {}
local function show(blocks, indent)
    for _, block in blocks do
        table.insert(lines, indent .. block.text)
        show(block.children, indent .. "  ")
    end
end
show(brulion.blocks({ page = "Tasks" }), "")
return table.concat(lines, "\n")
```

## Writing
To change notes, the extension's page needs `permissions: [write]` in its properties. The console may always write.

| Function | What it does |
|---|---|
| `brulion.appendToJournal(date, text)` | adds the text at the end of that day's note; a missing note is made from your journal template. The text goes in as written: begin an item with `- `. If the day's page is encrypted, you get an error and nothing is written |
| `brulion.appendToPage(name, text)` | the same at the end of any page; a page that does not exist is made |
| `brulion.write(name, text)` | makes the page, or replaces **all** of its text; `"Meetings/Budget"` makes the folder too. A page somebody changed meanwhile is not written over: the error says `stale:` |
| `brulion.replaceBlock(ref, text, task)` | gives a block's first line the new text; with `task` (`"x"`, `" "`, `"/"`, `"-"`) it also sets the checkbox the way a click does (a finished task gets its date). Returns the block's new `ref` |
| `brulion.insertBlock(ref, text, where)` | puts new lines next to a block: `"after"` it and the blocks under it (without `where`), `"before"` it, or as the last block under it, `"child"` — indented to fit. Returns the first new line's `ref` |
| `brulion.removeBlock(ref)` | removes the block, and the blocks under it |
| `brulion.setTask(ref, status)` | only the checkbox, as a click sets it: `"x"` done (with today's date), `" "` open, `"/"` in progress, `"-"` cancelled. Returns the block's `ref` |
| `brulion.setProperty(ref, key, value)` | the block's property `key:: value`: changed when it is there, added under the block otherwise; `nil` or `""` removes it. Returns the block's `ref` |
| `brulion.setProperties(ref, { { key, value }, … })` | several properties of the block in one write (new ones in this order). Returns the block's `ref` |
| `brulion.replaceLine(ref, text)` | the whole line becomes `text`, exactly as given — indentation and all. Returns the line's new `ref` |
| `brulion.insertLine(ref, text, where)` | puts the lines of `text`, as written, after that line (`"before"`: before it). Returns the first new line's `ref` |
| `brulion.removeLine(ref)` | removes that one line |

`brulion.replaceBlock` keeps the bullet, the indentation and the task's dates (wherever they stand on the line) unless the new text has dates of its own. It and the other functions that take a `ref` **refuse** when the line has changed since your code read it — a sync arrived, you typed there — so nothing is ever written over a change the code did not see. The error has `stale` in it; read the block again. Lines added or removed above a block do not matter.

```luau
brulion.command("done", function(ctx)
    local block = ctx.block
    if not block or not block.task then
        return "Put the cursor in a task."
    end
    brulion.replaceBlock(block.ref, block.text, "x")
    return "Done: " .. block.text
end, { label = "Mark the task done", block = true })
```

```luau
-- A first step under the task at the cursor, already in progress, and a note of when.
brulion.command("split", function(ctx)
    local block = ctx.block
    if not block or not block.task then
        return "Put the cursor in a task."
    end
    local step = brulion.insertBlock(block.ref, "- [ ] The first step", "child")
    brulion.setTask(step, "/")
    brulion.setProperty(block.ref, "split", brulion.today())
    return `A first step under “{block.plain}”`
end, { label = "Split the task", block = true })

-- The done tasks of the page on screen move to the page "Archive".
brulion.command("archive", function(ctx)
    if ctx.page == "" then
        return "Open a page first."
    end
    local moved = 0
    for _, block in brulion.blocks({ page = ctx.page }) do
        if block.task == "x" and #block.children == 0 then
            brulion.appendToPage("Archive", `- [x] {block.text} (from [[{ctx.page}]])`)
            brulion.removeBlock(block.ref)
            moved += 1
        end
    end
    return `{moved} done tasks are in [[Archive]]`
end, { label = "Archive the done tasks" })
```

## Helpers

| Function | What you get |
|---|---|
| `brulion.today()` | today's date: `2026-11-13` |
| `brulion.now()` | the date and the time now: `2026-11-13 09:05` |
| `brulion.daysBetween(a, b)` | how many days from date `a` to date `b` |
| `brulion.addDays(date, n)`, `brulion.addMonths(date, n)` | the date `n` days or months later (earlier when `n` is negative): `brulion.addDays("2026-12-31", 1)` is `2027-01-01`, `brulion.addMonths("2026-01-31", 1)` is `2026-02-28` |
| `brulion.weekday(date)` | the day of the week: 1 is Monday, 7 Sunday |
| `brulion.weekStart()` | the first day of the week in your notebook's settings, counted the same way |
| `brulion.weekdayName(n, form)`, `brulion.monthName(n, form)` | the name of a weekday (1–7) or a month (1–12) in the interface's language; `form` is `"full"` (without one), `"short"` (`Mon`) or `"of"` (the Polish form after a day: `listopada`) |
| `brulion.sorted(list)` | the texts in alphabetical order, Polish letters in their places and `Chapter 2` before `Chapter 10` |
| `brulion.fold(text)` | the text in lower case and without diacritics (`Żółw` gives `zolw`): for comparing and searching |
| `brulion.lower(text)` | the text in lower case, diacritics kept (`ŻÓŁW` gives `żółw`, which `string.lower` cannot do) |
| `brulion.plain(text)` | the words of a line: tags left out, links as their names (`Read [[Books/Dune]] #evening` gives `Read Dune`) |
| `brulion.parseRecurrence(text)` | how Brulion reads a repeat ("every 2 weeks on Monday", "co miesiąc 15."): `{ every = "week", interval = 2, weekdays = { 1 } }`, or `nil` |
| `brulion.parseWeekdays(text)` | a list of weekdays, `"mon, wed and fri"` gives `{ 1, 3, 5 }`; `nil` when it is not one |
| `brulion.formatRecurrence(rule, lang)` | such a repeat in words, in `"en"` or `"pl"`: `every week on Monday, Friday` |
| `brulion.formatNumber(n, decimals)` | a number as text, with the decimal comma in a Polish notebook: `82,5` |
| `brulion.toUtc(datetime)`, `brulion.fromUtc(text)` | a local date and time as the UTC moment other apps write (`2026-11-20 18:30` gives `2026-11-20T17:30:00.000Z` in Poland in November), and back; `brulion.fromUtc` gives `nil` for anything that is not such a moment |
| `brulion.lang()`, `brulion.uiLang()` | the language of the notes and of the interface: `"pl"` or `"en"` |
| `brulion.log(text)`, `print(…)` | a line in the Luau console |
| `brulion.status(text)` | says what a command waiting for an answer is doing now ("Reading “Home”…"); the AI chat shows it under the AI's dots, `brulion.status("")` clears it |
| `brulion.timer(seconds, { label = "Tea", message = "The tea is ready." })` | starts the extension's own timer (below, Timers) |
| `brulion.stopTimer()` | stops it |
| `brulion.notify(text, { title = "…", page = "…" })` | shows you a notification from the extension (below, Notifications): `true` when it was shown, else `false` and why not |
| `brulion.data(name)`, `brulion.data(name, key)` | data that comes with a built-in extension (the gym's catalog of exercises, the AI assistant's reference for writing extensions); with `key` one entry of it (the gym's instructions of one exercise: `brulion.data("instructions", "back-squat")`); `nil` in your own |

## Commands
`brulion.command(name, function(ctx) … end, { label = "…", block = true })` puts a command into the palette under its `label`.

- `ctx.page` is the name of the page on screen, an empty text when there is none.
- The palette (Ctrl+K) shows it with the name of its extension under it, while the extension is on, its code is the version you approved, and **Restricted mode** on the **Extensions** page is off. The label is one line of at most 100 characters.
- With `block = true` the command works on the block under the cursor, `ctx.block`. The palette has no block to give it and does not offer it yet. Check that `ctx.block` is there.
- With `palette = false` the palette does not offer it: a view's button (`brulion.ui.run`) or the app runs it — the AI chat runs the AI assistant's `chat` this way.
- `ctx.folder`, `ctx.path` and `ctx.shared` come from items of the folder tree's menu and of the share dialogs (below, The app).
- `ctx.selection` is what you selected in the note before choosing the command: the text selected in the block you are editing (or in the Markdown source), or the selected blocks as Markdown — what the AI in the editor works on too; an empty text when nothing is.
- With `key = "Ctrl+Alt+W"` the command suggests a keyboard shortcut; it gets it only while none of Brulion's own commands has it. Every command of an extension is in **Settings → Keyboard shortcuts**, where you can give it any shortcut.
- With `chat = true` it is a **chat partner**: the AI chat offers it as who answers a conversation. It gets `ctx.messages` (the conversation, the user's last; pictures as `images`) and `ctx.omitted` (how many first messages did not fit the model), and what it returns is its message in the conversation. More in [[AI]].
- `ctx.args` is what the caller gave the command: a message's button (below), or `brulion-cli extension run … --args '{"page": "Home"}'`; `{}` when nothing was given (write `ctx.args or {}`: a turn of the AI chat has none).
- A text the function returns is shown as a message. Returning nothing is fine. A table `{ message = "…", tone = "success", button = { label = "Open", page = "Home" } }` is a message too: `tone` is `"success"`, `"warning"` or `"error"`, and the button opens a page, runs one of the extension's commands (`command = "…"`, its `args` as `ctx.args`) or — in what a view's action returns — that view's action again (`action = "…"`, `args`): an **Undo**.

## Views
`brulion.view(name, function(params) … end, actions, { label = "…", icon = "…" })` adds a view. Its function returns what to show, built from the pieces below; with a `label` the view is in the palette. `icon` is the name of one of Brulion's icons, for example `folder`, `star`, `calendar-check`, `chart-column`, `list-checks`.

| Piece | What it shows |
|---|---|
| `brulion.ui.column({ … })` | the pieces one under another: the usual outermost piece |
| `brulion.ui.card({ … })` | the pieces inside one card |
| `brulion.ui.heading(text)` | a heading |
| `brulion.ui.text(text, muted)` | a paragraph; with `true` as the second argument in a quieter colour, with `{ muted = true, icon = "flame", tone = "success" }` also with an icon before it and in a colour (`"success"`, `"danger"`, `"accent"`) |
| `brulion.ui.link(page, label, line)` | a link to a page; with a `line` (counted from 1) it opens the page there |
| `brulion.ui.button(label, action, args, options)` | a button that calls one of the view's actions; `options` may give it a keyboard shortcut (`key = "space"`, `"1"`, `"u"`), make it the main one (`primary = true`), colour it (`tone = "success"`, `"danger"`, `"warning"`, `"info"`), add a second line under its label (`hint = "4 days"`) or an `icon` |
| `brulion.ui.markdown(text, options)` | Markdown as a note shows it — bold, links that open their pages, highlights, lists; `{ size = "large" }` makes it bigger, `{ muted = true }` quieter |
| `brulion.ui.stats({ { label = "Due", value = 12, tone = "accent" }, … })` | numbers side by side, each with its label under it |
| `brulion.ui.divider()` | a thin line across |
| `brulion.ui.menu(items, label)` | a "⋯" button with a menu (the items below) |
| `brulion.ui.row({ … })` | a card with controls side by side: checks, steppers, texts, links, buttons, menus |
| `brulion.ui.check(checked, action, args, { menu = …, label = … })` | a task's checkbox: `checked` is `true`, `false` or `"skipped"` (crossed out); `menu` opens with a right click or a long press. Only inside a row |
| `brulion.ui.stepper({ value = 3, step = 1, unit = "kg", action = "set", args = { … } })` | a number with − and +, which can also be typed in; the action gets the new number as `args.value`. Only inside a row |
| `brulion.ui.table(columns, rows)` | a table: a list of headings and a list of rows, each a list of texts. Best with up to four columns |
| `brulion.ui.chart({ kind = "line", labels = { … }, series = { { name = "…", values = { … } } } })` | a chart, `"line"` or `"bar"`, a number per label |
| `brulion.ui.month({ month = "2026-11", days = { ["2026-11-03"] = { state = "done", action = "…", args = { … }, menu = { … } } } })` | a month as a calendar, a square for each day: `"done"` green, `"missed"` red, `"skipped"` crossed out, `"due"` outlined, `"future"` faint, `"rest"` plain; a tap on a day with an `action` calls it, a right click or a long press opens its `menu`. The weeks start on your notebook's first day of the week, today has a ring |
| `brulion.ui.heatmap({ columns = { "3.11", "10.11" }, rows = { { label = "Chest", values = { 4200, 3900 }, texts = { … }, note = "3900 kg" } } })` | a grid of squares, a row per thing and a column per period (the gym's volume per muscle and week), each square stronger the bigger its value against the row's largest (`scale = "all"`: the whole grid's); `nil` or 0 is an empty square. `texts` are what a square says when you point at it or tap it, `note` a short text at the row's end |
| `brulion.ui.pictures({ "assets/cat.jpg", { src = "https://example.com/dog.jpg", alt = "A dog on a meadow", caption = "Rex" } }, { label = "Pets" })` | pictures side by side (up to eight): a picture of your notebook by its path, as `brulion.attachments()` names it, or one from the internet by its address. Those from the internet show as in notes — from this device's cache, downloaded once you tap **Show the pictures** or with "Show pictures from the internet without asking" on. `alt` describes a picture for a screen reader, `caption` goes under it |
| `brulion.ui.empty(title, text, icon)` | what to show when there is nothing to show, with an icon of your choice |
| `brulion.ui.open(label, view, params, options)` | opens another view of the extension, with `params` for its function; with `options` as a button's (`{ primary = true, icon = "play" }`) it looks like a button |
| `brulion.ui.run(label, command)` or `brulion.ui.run("Add", "add", { icon = "plus" })` | a button that runs one of the extension's commands, with an icon if you give one |
| `brulion.ui.input({ placeholder = "…", label = "…", action = "add", submit = "Add" })` | a text field with a button: Enter or the button gives the action what was typed as `args.value`, then the field empties (`keep = true` keeps it). `multiline = true` makes it several lines: Ctrl+Enter or the button |
| `brulion.ui.select({ options = { "A", { label = "B", value = "b" } }, value = "b", action = "pick" })` | a button with the chosen option; its menu lists them all, and a choice gives the action the option's `value` |
| `brulion.ui.slider({ value = 3, min = 1, max = 5, step = 1, unit = "", action = "set" })` | a number picked on a line, shown beside it; the action gets it as `args.value` when you let go (or press an arrow key) |
| `brulion.ui.date({ value = "2026-11-21", action = "move" })` | a day on a button that opens a calendar; the action gets the day picked — or `""` for "No date" |
| `brulion.ui.toggle(on, action, args, { label = "…" })` | a switch; a tap gives the action `args.value`, `true` or `false` |
| `brulion.ui.progress(value, max, label)` or `brulion.ui.progress({ value = 3, max = 4, label = "3 of 4", tone = "success" })` | a progress bar filled to `value` of `max` (1 if you leave it out), with its label above it; a `tone` (`"success"`, `"danger"`, `"warning"`) colours the label and the bar |
| `brulion.ui.header("Gym", { text = "Workouts in your journal", button = brulion.ui.run("Start a workout", "start") })` | your page's header: its title, a quieter line under it and a button at its end (`brulion.ui.button`, `brulion.ui.run` or `brulion.ui.open`) |
| `brulion.ui.tabs({ { label = "Today", view = "today", icon = "dumbbell" }, { label = "Progress", view = "progress" } }, { selected = "today" })` | your extension's views as tabs; the `selected` one is raised (without it: the view you are in), a tap opens the tab's view |
| `brulion.ui.timer({ stop = "Skip" })` | your extension's running timer (`brulion.timer`): its label, the time left and a bar, and a button that stops it; nothing while no timer runs |
| `brulion.ui.pager("Week 48", { previous = { label = "Previous week", params = { week = 47 } }, next = { label = "Next week", params = { week = 49 } }, reset = { label = "This week", params = {} } })` | arrows around a period's title (as the habits' month): each draws your view again with its `params`, `reset` is a quiet button back to the present (give it only while another period shows); ← and → (Page Up, Page Down) take the arrows too |
| `brulion.ui.builtinSlot(slot, fallback)` | inside a `wrap` slot decorator, draws Brulion's own built-in content for `slot` (up to 4 nested decorators, falling back automatically to the built-in content if the decorator fails); shows `fallback` when drawn standalone |

The six from `brulion.ui.input` to `brulion.ui.progress` can stand in a row or on a line of their own, which they then fill.

A page of its own — a header, tabs between your views and your timer:

```luau
brulion.view("today", function(params)
    return brulion.ui.column({
        brulion.ui.header("Breathing", { text = "Four seconds in, four out", button = brulion.ui.run("Start", "breathe") }),
        brulion.ui.tabs({ { label = "Today", view = "today", icon = "timer" }, { label = "History", view = "history" } }),
        brulion.ui.timer({ stop = "Stop" }),
        brulion.ui.text("Press Start and breathe with the bar."),
    })
end, nil, { label = "Breathing", icon = "timer" })

brulion.view("history", function(params)
    local week = params.week or 48
    return brulion.ui.column({
        brulion.ui.tabs({ { label = "Today", view = "today" }, { label = "History", view = "history" } }),
        brulion.ui.pager(`Week {week}`, {
            previous = { label = "Previous week", params = { week = week - 1 } },
            next = { label = "Next week", params = { week = week + 1 } },
        }),
        brulion.ui.empty("Nothing yet", "Your sessions will be listed here.", "timer"),
    })
end)

brulion.command("breathe", function(ctx)
    brulion.timer(4 * 60, { label = "Breathing" })
    return "Breathe"
end)
```

A **menu** is a list of items: `{ label = "…", action = "…", args = { … } }` calls one of the view's actions, `{ label = "…", page = "…", line = 5 }` opens a page, `{ label = "…", view = "…", params = { … } }` opens another view of the extension, `{ label = "…", journal = "2026-11-03" }` opens that day of the journal.

The view's function has to return a piece (a list of pieces is shown as a column): a view that returns nothing says so instead of staying empty. A piece that is not always there can be written `condition and brulion.ui.text("…") or nil` — a `nil` inside a column or a row is skipped, and a `nil` cell of a table shows empty.

**Actions** are the functions in the third argument, by name. A button, a check or a stepper names one and carries `args` for it — put there what the action needs, such as a block's `ref` and `text`. The view is drawn again after every action and whenever a note changes, so its function should read the notebook each time and never ask or write. The view below has an action that writes, so its page needs `permissions: [write]`.

```luau
brulion.view("ideas", function(params)
    local rows = { brulion.ui.heading("Ideas") }
    for _, block in brulion.blocks({ tag = "idea" }) do
        table.insert(rows, brulion.ui.row({
            brulion.ui.text(block.text),
            brulion.ui.link(block.page),
            brulion.ui.button("To today", "copy", { text = block.text, page = block.page }),
        }))
    end
    if #rows == 1 then
        return brulion.ui.empty("No ideas yet", "Tag a line with the idea tag.")
    end
    return brulion.ui.column(rows)
end, {
    copy = function(args)
        brulion.appendToJournal(brulion.today(), `- {args.text} (from [[{args.page}]])`)
    end,
}, { label = "Ideas", icon = "star" })
```

```luau
-- The journal's month: days with a note are green, the past ones without one red. Every open
-- task due this month has a menu, and a tick says so with Undo.
brulion.view("journal-month", function(params)
    local today = brulion.today()
    local month = params.month or today:sub(1, 7)
    local days, written, day = {}, 0, month .. "-01"
    while day:sub(1, 7) == month do
        local state = if day > today then "future" elseif brulion.page(day) then "done" else "missed"
        written += if state == "done" then 1 else 0
        days[day] = { state = state, menu = { { label = "Open the journal", journal = day } } }
        day = brulion.addDays(day, 1)
    end
    local lines = {
        brulion.ui.heading(`{brulion.monthName(tonumber(month:sub(6, 7)))} {month:sub(1, 4)}`),
        brulion.ui.card({
            brulion.ui.text(`{written} days written`, { icon = "book-open", tone = "accent" }),
            brulion.ui.month({ month = month, days = days }),
        }),
    }
    local last = brulion.addDays(brulion.addMonths(month .. "-01", 1), -1)
    for _, task in brulion.query(`type:tasks status:open due:{month}-01..{last} sort:due`, 20).items do
        table.insert(lines, brulion.ui.row({
            brulion.ui.check(false, "set", { ref = task.ref, status = "x" }, {
                label = task.plain,
                menu = { { label = "Cancel it", action = "set", args = { ref = task.ref, status = "-" } } },
            }),
            brulion.ui.text(task.plain),
            brulion.ui.text(task.due, { muted = true, icon = "calendar" }),
            brulion.ui.menu({ { label = "Open its page", page = task.page } }),
        }))
    end
    return brulion.ui.column(lines)
end, {
    set = function(args)
        local ref = brulion.setTask(args.ref, args.status)
        return {
            message = if args.status == "x" then "Done" else "Cancelled",
            tone = "success",
            button = { label = "Undo", action = "set", args = { ref = ref, status = " " } },
        }
    end,
}, { label = "The journal's month", icon = "calendar" })
```

When the function has much to work out, it can keep the result in a variable together with `brulion.revision()`, and work it out again only when that number changed — the [[Habits]] do so.

The view below takes what you type and choose: a slider, a choice, a note, a day and a switch. With `panel = "journal"` it is also a section of the side panel beside every day of the journal.

```luau
local mood = { level = 3, weather = "sun", walked = false }

brulion.view("mood", function(params)
    return brulion.ui.column({
        brulion.ui.heading(`How is {params.date or brulion.today()}?`),
        brulion.ui.slider({ value = mood.level, min = 1, max = 5, step = 1, label = "Mood", action = "level" }),
        brulion.ui.select({
            options = { { label = "Sun", value = "sun" }, { label = "Rain", value = "rain" }, "Snow" },
            value = mood.weather, label = "Weather", action = "weather",
        }),
        brulion.ui.input({ placeholder = "What made it so?", action = "note", submit = "Write it down" }),
        brulion.ui.row({
            brulion.ui.date({ value = params.date or brulion.today(), label = "Day", action = "day" }),
            brulion.ui.toggle(mood.walked, "walked", nil, { label = "A walk" }),
        }),
        brulion.ui.progress({ value = mood.level, max = 5, label = `{mood.level} of 5`, tone = "accent" }),
    })
end, {
    level = function(args) mood.level = args.value end,
    weather = function(args) mood.weather = args.value end,
    walked = function(args) mood.walked = args.value end,
    day = function(args) mood.day = args.value end,
    note = function(args)
        local walk = if mood.walked then ", a walk" else ""
        brulion.appendToJournal(mood.day or brulion.today(), `- Mood {mood.level}/5, {mood.weather}{walk}: {args.value}`)
        return "Noted"
    end,
}, { label = "Mood", icon = "heart", panel = "journal" })
```

## Views in a page and in the side panel
A view can be drawn **inside a page**: write a `view` code block whose first line names it — the extension's id, a slash, the view's name — and whose next lines are its params, `name: value`. The slash menu offers every view with a label as **View: …**, which writes the block for you. The view works there as on its own: its buttons, checks and fields act, and it follows your notes. It also gets the page's `page`, `path` and `date` among its params. A click beside its controls edits the block's text.

````markdown
```view
docs/mood
```
````

`panel = true` in a view's last argument makes it a section of the **side panel** beside every page and day; `panel = "page"` beside pages only, `panel = "journal"` beside days of the journal only. On a phone the side panel is the drawer from the right edge. `panel = "sidebar"` puts it into the **pages panel** on the left instead, under Favorites and Recent.

## Macros
`brulion.macro(name, function(ctx) … end, { description = "…", args = { "…" }, example = "…" })` gives your notes a **macro**: writing `{{ext:<extension>/<name> arguments}}` anywhere in a note shows what the function returns, in the text, always up to date. The extension is named by its id (its page's title in small letters, without Polish letters, with `-` for spaces: "Word count" is `word-count`). Typing `{{` in a note offers the macros with their descriptions.

- `ctx.args` is the list of arguments, separated by commas: `{{ext:a/b Squat, 30}}` gives `{ "Squat", "30" }`; `ctx.text` is them as written.
- `ctx.page` and `ctx.path` name the note the macro is in, `ctx.date` its day when it is a day of the journal.
- Return a text, a number, `brulion.ui.text` (muted, or in a colour), `brulion.ui.link`, `brulion.ui.heading` (bold) — or a list of them. It is always shown as text, never as HTML.
- A macro is computed again by itself when a note it read changes, and when one of its extension's settings does. It may not ask a question nor change anything — no writes, no settings set, no timers, no notifications —, and it has a quarter of a second.
- A macro of an extension that has not run on this device shows a lock: a click shows the extension's code, to read before you run it.
- The value shows wherever the note's text does: in **Tasks**, the backlinks, the results of a query and the cells of a database view, and in blocks you copy and paste into a mail or an office app. Exports to HTML, PDF and Word show it too; Markdown exports and copied Markdown keep the macro as written.

```luau
brulion.macro("words", function(ctx)
    local name = ctx.args[1] or ctx.page
    local n = 0
    for _ in (brulion.read(name) or ""):gmatch("%S+") do
        n += 1
    end
    return { brulion.ui.heading(tostring(n)), " words in ", brulion.ui.link(name) }
end, { description = "How many words a page has", args = { "page" }, example = "Dom" })
```

## Template variables
`brulion.variable(name, function(ctx) … end, { description = "…" })` gives your [[Journal, calendar and templates|templates]] a variable: `{{<extension>/<name>}}` in a template is replaced by what the function returns when the template is used — Markdown, as many lines as you like. `ctx.date` is the day the template is filled for. Unlike a macro the value is written into the note once.

```luau
brulion.variable("agenda", function(ctx)
    local day = ctx.date or brulion.today()
    local lines = {}
    for _, task in brulion.query("type:tasks status:open sort:due", 50).items do
        if task.due and task.due <= day then
            table.insert(lines, `- [ ] {task.plain} ([[{task.page}]])`)
        end
    end
    return if #lines > 0 then table.concat(lines, "\n") else "- Nothing due"
end, { description = "Open tasks due by the note's day" })
```

## Reactions
`brulion.on(event, function(e) … end)` runs the function when something happens:

| Event | When | `e` |
|---|---|---|
| `"save"` | right after this device saved a page | `page`, `path` |
| `"change"` | after notes changed anywhere — your typing, a sync, another program, **another extension** — once the changes have settled | `pages` (their names; a deleted page too), `paths`, `by` (the other extensions that wrote), `sources` (`"app"`, `"extension"`, `"sync"`, `"other"`) |
| `"task"` | a task was ticked off, opened again, cancelled or put in progress | the task as a block, with `task` (its status now), `previous`, `source` and `by` |
| `"journal"` | a day's note was made: the first line written into a day, not the day opened | `date`, `page`, `path`, `source`, `by` |
| `"open"` | the notebook was opened (once, after the extensions loaded) | `date` |
| `"day"` | a new day began while Brulion runs | `date`, `previous` |
| `"timer"` | the extension's own timer ended, also while Brulion was closed (`late`) | `label`, `seconds`, `late` |
| `"route"` | the screen shows something else: a page, a day, a view | `view`, `page`, `path`, `date`, `previous`, `extension`, `name` |

A reaction never hears what its own extension wrote — so it never answers itself — but it hears every other extension: a task ticked in one extension's view reaches the page another one keeps. Extensions answering each other stop after four rounds. A sync brings what another device's extensions wrote, with `source = "sync"`, and through Syncthing or another program with `"other"`: a reaction that adds something for every event should answer `"app"` and `"extension"` only, or the line comes once from each device. A reaction cannot ask a question (it may show a notification), and one that fails three times in a row is switched off until the extension is loaded again.

However much changes at once, a reaction gets one `"change"` with all the pages, and at most 200 of the other events: after a first sync of thousands of notes the newest 200 days, and the console says that there were more. The reactions of one extension write at most 5000 times and add at most 4 MB in an hour, ask the model at most 30 times and show at most 10 messages, and a page they and another device keep changing in turns is passed on 30 times. When they want to write or ask more than that, or keep making new pages in answer to another device (more than 100 times without an hour's break; times less than 30 seconds apart count as one, so a sync that brings pages for more than 50 minutes can do it too), Brulion switches this extension's reactions off on this device and tells you why. Its commands go on working. An eleventh message in an hour is only not shown. A pair of devices that stays under these limits and only changes existing pages is not noticed. To let the reactions run again, switch the extension off and on on the **Extensions** page. Typing never waits for a reaction. None runs while Brulion is locked (what happened meanwhile comes after you unlock it), in **Restricted mode**, or for an extension that is off or whose code you have not approved here. The browser edition runs no reactions, not those of WASM plugins either.

```luau
local here = { app = true, extension = true }   -- "sync" and "other" may be another device

-- A line in today's journal for every task done on this device.
brulion.on("task", function(e)
    if e.task == "x" and here[e.source] then
        brulion.appendToJournal(brulion.today(), `- Done: {e.plain} ([[{e.page}]])`)
    end
end)

-- A new day's note gets a line to start from.
brulion.on("journal", function(e)
    if here[e.source] then
        brulion.appendToPage(e.path, "- Three things for today:")
    end
end)
```

## Questions

| Function | What you get |
|---|---|
| `brulion.ask(question)` | a line of text you typed; an empty text when you closed the window |
| `brulion.choose(question, { "A", "B" })` | the option you tapped; `nil` when you closed the window |
| `brulion.form(title, fields)` | numbers, each with − and +, and lines of text: `{ key = number or text }`; `nil` when you closed the window |

A number field of a form is `{ key = "reps", label = "Reps", value = 8, step = 1, unit = "" }`, a text field `{ key = "name", label = "Name", kind = "text", value = "", placeholder = "e.g. Meditation" }` — the placeholder is the grey example in the empty field. Questions work in commands and in actions, not in views or reactions and not while the page is loading. A dialog shows at most the first 10 000 characters of a question's text; `brulion.choose` takes up to 500 options and `brulion.form` up to 50 fields.

```luau
brulion.command("walk", function(ctx)
    local answer = brulion.form("A walk", {
        { key = "km", label = "Distance", value = 3, step = 0.5, unit = "km" },
        { key = "min", label = "Time", value = 40, step = 5, unit = "min" },
        { key = "where", label = "Where", kind = "text", value = "", placeholder = "e.g. the park" },
    })
    if answer == nil then
        return nil
    end
    local km, min = brulion.formatNumber(answer.km), brulion.formatNumber(answer.min)
    local where = if answer.where ~= "" then ` ({answer.where})` else ""
    brulion.appendToJournal(brulion.today(), `- Walk: {km} km in {min} min{where}`)
    return "The walk is in today's journal"
end, { label = "Log a walk" })
```

## Settings
`brulion.settings({ … })` gives the extension settings of its own, and buttons beside them: **Settings → Extensions** shows them under the extension, where you change them (the corner of its page has **Settings** with the same). `brulion.setting(key)` reads one; `brulion.setSetting(key, value)` changes one from the code. They are kept on this device, not in the notebook: a phone and a computer may each have their own.

| A setting | What it is |
|---|---|
| `{ key = "budget", label = "Monthly budget", value = 2000, step = 100, unit = "zł" }` | a number with − and +, which can also be typed in |
| `{ key = "currency", label = "Currency", value = "zł" }` | a line of text |
| `{ key = "cents", label = "Show the cents", value = false }` | a switch |
| `{ key = "period", label = "Period", options = { "month", "week" } }` | one of the options |
| `{ key = "days", label = "Days back", value = 7, min = 1, max = 31 }` | a number that stays from `min` to `max` |
| `{ key = "list", label = "Shops", value = "", multiline = true }` | several lines of text |
| `{ key = "token", label = "Token", value = "", secret = true }` | a line of text hidden as you type it |
| `{ key = "now", kind = "button", label = "Count now", command = "count", button = "Count" }` | a button that runs one of the extension's commands (`icon = "…"`, `tone = "accent"` or `"danger"` too) |
| `{ key = "more", kind = "heading", label = "More" }` | a heading over the settings after it |

`value` is what it is until you change it, `description = "…"` a sentence under it. A button and a heading have no value. The [[Gym]] has one too: the rest between sets.

```luau
brulion.settings({
    { key = "glass", label = "A glass", value = 250, step = 50, unit = "ml" },
    { key = "goal", label = "A day's goal", value = 2000, step = 250, unit = "ml" },
    { key = "drink", kind = "button", label = "A glass now", command = "water", button = "Drink", icon = "plus" },
})

brulion.command("water", function(ctx)
    local glass, goal = brulion.setting("glass"), brulion.setting("goal")
    brulion.appendToJournal(brulion.today(), `- Water: {glass} ml`)
    local drunk = 0
    for _, block in brulion.blocks({ page = brulion.today() }) do
        drunk += tonumber(block.text:match("^Water: (%d+) ml")) or 0
    end
    return `{drunk} of {goal} ml today`
end, { label = "A glass of water" })
```

## Timers
`brulion.timer(seconds, { label = "Tea", message = "The tea is ready." })` starts the extension's own timer: its countdown shows under the top bar in every view (with × to stop it), and when the time is up a notification says "Tea is over" with your message. Each extension has one timer — a new one replaces it —, `brulion.stopTimer()` stops it, and `brulion.on("timer", function(e) … end)` runs when it ends (`e.label`, `e.seconds`, `e.late`).

On Android the notification comes even when Brulion is closed: the timer's end is set as an alarm when it starts (and taken back when it stops). On a computer it comes while Brulion runs — also in the tray with its window closed —, in the browser while its tab is open. Brulion started again during a timer shows it counting on; one that ended meanwhile runs its `"timer"` reactions when the notebook opens, with `e.late` true.

```luau
brulion.command("tea", function(ctx)
    brulion.timer(4 * 60, { label = "Tea", message = "The tea is ready: take the bag out." })
    return "Four minutes"
end, { label = "Tea timer" })

brulion.on("timer", function(e)
    brulion.appendToJournal(brulion.today(), `- {os.date("%H:%M")} {e.label} ({e.seconds // 60} min)`)
end)
```

## Notifications
`brulion.notify("The report is due tomorrow.", { title = "Report", page = "Work" })` shows you a notification: a system notification, or a message in the app while Brulion is in front, titled with the extension's name. `title` says what it is about, `page` is a page that opens when you tap it; both may be left out. An extension needs no permission for it — a notification changes no note.

It gives `true` when the notification was shown, else `false` and the reason: `"turned off"` when you turned notifications from extensions off in **Settings → Extensions**, `"too many: at most 10 an hour"` (one extension shows at most 10 an hour), `"empty"` for a text of nothing but spaces, `"not available here"` where no app shows them (the command line). A macro, a template variable and an extension's code while it loads get `false` too: notify from a command, a view's action or a reaction. The text is cut to 1000 characters, the title to 80.

```luau
brulion.command("due-soon", function(ctx)
    local due = brulion.query("type:tasks status:open due:today..+3d", 20)
    if due.total == 0 then
        return "Nothing is due in the next three days"
    end
    local shown, why = brulion.notify(`{due.total} tasks are due in the next three days`, { title = "Due soon" })
    return if shown then "Notified" else `Not notified: {why}`
end, { label = "Tell me what is due soon" })
```

## Shared code
`brulion.require("Shared helpers")` gives what the code of another extension page returns — usually a table of functions that several extensions use, so each of them does not carry its own copy. That page is an extension like any other (tagged `extension`, its code in `luau` blocks, ending with `return`), and it runs only once you approved it on this device. Each extension that uses it gets a copy of its own, with its own permissions: shared code can never do more than the extension using it may. When the shared page changes, the extensions using it load again.

```luau
-- The page "Shared helpers" ends with `return M`: a table of functions.
local shared = brulion.require("Shared helpers")

brulion.command("open-tasks", function(ctx)
    return shared.count(brulion.query("type:tasks status:open", 1).total, "open task", "open tasks")
end, { label = "How many open tasks" })
```

## AI
`brulion.ai("question")` asks the model chosen in **Settings → AI** and returns its answer as text; a table adds `system`, `model`, `maxTokens`, `effort`, `thoughts = true` (the reply's `thoughts`: what the model thought — Claude's summary of its thinking, a server's reasoning, the model on the device's thoughts), `images` (pictures of the notebook for a model that sees: `brulion.ai({ prompt = "What does it say?", images = { "receipt.jpg" } })`), `messages` for a conversation and `tools` the model may call. The page needs the permission `ai`. Without a provider in the settings, or when it answers with an error, the call is an error your code can catch with `pcall`; an answer may take 5 minutes, and the request ends when you lock the app, turn the extension off or open another notebook. Pictures cannot be sent yet: a request with `images` is an error. The browser edition asks no model. More in [[AI]].

`brulion.aiModel()` says which model that is — `{ provider, model, name, onDevice, small, trained, … }`, or `nil` when none is set up —, so that your code can ask a small model on the device for less: `local m = brulion.aiModel(); if m and m.onDevice then … end`.

## The app
`brulion.app` is Brulion itself: what it shows, its commands, this device's settings and the notebook's, its colours and its toolbar, status bar and menus. Reading needs nothing; changing needs the permission `app` (`permissions: [app]`). What it changes is the app on this device — like the settings you change by hand — and what an extension put into the app goes away when it is switched off.

| Function | What it does |
|---|---|
| `brulion.app.state()` | what is on screen: `view` (`"journals"`, `"page"`, `"calendar"` …), `page`, `date`, `dark`, `touch`, `narrow`, `width`, `height`, `platform`, `language` |
| `brulion.app.commands()` | the command palette's commands, each `{ id, title, shortcut, enabled }` |
| `brulion.app.run(id)` | runs one: `brulion.app.run("go.calendar")`, `brulion.app.run("theme.toggle")` |
| `brulion.app.settings()` | the settings an extension may change, with their values and what they take: this device's (`scope = "device"`), then the notebook's own (`scope = "notebook"`, kept in `.brulion/config.json` and synced: `journalsFolder`, `journalFileFormat`, `journalTemplate`, `templatesFolder`, `newPagesFolder`, `weekStartsOn`, `defaultReminderTime`, the flashcards' `flashcards.tags`, `flashcards.clozeBold` …, `themePage`) |
| `brulion.app.get(key)`, `brulion.app.set(key, value)` | one setting: `brulion.app.set("density", "compact")`, `brulion.app.set("focusMode", true)`, `brulion.app.set("editorFontSize", 18)`; the notebook's for every device of it: `brulion.app.set("journalsFolder", "Diary")`, `brulion.app.set("weekStartsOn", "sunday")`, `brulion.app.set("themePage", "Themes/Sepia.md")`; `brulion-cli extension run` reads only the notebook's (`brulion.app.get("journalsFolder")`) |
| `brulion.app.navigate(view)` | shows a view: `"calendar"`, `"tasks"`, `{ view = "tasks", query = "status:open" }` |
| `brulion.app.open(page, { line = 12, side = true })` | opens a page, at a line, in the side panel |
| `brulion.app.back()` | goes back |
| `brulion.app.toast(text, { tone = "success", button = { label = "Undo", command = "undo" } })` | a message, with a button that runs one of the extension's commands |
| `brulion.app.theme({ … })` | Brulion's colours, corners and fonts while the extension runs (below) |
| `brulion.app.contribute(place, item)` | puts a button or an entry into the app (below) |
| `brulion.app.remove(place, id)`, `brulion.app.contributions()` | takes one away; lists every extension's |
| `brulion.app.inputRule({ match = "->", replace = "→" })`, `brulion.app.inputRules()` | text replaced as you type (below); every extension's rules |
| `brulion.app.tagStyle({ tag = "pilne", tint = "danger" })`, `brulion.app.tagStyles()` | blocks with a tag drawn in a colour (below); every extension's styles |
| `brulion.app.replaceView("tasks", "board")`, `brulion.app.replacedViews()` | one of your views shown in place of a built-in one (below); every extension's replacements |
| `brulion.app.decorate(spec)`, `brulion.app.decorators(slot)` | wraps or customizes a slot (`page.header`, `page.footer`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer`, `agents.mentionProvider`, or a built-in view) using declarative `brulion.ui` nodes and `brulion.ui.builtinSlot`; lists active decorators |

Moving around (`navigate`, `open`, `back`, `run`) and messages happen after the call — in commands, actions and reactions, not while the page loads. `"route"` among the reactions runs when the screen shows something else: `e.view`, `e.page`, `e.date`.

**Colours.** `brulion.app.theme` takes the names of Brulion's design tokens: `bg`, `bgElevated`, `bgSunken` (the surfaces), `fg`, `fgMuted` (text), `accent`, `link`, `tagFg`, `border`, `selection`, `mark` (highlights), `danger`, `warning`, `success` and more, the corners `radius`, `radiusSm`, `radiusLg`, the room between things `space` (3 to 6, normally 4), and the fonts `fontUi`, `fontSans`, `fontSerif`, `fontMono`. A colour is `"#rrggbb"`; colours for one mode go into `dark = { … }` or `light = { … }`. A misspelt name is an error that names the right one. The same names, as plain lines in a `theme` block, make a theme page that needs no code at all ([[Getting started#Themes|Themes]]); an extension's colours go over it.

```luau
-- Sepia: paper-coloured pages in the light mode, a teal accent, rounder corners.
brulion.app.theme({
    accent = "#1f8a80",
    radius = 9,
    light = { bg = "#f4ecd8", bgElevated = "#fbf5e6", bgSunken = "#ebe1c8", fg = "#3b2f20" },
    dark = { bg = "#14110c" },
})
```

**Buttons, entries and slot decorators.** `brulion.app.contribute(place, item)` puts an item into one of fifteen places: `"toolbar"` (a button of the top bar), `"statusbar"` (a text at the window's bottom), `"sidebar"` (an entry of the side bar), `"pageMenu"` (a page's menu), `"blockMenu"` (a block's menu), `"slash"` (the `/` menu), `"tabMenu"` (a tab's menu), `"folderMenu"` (the menu of a row in the folder tree), `"bottomNav"` (a button of the phone's bottom navigation), `"keyboardToolbar"` (a button of the editing toolbar on the phone's keyboard), `"share"` (an action of the share dialogs), `"page.header"` (beside a page's header), `"page.footer"` (in a page's footer, desktop and phone), `"agents.composer.controls"` (in the Agents composer controls row), and `"agents.composer.below"` (below the Agents composer). An item has an `id`, a `label`, an `icon`, and says what it does: `command` (one of the extension's commands), `view`, `page`, `run` (a palette command) or, in the `/` menu, `insert` (text to write). The same `id` again replaces the item — a status bar text that counts something simply contributes itself again. The label is your text: Brulion does not translate it.

`brulion.app.decorate(spec)` registers a typed slot decorator across five cardinalities (`single`, `list`, `keyed`, `chain`, `wrap`) — including `page.header`, `page.footer`, `agents.composer.below`, `agents.toolCard` (keyed by tool kind or title), `note.blockRenderer` (keyed by custom fenced code language, never overriding built-in `calc`, `dataview`, `mermaid`, `chart`, `base`, or `view`), `agents.mentionProvider` (keyed `@`-mentions in Agents), and built-in views. Wrap decorators render the built-in UI through `brulion.ui.builtinSlot` up to 4 levels deep and automatically fall back to the built-in UI if a plugin fails; Settings and Extensions are protected and can never be wrapped or replaced.

What a command gets depends on where it was chosen: a tab's page as `ctx.page`; in the folder tree the row's path as `ctx.path`, and the folder as `ctx.folder` or the page as `ctx.page`; on the keyboard's toolbar the block you are editing, `ctx.block`, and what is selected in it, `ctx.selection`; in a share dialog what is shared, `ctx.shared` — `text`, `title`, `incoming` (`true` when another app shared it into Brulion, `false` for a page shared from Brulion's "Export page") and, for files, `files`. A share action only runs a command, and it takes the share: Brulion saves nothing itself then. The bottom navigation and the keyboard's toolbar show only icons, so their buttons need an `icon`. There is room for 2 buttons of all extensions on the bottom navigation — they come after its views and never take one's place —, for 4 buttons of one extension (8 in all) on the keyboard's toolbar and 4 share actions (8 in all), 4 per extension (12 in all) in `page.header` and `page.footer`, 2 per extension (6 in all) in `agents.composer.controls`, and 2 per extension (4 in all) in `agents.composer.below`; every other place takes 16 items of an extension.

```luau
-- Today's open tasks in the status bar, always up to date, and a `/` entry for a meeting.
local function count()
    local due = brulion.query("type:tasks status:open due:<=today", 1).total
    brulion.app.contribute("statusbar", {
        id = "due",
        label = if due == 0 then "Nothing due" else `{due} due today`,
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
    label = "Meeting notes",
    insert = "## Meeting\n- Who:\n- Decisions:\n- [ ] Next step",
})
```

```luau
-- Whatever is shared saved as a bookmark, and a button on the phone's keyboard that marks the
-- block you are editing as important.
brulion.command("bookmark", function(ctx)
    if not ctx.shared then
        return
    end
    brulion.appendToPage("Bookmarks", `- {ctx.shared.title}: {ctx.shared.text:sub(1, 200)}`)
    return "Bookmarked"
end, { palette = false })

brulion.command("important", function(ctx)
    if ctx.block then
        brulion.setProperty(ctx.block.ref, "important", "yes")
    end
end, { palette = false })

brulion.app.contribute("share", { id = "bookmark", label = "Bookmark", icon = "bookmark", command = "bookmark" })
brulion.app.contribute("keyboardToolbar", { id = "important", label = "Important", icon = "flag", command = "important" })
```

**As you type.** `brulion.app.inputRule({ match, replace })` replaces text the moment you type it: `->` becomes `→` when you type the `>`. One Ctrl+Z brings back what you typed. With `word = true` only a whole word is replaced, once you type a space or punctuation after it. It works in source mode too. Nothing is replaced in code, formulas, link targets, web addresses or the frontmatter, nor when you paste. Brulion comes with no rules of its own — an extension declares the ones you want — and `brulion.app.remove("inputRule", "->")` takes one away.

```luau
-- Arrows and dashes as you type, and a word corrected.
brulion.app.inputRule({ match = "->", replace = "→" })
brulion.app.inputRule({ match = "<-", replace = "←" })
brulion.app.inputRule({ match = "--", replace = "–" })
brulion.app.inputRule({ match = "...", replace = "…" })
brulion.app.inputRule({ match = "teh", replace = "the", word = true })
```

**Blocks by tag.** `brulion.app.tagStyle({ tag, tint })` draws every block with that tag on a coloured background with a bar at its left edge. The `tint` is one of the theme's colours — `"accent"`, `"success"`, `"danger"`, `"warning"`, `"info"`, `"neutral"`, which follow the light and the dark mode — or a colour `"#rrggbb"`. `fill = false` keeps only the bar, `bar = false` only the background. A style of `projekt` also colours `#projekt/dom`. Exports to HTML, PDF and Word show the colours too (PDF and Word: the background).

```luau
-- Urgent blocks on red, waiting ones with an amber bar.
brulion.app.tagStyle({ tag = "pilne", tint = "danger" })
brulion.app.tagStyle({ tag = "waiting", tint = "warning", fill = false })
brulion.app.tagStyle({ tag = "idea", tint = "#8e6cd8" })
```

**Your own view instead of a built-in one.** `brulion.app.replaceView("tasks", "board")` shows your view `board` wherever Tasks would show — from the bottom navigation, the icon bar, a link. The views you can replace: `"journals"`, `"tasks"`, `"calendar"`, `"habits"`, `"graph"`, `"allPages"`, `"tags"`, `"search"`. The view gets the route's own parameters (a Tasks link's `query`), and its header has **Built-in view** to open the app's own. Switch the extension off and the built-in view is back.

```luau
-- Tasks as a board of your own.
brulion.view("board", function(params)
    return brulion.ui.heading(`Open tasks: {brulion.query("type:tasks status:open").total}`)
end, nil, { label = "Board" })
brulion.app.replaceView("tasks", "board")
```

An AI agent you work with can do all of this in the running app at once, without a page — and you can undo it in the top bar's **Live** menu. See [[Extensions]] and the developer's reference.

## Luau in short
- Texts are joined with `..`, or written with backticks and braces: `` `{n} pages` ``. A list is `{ "a", "b" }` and counts from 1; `#list` is its length; `for i, item in list do … end` goes through it.
- `local` makes a variable, `function … end` a function, `--` starts a comment, `~=` means "not equal", `nil` means "nothing".
- A text counts its bytes, not its letters: `#"żółw"` is 7. Use `utf8.len(text)` for letters, `brulion.fold` to compare, `brulion.sorted` to sort.
- A number is written with a point: `82.5`. Show it with `brulion.formatNumber`.
- `brulion.now()` is the date and the time now, `os.date("%H:%M")` the time alone.
- There are no files, no network and no other programs: only `brulion`.

## Limits
One call in the app may take 5 seconds (2 seconds in the Luau console; the time you spend answering a question does not count) — a macro a quarter of a second, a template variable one second —, and all extensions together 64 MB of memory; past either, the call is stopped and the rest keeps working. A macro shows at most 400 characters; the macros of one page have 2 seconds together. A view shows up to 2000 lines, a row up to 24 controls; `brulion.blocks` gives up to 20 000 blocks; one request to a model has up to 200 000 characters. A question's text shows up to 10 000 characters, `brulion.choose` up to 500 options, `brulion.form` up to 50 fields; a timer's label 100 characters; a notification's text 1000 characters, 10 an hour from one extension; an extension's settings 64 KB; `brulion.require` goes up to 16 pages deep.

## Errors

| Message | What it means |
|---|---|
| `permission denied: write` | the page has no `permissions: [write]` in its properties |
| `permission denied: ai` | the same for `ai` |
| `stale: the block changed since it was read` | the line is no longer what the code read: read it again |
| `not a block reference` | `brulion.replaceBlock` (or `brulion.insertBlock`, `brulion.removeBlock`, `brulion.setTask`, `brulion.setProperty`) got something that is not the `ref` of a block: pass the `ref` as `brulion.blocks`, `brulion.query`, `brulion.search` or `ctx.block` gave it |
| `the task status must be one character` | `brulion.setTask` or `brulion.replaceBlock` got `"done"`: write `"x"` |
| `cannot set the property` | a property's name has letters, digits, `-` and `_` only |
| `must be one line` | a block's line or a property's value has a line break |
| `attempt to index nil` | something was not there: a page that does not exist, a block without a task, `ctx.block` outside a block |
| `argument 1 must be a string` | a function got something else than it takes; the number says which argument |
| `invalid date` | a date is not written `2026-11-13`, or there is no such day |
| `the query needs a page, a tag or a prop` | `brulion.blocks` got none of them |
| `argument 1 must be a table` | `brulion.pages("project")`: write `brulion.pages({ tag = "project" })` |
| `the view "…" returned nothing` | a view's function ended without returning what to show |
| `A view cannot wait for a question or for AI` | a view's function asked: ask in a command or an action |
| `a hook cannot ask a question` | a reaction asked |
| `cannot wait for an answer here` | a question or `brulion.ai` inside a function that `table.sort` or `string.gsub` calls |
| `an extension cannot ask a question while it loads` | a question outside a function: ask inside a command |
| `brulion.require: … waits for approval on this device` | the shared code changed elsewhere, or is new: approve its page |
| `brulion.require: no page named …`, `… is no extension page` | the page to use is not there, or not tagged `extension` |
| `brulion.require: a cycle` | two pages require each other |
| `brulion.setSetting: "…" is a number` | a value of another kind than its setting |
| `brulion.choose: at most 500 options` | too many options for one question: ask in steps |
| `timeout: the extension ran too long` | one call took too long (5 seconds in the app, 2 seconds in the console) |
| `a macro or a template variable cannot change notes` (or `… settings or timers`) | a macro or a variable wrote, set a setting or a timer: do that in a command or an action |
| `a macro returns a text, a number, brulion.ui.text, brulion.ui.link or a list of them` | a macro returned something it cannot show |

`pcall` catches an error, so the code can go on: `local ok, message = pcall(brulion.write, name, text)`. `error("…", 0)` stops the command with a message of your own.

## Current app status and known gaps

Some features described above are not yet connected in the current desktop app (they work in the extension engine or the command line and are planned for future updates):

* **A new day** — the `"day"` reaction runs, but no automated check of the app covers it yet.
* **Timers and notifications** — `brulion.timer`, `brulion.stopTimer`, and `brulion.notify` work in the desktop app (countdown banner under the top bar across views, stop button, persistence across restarts, completion notification and `"timer"` reaction, rate limit, and page links). `brulion.timer.list`, `brulion.ui.timerBanner`, `brulion.ui.grid`, `brulion.ui.mutedText`, and `brulion.ui.styledText` do not yet have dedicated automated desktop checks.
* **Places in the interface: context, phone, and share** — all fifteen contribution places and typed slot decorators (`brulion.app.decorate`, `brulion.app.decorators`, and `brulion.ui.builtinSlot` across `single`, `list`, `keyed`, `chain`, and `wrap` slots including `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer`, and `agents.mentionProvider`) work in the desktop app, an item with `run` runs that palette command, and a suggested `key` works while nothing else has it and is listed in Settings → Keyboard shortcuts. In the desktop and Android app a command run from an item still learns only the page it was used on (`ctx.page`): `ctx.block`, `ctx.selection`, `ctx.path`, `ctx.folder`, and `ctx.shared` reach only the commands the browser edition runs. `bottomNav` and `keyboardToolbar` are not yet covered by an automated app check at phone width, nor `share` on Android; a share of files passes only its text (no `ctx.shared.files`), and the browser's share target and "Open with" show no share actions.
* **Macros, template variables, view blocks, and side-panel views** — plugin macros show evaluated values (and errors or missing approval), template variables expand in templates, fenced view blocks for extensions render their views, and side-panel views appear in the Inspector. No automated check of the desktop app covers them yet.
* **Typing rules, tag colors, and replaced views** — `brulion.app.inputRule` (alongside the 9 built-in typing rules), `brulion.app.tagStyle` (in editor, reading view, and single-page exports), `brulion.app.replaceView("journals", ...)`, and replacement parameters all work in the desktop app.
* **Other missing app features** — Luau scripting has been removed; plugins run as WebAssembly modules (Blood or Rust). Creating a new plugin from the command palette, copying a plugin to another notebook, chat partners (`chat = true`), and settings for user-created plugins are not available in the desktop app yet. `brulion.checkExtension` does not yet have a dedicated automated desktop check.
* **Status line (`brulion.status`)** — status text sent by an extension is currently ignored in the desktop app.
