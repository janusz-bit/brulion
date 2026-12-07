---
tags: [extension]
description: My first extension — a command, a view and a hook.
---
This page is an **extension**: the code in its `luau` blocks runs in Brulion. Change it and save —
Brulion loads it again at once; an error names the line of this page. Everything the code can call
is on the page "Extension API" of Brulion's documentation (the palette: "Brulion Documentation"),
ready pieces to copy on "Extension recipes".

A command in the palette (Ctrl+K): "Hello".

```luau
brulion.command("hello", function(ctx)
    return "Hello! Today is " .. brulion.today()
end, { label = "Hello" })
```

A view: the pages tagged #project (the palette: "Projects").

```luau
brulion.view("projects", function(params)
    local links = {}
    for _, name in brulion.pages({ tag = "project" }) do
        table.insert(links, brulion.ui.link(name))
    end
    if #links == 0 then
        return brulion.ui.empty("No projects", "Tag a page #project.")
    end
    return brulion.ui.column({ brulion.ui.heading("Projects"), brulion.ui.column(links) })
end, nil, { label = "Projects" })
```

A hook: every page saved here, in the Luau console (the palette: "Luau console").

```luau
brulion.on("save", function(event)
    print("Saved: " .. event.page)
end)
```
