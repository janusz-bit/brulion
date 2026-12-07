---
tags: [rozszerzenie]
uprawnienia: [zapis]
opis: Utrzymuje stronę „Projekty” — strony z tagiem #projekt według statusu, z liczbą otwartych zadań.
---
# Indeks projektów

Rozszerzenie utrzymuje stronę [[Projekty]]: listę stron z tagiem `#projekt`, pogrupowaną według
właściwości `status`, z liczbą otwartych zadań i najbliższym terminem. Strona powstaje od nowa po
każdej zmianie notatek (`brulion.on("change")`), także tej, którą zapisało inne rozszerzenie — ale jest
zapisywana tylko wtedy, gdy jej treść naprawdę się zmieniła, więc synchronizacja nie ma czego
wysyłać bez potrzeby. Dwa projekty o tej samej nazwie w różnych folderach to dwa wiersze, każdy z
linkiem przez swoją ścieżkę (`brulion.pages({ paths = true })`); funkcje pomocnicze daje strona [[Wspólne
funkcje]]. Polecenie „Odśwież indeks projektów” robi to samo na żądanie.

## Treść strony

```luau
local INDEX = "Projekty"
local TAG = "projekt"
local STATUSES = { "aktywny", "wstrzymany", "zakończony" } -- in this order on the page; others follow
local NO_STATUS = "bez statusu"

local w = brulion.require("Wspólne funkcje")
local quoted, capitalized = w.quoted, w.capitalized

-- One project's line: its link, its open tasks and the nearest due date.
local function line(name: string): string
    local page = quoted(name)
    local open = brulion.query(`type:tasks status:open page:{page}`, 1).total
    if open == 0 then
        return `- [[{name}]] — bez otwartych zadań`
    end
    local nearest = brulion.query(`type:tasks status:open page:{page} due:any sort:due`, 1).items[1]
    if nearest and nearest.due then
        return `- [[{name}]] — otwarte zadania: {open}, najbliższy termin: {nearest.due}`
    end
    return `- [[{name}]] — otwarte zadania: {open}`
end

-- The whole page, and how many projects it lists.
local function content(): (string, number)
    -- A group per status. brulion.fold makes "Zakończony" and "zakonczony" one status — it is the key,
    -- never what the page shows: that is the spelling of STATUSES, or the first one met.
    local groups, order, titles = {}, {}, {}
    for _, status in STATUSES do
        local key = brulion.fold(status)
        groups[key] = { title = status, lines = {} }
        table.insert(order, key)
    end
    local unsorted = { title = NO_STATUS, lines = {} }
    local count = 0
    -- By path: two projects of one name in different folders are two lines, each linked and
    -- queried by its path (a name alone would find one of them, and a query both).
    local paths = brulion.pages({ tag = TAG, paths = true })
    local named = {}
    for _, path in paths do
        local title = brulion.page(path).name
        named[title] = (named[title] or 0) + 1
    end
    for _, path in paths do
        local page = brulion.page(path)
        local name = if named[page.name] > 1 then path else page.name
        if name ~= INDEX then
            local status = (page and page.props.status or ""):match("^%s*(.-)%s*$")
            local key = brulion.fold(status)
            local group = if key == "" then unsorted else groups[key]
            if not group then
                group = { title = status, lines = {} }
                groups[key] = group
                table.insert(titles, status)
            end
            table.insert(group.lines, line(name))
            count += 1
        end
    end
    -- The known statuses first, then the others in alphabetical order, the pages without one last.
    for _, title in brulion.sorted(titles) do
        table.insert(order, brulion.fold(title))
    end

    local lines = {
        "---",
        "tags: [spis]",
        "---",
        "Tę stronę pisze rozszerzenie [[Indeks projektów]]: zmiany wpisane tutaj zostaną zastąpione.",
    }
    local function add(group)
        if #group.lines == 0 then
            return
        end
        table.insert(lines, "")
        table.insert(lines, `## {capitalized(group.title)}`)
        table.insert(lines, "")
        for _, projectLine in group.lines do
            table.insert(lines, projectLine)
        end
    end
    for _, key in order do
        add(groups[key])
    end
    add(unsorted)
    if count == 0 then
        table.insert(lines, "")
        table.insert(lines, "Żadna strona nie ma jeszcze tagu #projekt.")
    end
    return table.concat(lines, "\n") .. "\n", count
end

-- Writes the page when it differs; true when it was written.
local function rebuild(): (boolean, number)
    local text, count = content()
    if brulion.read(INDEX) == text then
        return false, count
    end
    brulion.write(INDEX, text)
    return true, count
end
```

## Reakcje i polecenie

To, co rozszerzenie zapisze samo, nie wraca do niego jako „change”, więc przepisanie strony nie
wywołuje kolejnego. To, co zapisze inne rozszerzenie — zadanie odhaczone w widoku [[Przegląd
zadań]] —, wraca jak każda zmiana (`e.by` mówi, które to było), więc strona nadąża i za nim. Reakcja na „save” tylko odnotowuje w konsoli zapis strony projektu.

```luau
brulion.on("change", function(e)
    local written, count = rebuild()
    if written then
        return `Indeks projektów przepisany ({count})`
    end
    return nil
end)

brulion.on("save", function(e)
    local page = brulion.page(e.page)
    if page and table.find(page.tags, TAG) then
        print(`Zapisano projekt: {e.page} ({e.path})`)
    end
end)

brulion.command("odswiez", function(ctx)
    local written, count = rebuild()
    if written then
        return `Strona „{INDEX}” przepisana, projektów: {count}`
    end
    return `Strona „{INDEX}” jest aktualna, projektów: {count}`
end, { label = "Odśwież indeks projektów" })
```
