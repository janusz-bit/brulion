---
tags: [rozszerzenie]
uprawnienia: [zapis]
opis: Wydatki z notatek dziennika — sumy miesiąca według kategorii, wykres półrocza, dopisywanie.
waluta: zł
---
# Wydatki

Wydatek to wiersz dziennika z tagiem `#wydatek` (albo `#expense`): kwota, waluta, kategoria i — po
dwukropku — opis.

```markdown
- 12,50 zł jedzenie: obiad w barze #wydatek
- 1 250 zł mieszkanie: czynsz #wydatek
```

Widok „Wydatki” sumuje miesiąc według kategorii i pokazuje ostatnie pół roku; „Wydatki: dodaj”
dopisuje wydatek do dzisiejszej notatki. Rozszerzenie mówi po polsku i po angielsku: napisy bierze z
języka interfejsu (`brulion.uiLang`), a słowa wpisywane do notatek z języka notatnika (`brulion.lang`).

## Ustawienia i słowa

Właściwość `waluta` tej strony (albo `currency`) to waluta nowych wpisów w całym notatniku:
rozszerzenie czyta ją z własnej strony, więc zmienia się ją bez dotykania kodu. Na tym urządzeniu
można ją zmienić też w ustawieniach rozszerzenia (Ustawienia → Rozszerzenia → Wydatki → Ustawienia,
`brulion.settings`): ustawienie urządzenia wygrywa z właściwością strony. Nazwy miesięcy daje
`brulion.monthName`, miesiące przesuwa `brulion.addMonths`.

```luau
local polish = brulion.uiLang() == "pl"
local function t(pl: string, en: string): string
    return polish and pl or en
end

local TAGS = { "wydatek", "expense" } -- both are read
local WRITTEN_TAG = brulion.lang() == "pl" and "wydatek" or "expense"
local OTHER = t("inne", "other")
local w = brulion.require("Wspólne funkcje")
local trim = w.trim

-- The notebook's currency: this page's property, for every device of the notebook.
local function pageCurrency(): string
    for _, name in { "Wydatki", "Expenses" } do
        local page = brulion.page(name)
        local value = page and (page.props.waluta or page.props.currency)
        if value and value ~= "" then
            return trim(value)
        end
    end
    return brulion.lang() == "pl" and "zł" or "USD"
end

-- This device's choice, the page's property until one is made (Settings → Extensions → Wydatki).
brulion.settings({
    { key = "waluta", label = t("Waluta nowych wpisów", "The currency of new entries"), value = "",
      placeholder = pageCurrency(), description = t("Pusta: ta z właściwości strony (waluta::).",
                                                     "Empty: the one of the page's property (currency::).") },
})

local function currency(): string
    local chosen = trim(brulion.setting("waluta") or "")
    return if chosen ~= "" then chosen else pageCurrency()
end
```

## Czytanie wpisów

Wzorce Luau cofają się, a notatki przychodzą skądkolwiek: wiersz dłuższy niż 300 bajtów nie jest
wydatkiem, a wzorce zaczynają się od `^`.

```luau
-- "12,50 zł jedzenie: obiad" → 12.5, "zł", "jedzenie", "obiad"; nil when the line has no amount.
local function parse(text: string)
    if #text > 300 then
        return nil
    end
    text = text:gsub("#[^%s#]+", "")
    local digits, rest = text:match("^%s*(%d[%d ]*[.,]?%d*)%s*(.*)$")
    if not digits then
        return nil
    end
    local amount = tonumber((digits:gsub(" ", ""):gsub(",", ".")))
    local unit, tail = rest:match("^(%S+)%s*(.*)$")
    if not amount or amount > 1e12 or not unit then -- (hundreds of digits read as infinity)
        return nil
    end
    local category, note = tail:match("^([^:]*):%s*(.*)$")
    if not category then
        category, note = tail, ""
    end
    category = trim(category)
    return { amount = amount, unit = unit, category = category ~= "" and category or OTHER, note = trim(note) }
end

-- "2026-11" and 1 → "2026-12"; month 13 rolls into the next year.
local function shiftMonth(month: string, n: number): string
    return brulion.addMonths(month .. "-01", n):sub(1, 7)
end

local function lastDay(month: string): string
    return brulion.addDays(brulion.addMonths(month .. "-01", 1), -1)
end

local function monthName(month: string): string
    local y, m = month:match("^(%d+)-(%d+)$")
    return `{brulion.monthName(tonumber(m))} {y}`
end

-- The expenses of the daily notes from `from` to `to`, oldest first.
local function expenses(from: string, to: string)
    local list, seen = {}, {}
    for _, tag in TAGS do
        for _, block in brulion.blocks({ tag = tag, from = from, to = to }) do
            local expense = not seen[block.ref] and parse(block.text)
            if expense then
                seen[block.ref] = true
                expense.date = block.date
                expense.page = block.page
                table.insert(list, expense)
            end
        end
    end
    table.sort(list, function(x, y)
        return x.date < y.date
    end)
    return list
end

local function money(amount: number, unit: string): string
    return `{brulion.formatNumber(amount, 2)} {unit}`
end
```

## Widok miesiąca

Miesiąc przychodzi w `params` — strzałki to `brulion.ui.open` z innym miesiącem; z palety jest nim bieżący.

```luau
-- "2026-11" when the text is a month of a year Brulion's dates know, else nil.
local function validMonth(text): string?
    if type(text) ~= "string" then
        return nil
    end
    local y, m = text:match("^(%d%d%d%d)%-(%d%d)$")
    if y and tonumber(y) >= 1971 and tonumber(m) >= 1 and tonumber(m) <= 12 then
        return text
    end
    return nil
end

brulion.view("miesiac", function(params)
    local month = validMonth(params.month) or brulion.today():sub(1, 7)
    local first = shiftMonth(month, -5)
    local list = expenses(first .. "-01", lastDay(month))

    local unit = currency()
    local byMonth, byCategory, names = {}, {}, {}
    local total, count = 0, 0
    for _, expense in list do
        local key = expense.date:sub(1, 7)
        byMonth[key] = (byMonth[key] or 0) + expense.amount
        if key == month then
            local folded = brulion.fold(expense.category)
            local sum = byCategory[folded]
            if not sum then
                sum = { name = expense.category, amount = 0, n = 0 }
                byCategory[folded] = sum
                table.insert(names, folded)
            end
            sum.amount += expense.amount
            sum.n += 1
            total += expense.amount
            count += 1
            unit = expense.unit
        end
    end

    local previous, following = shiftMonth(month, -1), shiftMonth(month, 1)
    local nodes = {
        brulion.ui.heading(t("Wydatki: ", "Expenses: ") .. monthName(month)),
        brulion.ui.row({
            brulion.ui.open("← " .. monthName(previous), "", { month = previous }),
            brulion.ui.open(monthName(following) .. " →", "", { month = following }),
        }),
    }
    if count == 0 then
        table.insert(nodes, brulion.ui.empty(
            t("Brak wydatków", "No expenses"),
            t("W tym miesiącu nie ma wiersza z tagiem #wydatek.", "No line of this month is tagged #expense.")
        ))
    else
        table.sort(names, function(x, y)
            return byCategory[x].amount > byCategory[y].amount
        end)
        local rows = {}
        for _, folded in names do
            local sum = byCategory[folded]
            local share = brulion.formatNumber(100 * sum.amount / total, 0)
            table.insert(rows, { `{share}%`, sum.name, money(sum.amount, unit), tostring(sum.n) })
        end
        table.insert(nodes, brulion.ui.text(t("Razem: ", "Total: ") .. money(total, unit)))
        table.insert(nodes, brulion.ui.table(
            { t("Udział", "Share"), t("Kategoria", "Category"), t("Kwota", "Amount"), t("Wpisy", "Entries") },
            rows
        ))
    end

    local labels, totals = {}, {}
    for i = 0, 5 do
        local key = shiftMonth(first, i)
        table.insert(labels, key)
        table.insert(totals, byMonth[key] or 0)
    end
    table.insert(nodes, brulion.ui.chart({
        kind = "bar",
        title = t("Ostatnie pół roku", "The last six months"),
        labels = labels,
        series = { { name = t("Wydatki", "Expenses"), values = totals } },
    }))
    table.insert(nodes, brulion.ui.run(t("Dodaj wydatek", "Add an expense"), "dodaj"))
    return brulion.ui.column(nodes)
end, nil, { label = t("Wydatki", "Expenses"), icon = "calculator" })
```

## Dopisywanie

Kategorie do wyboru to te z ostatnich trzech miesięcy, najczęstsze najpierw.

```luau
local function categories(): { string }
    local today = brulion.today()
    local counts, names, order = {}, {}, {}
    for _, expense in expenses(shiftMonth(today:sub(1, 7), -2) .. "-01", today) do
        local folded = brulion.fold(expense.category)
        if not counts[folded] then
            counts[folded] = 0
            names[folded] = expense.category
            table.insert(order, folded)
        end
        counts[folded] += 1
    end
    table.sort(order, function(x, y)
        if counts[x] ~= counts[y] then
            return counts[x] > counts[y]
        end
        return x < y
    end)
    local out = {}
    for i = 1, math.min(#order, 6) do
        table.insert(out, names[order[i]])
    end
    return out
end

brulion.command("dodaj", function(ctx)
    local unit = currency()
    local form = brulion.form(t("Nowy wydatek", "A new expense"), {
        { key = "amount", label = t("Kwota", "Amount"), value = 0, step = 1, unit = unit },
    })
    if form == nil then
        return nil
    end
    if form.amount <= 0 then
        return t("Kwota musi być większa od zera.", "The amount must be more than zero.")
    end
    local another = t("Inna…", "Another…")
    local options = categories()
    table.insert(options, another)
    local category = brulion.choose(t("Kategoria", "Category"), options)
    if category == nil then
        return nil
    end
    if category == another then
        category = trim(brulion.ask(t("Nazwa kategorii", "The category's name")):gsub(":", " "):gsub("%s+", " "))
        if category == "" then
            return nil
        end
    end
    local note = trim(brulion.ask(t("Opis (Anuluj: bez opisu)", "A note (Cancel: none)")))
    local line = `- {money(form.amount, unit)} {category}`
    if note ~= "" then
        line ..= `: {note}`
    end
    brulion.appendToJournal(brulion.today(), `{line} #{WRITTEN_TAG}`)
    return t("Dopisano: ", "Added: ") .. `{money(form.amount, unit)}, {category}`
end, { label = t("Wydatki: dodaj", "Expenses: add") })
```
