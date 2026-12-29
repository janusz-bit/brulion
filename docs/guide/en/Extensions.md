---
tags: [documentation]
aliases: [Extension, Luau, Luau console, Scripting]
brulion: document
---
# Extensions

Brulion can run code that lives in your notebook, as Emacs runs your init file and TiddlyWiki keeps its own code in tiddlers. An **extension** is a page tagged `extension` (or `rozszerzenie`): the code in its `luau` blocks adds commands to the palette, views of its own — on their own, inside a page or in the side panel —, macros that show a value in the text of any note, variables for templates and reactions to saves and changes. The code blocks are shown in Luau's colours. The language is Luau, a small, fast Lua with types; the code reads and writes only the open notebook, with time and memory limits, and never reaches files, the network or other apps.

Brulion's own [[Habits]], [[Gym]], [[Flashcards]], and [[AI|AI assistant]] ship as built-in WebAssembly plugins that use the same `brulion` API: **Settings → Extensions** switches each on or off (the assistant: **Settings → AI**), and you can override their code with a notebook extension page (below).

This page shows the way in. [[Extension API]] lists everything the code can call, and [[Extension recipes]] has ready pieces to copy.

## Your first extension
**Settings → Extensions → New extension** (or **New extension** in the palette, Ctrl+K) writes a page into the `Extensions` folder with an example and opens it:

````markdown
---
tags: [extension]
description: My first extension.
---
```luau
brulion.command("hello", function(ctx)
    return "Hello! Today is " .. brulion.today()
end, { label = "Hello" })
```
````

Open the palette and run **Hello**: the text the function returns appears as a message at the bottom. Change the code and the page saves itself — Brulion loads it again **at once**. Everything around the code blocks (headings, notes, examples in other languages) is documentation for you.

## How it works
The page's code runs once when it is loaded, from top to bottom, and says what the extension has: `brulion.command` a command, `brulion.view` a view, `brulion.on` a reaction. Afterwards Brulion calls those functions — a command when you choose it, a view when it is shown. Everything the code can do with the notebook is in one table, `brulion`: `brulion.today()`, `brulion.pages()`, `brulion.read("Home")`, `brulion.query("type:tasks status:open")` and the rest of [[Extension API]].

Variables live only until the page is saved again or Brulion is closed. What should stay belongs in your notes.

## A command about the page on screen
A command gets `ctx`: `ctx.page` is the name of the page on screen (an empty text when there is none). What the function returns is shown as a message.

```luau
brulion.command("count-words", function(ctx)
    if ctx.page == "" then
        return "Open a page first."
    end
    local words = 0
    for _ in (brulion.read(ctx.page) or ""):gmatch("%S+") do
        words += 1
    end
    return `{ctx.page}: {words} words`
end, { label = "Count the words of this page" })
```

With `block = true` after the label, the command works on the block under the cursor: `ctx.block` has its text, its task status and the `ref` that lets the code change it, and the palette offers the command only while you are in a note.

## Asking and changing
`brulion.ask("…")` asks you for a line of text, `brulion.choose("…", { "A", "B" })` shows a list to pick from, `brulion.form` asks for several things at once — numbers with − and +, lines of text. To change notes, the page needs the permission `write`:

````markdown
---
tags: [extension]
permissions: [write]
---
```luau
brulion.command("note", function(ctx)
    local text = brulion.ask("What to note?")
    if text == "" then
        return nil
    end
    brulion.appendToJournal(brulion.today(), "- " .. os.date("%H:%M") .. " " .. text)
    return "Noted in today's journal"
end, { label = "Note with the time" })
```
````

`brulion.appendToJournal` adds to a day's note and `brulion.appendToPage` to any page, `brulion.write` makes or replaces a page, `brulion.replaceBlock` changes one line, `brulion.insertBlock`, `brulion.removeBlock`, `brulion.setTask` and `brulion.setProperty` add a block, remove one, tick it off or give it a property — and all of them refuse when the line has changed since the code read it, so a sync that arrives in the middle is never overwritten.

## When something goes wrong
An error names the **line of the page**: the page's corner shows "Error on line 14: …" with a button to that line, and so do **Settings → Extensions** and the **Luau console**. While you are still typing, the version before the error keeps running — half-written code never takes a working extension away. `print(…)` writes to the Luau console: the quickest way to see what your code has in hand. On a computer and on Android, Brulion also reads the code's **types** every time you save: a function that is not there (`brulion.raed`), a name you never defined, a call with too many arguments show as a warning with its line in the page's corner ("runs · 1 type warning, line 14: …") — before that line ever runs. A warning never stops the code. `--!strict` as the code's first line checks your own type annotations too. The messages you may meet are explained in [[Extension API#Errors]].

## Code from other devices
Pages arrive from everywhere: a sync, an import, a shared folder. So a page's code runs on a device only after you **approve** it there: the page's corner says "new or changed elsewhere — read it, then run it" with **Read and run**, and so does **Settings → Extensions**. That button shows the code first: what changed since you approved it on this device — the lines added in green, the removed ones in red —, or all of it when it is new here, what it may do and what it asks for that it did not before. **Run this version** approves exactly what you read: if a sync changes the code while you read it, nothing is approved, and the window says so and shows the new version when you ask. The approval covers the whole page (including prose around the code), so editing the page directly in the note editor — as well as changes arriving from sync, import, or another program — asks for approval again before the new version runs; saving through the extension source editor records approval on this device.

What an extension may do beyond reading is written on its page:

```markdown
---
tags: [extension]
permissions: [write]
---
```

`write` (`zapis`) lets it change notes, `ai` lets it ask an AI model (see [[AI]]), `app` (`aplikacja`) lets it change Brulion itself — its settings, colours, toolbar and menus (see [[Extension API]], "The app"). Approving a page approves its permissions; asking for more later needs a new approval.

## The Luau console
**Luau console** in the palette runs one line of Luau at a time with the notebook's API: `brulion.today()`, `#brulion.pages({})` (how many pages), `brulion.blocks({ tag = "project" })`. A value shows below; variables stay for the next line; ↑ and ↓ bring back what you typed. Whatever extensions `print()` shows up there too, with their errors. **Run Luau block** (the palette, the cursor in a `luau` block of any page) runs that block and shows the result as a message.

That works in this documentation too: put the cursor in the code of "Count the words of this page" above and choose **Run Luau block** — the command is in the palette until the extensions are loaded again. The examples of [[Extension API]] and [[Extension recipes]] can be tried the same way.

## Views and reactions
A view is a function that returns what to show, made of Brulion's own pieces (`brulion.ui.heading`, `text`, `link`, `button`, `check`, `stepper`, `menu`, `card`, `month`, `table`, `chart`); with a `label` it is in the palette:

```luau
brulion.view("projects", function(params)
    local links = {}
    for _, name in brulion.pages({ tag = "project" }) do
        table.insert(links, brulion.ui.link(name))
    end
    return brulion.ui.column({ brulion.ui.heading("Projects"), brulion.ui.column(links) })
end, nil, { label = "Projects" })
```

A reaction runs when something happens: `brulion.on("save", function(e) … end)` after this device saved a page (`e.page`), `brulion.on("change", function(e) … end)` after notes changed anywhere — also by another extension (`e.pages`) —, `"task"` when a task is ticked off, `"journal"` when a day's note is made, `"open"`, `"day"` and `"timer"` (all in [[Extension API#Reactions]]). One that keeps failing is switched off until the extension loads again.

## Settings, shortcuts and timers
An extension can have **settings** of its own (`brulion.settings`): **Settings → Extensions** shows **Settings** for it, kept on this device. Each of its commands is in **Settings → Keyboard shortcuts**, where you can give it a key. And `brulion.timer` starts a timer of its own, which counts down under the top bar in every view and says what the extension wants when it ends. The details are in [[Extension API]].

## In another notebook
An extension is a page of its notebook. To use it in another one, **Settings → Extensions** has a copy button on its row: choose the notebook, and the page goes there — with the pages of shared code it uses (`brulion.require`) —, approved there on this device. A page there with other text is replaced only after you agree.

## In your notes: macros, views and panels
- A **macro** shows what an extension computes right in the text of any note, always current: `{{ext:silownia/rekord Squat}}` shows your best squat, `{{ext:nawyki/seria Reading}}` a habit's streak. Type `{{` to pick one. A macro of an extension that has not run on this device shows a lock; a click asks to run it.
- A **view inside a page**: a `view` code block whose first line names a view — `nawyki/month`, `silownia/today` — draws it in the page, working as it does on its own. The slash menu's **View: …** writes one.
- A **panel**: a view can be a section of the side panel beside pages or days of the journal — the [[Habits]] show the day's checks there.
- A **template variable** fills a template when it is used: `{{silownia/plan Legs}}` writes a plan's workout.
[[Extension API]] shows how to write them.

## Written by AI
Ask the [[AI|AI assistant]] for one — in a new conversation of the AI chat (✨ → **New conversation**), "a command that counts the words of today's note". It reads how extensions are written, tries its code on your notes without changing anything, and with your yes writes the page into **Extensions/**. An agent such as Claude Code does the same through [[Command line and AI agents|the command line]]: it reads the API (`brulion-cli extension docs`), tries its code (`extension eval`, `extension run` — what the code would write comes back as a diff) and writes the page (`extension write`). Either way the code waits for you like code from another device: read the page, and press **Read and run** when you agree with what it does. Every later change by the AI waits again.

## The code of the gym, the habits, the flashcards and the assistant
The [[Gym]], the [[Habits]], the [[Flashcards]] and the [[AI|AI assistant]] are extensions too. **Settings → Extensions → The gym's code** (or **The habits' code**, **The flashcards' code**, or under AI **The assistant's code**) **→ Edit the code** writes the source into a page of your notebook (`Extensions/Gym`, `Extensions/Habits`, `Extensions/Flashcards`, `Extensions/AI assistant`), one section per heading, and from then on it runs **from that page**: change it, save, and the change works. **Restore** puts the page in the trash and the built-in code runs again.

## WebAssembly (WASM) plugins
Alongside quick Luau scripts in notes, Brulion runs binary **WebAssembly (WASM)** plugins inside a pure-Rust `wasmi` sandbox (across desktop, Android, `brulion-cli`, and the browser WASM edition) using the same `brulion` API and `brulion.ui` view tree. All four built-in modules (**Gym**, **Habits**, **Flashcards**, **AI assistant**) ship as compiled WASM plugins.

A custom WASM plugin lives in your notebook **as a Markdown note inside the special folder** `Plugins/` (or `Wtyczki/` / `Erweiterungen/`), carrying frontmatter (`tags: [plugin, wasm]`, `permissions: [write]`, `sha256`), optional documentation, and either an embedded base64 ```` ```wasm+gzip ```` / ```` ```wasm ```` block or a companion `wasm: file.wasm` link in the same folder.

To compile and pack a WASM plugin (in Rust with `plugins/brulion-plugin-sdk`, or TinyGo, Zig, C, or AssemblyScript):

```bash
# 1. Build for wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown

# 2. Pack the .wasm binary into a Markdown note in Plugins/
brulion-cli --vault ~/Notes wasm pack target/wasm32-unknown-unknown/release/my_plugin.wasm \
  --title "My Plugin" --permissions write

# 3. Validate and test in a dry-run sandbox
brulion-cli --vault ~/Notes wasm check "Plugins/My Plugin.md"
brulion-cli --vault ~/Notes wasm run "Plugins/My Plugin.md" hello
```

Full ABI v1 documentation and multi-language examples live in `docs/WASM-PLUGINS.md`.

## Learn more
- [[Extension API]] — every function of `brulion`, what a block looks like, the limits and the error messages.
- [[Extension recipes]] — commands, views and reactions to copy.
- [[AI]] — `brulion.ai`: asking a model from your own code.
- For those who build Brulion: `docs/EXTENSIONS.md`, `docs/WASM-PLUGINS.md` and `docs/SYNTAX.md` §13 in the source code.
