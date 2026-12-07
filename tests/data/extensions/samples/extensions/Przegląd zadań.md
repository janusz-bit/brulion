---
tags: [rozszerzenie]
uprawnienia: [zapis]
opis: Zaległe i najbliższe zadania w jednym widoku — odhaczanie i przesuwanie terminów.
---
# Przegląd zadań

Widok „Przegląd zadań” pokazuje otwarte zadania z terminem (`📅`): zaległe, dzisiejsze i te z
najbliższych dni. Zadanie można w nim odhaczyć albo przesunąć na jutro lub o tydzień. Polecenia:
„Przesuń zaległe zadania na dziś” i „Ustaw termin zadania” (z kursorem w zadaniu).

## Daty

Daty to tekst `RRRR-MM-DD`; dni dodaje `brulion.addDays` (kalendarzowe dni: zmiana czasu niczego nie
przesuwa). Tekst zadania bez dat daje strona [[Wspólne funkcje]].

```luau
local DUE = "📅 %d%d%d%d%-%d%d%-%d%d"
local w = brulion.require("Wspólne funkcje")

-- The task's text with the due date `due`: its 📅 replaced, or added at the end.
local function withDue(text: string, due: string): string
    local changed, n = text:gsub(DUE, "📅 " .. due, 1)
    if n == 0 then
        return `{text} 📅 {due}`
    end
    return changed
end

-- "jutro", "dziś", "3" or "+3" (days from today), or a date.
local function parseDue(answer: string): string?
    local s = brulion.fold(answer)
    if s == "dzis" or s == "dzisiaj" then
        return brulion.today()
    elseif s == "jutro" then
        return brulion.addDays(brulion.today(), 1)
    end
    local days = s:match("^%+?(%d%d?%d?)$")
    if days then
        return brulion.addDays(brulion.today(), tonumber(days))
    end
    if s:match("^%d%d%d%d%-%d%d%-%d%d$") and pcall(brulion.daysBetween, brulion.today(), s) then
        return s
    end
    return nil
end
```

## Widok

Każdy przycisk dostaje w `args` odnośnik (`ref`) i tekst zadania z chwili rysowania: jeżeli wiersz
zmienił się w międzyczasie, zapis jest odrzucany (`stale:`), a nie nadpisuje cudzej zmiany.

```luau
local horizon = 7 -- how many days ahead the view shows; kept until the code is loaded again

local function section(lines, title: string, query: string): number
    local result = brulion.query(query, 200)
    if #result.items == 0 then
        return 0
    end
    table.insert(lines, brulion.ui.heading(`{title} ({result.total})`))
    for _, task in result.items do
        table.insert(lines, brulion.ui.row({
            brulion.ui.check(false, "zrobione", { ref = task.ref, text = task.text }),
            brulion.ui.text(w.withoutDates(task.text)),
            brulion.ui.text(task.due, true),
            brulion.ui.link(task.page),
            brulion.ui.button("jutro", "przesun", { ref = task.ref, text = task.text, days = 1 }),
            brulion.ui.button("+7 dni", "przesun", { ref = task.ref, text = task.text, days = 7 }),
        }))
    end
    return result.total
end

brulion.view("przeglad", function(params)
    local lines = {}
    local shown = section(lines, "Zaległe", "type:tasks status:open due:overdue sort:due")
        + section(lines, "Na dziś", "type:tasks status:open due:today sort:-priority")
        + section(lines, `Najbliższe dni: {horizon}`, `type:tasks status:open due:tomorrow..+{horizon}d sort:due`)
    if shown == 0 then
        table.insert(lines, brulion.ui.empty("Nic pilnego", "Żadne otwarte zadanie nie ma terminu w tych dniach."))
    end
    table.insert(lines, brulion.ui.row({
        brulion.ui.text("Dni naprzód:", true),
        brulion.ui.stepper({ value = horizon, step = 1, unit = "dni", action = "horyzont" }),
    }))
    return brulion.ui.column(lines)
end, {
    zrobione = function(args)
        brulion.replaceBlock(args.ref, args.text, "x")
    end,
    przesun = function(args)
        local due = brulion.addDays(brulion.today(), args.days)
        brulion.replaceBlock(args.ref, withDue(args.text, due))
        return `Nowy termin: {due}`
    end,
    horyzont = function(args)
        horizon = math.clamp(math.floor(args.value), 1, 60)
    end,
}, { label = "Przegląd zadań", icon = "list-todo" })
```

## Polecenia

```luau
brulion.command("na-dzis", function(ctx)
    local overdue = brulion.query("type:tasks status:open due:overdue sort:due", 1000)
    if overdue.total == 0 then
        return "Nie ma zaległych zadań."
    end
    local answer = brulion.choose(`Przesunąć zaległe zadania ({overdue.total}) na dziś?`, { "Przesuń", "Zostaw" })
    if answer ~= "Przesuń" then
        return nil
    end
    local today = brulion.today()
    local moved, skipped = 0, 0
    for _, task in overdue.items do
        -- A date written another way (a Logseq DEADLINE line) or a line that changed: left alone.
        local found = task.text:find(DUE) ~= nil
        if found and pcall(brulion.replaceBlock, task.ref, withDue(task.text, today)) then
            moved += 1
        else
            skipped += 1
        end
    end
    if skipped > 0 then
        return `Przesunięte na dziś: {moved}, pominięte: {skipped}`
    end
    return `Przesunięte na dziś: {moved}`
end, { label = "Przesuń zaległe zadania na dziś" })

brulion.command("termin", function(ctx)
    local block = ctx.block
    if not block or not block.task then
        return "Ustaw kursor w zadaniu."
    end
    local answer = brulion.ask("Termin: RRRR-MM-DD, „jutro” albo liczba dni od dziś")
    if answer == "" then
        return nil
    end
    local due = parseDue(answer)
    if not due then
        return `Nie rozumiem terminu „{answer}”.`
    end
    brulion.replaceBlock(block.ref, withDue(block.text, due))
    return `Termin: {due}`
end, { label = "Ustaw termin zadania", block = true })
```
