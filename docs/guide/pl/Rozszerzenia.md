---
tags: [dokumentacja]
aliases: [Rozszerzenie, Wtyczka, Wtyczki, WASM, WebAssembly, Blood Scratch, Konsola wtyczek]
brulion: document
---
# Rozszerzenia

Brulion uruchamia **wtyczki WebAssembly (WASM)** wewnątrz czysto rustowego sandboxa `wasmi` na desktopie, Androidzie, w `brulion-cli` oraz w wersji przeglądarkowej (Plugin Kernel ABI v2). Wtyczka dodaje polecenia do palety, interaktywne widoki — osobno, osadzone na stronie albo w panelu bocznym —, typowane miejsca i dekoratory interfejsu, makra obliczające wartości na żywo w notatkach, zmienne szablonów, reakcje na zdarzenia w notatniku oraz punkty rozszerzeń dla agentów AI (zestawy narzędzi, sekcje promptów, importery, eksportery, wyzwalacze webhooków i ograniczone middleware).

Wtyczki pisze się w języku **Blood (`v0.0.30`)** (zalecany) albo w **Ruście** (`brulion-plugin-sdk`) i kompiluje do modułów WebAssembly bez WASI, które sięgają do otwartego notatnika wyłącznie przez API hosta `brulion` — ze ścisłymi limitami instrukcji, pamięci i IPC, bez dostępu do plików, sieci ani innych programów. *(Starsze skrypty Luau zostały usunięte w etapie 2 Plugin Kernel.)*

Wbudowane [[Nawyki]], [[Siłownia]], [[Fiszki]] oraz [[AI|Asystent AI]] są dostarczane jako skompilowane wtyczki WebAssembly oparte na tym samym API `brulion`: **Ustawienia → Rozszerzenia** włączają i wyłączają każdą z nich (asystenta: **Ustawienia → AI**), a każdą z nich możesz nadpisać własną notatką wtyczki w `Wtyczki/` (niżej).

Ta strona pokazuje, jak zacząć. [[API rozszerzeń]] wymienia wszystkie operacje hosta, elementy UI, miejsca, punkty rozszerzeń, limity i komunikaty błędów, a [[Przepisy na rozszerzenia]] zawiera gotowe przykłady w Blood i Ruście.

## Pierwsza wtyczka
Użyj `brulion-cli` (albo poproś agenta AI ze skillem `brulion-extensions`), aby wygenerować, przetestować, zaudytować i spakować samodzielną wtyczkę ABI v2:

```sh
# 1. Wygeneruj szkielet wtyczki Blood (albo --lang rust) w ABI v2
brulion-cli plugin new powitanie --lang blood

# 2. Uruchom testy jednostkowe, audyt zero-WASI i próby w wasmi (dry-run)
brulion-cli plugin test ./powitanie
brulion-cli plugin check ./powitanie

# 3. Spakuj do folderu Wtyczki/ w notatniku (bez automatycznego zatwierdzania)
brulion-cli --vault ~/Notatki plugin apply ./powitanie --vault-note
```

Powstaje notatka Markdown w specjalnym folderze notatnika (`Wtyczki/`, `Plugins/` lub `Erweiterungen/`) z właściwościami YAML (`tags: [plugin, wasm]`, `permissions`, `sha256`), Twoją dokumentacją oraz osadzonym blokiem base64 ```` ```wasm+gzip ```` (albo `--raw` dla nieskompresowanego ```` ```wasm ````, albo `--link` dla sąsiedniego pliku `wasm: plik.wasm`):

````markdown
---
tags: [plugin, wasm]
description: Minimalna wtyczka powitalna.
permissions: []
sha256: <skrót-hex>
---
# Powitanie

```wasm+gzip
<binarny plik .wasm spakowany gzip i zakodowany base64>
```
````

Otwórz notatkę w Brulionie (albo wejdź w **Ustawienia → Rozszerzenia**), sprawdź deklarowane uprawnienia i skrót SHA-256 i kliknij **Przeczytaj i uruchom**, aby zatwierdzić ją na tym urządzeniu. Potem otwórz paletę poleceń (`Ctrl+K`) i uruchom **Hello (powitanie)**. Cały tekst wokół bloku ```` ```wasm+gzip ```` jest zwykłą dokumentacją Markdown zachowywaną przy kolejnych aktualizacjach przez `plugin apply --vault-note`.

## Jak to działa
Każda wtyczka eksportuje niewielki kontrakt ABI v2 (`brulion_abi_version() -> 2`, `brulion_alloc`, `brulion_dealloc`, `brulion_manifest`, `brulion_call` oraz opcjonalne `brulion_dispose`) i importuje wyłącznie dwie funkcje hosta (`brulion.host_call` i `brulion.host_read_result` — zero importów WASI).

1. Przy wczytywaniu wtyczki Brulion wywołuje raz `brulion_manifest()`, aby poznać zadeklarowane `commands`, `views`, `contributions`, `decorators`, `replaceViews`, `inputRules`, `tagStyles`, `theme`, `hooks`, `middleware`, `macros`, `variables`, `settings`, `toolsets`, `seams` i osadzoną dokumentację `docs`.
2. Gdy uruchamiasz polecenie, otwierasz widok, klikasz przycisk widoku lub zachodzi zdarzenie, Brulion wywołuje `brulion_call(req)` z `{ kind, name, action, params }`.
3. Wewnątrz `brulion_call` wtyczka rozmawia z notatnikiem przez API hosta `brulion.*` (`today`, `pages`, `read`, `query`, `appendToJournal`, `replaceBlock`, `ui.*`, `app.*` i pozostałe z [[API rozszerzeń]]).

Stan w pamięci wtyczki żyje tylko do jej przeładowania albo zamknięcia Brulionu. Wszystko trwałe zapisuj w notatkach.

## Uprawnienia i zatwierdzanie lokalne na urządzeniu
Notatki przychodzą zewsząd: z synchronizacji, importu, wspólnych folderów i od agentów AI. Notatka wtyczki nigdy nie uruchamia się na urządzeniu, dopóki jawnie nie **zatwierdzisz** jej dokładnego skrótu SHA-256 i uprawnień na tym urządzeniu:

```markdown
---
tags: [plugin, wasm]
permissions: [write]
sha256: <skrót-hex>
---
```

- **Tylko odczyt** (`permissions: []`): czyta notatki, zapytania, linki i załączniki; nie może zmieniać notatek ani ustawień.
- **`write`** (`zapis`): pozwala tworzyć i zmieniać notatki, bloki, zadania i właściwości (każda edycja bloku lub wiersza używa odnośnika `ref` typu compare-and-swap, dzięki czemu równoczesna synchronizacja nigdy nie zostanie po cichu nadpisana).
- **`ai`**: pozwala wywoływać `brulion.ai` przez dostawcę z **Ustawienia → AI** (zob. [[AI]]).
- **`app`** (`aplikacja`): pozwala dostosowywać tokeny motywu, ustawienia, wkłady w interfejsie, typowane dekoratory miejsc, reguły wpisywania, style tagów i zastępowane widoki (zob. [[API rozszerzeń#Aplikacja]]).

Gdy notatka wtyczki jest nowa lub zmieniona gdzie indziej, Brulion oznacza ją jako **czekającą na zatwierdzenie** z przyciskiem **Przeczytaj i uruchom** pokazującym skrót SHA-256, metadane i nowo żądane uprawnienia. Zatwierdzenie zapisuje się wyłącznie lokalnie na tym urządzeniu (nigdy nie trafia do synchronizacji i nigdy nie jest zapisywane przez `brulion-cli`). Każda zmiana binarki albo uprawnień wymaga ponownego zatwierdzenia. Włączenie **Trybu ograniczonego** w **Ustawienia → Rozszerzenia** natychmiast wstrzymuje wszystkie niewbudowane wtyczki (oraz nadpisane wbudowane).

## Testowanie tymczasowe i konsola wtyczek (Blood Scratch)
Podczas pracy na komputerze możesz testować wtyczki bez zapisywania ich jeszcze do notatnika:

- **Tymczasowe ładowanie na żywo**: `brulion-cli app load moja-wtyczka --project ./moja-wtyczka` (albo `--wasm plik.wasm`) wczytuje wtyczkę wyłącznie w pamięci na bieżącą sesję (znika po zamknięciu aplikacji). Wtyczki tylko do odczytu aktywują się od razu, a te z uprawnieniami (`write`, `ai`, `app`) czekają na jawne zatwierdzenie w interfejsie. Każda zmiana na żywo pojawia się w menu **Na żywo** na górnym pasku, skąd cofniesz ją jednym kliknięciem. Aby zachować wtyczkę sesyjną na stałe, użyj `brulion-cli plugin export moja-wtyczka`.
- **Konsola wtyczek / Blood Scratch**: otwórz **Konsolę wtyczek** z palety (albo uruchom `brulion-cli app eval 'brulion.today()'` na komputerze z zainstalowanym narzędziem Blood), aby wykonywać pojedyncze wyrażenia Blood na otwartym notatniku. Domyślnie działa **tylko do odczytu** (`--allow-write` włącza zapis) i zbiera wpisy `brulion.log` oraz błędy wtyczek (`brulion-cli app console`).

## Widoki, miejsca, dekoratory i reakcje
- **Widoki**: widok zwraca deklaratywne drzewo UI (`column`, `card`, `heading`, `text`, `link`, `button`, `check`, `stepper`, `menu`, `month`, `table`, `chart`, `heatmap`, `input`, `select`, `slider`, `date`, `toggle`, `progress`, `header`, `tabs`, `timerBanner`, `pager`, `builtinSlot`). Przyciski i kontrolki wywołują nazwane **akcje**, a widok odświeża się automatycznie po każdej zmianie notatek.
- **Typowane miejsca i dekoratory UI**: wtyczki mogą dodawać elementy w 15 miejscach interfejsu (`toolbar`, `statusbar`, `sidebar`, `pageMenu`, `blockMenu`, `slash`, `tabMenu`, `folderMenu`, `bottomNav`, `keyboardToolbar`, `share`, `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`) oraz rejestrować typowane dekoratory (`single`, `list`, `keyed`, `chain`, `wrap`) — w tym `agents.toolCard`, `note.blockRenderer` i `agents.mentionProvider`. Dekoratory `wrap` osadzają oryginalny interfejs Brulionu przez `brulion.ui.builtinSlot` (do 4 warstw w głąb, z automatycznym powrotem do widoku wbudowanego w razie błędu); **Ustawienia** i **Rozszerzenia** są chronione i nie mogą zostać zastąpione ani owinięte.
- **Reakcje**: zadeklaruj `hooks` (`save`, `change`, `task`, `journal`, `open`, `day`, `timer`, `route`) w manifeście, aby Brulion wywoływał wtyczkę po zmianach w notatkach lub zadaniach. Powtarzające się błędy reakcji powodują jej automatyczne zawieszenie do przeładowania.

## W notatkach: makra, widoki i panele
- **Makra**: `{{ext:silownia/rekord Przysiad}}` albo `{{ext:nawyki/seria Czytanie}}` wyświetla aktualną wartość bezpośrednio w tekście notatki (wpisz `{{`, aby wybrać). Niezatwierdzone wtyczki pokazują kłódkę do czasu zatwierdzenia.
- **Osadzone widoki**: blok kodu `view`, którego pierwszy wiersz podaje `<id-wtyczki>/<nazwa-widoku>` (np. `nawyki/month`, `silownia/today`), rysuje interaktywny widok bezpośrednio na stronie.
- **Panele boczne**: ustaw `panel: "page"`, `"journal"`, `"sidebar"` lub `"true"` przy widoku w manifeście, aby pokazać go przy stronach, dniach dziennika albo w lewym pasku.
- **Zmienne szablonów**: `{{<id-wtyczki>/<zmienna>}}` jednorazowo rozwija Markdown podczas użycia szablonu.

## Punkty rozszerzeń, zestawy narzędzi, profile i presety
Wtyczki ABI v2 mogą czysto rozszerzać przepływy AI oraz import i eksport:
- **Punkty rozszerzeń (seams)**: `tools` (przełączalne zestawy narzędzi agenta przez `toolsets`), `prompt-sections` (sanityzowane bloki kontekstu oznaczone jako dane niezaufane), `importer`, `exporter` oraz `webhook-trigger`.
- **Ograniczone middleware**: uporządkowany łańcuch `waterfall` (`agent/pre-step`, fail-closed `tools/pre-execute`, `tools/post-execute` oraz `agent/turn-stopping` ograniczone do 2 kontynuacji).
- **4-warstwowe profile deklaratywne i Presety agentów**: steruj tym, które zestawy narzędzi i presety działają na poziomie domyślnym, notatnika (`.brulion/profile.toml` lub blok ```` ```brulion-plugins ```` — wyłącznie dane, nigdy nie zatwierdza kodu), urządzenia/projektu oraz wątku (`brulion-cli wasm profile`, `wasm toolset`, `wasm presets`, `wasm seams`).

## Wbudowane wtyczki: Siłownia, Nawyki, Fiszki i Asystent
[[Siłownia]] (`silownia`), [[Nawyki]] (`nawyki`), [[Fiszki]] (`fiszki`) i [[AI|Asystent AI]] (`asystent`) działają jako skompilowane wtyczki WebAssembly wbudowane w Brulion. Każdą włączysz lub wyłączysz w **Ustawienia → Rozszerzenia** (albo przez `brulion-cli wasm toggle <id> --enable|--disable`).

Aby dostosować lub zastąpić wbudowaną wtyczkę, spakuj własny plik `.wasm` jako notatkę w `Wtyczki/` z właściwością `overrides: <id>` (np. `brulion-cli wasm pack moja_silownia.wasm --overrides silownia --permissions write`) i zatwierdź ją na swoim urządzeniu. Usunięcie lub wyłączenie notatki nadpisującej natychmiast przywraca wbudowaną wtyczkę.

## Tworzone z agentem AI
Dowolny agent programistyczny AI (Claude Code, Codex, Antigravity albo agent ACP) może przeczytać API Brulionu i wbudowaną dokumentację wtyczek (`brulion-cli extension docs`, `brulion-cli plugin docs`, `brulion-cli wasm inspect --app`), wygenerować wtyczkę w Blood lub Ruście (`plugin new`), zweryfikować testy i zgodność z sandboxem (`plugin test`, `plugin check`), uruchomić ją na próbę bez zmieniania notatek (`wasm run`) i spakować do `Wtyczki/` (`plugin apply --vault-note`). Razem z `brulion-cli` dostarczany jest osobny skill dla agentów **`brulion-extensions`**. Każda wtyczka utworzona lub zaktualizowana przez agenta zawsze czeka na Twoje jawne zatwierdzenie w Brulionie przed uruchomieniem.

## Więcej
- [[API rozszerzeń]] — każda operacja `brulion.*`, `brulion.app.*` i `brulion.ui.*`, pola manifestu, punkty rozszerzeń, limity i komunikaty błędów.
- [[Przepisy na rozszerzenia]] — gotowe przykłady wtyczek Blood i Rust (ABI v2).
- [[AI]] — `brulion.ai` oraz zestawy narzędzi wtyczek dla agentów AI.
- [[Wiersz poleceń i agenci AI]] — polecenia `brulion-cli plugin …` i `wasm …`.
- Dla twórców Brulionu: `docs/EXTENSIONS.md`, `docs/WASM-PLUGINS.md`, `docs/PLUGIN-KERNEL.md` i `docs/SYNTAX.md` §13 w repozytorium.
