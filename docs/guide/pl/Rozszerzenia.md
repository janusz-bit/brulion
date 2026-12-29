---
tags: [dokumentacja]
aliases: [Rozszerzenie, Luau, Konsola Luau, Skrypty]
brulion: document
---
# Rozszerzenia

Brulion potrafi uruchamiać kod, który mieszka w Twoim notatniku — tak jak Emacs wykonuje plik startowy, a TiddlyWiki trzyma własny kod w tiddlerach. **Rozszerzenie** to strona z tagiem `rozszerzenie` (albo `extension`): kod w jej blokach `luau` dodaje polecenia do palety, własne widoki — osobno, na stronie albo w panelu bocznym —, makra pokazujące wartość w tekście dowolnej notatki, zmienne do szablonów i reakcje na zapis i zmiany. Bloki kodu mają kolory składni Luau. Językiem jest Luau, mały i szybki Lua z typami; kod czyta i zapisuje tylko otwarty notatnik, z limitem czasu i pamięci, i nigdy nie sięga do plików, sieci ani innych programów.

Wbudowane [[Nawyki]], [[Siłownia]], [[Fiszki]] oraz [[AI|Asystent AI]] działają jako wbudowane wtyczki WebAssembly korzystające z tego samego API `brulion`: **Ustawienia → Rozszerzenia** włączają i wyłączają każdą z nich (asystenta: **Ustawienia → AI**), a ich kod możesz nadpisać stroną rozszerzenia w notatniku (niżej).

Ta strona pokazuje, jak zacząć. [[API rozszerzeń]] wymienia wszystko, co kod może wywołać, a [[Przepisy na rozszerzenia]] to gotowe kawałki do skopiowania.

## Pierwsze rozszerzenie
**Ustawienia → Rozszerzenia → Nowe rozszerzenie** (albo **Nowe rozszerzenie** w palecie, Ctrl+K) zapisuje w folderze `Rozszerzenia` stronę z przykładem i ją otwiera:

````markdown
---
tags: [rozszerzenie]
opis: Moje pierwsze rozszerzenie.
---
```luau
brulion.command("powitanie", function(ctx)
    return "Dzień dobry! Dziś jest " .. brulion.today()
end, { label = "Powitanie" })
```
````

Otwórz paletę i uruchom **Powitanie**: tekst, który zwraca funkcja, pojawi się na dole jako komunikat. Zmień kod, a strona sama się zapisze — Brulion **od razu** wczyta go od nowa. Wszystko wokół bloków kodu (nagłówki, notatki, przykłady w innych językach) to dokumentacja dla Ciebie.

## Jak to działa
Kod strony wykonuje się raz, przy wczytaniu, od góry do dołu, i mówi, co rozszerzenie ma: `brulion.command` — polecenie, `brulion.view` — widok, `brulion.on` — reakcję. Potem Brulion wywołuje te funkcje: polecenie, gdy je wybierzesz, widok, gdy jest na ekranie. Wszystko, co kod może zrobić z notatnikiem, jest w jednej tabeli `brulion`: `brulion.today()`, `brulion.pages()`, `brulion.read("Dom")`, `brulion.query("type:tasks status:open")` i reszta z [[API rozszerzeń]].

Zmienne żyją tylko do następnego zapisu strony albo do zamknięcia Brulionu. To, co ma zostać, trzymaj w notatkach.

## Polecenie o stronie na ekranie
Polecenie dostaje `ctx`: `ctx.page` to nazwa strony na ekranie (pusty tekst, gdy żadnej nie ma). To, co funkcja zwróci, pojawia się jako komunikat.

```luau
brulion.command("policz-slowa", function(ctx)
    if ctx.page == "" then
        return "Najpierw otwórz stronę."
    end
    local slowa = 0
    for _ in (brulion.read(ctx.page) or ""):gmatch("%S+") do
        slowa += 1
    end
    return `{ctx.page}: {slowa} słów`
end, { label = "Policz słowa tej strony" })
```

Z `block = true` po etykiecie polecenie działa na bloku pod kursorem: `ctx.block` ma jego tekst, stan zadania i `ref`, dzięki któremu kod może go zmienić, a paleta pokazuje polecenie tylko wtedy, gdy jesteś w notatce.

## Pytania i zmiany
`brulion.ask("…")` prosi Cię o wiersz tekstu, `brulion.choose("…", { "A", "B" })` pokazuje listę do wyboru, `brulion.form` pyta o kilka rzeczy naraz — liczby z − i +, wiersze tekstu. Żeby zmieniać notatki, strona potrzebuje uprawnienia `zapis`:

````markdown
---
tags: [rozszerzenie]
uprawnienia: [zapis]
---
```luau
brulion.command("notatka", function(ctx)
    local tekst = brulion.ask("Co zanotować?")
    if tekst == "" then
        return nil
    end
    brulion.appendToJournal(brulion.today(), "- " .. os.date("%H:%M") .. " " .. tekst)
    return "Zanotowano w dzisiejszym dzienniku"
end, { label = "Notatka z godziną" })
```
````

`brulion.appendToJournal` dopisuje do notatki dnia, a `brulion.appendToPage` do dowolnej strony, `brulion.write` tworzy albo zastępuje stronę, `brulion.replaceBlock` zmienia jeden wiersz, a `brulion.insertBlock`, `brulion.removeBlock`, `brulion.setTask` i `brulion.setProperty` dodają blok, usuwają go, odhaczają albo nadają mu właściwość — i każda z nich odmawia, gdy wiersz zmienił się, odkąd kod go przeczytał, więc synchronizacja, która przyjdzie w trakcie, nigdy nie zostanie nadpisana.

## Gdy coś nie działa
Błąd wskazuje **wiersz strony**: w rogu strony pojawia się „Błąd w wierszu 14: …” z przyciskiem do tego wiersza, to samo pokazują **Ustawienia → Rozszerzenia** i **konsola Luau**. Dopóki piszesz, działa wersja sprzed błędu — niedokończony kod nigdy nie zabiera działającego rozszerzenia. `print(…)` pisze do konsoli Luau: to najszybszy sposób, żeby zobaczyć, co kod ma w ręku. Na komputerze i na Androidzie Brulion przy każdym zapisie czyta też **typy** kodu: funkcja, której nie ma (`brulion.raed`), nazwa, której nigdy nie zdefiniowałeś, wywołanie ze zbyt wieloma argumentami pojawiają się jako ostrzeżenie z numerem wiersza w rogu strony („działa · 1 ostrzeżenie o typach, wiersz 14: …”) — zanim ten wiersz w ogóle się wykona. Ostrzeżenie nigdy nie zatrzymuje kodu. `--!strict` w pierwszym wierszu kodu sprawdza też Twoje adnotacje typów. Komunikaty, które możesz spotkać, objaśnia [[API rozszerzeń#Błędy]].

## Kod z innych urządzeń
Strony przychodzą zewsząd: z synchronizacji, importu, wspólnego folderu. Dlatego kod strony działa na urządzeniu dopiero wtedy, gdy go tam **zatwierdzisz**: róg strony mówi „nowe albo zmienione gdzie indziej — przeczytaj i uruchom” z przyciskiem **Przeczytaj i uruchom**, tak samo **Ustawienia → Rozszerzenia**. Ten przycisk najpierw pokazuje kod: co się zmieniło, odkąd zatwierdziłeś go na tym urządzeniu — wiersze dodane na zielono, usunięte na czerwono —, albo cały, gdy jest tu nowy, co może robić i o co prosi, czego wcześniej nie miał. **Uruchom tę wersję** zatwierdza dokładnie to, co przeczytałeś: jeśli synchronizacja zmieni kod w trakcie czytania, nic nie zostaje zatwierdzone, a okno o tym mówi i na Twoją prośbę pokazuje nową wersję. Zatwierdzenie obejmuje całą treść strony (również tekst wokół kodu), więc edycja strony w zwykłym edytorze notatek — tak jak zmiana z synchronizacji, importu czy innego programu — wymaga ponownego zatwierdzenia przed uruchomieniem nowej wersji; zapis w edytorze źródła rozszerzenia od razu zapisuje zatwierdzenie na tym urządzeniu.

Co rozszerzenie może robić poza czytaniem, jest zapisane na jego stronie:

```markdown
---
tags: [rozszerzenie]
uprawnienia: [zapis]
---
```

`zapis` (`write`) pozwala zmieniać notatki, `ai` — pytać model AI (zobacz [[AI]]), `aplikacja` (`app`) — zmieniać sam Brulion: jego ustawienia, kolory, górny pasek i menu (zobacz [[API rozszerzeń]], „Aplikacja”). Zatwierdzenie strony zatwierdza jej uprawnienia; prośba o więcej wymaga zatwierdzenia od nowa.

## Konsola Luau
**Konsola Luau** w palecie wykonuje po jednym wierszu Luau z API notatnika: `brulion.today()`, `#brulion.pages({})` (ile stron), `brulion.blocks({ tag = "projekt" })`. Wartość pojawia się poniżej; zmienne zostają na następny wiersz; ↑ i ↓ przywołują to, co już wpisałeś. Trafia tam też wszystko, co rozszerzenia wypisują przez `print()`, razem z ich błędami. **Uruchom blok Luau** (paleta, kursor w bloku `luau` dowolnej strony) wykonuje ten blok i pokazuje wynik w komunikacie.

Działa to także w tej dokumentacji: ustaw kursor w kodzie „Policz słowa tej strony” powyżej i wybierz **Uruchom blok Luau** — polecenie będzie w palecie do ponownego wczytania rozszerzeń. Tak samo wypróbujesz przykłady ze stron [[API rozszerzeń]] i [[Przepisy na rozszerzenia]].

## Widoki i reakcje
Widok to funkcja, która zwraca, co pokazać, złożona z elementów Brulionu (`brulion.ui.heading`, `text`, `link`, `button`, `check`, `stepper`, `menu`, `card`, `month`, `table`, `chart`); z etykietą (`label`) jest w palecie:

```luau
brulion.view("projekty", function(params)
    local linki = {}
    for _, nazwa in brulion.pages({ tag = "projekt" }) do
        table.insert(linki, brulion.ui.link(nazwa))
    end
    return brulion.ui.column({ brulion.ui.heading("Projekty"), brulion.ui.column(linki) })
end, nil, { label = "Projekty" })
```

Reakcja działa, gdy coś się dzieje: `brulion.on("save", function(e) … end)` po zapisaniu strony na tym urządzeniu (`e.page`), `brulion.on("change", function(e) … end)` po zmianach w notatkach, skądkolwiek przyszły — także od innego rozszerzenia (`e.pages`) —, `"task"`, gdy zadanie zostanie odhaczone, `"journal"`, gdy powstanie notatka dnia, `"open"`, `"day"` i `"timer"` (wszystko w [[API rozszerzeń#Reakcje]]). Reakcja, która ciągle się wywraca, zostaje wyłączona do ponownego wczytania rozszerzenia.

## Ustawienia, skróty i timery
Rozszerzenie może mieć własne **ustawienia** (`brulion.settings`): **Ustawienia → Rozszerzenia** pokazują dla niego przycisk **Ustawienia**, a ustawienia są zapisane na tym urządzeniu. Każde jego polecenie jest w **Ustawieniach → Skróty klawiszowe**, gdzie możesz nadać mu klawisz. A `brulion.timer` uruchamia jego własny timer, który odlicza pod górnym paskiem w każdym widoku i na koniec mówi to, co chce rozszerzenie. Szczegóły są na stronie [[API rozszerzeń]].

## W innym notatniku
Rozszerzenie to strona swojego notatnika. Żeby używać go w innym, **Ustawienia → Rozszerzenia** mają przy nim przycisk kopiowania: wybierz notatnik, a strona trafi tam — razem ze stronami wspólnego kodu, których używa (`brulion.require`) —, zatwierdzona tam na tym urządzeniu. Strona o innej treści zostaje tam zastąpiona dopiero za Twoją zgodą.

## W notatkach: makra, widoki i panele
- **Makro** pokazuje w tekście dowolnej notatki to, co wylicza rozszerzenie, zawsze aktualne: `{{ext:silownia/rekord Przysiad}}` pokazuje najlepszy przysiad, `{{ext:nawyki/seria Czytanie}}` serię nawyku. Wpisz `{{`, żeby wybrać. Makro rozszerzenia, które jeszcze nie działało na tym urządzeniu, pokazuje kłódkę; kliknięcie pyta, czy je uruchomić.
- **Widok na stronie**: blok kodu `view`, którego pierwszy wiersz wskazuje widok — `nawyki/month`, `silownia/today` — rysuje go na stronie i działa tak jak osobno. Menu ukośnika: **Widok: …** wpisuje taki blok.
- **Panel**: widok może być sekcją panelu bocznego przy stronach albo dniach dziennika — [[Nawyki]] pokazują tam odhaczenia dnia.
- **Zmienna szablonu** wypełnia szablon, gdy zostaje użyty: `{{silownia/plan Nogi}}` wpisuje trening z planu.
[[API rozszerzeń]] pokazuje, jak je pisać.

## Napisane przez AI
Poproś o nie [[AI|Asystenta AI]] — w nowej rozmowie czatu z AI (✨ → **Nowa rozmowa**): „polecenie, które policzy słowa dzisiejszej notatki”. Asystent przeczyta, jak się pisze rozszerzenia, wypróbuje kod na Twoich notatkach, niczego nie zmieniając, i za Twoją zgodą zapisze stronę w **Rozszerzenia/**. Agent, np. Claude Code, zrobi to samo przez [[Wiersz poleceń i agenci AI|wiersz poleceń]]: przeczyta API (`brulion-cli extension docs`), wypróbuje kod (`extension eval`, `extension run` — to, co kod by zapisał, wraca jako różnica) i zapisze stronę (`extension write`). W obu przypadkach kod czeka na Ciebie jak kod z innego urządzenia: przeczytaj stronę i naciśnij **Przeczytaj i uruchom**, gdy zgadzasz się z tym, co robi. Każda późniejsza zmiana AI znowu czeka.

## Kod Siłowni, Nawyków, Fiszek i Asystenta
[[Siłownia]], [[Nawyki]], [[Fiszki]] i [[AI|Asystent AI]] też są rozszerzeniami. **Ustawienia → Rozszerzenia → Kod Siłowni** (albo **Kod nawyków**, **Kod fiszek**, albo pod AI **Kod asystenta**) **→ Edytuj kod** zapisuje źródło na stronie Twojego notatnika (`Rozszerzenia/Siłownia`, `Rozszerzenia/Nawyki`, `Rozszerzenia/Fiszki`, `Rozszerzenia/Asystent AI`), sekcja pod nagłówkiem, i odtąd rozszerzenie działa **z tej strony**: zmień, zapisz i zmiana działa. **Przywróć** przenosi stronę do kosza i znowu działa kod wbudowany.

## Wtyczki WebAssembly (WASM)
Oprócz lekkich skryptów Luau w zwykłych notatkach Brulion obsługuje wtyczki binarne **WebAssembly (WASM)** uruchamiane w czysto rustowym sandboxie `wasmi` (na desktopie, Androidzie, w `brulion-cli` oraz w wersji przeglądarkowej WASM) z tym samym API `brulion` i tym samym drzewem widoków `brulion.ui`. Wszystkie cztery wbudowane moduły (**Siłownia**, **Nawyki**, **Fiszki**, **Asystent AI**) mają swoje wersje skompilowane do WASM.

Własna wtyczka WASM żyje w notatniku **jako notatka Markdown w specjalnym folderze** `Wtyczki/` (albo `Plugins/` / `Erweiterungen/`), zawierająca właściwości (`tags: [plugin, wasm]`, `permissions: [write]`, `sha256`), opcjonalny opis i blok ```` ```wasm+gzip ```` / ```` ```wasm ```` zakodowany w base64 (albo odwołanie `wasm: plik.wasm` do pliku `.wasm` w tym samym folderze).

Jak wygenerować i spakować własną wtyczkę WASM (np. w Ruście z `plugins/brulion-plugin-sdk`, ale też w TinyGo, Zigu, C lub AssemblyScript):

```bash
# 1. Zbuduj wtyczkę dla wasm32-unknown-unknown
cargo build --release --target wasm32-unknown-unknown

# 2. Spakuj plik .wasm do notatki Markdown w folderze Wtyczki/
brulion-cli --vault ~/Notatki wasm pack target/wasm32-unknown-unknown/release/moja_wtyczka.wasm \
  --title "Moja wtyczka" --permissions write

# 3. Sprawdź i przetestuj w sandboxie (dry-run)
brulion-cli --vault ~/Notatki wasm check "Wtyczki/Moja wtyczka.md"
brulion-cli --vault ~/Notatki wasm run "Wtyczki/Moja wtyczka.md" hello
```

Pełna specyfikacja ABI v1 i przykłady w Ruście, TinyGo, Zigu, C i AssemblyScript znajdują się w `docs/WASM-PLUGINS.md`.

## Więcej
- [[API rozszerzeń]] — każda funkcja `brulion`, jak wygląda blok, limity i komunikaty błędów.
- [[Przepisy na rozszerzenia]] — polecenia, widoki i reakcje do skopiowania.
- [[AI]] — `brulion.ai`: pytanie modelu z własnego kodu.
- Dla tych, którzy budują Brulion: `docs/EXTENSIONS.md`, `docs/WASM-PLUGINS.md` i `docs/SYNTAX.md` §13 w kodzie źródłowym.
