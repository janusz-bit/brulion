---
tags: [dokumentacja]
aliases: [API wtyczek, API WASM, ABI v2]
brulion: document
---
# API rozszerzeń

Wszystkie możliwości hosta dostępne dla wtyczki WebAssembly w Brulionie ([[Rozszerzenia|Plugin Kernel ABI v2]], pisanej w **Blood `v0.0.30`** albo w **Ruście** z `brulion-plugin-sdk`) należą do przestrzeni nazw `brulion`. Ta strona dokumentuje wszystkie operacje hosta, elementy UI, miejsca, reakcje, punkty rozszerzeń, limity i błędy; [[Przepisy na rozszerzenia]] pokazują gotowe przykłady w Blood i Ruście.

Aby testować wyrażenia interaktywnie na komputerze (z zainstalowanym kompilatorem Blood), otwórz **Konsolę wtyczek** (Blood Scratch, domyślnie tylko do odczytu) albo uruchom `brulion-cli app eval 'brulion.today()'`. Do bezpiecznego testowania wtyczki offline służą `brulion-cli plugin test <katalog>`, `brulion-cli plugin check <katalog>` i `brulion-cli wasm run <wtyczka> <polecenie>`.

## Konwencje i kontrakt ABI v2
- **Strona** jest wskazywana tak jak w linku: tytułem, aliasem albo ścieżką (`Projekty/Dom`). Dzień dziennika ma postać daty ISO: `2026-11-13`.
- **Data** to tekst ISO (`2026-11-13`), a z godziną `2026-11-13 09:00` (czas lokalny).
- Brak wartości zwraca JSON `null` (np. `brulion.read` nieistniejącej strony). Zły argument, brak uprawnień albo nieaktualny `ref` zwracają błąd hosta (`HOST_STATUS_ERR`, w Rust SDK jako `Err(String)`).
- Wyniki wywołań są kopiami; ich zmiana nie modyfikuje notatek, dopóki nie wywołasz operacji zapisu.
- **Eksporty ABI v2**: `memory`, `brulion_abi_version() -> 2`, `brulion_alloc(len) -> ptr`, `brulion_dealloc(ptr, len)`, `brulion_manifest() -> (ptr, len)`, `brulion_call(req_ptr, req_len) -> (ptr, len)` oraz opcjonalne `brulion_dispose() -> 0`.
- **Importy hosta (lista zero-WASI)**: wyłącznie `brulion.host_call(op_ptr, op_len, args_ptr, args_len) -> (status, len)` oraz `brulion.host_read_result(dst_ptr, dst_len) -> i32`. Jakikolwiek import WASI jest odrzucany.

## Czytanie
Czytanie nie wymaga uprawnień.

| Operacja | Co zwraca |
|---|---|
| `brulion.pages(filtr?)` | nazwy wszystkich stron (w tym dni dziennika) alfabetycznie; filtry `tag`, `prop` (tekst lub lista) albo `paths: true` (ścieżki jak `Projekty/Dom.md`) |
| `brulion.page(nazwa)` | `{ name, path, tags, props, date }` albo `null`, gdy strona nie istnieje |
| `brulion.read(nazwa)` | pełny tekst UTF-8 strony albo `null` |
| `brulion.blocks(filtr)` | bloki wybrane przez `{ page }`, `{ tag }` (opcjonalnie `journal`, `from`, `to`) lub `{ prop }` (z zagnieżdżonym `children`) |
| `brulion.search(tekst, limit?)` | wyniki wyszukiwania pełnotekstowego (domyślnie 20, maks. 200) |
| `brulion.query(tekst, limit?, offset?)` | zapytanie z [[Zapytania]]: `{ total, items }` (domyślnie 50, maks. 1000 na wywołanie; stronicowanie przez `offset`) |
| `brulion.lines(nazwa)` | surowe wiersze `{ text, ref }` do edycji wierszowej albo `null` |
| `brulion.attachments()` | ścieżki załączników (obrazy, PDF-y, audio) względem notatnika |
| `brulion.links()` | rozwiązane linki między notatkami `{ source, target, count }` posortowane po `source`, `target` |
| `brulion.revision()` | rosnący numer zmieniany przy każdej edycji notatnika (do buforowania widoków) |
| `brulion.checkExtension(nazwa, tekst)` | sprawdza starszy tekst strony rozszerzenia; skrypty Luau zwracają `{ ok: false, error: "luau_removed" }` |

`brulion.blocks({ tag })` znajduje bloki z tym tagiem bezpośrednio. `brulion.query("tag:projekt")` obejmuje także podbloki i podtagi typu `#projekt/dom`.

## Blok
`brulion.blocks`, `brulion.search`, `brulion.query` i kontekst polecenia `params.block` opisują blok w ten sam sposób:

| Pole | Znaczenie |
|---|---|
| `text` | pierwszy wiersz bez punktora i pola wyboru (z tagami, datami i linkami) |
| `plain` | czysty tekst bez tagów, dat zadań i nawiasów linków |
| `task` | `" "` otwarte, `"x"` zrobione, `"/"` w toku, `"-"` anulowane, `">"` odłożone albo `null` |
| `page`, `date` | nazwa strony oraz data ISO (dla dziennika) |
| `tags` | tagi bloku małymi literami bez `#` |
| `props` | mapa właściwości bloku (`klucz:: wartość`) |
| `children` | zagnieżdżone bloki podrzędne (`brulion.blocks` i `params.block`) |
| `ref` | odnośnik compare-and-swap wymagany przez zapisy; odrzucany z `stale`, gdy wiersz się zmienił |
| `path`, `line` | ścieżka pliku w notatniku i numer wiersza od 1 |
| `excerpt` | fragment z dopasowaniem (`brulion.search`) |
| `due`, `scheduled`, `start`, `reminder` | daty zadania i przypomnienia (`brulion.query`) |

## Zapisywanie
Aby zmieniać notatki, wtyczka musi zadeklarować `write` w manifeście (`declaredCaps` / `permissions`) oraz we frontmatterze notatki w `Wtyczki/` (`permissions: [write]`) i zostać zatwierdzona na tym urządzeniu. Desktopowa **Konsola wtyczek** (Blood Scratch) jest domyślnie tylko do odczytu, dopóki nie włączysz `--allow-write`.

| Operacja | Co robi |
|---|---|
| `brulion.appendToJournal(data, tekst)` | dopisuje do dziennika dnia (tworzy z szablonu, jeśli brak); błąd na zablokowanym zaszyfrowanym dniu |
| `brulion.appendToPage(nazwa, tekst)` | dopisuje na końcu strony (tworzy stronę, jeśli brak) |
| `brulion.write(nazwa, tekst)` | tworzy albo zastępuje stronę (tworzy foldery); odmawia z `stale:` przy równoczesnej edycji |
| `brulion.replaceBlock(ref, tekst, task?)` | podmienia pierwszy wiersz bloku z zachowaniem wcięcia, punktora i dat; zwraca nowy `ref` |
| `brulion.insertBlock(ref, tekst, where?)` | wstawia wiersze `"after"` (domyślnie), `"before"` albo jako `"child"`; zwraca `ref` pierwszego nowego wiersza |
| `brulion.removeBlock(ref)` | usuwa blok wraz z podblokami |
| `brulion.setTask(ref, status)` | ustawia pole wyboru (`"x"`, `" "`, `"/"`, `"-"`, `">"`) i datę ukończenia; zwraca nowy `ref` |
| `brulion.setProperty(ref, klucz, wartosc)` | ustawia albo usuwa (`null` / `""`) właściwość `klucz:: wartość`; zwraca `ref` |
| `brulion.setProperties(ref, pary)` | ustawia kilka właściwości w jednym zapisie; zwraca `ref` |
| `brulion.replaceLine(ref, tekst)` | podmienia cały surowy wiersz; zwraca nowy `ref` |
| `brulion.insertLine(ref, tekst, where?)` | wstawia surowe wiersze `"after"` lub `"before"`; zwraca pierwszy nowy `ref` |
| `brulion.removeLine(ref)` | usuwa ten jeden wiersz |

## Funkcje pomocnicze

| Operacja | Co zwraca |
|---|---|
| `brulion.today()`, `brulion.now()` | dzisiejsza data (`2026-11-13`) oraz bieżąca data i godzina (`2026-11-13 09:05`) |
| `brulion.daysBetween(a, b)` | liczba dni między dwiema datami ISO |
| `brulion.addDays(data, n)`, `brulion.addMonths(data, n)` | kalendarzowe przesuwanie dat |
| `brulion.weekday(data)`, `brulion.weekStart()` | dzień tygodnia `1` (pon.) … `7` (niedz.) oraz pierwszy dzień tygodnia w notatniku |
| `brulion.weekdayName(n, forma?)`, `brulion.monthName(n, forma?)` | zlokalizowane nazwy (`"full"`, `"short"`, `"of"`, np. `listopada`) |
| `brulion.sorted(lista)` | sortowanie naturalne z polskimi literami (`Rozdział 2` przed `Rozdział 10`) |
| `brulion.fold(tekst)`, `brulion.lower(tekst)` | małe litery bez znaków diakrytycznych (`Żółw` → `zolw`) i z zachowaniem Unicode (`ŻÓŁW` → `żółw`) |
| `brulion.plain(tekst)` | czyste słowa wiersza bez tagów i składni linków |
| `brulion.parseRecurrence(tekst)`, `brulion.parseWeekdays(tekst)` | parsuje reguły powtarzania i listy dni tygodnia (PL/EN/DE) |
| `brulion.formatRecurrence(regula, lang?)` | opisuje regułę powtarzania w języku `"en"`, `"pl"` lub `"de"` |
| `brulion.formatNumber(n, miejsca?)` | liczba sformatowana lokalnie (przecinek dziesiętny w polskim/niemieckim notatniku) |
| `brulion.toUtc(datetime)`, `brulion.fromUtc(tekst)` | przelicza lokalny czas `YYYY-MM-DD HH:mm` na/z UTC |
| `brulion.lang()`, `brulion.uiLang()` | język notatnika i interfejsu (`"en"`, `"pl"`, `"de"`) |
| `brulion.log(tekst)` | dopisuje komunikat do logu Konsoli wtyczek |
| `brulion.status(tekst)` | tymczasowy opis postępu podczas długiej operacji (`""` czyści) |
| `brulion.timer` (`timer.set`), `brulion.stopTimer` (`timer.clear`), `brulion.timer.list` | uruchamia, zatrzymuje i listuje timery wtyczki |
| `brulion.notify(tekst, opcje?)` | wysyła powiadomienie (`{ title?, page? }`), do 10/godz. na wtyczkę |
| `brulion.data(nazwa, klucz?)` | zasoby tylko do odczytu dołączone do wbudowanych wtyczek (`null` w wtyczkach użytkownika) |

## Manifest, polecenia, widoki i akcje
`brulion_manifest()` zwraca obiekt JSON (maks. 64 KiB) zawierający `abiVersion: 2`, `id`, `name`, `version`, `description`, `icon`, `sourceLang` (`"blood"` lub `"rust"`), `requires`, `declaredCaps`, `permissions`, `commands`, `views`, `contributions`, `decorators`, `replaceViews`, `inputRules`, `tagStyles`, `theme`, `hooks`, `middleware`, `middlewarePriority`, `macros`, `variables`, `settings`, `toolsets`, `seams` i osadzoną dokumentację `docs` (`readme`, `readmeMarkdown`, `topics`, `topicMarkdown`).

- **Polecenia** (`kind: "command"`, `name`): deklaracja `{ name, label, block?, palette?, key?, chat? }`. `params` niesie `page`, `block`, `selection`, `folder`, `path`, `shared`, `messages`/`omitted` oraz `args`. Zwrócenie tekstu albo `{ message, tone?, button? }` wyświetla komunikat.
- **Widoki** (`kind: "view"`, `name`) i **Akcje** (`kind: "action"`, `name`, `action`): deklaracja `{ name, label?, icon?, panel?, actions? }`. Funkcja widoku musi być czysta (bez zapisów, pytań i AI). Kontrolki uruchamiają akcje z `args`, po czym widok automatycznie odświeża się z notatek.

| Element UI (`brulion.ui.*`) | Co rysuje |
|---|---|
| `column`, `row`, `card`, `grid` | kolumna, wiersz kontrolek, karta oraz siatka wielokolumnowa |
| `heading`, `text`, `mutedText`, `styledText`, `markdown`, `divider` | nagłówek, akapit / wyciszony / kolorowy tekst z ikoną, renderowany Markdown, linia pozioma |
| `link(page, label?, line?)`, `open(label, view, params?, opts?)`, `run(label, command, opts?)` | link do strony, przejście do widoku wtyczki, uruchomienie polecenia |
| `button(label, action, args?, opts?)`, `menu(items, label?)`, `check`, `stepper` | przyciski akcji (`primary`, `tone`, `icon`, `hint`, `key`), menu kontekstowe, pola wyboru, liczniki −/+ |
| `input`, `select`, `slider`, `date`, `toggle`, `progress` | pole tekstowe (jedno- i wielowierszowe), lista wyboru, suwak, wybór daty, przełącznik, pasek postępu |
| `stats`, `table`, `chart`, `month`, `heatmap`, `pictures`, `empty` | kafelki metryk, tabele, wykresy liniowe/słupkowe, kalendarz miesiąca, mapa ciepła, galeria obrazów, stan pusty |
| `header`, `tabs`, `timerBanner`, `pager` | nagłówek widoku, karty przełączania widoków, pasek aktywnego timera, stronicowanie okresów (`←`/`→`) |
| `builtinSlot(slot, fallback?)` | wewnątrz dekoratora `wrap` osadza wbudowaną zawartość `slot` (do 4 warstw w głąb, z automatycznym powrotem w razie błędu) |

Widoki można też osadzać w notatkach blokiem ```` ```view ```` (`<id-wtyczki>/<nazwa-widoku>`) albo przypinać do panelu bocznego (`panel: "page" | "journal" | "sidebar" | "true"`).

## Makra i zmienne szablonów
- **Makra** (`kind: "macro"`, `name`): wywoływane dla `{{ext:<wtyczka>/<makro> argumenty}}` (`params`: `args`, `text`, `page`, `path`, `date`). Tylko odczyt, limit 250 ms, maks. 400 znaków; zwracają tekst, liczbę lub węzły śródtekstowe (`text`, `link`, `heading`).
- **Zmienne szablonów** (`kind: "variable"`, `name`): wywoływane dla `{{<wtyczka>/<zmienna>}}` podczas rozwijania szablonu (`params.date`). Tylko odczyt, limit 1 s; zwracają Markdown wstawiany jednorazowo.

## Reakcje (hooks)
Zadeklaruj zdarzenia w tablicy `hooks` manifestu i obsłuż `kind: "hook"`, `name: "<zdarzenie>"`:

| Zdarzenie | Kiedy | Dane (`params`) |
|---|---|---|
| `"save"` | zaraz po zapisaniu strony na tym urządzeniu | `page`, `path` |
| `"change"` | po zmianach notatek z dowolnego źródła (zgrupowane) | `pages`, `paths`, `by`, `sources` (`"app"`, `"extension"`, `"sync"`, `"other"`) |
| `"task"` | zmieniono stan zadania | pola bloku oraz `task`, `previous`, `source`, `by` |
| `"journal"` | utworzono nową notatkę dnia | `date`, `page`, `path`, `source`, `by` |
| `"open"` | otwarto notatnik | `date` |
| `"day"` | zmiana doby przy działającym Brulionie | `date`, `previous` |
| `"timer"` | zakończył się timer wtyczki (`late: true` po ponownym otwarciu) | `label`, `seconds`, `late` |
| `"route"` | zmienił się widok lub otwarta strona | `view`, `page`, `path`, `date`, `previous`, `extension`, `name` |

Reakcja nigdy nie słyszy własnych zapisów, ogranicza kaskady między wtyczkami do 4 rund, nie może zadawać pytań i podlega limitom godzinowym. Wersja przeglądarkowa nie uruchamia reakcji.

## Pytania, ustawienia, timery, powiadomienia i AI
- **Pytania interaktywne** (tylko w poleceniach i akcjach; przezroczyste wstrzymanie/wznowienie WASM): `brulion.ask(pytanie)`, `brulion.choose(pytanie, opcje)` (do 500), `brulion.form(tytuł, pola)` (do 50).
- **Ustawienia**: zadeklaruj `settings` w manifeście (lub `brulion.settings`); odczyt i zapis na tym urządzeniu przez `brulion.setting(klucz)` i `brulion.setSetting(klucz, wartosc)` (limit 64 KiB, nie są synchronizowane).
- **Timery i powiadomienia**: `brulion.timer(sekundy, { label?, message? })` (alias `timer.set`), `brulion.stopTimer()` (`timer.clear`), `brulion.timer.list()` oraz `brulion.notify(tekst, { title?, page? })` (maks. 10/godz., 1000 znaków).
- **AI** (wymaga `permissions: [ai]`): `brulion.ai(pytanieLubOpcje)` (obsługuje `prompt`, `system`, `model`, `maxTokens`, `effort`, `thoughts`, `messages`, `tools`; limit 5 min; `images` zwraca obecnie błąd; wyłączone w przeglądarce) oraz `brulion.aiModel()`.

## Aplikacja
`brulion.app.*` odczytuje i dostosowuje samą aplikację Brulion. Odczyt nie wymaga uprawnień; zmiany wymagają `permissions: [app]`. Wszystko, co zarejestruje wtyczka, jest powiązane z jej generacją i automatycznie sprzątane przy wyładowaniu lub przeładowaniu.

| Operacja | Co robi |
|---|---|
| `brulion.app.state()` | bieżący `view`, `page`, `date`, `dark`, `touch`, `narrow`, `width`, `height`, `platform`, `language` |
| `brulion.app.commands()`, `brulion.app.run(id)` | lista i wywołanie poleceń palety (`"go.calendar"`, `"theme.toggle"`) |
| `brulion.app.settings()`, `brulion.app.get(key)`, `brulion.app.set(key, value)` | odczyt i zmiana dozwolonych ustawień urządzenia i notatnika |
| `brulion.app.navigate(view)`, `brulion.app.open(page, opts?)`, `brulion.app.back()` | nawigacja między widokami i otwieranie stron (w panelu bocznym lub w wierszu) |
| `brulion.app.toast(text, opts?)` | komunikat z opcjonalnym kolorem i przyciskiem akcji |
| `brulion.app.theme(tokens)` | nadpisanie tokenów motywu (`bg`, `fg`, `accent`, `radius`, `space`, czcionki, `light`/`dark`) |
| `brulion.app.contribute(slot, item)`, `brulion.app.remove(slot, id)`, `brulion.app.contributions()` | zarządzanie wkładami w 15 miejscach (`toolbar`, `statusbar`, `sidebar`, `pageMenu`, `blockMenu`, `slash`, `tabMenu`, `folderMenu`, `bottomNav`, `keyboardToolbar`, `share`, `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`) |
| `brulion.app.decorate(spec)`, `brulion.app.decorators(slot?)` | rejestracja i odczyt typowanych dekoratorów w 5 trybach (`single`, `list`, `keyed`, `chain`, `wrap`), w tym `agents.toolCard`, `note.blockRenderer` (bez nadpisywania `calc`, `dataview`, `mermaid`, `chart`, `base`, `view`) i `agents.mentionProvider`; `settings` i `extensions` są chronione |
| `brulion.app.inputRule(rule)`, `brulion.app.inputRules()` | reguły zamiany podczas pisania obok 9 wbudowanych reguł typograficznych (`->`, `<-`, `--`, `...` itd.) |
| `brulion.app.tagStyle(style)`, `brulion.app.tagStyles()` | kolorowanie bloków z tagiem kolorami motywu albo `#rrggbb` |
| `brulion.app.replaceView(view, target)`, `brulion.app.replacedViews()` | zastąpienie jednego z `"journals"`, `"tasks"`, `"calendar"`, `"habits"`, `"graph"`, `"allPages"`, `"tags"`, `"search"` własnym widokiem |

## Punkty rozszerzeń (seams), middleware i wspólny kod
- **Punkty rozszerzeń** (manifest `seams` + `toolsets`):
  - `tools` (`kind: "tool"`, `action: toolset_id`, `name: tool_name`) — przełączalne narzędzia agentów (limit wyniku 64 KiB).
  - `prompt-sections` (`kind: "seam"`, `name: "prompt-sections"`) — zwraca `{ title, markdown }` (8 KiB/wtyczkę, 32 KiB/turę, ogrodzone jako dane niezaufane).
  - `importer`, `exporter`, `webhook-trigger` (`kind: "seam"`) — czyste transformacje; host pilnuje zamknięcia w folderze notatnika, limitów base64/rozmiaru i bezpiecznych nazw plików.
- **Ograniczone middleware** (manifest `middleware` + `middlewarePriority`, `kind: "middleware"`): uporządkowany łańcuch `waterfall` (maks. 8 wtyczek, 250 ms i 25M paliwa na krok): `agent/pre-step` (fail-open), `tools/pre-execute` (fail-closed; nigdy nie zatwierdza pytań użytkownika), `tools/post-execute` (fail-open: redakcja/przycinanie) oraz `agent/turn-stopping` (maks. 2 kontynuacje).
- **Współdzielenie kodu**: współdziel logikę w czasie kompilacji przez pakiety Blood lub crate'y Rust, a kolejność uruchamiania deklaruj przez `requires` w manifeście (sprawdzane pod kątem cykli; nie ma dynamicznego `brulion.require`).

## Limity
Domyślne limity na wywołanie: 64 MiB pamięci liniowej, 16 MiB IPC, 64 KiB manifestu, 500M paliwa instrukcji (~5 s na polecenie/widok; 250 ms makro, 1 s zmienna szablonu, 100M paliwa dla seam, 25M / 250 ms dla kroku middleware), maks. głębokość JSON 64. Widok pokazuje do 2000 wierszy i 24 kontrolek w wierszu; `brulion.blocks` do 20 000 bloków; `brulion.ai` do 200 000 znaków; `brulion.choose` do 500 opcji; `brulion.form` do 50 pól; etykieta timera 100 znaków; powiadomienia 1000 znaków i 10/godz.; ustawienia wtyczki 64 KiB.

## Błędy

| Komunikat | Co znaczy |
|---|---|
| `permission denied: write` / `ai` / `app` | notatka wtyczki lub manifest nie ma wymaganego uprawnienia albo czeka na zatwierdzenie |
| `stale: the block changed since it was read` | blok/wiersz zmienił się od czasu odczytu; przeczytaj go ponownie |
| `not a block reference` | podaj `ref` zwrócony przez `blocks`, `query`, `search` lub `params.block` |
| `the task status must be one character` | podaj `" "`, `"x"`, `"/"`, `"-"` albo `">"` |
| `invalid date` | data musi być poprawnym ISO `YYYY-MM-DD` |
| `out of fuel` / `timeout` | wykonanie przekroczyło limit instrukcji albo czasu |
| `zero-WASI violation` / `forbidden import` | moduł `.wasm` importuje funkcje spoza `brulion.host_call` / `brulion.host_read_result` |
| `luau_removed` | starszy kod Luau nie jest już obsługiwany; zbuduj wtyczkę WASM w Blood lub Ruście |
| `blood_toolchain_unavailable` | Blood Scratch na desktopie albo budowanie Blood wymaga zewnętrznego narzędzia `blood` |
| `A view cannot wait for a question or for AI` | wywołuj `ask`/`choose`/`form`/`ai` tylko z poleceń lub akcji widoku, nigdy z renderowania widoku ani reakcji |
| `a macro or a template variable cannot change notes` | makra i zmienne szablonów są wyłącznie do odczytu |

## Co działa w aplikacji i znane braki

Część funkcji opisanych powyżej nie jest jeszcze podłączona w obecnej aplikacji desktopowej (działają w silniku rozszerzeń albo w linii poleceń i czekają na kolejne aktualizacje):

* **Nowy dzień** — reakcja `"day"` działa, ale nie obejmuje jej jeszcze żadne automatyczne sprawdzenie aplikacji.
* **Timery i powiadomienia** — `brulion.timer`, `brulion.stopTimer` i `brulion.notify` działają w aplikacji desktopowej (pasek odliczania pod górnym paskiem w każdym widoku, przycisk zatrzymania, przetrwanie po restarcie, powiadomienie po zakończeniu i reakcja `"timer"`, limit oraz link do strony). `brulion.timer.list`, `brulion.ui.timerBanner`, `brulion.ui.grid`, `brulion.ui.mutedText` i `brulion.ui.styledText` nie mają jeszcze osobnych automatycznych testów desktopowych.
* **Miejsca w interfejsie: kontekst, telefon i udostępnianie** — wszystkie piętnaście miejsc wkładu i typowane dekoratory miejsc (`brulion.app.decorate`, `brulion.app.decorators` oraz `brulion.ui.builtinSlot` w trybach `single`, `list`, `keyed`, `chain` i `wrap`, w tym `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer` i `agents.mentionProvider`) działają w aplikacji desktopowej, pozycja z `run` uruchamia to polecenie palety, a sugerowany `key` działa, dopóki nic innego go nie ma, i jest na liście w Ustawienia → Skróty klawiszowe. W aplikacji na komputer i Androida polecenie uruchomione z elementu wciąż dostaje tylko stronę, na której go użyto (`ctx.page`): `ctx.block`, `ctx.selection`, `ctx.path`, `ctx.folder` i `ctx.shared` docierają tylko do poleceń uruchamianych przez wersję przeglądarkową. `bottomNav` i `keyboardToolbar` nie są jeszcze sprawdzane automatycznym testem aplikacji na szerokości telefonu, a `share` na Androidzie; udostępnienie plików przekazuje tylko ich tekst (bez `ctx.shared.files`), a cel udostępniania przeglądarki i „Otwórz za pomocą” nie pokazują akcji udostępniania.
* **Makra, zmienne szablonów, bloki widoków i panele boczne** — makra wtyczek pokazują obliczone wartości (oraz błędy lub brak zatwierdzenia), zmienne szablonów rozwijają się w szablonach, bloki widoków rozszerzeń renderują swoje widoki, a widoki panelu bocznego pojawiają się w Inspektorze. Nie obejmuje ich jeszcze żadne automatyczne sprawdzenie aplikacji desktopowej.
* **Reguły wpisywania, kolory tagów i zastępowanie widoków** — `brulion.app.inputRule` (obok 9 wbudowanych reguł wpisywania), `brulion.app.tagStyle` (w edytorze, podglądzie i eksporcie pojedynczej strony), `brulion.app.replaceView("journals", ...)` oraz parametry zastąpionych widoków działają w aplikacji desktopowej.
* **Inne brakujące funkcje w aplikacji** — obsługa skryptów Luau została usunięta; wtyczki działają jako moduły WebAssembly (Blood lub Rust). Tworzenie nowej wtyczki z palety poleceń, kopiowanie wtyczki do innego notatnika, partnerzy czatu (`chat = true`) i ustawienia własnych wtyczek użytkownika nie są jeszcze dostępne w aplikacji desktopowej. `brulion.checkExtension` nie ma jeszcze osobnego automatycznego testu desktopowego.
* **Linia statusu (`brulion.status`)** — tekst statusu wysyłany przez rozszerzenie jest obecnie ignorowany w aplikacji desktopowej.
