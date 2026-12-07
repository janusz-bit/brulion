---
tags: [rozszerzenie]
opis: Moje pierwsze rozszerzenie — polecenie, widok i reakcja na zapis.
---
Ta strona to **rozszerzenie**: kod w jej blokach `luau` działa w Brulionie. Zmień go i zapisz —
Brulion od razu wczyta go od nowa; błąd wskaże wiersz tej strony. Wszystko, co kod może wywołać,
opisuje strona „API rozszerzeń” w dokumentacji Brulionu (w palecie: „Dokumentacja Brulionu”),
a gotowe kawałki do skopiowania — „Przepisy na rozszerzenia”.

Polecenie w palecie (Ctrl+K): „Powitanie”.

```luau
brulion.command("powitanie", function(ctx)
    return "Dzień dobry! Dziś jest " .. brulion.today()
end, { label = "Powitanie" })
```

Widok: strony z tagiem #projekt (w palecie: „Projekty”).

```luau
brulion.view("projekty", function(params)
    local linki = {}
    for _, nazwa in brulion.pages({ tag = "projekt" }) do
        table.insert(linki, brulion.ui.link(nazwa))
    end
    if #linki == 0 then
        return brulion.ui.empty("Brak projektów", "Dodaj do strony tag #projekt.")
    end
    return brulion.ui.column({ brulion.ui.heading("Projekty"), brulion.ui.column(linki) })
end, nil, { label = "Projekty" })
```

Reakcja na zapis: każda zapisana tu strona w konsoli Luau (w palecie: „Konsola Luau”).

```luau
brulion.on("save", function(zdarzenie)
    print("Zapisano: " .. zdarzenie.page)
end)
```
