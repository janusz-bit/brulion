---
tags: [dokumentacja]
aliases: [API Luau, API skryptów]
brulion: document
---
# API rozszerzeń

Wszystko, co kod [[Rozszerzenia|rozszerzenia]] może zrobić z Twoim notatnikiem, to funkcje jednej tabeli: `brulion`. (Kod napisany, zanim dostała tę nazwę, woła ją `b`: to ta sama tabela i to nadal działa.) Ta strona wymienia je wszystkie; [[Przepisy na rozszerzenia]] pokazują je przy pracy. Żeby którąś wypróbować, otwórz **konsolę Luau** (paleta) i ją wpisz — `brulion.today()`, `#brulion.pages()` — albo ustaw kursor w przykładzie poniżej i wybierz **Uruchom blok Luau**: to, co przykład zwraca, pojawi się jako komunikat, a polecenie albo widok, który definiuje, będzie w palecie do ponownego wczytania rozszerzeń.

## Kilka pojęć
- **Stronę** nazywasz tak jak w linku: tytułem, aliasem albo ścieżką (`Projekty/Dom`). Dzień dziennika nazywa się swoją datą: `2026-11-13`.
- **Data** to tekst taki jak `2026-11-13`; z godziną `2026-11-13 09:00`.
- Czego nie ma, to `nil`: `brulion.read` strony, która nie istnieje. Pomyłka — zły argument, brak uprawnienia, wiersz zmieniony w międzyczasie — to **błąd**: polecenie się zatrzymuje i mówi dlaczego (zobacz Błędy na końcu).
- To, co daje Ci funkcja, jest kopią. Zmiana w niej niczego nie zmienia w notatkach.

## Czytanie
Czytanie nie wymaga uprawnień.

| Funkcja | Co dostajesz |
|---|---|
| `brulion.pages()` | nazwy wszystkich stron, także dni dziennika, alfabetycznie |
| `brulion.pages({ tag = "projekt" })` | tylko strony, które mają ten tag wśród własnych tagów (`tags: [projekt]` we właściwościach strony) |
| `brulion.pages({ prop = "nawyk" })` | tylko strony, które mają tę właściwość wśród własnych (`nawyk: codziennie` we właściwościach strony); `prop = { "habit", "nawyk" }` przyjmuje którąkolwiek, można też dodać `tag` |
| `brulion.pages({ paths = true })` | te same strony jako ich pliki w notatniku (`Projekty/Dom.md`): dwie strony „Dom” w różnych folderach to na liście nazw jedna nazwa, tu dwie ścieżki. Każda funkcja, która przyjmuje stronę, przyjmuje też taką ścieżkę |
| `brulion.page(nazwa)` | `{ name, path, tags, props, date }`: plik strony w notatniku (`Projekty/Dom.md`), jej własne tagi i właściwości oraz jej dzień, gdy to strona dziennika; `nil`, gdy takiej strony nie ma |
| `brulion.read(nazwa)` | cały tekst strony albo `nil` |
| `brulion.blocks({ page = nazwa })` | bloki strony od góry, każdy z blokami pod nim |
| `brulion.blocks({ tag = "pomysł" })` | każdy blok, który sam ma ten tag; z `journal = true`, `from = "2026-11-01"` albo `to = "2026-11-30"` tylko bloki dziennika |
| `brulion.blocks({ prop = "nawyk" })` | każdy blok, który ma pod sobą tę właściwość (`nawyk:: codziennie`); z `tag` bloki, które mają jedno i drugie, ze stroną `page` tylko bloki tej strony (także te głębiej) |
| `brulion.search(tekst, limit)` | to, co znajduje widok wyszukiwania: jedno trafienie na stronę, najlepsze najpierw (20 bez `limit`, najwyżej 200) |
| `brulion.query(tekst, limit, offset)` | zapytanie w języku opisanym na stronie [[Zapytania]]: `{ total, items }` (50 pozycji bez `limit`, najwyżej 1000; `offset` pomija tyle pierwszych, więc można przejść po dowolnej ich liczbie — `total` liczy wszystkie). Tygodnie zaczynają się od pierwszego dnia tygodnia z ustawień notatnika |
| `brulion.lines(nazwa)` | wiersze strony dokładnie tak, jak są zapisane, każdy jako `{ text, ref }` — także te, które nie są osobnym blokiem (drugi wiersz akapitu, komentarz): ich `ref` przyjmują `brulion.replaceLine`, `brulion.insertLine` i `brulion.removeLine`; `nil`, gdy takiej strony nie ma |
| `brulion.attachments()` | pliki notatnika, które nie są notatkami — obrazki, PDF-y — jako ścieżki: `zalaczniki/paragon.jpg` |
| `brulion.links()` | wszystkie rozwiązane linki między notatkami z indeksu, zgrupowane parami i posortowane według `source`, potem `target`: każda pozycja to `{ source, target, count }` (obie ścieżki w notatniku, np. `Projekty/Dom.md`); brakujące strony, załączniki, linki do nagłówków na tej samej stronie i linki w kodzie są pomijane |
| `brulion.revision()` | liczbę, która zmienia się przy każdej zmianie notatki: to, co kod wyliczył z notatek, jest aktualne, dopóki ta liczba jest ta sama |
| `brulion.checkExtension(nazwa, tekst)` | próbuje `tekst` jako stronę rozszerzenia `nazwa`, nie zapisując go i o nic nie pytając: `{ ok, commands, views, hooks, … }` albo `ok = false` z `error` i wierszem strony `line`. Niczego nie zapisuje; tak Asystent AI sprawdza rozszerzenie, zanim je zapisze |

```luau
local wkrotce = brulion.query("type:tasks status:open due:<=+7d sort:due")
local wiersze = { wkrotce.total .. " zadań ma termin w ciągu tygodnia" }
for _, zadanie in wkrotce.items do
    table.insert(wiersze, zadanie.due .. "  " .. zadanie.text)
end
return table.concat(wiersze, "\n")
```

`brulion.blocks({ tag = … })` znajduje bloki, które same mają tag. `tag:` w zapytaniu znajduje też to, co leży pod blokiem z tagiem albo na stronie z tagiem, a `tag:projekt` łapie także `projekt/dom`.

## Blok
Blok to punkt listy, akapit albo nagłówek. `brulion.blocks`, `brulion.search`, `brulion.query` i `ctx.block` opisują go tak samo:

| Pole | Czym jest |
|---|---|
| `text` | pierwszy wiersz bloku tak, jak go napisałeś, bez punktora i pola wyboru; tagi, daty i linki dalej w nim są |
| `plain` | same jego słowa: zadanie bez dat, bez tagów, linki jako ich nazwy — `Zapłacić czynsz` |
| `task` | dla zadania znak w jego polu wyboru: `" "` otwarte, `"x"` zrobione, `"/"` w toku, `"-"` anulowane, `">"` odłożone; `nil` dla bloku, który nie jest zadaniem |
| `page`, `date` | strona, na której leży, i dzień, gdy to strona dziennika |
| `tags` | własne tagi bloku, małymi literami, bez krzyżyka |
| `props` | jego właściwości: `{ autor = "Bolesław Prus" }` dla wiersza `autor:: Bolesław Prus` pod nim |
| `children` | bloki pod nim (z `brulion.blocks` i `ctx.block`) |
| `ref` | miejsce bloku. Podaj je funkcji `brulion.replaceBlock` albo innej funkcji zapisu, żeby zmienić blok; przestaje działać, gdy wiersz się zmieni |
| `path`, `line` | z `brulion.blocks` i `ctx.block`: plik strony i wiersz bloku w nim, liczony od 1 — `brulion.ui.link(blok.page, nil, blok.line)` otwiera go w tym miejscu |
| `line`, `excerpt` | z `brulion.search`: wiersz, który pasuje najlepiej — ma najwięcej szukanych słów — liczony od 1, i tekst wokół niego |
| `due`, `scheduled`, `start`, `reminder` | z `brulion.query`: daty zadania i czas przypomnienia |

```luau
-- Strona „Zadania” jako konspekt: każdy blok, bloki pod nim wcięte.
local wiersze = {}
local function pokaz(bloki, wciecie)
    for _, blok in bloki do
        table.insert(wiersze, wciecie .. blok.text)
        pokaz(blok.children, wciecie .. "  ")
    end
end
pokaz(brulion.blocks({ page = "Zadania" }), "")
return table.concat(wiersze, "\n")
```

## Zapis
Żeby zmieniać notatki, strona rozszerzenia potrzebuje `uprawnienia: [zapis]` we właściwościach. Konsola może pisać zawsze.

| Funkcja | Co robi |
|---|---|
| `brulion.appendToJournal(data, tekst)` | dopisuje tekst na końcu notatki tego dnia; brakującą notatkę tworzy z Twojego szablonu dziennika. Tekst trafia tak, jak go napisano: punkt zacznij od `- `. Jeśli strona tego dnia jest zaszyfrowana, dostaniesz błąd i nic się nie zapisze |
| `brulion.appendToPage(nazwa, tekst)` | to samo na końcu dowolnej strony; strona, której nie ma, zostaje utworzona |
| `brulion.write(nazwa, tekst)` | tworzy stronę albo zastępuje **cały** jej tekst; `"Spotkania/Budżet"` utworzy też folder. Strony, którą ktoś w międzyczasie zmienił, nie nadpisuje: błąd zawiera `stale:` |
| `brulion.replaceBlock(ref, tekst, task)` | daje pierwszemu wierszowi bloku nowy tekst; z `task` (`"x"`, `" "`, `"/"`, `"-"`) ustawia też pole wyboru tak, jak kliknięcie (zrobione zadanie dostaje datę). Zwraca nowe `ref` bloku |
| `brulion.insertBlock(ref, tekst, gdzie)` | wstawia nowe wiersze przy bloku: za nim i blokami pod nim (`"after"`, gdy bez `gdzie`), przed nim (`"before"`) albo jako ostatni blok pod nim (`"child"`) — z pasującym wcięciem. Zwraca `ref` pierwszego nowego wiersza |
| `brulion.removeBlock(ref)` | usuwa blok razem z blokami pod nim |
| `brulion.setTask(ref, stan)` | samo pole wyboru, tak jak ustawia je kliknięcie: `"x"` zrobione (z dzisiejszą datą), `" "` otwarte, `"/"` w toku, `"-"` anulowane. Zwraca `ref` bloku |
| `brulion.setProperty(ref, klucz, wartość)` | właściwość bloku `klucz:: wartość`: zmienia ją, gdy jest, a gdy jej nie ma, dopisuje pod blokiem; `nil` albo `""` ją usuwa. Zwraca `ref` bloku |
| `brulion.setProperties(ref, { { klucz, wartość }, … })` | kilka właściwości bloku jednym zapisem (nowe w tej kolejności). Zwraca `ref` bloku |
| `brulion.replaceLine(ref, tekst)` | cały wiersz zamienia na `tekst`, dokładnie taki, jaki podano — razem z wcięciem. Zwraca nowy `ref` wiersza |
| `brulion.insertLine(ref, tekst, gdzie)` | wstawia wiersze `tekst` tak, jak są zapisane, za tym wierszem (`"before"`: przed nim). Zwraca `ref` pierwszego nowego wiersza |
| `brulion.removeLine(ref)` | usuwa ten jeden wiersz |

`brulion.replaceBlock` zostawia punktor, wcięcie i daty zadania (gdziekolwiek stoją w wierszu), chyba że nowy tekst ma własne daty. Ona i pozostałe funkcje, które biorą `ref`, **odmawiają**, gdy wiersz zmienił się, odkąd kod go przeczytał — przyszła synchronizacja, coś tam dopisałeś — więc nigdy nie nadpiszą zmiany, której kod nie widział. Błąd ma w sobie słowo `stale`; przeczytaj blok jeszcze raz. Wiersze dopisane albo usunięte nad blokiem nie przeszkadzają.

```luau
brulion.command("zrobione", function(ctx)
    local blok = ctx.block
    if not blok or not blok.task then
        return "Ustaw kursor w zadaniu."
    end
    brulion.replaceBlock(blok.ref, blok.text, "x")
    return "Zrobione: " .. blok.text
end, { label = "Oznacz zadanie jako zrobione", block = true })
```

```luau
-- Pierwszy krok pod zadaniem przy kursorze, od razu w toku, i notka, kiedy go dodano.
brulion.command("podziel", function(ctx)
    local blok = ctx.block
    if not blok or not blok.task then
        return "Ustaw kursor w zadaniu."
    end
    local krok = brulion.insertBlock(blok.ref, "- [ ] Pierwszy krok", "child")
    brulion.setTask(krok, "/")
    brulion.setProperty(blok.ref, "podzielone", brulion.today())
    return `Pierwszy krok pod „{blok.plain}”`
end, { label = "Podziel zadanie", block = true })

-- Zrobione zadania strony na ekranie przechodzą na stronę „Archiwum”.
brulion.command("archiwizuj", function(ctx)
    if ctx.page == "" then
        return "Najpierw otwórz stronę."
    end
    local przeniesione = 0
    for _, blok in brulion.blocks({ page = ctx.page }) do
        if blok.task == "x" and #blok.children == 0 then
            brulion.appendToPage("Archiwum", `- [x] {blok.text} (z [[{ctx.page}]])`)
            brulion.removeBlock(blok.ref)
            przeniesione += 1
        end
    end
    return `Zrobione zadania w [[Archiwum]]: {przeniesione}`
end, { label = "Przenieś zrobione zadania do archiwum" })
```

## Pomocnicze

| Funkcja | Co dostajesz |
|---|---|
| `brulion.today()` | dzisiejszą datę: `2026-11-13` |
| `brulion.now()` | datę i godzinę teraz: `2026-11-13 09:05` |
| `brulion.daysBetween(a, b)` | ile dni mija od daty `a` do daty `b` |
| `brulion.addDays(data, n)`, `brulion.addMonths(data, n)` | datę `n` dni albo miesięcy później (wcześniej, gdy `n` jest ujemne): `brulion.addDays("2026-12-31", 1)` to `2027-01-01`, `brulion.addMonths("2026-01-31", 1)` to `2026-02-28` |
| `brulion.weekday(data)` | dzień tygodnia: 1 to poniedziałek, 7 niedziela |
| `brulion.weekStart()` | pierwszy dzień tygodnia z ustawień notatnika, liczony tak samo |
| `brulion.weekdayName(n, forma)`, `brulion.monthName(n, forma)` | nazwę dnia tygodnia (1–7) albo miesiąca (1–12) w języku interfejsu; `forma` to `"full"` (bez niej: `środa`, `listopad`), `"short"` (`pn`) albo `"of"` (dopełniacz, jak w dacie: `listopada`) |
| `brulion.sorted(lista)` | teksty w kolejności alfabetycznej, z polskimi literami na swoich miejscach i `Rozdział 2` przed `Rozdział 10` |
| `brulion.fold(tekst)` | tekst małymi literami i bez polskich znaków (`Żółw` daje `zolw`): do porównywania i szukania |
| `brulion.lower(tekst)` | tekst małymi literami, z polskimi znakami (`ŻÓŁW` daje `żółw`, czego `string.lower` nie umie) |
| `brulion.plain(tekst)` | same słowa wiersza: bez tagów, linki jako ich nazwy (`Czytać [[Książki/Diuna]] #wieczór` daje `Czytać Diuna`) |
| `brulion.parseRecurrence(tekst)` | jak Brulion rozumie powtarzanie („co 2 tygodnie w poniedziałek”, „every month on the 15th”): `{ every = "week", interval = 2, weekdays = { 1 } }` albo `nil` |
| `brulion.parseWeekdays(tekst)` | listę dni tygodnia: `"pn, śr i pt"` daje `{ 1, 3, 5 }`; `nil`, gdy to nie są dni |
| `brulion.formatRecurrence(reguła, język)` | takie powtarzanie słowami, po polsku (`"pl"`) albo po angielsku (`"en"`): `co tydzień w poniedziałek, piątek` |
| `brulion.formatNumber(n, miejsca)` | liczbę jako tekst, w polskim notatniku z przecinkiem: `82,5` |
| `brulion.toUtc(dataICzas)`, `brulion.fromUtc(tekst)` | miejscową datę i godzinę jako chwilę w UTC, jaką zapisują inne aplikacje (`2026-11-20 18:30` daje w listopadzie w Polsce `2026-11-20T17:30:00.000Z`), i z powrotem; `brulion.fromUtc` daje `nil` dla czegokolwiek, co nie jest taką chwilą |
| `brulion.lang()`, `brulion.uiLang()` | język notatek i język interfejsu: `"pl"` albo `"en"` |
| `brulion.log(tekst)`, `print(…)` | wiersz w konsoli Luau |
| `brulion.status(tekst)` | mówi, co robi teraz polecenie czekające na odpowiedź („Czytam „Dom”…”); czat z AI pokazuje to pod kropkami AI, `brulion.status("")` to czyści |
| `brulion.timer(sekundy, { label = "Herbata", message = "Herbata gotowa." })` | uruchamia własny timer rozszerzenia (niżej, Timery) |
| `brulion.stopTimer()` | zatrzymuje go |
| `brulion.notify(tekst, { title = "…", page = "…" })` | pokazuje Ci powiadomienie od rozszerzenia (niżej, Powiadomienia): `true`, gdy się pokazało, a jeśli nie, `false` i powód |
| `brulion.data(nazwa)`, `brulion.data(nazwa, klucz)` | dane dołączone do wbudowanego rozszerzenia (katalog ćwiczeń Siłowni, opis pisania rozszerzeń dla Asystenta AI); z `klucz` jeden ich wpis (opis wykonania jednego ćwiczenia Siłowni: `brulion.data("instructions", "back-squat")`); we własnym `nil` |

## Polecenia
`brulion.command(nazwa, function(ctx) … end, { label = "…", block = true })` dodaje do palety polecenie pod etykietą `label`.

- `ctx.page` to nazwa strony na ekranie; pusty tekst, gdy żadnej nie ma.
- Paleta (Ctrl+K) pokazuje je z nazwą rozszerzenia pod spodem, dopóki rozszerzenie jest włączone, jego kod to wersja, którą zatwierdziłeś, a **Tryb ograniczony** na stronie **Rozszerzenia** jest wyłączony. Etykieta to jeden wiersz, najwyżej 100 znaków.
- Z `block = true` polecenie działa na bloku pod kursorem, `ctx.block`. Paleta nie ma bloku, który mogłaby mu dać, i na razie go nie pokazuje. Sprawdź, czy `ctx.block` jest.
- Z `palette = false` paleta go nie pokazuje: uruchamia je przycisk widoku (`brulion.ui.run`) albo sama aplikacja — tak czat z AI uruchamia polecenie `chat` asystenta AI.
- `ctx.folder`, `ctx.path` i `ctx.shared` przychodzą z elementów menu drzewa folderów i okien udostępniania (niżej, Aplikacja).
- `ctx.selection` to to, co zaznaczyłeś w notatce przed wybraniem polecenia: tekst zaznaczony w edytowanym bloku (albo w źródle Markdown) albo zaznaczone bloki jako Markdown — to samo, na czym pracuje AI w edytorze; pusty tekst, gdy nic nie jest zaznaczone.
- Z `key = "Ctrl+Alt+W"` polecenie proponuje skrót klawiszowy; dostaje go tylko wtedy, gdy nie ma go żadne polecenie samego Brulionu. Każde polecenie rozszerzenia jest w **Ustawieniach → Skróty klawiszowe**, gdzie możesz mu nadać dowolny skrót.
- Z `chat = true` jest **rozmówcą** w czacie z AI: czat pozwala wybrać je jako tego, kto odpowiada w rozmowie. Dostaje `ctx.messages` (rozmowę, na końcu wiadomość użytkownika; obrazki jako `images`) i `ctx.omitted` (ile pierwszych wiadomości nie zmieściło się w modelu), a to, co zwraca, jest jego wiadomością w rozmowie. Więcej na stronie [[AI]].
- `ctx.args` to to, co polecenie dostało od wywołującego: od przycisku komunikatu (niżej) albo z `brulion-cli extension run … --args '{"page": "Dom"}'`; `{}`, gdy nic nie dostało (pisz `ctx.args or {}`: tura czatu z AI nie ma go wcale).
- Tekst, który funkcja zwróci, pojawia się jako komunikat. Można nie zwracać niczego. Tabela `{ message = "…", tone = "success", button = { label = "Otwórz", page = "Dom" } }` też jest komunikatem: `tone` to `"success"`, `"warning"` albo `"error"`, a przycisk otwiera stronę, uruchamia jedno z poleceń rozszerzenia (`command = "…"`, jego `args` jako `ctx.args`) albo — w tym, co zwraca akcja widoku — jeszcze raz akcję tego widoku (`action = "…"`, `args`): tak działa **Cofnij**.

## Widoki
`brulion.view(nazwa, function(params) … end, akcje, { label = "…", icon = "…" })` dodaje widok. Jego funkcja zwraca, co pokazać, zbudowane z poniższych elementów; z etykietą `label` widok jest w palecie. `icon` to nazwa jednej z ikon Brulionu, na przykład `folder`, `star`, `calendar-check`, `chart-column`, `list-checks`.

| Element | Co pokazuje |
|---|---|
| `brulion.ui.column({ … })` | elementy jeden pod drugim: zwykle element zewnętrzny |
| `brulion.ui.card({ … })` | elementy w jednej karcie |
| `brulion.ui.heading(tekst)` | nagłówek |
| `brulion.ui.text(tekst, przygaszony)` | akapit; z `true` jako drugim argumentem w spokojniejszym kolorze, z `{ muted = true, icon = "flame", tone = "success" }` także z ikoną przed nim i w kolorze (`"success"`, `"danger"`, `"accent"`) |
| `brulion.ui.link(strona, etykieta, wiersz)` | link do strony; z numerem wiersza (liczonym od 1) otwiera stronę w tym miejscu |
| `brulion.ui.button(etykieta, akcja, args, opcje)` | przycisk, który wywołuje jedną z akcji widoku; `opcje` mogą dać mu skrót klawiszowy (`key = "space"`, `"1"`, `"u"`), uczynić go głównym (`primary = true`), zabarwić (`tone = "success"`, `"danger"`, `"warning"`, `"info"`), dodać drugi wiersz pod etykietą (`hint = "4 dni"`) albo ikonę `icon` |
| `brulion.ui.markdown(tekst, opcje)` | Markdown tak, jak pokazuje go notatka — pogrubienia, linki otwierające strony, zakreślenia, listy; `{ size = "large" }` go powiększa, `{ muted = true }` przygasza |
| `brulion.ui.stats({ { label = "Do powtórki", value = 12, tone = "accent" }, … })` | liczby obok siebie, każda z podpisem pod nią |
| `brulion.ui.divider()` | cienka kreska w poprzek |
| `brulion.ui.menu(pozycje, etykieta)` | przycisk „⋯” z menu (pozycje niżej) |
| `brulion.ui.row({ … })` | karta z kontrolkami obok siebie: pola wyboru, liczniki, teksty, linki, przyciski, menu |
| `brulion.ui.check(zaznaczone, akcja, args, { menu = …, label = … })` | pole wyboru zadania: `zaznaczone` to `true`, `false` albo `"skipped"` (przekreślone); `menu` otwiera się prawym przyciskiem albo przytrzymaniem. Tylko wewnątrz wiersza `row` |
| `brulion.ui.stepper({ value = 3, step = 1, unit = "kg", action = "ustaw", args = { … } })` | liczba z − i +, którą można też wpisać; akcja dostaje nową liczbę jako `args.value`. Tylko wewnątrz wiersza `row` |
| `brulion.ui.table(kolumny, wiersze)` | tabela: lista nagłówków i lista wierszy, każdy jako lista tekstów. Najlepiej do czterech kolumn |
| `brulion.ui.chart({ kind = "line", labels = { … }, series = { { name = "…", values = { … } } } })` | wykres, `"line"` (liniowy) albo `"bar"` (słupkowy), liczba na każdą etykietę |
| `brulion.ui.month({ month = "2026-11", days = { ["2026-11-03"] = { state = "done", action = "…", args = { … }, menu = { … } } } })` | miesiąc jako kalendarz, kwadrat na każdy dzień: `"done"` zielony, `"missed"` czerwony, `"skipped"` przekreślony, `"due"` z obwódką, `"future"` blady, `"rest"` zwykły; stuknięcie dnia z akcją `action` ją wywołuje, prawy przycisk albo przytrzymanie otwiera jego `menu`. Tygodnie zaczynają się od pierwszego dnia tygodnia z ustawień notatnika, dzisiejszy dzień ma obwódkę |
| `brulion.ui.heatmap({ columns = { "3.11", "10.11" }, rows = { { label = "Klatka", values = { 4200, 3900 }, texts = { … }, note = "3900 kg" } } })` | siatka kwadratów, wiersz na rzecz i kolumna na okres (objętość Siłowni na mięsień i tydzień), każdy kwadrat tym mocniejszy, im większa jego wartość wobec największej w wierszu (`scale = "all"`: w całej siatce); `nil` albo 0 to pusty kwadrat. `texts` to to, co kwadrat mówi po wskazaniu albo stuknięciu, `note` krótki tekst na końcu wiersza |
| `brulion.ui.pictures({ "assets/kot.jpg", { src = "https://example.com/pies.jpg", alt = "Pies na łące", caption = "Burek" } }, { label = "Zwierzęta" })` | obrazy obok siebie (do ośmiu): obraz z notatnika po ścieżce, tak jak podaje ją `brulion.attachments()`, albo z internetu po adresie. Te z internetu pokazują się jak w notatkach — z pamięci podręcznej urządzenia, pobrane po stuknięciu **Pokaż obrazy** albo przy włączonym „Pokazuj obrazy z internetu bez pytania”. `alt` opisuje obraz dla czytnika ekranu, `caption` idzie pod nim |
| `brulion.ui.empty(tytuł, tekst, ikona)` | co pokazać, gdy nie ma czego pokazać, z wybraną ikoną |
| `brulion.ui.open(etykieta, widok, params, opcje)` | otwiera inny widok rozszerzenia, z `params` dla jego funkcji; z `opcje` jak u przycisku (`{ primary = true, icon = "play" }`) wygląda jak przycisk |
| `brulion.ui.run(etykieta, polecenie)` albo `brulion.ui.run("Dodaj", "add", { icon = "plus" })` | przycisk, który uruchamia jedno z poleceń rozszerzenia, z ikoną, jeśli ją podasz |
| `brulion.ui.input({ placeholder = "…", label = "…", action = "dodaj", submit = "Dodaj" })` | pole tekstowe z przyciskiem: Enter albo przycisk daje akcji wpisany tekst jako `args.value`, potem pole się czyści (`keep = true` go zostawia). Z `multiline = true` ma kilka wierszy: Ctrl+Enter albo przycisk |
| `brulion.ui.select({ options = { "A", { label = "B", value = "b" } }, value = "b", action = "wybierz" })` | przycisk z wybraną opcją; jego menu pokazuje wszystkie, a wybór daje akcji `value` opcji |
| `brulion.ui.slider({ value = 3, min = 1, max = 5, step = 1, unit = "", action = "ustaw" })` | liczba wybierana na pasku, pokazana obok; akcja dostaje ją jako `args.value`, gdy puścisz suwak (albo naciśniesz strzałkę) |
| `brulion.ui.date({ value = "2026-11-21", action = "przesun" })` | dzień na przycisku, który otwiera kalendarz; akcja dostaje wybrany dzień — albo `""` dla „Bez daty” |
| `brulion.ui.toggle(włączony, akcja, args, { label = "…" })` | przełącznik; stuknięcie daje akcji `args.value`, `true` albo `false` |
| `brulion.ui.progress(wartość, maks, etykieta)` albo `brulion.ui.progress({ value = 3, max = 4, label = "3 z 4", tone = "success" })` | pasek postępu wypełniony do `value` z `max` (1, jeśli go pominiesz), z podpisem nad nim; `tone` (`"success"`, `"danger"`, `"warning"`) barwi podpis i pasek |
| `brulion.ui.header("Siłownia", { text = "Treningi w dzienniku", button = brulion.ui.run("Zacznij trening", "start") })` | nagłówek twojej strony: tytuł, cichsza linia pod nim i przycisk na końcu (`brulion.ui.button`, `brulion.ui.run` albo `brulion.ui.open`) |
| `brulion.ui.tabs({ { label = "Dziś", view = "today", icon = "dumbbell" }, { label = "Postęp", view = "progress" } }, { selected = "today" })` | widoki twojego rozszerzenia jako karty; wybrana (`selected`) jest wyróżniona (bez niej: widok, w którym jesteś), dotknięcie otwiera widok karty |
| `brulion.ui.timer({ stop = "Pomiń" })` | trwający minutnik twojego rozszerzenia (`brulion.timer`): jego etykieta, pozostały czas i pasek oraz przycisk, który go zatrzymuje; nic, gdy żaden nie trwa |
| `brulion.ui.pager("Tydzień 48", { previous = { label = "Poprzedni tydzień", params = { week = 47 } }, next = { label = "Następny tydzień", params = { week = 49 } }, reset = { label = "Ten tydzień", params = {} } })` | strzałki wokół tytułu okresu (jak miesiąc nawyków): każda rysuje twój widok jeszcze raz z jej `params`, `reset` to cichy przycisk powrotu do teraz (podaj go tylko, gdy widać inny okres); strzałki działają też pod ← i → (Page Up, Page Down) |
| `brulion.ui.builtinSlot(slot, tekstZastępczy)` | wewnątrz dekoratora `wrap` wstawia oryginalną wbudowaną zawartość miejsca `slot` (do 4 zagnieżdżonych dekoratorów, z automatycznym powrotem do wbudowanego widoku w razie błędu); poza dekoratorem pokazuje `tekstZastępczy` |

Sześć od `brulion.ui.input` do `brulion.ui.progress` może stać w wierszu `row` albo w osobnej linii, którą wtedy wypełniają.

Strona z prawdziwego zdarzenia — nagłówek, karty między twoimi widokami i twój minutnik:

```luau
brulion.view("dzis", function(params)
    return brulion.ui.column({
        brulion.ui.header("Oddech", { text = "Cztery sekundy wdech, cztery wydech", button = brulion.ui.run("Zacznij", "oddychaj") }),
        brulion.ui.tabs({ { label = "Dziś", view = "dzis", icon = "timer" }, { label = "Historia", view = "historia" } }),
        brulion.ui.timer({ stop = "Zatrzymaj" }),
        brulion.ui.text("Naciśnij Zacznij i oddychaj z paskiem."),
    })
end, nil, { label = "Oddech", icon = "timer" })

brulion.view("historia", function(params)
    local week = params.week or 48
    return brulion.ui.column({
        brulion.ui.tabs({ { label = "Dziś", view = "dzis" }, { label = "Historia", view = "historia" } }),
        brulion.ui.pager(`Tydzień {week}`, {
            previous = { label = "Poprzedni tydzień", params = { week = week - 1 } },
            next = { label = "Następny tydzień", params = { week = week + 1 } },
        }),
        brulion.ui.empty("Jeszcze nic", "Tu pojawią się twoje sesje.", "timer"),
    })
end)

brulion.command("oddychaj", function(ctx)
    brulion.timer(4 * 60, { label = "Oddech" })
    return "Oddychaj"
end)
```

**Menu** to lista pozycji: `{ label = "…", action = "…", args = { … } }` wywołuje jedną z akcji widoku, `{ label = "…", page = "…", line = 5 }` otwiera stronę, `{ label = "…", view = "…", params = { … } }` otwiera inny widok rozszerzenia, `{ label = "…", journal = "2026-11-03" }` otwiera ten dzień dziennika.

Funkcja widoku musi zwrócić element (lista elementów pokaże się jak kolumna): widok, który nic nie zwraca, mówi o tym, zamiast zostać pusty. Element, który nie zawsze jest potrzebny, można zapisać jako `warunek and brulion.ui.text("…") or nil` — `nil` w kolumnie albo w wierszu jest pomijany, a komórka tabeli z `nil` jest pusta.

**Akcje** to funkcje z trzeciego argumentu, po nazwie. Przycisk, pole wyboru albo licznik wskazuje jedną z nich i niesie dla niej `args` — włóż tam to, czego akcja potrzebuje, na przykład `ref` i `text` bloku. Widok rysuje się od nowa po każdej akcji i po każdej zmianie w notatkach, więc jego funkcja powinna za każdym razem czytać notatnik i nigdy nie pytać ani nie zapisywać. Widok poniżej ma akcję, która zapisuje, więc jego strona potrzebuje `uprawnienia: [zapis]`.

```luau
brulion.view("pomysly", function(params)
    local wiersze = { brulion.ui.heading("Pomysły") }
    for _, blok in brulion.blocks({ tag = "pomysł" }) do
        table.insert(wiersze, brulion.ui.row({
            brulion.ui.text(blok.text),
            brulion.ui.link(blok.page),
            brulion.ui.button("Na dziś", "kopiuj", { text = blok.text, page = blok.page }),
        }))
    end
    if #wiersze == 1 then
        return brulion.ui.empty("Nie ma jeszcze pomysłów", "Oznacz wiersz tagiem pomysł.")
    end
    return brulion.ui.column(wiersze)
end, {
    kopiuj = function(args)
        brulion.appendToJournal(brulion.today(), `- {args.text} (z [[{args.page}]])`)
    end,
}, { label = "Pomysły", icon = "star" })
```

```luau
-- Miesiąc dziennika: dni z notatką są zielone, minione bez niej czerwone. Każde otwarte zadanie
-- z terminem w tym miesiącu ma menu, a odhaczenie mówi o tym z przyciskiem Cofnij.
brulion.view("miesiac", function(params)
    local dzis = brulion.today()
    local miesiac = params.month or dzis:sub(1, 7)
    local dni, zapisane, dzien = {}, 0, miesiac .. "-01"
    while dzien:sub(1, 7) == miesiac do
        local stan = if dzien > dzis then "future" elseif brulion.page(dzien) then "done" else "missed"
        zapisane += if stan == "done" then 1 else 0
        dni[dzien] = { state = stan, menu = { { label = "Otwórz dziennik", journal = dzien } } }
        dzien = brulion.addDays(dzien, 1)
    end
    local wiersze = {
        brulion.ui.heading(`{brulion.monthName(tonumber(miesiac:sub(6, 7)))} {miesiac:sub(1, 4)}`),
        brulion.ui.card({
            brulion.ui.text(`Dni z notatką: {zapisane}`, { icon = "book-open", tone = "accent" }),
            brulion.ui.month({ month = miesiac, days = dni }),
        }),
    }
    local ostatni = brulion.addDays(brulion.addMonths(miesiac .. "-01", 1), -1)
    for _, zadanie in brulion.query(`type:tasks status:open due:{miesiac}-01..{ostatni} sort:due`, 20).items do
        table.insert(wiersze, brulion.ui.row({
            brulion.ui.check(false, "ustaw", { ref = zadanie.ref, stan = "x" }, {
                label = zadanie.plain,
                menu = { { label = "Anuluj je", action = "ustaw", args = { ref = zadanie.ref, stan = "-" } } },
            }),
            brulion.ui.text(zadanie.plain),
            brulion.ui.text(zadanie.due, { muted = true, icon = "calendar" }),
            brulion.ui.menu({ { label = "Otwórz jego stronę", page = zadanie.page } }),
        }))
    end
    return brulion.ui.column(wiersze)
end, {
    ustaw = function(args)
        local ref = brulion.setTask(args.ref, args.stan)
        return {
            message = if args.stan == "x" then "Zrobione" else "Anulowane",
            tone = "success",
            button = { label = "Cofnij", action = "ustaw", args = { ref = ref, stan = " " } },
        }
    end,
}, { label = "Miesiąc dziennika", icon = "calendar" })
```

Gdy funkcja ma dużo do wyliczenia, może trzymać wynik w zmiennej razem z `brulion.revision()` i liczyć od nowa tylko wtedy, gdy ta liczba się zmieni — tak robią [[Nawyki]].

Widok poniżej przyjmuje to, co wpiszesz i wybierzesz: suwak, wybór, notatkę, dzień i przełącznik. Z `panel = "journal"` jest też sekcją panelu bocznego przy każdym dniu dziennika.

```luau
local nastroj = { poziom = 3, pogoda = "słońce", spacer = false }

brulion.view("nastroj", function(params)
    return brulion.ui.column({
        brulion.ui.heading(`Jaki jest {params.date or brulion.today()}?`),
        brulion.ui.slider({ value = nastroj.poziom, min = 1, max = 5, step = 1, label = "Nastrój", action = "poziom" }),
        brulion.ui.select({
            options = { { label = "Słońce", value = "słońce" }, { label = "Deszcz", value = "deszcz" }, "Śnieg" },
            value = nastroj.pogoda, label = "Pogoda", action = "pogoda",
        }),
        brulion.ui.input({ placeholder = "Co na to wpłynęło?", action = "notatka", submit = "Zapisz" }),
        brulion.ui.row({
            brulion.ui.date({ value = params.date or brulion.today(), label = "Dzień", action = "dzien" }),
            brulion.ui.toggle(nastroj.spacer, "spacer", nil, { label = "Spacer" }),
        }),
        brulion.ui.progress({ value = nastroj.poziom, max = 5, label = `{nastroj.poziom} z 5`, tone = "accent" }),
    })
end, {
    poziom = function(args) nastroj.poziom = args.value end,
    pogoda = function(args) nastroj.pogoda = args.value end,
    spacer = function(args) nastroj.spacer = args.value end,
    dzien = function(args) nastroj.dzien = args.value end,
    notatka = function(args)
        local spacer = if nastroj.spacer then ", spacer" else ""
        brulion.appendToJournal(nastroj.dzien or brulion.today(), `- Nastrój {nastroj.poziom}/5, {nastroj.pogoda}{spacer}: {args.value}`)
        return "Zapisane"
    end,
}, { label = "Nastrój", icon = "heart", panel = "journal" })
```

## Widoki na stronie i w panelu bocznym
Widok można narysować **na stronie**: napisz blok kodu `view`, którego pierwszy wiersz go wskazuje — identyfikator rozszerzenia, ukośnik, nazwa widoku — a kolejne wiersze to jego parametry, `nazwa: wartość`. Menu ukośnika podsuwa każdy widok z etykietą jako **Widok: …** i samo pisze taki blok. Widok działa tam tak samo jak osobno: jego przyciski, pola wyboru i pola tekstowe działają, a on sam nadąża za notatkami. Dostaje też `page`, `path` i `date` strony wśród parametrów. Kliknięcie obok kontrolek edytuje tekst bloku.

````markdown
```view
docs/nastroj
```
````

`panel = true` w ostatnim argumencie widoku robi z niego sekcję **panelu bocznego** przy każdej stronie i każdym dniu; `panel = "page"` tylko przy stronach, `panel = "journal"` tylko przy dniach dziennika. Na telefonie panel boczny to szuflada wysuwana z prawej krawędzi. `panel = "sidebar"` umieszcza go zamiast tego w **panelu stron** po lewej, pod Ulubionymi i Ostatnimi.

## Makra
`brulion.macro(nazwa, function(ctx) … end, { description = "…", args = { "…" }, example = "…" })` daje notatkom **makro**: wpisanie `{{ext:<rozszerzenie>/<nazwa> argumenty}}` w dowolnym miejscu notatki pokazuje w tekście to, co zwraca funkcja, zawsze aktualne. Rozszerzenie wskazuje jego identyfikator (tytuł strony małymi literami, bez polskich znaków, z `-` zamiast spacji: „Licznik słów” to `licznik-slow`). Wpisanie `{{` w notatce podsuwa makra z ich opisami.

- `ctx.args` to lista argumentów rozdzielonych przecinkami: `{{ext:a/b Przysiad, 30}}` daje `{ "Przysiad", "30" }`; `ctx.text` to one tak, jak je zapisano.
- `ctx.page` i `ctx.path` wskazują notatkę z makrem, `ctx.date` jej dzień, gdy to dzień dziennika.
- Zwróć tekst, liczbę, `brulion.ui.text` (przygaszony albo w kolorze), `brulion.ui.link`, `brulion.ui.heading` (pogrubiony) — albo ich listę. Zawsze pokazuje się jako tekst, nigdy jako HTML.
- Makro liczy się od nowa samo, gdy zmieni się notatka, którą czytało, i gdy zmieni się któreś z ustawień jego rozszerzenia. Nie może pytać ani niczego zmieniać — nie zapisuje, nie zmienia ustawień, nie uruchamia timerów, nie wysyła powiadomień — i ma ćwierć sekundy.
- Makro rozszerzenia, które jeszcze nie działało na tym urządzeniu, pokazuje kłódkę: kliknięcie pokazuje kod rozszerzenia do przeczytania przed uruchomieniem.
- Wartość widać wszędzie tam, gdzie tekst notatki: w **Zadaniach**, w odnośnikach zwrotnych, w wynikach zapytania i w komórkach widoku bazy danych, a także w blokach skopiowanych i wklejonych do poczty albo edytora biurowego. Eksport do HTML, PDF i Worda też ją pokazuje; eksport do Markdownu i skopiowany Markdown zostawiają makro tak, jak je zapisano.

```luau
brulion.macro("slowa", function(ctx)
    local nazwa = ctx.args[1] or ctx.page
    local n = 0
    for _ in (brulion.read(nazwa) or ""):gmatch("%S+") do
        n += 1
    end
    return { brulion.ui.heading(tostring(n)), " słów w ", brulion.ui.link(nazwa) }
end, { description = "Ile słów ma strona", args = { "strona" }, example = "Dom" })
```

## Zmienne szablonów
`brulion.variable(nazwa, function(ctx) … end, { description = "…" })` daje [[Dziennik, kalendarz i szablony|szablonom]] zmienną: `{{<rozszerzenie>/<nazwa>}}` w szablonie zastępuje to, co zwraca funkcja, gdy szablon zostaje użyty — Markdown, dowolnie wiele wierszy. `ctx.date` to dzień, dla którego szablon jest wypełniany. W odróżnieniu od makra wartość zostaje wpisana do notatki raz.

```luau
brulion.variable("agenda", function(ctx)
    local dzien = ctx.date or brulion.today()
    local wiersze = {}
    for _, zadanie in brulion.query("type:tasks status:open sort:due", 50).items do
        if zadanie.due and zadanie.due <= dzien then
            table.insert(wiersze, `- [ ] {zadanie.plain} ([[{zadanie.page}]])`)
        end
    end
    return if #wiersze > 0 then table.concat(wiersze, "\n") else "- Nic na dziś"
end, { description = "Otwarte zadania z terminem do dnia notatki" })
```

## Reakcje
`brulion.on(zdarzenie, function(e) … end)` uruchamia funkcję, gdy coś się wydarzy:

| Zdarzenie | Kiedy | `e` |
|---|---|---|
| `"save"` | zaraz po tym, jak to urządzenie zapisało stronę | `page`, `path` |
| `"change"` | po zmianach w notatkach, skądkolwiek przyszły — z Twojego pisania, synchronizacji, innego programu, **innego rozszerzenia** — gdy zmiany ucichną | `pages` (nazwy; także strona usunięta), `paths`, `by` (inne rozszerzenia, które pisały), `sources` (`"app"`, `"extension"`, `"sync"`, `"other"`) |
| `"task"` | zadanie zostało odhaczone, otwarte z powrotem, anulowane albo zaczęte | zadanie jako blok, z `task` (jego stan teraz), `previous`, `source` i `by` |
| `"journal"` | powstała notatka dnia: z pierwszym wierszem, który się w niej zapisze, a nie przy samym otwarciu dnia | `date`, `page`, `path`, `source`, `by` |
| `"open"` | notatnik został otwarty (raz, po wczytaniu rozszerzeń) | `date` |
| `"day"` | zaczął się nowy dzień, gdy Brulion działa | `date`, `previous` |
| `"timer"` | skończył się własny timer rozszerzenia, także gdy Brulion był zamknięty (`late`) | `label`, `seconds`, `late` |
| `"route"` | ekran pokazuje coś innego: stronę, dzień, widok | `view`, `page`, `path`, `date`, `previous`, `extension`, `name` |

Reakcja nigdy nie słyszy tego, co zapisało jej własne rozszerzenie — więc nie odpowiada sama sobie — ale słyszy każde inne: zadanie odhaczone w widoku jednego rozszerzenia dociera do strony, którą prowadzi inne. Rozszerzenia odpowiadające sobie nawzajem zatrzymują się po czterech rundach. Synchronizacja przynosi to, co zapisały rozszerzenia na innym urządzeniu, z `source = "sync"`, a przez Syncthing lub inny program z `"other"`: reakcja, która coś dopisuje przy każdym zdarzeniu, powinna odpowiadać tylko na `"app"` i `"extension"`, inaczej wpis pojawi się raz z każdego urządzenia. Reakcja nie może zadać pytania (może za to pokazać powiadomienie), a taka, która zawiedzie trzy razy z rzędu, zostaje wyłączona do ponownego wczytania rozszerzenia.

Niezależnie od tego, ile zmieni się naraz, reakcja dostaje jedno `"change"` ze wszystkimi stronami i najwyżej 200 innych zdarzeń: po pierwszej synchronizacji tysięcy notatek 200 najnowszych dni, a konsola mówi, że było ich więcej. Reakcje jednego rozszerzenia zapisują najwyżej 5000 razy i dodają najwyżej 4 MB na godzinę, pytają model najwyżej 30 razy i pokazują najwyżej 10 komunikatów, a o stronie, którą na przemian zmieniają one i inne urządzenie, dowiadują się 30 razy. Gdy chcą zapisać lub zapytać więcej albo wciąż tworzą nowe strony w odpowiedzi na inne urządzenie (ponad 100 razy bez godziny przerwy; razy w odstępie krótszym niż 30 sekund liczą się jako jeden, więc może to zrobić też synchronizacja, która przynosi strony dłużej niż 50 minut), Brulion wyłącza reakcje tego rozszerzenia na tym urządzeniu i mówi dlaczego. Jego polecenia działają dalej. Jedenasty komunikat w ciągu godziny tylko się nie pokazuje. Pary urządzeń, która mieści się w tych limitach i zmienia tylko istniejące strony, Brulion nie zauważy. Aby reakcje znów działały, wyłącz i włącz rozszerzenie na stronie **Rozszerzenia**. Pisanie nigdy nie czeka na reakcję. Żadna nie działa, gdy Brulion jest zablokowany (o tym, co się w tym czasie wydarzyło, dowiaduje się po odblokowaniu), w **Trybie ograniczonym** ani dla rozszerzenia, które jest wyłączone albo którego kodu na tym urządzeniu nie zatwierdzono. Wersja w przeglądarce nie uruchamia żadnych reakcji, również reakcji wtyczek WASM.

```luau
local tutaj = { app = true, extension = true }   -- "sync" i "other" mogą być z innego urządzenia

-- Wpis w dzisiejszym dzienniku przy każdym zadaniu zrobionym na tym urządzeniu.
brulion.on("task", function(e)
    if e.task == "x" and tutaj[e.source] then
        brulion.appendToJournal(brulion.today(), `- Zrobione: {e.plain} ([[{e.page}]])`)
    end
end)

-- Nowa notatka dnia dostaje wiersz na początek.
brulion.on("journal", function(e)
    if tutaj[e.source] then
        brulion.appendToPage(e.path, "- Trzy rzeczy na dziś:")
    end
end)
```

## Pytania

| Funkcja | Co dostajesz |
|---|---|
| `brulion.ask(pytanie)` | wiersz tekstu, który wpisałeś; pusty tekst, gdy zamknąłeś okno |
| `brulion.choose(pytanie, { "A", "B" })` | opcję, którą wybrałeś; `nil`, gdy zamknąłeś okno |
| `brulion.form(tytuł, pola)` | liczby, każda z − i +, i wiersze tekstu: `{ klucz = liczba albo tekst }`; `nil`, gdy zamknąłeś okno |

Pole liczbowe formularza to `{ key = "powt", label = "Powtórzenia", value = 8, step = 1, unit = "" }`, pole tekstowe `{ key = "nazwa", label = "Nazwa", kind = "text", value = "", placeholder = "np. Medytacja" }` — `placeholder` to szary przykład w pustym polu. Pytania działają w poleceniach i akcjach; nie działają w widokach, w reakcjach ani podczas wczytywania strony. Okno pokazuje najwyżej pierwsze 10 000 znaków tekstu pytania; `brulion.choose` przyjmuje do 500 opcji, a `brulion.form` do 50 pól.

```luau
brulion.command("spacer", function(ctx)
    local odpowiedz = brulion.form("Spacer", {
        { key = "km", label = "Dystans", value = 3, step = 0.5, unit = "km" },
        { key = "min", label = "Czas", value = 40, step = 5, unit = "min" },
        { key = "gdzie", label = "Gdzie", kind = "text", value = "", placeholder = "np. w parku" },
    })
    if odpowiedz == nil then
        return nil
    end
    local km, min = brulion.formatNumber(odpowiedz.km), brulion.formatNumber(odpowiedz.min)
    local gdzie = if odpowiedz.gdzie ~= "" then ` ({odpowiedz.gdzie})` else ""
    brulion.appendToJournal(brulion.today(), `- Spacer: {km} km w {min} min{gdzie}`)
    return "Spacer jest w dzisiejszym dzienniku"
end, { label = "Zapisz spacer" })
```

## Ustawienia
`brulion.settings({ … })` daje rozszerzeniu własne ustawienia i przyciski obok nich: **Ustawienia → Rozszerzenia** pokazują je pod rozszerzeniem, tam je zmieniasz (to samo jest pod **Ustawieniami** w rogu jego strony). `brulion.setting(klucz)` odczytuje jedno; `brulion.setSetting(klucz, wartość)` zmienia je z kodu. Są zapisane na tym urządzeniu, nie w notatniku: telefon i komputer mogą mieć każdy swoje.

| Ustawienie | Co to jest |
|---|---|
| `{ key = "budzet", label = "Budżet miesięczny", value = 2000, step = 100, unit = "zł" }` | liczba z − i +, którą można też wpisać |
| `{ key = "waluta", label = "Waluta", value = "zł" }` | wiersz tekstu |
| `{ key = "grosze", label = "Pokazuj grosze", value = false }` | przełącznik |
| `{ key = "okres", label = "Okres", options = { "miesiąc", "tydzień" } }` | jedna z opcji |
| `{ key = "dni", label = "Dni wstecz", value = 7, min = 1, max = 31 }` | liczba, która zostaje między `min` a `max` |
| `{ key = "lista", label = "Sklepy", value = "", multiline = true }` | kilka wierszy tekstu |
| `{ key = "token", label = "Token", value = "", secret = true }` | wiersz tekstu ukryty podczas pisania |
| `{ key = "teraz", kind = "button", label = "Policz teraz", command = "policz", button = "Policz" }` | przycisk, który uruchamia jedno z poleceń rozszerzenia (także `icon = "…"`, `tone = "accent"` albo `"danger"`) |
| `{ key = "wiecej", kind = "heading", label = "Więcej" }` | nagłówek nad ustawieniami pod nim |

`value` to wartość, dopóki jej nie zmienisz, `description = "…"` to zdanie pod nim. Przycisk i nagłówek nie mają wartości. [[Siłownia]] też ma jedno: przerwę między seriami.

```luau
brulion.settings({
    { key = "szklanka", label = "Szklanka", value = 250, step = 50, unit = "ml" },
    { key = "cel", label = "Cel na dzień", value = 2000, step = 250, unit = "ml" },
    { key = "wypij", kind = "button", label = "Szklanka teraz", command = "woda", button = "Wypij", icon = "plus" },
})

brulion.command("woda", function(ctx)
    local szklanka, cel = brulion.setting("szklanka"), brulion.setting("cel")
    brulion.appendToJournal(brulion.today(), `- Woda: {szklanka} ml`)
    local wypite = 0
    for _, block in brulion.blocks({ page = brulion.today() }) do
        wypite += tonumber(block.text:match("^Woda: (%d+) ml")) or 0
    end
    return `Dziś {wypite} z {cel} ml`
end, { label = "Szklanka wody" })
```

## Timery
`brulion.timer(sekundy, { label = "Herbata", message = "Herbata gotowa." })` uruchamia własny timer rozszerzenia: jego odliczanie widać pod górnym paskiem w każdym widoku (z × do zatrzymania), a gdy czas minie, powiadomienie mówi „Herbata: koniec” z Twoją wiadomością. Każde rozszerzenie ma jeden timer — nowy zastępuje poprzedni —, `brulion.stopTimer()` go zatrzymuje, a `brulion.on("timer", function(e) … end)` działa, gdy się skończy (`e.label`, `e.seconds`, `e.late`).

Na Androidzie powiadomienie przychodzi także przy zamkniętym Brulionie: koniec timera jest ustawiany jako alarm, gdy timer startuje (i odwoływany, gdy go zatrzymasz). Na komputerze przychodzi, dopóki Brulion działa — także w zasobniku z zamkniętym oknem —, w przeglądarce, dopóki jego karta jest otwarta. Brulion uruchomiony ponownie w trakcie timera pokazuje, jak odlicza dalej; timer, który skończył się w międzyczasie, uruchamia swoje reakcje `"timer"` przy otwarciu notatnika, z `e.late` równym `true`.

```luau
brulion.command("herbata", function(ctx)
    brulion.timer(4 * 60, { label = "Herbata", message = "Herbata gotowa: wyjmij torebkę." })
    return "Cztery minuty"
end, { label = "Timer herbaty" })

brulion.on("timer", function(e)
    brulion.appendToJournal(brulion.today(), `- {os.date("%H:%M")} {e.label} ({e.seconds // 60} min)`)
end)
```

## Powiadomienia
`brulion.notify("Raport trzeba oddać jutro.", { title = "Raport", page = "Praca" })` pokazuje Ci powiadomienie: systemowe albo — gdy Brulion jest na wierzchu — komunikat w aplikacji, z nazwą rozszerzenia w tytule. `title` mówi, czego dotyczy, `page` to strona, która otworzy się po dotknięciu; oba można pominąć. Rozszerzenie nie potrzebuje do tego uprawnień — powiadomienie nie zmienia żadnej notatki.

Daje `true`, gdy powiadomienie się pokazało, a jeśli nie, `false` i powód (po angielsku): `"turned off"`, gdy wyłączysz powiadomienia od rozszerzeń w **Ustawieniach → Rozszerzenia**, `"too many: at most 10 an hour"` (jedno rozszerzenie pokaże najwyżej 10 na godzinę), `"empty"` dla tekstu z samych spacji, `"not available here"` tam, gdzie żadna aplikacja ich nie pokazuje (wiersz poleceń). Makro, zmienna szablonu i kod rozszerzenia w trakcie wczytywania też dostają `false`: powiadamiaj z polecenia, akcji widoku albo reakcji. Tekst jest przycinany do 1000 znaków, tytuł do 80.

```luau
brulion.command("na-dniach", function(ctx)
    local due = brulion.query("type:tasks status:open due:today..+3d", 20)
    if due.total == 0 then
        return "Przez najbliższe trzy dni nic nie mija"
    end
    local shown, why = brulion.notify(`Zadania z terminem w ciągu trzech dni: {due.total}`, { title = "Wkrótce termin" })
    return if shown then "Powiadomiono" else `Bez powiadomienia: {why}`
end, { label = "Powiedz, co wkrótce mija" })
```

## Wspólny kod
`brulion.require("Wspólne funkcje")` daje to, co zwraca kod innej strony rozszerzenia — zwykle tabelę funkcji, których używa kilka rozszerzeń, żeby każde nie nosiło własnej kopii. Taka strona to rozszerzenie jak każde inne (z tagiem `rozszerzenie`, kodem w blokach `luau`, zakończonym przez `return`) i działa dopiero, gdy zatwierdzisz ją na tym urządzeniu. Każde rozszerzenie, które jej używa, dostaje własną kopię, z własnymi uprawnieniami: wspólny kod nigdy nie zrobi więcej, niż wolno rozszerzeniu, które go używa. Gdy wspólna strona się zmieni, rozszerzenia, które jej używają, wczytują się od nowa.

```luau
-- Strona „Wspólne funkcje” kończy się przez `return M`: tabelę funkcji.
local wspolne = brulion.require("Wspólne funkcje")

brulion.command("otwarte-zadania", function(ctx)
    return wspolne.count(brulion.query("type:tasks status:open", 1).total, "otwarte zadanie", "otwartych zadań")
end, { label = "Ile otwartych zadań" })
```

## AI
`brulion.ai("pytanie")` pyta model wybrany w **Ustawieniach → AI** i zwraca jego odpowiedź jako tekst; tabela dodaje `system`, `model`, `maxTokens`, `effort`, `thoughts = true` (pole `thoughts` odpowiedzi: to, co model myślał — streszczenie myślenia Claude'a, rozumowanie serwera, myśli modelu na urządzeniu), `images` (obrazki z notatnika dla modelu, który widzi: `brulion.ai({ prompt = "Co tu jest napisane?", images = { "paragon.jpg" } })`), `messages` dla rozmowy i `tools`, które model może wywołać. Strona potrzebuje uprawnienia `ai`. Gdy w ustawieniach nie ma dostawcy albo dostawca odpowie błędem, wywołanie kończy się błędem, który Twój kod może złapać przez `pcall`; odpowiedź może trwać do 5 minut, a zablokowanie aplikacji, wyłączenie rozszerzenia lub otwarcie innego notatnika kończy zapytanie. Obrazków nie da się jeszcze wysłać: zapytanie z `images` to błąd. Wersja przeglądarkowa nie pyta żadnego modelu. Więcej na stronie [[AI]].

`brulion.aiModel()` mówi, który to model — `{ provider, model, name, onDevice, small, trained, … }` albo `nil`, gdy żaden nie jest ustawiony — żeby kod mógł prosić mały model na urządzeniu o mniej: `local m = brulion.aiModel(); if m and m.onDevice then … end`.

## Aplikacja
`brulion.app` to sam Brulion: to, co pokazuje, jego polecenia, ustawienia tego urządzenia i notatnika, kolory, górny pasek, pasek stanu i menu. Czytanie nie wymaga niczego; zmienianie wymaga uprawnienia `aplikacja` (`uprawnienia: [aplikacja]`). Zmienia się aplikacja na tym urządzeniu — tak jak przy ustawieniach zmienianych ręcznie — a to, co rozszerzenie dodało do aplikacji, znika, gdy je wyłączysz.

| Funkcja | Co robi |
|---|---|
| `brulion.app.state()` | co jest na ekranie: `view` (`"journals"`, `"page"`, `"calendar"` …), `page`, `date`, `dark`, `touch`, `narrow`, `width`, `height`, `platform`, `language` |
| `brulion.app.commands()` | polecenia palety, każde `{ id, title, shortcut, enabled }` |
| `brulion.app.run(id)` | uruchamia jedno z nich: `brulion.app.run("go.calendar")`, `brulion.app.run("theme.toggle")` |
| `brulion.app.settings()` | ustawienia, które rozszerzenie może zmienić, z wartościami i tym, co przyjmują: tego urządzenia (`scope = "device"`), potem własne ustawienia notatnika (`scope = "notebook"`, zapisane w `.brulion/config.json` i synchronizowane: `journalsFolder`, `journalFileFormat`, `journalTemplate`, `templatesFolder`, `newPagesFolder`, `weekStartsOn`, `defaultReminderTime`, fiszkowe `flashcards.tags`, `flashcards.clozeBold` …, `themePage`) |
| `brulion.app.get(klucz)`, `brulion.app.set(klucz, wartość)` | jedno ustawienie: `brulion.app.set("density", "compact")`, `brulion.app.set("focusMode", true)`, `brulion.app.set("editorFontSize", 18)`; ustawienia notatnika dla każdego jego urządzenia: `brulion.app.set("journalsFolder", "Dziennik")`, `brulion.app.set("weekStartsOn", "sunday")`, `brulion.app.set("themePage", "Motywy/Sepia.md")`; `brulion-cli extension run` czyta tylko ustawienia notatnika (`brulion.app.get("journalsFolder")`) |
| `brulion.app.navigate(widok)` | pokazuje widok: `"calendar"`, `"tasks"`, `{ view = "tasks", query = "status:open" }` |
| `brulion.app.open(strona, { line = 12, side = true })` | otwiera stronę, w danym wierszu, w panelu bocznym |
| `brulion.app.back()` | wraca |
| `brulion.app.toast(tekst, { tone = "success", button = { label = "Cofnij", command = "cofnij" } })` | komunikat, z przyciskiem uruchamiającym jedno z poleceń rozszerzenia |
| `brulion.app.theme({ … })` | kolory, zaokrąglenia i czcionki Brulionu, dopóki rozszerzenie działa (niżej) |
| `brulion.app.contribute(miejsce, element)` | dodaje przycisk albo pozycję w aplikacji (niżej) |
| `brulion.app.remove(miejsce, id)`, `brulion.app.contributions()` | zabiera jeden; wypisuje elementy wszystkich rozszerzeń |
| `brulion.app.inputRule({ match = "->", replace = "→" })`, `brulion.app.inputRules()` | tekst zamieniany w trakcie pisania (niżej); reguły wszystkich rozszerzeń |
| `brulion.app.tagStyle({ tag = "pilne", tint = "danger" })`, `brulion.app.tagStyles()` | bloki z tagiem w kolorze (niżej); style wszystkich rozszerzeń |
| `brulion.app.replaceView("tasks", "tablica")`, `brulion.app.replacedViews()` | jeden z Twoich widoków w miejscu wbudowanego (niżej); zamiany wszystkich rozszerzeń |
| `brulion.app.decorate(opis)`, `brulion.app.decorators(slot)` | owija lub dostosowuje miejsce (`page.header`, `page.footer`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer`, `agents.mentionProvider` lub wbudowany widok) z użyciem elementów `brulion.ui` i `brulion.ui.builtinSlot`; wypisuje aktywne dekoratory |

Przechodzenie (`navigate`, `open`, `back`, `run`) i komunikaty dzieją się po wywołaniu — w poleceniach, akcjach i reakcjach, nie podczas wczytywania strony. Reakcja `"route"` uruchamia się, gdy ekran pokazuje coś innego: `e.view`, `e.page`, `e.date`.

**Kolory.** `brulion.app.theme` przyjmuje nazwy tokenów wyglądu Brulionu: `bg`, `bgElevated`, `bgSunken` (powierzchnie), `fg`, `fgMuted` (tekst), `accent`, `link`, `tagFg`, `border`, `selection`, `mark` (wyróżnienia), `danger`, `warning`, `success` i inne, zaokrąglenia `radius`, `radiusSm`, `radiusLg`, odstępy między elementami `space` (od 3 do 6, zwykle 4) oraz czcionki `fontUi`, `fontSans`, `fontSerif`, `fontMono`. Kolor to `"#rrggbb"`; kolory jednego trybu idą do `dark = { … }` albo `light = { … }`. Literówka w nazwie to błąd, który podaje właściwą nazwę. Te same nazwy, jako zwykłe wiersze bloku `theme`, tworzą stronę motywu, która nie potrzebuje żadnego kodu ([[Pierwsze kroki#Motywy|Motywy]]); kolory rozszerzenia kładą się na nią.

```luau
-- Sepia: strony w kolorze papieru w jasnym trybie, morski akcent, łagodniejsze rogi.
brulion.app.theme({
    accent = "#1f8a80",
    radius = 9,
    light = { bg = "#f4ecd8", bgElevated = "#fbf5e6", bgSunken = "#ebe1c8", fg = "#3b2f20" },
    dark = { bg = "#14110c" },
})
```

**Przyciski, pozycje i dekoratory miejsc.** `brulion.app.contribute(miejsce, element)` dodaje element w jednym z piętnastu miejsc: `"toolbar"` (przycisk górnego paska), `"statusbar"` (tekst na dole okna), `"sidebar"` (pozycja paska bocznego), `"pageMenu"` (menu strony), `"blockMenu"` (menu bloku), `"slash"` (menu `/`), `"tabMenu"` (menu karty), `"folderMenu"` (menu wiersza w drzewie folderów), `"bottomNav"` (przycisk dolnej nawigacji telefonu), `"keyboardToolbar"` (przycisk paska edycji nad klawiaturą telefonu), `"share"` (akcja okien udostępniania), `"page.header"` (przy nagłówku strony), `"page.footer"` (w stopce strony na komputerze i telefonie), `"agents.composer.controls"` (w pasku kontrolek pola wpisywania w Agentach) oraz `"agents.composer.below"` (pod polem wpisywania w Agentach). Element ma `id`, `label`, `icon` i mówi, co robi: `command` (jedno z poleceń rozszerzenia), `view`, `page`, `run` (polecenie palety) albo, w menu `/`, `insert` (tekst do wpisania). To samo `id` jeszcze raz zastępuje element — tekst paska stanu, który coś liczy, po prostu dodaje się od nowa. Etykieta to twój tekst: Brulion jej nie tłumaczy.

`brulion.app.decorate(opis)` rejestruje typowany dekorator miejsca w pięciu trybach (`single`, `list`, `keyed`, `chain`, `wrap`) — w tym dla `page.header`, `page.footer`, `agents.composer.below`, `agents.toolCard` (według nazwy narzędzia), `note.blockRenderer` (według własnego języka bloku kodu, bez nadpisywania wbudowanych `calc`, `dataview`, `mermaid`, `chart`, `base` i `view`), `agents.mentionProvider` (podpowiedzi `@` w Agentach) oraz wbudowanych widoków. Dekoratory `wrap` wstawiają wbudowany interfejs przez `brulion.ui.builtinSlot` do 4 poziomów w głąb i automatycznie wracają do wbudowanego widoku w razie błędu wtyczki; Ustawienia i Rozszerzenia są chronione i nigdy nie mogą zostać owinięte ani zastąpione.

To, co dostaje polecenie, zależy od miejsca, w którym je wybrano: stronę karty jako `ctx.page`; w drzewie folderów ścieżkę wiersza jako `ctx.path`, a folder jako `ctx.folder` albo stronę jako `ctx.page`; na pasku nad klawiaturą edytowany blok, `ctx.block`, i to, co jest w nim zaznaczone, `ctx.selection`; w oknie udostępniania to, co udostępniono, `ctx.shared` — `text`, `title`, `incoming` (`true`, gdy inna aplikacja udostępniła to Brulionowi, `false` dla strony udostępnianej z „Eksportuj stronę” Bruliona) i, dla plików, `files`. Akcja udostępniania tylko uruchamia polecenie i przejmuje to, co udostępniono: Brulion sam niczego wtedy nie zapisuje. Dolna nawigacja i pasek nad klawiaturą pokazują same ikony, więc ich przyciski potrzebują `icon`. W dolnej nawigacji jest miejsce na 2 przyciski wszystkich rozszerzeń — stają za jej widokami i nigdy nie zajmują miejsca żadnego z nich —, na pasku nad klawiaturą na 4 przyciski jednego rozszerzenia (8 w sumie), akcji udostępniania może być 4 (8 w sumie), w `page.header` i `page.footer` po 4 na rozszerzenie (12 w sumie), w `agents.composer.controls` po 2 (6 w sumie), a w `agents.composer.below` po 2 (4 w sumie); każde inne miejsce mieści 16 elementów rozszerzenia.

```luau
-- Dzisiejsze otwarte zadania na pasku stanu, zawsze aktualne, i pozycja `/` na spotkanie.
local function policz()
    local termin = brulion.query("type:tasks status:open due:<=today", 1).total
    brulion.app.contribute("statusbar", {
        id = "termin",
        label = if termin == 0 then "Nic na dziś" else `Na dziś: {termin}`,
        icon = "calendar-check",
        run = "go.tasks",
    })
end

policz()
brulion.on("change", function(e)
    policz()
end)

brulion.app.contribute("slash", {
    id = "spotkanie",
    label = "Notatka ze spotkania",
    insert = "## Spotkanie\n- Kto:\n- Ustalenia:\n- [ ] Następny krok",
})
```

```luau
-- To, co udostępniono, zapisane jako zakładka, i przycisk nad klawiaturą telefonu, który
-- oznacza edytowany blok jako ważny.
brulion.command("zakladka", function(ctx)
    if not ctx.shared then
        return
    end
    brulion.appendToPage("Zakładki", `- {ctx.shared.title}: {ctx.shared.text:sub(1, 200)}`)
    return "Zapisano zakładkę"
end, { palette = false })

brulion.command("wazne", function(ctx)
    if ctx.block then
        brulion.setProperty(ctx.block.ref, "priorytet", "wysoki")
    end
end, { palette = false })

brulion.app.contribute("share", { id = "zakladka", label = "Zakładka", icon = "bookmark", command = "zakladka" })
brulion.app.contribute("keyboardToolbar", { id = "wazne", label = "Ważne", icon = "flag", command = "wazne" })
```

**W trakcie pisania.** `brulion.app.inputRule({ match, replace })` zamienia tekst w chwili, gdy go wpisujesz: `->` staje się `→`, gdy wpiszesz `>`. Jedno Ctrl+Z przywraca to, co wpisałeś. Z `word = true` zamieniane jest tylko całe słowo, gdy wpiszesz po nim spację albo znak interpunkcyjny. Działa też w trybie źródła. Nic nie jest zamieniane w kodzie, wzorach, celach linków, adresach stron ani we frontmatterze, ani przy wklejaniu. Brulion nie ma własnych reguł — rozszerzenie deklaruje te, których chcesz — a `brulion.app.remove("inputRule", "->")` zabiera jedną z nich.

```luau
-- Strzałki i półpauzy w trakcie pisania oraz poprawione słowo.
brulion.app.inputRule({ match = "->", replace = "→" })
brulion.app.inputRule({ match = "<-", replace = "←" })
brulion.app.inputRule({ match = "--", replace = "–" })
brulion.app.inputRule({ match = "...", replace = "…" })
brulion.app.inputRule({ match = "zolw", replace = "żółw", word = true })
```

**Bloki według tagu.** `brulion.app.tagStyle({ tag, tint })` rysuje każdy blok z tym tagiem na kolorowym tle z paskiem przy lewej krawędzi. `tint` to jeden z kolorów motywu — `"accent"`, `"success"`, `"danger"`, `"warning"`, `"info"`, `"neutral"`, które dopasowują się do jasnego i ciemnego trybu — albo kolor `"#rrggbb"`. `fill = false` zostawia sam pasek, `bar = false` samo tło. Styl tagu `projekt` koloruje też `#projekt/dom`. Eksport do HTML, PDF i Worda też pokazuje te kolory (PDF i Word: tło).

```luau
-- Pilne bloki na czerwono, czekające z bursztynowym paskiem.
brulion.app.tagStyle({ tag = "pilne", tint = "danger" })
brulion.app.tagStyle({ tag = "czeka", tint = "warning", fill = false })
brulion.app.tagStyle({ tag = "pomysł", tint = "#8e6cd8" })
```

**Własny widok zamiast wbudowanego.** `brulion.app.replaceView("tasks", "tablica")` pokazuje Twój widok `tablica` wszędzie tam, gdzie byłyby Zadania — z dolnej nawigacji, paska ikon, linku. Zastąpić można: `"journals"`, `"tasks"`, `"calendar"`, `"habits"`, `"graph"`, `"allPages"`, `"tags"`, `"search"`. Widok dostaje parametry trasy (`query` linku do Zadań), a w nagłówku ma **Wbudowany widok**, który otwiera widok aplikacji. Po wyłączeniu rozszerzenia wraca widok wbudowany.

```luau
-- Zadania jako własna tablica.
brulion.view("tablica", function(params)
    return brulion.ui.heading(`Otwarte zadania: {brulion.query("type:tasks status:open").total}`)
end, nil, { label = "Tablica" })
brulion.app.replaceView("tasks", "tablica")
```

Agent AI, z którym pracujesz, może zrobić to wszystko od razu w działającej aplikacji, bez strony — a Ty możesz to cofnąć w menu **Na żywo** na górnym pasku. Zobacz [[Rozszerzenia]] i opis dla programistów.

## Luau w skrócie
- Teksty łączy `..`, można je też pisać w odwrotnych apostrofach z klamrami: `` `{n} stron` ``. Lista to `{ "a", "b" }` i liczy się od 1; `#lista` to jej długość; `for i, element in lista do … end` przechodzi po niej.
- `local` tworzy zmienną, `function … end` funkcję, `--` zaczyna komentarz, `~=` znaczy „różne”, `nil` znaczy „nic”.
- Nazwy zmiennych i funkcji pisz bez polskich znaków (`slowa`, nie `słowa`); w tekstach w cudzysłowie polskie znaki są w porządku.
- Tekst liczy bajty, nie litery: `#"żółw"` to 7. Do liter użyj `utf8.len(tekst)`, do porównywania `brulion.fold`, do sortowania `brulion.sorted`.
- Liczbę pisze się z kropką: `82.5`. Pokazuj ją przez `brulion.formatNumber`.
- `brulion.now()` to bieżąca data z godziną, `os.date("%H:%M")` sama godzina.
- Nie ma plików, sieci ani innych programów: jest tylko `brulion`.

## Limity
Jedno wywołanie w aplikacji może trwać 5 sekund (2 sekundy w konsoli Luau; czas, w którym odpowiadasz na pytanie, się nie liczy) — makro ćwierć sekundy, zmienna szablonu sekundę —, a wszystkie rozszerzenia razem mają 64 MB pamięci; po przekroczeniu wywołanie zostaje zatrzymane, a reszta działa dalej. Widok pokazuje do 2000 wierszy, wiersz `row` do 24 kontrolek; `brulion.blocks` daje do 20 000 bloków; jedno pytanie do modelu ma do 200 000 znaków. Makro pokazuje najwyżej 400 znaków; makra jednej strony mają razem 2 sekundy. Tekst pytania pokazuje do 10 000 znaków, `brulion.choose` do 500 opcji, `brulion.form` do 50 pól; etykieta timera 100 znaków; tekst powiadomienia 1000 znaków, 10 na godzinę od jednego rozszerzenia; ustawienia rozszerzenia 64 KB; `brulion.require` sięga do 16 stron w głąb.

## Błędy
Komunikaty silnika są po angielsku:

| Komunikat | Co znaczy |
|---|---|
| `permission denied: write` | strona nie ma `uprawnienia: [zapis]` we właściwościach |
| `permission denied: ai` | to samo dla `ai` |
| `stale: the block changed since it was read` | wiersz nie jest już tym, co kod przeczytał: przeczytaj go jeszcze raz |
| `not a block reference` | `brulion.replaceBlock` (albo `brulion.insertBlock`, `brulion.removeBlock`, `brulion.setTask`, `brulion.setProperty`) dostało coś, co nie jest `ref` bloku: podaj `ref` takie, jakie dało `brulion.blocks`, `brulion.query`, `brulion.search` albo `ctx.block` |
| `the task status must be one character` | `brulion.setTask` albo `brulion.replaceBlock` dostało `"zrobione"`: napisz `"x"` |
| `cannot set the property` | nazwa właściwości może mieć tylko litery, cyfry, `-` i `_` |
| `must be one line` | wiersz bloku albo wartość właściwości ma w sobie podział wiersza |
| `attempt to index nil` | czegoś nie było: strony, która nie istnieje, zadania w bloku, który nim nie jest, `ctx.block` poza blokiem |
| `argument 1 must be a string` | funkcja dostała coś innego, niż przyjmuje; liczba mówi, który to argument |
| `invalid date` | data nie jest zapisana jak `2026-11-13` albo nie ma takiego dnia |
| `the query needs a page, a tag or a prop` | `brulion.blocks` nie dostało ani strony, ani tagu, ani właściwości |
| `argument 1 must be a table` | `brulion.pages("projekt")`: napisz `brulion.pages({ tag = "projekt" })` |
| `the view "…" returned nothing` | funkcja widoku skończyła się, nie zwracając tego, co pokazać |
| `Widok nie może czekać na pytanie ani na AI` | funkcja widoku o coś zapytała: pytaj w poleceniu albo w akcji |
| `a hook cannot ask a question` | zapytała reakcja |
| `cannot wait for an answer here` | pytanie albo `brulion.ai` wewnątrz funkcji, którą wywołuje `table.sort` albo `string.gsub` |
| `an extension cannot ask a question while it loads` | pytanie poza funkcją: pytaj wewnątrz polecenia |
| `brulion.require: … waits for approval on this device` | wspólny kod zmienił się gdzie indziej albo jest nowy: zatwierdź jego stronę |
| `brulion.require: no page named …`, `… is no extension page` | strony, której kod ma być użyty, nie ma albo nie ma tagu `rozszerzenie` |
| `brulion.require: a cycle` | dwie strony wymagają siebie nawzajem |
| `brulion.setSetting: "…" is a number` | wartość innego rodzaju niż jej ustawienie |
| `brulion.choose: at most 500 options` | za dużo opcji na jedno pytanie: pytaj po kawałku |
| `timeout: the extension ran too long` | jedno wywołanie trwało za długo (5 sekund w aplikacji, 2 sekundy w konsoli) |
| `a macro or a template variable cannot change notes` (albo `… settings or timers`) | makro albo zmienna szablonu zapisywały, zmieniały ustawienie albo uruchamiały timer: rób to w poleceniu albo akcji |
| `a macro returns a text, a number, brulion.ui.text, brulion.ui.link or a list of them` | makro zwróciło coś, czego nie da się pokazać |

`pcall` łapie błąd, więc kod może działać dalej: `local ok, komunikat = pcall(brulion.write, nazwa, tekst)`. `error("…", 0)` zatrzymuje polecenie z Twoim własnym komunikatem.

## Co działa w aplikacji i znane braki

Część funkcji opisanych powyżej nie jest jeszcze podłączona w obecnej aplikacji desktopowej (działają w silniku rozszerzeń albo w linii poleceń i czekają na kolejne aktualizacje):

* **Nowy dzień** — reakcja `"day"` działa, ale nie obejmuje jej jeszcze żadne automatyczne sprawdzenie aplikacji.
* **Timery i powiadomienia** — `brulion.timer`, `brulion.stopTimer` i `brulion.notify` działają w aplikacji desktopowej (pasek odliczania pod górnym paskiem w każdym widoku, przycisk zatrzymania, przetrwanie po restarcie, powiadomienie po zakończeniu i reakcja `"timer"`, limit oraz link do strony). `brulion.timer.list`, `brulion.ui.timerBanner`, `brulion.ui.grid`, `brulion.ui.mutedText` i `brulion.ui.styledText` nie mają jeszcze osobnych automatycznych testów desktopowych.
* **Miejsca w interfejsie: kontekst, telefon i udostępnianie** — wszystkie piętnaście miejsc wkładu i typowane dekoratory miejsc (`brulion.app.decorate`, `brulion.app.decorators` oraz `brulion.ui.builtinSlot` w trybach `single`, `list`, `keyed`, `chain` i `wrap`, w tym `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer` i `agents.mentionProvider`) działają w aplikacji desktopowej, pozycja z `run` uruchamia to polecenie palety, a sugerowany `key` działa, dopóki nic innego go nie ma, i jest na liście w Ustawienia → Skróty klawiszowe. W aplikacji na komputer i Androida polecenie uruchomione z elementu wciąż dostaje tylko stronę, na której go użyto (`ctx.page`): `ctx.block`, `ctx.selection`, `ctx.path`, `ctx.folder` i `ctx.shared` docierają tylko do poleceń uruchamianych przez wersję przeglądarkową. `bottomNav` i `keyboardToolbar` nie są jeszcze sprawdzane automatycznym testem aplikacji na szerokości telefonu, a `share` na Androidzie; udostępnienie plików przekazuje tylko ich tekst (bez `ctx.shared.files`), a cel udostępniania przeglądarki i „Otwórz za pomocą” nie pokazują akcji udostępniania.
* **Makra, zmienne szablonów, bloki widoków i panele boczne** — makra wtyczek pokazują obliczone wartości (oraz błędy lub brak zatwierdzenia), zmienne szablonów rozwijają się w szablonach, bloki widoków rozszerzeń renderują swoje widoki, a widoki panelu bocznego pojawiają się w Inspektorze. Nie obejmuje ich jeszcze żadne automatyczne sprawdzenie aplikacji desktopowej.
* **Reguły wpisywania, kolory tagów i zastępowanie widoków** — `brulion.app.inputRule` (obok 9 wbudowanych reguł wpisywania), `brulion.app.tagStyle` (w edytorze, podglądzie i eksporcie pojedynczej strony), `brulion.app.replaceView("journals", ...)` oraz parametry zastąpionych widoków działają w aplikacji desktopowej.
* **Inne brakujące funkcje w aplikacji** — obsługa skryptów Luau została usunięta; wtyczki działają jako moduły WebAssembly (Blood lub Rust). Tworzenie nowej wtyczki z palety poleceń, kopiowanie wtyczki do innego notatnika, partnerzy czatu (`chat = true`) i ustawienia własnych wtyczek użytkownika nie są jeszcze dostępne w aplikacji desktopowej. `brulion.checkExtension` nie ma jeszcze osobnego automatycznego testu desktopowego.
* **Linia statusu (`brulion.status`)** — tekst statusu wysyłany przez rozszerzenie jest obecnie ignorowany w aplikacji desktopowej.
