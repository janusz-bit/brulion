local ui = {}
-- A list written with conditions in it — { a, show and b or nil, c } — as what is there, in order.
-- (A table with a nil in the middle is no sequence: it would reach the app as a record with the
-- keys "1" and "3", and nothing of it would be drawn.)
local function present(list)
    if type(list) ~= "table" then
        return list
    end
    local last = table.maxn(list)
    local out = nil
    for i = 1, last do
        local item = list[i]
        if item == nil then
            out = out or table.move(list, 1, i - 1, 1, {})
        elseif out then
            table.insert(out, item)
        end
    end
    return out or list
end
function ui.column(children) return { type = "column", children = present(children) } end
function ui.row(children) return { type = "row", children = present(children) } end
function ui.heading(text) return { type = "heading", text = text } end
-- brulion.ui.text(text, true) or brulion.ui.text(text, { muted = true, icon = "flame", tone = "success" })
function ui.text(text, options)
    if type(options) == "table" then
        return { type = "text", text = text, muted = options.muted == true, icon = options.icon, tone = options.tone }
    end
    return { type = "text", text = text, muted = options == true }
end
function ui.link(page, label, line) return { type = "link", page = page, label = label, line = line } end
function ui.card(children) return { type = "card", children = present(children) } end
function ui.menu(items, label) return { type = "menu", items = present(items), label = label } end
function ui.month(spec)
    return { type = "month", month = spec.month, days = spec.days, label = spec.label }
end
-- options: { key = "space" | "enter" | "1" … | "ctrl+z" (a keyboard shortcut of the view),
-- primary = true, tone = "danger" | "success" | "accent" | "warning", hint = "4 d" (a second line) }
function ui.button(label, action, args, options)
    local node = { type = "button", label = label, action = action, args = args }
    if type(options) == "table" then
        node.key = options.key
        node.primary = options.primary == true
        node.tone = options.tone
        node.hint = options.hint
        node.icon = options.icon
    end
    return node
end
-- Markdown as a note shows it (rendered by the app, links that open their pages); options:
-- { size = "large" | "small", align = "center", muted = true }
function ui.markdown(text, options)
    local node = { type = "markdown", text = text }
    if type(options) == "table" then
        node.size = options.size
        node.align = options.align
        node.muted = options.muted == true
    end
    return node
end
-- Numbers side by side: { { label = "Due", value = 12, tone = "accent" }, … }
function ui.stats(items) return { type = "stats", items = present(items) } end
function ui.divider() return { type = "divider" } end
-- checked: true, false or "skipped" (a cancelled task's look); options: { menu = items, label = … }
function ui.check(checked, action, args, options)
    local state = if checked == "skipped" then "skipped" elseif checked == true then "done" else "open"
    local node = { type = "check", checked = checked == true, state = state, action = action, args = args }
    if type(options) == "table" then
        node.menu = present(options.menu)
        node.label = options.label
    end
    return node
end
function ui.stepper(spec)
    return { type = "stepper", value = spec.value, step = spec.step, unit = spec.unit, action = spec.action, args = spec.args }
end
function ui.chart(spec)
    return { type = "chart", kind = spec.kind, title = spec.title, labels = spec.labels, series = spec.series }
end
function ui.table(columns, rows)
    -- A cell that is nil (a value that is not there) shows empty, and its row keeps its columns.
    if type(rows) == "table" then
        local filled = {}
        for _, row in present(rows) do
            if type(row) == "table" then
                local cells = {}
                for i = 1, table.maxn(row) do
                    local cell = row[i]
                    cells[i] = if cell == nil then "" else cell
                end
                row = cells
            end
            table.insert(filled, row)
        end
        rows = filled
    end
    return { type = "table", columns = columns, rows = rows }
end
function ui.empty(title, text, icon) return { type = "empty", title = title, text = text, icon = icon } end
-- options as brulion.ui.button's: { primary = true, icon = "play", key = "enter", tone = … } — a button
-- rather than a link
function ui.open(label, view, params, options)
    local node = { type = "open", label = label, view = view, params = params }
    if type(options) == "table" then
        node.key = options.key
        node.primary = options.primary == true
        node.tone = options.tone
        node.icon = options.icon
        node.button = true
    end
    return node
end
function ui.run(label, command, options)
    local node = { type = "run", label = label, command = command }
    if type(options) == "table" then
        node.icon = options.icon
    end
    return node
end
-- The controls that take what is typed or chosen (docs/EXTENSIONS.md "Views"): each calls its action
-- with its args and the new `value`.
local function spec(value, name)
    if type(value) ~= "table" then
        error(name .. ": argument 1 must be a table", 3)
    end
    return value
end
-- A text field: Enter (Ctrl+Enter when multiline) or its button gives the text to the action.
function ui.input(s)
    s = spec(s, "brulion.ui.input")
    return { type = "input", value = s.value, placeholder = s.placeholder, label = s.label, action = s.action,
             args = s.args, multiline = s.multiline == true, submit = s.submit, keep = s.keep == true }
end
-- A list to choose from: options are texts or { label = …, value = … }.
function ui.select(s)
    s = spec(s, "brulion.ui.select")
    return { type = "select", options = present(s.options), value = s.value, label = s.label, action = s.action,
             args = s.args }
end
function ui.slider(s)
    s = spec(s, "brulion.ui.slider")
    return { type = "slider", value = s.value, min = s.min, max = s.max, step = s.step, unit = s.unit,
             label = s.label, action = s.action, args = s.args }
end
-- A day ("YYYY-MM-DD"; "" or nil: none), picked from a calendar.
function ui.date(s)
    s = spec(s, "brulion.ui.date")
    return { type = "date", value = s.value, label = s.label, action = s.action, args = s.args }
end
-- A switch; its action gets value = true or false.
function ui.toggle(on, action, args, options)
    local node = { type = "toggle", on = on == true, action = action, args = args }
    if type(options) == "table" then
        node.label = options.label
    end
    return node
end
-- A grid of tinted cells, a row per thing and a column per period (the gym's volume per muscle
-- and week): { columns = { "3.11", … }, rows = { { label, values = { n | nil, … }, texts?, note? } },
-- scale = "row" (every row against its own largest value, the default) | "all", label? }
function ui.heatmap(s)
    s = spec(s, "brulion.ui.heatmap")
    return { type = "heatmap", columns = s.columns, rows = present(s.rows), scale = s.scale, label = s.label }
end
-- Pictures side by side: each the path of a picture of the notebook ("assets/kot.jpg") or the
-- address of one on the internet, or { src = …, alt = …, caption = … }; options { label = … }. The
-- app shows those of the internet as notes show them: from the device's cache, fetched when the
-- user allows it (docs/EXTENSIONS.md "Views").
function ui.pictures(items, options)
    local node = { type = "pictures", items = present(items) }
    if type(options) == "table" then
        node.label = options.label
    end
    return node
end
-- A bar filled to value / max (max 1 by default), its label above it, a tone: written
-- brulion.ui.progress(3, 10, "3 of 10") or brulion.ui.progress({ value = 3, max = 10, label = …, tone = … }).
function ui.progress(value, max, label)
    if type(value) == "table" then
        local s = value
        return { type = "progress", value = s.value, max = s.max, label = s.label, tone = s.tone }
    end
    return { type = "progress", value = value, max = max, label = label }
end
-- A page's own parts (docs/EXTENSIONS.md "Views drawn by Atrament", "Pages of their own"): its
-- header — the title, a muted line under it, a button (brulion.ui.button, run or open) at its end —, the
-- extension's views as tabs ({ { label, view, params?, icon?, selected? } }, the `selected` one raised), and
-- the extension's running timer (brulion.timer) with a button that stops it.
function ui.header(title, options)
    local node = { type = "header", title = title }
    if type(options) == "table" then
        node.text = options.text
        node.button = options.button
    end
    return node
end
function ui.tabs(items, options)
    local node = { type = "tabs", items = present(items) }
    if type(options) == "table" then
        node.selected = options.selected
        node.label = options.label
    end
    return node
end
-- A period's pager: its title between ‹ and ›, each the view drawn again with its params, and a
-- button back to the present: { previous = { label, params }, next = { label, params }, reset = { label, params } }.
function ui.pager(title, options)
    local node = { type = "pager", title = title }
    if type(options) == "table" then
        node.previous = options.previous
        node.next = options.next
        node.reset = options.reset
    end
    return node
end
function ui.timer(options)
    local node = { type = "timer" }
    if type(options) == "table" then
        node.stop = options.stop
    end
    return node
end
return table.freeze(ui)
