---
tags: [extension]
description: Meine erste Erweiterung — ein Befehl, eine Ansicht und ein Hook.
---
Diese Seite ist eine **Erweiterung**: Der Code in ihren `luau`-Blöcken läuft in Brulion. Ändere ihn
und speichere — Brulion lädt ihn sofort neu; ein Fehler nennt die Zeile dieser Seite. Alles, was der
Code aufrufen kann, steht auf der Seite „Erweiterungs-API“ der Brulion-Dokumentation (in der
Palette: „Brulion-Dokumentation“), fertige Stücke zum Kopieren unter „Rezepte für Erweiterungen“.

Ein Befehl in der Palette (Ctrl+K): „Hallo“.

```luau
brulion.command("hallo", function(ctx)
    return "Hallo! Heute ist " .. brulion.today()
end, { label = "Hallo" })
```

Eine Ansicht: die Seiten mit dem Tag #projekt (in der Palette: „Projekte“).

```luau
brulion.view("projekte", function(params)
    local links = {}
    for _, name in brulion.pages({ tag = "projekt" }) do
        table.insert(links, brulion.ui.link(name))
    end
    if #links == 0 then
        return brulion.ui.empty("Keine Projekte", "Gib einer Seite den Tag #projekt.")
    end
    return brulion.ui.column({ brulion.ui.heading("Projekte"), brulion.ui.column(links) })
end, nil, { label = "Projekte" })
```

Ein Hook: jede hier gespeicherte Seite, in der Luau-Konsole (in der Palette: „Luau-Konsole“).

```luau
brulion.on("save", function(event)
    print("Gespeichert: " .. event.page)
end)
```
