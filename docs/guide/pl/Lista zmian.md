---
tags: [dokumentacja]
aliases: [Zmiany, Historia zmian, Changelog]
brulion: document
---
# Lista zmian

Tu znajdziesz zmiany w każdej wersji Brulionu, od najnowszej. Pełne opisy wydań z plikami do pobrania są na GitHubie: https://github.com/janusz-bit/brulion/releases

## 0.61.0 — 2 stycznia 2027

**Blood v0.0.30, skille dla agentów AI i poprawki niezawodności**
- **Blood `v0.0.30`, zero odłożonych RPC i SDK ABI v2** — Zaktualizowano przypięty toolchain i pakiety Blood do `v0.0.30`, zaimplementowano w czystym Bloodzie wszystkie 13 pozostałych odłożonych metod RPC (`231` natywnych w Bloodzie + `12` w audytowanym Ruście crypto/TLS + `0` odłożonych, w tym operacje na folderach, `flashcards.undo` oraz inspekcję/dokumentację/profile/presety Plugin Kernela), dodano SDK Plugin Kernela ABI v2 w Bloodzie i resolver 5 kardynalności slotów UI (`brulion_plugin_sdk`), przeportowano osadzenia Fali B, podglądy linków OpenGraph/oEmbed oraz archiwizację offline do czystego Blooda i rozszerzono kierowanie metod w aplikacji desktopowej do 12 (`editor.headings`).
- **Skille dla agentów AI i synchronizacja dokumentacji** — Dodano rozbudowany skill `brulion` i nowy skill `brulion-extensions` z pełnymi referencjami CLI/MCP oraz Plugin Kernel ABI v2 (instalowane w pakiecie `brulion-cli` pod `share/brulion/agent-skills/`), dodano skill repozytorium `plugin-dev`, zsynchronizowano dokumentację techniczną oraz polskie, angielskie i niemieckie przewodniki w aplikacji z czystym Plugin Kernelem WASM i Bloodem `v0.0.30`, zaktualizowano komunikaty pomocy CLI/MCP pod Blood Scratch i wtyczki WASM oraz zsynchronizowano wersję SDK generowaną przez `brulion-cli plugin new --lang rust`.
- **Poprawki w Trybie kodu i widoku Agenci** — Naprawiono obsługę ścieżek dosłownych Windows (`\\?\`) i przywracanie paska błędów terminala w Trybie kodu oraz wyeliminowano tworzenie duplikatów pustych wątków przy wielokrotnym klikaniu **Nowy wątek** w widoku **Agenci**.

## 0.60.0 — 1 stycznia 2027

**Czysty Plugin Kernel WASM (ABI v2), usunięcie Luau i płynność przewijania**
- **Czysty Plugin Kernel WASM (ABI v2) i usunięcie Luau** — Zunifikowano wszystkie wbudowane i użytkownika wtyczki WebAssembly na czysto rustowym `wasmi` ABI v2 z odwracalnymi grafami efektów `(plugin_id, gen_id)` i atomowym wycofywaniem, pełnym parytetem `brulion.app.*`, `runtime.inspect` oraz `plugin.docs.{list,read}`; całkowicie wycofano Luau (`mlua` / `luau0-src`) i przywrócono `#![forbid(unsafe_code)]` w `src-tauri/src/main.rs`.
- **Typowane sloty UI, szwy agentów i samorozszerzanie** — Dodano 5 kardynalności slotów UI (`single`, `list`, `keyed`, `chain`, `wrap`), deklaratywne dekoratory `builtinSlot` `<BuiltIn />` (`MAX_WRAP_DEPTH = 4`, ochrona przed cyklami, powrót do `<BuiltIn />` przy błędzie), bezpieczne pod CSP granice CSS `data-slot`/`data-plugin` oraz 7 nowych slotów w widokach strony i Agentów; dodano 5 szwów możliwości (capability seams), ograniczone middleware `waterfall` (`tools/pre-execute` zamykane bezpiecznie w razie błędu), 4-zakresowe `switchedTools`, `Agent Presets` oraz 4-warstwowe deklaratywne profile; dodano `brulion-cli plugin new|check|test|apply|export`, czysto rustowy relinker sekcji 2 bez WASI, nieomijalną akceptację w interfejsie dla uprzywilejowanych efemerycznych wtyczek WASM oraz opcjonalny desktopowy Blood Scratch / REPL.
- **Archiwizacja offline i płynność przewijania WebKitGTK** — Dodano opcjonalną archiwizację linków i wpisów do notatnika offline, usunięto opóźnienia przewijania `RenderLayer` w Linuksie/WebKitGTK w Dzienniku i konspekcie dzięki wirtualizacji bez odczytów układu (`useVirtualList`) i memoizacji sekcji dni, a także zaktualizowano `zbus` pod zgłoszenie `RUSTSEC-2026-0752`.

## 0.59.0 — 31 grudnia 2026

**Pliki na komputerze, bogate osadzenia, wtyczki WASM i płynność**
- **Pliki na komputerze, nawigacja i bogate osadzenia** — Dodano przełącznik Pliki na pasku bocznym, rozbudowane drzewo stron z operacjami na folderach (zmiana nazwy/przenoszenie/usuwanie), klikalną ścieżkę katalogów, zakładkę Pliki w panelu Agentów, opcję pokazywania wszystkich typów plików, przeciąganie i upuszczanie, bezpieczne otwieranie/pokazywanie plików w granicach notatnika, bezpieczny przy blokadzie szybki dostęp z zasobnika, zawsze widoczny lewy pasek nawigacji w trybie Agentów/Kodu, licznik słów przeniesiony do stopki dokumentu (bez skoku paska narzędzi), osadzenia Fali B (Vimeo, Spotify, SoundCloud, Loom, Bluesky, Reddit, CodePen, Figma), opcjonalne automatyczne ładowanie osadzeń X/YouTube oraz opcjonalne karty podglądu linków OpenGraph z ochroną SSRF.
- **Płynność interfejsu, wbudowane wtyczki WASM i rozszerzenia** — Dodano wirtualizację list konspektu i dziennika, zniesiono limit 60 FPS WebKitGTK na Linuksie, dodano buforowanie sprawdzania pisowni dla widocznego obszaru, zbiorcze sprawdzanie (`spell.checkBatch`) i łączenie odświeżeń edytora; przeniesiono obsługę Nawyków (`nawyki.wasm`), Siłowni (`silownia.wasm`), Fiszek (`fiszki.wasm`, z `flashcards.undo`) oraz wbudowanego Asystenta AI (`asystent.wasm`) do wtyczek WebAssembly i wycofano stare osadzone moduły `.luau`; podłączono wszystkie 11 slotów interfejsu rozszerzeń, makra, bloki widoków, panele Inspektora i zmienne szablonów.
- **Niezawodność, bezpieczeństwo i wzmocnienie wieloplatformowe** — Dodano ochronę niezapisanych zmian przy zamykaniu z Docka, wylogowaniu i wyłączaniu na macOS, poprawiono wyścigi Discard przy zamykaniu, split-pane oraz blokadzie zaszyfrowanych notatek, zaktualizowano `zbus`/`zvariant` pod najnowsze zgłoszenia RUSTSEC, podniesiono łańcuch narzędzi Blood do `v0.0.28` z interaktywnym parytetem Fal 1–3 we wszystkich czterech natywnych powłokach (Tauri v2 pozostaje domyślną powłoką desktopową i Android), wprowadzono typowane IPC Tauri (`invokeTyped`) oraz zmodularyzowano `appStore.ts` i `shell.rs`.

## 0.58.0 — 28 grudnia 2026

**Wydanie natywnych interfejsów platform (Linux, macOS, Windows i Android)**
- **Cztery natywne powłoki platformowe obok Tauri v2** — Dodano pipeline wydań natywnych i gotowe pakiety dla **GTK4 / Libadwaita** na Linuksie (`brulion-native-0.58.0-linux-x86_64.{deb,tar.gz}`), **SwiftUI** na macOS arm64 (`Brulion-Native-0.58.0-macos-aarch64.dmg`, `.tar.gz`), samodzielnego **WinUI 3** na Windows x86_64 (`brulion-native-0.58.0-windows-x86_64.zip`) oraz **Kotlin / Jetpack Compose** na Androidzie arm64-v8a (`brulion-native-0.58.0-android-arm64-v8a.apk`, bez zabronionych uprawnień).
- **Czysty silnik Blood + pełne audytowane wykonawce `HostEffect` w Ruście** — Podłączono `brulion_session_host_effect` we wszystkich czterech natywnych powłokach wraz z Luau + `wasmi` (4 wbudowane wtyczki), HTTPS `rustls` z ochroną SSRF, `git` tylko do odczytu, pękiem kluczy OS, jail dla notatnika, interaktywnymi terminalami PTY, adapterami LLM Anthropic/OpenAI, integracją Whisper STT, tekstem/adnotacjami/renderowaniem PDF oraz hakami systemowymi OS.
- **Poprawki wieloplatformowe i integracje systemowe** — Naprawiono normalizację ukośników `\` w katalogu głównym notatnika Windows w `brulion_vault`, usunięto ostrzeżenia `Adwaita-WARNING` w GTK4 na szerokości telefonu, dodano odbiornik alarmów, widżet ekranu głównego i wybór plików na Androidzie oraz zachowano pełną zgodność edycji przeglądarkowej WASM, `brulion-cli`, Web Clippera i repozytorium F-Droid.

## 0.57.0 — 27 grudnia 2026

**Faza 1 natywnych interfejsów desktopowego i mobilnego**
- **Wspólne natywne GUI desktopowe w Blood `pkg/ui`** — Dodano Fazę 1 interfejsu na komputer (`blood/packages/brulion_desktop_ui/`) podłączonego bezpośrednio do `brulion_shell` (217 natywnych metod RPC w Bloodzie), `brulion_ui_state` oraz audytowanego mostka Rust E2EE/TLS (`blood/ffi-bridge/`). Obejmuje motywy Nocny 2 i Papier 2 z potwierdzonym kontrastem WCAG AA (`>= 4.5:1`), tłumaczenia EN/PL/DE z pełną polską odmianą CLDR, tryb skupienia (`F8`), ochronę niezapisanych zmian, responsywne progi tabletu (`820 pt`) i wąskiego okna (`412 pt`) oraz weryfikację 15 zrzutów GPU PNG.
- **Natywne GUI mobilne w Kotlin / Jetpack Compose Multiplatform** — Dodano Fazę 1 aplikacji na telefon i tablet (`mobile/`) działającej nad żywymi bibliotekami `libbrulion_blood` i audytowanym `libbrulion_platform_ffi` przez C11 JNI. Obejmuje palety Nocny 2 i Papier 2 w standardzie WCAG AA, lokalizację EN/PL/DE, obsługę sprzętowego przycisku Wstecz (`BackHandler`) z ochroną niezapisanych szkiców, zachowanie układu telefonu w poziomie (`915×412 dp`), zwężone szuflady na wąskich ekranach `360 dp`, `imePadding()`, zawijanie tytułów w skali czcionki `1.3×`, znaczniki `testTag` oraz 22 zrzuty weryfikacyjne Skiko PNG.
- **Wydania produkcyjne bez zmian** — Domyślne wydania na komputer, Androida, przeglądarkę WASM i `brulion-cli` nadal korzystają z dotychczasowego stosu Rust + Tauri v2 + `web/` bez zmian, aż do osiągnięcia pełnego parytetu funkcji przez nowe natywne GUI.

## 0.56.0 — 27 grudnia 2026

**Silnik i przygotowanie natywnych interfejsów**
- **Opcjonalny silnik Blood w aplikacji desktopowej** — Powłoka desktopowa potrafi teraz linkować lub dynamicznie ładować bibliotekę `libbrulion_blood` (`--features blood-engine` albo `BRULION_BLOOD_LIB` na Linuksie) i kierować przez nią 11 zweryfikowanych operacji domenowych — parsowanie dat naturalnych (`dates.parse`), diff i presety asystenta pisania (`writing.*`), kody QR (`qr.encode`, `page.qr`), wklejanie HTML (`editor.pasteHtml`), reguły wpisywania (`editor.inputRule`), listę formatów importu/eksportu (`io.formats`) i listę tagów (`tags.list`) — w trybach `Active`, `Shadow` lub `Off`. Wszystkie zaszyfrowane notatki (`.mdenc`), blokada aplikacji i połączenia TLS pozostają bezwarunkowo w audytowanym Ruście.
- **Przestrzeń robocza backendu w Bloodzie i wtyczki WASM** — Dodano 36-pakietową przestrzeń roboczą Blood (`v0.0.24`) obejmującą wszystkie 229 metod RPC (217 natywnych w Bloodzie, 12 delegowanych do audytowanego Rusta), 37 formalnie zweryfikowanych twierdzeń, samodzielne narzędzie `brulion-blood` CLI (50 poleceń), natywne ABI C11 (`libbrulion_blood`), samodzielny pakiet WASM dla przeglądarki oraz kompilowane z Blooda wersje wszystkich czterech wbudowanych wtyczek WASM (`nawyki`, `silownia`, `fiszki`, `asystent`) zweryfikowane na żywo w `wasmi`. Domyślne wydania na komputer, Androida, przeglądarkę i CLI nadal korzystają bez zmian z dotychczasowego stosu Rust i Tauri v2.
- **Fundamenty hosta i kontrakty dla natywnych GUI** — Wydzielono niezależną od Tauri warstwę hosta `brulion-app-host`, dodano bibliotekę C11 ABI `brulion-platform-ffi` (`contracts/brulion_ffi.h`) oraz wygenerowano niezależne od języka kontrakty RPC JSON Schema, tokeny projektu Nocny 2 / Papier 2 i tłumaczenia EN/PL/DE w katalogu `contracts/` jako podstawę pod nadchodzące osobne natywne interfejsy dla desktopów i urządzeń mobilnych.

## 0.55.0 — 26 grudnia 2026

**Tekst i dane nie giną**
- **Wiadomości do agentów i nowe zadania** — wpisany tekst znikał po przejściu do innego widoku, a tekst z jednego wątku pojawiał się w polu następnego. Teraz każdy wątek, pole nowego wątku w każdym projekcie i pole szybkiego dodawania w widoku **Zadania** zachowują swój tekst, dopóki Brulion działa, a wiadomość, której nie udało się wysłać, wraca do swojego pola. Na komputerze Brulion pyta przed zamknięciem i wymienia każdy taki tekst; okno otwierane przez `/delegate` pyta, zanim odrzuci wpisane zadanie.
- **Pisanie w blokach** — gdy Brulion nie nadążał za pisaniem, na przykład w długiej notatce, część naciśniętych klawiszy przepadała: litery tuż po klawiszu Backspace, który łączył dwa bloki, Tab albo Backspace tuż po Enterze, a także tekst po Enterze, jeśli zaraz potem kliknięto inny blok. Teraz klawisze czekają na swoją kolej i działają tak jak przy powolnym pisaniu. W notatce, która zaczyna się od nagłówka powtarzającego tytuł, po Enterze zawsze znikał kursor, a dalszy tekst przepadał; teraz piszesz dalej w nowym bloku. Gdy zapis bloku się nie udał, jego tekst mógł trafić do nowego bloku pod spodem, z komunikatem, że blok zmienił się w pliku; teraz zostaje w swoim bloku.
- **Kod w punkcie listy** — edycja punktu mogła usunąć wcięcia z jego kodu: Makefile mógł stracić tabulatory, a kod w Pythonie pierwszy poziom wcięć. Teraz kod zachowuje swój kształt, choć Brulion może przesunąć go w całości pod tekst punktu. Niezamknięty kod w punkcie nie pochłania już podpunktów pod nim: Brulion dopisuje w notatce linię zamykającą.
- **Tablica zapisuje się sama** — dodana karta przepadała po otwarciu innego widoku, innej tablicy albo innego notatnika i po zamknięciu aplikacji, chyba że wcześniej użyto przycisku **Zapisz tablicę**. Teraz każda zmiana zapisuje się po chwili, a przy wyjściu od razu. Gdy plik jest uszkodzony albo zsynchronizowany tylko w części, Brulion zostawia go bez zmian, mówi o tym, zachowuje Twoje zmiany i sam ponawia zapis; na komputerze pyta, zanim zamkniesz aplikację.
- **Tablica zmieniona gdzie indziej** — zapis usuwał karty, które synchronizacja albo Obsidian dodały do pliku, gdy tablica była u Ciebie otwarta. Teraz obie wersje łączą się karta po karcie, także gdy właśnie piszesz na karcie, a **Cofnij** cofa tylko Twoje zmiany. Gdy tekst tej samej karty zmienił się w obu miejscach, zostaje Twój. Lista tablic też nadąża za plikami: nowa tablica sama się na niej pojawia, a gdy plik otwartej tablicy zmieni nazwę albo zostanie usunięty, otwiera się pierwsza z listy.
- **Niezapisana praca przy zamykaniu** — niezapisany rysunek, komentarz, tabela albo notatka do PDF-a przepadały bez słowa przy zamknięciu aplikacji na komputerze albo osobnego okna notatki. Teraz Brulion wymienia każdą z tych rzeczy, także z innego notatnika, i pyta: **Edytuj dalej** czy **Odrzuć**. Wylogowanie i wyłączenie komputera nadal mogą zamknąć aplikację bez pytania, a w systemie macOS robi to też zakończenie z Docka; na Androidzie taka praca wciąż przepada, gdy system zamknie aplikację w tle.
- **Szybka notatka** — nagranie przepadało, gdy wybrano **Dzisiejszy dziennik** albo **Zadanie**, choć Brulion mówił, że je zapisał; w notatce zostawał tylko link do pliku, którego nie ma. Teraz się zapisuje, a gdy to się nie uda, Brulion podaje powód i zachowuje Twój tekst i nagranie. Wszystkie notatniki miały też jeden wspólny szkic, więc tekst zaczęty w jednym pokazywał się w innym i mógł zostać tam zapisany; teraz każdy notatnik ma własny. Szkic do zaszyfrowanego dnia nie trafia już na dysk, więc istnieje tylko do zamknięcia Brulionu, a ręczne zablokowanie strony go odrzuca.

**Zaszyfrowane notatki i blokada aplikacji**
- **Zaszyfrowany dzień dziennika** — gdy dzisiejsza strona była zaszyfrowana, dziennik pokazywał pusty dzień, a wpisany tam tekst, szybkie notatki, zadania, treningi, wpisy z widżetów i to, co udostępniono z innych aplikacji, trafiały na drugą, niezaszyfrowaną stronę. Teraz dziennik mówi, że notatka jest zaszyfrowana, **Otwórz jako stronę** do niej prowadzi, a gdy jest odblokowana, wszystko to trafia do niej i też jest zaszyfrowane. Wyjątkiem są pliki: udostępnione zdjęcie albo nagranie jest zwykłym załącznikiem i nie jest zaszyfrowane; zaszyfrowany jest tylko link do niego. Gdy strona jest zablokowana, Brulion o tym mówi i zachowuje to, co wpiszesz w szybkiej notatce albo w widoku **Zadania**; wpis z widżetu sam trafia na stronę, gdy ją odblokujesz, ale to, co udostępniasz z innej aplikacji, trzeba udostępnić jeszcze raz. Tego, co dodasz na zaszyfrowanej stronie, nie ma w widoku **Zadania**, a przypomnienie stamtąd nie zadzwoni. W widoku **Siłownia** takiego treningu nie ma ani w zakładce **Dziś**, ani w statystykach: serie odhaczaj na samej stronie.
- **Druga strona zaszyfrowanego dnia** — mogła ją utworzyć wcześniejsza wersja aplikacji, a powstaje też wtedy, gdy stronie w folderze dziennika nadasz tę datę jako nazwę. Brulion nie rusza żadnego z tych plików; dziennik pokazuje wtedy niezaszyfrowaną stronę i na nią trafia to, co dodajesz. Aby znów mieć jedną, otwórz obie z drzewa stron, przenieś tekst na tę, którą chcesz zostawić, a drugą usuń, także z **Kosza**. W historii wersji na tym urządzeniu i w kopiach zapasowych (**Ustawienia → Kopie zapasowe**) mogą jeszcze być wcześniejsze wersje usuniętej strony.
- **Skany i nagrania na zaszyfrowanej stronie** — link do skanu był dopisywany w pliku strony za zaszyfrowanym tekstem i strona przestawała się otwierać, a zrobione na niej nagranie przepadało z komunikatem o błędzie. Teraz oba linki trafiają do tekstu strony i są zaszyfrowane razem z nim. Gdy strona w tym czasie się zablokuje, Brulion o tym mówi. Nagranie zachowuje tylko do zamknięcia aplikacji albo do następnego nagrania na tej stronie, a przy zamykaniu aplikacji nie pyta o to nagranie: odblokuj stronę, wybierz na niej jeszcze raz **Nagraj audio** i naciśnij **Zapisz**. Skan zachowuje, dopóki skaner jest otwarty: odznacz **Wstaw link do bieżącej notatki**, żeby zapisać go bez linku. Jeśli jakaś strona nie otwiera się od czasu takiego skanu, otwórz jej plik `.mdenc` w edytorze tekstu i usuń link do skanu, czyli ostatni wiersz tego pliku. PDF i plik z nagraniem są zwykłymi załącznikami i nie są zaszyfrowane.
- **Nic nie zasłania ekranu blokady** — prezentację, powiększony obraz albo film na pełnym ekranie było widać, choć Brulion był zablokowany. Teraz ekran blokady zakrywa to wszystko, pełny ekran się wyłącza, a PIN można wpisać od razu.
- **Przejście do notatnika z PIN-em** — po wpisaniu PIN-u otwarty widok **Tablica** zostawał pusty, a obrazów w notatkach, Twoich makr i rozszerzeń notatnika mogło brakować aż do jego ponownego otwarcia. Pasek boczny pokazywał dalej zakładki poprzedniego notatnika, a dodana zakładka zapisywała się razem z nimi w miejsce zakładek otwartego notatnika. Teraz po odblokowaniu wszystko jest na miejscu, także skróty klawiszowe i fragmenty CSS tego notatnika, a PIN można wpisywać od razu, bez klikania w pole.
- **Import, `brulion-cli` i rozszerzenia** — nie mają klucza do zaszyfrowanego dnia i gdy próbują coś do niego dopisać, nie tworzą już obok niego niezaszyfrowanej strony. Import pomija taki dzień i wymienia go w ostrzeżeniu, a `brulion-cli`, Web Clipper, rozszerzenia, harmonogramy, webhooki i reguły notatnika dostają błąd i niczego nie zapisują. `brulion-cli app capture` i linki `brulion://` działają przez uruchomioną aplikację, więc dopisują do tego dnia, gdy strona jest w niej odblokowana.

**Agenci**
- **Agenci na sparowanym komputerze** — gdy wątek na telefonie albo komputerze korzystał z agenta na sparowanym komputerze, wiadomości nigdy tam nie docierały, a wątek czekał bez końca. Teraz wiadomość dociera raz albo wraca do swojego pola, a Brulion podaje powód, na przykład że przez minutę nie mógł połączyć się z komputerem albo że komputer nie przyjmuje już tego urządzenia. Gdy nie da się ustalić, czy wiadomość dotarła, Brulion nie wysyła jej drugi raz i mówi o tym w wątku. Zaktualizuj Brulion na obu urządzeniach.
- **Pisanie, gdy agent się uruchamia** — gdy tylko agent przyjął wiadomość, widok **Agenci** przeskakiwał do jego wątku, także podczas pisania w innym, więc tekst mógł trafić do niewłaściwego agenta. Teraz wątek otwiera się sam tylko wtedy, gdy do tego czasu nie otworzysz innego ani nic w nim nie napiszesz; to, co piszesz dalej w polu nowego wątku, przechodzi do tego wątku.
- **Czat obok strony** — zamknięcie czatu kasowało pisaną wiadomość, a pierwsza wysłana tam wiadomość zaczynała nowy wątek, nawet gdy czat pokazywał inny. Teraz tekst zostaje, dopóki Brulion działa, a wiadomość trafia do wątku, który czat pokazuje i którego nazwę podaje u góry. Nowy wątek zaczniesz przyciskiem **+** (**Nowy czat**); **Otwórz w Agentach** otwiera wątek, który widzisz.
- **Udostępnij ten komputer** — sparowane urządzenia widziały agentów dodanych przez Ciebie, ale nie mogły ich używać w swoich wątkach. Teraz tacy agenci działają tak samo jak wbudowani. Udostępnianie trwało też po zamknięciu Brulionu, a po następnym uruchomieniu nie dawało się włączyć; teraz kończy się razem z aplikacją, więc po każdym uruchomieniu włącz je ponownie. Jeśli udostępnianie było włączone w starszej wersji, po aktualizacji uruchom raz ponownie komputer: do tego czasu tamto udostępnianie nadal działa i zajmuje port.

**Rysunki, skany i załączniki**
- **Szkice w widoku Tablica** — szkic przepadał po otwarciu innego widoku, zapisany był prawie niewidoczny, a takiego z linią zakreślacza w ogóle nie dało się zapisać. Teraz szkic zapisuje się z takim kryciem, jakie widzisz, także z liniami zakreślacza, a niezapisany czeka na Twój powrót, dopóki Brulion działa; na komputerze Brulion pyta o niego przed zamknięciem. Szkice zapisane dawniej zostają blade: otwórz taki na tablicy rysunkowej, zaznacz całość i zwiększ **Krycie**.
- **Kreski tam, gdzie rysujesz** — na tablicy rysunkowej i w szkicu kreska potrafiła wylądować obok wskaźnika, pismo odręczne na telefonie zapisywało się spłaszczone, a to, co narysowano w ciemnym motywie, było w notatce ledwo widoczne. Teraz kreska jest pod wskaźnikiem przy każdym powiększeniu, a jej kolor i grubość są takie same podczas rysowania i w notatce, w której nowe kreski pióra są cieńsze niż dotąd. Starsze rysunki się nie zmieniają, ale tablica rysunkowa pokazuje je teraz tak jak notatka: kreski pióra są grubsze, a te z ciemnego motywu ledwo widoczne, dopóki ich nie zaznaczysz i nie wybierzesz koloru od nowa.
- **Obrazy i romby** — tablica rysunkowa pomijała obrazy i romby z rysunku zrobionego w Excalidraw, a linie łamane rysowała jako proste. Teraz je pokazuje. Obraz, którego nie może pokazać (na przykład dlatego, że nie ma go w notatniku, jest adresem internetowym, plikiem SVG z niektórymi rodzajami animacji albo takim, którego rysowanie trwałoby za długo), ma ramkę z napisem „Nie można pokazać tego obrazu” i zostaje w pliku.
- **Pasek zaznaczenia i rysik** — pasek z przyciskami **Grupuj**, **Duplikuj** i **Usuń** był ucięty u góry tablicy rysunkowej, a na telefonie przycisk **Usuń** był poza ekranem. Teraz cały pasek jest widoczny przy zaznaczeniu, a dotknięcie, które zaznacza kształt, nie naciska już przycisku na tym pasku. Gdy rysujesz rysikiem, dłoń oparta na ekranie niczego już nie dorysowuje do kreski ani jej nie przerywa.
- **Zapisywanie na telefonie** — gdy w notatniku było kilka zapisanych rysunków, trzeba było przewinąć tablicę rysunkową, żeby znaleźć przycisk **Zapisz rysunek**. Teraz **Zamknij** i **Zapisz rysunek** są zawsze przy jej dolnej krawędzi, a na małym ekranie jest więcej miejsca do rysowania.
- **Całe zdjęcie w skanerze** — po wybraniu **Skanuj aparatem** dolna część zdjęcia leżała poza ramką, więc dolnych narożników nie dało się przeciągnąć, a narożniki były zaznaczone w złych miejscach. Teraz widać całe zdjęcie razem z narożnikami, także na telefonie trzymanym poziomo. Brulion szuka kartki na każdym zdjęciu, także w przeglądarce i przy imporcie kilku zdjęć naraz. Gdy wybierzesz **Zachowaj stronę**, miniatura pokazuje wyprostowaną stronę.
- **PDF taki jak miniatura** — kartka sfotografowana pod kątem trafiała do PDF-a krzywa, razem z blatem wokół niej, a w systemach Linux i macOS także bez wybranego wyglądu. Teraz każda strona jest wyprostowana i ma swój wygląd, jasność i kontrast, tak jak na miniaturze. **Szarość** i **Cz-b** wyrównują teraz cienie i wybielają papier, przez co bledną też zdjęcia: dla strony ze zdjęciem, na przykład dowodu osobistego, wybierz **Kolor** albo **Oryginał**. Dłuższy bok strony ma najwyżej 3508 pikseli (300 dpi na A4), więc skany dużych zdjęć mają mniej pikseli niż dotąd.
- **Wszystkie strony skanu** — zdjęcia zaimportowane razem stawały się stronami w kolejności, w jakiej się wczytały, a strona, nad którą trwała praca, znikała po kliknięciu miniatury albo imporcie kolejnego zdjęcia. Wersja przeglądarkowa zapisywała tylko pierwszą stronę, jako obraz. Teraz zdjęcia zachowują swoją kolejność, żadna strona w ten sposób nie znika, a przeglądarka pobiera jeden PDF ze wszystkimi; nie trafia on do notatnika, więc żadna notatka nie dostaje linku. Niezapisane strony nadal przepadają bez pytania, gdy zamkniesz Brulion albo gdy Android zamknie go przy otwartym aparacie.
- **Porządki zostawiają to, co jest używane** — proponowały usunięcie obrazów i notatek, które wymienia tylko baza, rysunek, kopia konfliktu albo zaszyfrowany tekst, i takich, które pokazuje tylko tablica niedająca się odczytać, na przykład zsynchronizowana w połowie albo ze znacznikami konfliktu. Teraz takie użycia się liczą: **Porządki** podają nazwę pliku, którego nie mogą odczytać, i nie proponują tego, co wymienia jego tekst, a tuż przed przeniesieniem sprawdzają wszystko jeszcze raz, więc plik, do którego w tym czasie powstał link, zostaje. Gdy jakiegoś pliku nie da się odczytać w całości albo zaszyfrowany tekst jest zablokowany, ostrzegają, że pliki z listy mogą być tam używane, i pytają, zanim je przeniosą. Nadal proponują strony, do których prowadzi tylko zakładka albo które baza lub zapytanie jedynie wypisuje, więc przejrzyj listę, zanim coś przeniesiesz.
- **Porządki w wierszu poleceń** — `brulion-cli cleanup list` pokazuje, co może trafić do kosza i których plików nie dało się odczytać, a `brulion-cli cleanup trash <ścieżka> --allow-destructive` przenosi do kosza jeden plik z tej listy. Zaszyfrowane notatki są tam zawsze traktowane jako zablokowane, więc na liście mogą być też pliki, których używa tylko taka notatka. Agenci AI mają oba polecenia jako narzędzia serwera MCP, drugie tylko wtedy, gdy uruchomiono go z `--allow-destructive`.
- **Strona „Tablice”** — ten przewodnik opisywał menu, klawisze i gesty, których tablica nie ma. Teraz opisuje to, co jest.

**Rozszerzenia**
- **Rozszerzenia reagują na zdarzenia** — to, co rozszerzenie zgłosiło przez `brulion.on`, nigdy się nie uruchamiało. Teraz w aplikacji na komputerze i na Androidzie uruchamia się, gdy notatka zostanie zapisana albo zmieniona, zadanie zmieni status, powstanie notatka dnia, otworzysz notatnik albo inny widok, zacznie się nowy dzień lub skończy się timer rozszerzenia; włączone rozszerzenie może więc samo zacząć pisać w Twoich notatkach. Gdy Brulion jest zablokowany, reakcje czekają na odblokowanie, a w **Trybie ograniczonym** i w przeglądarce nie działają. Jeśli w ciągu godziny za dużo piszą albo za często pytają model AI, Brulion wyłącza je na tym urządzeniu i o tym mówi; żeby znów działały, wyłącz i włącz rozszerzenie na stronie **Rozszerzenia**.
- **Rozszerzenia nie nadpisują nowszego tekstu** — gdy rozszerzenie czekało na Twoją odpowiedź albo na model AI, Twoja edycja albo synchronizacja mogła zmienić stronę, a `brulion.write` zastępowało potem nowszy tekst starszym tekstem rozszerzenia. Teraz nic się wtedy nie zapisuje: rozszerzenie dostaje błąd z `stale:` i musi odczytać stronę jeszcze raz. Nie wraca też ze starym tekstem strona, którą w tym czasie usunięto, zaszyfrowano albo której zmieniono nazwę.

**Nawyki**
- **Początek nawyku** — nawyk bez `start::` liczył się od pierwszego dnia odhaczonego albo pominiętego, a cofnięcie tego wpisu przesuwało początek. Teraz liczy się od pierwszego dnia z jakimkolwiek wpisem, także z otwartym `[ ]` z szablonu dziennika albo z liczbą poniżej celu, a cofnięcie odhaczenia w widoku **Nawyki** nie przesuwa już początku. Twoje liczby mogą się przez to zmienić: realizacja zwykle wtedy spada, a nawyk taki jak „co 2 dni” może wypadać w inne dni. Żeby liczyć od innego dnia, dopisz jego datę pod linią `habit::` tego nawyku, na przykład `start:: 2026-12-01`; na stronie z `habit:` we właściwościach dopisz tam `start: 2026-12-01`, z jednym dwukropkiem.
- **Strony jako nawyki** — strona z `habit: codziennie` we właściwościach nie pojawiała się w widoku **Nawyki**, choć ten przewodnik nazywa ją nawykiem. Teraz tam jest i działa jak każdy inny nawyk. Gdy zmienisz nazwę strony w aplikacji, nawyk dostaje nową nazwę i zachowuje swoje dni; jeśli od jego pojawienia się w widoku **Nawyki** nic tam jeszcze nie odhaczono ani nie zmieniono, przechodzą tylko te odhaczenia z notatek, które są linkiem do strony, na przykład `[[Bieganie]]`. Zmiana nazwy przez `brulion-cli` albo inny program daje nowy nawyk. Jeśli w widoku jest już nawyk o tej nazwie, drugi się nie pojawia: ten, który tam jest, zachowuje swoje dni, a jeśli w widoku już coś odhaczono albo zmieniono, także swój harmonogram.
- **Nawyk usunięty i dodany ponownie** — dostawał w notatkach drugi wpis, a późniejsze zmiany w notatce nie docierały do widoku **Nawyki**. Teraz **Dodaj nawyk** wpisuje w stare wiersze wybrany harmonogram i usuwa z nich `start::`, a nawyk znów trzyma się notatki. Gdy nie da się tego zrobić, na przykład przez komentarz w tym miejscu, notatka zostaje bez zmian, a nawyk zachowuje Twój wybór. Nawyk dodany ponownie w starszej wersji zostaje taki, jaki jest, i nie trzyma się notatki.
- **Nazwy nawyków** — widok **Nawyki** pokazuje nazwę bez tagów i nawiasów linku: „Bieganie” zamiast `Bieganie #zdrowie`. Tagi zostają tam, gdzie tylko one odróżniają dwa nawyki, a w notatkach nic się nie zmienia.

**Pisanie i listy**
- **Klawisz Enter** — w bloku kodu Enter nic nie robił, a w kodzie punktu listy albo tuż po wpisanym `` ```js `` zaczynał nowy blok. Teraz zaczyna nową linię kodu (w bloku kodu poza listą Enter przed linią otwierającą i za zamykającą nadal nic nie robi), a po linii otwierającej Brulion dopisuje też zamykającą; poza listą robi to nawet wtedy, gdy przejdziesz do innego bloku bez Entera. W wierszu **Dodaj blok…** Enter nadal dodaje blok, a nową linię daje tam Shift+Enter; poza listą Brulion nie dopisuje tam linii zamykającej, więc wpisz ją samodzielnie. Gdy naciśniesz Enter na samym początku bloku, kursor zostaje teraz przy tekście, pod nowym pustym blokiem.
- **Świeżo wpisane zadania** — w zadaniu wpisanym jako `TODO kup mleko` albo `[ ] kup mleko` Enter w środku tekstu dzielił go kilka liter za kursorem i tam też trafiała wklejona lista; teraz jedno i drugie dzieje się w miejscu kursora. Odhaczenie takiego zadania poza listą dopisywało przed nim tylko `[ ]`; teraz zadanie jest odhaczone i staje się punktem listy. Puste `- [ ]` bez spacji na końcu, jak zapisują je niektóre programy, po wpisaniu czegoś zamieniało się w zwykły tekst; teraz pozostaje zadaniem.
- **Listy w innych programach** — gdy `9.` zmieniało się w `10.`, podpunkty, dalsze akapity i kod tego punktu mogły zostać z wcięciem o jedną spację za małym, przez co inne programy czytające Markdown nie uznawały ich już za jego część. Teraz przesuwają się razem z numerem. Także podpunkt utworzony klawiszem Tab w liście, która sama jest wcięta, dostaje teraz takie wcięcie, że te programy widzą w nim podpunkt. Brulion może w tym celu zapisać wcięcia tych linii od nowa; listy, których nie edytujesz, zostają bez zmian.

**Pamięć**
- **Pamięć na Linuksie** — Brulion potrafił zajmować pamięć, której już nie potrzebował, nawet gdy jego okno było schowane w zasobniku systemowym. Teraz oddaje ją systemowi, także na NixOS: po wczytaniu notatnika przy starcie, po otwarciu innego notatnika i po schowaniu okna do zasobnika; w tym ostatnim przypadku opróżnia też pamięć podręczną silnika przeglądarki. W systemach Linux, Windows i macOS zwalnia też w tych samych momentach słowniki sprawdzania pisowni, a następne sprawdzanie wczytuje je ponownie. Ile to oszczędza w całej aplikacji, jeszcze nie zmierzono.

## 0.54.0 — 24 grudnia 2026

**Tekst i dane nie giną**
- **Harmonogram fiszek, ulubione i zapisane zapytania** — trafiały na dysk dopiero przy prawidłowym zamknięciu notatnika, więc po ponownym uruchomieniu mogło ich nie być. Teraz każda zmiana jest zapisywana od razu, także na Androidzie.
- **Uszkodzone pliki** — ucięty albo nieczytelny plik nawyków, makr lub zgód na rozszerzenia był brany za pusty, a następna zmiana go nadpisywała. Teraz Brulion o tym mówi i zostawia plik bez zmian.
- **Zmiany z synchronizacji albo innego programu** — otwarty blok, komórka tabeli, właściwość, tytuł albo widok Źródło mogły wpisać na miejsce takiej zmiany swój stary tekst. Teraz pole, w którym nic nie wpisano, niczego nie zapisuje, a gdy coś wpisano, żaden z tekstów nie znika bez słowa.
- **Tryb źródłowy** — gdy notatki nie udało się zapisać, Brulion o tym nie mówił, a po wyjściu z niej tekst przepadał. Teraz o tym mówi, zachowuje tekst w edytorze, sam ponawia zapis i pyta, zanim opuścisz notatkę albo zamkniesz aplikację. W systemie macOS zakończenie z Docka i wylogowanie nadal zamykają aplikację bez pytania.
- **Notatka w osobnym oknie** — po otwarciu innego notatnika takie okno mogło pisać w tamtejszej notatce o tej samej nazwie. Teraz zapisuje wpisany tekst i zamyka się razem ze swoim notatnikiem. Gdy tekstu nie da się zapisać, okno zostaje, podaje nazwę swojego notatnika i zapisuje tekst, gdy znów otworzysz ten notatnik; przepada tylko niezapisany tekst zaszyfrowanej notatki, a Brulion o tym mówi.
- **Klawisze Vima i wklejane listy** — tekst wpisany po `o`, `O` albo `i` potrafił zniknąć, a `dd` tylko opróżniało blok. Teraz działa jedno i drugie, a lista wklejona jako zwykły tekst zachowuje swój kształt.
- **Pierwsze litery** — to, co wpiszesz tuż po otwarciu palety poleceń, już nie znika, a Enter uruchamia w niej wybrany wiersz, nie ten pod nieruchomym wskaźnikiem myszy. Ctrl+J ustawia kursor w dzisiejszym dzienniku, więc można od razu pisać.
- **Pytanie przed odrzuceniem pracy** — tablica rysunkowa, nowe wydarzenie w kalendarzu, zgłoszenie odpowiedzi AI i asystent pisania pytają, zanim zamkną się z niezapisaną pracą. Komentarze i notatki do PDF-ów zachowują szkice, dopóki Brulion działa.
- **Dzieci bloku** — w notatce, w której mieszają się tabulatory i spacje, zmniejszenie wcięcia albo przeniesienie bloku mogło zmienić, który blok jest czyim dzieckiem. Teraz w pliku jest taki konspekt, jaki widać; Brulion może w tym celu zapisać wcięcia tych bloków od nowa.
- **Konflikty** — **Zachowaj obie** wstawiało właściwości drugiej wersji w środek tekstu; teraz notatka ma jeden zestaw właściwości i oba teksty. O nowej kopii konfliktu Brulion mówi od razu.
- **Zamień wszystkie** — Brulion najpierw pyta i pomija strony zmienione od czasu podglądu, a zamianę da się cofnąć.

**Zaszyfrowane notatki i blokada aplikacji**
- **PIN nie odcina Cię już od aplikacji** — po ponownym uruchomieniu aplikacja z PIN-em pokazywała błąd zamiast ekranu blokady. W przeglądarce odświeżenie strony otwierało notatnik bez PIN-u; jedno i drugie jest naprawione.
- **Jedna blokada dla wszystkich okien** — osobne okno notatki i szybka notatka nie reagowały na blokadę. Teraz działa ona w każdym oknie, a jedno odblokowanie otwiera wszystkie. To, co właśnie wpisujesz, zapisuje się po odblokowaniu; przy blokadzie przepada tylko niezapisany jeszcze tekst w zaszyfrowanej notatce. Gdy Brulion jest zablokowany, skrypt, który nim steruje, nie dostaje nazw ani tekstów Twoich notatek.
- **Uszkodzony plik blokady** — gdy plik blokady aplikacji jest uszkodzony, Brulion otwiera się bez PIN-u, tak jak dotąd, ale teraz o tym mówi, żeby można było ustawić nowy PIN.
- **Widżety na Androidzie** — nie pokazują już zadań i tytułów, gdy Brulion jest zablokowany.
- **Zaszyfrowane notatki blokują się na czas** — otwarta zaszyfrowana notatka mogła zostać na ekranie po upływie swojego czasu. Teraz jest zapisywana i ukrywana po 5 minutach bez używania albo po czasie, który wybierzesz, także gdy komputer był w tym czasie uśpiony. Czas ustawiony wcześniej zostaje; można też wybrać 1 minutę.

**Rysunki, PDF-y i załączniki**
- **Uszkodzone rysunki** — plik rysunku, którego nie dało się odczytać, otwierał się jako pusta strona, a zapis zastępował ten plik. Teraz Brulion podaje nazwę pliku i powód, nie rusza go, a to, co narysujesz, zapisuje jako nowy rysunek.
- **Rysunki zmienione gdzie indziej** — zapis zastępował rysunek, który zmienił się na innym urządzeniu albo w innym programie, gdy był u Ciebie otwarty. Teraz Brulion o tym mówi i nie rusza pliku: zapisz swój rysunek pod inną nazwą, a będziesz mieć oba.
- **Notatki Excalidraw** — format **Notatka Excalidraw** był do wyboru, ale zapis w nim nigdy się nie udawał, podobnie jak zapis rysunku otwartego z pliku Excalidraw. Teraz jedno i drugie się zapisuje, a rysunek z pliku Excalidraw wraca do tego pliku razem ze wszystkim, czego nie zmieniono. Link do takiego rysunku, zapisany tak jak w Obsidianie, otwiera ten rysunek, a nie pustą tablicę.
- **Import z Excalidraw** — ponowny import tego samego pliku nie zastępuje już rysunku, który od tamtej pory zmieniono.
- **Porządki a bazy** — **Porządki** nie proponują już usunięcia plików `.base` jako nieużywanych załączników.
- **Porządki a inne pliki** — nie proponują już też usunięcia tablic, obrazu w tle grupy na tablicy, rysunków, zaszyfrowanych notatek, ulubionych, plików wtyczek, Twoich własnych rozszerzeń ani strony Twojego motywu.
- **Strony PDF** — pionowe strony nie są już spłaszczone, a PDF-y, rysunki i inne załączniki otwierają się we własnych podglądach.

**Rozszerzenia**
- **Pozycje menu, które działają** — **Odznacz nawyk** i **Zapisz serię** teraz naprawdę zapisują w Twoich notatkach. Pozycje, które nic nie robiły (na przykład tworzenie fiszki i Cloze), zniknęły.
- **Ustawienia i polecenia** — ustawienia wbudowanych rozszerzeń działają, polecenia, których nie ma, nie są już proponowane, a paleta poleceń ma też polecenia Twoich własnych rozszerzeń, gdy **Tryb ograniczony** jest wyłączony. **Uruchom tę wersję** włącza rozszerzenie, a `brulion.ai` w aplikacji na komputerze i na Androidzie odpowiada przez dostawcę wybranego w **Ustawieniach → AI**.
- **Strona „API rozszerzeń”** — ten przewodnik mówi teraz, których części API aplikacja jeszcze nie ma.

**Siłownia, nawyki i fiszki**
- **Jedna jednostka i jeden czas przerwy** — widok Siłownia pomijał jednostkę i czas przerwy ze swoich ustawień; teraz oba miejsca ustawiają to samo. Odhaczenie serii nie przelicza już jej ciężaru.
- **Ciężar bez jednostki** — wiersz taki jak `60 5×5` jest czytany w jednostce siłowni, trening bierze czas przerwy ze swojego planu (`przerwa::`), a krok progresji w kg albo lb jest poprawnie przeliczany.
- **Dwa treningi jednego dnia** — zapisywana seria zawsze trafiała do pierwszego z nich, nawet gdy był to bieg zanotowany w jednym wierszu. Teraz trafia do treningu, który ma to ćwiczenie albo je planuje.
- **Czas i ułamki w planach** — zaplanowana deska (`3×60 s`) zamieniała się w powtórzenia, a 61,25 kg w 61,3 kg. Teraz plan zachowuje czasy, dystanse i ciężary, a **Zapisz serię** pyta przy desce o czas.
- **Nawyki w dzienniku** — nawyk odhaczony w aplikacji jest teraz też wierszem w notatce dziennika z tego dnia, a odhaczenie zmienione w notatce widać w widoku **Nawyki**. Gdy dzień nie ma jeszcze notatki, Brulion tworzy ją z szablonu dziennika. Odhaczenia z notatek, których wersja 0.53.0 nie liczyła, teraz się liczą, więc realizacja może się zmienić; dni odhaczone w starszych wersjach zostają zrobione. Dzień, którego notatka jest zaszyfrowana, nie dostaje wiersza.
- **Harmonogramy nawyków** — harmonogramy takie jak `co 2 dni` albo `co miesiąc 15.` liczyły się jako codzienne. Teraz są czytane tak, jak je zapisano, a ten, którego Brulion nie rozumie, jest oznaczony jako problem. Realizacja liczy się od początku nawyku, a dodatkowe odhaczenia nie wydłużają serii, więc Twoje liczby mogą się zmienić.
- **Fiszki** — przełączniki **Wpisuj odpowiedź** i **Foldery jako talie** dają się teraz kliknąć, a każdy wiersz `Q :: A` w bloku jest pokazany jako osobna fiszka.

**Zadania, szukanie i pisanie**
- **Zależności zadań** — widok Zadania pokazuje, na co zadanie czeka, i oznacza brakujące zadanie albo cykl; kliknięcie `⛔` pokazuje to drugie zadanie na liście. Szczegóły zadania zostają w oknie, także podzielonym, zamiast otwierać się pod całą listą.
- **Graf** — przełącznik **Tagi** dodaje tagi, a nie jak dotąd brakujące strony.
- **Szukanie, tagi i kalendarz** — Brulion zgłasza błędne wyrażenie regularne, zamiast pokazywać brak wyników, na stronie tagu można pokazać więcej niż pierwsze bloki, a zmiana miesiąca przenosi też wybrany dzień.
- **Sprawdzanie pisowni** — notatka z wieloma nieznanymi słowami nie zawiesza już aplikacji, a poprawka zmienia kliknięte słowo, nie inne jego wystąpienie.
- **Asystent pisania** — przyciski stylu dają się teraz kliknąć, a do modelu trafiają i styl, i język, i Twoja instrukcja.
- **Agenci** — `@` w wiadomości w wątku projektu podpowiada pliki i foldery tego projektu.
- **Odpowiedzi agentów** — na obciążonym komputerze odpowiedź albo Twoje pytanie mogły zniknąć z wątku, urwać się w połowie albo pojawić się dwa razy. Teraz każde jest tam raz. Zostaje też to, co agent napisał, zanim go zatrzymasz, i wiadomość, która czekała, gdy zatrzymujesz agenta, wybierasz innego albo zamykasz Bruliona. Po pierwszej wiadomości w wątku kursor zostaje w polu, więc następną można pisać od razu.

**Android i małe ekrany**
- **Pisanie i dotyk** — pasek nad klawiaturą podąża za edytowanym polem, Enter na telefonie zaczyna w czatach nowy wiersz, w małe przyciski łatwiej trafić, a **Wszystkie strony** mają przycisk **Zaznacz**.
- **Wyjście przyciskiem Home** — tekst wpisany w pole notatki, które było jeszcze otwarte, przepadał, gdy Android później zamknął aplikację. Teraz zapisuje się przy wyjściu, a pole zostaje otwarte i można pisać dalej.
- **Przypomnienia** — ustawienia pokazują, czy optymalizacja baterii Androida może je opóźniać, i mają przycisk, żeby to zmienić.
- **Rozmiar czcionki i wyświetlacza** — ich zmiana w Androidzie przy otwartym Brulionie chowała stronę pod paskiem stanu, gubiła wpisywany tekst, a przycisk Wstecz zamykał aplikację zamiast otwartego okna. To się już nie dzieje. Pierwsze dotknięcie albo kliknięcie komórki tabeli teraz ją otwiera, także na komputerze.
- **Rozmiar czcionki i skala** — czasem Brulion po uruchomieniu pomijał rozmiar czcionki ustawiony w Androidzie, a ustawiona w Brulionie **Skala interfejsu i edytora** znikała po pojawieniu się klawiatury. Teraz jedno mnoży się przez drugie, więc jeśli używasz obu, tekst może być większy niż dotąd. **Przywróć wygląd** od razu cofa też tę skalę.
- **Rzadkie zawieszenie** — Brulion mógł przestać odpowiadać, gdy Android tworzył jego okno od nowa. Ta przyczyna jest usunięta.

**Okna, menu i wklejanie**
- **Menu pod prawym przyciskiem** — mają je karty, linki, wyniki szukania, wydarzenia w kalendarzu i wątki agentów, także po przytrzymaniu palcem albo klawiszem menu.
- **Sformatowany tekst** — tekst skopiowany ze strony WWW albo z dokumentu wkleja się jako Markdown; Ctrl+Shift+V wkleja go jako zwykły tekst.
- **Klawiatura i małe okna** — po zamknięciu menu albo okna dialogowego fokus klawiatury wraca tam, gdzie był, a menu mieszczą się w oknie. Tryb skupienia (F8) nie ściska już tekstu w wąski pasek, a ustawienie **Tryb źródłowy** działa.
- **Start i skróty** — okno otwiera się w Twoim motywie, bez błysku, menu w zasobniku systemowym jest od razu w Twoim języku, a w systemie Windows skróty przeglądarki, takie jak F5, nie przeładowują już Brulionu.
- **macOS 13.3 lub nowszy** — interfejs potrzebuje nowszego silnika przeglądarki niż ten w starszych wersjach macOS, więc podawane minimum wzrosło z macOS 11.
- **Kreski i cudzysłowy na Macu** — macOS zamieniał podczas pisania `--` na długą kreskę, a proste cudzysłowy na drukarskie, co psuło fragment CSS, zapytanie albo polecenie agenta. Teraz zostają takie, jakie wpisujesz, a własna zamiana `--` w notatkach działa w Brulionie jak dotąd.

## 0.53.0 — 20 grudnia 2026

**Zunifikowany obszar roboczy Agentów i dopracowanie widoku mobilnego**
- **Jeden pasek boczny Agentów (`web`)** — połączono tryb Kod i Agentów w jeden pasek boczny **Projekty / Urządzenia / Notatki** z 3-pikselowym koralowym wskaźnikiem aktywnego wątku (`DESIGN.md`), dwuliniowym przycinaniem tytułów wątków i zwartą jednowierszową stopką narzędzi (`Agenci · Urządzenia · Zużycie · ⚡`), usuwając zduplikowany podział pasków bocznych oraz starszą ręczną kartę ACP Agents (wykrywanie i konfiguracja pozostały w `AcpAgentsManagerModal`).
- **Centralna oś wątku, prawy dok i terminal (`web`)** — połączono zunifikowany widok wątku (żywa lista kroków planu ACP, karty zgód na uprawnienia przypięte do oczekujących kroków z surowym JSON-em i oznaczeniem niewidocznych znaków Unicode, zwijane wywołania narzędzi z diffami oraz strumieniowy renderer GFM `AgentMarkdown` z klikalnymi ścieżkami `path/to/file.rs:42`) z prawym dokiem z zakładkami **Zmiany | Pliki | Historia**, dolnym dokiem terminala PTY (poprawki kursora `cursorCol`, auto-fokusu, przewijania i obsługi Escape/fokusu w modalach), znacznikami stanu bufora offline w `RemoteThreadCanvas`, pełną higieną tokenów Nocny 2 / Papier 2 oraz dopracowaniem widoku mobilnego (`412×915`) z ukryciem nadmiarowego dolnego paska `mobile-pill` w trybie Agentów.

**Synchronizacja czatów AI i wątków agentów wyłącznie przez Tailscale/ACP**
- **Wyłączenie z synchronizacji notatnika i bezkolizyjne ID (`brulion-sync`, `brulion-app-shell`)** — wykluczono `.brulion/chats/` ze zwykłej synchronizacji notatnika (`Nextcloud/WebDAV`, synchronizacji folderu, szablonu `.stignore` Syncthinga i GitHuba) zgodnie z `docs/DECISIONS.md`; zastąpiono kolejne liczniki wątków i wiadomości identyfikatorami UTC-ms + licznik monotoniczny + 8 bajtów `brulion_crypto::system_random`, dzięki czemu restarty i niezależne urządzenia nigdy nie kolidują; dodano też przenoszenie pasujących starych plików `AI/*.md` do `.trash/` przy usuwaniu wątków `ai-note-*`.
- **Przekazywanie transkryptów, zdalne zarządzanie i bufor offline (`brulion-acp`, `brulion-ipc`, `brulion-cli-serve`, `src-tauri`, `web`)** — dodano przekazywany odczyt transkryptów `GET /acp/v1/chats/page?device=<id>` (ze ścisłym limitem rozmiaru surowego i po serializacji JSON) oraz zdalne usuwanie i zmianę nazwy wątków `POST /acp/v1/chats/delete` i `POST /acp/v1/chats/rename` (wraz z komendami `acp_remote_thread_delete` i `acp_remote_thread_rename`); ustabilizowano kanoniczne ścieżki `AI/thread--<tid>.md` między stanem aktywnym a zatrzymanym, przywrócono wznawianie zatrzymanych wątków ACP w `host_chat_send`, zatrzymywanie powiązanej sesji ACP przy usuwaniu wątku, przekazywanie `_meta["brulion/code"]` i `_meta["brulion/notes"]` oraz dodano ograniczony, atomowy (`0o600`) lokalny bufor offline (`remote-threads-cache.json`) czyszczony przy rozparowaniu urządzenia.

**Bogaty Markdown i bezpieczne linki `file://` w czacie agentów**
- **Wspólny renderer Markdown i bezpieczne rozwiązywanie `file://` (`web`)** — zastąpiono zduplikowane mini-parsery czatu w `AgentsView`, `RemoteThreadCanvas` i `ChatSidePane` wspólnym rendererem GFM `ChatMarkdownBody` (tabele z wyrównaniem, cytaty, zagnieżdżone listy, listy zadań `- [ ]` / `- [x]`, nagłówki, linie `---`, definicje linków referencyjnych, CRLF, płotki `~~~` i niedomknięte bloki kodu w trakcie strumieniowania) oraz dodano parsowanie formatowanych etykiet linków Markdown z bezpiecznym rozwiązywaniem `file://` (otwieranie plików projektu `#L10` / `#L10-L20` w zakładce Pliki oraz notatek notatnika w Brulionie, bez emitowania zewnętrznych `<a href="file://...">` i z nieklikalnym wyświetlaniem katalogów oraz ścieżek spoza notatnika).

**Osadzanie YouTube offline-first i skategoryzowane menu `/`**
- **Osadzanie filmów z YouTube offline-first (`brulion-markdown`, `brulion-app-editor`, `brulion-io`, `brulion-app-shell`, `brulion-cli`, `web`)** — dodano liniowy, ograniczony rozmiarem parser `youtubeembed` (`#![forbid(unsafe_code)]`) obsługujący składnię Obsidiana `![](url)` / `![[url|podpis]]`, makro Logseq `{{video url}}` i oficjalne fragmenty `<iframe>` (z walidacją 11-znakowego ID, znaczników czasu, list odtwarzania i Shorts oraz odrzucaniem obcych hostów i niepoprawnych znaczników); dodano karty `YouTubeEmbedCard` bez domyślnych zapytań sieciowych i z odtwarzaczem `youtube-nocookie.com` uruchamianym po kliknięciu, statyczny eksport HTML `<figure class="youtube-embed">`, typ RPC `RichYouTubeEmbedBlock` oraz pole `youtubeEmbeds` w `brulion-cli page read --rich-blocks` i MCP `brulion_page_read`.
- **Skategoryzowane menu `/` i panele `/youtube` oraz `/x` (`web`)** — usunięto obcinanie menu `/` do 14 pozycji, pogrupowano polecenia w 6 sekcji z przyklejonym nagłówkiem i 85 tłumaczeniami PL/EN/DE, dodano pełne akcje notatek Bruliona (ramki `[!TIP]` / `[!WARNING]` / `[!NOTE]-`, cytat `>`, osadzanie notatek i bloków `![[]]` / `(())`, tabele z formułą `=sum(above)`, obliczenia w linii `` `= expr` ``, `query`, Kanban `view:board`, `base`, LaTeX `math`, skróty terminów/przypomnień/alarmów `📅 ` / `⏰ ` / `⏰! `, `habit::`, `#trening`, fiszki `::`, luki Cloze `{{c1::}}`, zakreślenie tekstu, przypis `^[]`, komentarz `%%%%`, właściwość `key::`, makro `{{}}`, szyfrowanie fragmentu `AES-256` i `TemplatePickerModal`) oraz dodano wbudowane panele `/youtube` i `/x` w `BlockItem` i `BlockOutliner`.

**Zagnieżdżone drzewo folderów i nawigacja mobilna**
- **Rekurencyjne drzewo folderów i rozwijanie pojedynczym dotknięciem (`web`)** — zastąpiono płaską listę folderów na pasku bocznym desktopu (`PageTree`) i w mobilnej szufladzie (`MobileChrome`) wspólnym rekurencyjnym drzewem folderów (`folderTree.ts`) z pionowymi liniami prowadzącymi (`--brulion-tree-guide`), ikonami otwartych/zamkniętych folderów, krótkimi nazwami liści zamiast ucinanych ścieżek, rekurencyjną sumą stron w poddrzewie, automatycznym rozwijaniem docelowego folderu przy tworzeniu strony/podfolderu oraz pełnym Zwiń wszystko / Rozwiń wszystko; naprawiono mobilny błąd wymagający dwukrotnego stuknięcia przy zwijaniu folderu, domyślnie zwinięto foldery użytkownika na telefonie (chyba że zawierają aktywną stronę), naprawiono domyślne zwijanie Dzienników dla backendu Rust (`systemKind === 'journals'`), ograniczono podświetlenie `:hover` do `@media (hover: hover)` i wyeliminowano duplikat wpisu Dziennik w szufladzie mobilnej przy ukrytym dolnym pasku w trybie Agentów.

## 0.52.0 — 20 grudnia 2026

**Obrazy i osadzanie postów z X offline-first**
- **Kopiowanie, udostępnianie i wstawianie obrazów na desktopie (`web`, `src-tauri`, `brulion-android`)** — dodano kopiowanie do schowka i natywne udostępnianie obrazów z notatnika na desktopie, Androidzie i w przeglądarce (wraz z zamknięciem obejścia izolacji notatnika w `brulion-android` i ograniczeniem pamięci dekodera PNG); przywrócono pełne wstawianie obrazów na desktopie przez natywne okno wyboru plików, menu `/image`, wklejanie ze schowka oraz przeciąganie (drag-and-drop).
- **Osadzanie postów X offline-first (`brulion-markdown`, `web`, `src-tauri`)** — samodzielne linki do postów X/Twitter wyświetlają się jako lokalnie zapisywane karty działające offline z opcjonalnym (opt-in) widżetem na żywo, ścisłą walidacją domeny/piaskownicy i spójnym zachowaniem między trybem czytania a edytorem.

**Konflikty synchronizacji i niezawodność**
- **Pozycja ikony konfliktów i natychmiastowe znikanie po rozwiązaniu (`web`, `brulion-app-shell`, `src-tauri`)** — przeniesiono wskaźnik konfliktów synchronizacji bezpośrednio obok kontrolki synchronizacji oraz zapewniono natychmiastowe usuwanie rozwiązanych konfliktów z głównego okna i paska bocznego bez konieczności przeładowania.
- **Poprawka wyścigu opróżniania wyjścia PTY i poprawki ACP (`src-tauri`, `web`)** — naprawiono `PtySessionHandle` w `src-tauri/src/code_pty.rs`, aby `info()` i `snapshot()` czekały na opróżnienie obu potoków `stdout` i `stderr` do EOF przed zaraportowaniem `running = false` i `exit_code` (koniec z gubieniem końcówki wyjścia szybkich poleceń w terminalu); naprawiono także izolację cofania wątków ACP i regresje osadzania postów X.

**Sterowanie dla agentów AI: 200 komend CLI, IPC na żywo i nazwane potoki Windows**
- **`brulion-cli` 200 komend, wyszukiwanie semantyczne i TLS (`brulion-cli`, `brulion-semantic`)** — rozbudowano `brulion-cli` i serwer MCP do 200 komend, dodając `page read --rich-blocks` (w tym karty X), lokalne hybrydowe `search --semantic` (`local-ngram-tfidf-v1`) oraz pełny CRUD dla komentarzy, kosza, konfliktów, szablonów, konfiguracji i przełączników rozszerzeń; podpięto prawdziwy TLS (`rustls`) do `mcp serve` i `acp serve`, dodano `app hooks serve`, automatyczne odświeżanie notatnika MCP oraz fallback AI ze stanu powłoki.
- **Pełne IPC na żywo, Paleta komend i nazwane potoki Windows (`src-tauri`, `web`)** — zaimplementowano 13 wcześniej zaślepionych metod zdalnego IPC, parytet nawigacji/ustawień oraz prawdziwego nadzorcę Remote MCP; wystawiono przez IPC 55 komend Palety komend, orkiestrację wątków ACP i akcje na obrazach notatnika; dodano bezpieczny serwer zdalnego sterowania po nazwanych potokach Windows (`WindowsPipeControl`) zweryfikowany testami integracyjnymi na Windows CI.

**Utwardzanie bezpieczeństwa, QA i proces wydawniczy**
- **Model zagrożeń, ostrzeżenia BiDi i twarde limity parserów (`docs`, `rust`, `web`)** — dodano `docs/THREAT_MODEL.md` oraz standard zakazu zaślepek (no-stub), ostrzeżenia o znakach dwukierunkowych (BiDi) i niewidocznych w interfejsie wątków ACP, statyczny audyt rekurencji, testy drabiny limitów parserów, `scripts/devloop.sh`, ostrzejsze linty workspace (`clippy.toml`), listy dozwolonych zależności i eliminację ryzykownych `unwrap`.
- **QA menu kontekstowych/hover i standard opisu wydań (`tests`, `scripts`, `.github`)** — rozszerzono automatyczne sweepy QA desktop i mobile o kontrolki pod myszką (hover), listy rozwijane, popovery i menu kontekstowe; domknięto luki pokrycia testami jednostkowymi i ustabilizowano testy zależne od zegara ściennego we wtyczkach, frontendzie i Tauri; ujednolicono zwięzły angielski format opisu wydań GitHub.

## 0.51.0 — 19 grudnia 2026

**Panel Agentów ACP-first (tryby T3Code i Notatki)**
- **Dwutrybowy widok Agentów i własni agenci ACP (`web`, `src-tauri`, `brulion-app-shell`)** — przebudowano Agentów na panel sterowania ACP-first (BYOS) skupiony na agentach ACP (**Claude Code, Codex, OpenCode, Antigravity, Gemini CLI** oraz własnych agentach konfigurowanych przez `acp_agents_manage` i modal `AcpAgentsManagerModal`) z dwoma trybami: **T3Code** (projekty kodowe, izolowane per-wątek `git worktree` z wyborem gałęzi bazowej lub wątki Scratch — domyślnie całkowicie odizolowane od serwera MCP notatek) oraz **Notatki** (podpinający `brulion-cli mcp --vault` tylko przy włączonym dostępie do notatek); usunięto z Agentów bezpośrednie modele API i komunikaty „Skonfiguruj AI”, dodano opcje sesji ACP na żywo (`AgentsAcpOptionsBar` / `acp_session_set_option`), kolejkę/steer (`AgentsQueueBar` / `acp_session_queue`, `acp_session_resume_queue`) oraz 57 nowych tłumaczeń PL/EN/DE.
- **Auto-orkiestrator, przełącznik dostępu do notatek i delegowanie (`src-tauri`, `brulion-app-shell`, `web`)** — dodano `acp_thread_send` automatycznie dobierający i uruchamiający/wznawiający sesje ACP dla wątku (bez ręcznego klikania startu), tworzący foldery `git worktree` / Scratch, obsługujący kolejkowanie i steer w trakcie tury oraz jednorazowy kontekst przekazania historii przy zmianie agenta lub uprawnień; dodano `acp_thread_set_notes_access` pozwalający przełączać dostęp do notatek w trakcie trwania wątku (także w projektach kodowych, z czystym restartem bezczynnej sesji i przekazaniem kontekstu); dodano `acp_thread_delegate` (komenda `/delegate` i `AcpDelegateModal`) delegujący podzadania do innego agenta ACP jako podwątek w tym samym lub nowym `git worktree`; oraz rozszerzono kontrakt RPC `AgentThread` i 3-kierunkowe scalanie o wstecznie kompatybilne metadane `notesAccess`, `acpAgentId`, `acpSessionId`, `worktreePath`, `branch`, `envMode`, `targetDeviceId`, `parentThreadId`, `forkFromMessageId` i `branchLabel`.

**Autostart i pakietowanie na NixOS**
- **Rozwiązywanie wrappera NixOS i samonaprawa autostartu (`src-tauri`, `nix`)** — przy włączaniu **Uruchamiaj przy logowaniu** na NixOS ścieżki `.brulion-wrapped` z `makeWrapper` / `wrapGAppsHook3` są rozwijane do stabilnego wrappera profilu Nixa (z fallbackiem do sąsiedniego `bin/brulion` przy `nix run`), dodano `X-KDE-autostart-phase=2` oraz samonaprawę istniejących przestarzałych wpisów `~/.config/autostart/io.github.januszbit.brulion.desktop` przy starcie (bez ruszania wyłączonych wpisów, dowiązań Home Managera i własnych aktywatorów); dodano `git` i `python3` do `nativeCheckInputs` w `nix/packages/tauri.nix` oraz bezpośrednie wywołanie `python3` w testach ACP, dzięki czemu `nix build .#brulion` i testy VM NixOS przechodzą w piaskownicy; oraz wyeliminowano wyścig asynchronicznego odświeżania statusu w `MediaSemanticUi.test.tsx`.

## 0.50.4 — 18 grudnia 2026

**Poprawki UI/UX na desktopie, telefonie, tablecie i Androidzie**
- **Tablica rysunkowa, PDF, modale i tryb Vim (`web`, `brulion-app-shell`, `src-tauri`)** — naprawiono skalę krycia przy eksporcie SVG (`0..1` ↔ całkowite `5..100`, koniec z niewidocznymi rysunkami `opacity="0.05"`) i domyślnie zwinięto panel stylów rysowania na telefonie; przeniesiono modale do `document.body` z ukrywaniem natywnych pasków przewijania WebKitGTK przebijających przez okna dialogowe; zsynchronizowano `settings.vimMode` z aktywnym `vimModeEnabled` i utrzymano jednowierszowy `.shell-statusbar` w `VIM -- INSERT --`; dodano dopasowanie szerokości PDF przez `ResizeObserver` (bez ucinania lewej krawędzi na desktopie i telefonie), szerszy panel boczny 268 px dla wszystkich trzech zakładek oraz niełamany licznik `/ totalPages`; podpięto interaktywne pytania natywnej VM Luau (`brulion.choose`/`ask`/`form` z pytaniami łańcuchowymi) i poprawną kolejność diffów LCS.
- **Układ responsywny, kontrast, tłumaczenia i nakładki (`web`, `brulion-app-shell`)** — poszerzono pasek nawigacji tabletu do 90 px z dwuliniowymi wyśrodkowanymi etykietami i schowano go w Ustawieniach, Agentach i Projektach (z paskiem powrotu); naprawiono zawijanie pionowego podziału ekranu, margines 108 px w trybie z ramką, widoczność pól i przycisków w motywie Papier 2 (Integracje, Import i eksport, Publikacja), ikonę wyszukiwania w Skrótach, pełne tłumaczenia EN/PL/DE wszystkich 19 importerów, 13 eksporterów i ustawień wbudowanych rozszerzeń (`silownia`, `nawyki`, `fiszki`, `asystent`), blokowanie przycisków w `AppLockModal`, półprzezroczyste wypełnienie i arkusz stylów `ScanView`, nakładki `QuickCapture`, `TrayCalendarPopup`, `CalendarDayView`, `VaultSwitcher`, `LogsView`, `RemotePublishPanel`, odwracanie `SlashMenu`/`BlockMenu` przy dolnej krawędzi, przewijanie w `AndroidShareSheet`, polską odmianę powiadomień, wyrównanie obrazków i tło lightboxa oraz automatyczne sweepy QA desktop/mobile.

**Natywny Android i platforma mobilna**
- **Alarmy, Szybkie dodawanie, widżety, AI i gest Wstecz (`brulion-android`, `web`)** — owinięto `AlarmActivity` w `ScrollView` i przesunięto wyciszenie alarmu za pomyślne odblokowanie ekranu; powiększono cele dotykowe (`>= 44–48dp`), zamieniono emoji na wektory i dodano etykiety TalkBack w `QuickAddActivity` oraz widżetach; zabezpieczono kolejkę wpisów widżetu oraz alarmy/widżety w notatniku Dokumentacji; utrzymano usługę `AgentService` podczas zdalnych tur wraz z działającym Stop; udostępniono wybór modelu AI i parowanie z komputerem na Androidzie; przekazano ustawienia przypomnień i alarmy CalDAV do natywnego harmonogramu (w tym zaległe przypomnienia bez powtórzeń); wymuszono `uriPolicy` w linkach `brulion://`, zakres zasobów dla udostępniania, import zdjęć w `ScanView` i ukrywanie kontrolek bez uprawnień mikrofonu/kamery; ujednolicono zasoby angielskie z językiem aplikacji; naprawiono przyciski przypomnień, list i obrazów na mobilnym pasku klawiatury; oraz dodano zamykanie paneli wewnętrznych gestem Wstecz w Bazach, Szukaniu, Zadaniach, Agentach i PDF.

**Edytor, AI, tryb Kod, przypomnienia, synchronizacja i WASM**
- **Edytor, AI, tryb Kod i edycja przeglądarkowa WASM (`web`, `src-tauri`, `brulion-app-shell`)** — autozapis w trybie Źródło scala zewnętrzne zmiany zamiast je nadpisywać; zabezpieczono `page.create`, `page.extract`, Szybką notatkę, `brulion://new` i transkrypcje przed nadpisywaniem istniejących notatek i duplikatów wielkości liter; naprawiono hydrację `aiConfig`, cykl życia lokalnego `llama-server` (GGUF) i montowanie `WritingDialog`, zachowywanie częściowej odpowiedzi AI po błędzie strumienia oraz zapis nieudanych tur AI/ACP; odblokowano skróty terminala PTY w trybie Kod oraz literalne ścieżki i hunki CRLF/`--`/`++` w Gicie; w wersji WASM obrazy z notatnika wyświetlają się przez `blob:` z ponownym sprawdzeniem lokalnych zmian przed zapisem WebDAV; „Zrobione”/„Drzemka” w powiadomieniu szukają zadania na świeżo; desktopowe przypomnienia CalDAV czytają `state_dir` i zachowują dokładny moment alarmu przy zmianie czasu; strażnik usuwania obsługuje `"cancel"`; oraz ustabilizowano ustawienia Grafu, zakres kalendarza, załączniki i historię PDF/WWW.
- **Bezpieczeństwo i integralność danych (`rust`, `src-tauri`)** — powiązano zapisane hasła i tokeny WebDAV/Nextcloud, Syncthing, Git, CalDAV i celów publikacji z rodzajem celu i adresem serwera (origin); dodano sprzątanie porzuconych plików Secret Drop po awarii oraz jawne zwalnianie blokady `flock` w `OsSecretFs` przy odblokowaniu i `Drop`; dodano czyszczenie lokalnej historii strony przy szyfrowaniu zaznaczenia; zabezpieczono nieczytelne i nie-UTF-8 notatki we wszystkich zapisach, właściwościach, rysunkach, globalnej zamianie, przypomnieniach, Siłowni i automatyzacji (z zachowaniem EOL/BOM i CAS); zapisywanie `protect_salt` i częściowego manifestu publikacji po błędzie; oraz domyślny sterownik HTTP w `brulion-cli` dla publikacji i importu z chmury.

## 0.50.3 — 17 grudnia 2026

**Agenci AI i zdalne wątki (przebudowa na wzór T3 Code)**
- **Układ T3 Code na desktopie i w motywach ciemnym/jasnym (`AgentsView`, `agentsUnified`, `ChatRichCards`)** — zastąpiono piętrowe paski zakładek i stały pasek automatyzacji jednym nagłówkiem 48 px (zmiana nazwy wątku dwuklikiem i subtelne przełączniki `Kod`/`Zmiany`/`Terminal`); przebudowano pasek boczny z wyraźnym podziałem powierzchni, wyszukiwarką wątków na żywo, zwijanymi sekcjami **Projekty → Urządzenia → Notatki**, neutralnym zaznaczeniem aktywnego wątku bez koralowego paska, akcjami zmiany nazwy/usuwania po najechaniu oraz smukłą dwuwierszową stopką narzędzi; dodano wyśrodkowany Draft Hero bezpośrednio nad pływającym kompozytorem `rounded-2xl` (wybór modelu/agenta ACP, trybu, okrągły przycisk `↑`/`■` i pasek `BranchToolbar`); dosunięto pasek przewijania do krawędzi okna wokół kolumny 736 px oraz dopracowano dymki użytkownika, wcięcia list, jednowierszowe wiersze `WorkLog`/myślenia i kartę Plan + Zgoda.
- **Zdalne wątki i widok mobilny (`RemoteThreadCanvas`)** — dopasowano `RemoteThreadCanvas` 1:1 do wyglądu i zachowania T3 Code (pojedynczy nagłówek bez dublowania na desktopie, wyśrodkowana oś czasu, ciche wiersze aktywności, pływający kompozytor, panel `Zmiany` i dok terminala PTY) oraz zwinięto górną część Agentów na telefonie (`412×915`) z pięciu wierszy do jednego paska 46 px z wysuwaną szufladą wątków/zakładek i jednowierszową stopką kompozytora.

**Parowanie ACP przez Tailscale**
- **Bezkodowe parowanie w tailnecie i schemat `http://` (`brulion-cli`, `src-tauri`)** — podpięto `LocalApiWhois` i `TailnetTrust` w `brulion-cli acp serve` dla `--tailscale` i `--tailscale-serve` (z poszanowaniem `--no-tailnet-trust`, `--tailnet-user` i domyślnym `https://{dns}` dla `--tailscale-serve`); poprawiono adresy hosta Tailscale, URI parowania, kody QR i oferty `.brulion/config.json` na `http://` przez WireGuard; dodano trwały zapis przełączników Tailscale/Zaufaj w `AcpSharePanel` przez `acp_share_configure` z natychmiastowym restartem przy zmianie podczas pracy oraz przyciskiem restartu po edycji portu; dodano jawny przycisk **Sprawdź Tailscale** na czystym profilu przy zachowaniu domyślnej prywatności bez automatycznego sondowania.

## 0.50.2 — 16 grudnia 2026

**Licencja**
- **Zmiana licencji na MIT** — zmieniono licencję Brulionu w całym repozytorium, manifestach i nagłówkach źródeł z AGPL-3.0-or-later na MIT.

**Bezpieczeństwo, szyfrowanie i prywatność**
- **Zaszyfrowane notatki i blokada aplikacji** — pełne czyszczenie odszyfrowanych kopii (aktywna strona, podział ekranu, stos, spis nagłówków, bloki, backlinki, statystyki, komentarze, historia, kod QR, fragmenty inline) przy blokowaniu notatek i notatnika (`scrubLockedNotes`); usuwanie niezaszyfrowanej historii i cytatów komentarzy przy szyfrowaniu notatki; ochrona plików `.mdenc` przed regułami automatyzacji i `page.merge` oraz atomowe dodawanie tagów; odmowa niszczenia plików nie-UTF-8 w `encryption.encryptNote`; wyłączenie wycieków autouzupełniania WebView2 na Windows; pomiar opóźnienia błędnego PIN-u na zegarze monotonicznym oraz ukrywanie kluczy `key` i tekstu z deep-linków w logach.
- **Bezpieczeństwo Web, MCP, ACP i publikacji** — usunięcie `dangerouslySetInnerHTML` z podglądów SVG w czacie i kodów QR parowania oraz usuwanie instrukcji przetwarzania, komentarzy i CDATA z SVG; egzekwowanie `Origin`, `POST /mcp`, `Content-Type: application/json` i blokady aplikacji na serwerze HTTP MCP; fail-closed zakresy urządzeń ACP w strumieniach, turach i projektach; limity bufora HTTP in-flight, połączeń loopback i deadline'ów webhooków; otwieranie projektów na Windows przez `tauri_plugin_opener::open_path` zamiast `cmd /C start`; blokada zapisu i usuwania przez symlinki przy publikowaniu do folderu; oraz twarde limity głębi, alokacji i backtrackingu w `brulion-qtjson`, `brulion-pdfoutline`, `brulion-diagram`, `brulion-vim`, `brulion-periodic`, `brulion-qxml` i `brulion-dates`.

**Synchronizacja, CalDAV, Android i niezawodność**
- **Synchronizacja i CalDAV** — „Zezwól” w strażniku usuwania usuwa teraz wyłącznie zatwierdzoną listę; dodano prawdziwą synchronizację WebDAV w `brulion-cli acp serve --nextcloud`; w CalDAV naprawiono obcięte listy 507, limit 50 rund synchronizacji, fallback GET w `calendar-multiget`, wstrzymanie pustego kalendarza do potwierdzenia, alarmy w jesiennej godzinie zmiany czasu oraz normalizację `MAILTO:` niezależnie od wielkości liter; dodano sprzątanie starych plików publikacji folderowej i zachowywanie częściowego manifestu WebDAV po błędach krytycznych; dodano stronicowanie drzew Forgejo/Gitea i budżety stron Todoist oraz ochronę znaczników pęku kluczy przy błędzie odczytu.
- **Android, edytor, wtyczki i interfejs Web** — naprawiono katalog konfiguracji Tauri dla automatyzacji Androida przy zamkniętej aplikacji; zabezpieczono synchronizację folderu SAF przed rozbieżnością rozmiarów w oknie 2 s, cofaniem usunięć i równoległymi lokalnymi edycjami; zachowano końce linii CRLF, granice znaków UTF-8, klastry grafemów i kompozycję IME w edytorze, pisaniu AI, `asystent`, `fiszki`, `silownia`, `calc`, `chart`, `dataview`, `luau`, `ipcDomInput` i Web Clipperze; oraz wyeliminowano wyścigi spóźnionych odpowiedzi i historii nawigacji w `appStore`, `PdfViewer`, `DrawingBoard`, `GymView`, `GraphView`, `CanvasView`, `HabitsView`, `CalendarEventDialog`, `SearchView`, `Backups` i `CodeView`.

**Testy automatyczne i CI**
- **Rozbudowa pokrycia w całym stosie** — dodano rozbudowane testy jednostkowe, właściwościowe/fuzz, integracyjne i E2E dla skrzynek Rusta (`brulion-qurl`, `brulion-qtjson`, `brulion-qxml`, `brulion-publish`, `brulion-pdfoutline`, `brulion-rpc-tsgen`, `brulion-app-chats`, `brulion-app-sync`, `brulion-app-workspace-ops`, `brulion-caldav`, `brulion-cli-serve`, `brulion-secretdrop`, `brulion-webhook`, `brulion-host`), wbudowanych wtyczek WASM (`fiszki`, `nawyki`, `asystent`, `silownia`), `src-wasm`, `src-tauri`, pomocników JVM na Androidzie, widoków i powłoki Web, Web Clippera (złośliwe strony i spakowany Chrome), testów VM NixOS (`web-vm` i `acp-vm`), konfliktów szyfrowanych notatek Syncthing, publikacji na prawdziwym WebDAV Apache oraz E2E szyfrowania notatek (WASM + desktop).

## 0.50.1 — 16 grudnia 2026

**Wydajność zimnego startu na Androidzie**
- **Szybsza ścieżka startowa backendu (`brulion-app-shell`)** — wyeliminowano synchroniczną kompilację czterech wbudowanych wtyczek WASM podczas `extensions.list`, ograniczono liczbę czytanych plików dziennika w `journal.list` do zadanego limitu zamiast całej historii oraz dodano pamięć podręczną skanowania rozszerzeń w `app.bootstrap`.
- **Natywny start Androida i Tauri (`src-tauri`)** — przeniesiono wywołania Binder z `BrulionAndroidPlugin.load` (`ReminderNotifier.ensureChannels`, domyślne skróty launchera oraz usuwanie klikniętych powiadomień) na wątek roboczy przez `OffMainThread`, przeniesiono rejestrację zakresów zasobów notatnika i zdjęć Siłowni przed otwarcie bramki startowej oraz otwarto `StartupGate` w `finish_setup` od razu przed usługami w tle (webhooki, autostart MCP/Chat Hooks, publikator urządzeń).
- **Dwufazowy bootstrap frontendu i leniwe widoki (`web`)** — rozdzielono `useAppStore.bootstrap()` na 7 krytycznych RPC fazy 1 (`app.bootstrap`, `tree.list`, `journal.list`, `tabs.state`, `settings.get`, `lock.status`, `layout.get`) i asynchroniczną hydrację fazy 2 z ochroną przed przestarzałymi odpowiedziami przy przełączaniu notatnika i równoległych ładowaniach; wydzielono `TasksView`, `SearchView`, `AllPagesView`, `TagsView`, `CommandPalette` i `ChatSidePane` przez `lazyWithPreload` (główny pakiet JS zmalał z 1 284 kB do 1 145 kB); rozłożono w czasie preload chunków w spoczynku i opóźniono synchronizację skrótów/widżetu Androida za pierwsze malowanie ekranu.

**Poprawki mobilnego Dziennika i przeglądarki zdjęć**
- **Pełnoekranowe przybliżanie, przesuwanie i pinch-to-zoom zdjęć** — przebudowano `ImageLightbox` z ograniczonym `translate3d + scale`, dzięki czemu powiększone zdjęcia nie ucinają się u góry ani z lewej i nie zasłaniają paska narzędzi; dodano gest uszczypnięcia (pinch-to-zoom), zoom kółkiem myszy w punkcie kursora, dwukrotne stuknięcie/kliknięcie, przesuwanie przeciąganiem, reset po kliknięciu procentu oraz skróty `+`/`-`/`0`; Dziennik i Załączniki otwierają teraz wspólną przeglądarkę pełnoekranową.
- **Brak poziomego przewijania w mobilnym Dzienniku** — ograniczono kontenery `.ofm-embed`, obrazy z jawną szerokością (np. `![[zdjecie.png|800]]`), mobilne uchwyty zmiany rozmiaru oraz długie adresy URL i kod śródliniowy (`overflow-wrap: anywhere`) wewnątrz `.note-canvas--mobile` i arkusza przewijania, dzięki czemu nagłówki dni i linie podziału nie przesuwają się poza ekran.

## 0.50.0 — 15 grudnia 2026

**Agenci między urządzeniami i tryb Kod**
- **Wątki z telefonu widoczne na komputerze** — Brulion na telefonie publikuje swoje lokalne wątki (`POST /devices/publish`) i odpowiada na przekazane żądania (`GET /devices/inbox?wait=`), dzięki czemu sparowany komputer wyświetla, śledzi i steruje wątkami telefonu na żywo, a żądania zakończone przekroczeniem czasu (`504`) są czysto usuwane ze skrzynki.
- **Zdalny interaktywny terminal PTY** — zdalne projekty trybu Kod otwierają żywy terminal PTY wewnątrz `RemoteThreadCanvas` na komputerze i telefonie (kolejkowanie wejścia UTF-8, zmiana rozmiaru, zatrzymywanie, automatyczne ponowne łączenie, mobilne przyciski skrótów, `StdPtyFactory` bez `unsafe` w `brulion-cli acp serve` oraz automatyczne zamykanie sesji po wyjściu).
- **Załączniki graficzne w zdalnych wątkach** — kompozytor zdalnego wątku załącza obrazy PNG, JPEG, WebP i GIF (wybierak, wklejanie ze schowka, przeciąganie; potrójna walidacja sygnatury bajtów, rozszerzenia i limitu rozmiaru ze zlokalizowanymi komunikatami odmowy po polsku, angielsku i niemiecku), wysyła je przez `POST /acp/v1/chats/send` do agentów ACP i wyświetla w transkrypcie przez ściśle ograniczony `GET chats/picture`.
- **Niezawodność trybu Kod** — zachowano dokładną kolejność klawiszy w lokalnym terminalu PTY dzięki kolejkom FIFO i nieblokującemu wątkowi zapisu, skierowano wiadomości kompozytora projektu do podpiętych aktywnych sesji ACP, dodano odświeżanie statusu Git w panelu Zmiany po otwarciu i po zakończeniu tury agenta, naprawiono `brulion-cli app chat start --project` oraz dodano raportowanie zaznaczenia (`selection`) w `brulion-cli app`.

**Zgodność z Obsidianem, Bazy i komentarze do bloków**
- **Portale Advanced Canvas i widok mapy Baz** — natywne renderowanie portali Advanced Canvas oraz widoku mapy w Bazach Obsidiana.
- **Zaznaczanie zakresu dotykiem i zbiorczy zapis w Bazach** — dodano dotykowe zaznaczanie prostokątnego zakresu komórek z narożnymi uchwytami, pływający pasek Kopiuj / Wklej / Wyczyść (`en`/`pl`/`de`), zbiorczy zapis wielu komórek jednym wywołaniem RPC (`bases.saveCells`) podpięty także do widoków osadzonych oraz pełną dokumentację siatki klawiaturowej Baz w poradnikach, liście skrótów i `DESIGN.md`.
- **Szlify komentarzy do bloków** — dodano komentowanie bloku z zaznaczenia w trybie czytania i z menu bloku (nadające `` `^id` `` dopiero przy wysłaniu), przewijanie i podświetlanie bloku po kliknięciu odznaki wątku oraz sekcję w dokumentacji po polsku, angielsku i niemiecku.

**Szukanie, Siłownia, Fiszki, przeglądarkowy WASM i wydajność**
- **Pełnotekstowe szukanie w załącznikach** — przywrócono przeszukiwanie treści plików PDF, DOCX, PPTX, ODT i EPUB.
- **Zdjęcia Siłowni offline i pełny katalog na każdej platformie** — zapisywanie zdjęć z `free-exercise-db` lokalnie na urządzeniu (z czyszczeniem pamięci podręcznej w Ustawieniach) oraz udostępnienie pełnego katalogu 879 ćwiczeń przez RPC `gym.exercises` w `brulion-app-shell` na desktopie, Androidzie i w wersji przeglądarkowej WASM.
- **Zgodność Fiszek** — dodano odczyt stanu FSRS z `tracked_files.json` oraz obsługę kart z zakrywaniem fragmentów obrazów (picture occlusion).
- **Start na wątkach roboczych, kopie z kwarantanny WASM i tłumaczenia** — otwieranie notatników na wątkach roboczych w `brulion-app-shell` (L1), lista, pobieranie, przywracanie i usuwanie migawek z kwarantanny w Kopiach zapasowych wersji przeglądarkowej, ujednolicenie niemieckiej nazwy „Lernkarten” i nazw wbudowanych rozszerzeń, współdzielona fabryka wyrażenia regularnego tokenów między `InlineMarkdown` i `clickCaretOffset` oraz dynamiczny test zgodności komend/zdarzeń Tauri z `docs/TAURI.md` i instrukcja `--remap-path-prefix` dla wtyczek WASM.

## 0.49.0 — 15 grudnia 2026

**Wydajność, stan urządzenia i prywatność**
- **Szybszy zimny start i pamięć indeksu** — notatnik otwiera się równolegle z WebView z trwałego pliku `index-cache.bin` (parsując tylko zmienione notatki), z leniwym ładowaniem słowników, warstwy przeglądarkowej i arkuszy CSS, przyrostowym zliczaniem słów oraz wybiórczym odświeżaniem pojedynczych zmienionych plików.
- **Wspólny prywatny stan urządzenia i domyślna prywatność** — aplikacja desktopowa i `brulion-cli` współdzielą jeden prywatny katalog stanu (`<app data>/vaults/<id>`) ze spójną tożsamością pamięci podręcznej i bezstratną migracją ze starego `.brulion/state`; Android przenosi stan urządzenia poza synchronizowany folder do prywatnej pamięci aplikacji i wyklucza `vaults`, `.brulion-keystore` oraz `models` z Android Auto Backup i transferu między urządzeniami; świeże profile domyślnie blokują pobieranie obrazów z sieci (również w widokach rozszerzeń).

**Funkcje i widoki**
- **Agenci między urządzeniami i tryb Kod** — podgląd wątków agentów z innych urządzeń, strumieniowanie i zdalne sterowanie, synchronizacja wątków `.brulion/chats/`, lokalny port parowania na Windows, izolacja odpytywania Tailscale oraz odizolowane okna `previewUrl` w trybie Kod.
- **Siatka klawiaturowa Baz, dotykowe przeciąganie, komentarze do bloków i media Siłowni** — nawigacja klawiaturą, zaznaczanie zakresów, kopiowanie/wklejanie TSV, Delete i cofanie w tabelach Baz; dotykowe przeciąganie (Pointer Events) w Bazach i Kalendarzu; komentarze do bloków z odznakami, jednym zapisem i synchronizacją/kopiami; zdjęcia i filmy instruktażowe w katalogu i treningach Siłowni.
- **Fiszki, Todoist i pełny język niemiecki** — renderowanie luk fiszek (cloze) w blokach, nagłówkach, tytułach calloutów, przypisach, trybie czytania i spisie treści wraz z wagą PageRank przez `brulion.links`; import ukończonych zadań, zarchiwizowanych projektów i komentarzy z Todoist z tłumaczeniami `brulion-tr` działającymi na żywo we wszystkich hostach; pełna obsługa niemieckiego w zapytaniach, datach, priorytetach, nawykach, Web Clipperze i tekstach sklepów.

**Niezawodność, synchronizacja i paczki**
- **Rozwiązywanie konfliktów i bezpieczny zapis** — `ConflictResolver` podpięty w `brulion-app-shell` dla rysunków, tablic, Markdowna, `.brulion/comments/`, `.brulion/config.json` i `.brulion/chats/*.json` (z deterministycznym pierwszeństwem oryginalnych plików czatów); strażnicy zapisu całych notatek CAS (`page.write`, AI Apply, Android Share), ochrona niezapisanych zmian Tablicy przed przeładowaniem w tle, granice błędów Reacta, strażnik odtwarzania mediów (osadzanie wideo `.webm` i ochrona WebKitGTK) oraz poprawki edytora (pozycja kursora po kliknięciu, kliknięcia SlashMenu, bufor znaków przy podziale bloku, autouzupełnianie i `Alt+Enter` w wierszu dopisywania, reguły wpisywania).
- **Przeglądarkowy WASM, słowniki i F-Droid** — wersja przeglądarkowa WASM chroni nieodczytane i uszkodzone migawki, pilnuje zapisu z jednej karty, naprawia synchronizację WebDAV, wersjonuje zasoby WASM po identyfikatorze buildu i pokazuje zlokalizowany baner błędu zapisu z Ponów i eksportem JSON; paczki desktopowe zawierają wbudowane słowniki Hunspell `en_US`, `pl_PL` i `de_DE` (z przeładowaniem własnego słownika na żywo); przywrócone własne repozytorium F-Droid na GitHub Pages z osobnymi `versionCode` per ABI (`arm64-v8a` + `armeabi-v7a`), utwardzenie paczek Google Play i powtarzalne wbudowane wtyczki `.wasm`.

## 0.48.0 — 13 grudnia 2026

**Szybka notatka, przypomnienia i zadania**
- **Szybka notatka czyta daty i nie gubi liter** — zapisana linia z datą staje się zadaniem: „jutro o 18” dostaje przypomnienie (⏰), „w piątek” termin (📅), przez nowe RPC `journal.capture` (ten sam parser co `brulion-cli capture`), a komunikat mówi, czym linia się stała; litery wpisane, zanim okno Szybkiej notatki się otworzy, zostają, a okno chowa się zamiast zamykać, więc każde następne pojawia się od razu; `Ctrl+N` → tytuł → `Enter` zachowuje kursor i tekst wpisany po zmianie nazwy.
- **Pasek przegapionych przypomnień w dzienniku działa** — „Zrobione” kończy właściwe zadanie, „Odłóż” przesuwa właściwą linię o ustawiony czas, każda pozycja otwiera swoją notatkę, a „Odrzuć” zostaje zapamiętane (nowe RPC `reminders.dismissMissed`); punkty `- ⏰` pod zrobionymi zadaniami już się nie pokazują, powtarzane przypomnienia pokazują ostatnie przegapione wystąpienie, a alarmy są pierwsze.
- **Zadania, kalendarz i przypomnienia na Androidzie** — edycja zadania zachowuje CRLF, kod w linii i znacznik alarmu `⏰!`, a przypomnienie z samą godziną dostaje datę zadania; okienko przypomnienia w Zadaniach ma datę, godzinę, alarm i „Zapisz”, a „+1 h” przechodzi przez północ; widok dnia w kalendarzu odhacza właściwe zadanie; przypomnienia na Androidzie mają stałe klucze, a aplikacja na Androidzie nie pada już przy starcie.

**Kopie zapasowe, rdzeń i CLI**
- **Kopie i ustawienia** — kopie nie zawierają już wszystkich wcześniejszych kopii (`.brulion-backups` jest pomijany, a własny folder kopii nie dokłada archiwów tego notatnika); ponownie otwarty notatnik zachowuje ustawienia urządzenia.
- **Poprawki rdzenia i CLI** — zmiana nazwy i przeniesienie nie zapisują notatek spoza UTF-8 z U+FFFD, a odczyt nie wychodzi z notatnika przez dowiązania; `remind list` liczy w czasie lokalnym, „w pon. o 9” zachowuje godzinę, „o 24:00” jest rozumiane, a nazwy ulic i numery wersji nie są już czytane jako daty; kwoty nie gubią grosza przy połówkach; naprawiono szukanie `in:journals`/`in:pages`, ponowny import rozszerzeń `İ`/`ẞ`, długie tytuły polskie i CJK oraz `task depend` dla zadania czekającego na siebie.

**Szlify Nocny 2**
- **Znaczniki, stany i widoki** — znaczniki zadań mają ikony Lucide i daty w języku interfejsu zamiast emoji z notatki (także w trybie czytania i wynikach szukania), plus znaczniki reguł 🔁 i dat ✅/❌; stany zadań słowami („W trakcie”, „Anulowane”, „Oczekuje”), priorytety jako strzałki; równa siatka 3×2 zakładek Inspektora z „+N więcej”; kropki w wąskich komórkach miesiąca i „+N więcej” w jednej linii; przełączniki w Ustawieniach; komunikaty oznaczone ikoną; obliczenia w kolorze tekstu; ikony paska w palecie poleceń; „Kopiuj” bloku kodu, dostępne nazwy i cudzysłowy po polsku i niemiecku.

## 0.47.0 — 13 grudnia 2026

**Agenci, czat AI i zgodność z Obsidianem / Logseq**
- **Natywna obsługa Antigravity ACP/IDE, czat AI i strumieniowanie ACP** — dodano wbudowanego agenta kodującego **Antigravity** (`agy acp`, wykrywanie binarki, wskazówka `agy login`) oraz otwieranie projektu w IDE (`agy --goto`) na desktopie, w CLI i trybie Kod; zmieniono identyfikator zdarzeń ACP w Tauri v2 na `brulion://acp-event`, dodano dzielenie poleceń z cudzysłowami, zapasowe odpytywanie, czytelne karty zgód ze zwijanym surowym JSON-em i zwijane wywołania narzędzi z podglądem diffów; naprawiono strumieniowanie czatu AI oraz narzędzia SSE Ollama/OpenAI (usunięty duplikat klucza `model`/`modelOverride`), domyślny model nowych wątków i renderowanie Markdown w czacie AI.
- **Pasek narzędzi Baz Obsidiana, zakładka Stos i podział przestrzeni roboczej** — dodano pasek narzędzi w Bazach (szybki filtr wierszy bez znaków diakrytycznych, sortowanie ASC/DESC, zwijane grupowanie tabeli, `+ Nowa` dziedziczące tagi `file.hasTag(...)`, własne nazwy kolumny `file.name` oraz wyrównane do prawej kolumny liczbowe i podsumowania); dodano w Inspektorze zakładkę **Stos** ze zwijanymi kartami podglądu Markdown (`Shift+Klik` dokłada na stos, `Alt+Klik` otwiera w podziale na wiki-linkach i drzewie stron), przełącznik podziału poziomy/pionowy, zamianę paneli, przeciągany uchwyt 25–75%, pamiętany stan Właściwości na desktopie, podpowiedź liczby słów (proza vs cały dokument) i cytowanie z PDF do dziennika.
- **JSON Canvas, routing plików, ścieżka bloków w Szukaniu i widoki** — odświeżono JSON Canvas (kolorowe krzywe Béziera ze strzałkami, kontrastowe pigułki etykiet ponad kartami, żywy podgląd Markdown i właściwości w węzłach `file`, wyraźne nagłówki grup); skierowano `.base` i `.canvas` bezpośrednio do `BasesView` / `CanvasView` w `openPage`, linkach, IPC i szybkim przełączniku `Ctrl+O`; zaostrzono precyzję Szukania (odrzucanie fałszywych trafień rozmytych przy istnieniu dopasowań dokładnych lub bez znaków diakrytycznych) z okruszkami bloków nadrzędnych (` › `), pojedynczymi kartami transkluzji Markdown, czystymi przypisami `↩`, usuniętymi dublami `[#A]`/`[#B]`/`[#C]` przy odznakach zadań, aureolami etykiet w Grafie z deterministycznym układem i ucinaniem nazw w Kalendarzu bez dzielenia wyrazów.

**Przebudowa mobilna, bezpieczeństwo i stabilność**
- **Przebudowany układ mobilny (412×915) i szlify desktopu** — przywrócono pełną szerokość bogatych bloków notatki na telefonach w trybach Dokument i Konspekt (callouty, tabele, `calc`, Mermaid, LaTeX, transkluzje), zmieniono przycisk edycji na kompaktową ikonę, uporządkowano przewijalne tabele bez obcinania kolumn, naprawiono zawijanie wzorów LaTeX i przewijanie szerokich diagramów Mermaid, rozciągnięto szufladę Inspektora na pełną szerokość z siatką zakładek 3×2, ułożono zakładki Agentów w siatce 2×2 z przyciskiem Projekty, zwinięto filtry i operatory Szukania, skompaktowano pasek Baz do 2 wierszy, przeniesiono `+` w Kalendarzu do nagłówka, zwiększono wysokość Grafu, wyrównano nagłówek Dziennika, zwiększono odstęp nad dolną pigułką oraz naprawiono podpowiedź fokusu szyny desktopowej, krzywą stopki i odstępy slotów rozszerzeń.
- **Utwardzenie bezpieczeństwa, tryb Kod i poprawki WASM/Rozszerzeń** — wymuszono Blokadę aplikacji w backendzie `AppShell::handle_rpc` i serwerze IPC, wzmocniono weryfikację SHA-256 rozszerzeń i binarek `.wasm` z wykluczeniem `.stignore`, dodano ochronę przed złośliwym `brulion_alloc`, ścisłą sanitizację SVG, autoryzację `GET /mcp` i ochronę przed DNS rebindingiem, kody parowania CSPRNG bez auto-zaufania Tailscale, ochronę przed przekierowaniami SSRF w CalDAV, limit iteracji PBKDF2 oraz ochronę przed traversalem ścieżek w `io_publish`; dodano podgląd obciętych diffów (`>256 KiB`) i dokładne podświetlanie UTF-16 w Szukaniu w repozytorium, ograniczono wysokość modala zgody WASM, naprawiono pętlę przeładowań VM w Rozszerzeniach i odblokowano panele Ustawień w przeglądarkowym WASM.

## 0.46.2 — 13 grudnia 2026

**Rozszerzenia, modułowość i bezpieczeństwo**
- **Wyłączone rozszerzenia znikają ze wszystkich menu i pamiętają swój stan** — wyłączenie wbudowanych rozszerzeń (`Siłownia`, `Nawyki`, `Fiszki`, a w przeglądarce także `Asystent`) zachowuje stan po przeładowaniu w przeglądarkowym WASM i na desktopie, natychmiast usuwa je z szyny desktopowej, szuflady i pigułki mobilnej, przełącznika `Agenci ▾`, Palety poleceń oraz Ustawień → Układ i blokuje dostęp centralnie w nawigacji i RPC Rusta.
- **Modułowy runtime rozszerzeń i twarde zatwierdzenia** — dodano wspólny rejestr destynacji, generyczne sloty `<ExtensionSlot>`, `ExtensionHostView` i `replaceView` (z trwałą ochroną Ustawień i Rozszerzeń w Ruście i w Web); `extensions_vm` oraz `brulion-app-shell` uruchamiają rozszerzenia z notatnika (`page:`, `wasm:`, `file:`) i nadpisania wbudowanych dopiero po włączeniu i jawnym zatwierdzeniu (obejmującym także hash towarzyszącej binarki `.wasm`), wyładowują wyłączone rozszerzenia i nie instancjują niezatwierdzonych plików WASM podczas listowania.

**Trwałość danych, powłoka i poprawki UI/UX**
- **Strukturalny zapis w WASM i na desktopie** — zastąpiono ręczną listę zapisu WASM monotoniczną rewizją `TrackingFs` (`persistenceRevision()`), dzięki czemu każda mutacja RPC zapisuje się w IndexedDB; otwieranie/zamykanie dokumentacji offline nie kasuje już notatnika użytkownika, produkcyjny WASM nie spada po cichu do atrapy, desktopowy `shell-state.json` zachowuje wszystkie 6 sekcji automatyzacji (sekrety w keychainie) oraz nieznane klucze, `TrackingFs` tłumi własne echa watchera dla wszystkich RPC, a usunięte nawyki `#nawyk` z Markdowna dostają tombstones.
- **Klawiatura powłoki, stos nakładek, karty i tablet** — terminal trybu Code przejmuje skróty (`Ctrl+W`, `Ctrl+N`, `Ctrl+K`, `?`, `Alt+strzałki`), ekrany Intro/Start blokują skróty w tle, wspólny stos nakładek zamyka na `Escape` tylko wierzchni modal z poszanowaniem `preventDefault()` pól wewnątrz i pułapką `Tab` w szufladach mobilnych, zamknięcie aktywnej karty lub usunięcie strony wybiera sąsiada bez nadpisywania `tabs[0]`, a tablet (`720–899 px`) zyskuje wysuwany prawy arkusz Inspektora (`Ctrl+\`).
- **Edytor, kalendarz i szlify Nocny 2** — ograniczono fiszki `::` do talii, naprawiono lokalne daty w `{{date}}`/Szybkim przechwytywaniu/„za godzinę” o północy, poprawiono podpowiedzi dat, kompozycję IME, Backspace za zwiniętym blokiem, pozycjonowanie popoverów, deduplikację kalendarza (z zachowaniem alarmów i wielu godzin) oraz komunikat CalDAV w przeglądarce; wdrożono regułę One Warm Light w Inspektorze i Palecie, naprawiono przepełnienie w Rozszerzeniach, usunięto podwójny nagłówek „Motyw”, przywrócono uczciwe „To urządzenie” w szufladzie telefonu i usunięto monospace z komunikatów tekstowych.

## 0.46.1 — 12 grudnia 2026

**Poprawki edytora, widoków i interfejsu**
- **Edytor, cofanie i sprawdzanie pisowni** — naprawiono utratę edycji po `ArrowUp`/`ArrowDown` na granicy bloku, wyeliminowano fałszywy komunikat konfliktu przy `Ctrl+Z` po normalizacji zapisu, naprawiono sekwencję `Escape` → `Ctrl+Z` i skok z wyników wyszukiwania do docelowego wiersza, poprawiono tryb skupienia (`F8` + `Escape`), przypięte karty (`Ctrl+W`), własne skróty klawiszowe, przywracanie fokusu w modalach i zapis niezapisanych zmian przy zamykaniu aplikacji oraz wyłączono automatyczne podkładanie angielskiego słownika `en_US`, gdy słownik języka interfejsu jest niedostępny.
- **Podgląd PDF na Linuksie, Ustawienia i poprawki widoków** — zastąpiono pusty `<iframe>` PDF w WebKitGTK rendererem canvas w Załącznikach i kartach PDF; rozdzielono przewijanie nawigacji i treści w Ustawieniach; naprawiono sekcję „Zaległe” w zakładce Dzień Inspektora; poprawiono Kompozytor notatek, Nagrywanie audio, Edytor tabeli, Slajdy (ignorujące `---`/`--` w blokach kodu), Przeglądarkę WWW, tryb Czytania (bez podwójnego `<h1>`), zlokalizowane liczniki na pasku stanu, synchronizację daty w kalendarzu zasobnika, Bazy na telefonie, dostępność i etykiety przełączników oraz sanitizację SVG w kartach czatu AI.

**Poprawki Androida, przeglądarkowego WASM i backendu desktopowego**
- **Alarmy i natywny plugin Androida** — oddzielono 90-dniową synchronizację przypomnień Androida od kursora miesiąca w Kalendarzu, dzięki czemu przeglądanie miesięcy nie kasuje zaplanowanych alarmów AlarmManager; wprowadzono 24 poprawki w pluginie Kotlin obejmujące dźwięki przypomnień, blokadę aplikacji (`FLAG_SECURE` i biometrię), marginesy alarmów i IME na Androidzie 15/16, przywracanie gestu Wstecz po wznowieniu, atomowe zapisy folderów, weryfikację odbiornika automatyzacji, czyszczenie szkicu Quick Add, porcjowane sprawdzanie pisowni oraz scalanie manifestu Androida.
- **Przeglądarkowy WASM i E2EE** — dodano utrwalanie kopii zapasowych i ustawień w migawkach WASM, zablokowano nieszyfrowaną wysyłkę WebDAV przy włączonym E2EE, naprawiono formularz odszyfrowywania WebCrypto BRL1 na opublikowanych stronach, ustrukturyzowano błędy RPC i czyszczenie `vault.close`, przełączono daty w runtime PWA na czas lokalny oraz zabezpieczono budowanie przed `wasm-opt < 117`.
- **Backend desktopowy Rust i Tauri** — dodano nagłówek `anthropic-version` w `brulion-ai`, utwardzono terminal PTY na Linuksie (`TIOCSCTTY`, `SIGHUP`, pełny zapis), poprawiono przeciąganie okna, autostart AppImage, deduplikację `brulion://capture`, odporność przypomnień D-Bus, izolację ochrony usunięć na notatnik, odczyt strumieni PDF 1.5+ ObjStm, strażnika pustego pliku WAV oraz bezpieczne ścieżki pęku kluczy.

## 0.46.0 — 12 grudnia 2026

**Nowe i powrót z 0.38**
- **Kreator startowy i ekran początkowy** — pierwsze uruchomienie prowadzi przez 4 kroki konfiguracji (język, wygląd i kolor akcentu, przypomnienia i uprawnienia, tryb notatek i folder notatnika), a ekran startowy pokazuje ostatnie notatniki ze statusem folderów, akcjami Wskaż / Usuń z cofaniem oraz skrótami do Nextcloud, GitHuba i importu.
- **Zgodność ze starszymi notatnikami Qt i Nextcloud** — aktualizacja z przed-rustowego Brulionu zachowuje konfigurację synchronizacji Nextcloud, poprawnie wyświetla istniejące obrazki i pliki PDF (w tym linki `#page=N`), otwiera linki do `.pdf`, `.canvas` i rysunków `.svg`/`.excalidraw` oraz wczytuje dawne rozmowy `AI/*.md`.
- **Sekrety poza historią schowka** — klucze odzyskiwania, klucze linków URI, tokeny webhooków i kody parowania kopiują się jako dane poufne (`x-kde-passwordManagerHint` na Linuksie, ukryty schowek na macOS, wykluczenie z historii na Windows, brak podglądu na Androidzie).
- **Odzyskiwanie okna WebView na Linuksie** — po zakończeniu procesu strony WebKitGTK aplikacja sama przeładowuje widok (do trzech razy na minutę) i wyświetla powiadomienie zamiast zamrożonego okna.

**Poprawki edytora, dziennika i aplikacji**
- **Wpisany tekst w bloku nie znika** — tekst wpisywany w bloku i w wierszu nowego bloku zapisuje się przy zmianie widoku skrótami (`Ctrl+,`, `Ctrl+J`, `Ctrl+W`, `Ctrl+Tab`), z zasobnika lub przez link; gdy inny program (Syncthing, Nextcloud, zewnętrzny edytor) zmieni stronę — a nawet edytowany właśnie blok — Twój tekst zostaje zachowany tuż pod nim wraz z powiadomieniem.
- **Dni, tygodnie i miesiące bez pustych plików** — otwarcie dnia dziennika bez notatki (Przejdź do dnia, Kalendarz, Wczoraj / Jutro) albo otwarcie Ten tydzień / Ten miesiąc pokazuje szablon i tworzy plik dopiero przy pierwszej zmianie.
- **Niezawodne zdarzenia, Szukaj i nawigacja** — subskrypcja zdarzeń desktopowych działa raz przez cały czas życia okna (linki `brulion://` uruchamiają się raz bez dublowania stron, sprawdzanie aktualizacji nie powtarza się po każdej edycji, żądania zdalnego sterowania nie giną); Szukaj od razu przyjmuje wpisywanie; polecenia nawigują raz; okno źródła rozszerzenia od razu pokazuje kod; macOS śledzi notatniki przez dowiązania symboliczne; a gest Wstecz na Androidzie zamyka arkusz udostępniania.
- **Zdalne sterowanie i testy E2E** — `brulion-cli app` (`find`, `click`, `type`, `key`, `wait`, `inspect`, `screenshot`) oraz `--size WxH` obsługują żywe okno desktopowe wraz z prawdziwymi zrzutami PNG WebKitGTK na Linuksie, wsparte automatycznymi testami E2E prawdziwej aplikacji na Linuksie, macOS, Windows i emulatorze Androida oraz generowaniem typów RPC z Rusta do TypeScriptu.

## 0.45.1 — 11 grudnia 2026

**Powrót z 0.38**
- **Strumień dziennika** — każdy dzień zaczyna się od razu od daty, plakietki Dziś / Wczoraj, przycisku „Otwórz jako stronę” (kliknięcie daty też otwiera stronę) i bloków tuż pod nią, z licznikiem „N dni z notatkami” i „Przejdź do dnia…” nad dniami oraz cienką linią między nimi. Pole szybkiej notatki, karty tygodnia/miesiąca, pasek Dziś, Plan/Zadania dnia i Rok temu znikają ze strumienia i pozostają dostępne w zakładce Dzień w panelu bocznym, na pasku stanu, w palecie poleceń oraz w „Przejdź do dnia…”.
- **Kliknięcie brakującego `[[linku]]` tworzy stronę** — kliknięcie nierozwiązanego `[[wiki-linku]]` w notatce, trybie Czytania, dzienniku, Zadaniach, fiszkach i komórkach tabel najpierw sprawdza aliasy w nagłówku, a w przeciwnym razie tworzy nową pustą stronę (zachowując ścieżki folderów i używając szablonu dziennika dla dat, bez tworzenia stron z brakujących załączników i bez zapisu do dokumentacji).

**Pakowanie**
- **Android i Nix** — mniejsze pakiety APK dzięki odchudzeniu `libc++_shared.so` i równoległemu budowaniu per ABI; flake Nixa uporządkowany z `flake-parts`, `import-tree` i `git-hooks-nix` przy identycznych pakietach i modułach.

## 0.45.0 — 11 grudnia 2026

**Powrót z 0.38**
- **Aktualizacja z Brulionu 0.38 zachowuje notatnik** — pierwsze uruchomienie po aktualizacji z aplikacji Qt, na komputerze i na Androidzie, otwiera dotychczasowy notatnik z listą ostatnich notatników, językiem, motywem i kolorem akcentu. Nowe instalacje podążają za jasnym lub ciemnym motywem systemu.
- **Tryb Dokument** — notatki z `brulion: document` otwierają się jako ciągły tekst ze zwykłymi listami (•, 1.). Przełącznik nad notatką ma pozycje Dokument · Konspekt · Źródło · Czytanie, a tytuł nie powtarza się jako nagłówek.
- **Paleta poleceń i skróty** — wróciło około 25 poleceń (dziennik wczoraj i jutro, wstecz i dalej, karty, zmiana nazwy, kosz, kopiowanie linku, historia, eksport, kod QR, tryb notatki, motyw systemowy, język, O programie) oraz Alt+←/→, Ctrl+W, Ctrl+Tab i F2.
- **Jedna karta podczas przechodzenia** — otwarcie widoku lub strony zastępuje bieżącą kartę; nową otwiera Ctrl+T albo Ctrl+Enter w szybkim przełączniku.

**Poprawki**
- **Enter nie psuje już polskiego tekstu** — dzielenie bloku, wcięcia i reguły pisania liczyły pozycję kursora źle po literach takich jak ą czy ż i po emoji.
- **Obliczenia w dzienniku** — bloki `calc`, formuły w tabelach i osadzenia w dniach dziennika znów pokazują wyniki.
- **Sprawdzanie pisowni z prawdziwymi słownikami** — słowniki Hunspell zainstalowane na komputerze zamiast krótkiej listy słów, która podkreślała poprawne wyrazy; bez słownika działa sprawdzanie systemowe.
- **Fiszki** — `::` w kodzie, komentarzach i wzorach nie tworzy już karty, wróciły zagnieżdżone talie, a obie strony karty pokazują formatowanie i linki.
- **Czytelne listy** — Zadania, Tagi, kalendarz i panel boczny pokazują linki i tekst zamiast surowego Markdownu.
- **`brulion-cli app`** znów znajduje działającą aplikację na komputer; zip wersji przeglądarkowej działa pod każdą ścieżką.

## 0.44.2 — 10 grudnia 2026

**Poprawki mobilne i konspektu**
- **Brak przypadkowego zaznaczania bloków przy przewijaniu dotykiem** — ograniczono zaznaczanie pasmowe wierszy konspektu wyłącznie do myszy, dzięki czemu przewijanie palcem lub rysikiem nie zaznacza bloków ani nie zawiesza kotwicy po `pointercancel`; dodano czyste anulowanie przytrzymania kulki na `pointercancel`, przewinięcie kontenera lub ruch palca (`> 8 px`); podniesiono próg celowego przytrzymania do `500 ms`; zapobieżono natychmiastowemu odznaczaniu lub powiększaniu bloku przez końcowy `click` oraz wyłączono konkurencyjne zaznaczanie tekstu podczas przeciągania i trybu zaznaczania bloków.

## 0.44.1 — 10 grudnia 2026

**Poprawki i edytor**
- **Autozapis w trybie Źródło, tryb Czytania, bloki `query` i bogaty edytor** — dodano automatyczny zapis i flush przy przełączaniu trybu lub strony w Source (`Ctrl+S`); pełne renderowanie calloutów, tabel GFM, bloków kodu, `query`/`dataview`/`calc`/`mermaid`/`chart` i zadań wielostanowych w trybie Reading; ewaluacja wbudowanych bloków ```` ```query ```` w konspekcie; piętrowe granice w `\sum`, obliczenia śródliniowe `` `= expr` `` i Markdown w komórkach tabel; usunięcie duplikowania surowych emoji metadanych obok chipów zadań; ujednolicone liczniki słów w nagłówku i `StatusBar`; ochrona przed pustym tytułem oraz odrębny styl nierozwiązanych `[[wiki-linków]]`.
- **Kompaktowy nagłówek strony, foldery, skróty i układ** — zastąpiono 7-wierszowy nagłówek strony na desktopie jednym zwartym paskiem, zwijanymi Właściwościami, pogrupowanym menu `⋯` i wyciszonym trybem Reading; dodano tworzenie folderów i przenoszenie stron (`folder.create` / `page.move`) z menu kontekstowego drzewa; przywrócono skróty `Ctrl+,`, `Ctrl+/`, `Ctrl+E`, `Ctrl+T` i fokus tytułu po `Ctrl+N`; usunięto przesunięcie ikon lewego paska przy najechaniu; naprawiono układ narzędzi i zoomu w *Szkic / Rysunek*; dodano przewijalny pasek kart ‹ ›; naprawiono wieloliniową edycję bloków na telefonie oraz dodano **Bazy** do mobilnej szuflady.

**Przeglądarkowe WASM, trwałość i szlify**
- **Trwałość ustawień, zmiana języka na żywo, korektor pisowni, reset notatnika i kopie WASM** — zapis motywu i języka interfejsu po przeładowaniu; natychmiastowe odświeżanie wszystkich zlokalizowanych widoków po zmianie języka (w tym niemieckie `Woche` i tag `#trainingsplan`); rozbudowane wbudowane słowniki EN/PL/DE z fleksją; pełny reset stanu po zmianie notatnika; natychmiastowe odświeżanie Kalendarza i alarmów; naprawiony *Widok na żywo* wtyczek WASM; dodane **Pobierz ZIP** i **Migawka przeglądarki (JSON)** w Ustawienia → Kopie; usunięty błąd otwierania Import / Eksport; deduplikacja i auto-ukrywanie toastów; aktualny zegar w `MemFs`; pomijanie `tasks: ignore` w licznikach zadań oraz poprawki przełączników, podświetleń/liczników Tagów, statusu PIN w Bezpieczeństwie, Inspektora, chipów wyszukiwania, pól modali, przełączników segmentowych, ucinania w Gym/Nawykach/Wszystkich stronach/Agentach/Kalendarzu oraz odmiany liczebników.

## 0.44.0 — 10 grudnia 2026

**Nowe**
- **Pełna zgodność z przed-rustowym Brulionem: edytor, widoki i ustawienia** — przeciąganie bloków i operacje zbiorcze w outlinerze, BlockMenu, pisownia, WritingDialog, wielostanowe zadania, autouzupełnianie, Vim i FindBar; bogate bloki śródliniowe, interaktywne tabele/bazy, typowane właściwości i kafelki mediów; `ScanView`, rysowanie rysikiem/zakreślaczem w `DrawingBoard`, podgląd `PdfViewer` na `<canvas>`, tryb Kod z PTY i etapowaniem kawałków Git, Tablica z zaznaczaniem wielokrotnym/wyrównywaniem/eksportem PNG+SVG oraz ujednolicone menu i Ustawienia z motywami, układem i skrótami (0 niepodpiętych bibliotek rdzenia).
- **Przypomnienia, CalDAV, produktywność, sync, kopie i import/publikacja** — harmonogram przypomnień na desktopie i pełne **Ustawienia → Przypomnienia**; widoki Dnia i Tygodnia w Kalendarzu, wielokontowy CalDAV (CRUD/RSVP) i alarmy VALARM; trwałe filtry/zapytania/czas w Zadaniach, kalendarz i mapa ciepła Nawyków, optymalizator FSRS/wpisywanie odpowiedzi/statystyki Fiszek oraz dedykowany widok **Siłownia**; harmonogramy sync i kopii w tle, strażnik usuwania, scalanie trójstronne, systemowe pęki kluczy, kreatory Git, import z chmury, eksport PDF/BRL1, zdalne publikowanie, skaner QR i Web Clipper.
- **Lokalny LLM (GGUF), czat AI, ACP, Whisper, automatyzacje, MCP i wtyczki** — lokalne modele GGUF na urządzeniu, strumieniowy czat AI z narzędziami notatnika i raportami AI, zdalne udostępnianie agentów ACP, lokalne wyszukiwanie semantyczne E5, dyktowanie Whisper i odtwarzacz mediów; reaktywne reguły automatyzacji, makra użytkownika, sloty UI rozszerzeń, nadzorca serwera MCP i serwer Chat Hooks.

**Platformy, PWA i pakowanie**
- **Pełna zgodność platform Android i Desktop** — widżety ekranu głównego Androida, Share Target, kafelki Szybkich ustawień, Quick Add, biometria, obsługa SAF i usługi w tle; desktopowy serwer CLI IPC, okno szybkiej notatki, podgląd kalendarza z zasobnika, odłączane okna stron, globalne banery minutnika i aktualizacji, przeglądarka dziennika zdarzeń i kreator powitalny.
- **WASM PWA, funkcje przeglądarkowe i manifesty pakowania Tauri v2** — instalowalna aplikacja PWA (`manifest.webmanifest`, offline `sw.js`, ikony PNG, baner instalacji/aktualizacji, pigułka paska stanu i karta PWA w **Ustawienia → Aplikacja**); synchronizacja WebDAV/Nextcloud ze wskazówkami CORS, bezpośredni czat AI (OpenAI/Ollama/Anthropic), GitHub/CalDAV, publikowanie `BRL1` przez Web Crypto, hybrydowe szukanie semantyczne, lokalne automatyzacje, adnotacje PDF i powiadomienia Web Notifications; wszystkie 6 manifestów pakowania (Flathub, F-Droid, Homebrew, AUR, Winget, Inno Setup) zmigrowane do Tauri v2.

## 0.43.0 — 9 grudnia 2026

**Nowe**
- **Bezstratna zgodność z Obsidianem i powłoka RPC ze 133 metodami** — bezstratne otwieranie, import i dwukierunkowy eksport `obsidian-zip` (zachowuje `.canvas`, `.base`, `.excalidraw`, `.obsidian/*.json` i `snippets/*.css` z przepisywaniem ścieżek przy przenoszeniu); pełny Obsidian Flavored Markdown (wymiary obrazków, wszystkie 13 zwijanych rodzin calloutów, przypisy, matematyka KaTeX, 15 typów diagramów Mermaid w czystym Ruście, lightbox, `cssclasses`, 6-kolorowe zakreślenia); dedykowane **Obsidian Bases** (Tabela/Tablica/Karty/Lista/Kalendarz), edytor **JSON Canvas 1.0** z eksportem SVG, karta **PDF**, **Przeglądarka WWW** z wycinkami, typowane **Właściwości YAML** i **Wszystkie właściwości**, operatory wyszukiwania Obsidiana i **Wyjaśnij wyszukiwanie**, znajdź i zamień w pliku, **Kompozytor notatek** (Scal/Wyodrębnij), **Slajdy**, **Rejestrator audio**, **Wizualny edytor tabel**, klikalny Spis treści / Przypisy / Niepołączone wzmianki / Linki wychodzące / Graf lokalny w Inspektorze, rozbudowany **Graf globalny**, **Zakładki**, **Unikalna/Losowa notatka**, żywe **Snippety CSS**, **Własne skróty**, **Obszary robocze**, **Karty stosowe**, podział w prawo/w dół, liczniki na pasku stanu oraz **Tryb ograniczony** (133 metody JSON-RPC i 19 widoków na desktopie, Androidzie i w Web WASM).
- **Środowisko wtyczek WebAssembly (`wasmi`) w czystym Ruście i 4 wbudowane wtyczki w WASM** — dodano `brulion-wasm-plugins` nad `wasmi` z ABI v1 (JSON-over-memory), piaskownicą paliwa i pamięci, interaktywnym zawieszaniem/wznawianiem (`ask`/`choose`/`form`/`ai`), notatkami wtyczek w specjalnym folderze (`Wtyczki/`, `Plugins/`, `Erweiterungen/` z blokami `wasm+gzip` lub towarzyszącymi plikami `.wasm`), SDK w Ruście (`plugins/brulion-plugin-sdk`) oraz przeniesiono wszystkie 4 wbudowane wtyczki (**Nawyki**, **Siłownia**, **Fiszki**, **Asystent AI**) na `wasm32-unknown-unknown` działające identycznie na desktopie, Androidzie, `brulion-cli` (nowe polecenia `wasm list`, `wasm pack`, `wasm check`, `wasm run` — łącznie 187 poleceń) i w przeglądarkowym WASM obok Luau.
- **Tworzenie, usuwanie notatników i wbudowana dokumentacja offline** — dodano tworzenie i bezpieczne usuwanie wielu notatników (`vault.delete`, z wyborem usunięcia z listy albo folderu na desktopie/Androidzie oraz usuwaniem z pamięci przeglądarki i zapisem wielu notatników w snapshotach Web WASM), wbudowaną skompresowaną (DEFLATE) dokumentację offline (`docs/guide/pl`, `en`, `de`, po 35 stron na język) dostępną z przełącznika notatników, paska bocznego, szuflady, Ustawień, Palety poleceń i pod `Ctrl+Shift+B`, a także poprawiono rozwiązywanie wikilinków z `#nagłówek` i `^blok`.

**Pakiety i poprawki mobilne**
- **Smukłe pakiety Android APK per ABI i kompresja wbudowanych zasobów** — rozdzielono paczki sideload na podpisane APK `arm64-v8a` i `armeabi-v7a` ze skompresowanymi bibliotekami `.so` (DEFLATE) i `lld --icf=safe` przy zachowaniu uniwersalnego `.aab` 4-ABI z wyrównaniem 16 KB dla Google Play, a źródła wbudowanych rozszerzeń i katalogi danych są kompresowane przy budowaniu i leniwie rozpakowywane przy pierwszym użyciu.
- **Stabilność widoku klawiatury IME na Androidzie 15/16 oraz poprawki mobilnych Ustawień i Sync** — usunięto przesuwanie visual viewport i pustą lukę przy otwieraniu klawiatury w Chromium M139+ (`AndroidInsetsObserver` + `interactive-widget=resizes-content`), zablokowano fałszywe przełączanie pionowego telefonu w tryb poziomy podczas pisania, dodano przewijanie aktywnych pól formularzy (również w Ustawieniach), wyeliminowano poziome ucinanie przycisków i ścieżek w mobilnych Ustawieniach oraz poprawiono kontrast i tłumaczenia w **Ustawienia → Synchronizacja**.

## 0.42.3 — 8 grudnia 2026

**Android i ergonomia ekranu dotykowego**
- **Natywny gest Wstecz Androida, dokowanie nad IME, tryb poziomy (landscape) i `fontScale`** — dodano `AndroidBackHandler` (`OnBackPressedCallback`) z priorytetowym zamykaniem (popover → modal → szuflada/inspektor → edycja → historia → wyjście z aplikacji) oraz `AndroidInsetsObserver` płynnie dokujący `MobileKeyboardBar` nad klawiaturą Androida 15/16; obrót telefonu do poziomu zachowuje powłokę mobilną z marginesami wycięcia zamiast 3-panelowego desktopu, a typografia skaluje się przez `rem` zgodnie z systemowym `fontScale`.
- **Dolne arkusze (bottom sheets) i dotykowa Paleta poleceń** — wybór modelu w **Agentach**, menu akcji strony oraz menu `/` / `[[` / `#` / daty działają na telefonie jako pełnoszerokościowe arkusze nad `MobileKeyboardBar` lub dolną pigułką; w **Palecie poleceń** i **Szybkim przejściu** zastąpiono nieklikalny `Esc` przyciskiem `×` i ukryto desktopowe skróty klawiszowe.
- **Odchudzeni mobilni `Agenci` i uporządkowane `MobileChrome`** — skrócono mobilny nagłówek **Agentów** z 7 pięter do 2 zwartych pasków z dolnym arkuszem **Wątki i urządzenia** i mobilnym pustym stanem w **Projektach**; główne zakładki pigułki nie pokazują już strzałki `←`, na ekranach podrzędnych `←` zastępuje awatar `(B)`, przycisk Inspektora przeniesiono do górnego paska (bez konfliktu z gestem krawędziowym), dodano `role="dialog"` i `×` w Inspektorze, stopka synchronizacji otwiera **Ustawienia → Synchronizacja**, a powielone H1 na widokach pobocznych zostały ukryte.

**Poprawki i widoki codzienne**
- **Wcięcia outlinera, szybkie przypomnienia `⏰` w Zadaniach, Szukaj, Kalendarz, Rozszerzenia/Tagi/Bruliony i Graf/Tablica** — zarezerwowano lewy slot na strzałkę zwijania, dzięki czemu podrzędne bloki mają wyraźne wcięcie pod rodzicem na telefonie i desktopie; ukryto martwy przycisk `Dziś` w pustym dzienniku; dodano szybkie presety `⏰` (`09:00`, `14:00`, `18:00`, `Za 1 godz.`, własna godzina) i sekcję `Bez terminu` w **Zadaniach**; dodano ostatnie strony i popularne tagi w **Szukaj**; czytelny nagłówek dnia i gest swipe miesięcy w **Kalendarzu**; naprawiono układy **Rozszerzeń**, **Tagów** i **Brulionów**; zwinięto mobilne filtry **Grafu** i narzędzia **Tablicy**; poprawiono puste stany **Nawyków**/**Fiszek** oraz polską odmianę liczebników.

## 0.42.2 — 8 grudnia 2026

**Nowe**
- **Dynamiczne dodawanie bloków w stylu Logseq** — zastąpiono dolny formularz dodawania bloku na stronach blokiem „ghost” (`Dodaj blok…` / `Kliknij, aby napisać…`) i klikalną pustą przestrzenią pod treścią (również pod każdym dniem w Dzienniku); ciągłe pisanie przez `Enter`, wcięcia `Tab`/`Shift+Tab`, zadania `Ctrl+Enter`, cofanie wcięć i łączenie `Backspace`, przechodzenie `ArrowUp`/`ArrowDown`, skok z tytułu strony przez `Enter`, automatyczne sprzątanie nietkniętych pustych bloków oraz autouzupełnianie `[[`/`#`/`/`.

**Poprawki**
- **Rozszerzenia Luau i AppImage na nowoczesnym Linuksie** — wymuszenie `LC_NUMERIC=C` przed inicjalizacją GTK usuwa błędy `Malformed number` w `silownia.luau` i `asystent.luau` na polskim i niemieckim locale; zastąpienie starego `AppRun.wrapped` przenośnym launcherem bash eliminuje `SIGSEGV` paczek `AppImage` na glibc 2.41–2.44+ (NixOS, Arch, Fedora).
- **Inspektor, Ustawienia, Rail, Agenci, Dziennik i Szukaj** — dynamiczny zlokalizowany pasek tygodnia `Dzień` w Inspektorze, żywa wersja aplikacji w **Ustawienia → O aplikacji**, przewijany lewy Rail z przypiętą stopką (brak ucinania **Ustawień** przy 800 px), karta startowa **Agentów** z przyciskami `+ Nowy wątek w notatkach` i `+ Nowy wątek w projekcie` (desktop i telefon), zwijanie pustego skrótu `Dziś` oraz jednoliniowe zakładki.
- **Android 16 (edge-to-edge, Szukaj i domyślny notatnik)** — przekazywanie natywnych `WindowInsets` (`statusBars | displayCutout` oraz `navigationBars`) do `--brulion-safe-top`/`--brulion-safe-bottom` zapewnia właściwy odstęp stopki szuflady i paska klawiatury nad paskiem gestów, ukryto podwójny natywny krzyżyk `×` w Szukaniu, a nowe prywatne instalacje używają nazwy `Brulion` (`B`) przy zachowaniu dotychczasowego `vault` przy aktualizacji.

## 0.42.1 — 8 grudnia 2026

**Android i odświeżony interfejs mobilny**
- **Mobilna powłoka inspirowana wydaniem v0.38.3** — jednolity górny pasek `--brulion-bg` z okrągłym koralowym awatarem notatnika, kontekstowym przyciskiem `←`, okruszkiem `Folder > Strona`, dzwonkiem z plakietką tylko przy nieprzeczytanych, menu `⋮`, grupowaną szufladą z rozwijanym drzewem stron i pływającą 4-elementową pigułką z zanikaniem treści.
- **Dziennik i notatka od razu na pierwszym ekranie** — zwarta pigułka szybkiej notatki z okrągłym koralowym `+`, jednorzędowe chipy okresowe, dwuwierszowy nagłówek dnia (`Dziś · Poniedziałek` + data w Literata) i domyślnie zwinięty Daily Brief na telefonie; na stronie górny wiersz z tagami, gwiazdką i menu `···`, zwijane Właściwości i koralowa kropka aktywnego bloku na marginesie.
- **Monochromatyczny pasek edycji nad klawiaturą** — zwarty 44 px pasek ikon `BrulionIcon` (wcięcia, góra/dół, zadanie, link, tag, `/`, data, przypomnienie, cofnij/ponów, ukrycie klawiatury) z niezawodnym wykrywaniem fokusu, który chowa dolną pigułkę bez zasłaniania kompozytora w widoku Agentów.
- **Natywne paski systemowe Androida i ergonomia WebView** — dodano komendę `set_system_bars` w `brulion-android` synchronizującą kontrast ikon paska statusu/nawigacji i kolor tła okna/WebView przy zmianie `Nocny 2` ↔ `Papier 2`, ukryto paski przewijania WebView oraz overscroll glow, usunięto białe mignięcie przy starcie i włączono układ edge-to-edge.

**Poprawki**
- **Widoki mobilne Ustawienia, Zadania, Szukaj, Kalendarz i Agenci** — naprawiono 2-kolumnowy błąd CSS w Ustawieniach na telefonie (czytelny układ 1-kolumnowy z dwoma kartami motywu obok siebie), usunięto czerwone prześwity akcji przesunięcia i duplikaty nagłówków w Zadaniach, dodano przycisk `×` i proporcjonalny przełącznik trybów w Szukaniu, semantyczne kolorowe kropki w Kalendarzu oraz naprawiono przepełnienie i odstęp kompozytora w Agentach.

## 0.42.0 — 8 grudnia 2026

**Nowe i odświeżony interfejs**
- **Bezramkowy Nocny 2 i wszystkie 226 oryginalnych ikon SVG Brulionu** — domyślnie ukryte boczne linie marginesu zapewniają spokojniejszą kartkę (przełącznik w **Ustawienia → Wygląd**), przywrócono komplet 226 oryginalnych ikon sprzed przepisania na Rust (`<BrulionIcon />`), dodano zwijany pasek skrótu dnia (Daily Brief), pływający pasek zaznaczenia (`B`, `I`, `Kod`, `[[Link]]`, `Zaszyfruj`, `Komentarz`, `Zapytaj AI`), podgląd linków `[[…]]` po najechaniu, czystsze fiszki `→`, wyciszone `^blockId` i nawigację powrotną `← Z: ...`.
- **Natywne odczucie aplikacji (bez prostokącików kliknięć)** — usunięto przeglądarkowe podświetlenia dotykowe, ramki fokusu po kliknięciu myszą/palcem, przypadkowe zaznaczanie chromu UI, odbijanie krawędzi oraz skróty przeglądarki (`F5`, `Ctrl+R`, domyślne menu kontekstowe), zachowując nawigację klawiaturą (`:focus-visible`) oraz normalne zaznaczanie tekstu w notatkach, czacie, diffach i terminalu.
- **Ujednolicony ekran Agenci + Kod (układ T3 Code)** — połączono **Agentów** i **Kod** w jedną sekcję ze składanym paskiem bocznym i przełącznikiem `Agenci ▾`, zwijanymi sekcjami **Notatki / Projekty / Urządzenia (Tailscale)**, paskiem zużycia `5h`/`7d`, wyszukiwalnym wyborem modeli po dostawcach, checklistą planu z paskiem postępu, kartą zgody `1 / 2 / 3` ze skrótami klawiszowymi oraz wysuwanym panelem **Zmiany (Diff)** i dokiem **Terminal**.
- **Wyszukiwarka i pigułki w Ustawieniach, Graph Cockpit i UX mobilny** — wielojęzyczne (`PL`/`EN`/`DE`) wyszukiwanie ustawień, grupowanie Podstawowe / Integracje i narzędzia z pigułkami statusu, interaktywny **Graph Cockpit** (zoom, przesuwanie, filtry, przeciąganie węzłów i podgląd strony), inspektor szczegółów zadania i gesty przesuwania na telefonie, scalanie zadań i przypomnień tego samego dnia w Kalendarzu, rozwijane dopasowania w Szukaniu (`N notatek · M dopasowań`) oraz mobilny pasek edycji nad klawiaturą.
- **Szybszy start (<500 kB), podgląd stron PDF i szybki dostęp do Siłowni** — podział paczek Vite zmniejszył główny plik JS z `892 kB` do `312 kB`, dodano wizualny podgląd stron PDF zsynchronizowany ze spisem treści i adnotacjami oraz szybkie otwieranie **Siłowni (`silownia.luau`)** z oryginalną ikoną hantla (`dumbbell`) z Palety poleceń i Rozszerzeń.

## 0.41.0 — 8 grudnia 2026

**Nowe**
- **Pełna parytetowość funkcji sprzed przepisania na czysty Rust + Tauri v2 + React/Vite/WASM** — podpięto end-to-end wszystkie podsystemy sprzed przepisania w `brulion-app-shell` (104 typowane metody RPC na Desktop, Android i WASM), natywnym backendzie Tauri v2 (83 komendy) oraz interfejsie Nocny 2 w React.
- **Synchronizacja szyfrowana end-to-end, `.mdenc` / szyfrowanie w tekście i blokada aplikacji** — szyfrowanie AES-SIV + AES-256-GCM w 64 KiB blokach (`brulion-sync`), pełne notatki `.mdenc` oraz fragmenty ``%%🔐...🔐%%`` zgodne z Obsidian Meld Encrypt (`brulion-encryption` z czyszczonym pękiem kluczy sesji) i kryptograficzna blokada PBKDF2-SHA512 z autoblokadą oraz opóźnieniem prób (`brulion-applock`).
- **Bogate bloki, tryb do czytania i narzędzia edytora** — żywe bloki `calc`, `dataview`, `mermaid` i `chart` z 3 trybami strony (Konspekt / Źródło / Tryb do czytania), widok podzielony (Split View), menu `/` z naturalnymi datami/przypomnieniami/alarmami (`brulion-dates`), tryb Vim (`brulion-vim`), wątkowane komentarze (`brulion-comments`), ikony/okładki stron, motywy `theme::` i trwała tablica rysunkowa SVG + import z Excalidraw (`brulion-drawing`).
- **Zarządzanie notatnikiem, import (19 formatów), eksport (12 formatów) i publikowanie witryn** — Kosz i przywracanie, Historia wersji z diffem i cofaniem, Sprzątanie notatnika, notatki okresowe (tygodniowe/miesięczne), szablony, statystyki strony i notatnika, wieloczęściowe udostępnianie QR (`brulion-qr`), 19 importerów, 12 eksporterów (w tym `paper-html`) i publikowanie witryn chronionych hasłem (`brulion-publish`).
- **Żywa piaskownica rozszerzeń Luau i Siłownia** — prawdziwa maszyna Luau `brulion-extensions` uruchamiająca Siłownię (`silownia.luau` + offline encyklopedia ćwiczeń PL/EN), Nawyki (`nawyki.luau`), Fiszki (`fiszki.luau`), Asystenta (`asystent.luau`) i własne rozszerzenia użytkownika z deklaratywnym rendererem widoków i konsolą Luau.
- **GitHub/GitLab/Codeberg, CalDAV, Syncthing i automatyzacja** — synchronizacja repozytoriów (`brulion-github`), kalendarze i dwukierunkowe zadania VTODO CalDAV (`brulion-caldav`), status Syncthing i generator `.stignore`, zaplanowane rozmowy AI (`brulion-schedule`) oraz lokalne webhooki (`brulion-webhook`).
- **Tryb Kod, prawdziwi agenci ACP, PDF/Media/Skan dokumentów i semantyczne wyszukiwanie** — Git (diffy/hunki, stage, commit, gałęzie, worktree, checkpointy przez `brulion-gitcli`), przeglądarka plików i terminal ANSI (`brulion-term`), lokalni agenci ACP przez stdio (`brulion-acp`) z kartami zgód narzędzi, zużycie tokenów i koszty (`brulion-agentusage`), limity subskrypcji (`brulion-agentlimits`), karty Secret Drop (`brulion-secretdrop`), parowanie Tailscale (`brulion-tailscale`), spis treści i adnotacje PDF (`brulion-pdfoutline`), znaczniki `#t=` i transkrypcje audio/wideo (`brulion-media`), bezpieczne pobieranie obrazów z sieci (`brulion-webpicture`), skan JPEG do PDF (`brulion-docscan`) oraz lokalne hybrydowe wyszukiwanie semantyczne (`brulion-semantic`).

## 0.40.0 — 7 grudnia 2026

**Zmiany**
- **W 100% czysty Rust + Tauri v2 + React/Vite/WASM (zero C++/Qt)** — usunięto cały stary kod C++, Qt 6, QML, CMake, Emscripten i `brulion-bridge` (`-1,84 mln` linii); pakiet `brulion` w NixOS domyślnie buduje aplikację desktopową Tauri v2 obok czysto-Rustowego `brulion-cli`, a `services.brulion-web` serwuje pakiet Rust+WASM.
- **Prawdziwa synchronizacja Nextcloud / WebDAV i folder lokalny** — pełne dwukierunkowe scalanie trójstronne i wykrywanie konfliktów przez `brulion-sync` na desktopie i Androidzie (`rustls-tls`), z zapisem haseł z uprawnieniami `0600`, testem połączenia i panelem **Ustawienia → Synchronizacja**.
- **Prawdziwi dostawcy AI (Anthropic i OpenAI-compatible)** — żywe odpowiedzi asystenta w widoku **Agenci** oparte na `brulion-ai` dla Anthropic Messages API i serwerów zgodnych z OpenAI (OpenAI, OpenRouter, Ollama), z kontekstem aktywnej notatki, bezpiecznym zapisem klucza API, testem połączenia i panelem **Ustawienia → AI**.
- **Natywna integracja z Tauri v2 i Androidem** — trwały zapis ustawień wyglądu, języka i zasobnika po restarcie; powitalny wpis dziennika w nowym notatniku; natywny wybór folderu na desktopie, otwieranie linków zewnętrznych, prawdziwe podglądy obrazków, czyste zamykanie z zasobnika oraz panel uprawnień i natywnych alarmów/przypomnień Androida z otwieraniem notatki po stuknięciu powiadomienia.

**Poprawki**
- **Re-entrant RPC w Rust+WASM** — zamieniono domknięcia mostka `brulion-wasm` z `FnMut` na `Fn`, dzięki czemu listenery zdarzeń (np. `vault.changed` odświeżający UI) nie wywołują już błędów rekurencyjnego wywołania w przeglądarce; dodano automatyczne testy E2E Playwright (Desktop + Mobile).

## 0.39.1 — 7 grudnia 2026

**Poprawki**
- **Pierwszy start aplikacji (Android i desktop)** — Tauri v2 automatycznie otwiera lub tworzy domyślny notatnik (`~/Brulion` na desktopie; `/storage/emulated/0/Brulion` jeśli dostępny lub `<app_data>/vault` na Androidzie) na czystych instalacjach i przy brakującym `lastVault`, zamiast kończyć start błędem `vault_not_open`.
- **Czytelne błędy RPC i odzyskiwanie** — odrzucenia `{ code, message }` z Tauri są normalizowane do `RpcCallError` (nigdy `[object Object]`), start bez otwartego notatnika otwiera przełącznik notatników, a ekran błędu wyświetla przycisk „Spróbuj ponownie”.
- **Górny margines safe-area na Androidzie 15/16 (edge-to-edge)** — górny pasek mobilny, szuflady i okno powiadomień stosują `env(safe-area-inset-top)`, dzięki czemu pasek tytułu nie wchodzi pod zegar i wskaźniki systemu.
- **Ścieżki notatników i zakres kalendarza** — backend Tauri rozwija ścieżki z `~`, podpowiedzi ścieżek nowych notatników korzystają z katalogu nadrzędnego aktywnego notatnika, a kalendarz startuje dynamicznie dla bieżącego miesiąca.

## 0.39.0 — 7 grudnia 2026

**Zmiany**
- **Rdzeń w czystym Ruście i ujednolicona powłoka (`brulion-app-shell`)** — 117 bibliotek (crates) w czystym Ruście napędza parsowanie notatnika, indeksowanie, wyszukiwanie FTS, edytor konspektu i dokumentu, zadania, kalendarz, przypomnienia, obliczenia i formuły, Dataview/Bases, fiszki (FSRS), nawyki, tablice (canvas), synchronizację (Nextcloud/WebDAV, GitHub, CalDAV), zaszyfrowane notatki, blokadę aplikacji, rozszerzenia Luau oraz import i eksport w 12 formatach.
- **Powłoki desktopowe i Android w Tauri v2 + interfejs Nocny 2 (React/Vite)** — natywne pakiety dla Linuksa x86_64 i aarch64 (`.AppImage`, `.deb`, `.rpm`), Windows x86_64 (instalator NSIS `.exe`, `.msi`, przenośne `.zip`), macOS Apple Silicon (`.dmg`) oraz Androida (uniwersalny `.apk` i paczka `.aab` dla Google Play), z natywnym zasobnikiem systemowym, obserwatorem plików, dokładnymi alarmami i pełnym tłumaczeniem na polski, angielski i niemiecki.
- **Samodzielna wersja przeglądarkowa Rust+WASM (`brulion-wasm`)** — działa prosto w każdej nowoczesnej przeglądarce z zapisem w IndexedDB/localStorage, publikowana na żywo na GitHub Pages oraz dostępna jako archiwum `brulion-web-wasm-0.39.0.zip` na własny serwer.
- **Samodzielny `brulion-cli` w czystym Ruście (183 polecenia)** — niezależne binaria bez Qt dla Linuksa x86_64/aarch64, Windows x86_64 i macOS arm64, z pełnymi serwerami MCP/ACP, OAuth 2.1, hookami oraz wsparciem flake'a NixOS (`brulion-cli` / `brulion-tauri`).

**Uwaga**
- Pierwsze oficjalne wydanie oparte na Ruście, Tauri v2 i interfejsie React/Vite/WASM; tagi `v*` budują i publikują teraz wydania przez `.github/workflows/tauri-release.yml`, a dotychczasowy workflow Qt 6.12 pozostał jako ręczna ścieżka zapasowa.

## 0.38.3 — 6 grudnia 2026

**Zmiany**
- **Agenci** — tura, która po skończeniu zostawia pracę w tle, mówi o tym pod swoją odpowiedzią („Claude Code czeka na 2 zadania działające w tle i wróci do pracy, gdy się skończą”); gdy taka praca się skończy, agent wraca do pracy sam, a wątek pokazuje tę turę jako uruchomioną („Pracuje od …”, Stop) z odpowiedzią jak każda inna.

**Poprawki**
- Komórka z ucieczką kropki (`\|`) nie psuje już tabeli: blok zostaje tabelą w każdym czytniku, tak jak czyta go markdown-it.
- Ścieżka katalogu notatnika na GitHubie jest przycinana segment po segmentu, więc przestrzenie wokół nazwy katalogu zostają, a odczytanie ścieżki dwa razy nic nie zmienia.

**Uwaga**
- Przenosiny do Rusta trwają bez zmian w aplikacji: notatnik, wyszukiwarka, obliczenia, synchronizacja i logika Code mode są przenoszone crate po crate, każdy przetestowany naprzeciw C++'owi, który zastępuje.

## 0.38.2 — 6 grudnia 2026

**Zmiany**
- **Porządki** — w aplikacji nic się nie zmienia: przesunięcie zadania na telefonie („Jutro”, „Usuń”) jest niezawodnie testowane na obciążonej maszynie, a testowe buildy Windowsa i Linuksa dostają więcej czasu.

## 0.38.1 — 6 grudnia 2026

**Zmiany**
- **Agenci** — pisana odpowiedź bez pustego punktora i samego nagłówka; włączony przycisk Zmiany bez czerwonej ramki; tura bez zmian trzyma panel Zmiany zwinięty; podpisane narzędzia terminala; większe numery linii w diffach, linia namysłu i pytanie nowego wątku.
- **Kalendarz** — zadanie i jego przypomnienie tego samego dnia to jeden wpis z dzwonkiem; zajęte tygodnie dostają więcej miejsca; pełne tytuły po najechaniu.
- **Notatki** — podpowiedzi linków pod kursorem, chyba że w oknie nie ma miejsca; trafienia wyszukiwania na bursztynowo; wyraźniejsza strzałka zwijania; licznik w rogu ikony na pasku bocznym; ikony liniowe poleceń motywu; Wygląd zaczyna się od Motywu i Rozmiaru tekstu.
- **Telefon** — mocniej przyciemnione tło pod szufladą, luźniejsze wiersze.

## 0.38.0 — 5 grudnia 2026

**Zmiany**
- **Agenci** — zmierzeni w ślepym teście użyteczności z T3 Code i Obsidianem, siedem rund: spokojny nowy wątek, jedna kolumna miejsc obok listy wątków, wątek od góry z kartą zgody pod krokiem, który na Ciebie czeka („Czeka na Ciebie”, „Pisze odpowiedź…”), „Czeka na zgodę” na liście, diff tury otwierany po jej końcu, Otwórz w… we własnym menu, Commit drugorzędny w trakcie tury, Stop ze swoim klawiszem.
- **Panel Zmiany i terminal** — diffy w kolorach składni; „Brak zmian w tej turze” pokazuje, co niezatwierdzone; terminal trzyma wysokość, ma przycisk maksymalizacji, podpisane narzędzia i czytelne kolory, a w niskim oknie zwija panel Zmiany.
- **Motywy** — Ustawienia → Wygląd pokazują Systemowy, Jasny i Ciemny jako podglądy; polecenie motywu w palecie pokazuje zmianę przed Enterem.
- **Szukanie i zwijanie** — czytelne trafienia na bursztynowym tle, folder obok tytułu wyniku, podpisane opcje wyszukiwania z „1 z 4” na własnym miejscu, strzałki zwijania bez najeżdżania i „N ukrytych” przy zwiniętym bloku.
- **Kalendarz** — wpisy w dwóch liniach, „+N więcej” i „Najbliższe” przy pustym dniu.
- **Łatwiej czytać** — większy tekst pomocniczy, przygaszony tekst z kontrastem co najmniej 4,5:1, podpowiedź fokusu z dala od panelu bocznego, bez podkreśleń pisowni na nazwach klawiszy, Ustawienia bez drzewa stron.
- **Telefon** — szuflada jako jedna płaska lista z dużymi wierszami; kursor, który nie znika.
- **Rust** — każdy build łączy Rusta i liczy w nim SHA-2; Markdown, indeks, kanwy, Dataview, widoki bazy danych, przypomnienia, załączniki i silnik synchronizacji są przeniesione i sprawdzone, jeszcze nieużywane przez aplikację.

## 0.37.0 — 4 grudnia 2026

**Zmiany**
- **Wątek agenta, który da się śledzić** — kiedy agent pracuje, nad odpowiedzią widać na żywo czas pracy, jego plan jako listę do odhaczania i trwające wywołanie narzędzia (zakończone zwinięte); potem cichy wiersz „Czas pracy: N s”. Wywołania narzędzi są domyślnie zwinięte w jeden wiersz podsumowania. Esc zatrzymuje agenta.
- **Prośby o zgodę słowami** — karta podaje polecenie i jego opis, surowy JSON pod Szczegółami; odpowiadasz klawiszami 1…9, Enter albo Esc.
- **Odpowiedzi, które dobrze się czyta** — w Interze, bloki kodu z Kopiuj i kolorowaniem składni (także gdy odpowiedź spływa), podbarwione wiersze diffów, długie wiersze przewijane w bok, tabele z liniami, ścieżki plików jako linki.
- **Rama trybu Kod** — panel Zmiany obok wątku, nigdy na nim, odświeżany w trakcie tury; Agenci otwierają ostatni wątek albo nowy w Twoim projekcie; wiersze wątków z wiekiem; kursor terminala stale widoczny, a terminal otwarty Ctrl+J przejmuje klawiaturę; powiadomienie z wątku agenta otwiera go w trybie Kod.
- **Agenci z Twoimi notatkami** — rozmowy z czatu z AI są w Agentach pod Notatkami.
- **Klawiatura** — paleta rozumie słowa po polsku i niemiecku, najlepsze trafienia stawia na początku i nie oddaje klawiatury podczas uruchamiania; Nowa strona z palety tworzy „Bez tytułu” z zaznaczonym tytułem; Ctrl+J stawia kursor na końcu dzisiejszego dnia; Ctrl+/ pokazuje skróty.
- **Motyw** — domyślnie motyw systemu (ciemny, gdy system żadnego nie podaje); przycisk słońca/księżyca na pasku bocznym przełącza go z łagodnym przejściem.
- **Szukanie i edytor** — wyniki pokazują tabele jako komórki, podświetlają słowa i mówią „+N więcej w tej notatce”, otwierają się z paskiem wyszukiwania; kursor nigdy nie staje za końcowym `^id`; pisownia domyślnie podkreślana tylko w edytowanym bloku (Ustawienia → Edytor → „Podkreślaj na całej stronie”), wcale w notatce w języku bez słownika; bez etykiet wielkimi literami.
- **Ustawienia → AI** — claude.ai i ChatGPT, agenci AI i model na urządzeniu mają własną zakładkę. Przycisk szybkiej notatki zniknął z górnego paska i pigułki na telefonie (szybka notatka zostaje w palecie, pod Ctrl+Shift+N, w launcherze i w zasobniku).
- **Rozszerzenia** — API Luau nazywa się teraz `brulion`; `b` zostaje jako stara nazwa i dalej działa, nowy kod pisze `brulion`. `brulion.app.settings()` nie ma już `captureButton`.

## 0.36.8 — 3 grudnia 2026

**Zmiany**
- **Wątek kodowania jak w T3 Code** (nowy wygląd) — nagłówek to *projekt / wątek* z menu ⋯ (zmiana nazwy, szukanie, pytanie na boku, otwarcie jako strona); rozmowa i pole wiadomości w jednej kolumnie pośrodku, odpowiedzi agenta jako zwykły tekst; pole wiadomości to karta z wyborem, kto odpowiada i jakim modelem (agenci po lewej, ich modele po prawej z wyszukiwaniem, modele OpenCode pogrupowane po dostawcach), zatwierdzaniem, opcjami agenta, obrazkiem, dyktowaniem i okrągłym przyciskiem wysyłania; pod nią to, gdzie agent pracuje, i gałąź.

## 0.36.7 — 3 grudnia 2026

**Zmiany**
- **Znowu rysowane przez Qt** — Atrament, własny silnik rysowania Brulionu, jest wstrzymany: widoki rysują się jak przed 0.36.0, a jego przełączniki (Ustawienia → Edytor, Ustawienia → Tryb Kod) zniknęły.
- **Agenci w nowym wyglądzie** — panel nazywa się Agenci; jego jedyna główna akcja zaczyna nową rozmowę.
- **Twoje urządzenia w Agentach** (nowy wygląd) — co czeka na Ciebie i co pracuje na każdym z Twoich urządzeń, a potem same urządzenia: inne komputery, telefony i przeglądarki z ich rozmowami, które śledzisz i prowadzisz z każdego z nich; telefon albo przeglądarka udostępniają je przez komputer, z którym są sparowane; komputery z Twojego tailnetu na liście z przyciskiem Sparuj; Ustawienia → AI → Urządzenia: co każde z nich może tu robić.
- **Model na urządzeniu i długie strony** — za długa dla niego strona przychodzi jako początek, koniec i wiersze ze słowami pytania.
- **Więcej nowego wyglądu** — Wszystkie strony, Tagi, graf, przeglądarka PDF, obrazki, tablice, rysunki (z ich paskami narzędzi), dźwięki i wideo oraz Obsidian Bases; nagłówki sekcji zwykłym zdaniem; miesiąc w Kalendarzu na telefonie bez numerów tygodni; margines obok notatek bez kreski przez całą stronę (znaczniki zostają).

**Poprawki**
- Agenci nie świecą na dolnym pasku ani na pasku widoków, gdy widać Ustawienia otwarte z trybu Kod.

## 0.36.5 — 2 grudnia 2026

**Poprawki**
- Wersja 0.36.4 dostała tag, ale nie została opublikowana: test powiadomień na telefonie w wydaniu na Windows klikał „Cofnij”, zanim Atrament wyrysował przycisk. Test czeka teraz na przycisk; wersje 0.36.0–0.36.3 zatrzymały wcześniej stałe listopadowe daty, kolejność startu aplikacji, arkusz dnia w wąskiej agendzie i pozycję „Kopiuj odnośnik” w menu bloku.
- Wydania nie wysyłają już aplikacji do Google Play. Paczka AAB zostaje w artefakcie do ręcznego wysłania w Play Console (docs/GOOGLE_PLAY.md).

**Uwaga**
- To pierwsza opublikowana wersja 0.36.

## 0.36.4 — 2 grudnia 2026

**Poprawki**
- Wersja 0.36.3 dostała tag, ale nie została opublikowana: test powłoki w wydaniu na Windows szukał pozycji „Kopiuj odnośnik” w menu bloku, zanim delegat menu ją pokazał. Test czeka teraz na pozycję; wersje 0.36.0–0.36.2 zatrzymały wcześniej stałe listopadowe daty, kolejność startu aplikacji i arkusz dnia w wąskiej agendzie.

**Uwaga**
- Tag v0.36.4 nie został opublikowany: wydanie zatrzymał test powiadomień na Windows.

## 0.36.3 — 2 grudnia 2026

**Poprawki**
- Wersja 0.36.2 dostała tag, ale nie została opublikowana: na runnerze aarch64 wąski test agendy wysyłał Escape do listy, zanim arkusz dnia dostał klawiaturę, więc arkusz zostawał nad przyciskiem dziennika. Test zamyka teraz arkusz przez okno; wersje 0.36.0 i 0.36.1 zatrzymały wcześniej stałe listopadowe daty i kolejność startu aplikacji.

**Uwaga**
- Tag v0.36.3 nie został opublikowany: wydanie zatrzymał test powłoki na Windows.

## 0.36.2 — 1 grudnia 2026

**Poprawki**
- Wersje 0.36.0 i 0.36.1 dostały tagi, ale nie zostały opublikowane: testy wydania używały stałych listopadowych dat, a kolejność startu aplikacji zależała od buildu. Zapisane miejsce w dzienniku czeka teraz na swój dzień, a kolejność startu zgadza się z buildem (także z paczką Nix).
- Zadania i Wszystkie strony na telefonie mają w nowym wyglądzie jeden pasek, a chipy znikają na jego końcu; najbliższe przypomnienie i czas do niego pojawiają się w pasku stanu na bursztynowo, z przyciskiem do notatki.
- Szukanie w nowym wyglądzie pogrubia trafienie kolorem atramentu, nie koralu; dzień kalendarza używa zdania „Plan dnia”; czcionki dodane po pierwszej klatce docierają do list Atramentu i sondy strony w przeglądarce.
- Aplikacja na Windows startuje przez własną platformę Win32 Atramentu z własną pętlą zdarzeń; na Androidzie biblioteka idzie za kolejnością startu buildu, a naciśnięcie przycisku nie przerywa kliknięcia, gdy przesuwa się fokus.

**Uwaga**
- Tag v0.36.2 nie został opublikowany: wydanie zatrzymał wąski test agendy. Tagi 0.36.0 i 0.36.1 zatrzymał ten sam test z listopadowymi datami.

## 0.36.1 — 1 grudnia 2026

**Nowe**
- **Widoki rysowane Atramentem, teraz domyślnie** — listy, kalendarz (miesiąc i tydzień przewijane palcem także na telefonie), szukanie, wiadomości czatu z AI, podgląd pliku i różnice w trybie Kod, Ustawienia, graf (przybliżanie dwoma palcami), tablice, przeglądarka PDF, obrazki, ekran dźwięku i wideo, papier edytora rysunków, strony Siłowni, Fiszek i Nawyków, osadzone widoki bazodanowe, powiadomienia, pasek stanu i dolny pasek telefonu. **Ustawienia → Aplikacja → Dla programistów → Rysuj widoki Atramentem** to wyłącza.
- **Nowy wygląd do wypróbowania** — **Ustawienia → Wygląd → Nowy wygląd**: prawdziwa czerń i chłodny papier, notatki Literatą i **margines**, którego znaczniki pokazują przypomnienie (bursztyn) albo zaległe zadanie (karmin); **Styl konspektu → Linie** rysuje punkty jak przystanki na linii. Zadania już w nim są (zaległe na górze, chipy bez ucinania, przesunięcie palcem: Jutro albo Usuń); Wszystkie strony nazywają foldery systemowe w Twoim języku; graf trzyma etykiety w środku.
- **Czcionka notatek w edytorze rysowanym Atramentem** (w nowym wyglądzie Literata); obrazki SVG w notatkach rysuje sam Brulion.
- **Dla rozszerzeń** — `b.ui.header`, `b.ui.tabs`, `b.ui.timer`, `b.ui.pager` i ikona dla `b.ui.run`.

**Zmiany**
- **Łatwiej trafić na telefonie** — kontrolki Atramentu przyjmują dotyk w promieniu 48 dp; wiersze przełączników i pól wyboru mają 44 px.
- **Szybszy tekst sformatowany** — wklejanie HTML, importy i eksport do Worda przez własny czytnik HTML Brulionu; paczka Nix czyta PDF-y przez PDFium.
- **Oddawanie wolnej pamięci**, gdy tylko aplikacja przestaje być na wierzchu.

**Poprawki**
- Wklejenie linku nie proponuje już zapisania „1 obrazka z internetu”; dodanie zadania na stronie z widokiem bazodanowym nie zamyka już aplikacji; graf na telefonie znowu przybliża się dwoma palcami; kliknięcie na pasku widoków nie ginie, gdy przesuwa się fokus; obrazki w eksporcie do Worda zostają w PNG albo JPEG, właściwą stroną do góry.

**Uwaga**
- Atrament na własnych platformach domyślnie rysuje kartą graficzną na Linuksie z Waylandem; działają tam czytniki ekranu, metody wprowadzania, przeciąganie i systemowe okna wyboru plików; dziennik otwiera się na Androidzie bez Qt Quick (w Twoim języku, pod palec) i pamięta miejsce; na Windows czytniki ekranu idą za kursorem przez akapity i czytają formatowanie.
- Wersja 0.36.0 dostała tag, ale nie została opublikowana: jej wydanie zatrzymały testy z listopadowymi datami.

## 0.35.0 — 29 listopada 2026

**Nowe**
- **Brulion po niemiecku** — aplikacja, wiersz poleceń, notatniki z dokumentacją i przykładowy, wbudowane rozszerzenia oraz daty, powtórzenia i obliczenia niemieckimi słowami.
- **Notatniki na Codebergu, GitLabie albo własnym serwerze** — synchronizowane jak notatnik z GitHuba, każdy serwer z własnym tokenem.
- **Notatnik, który jest repozytorium Gita (komputer)** — Centrum synchronizacji pokazuje gałąź i zmiany; **Synchronizuj z Gitem** zatwierdza, przenosi na commity z serwera i wypycha.
- **Komentarze we wspólnym notatniku** — menu strony → **Komentarze**: wątki, odpowiedzi, **Rozwiąż**; jeden plik na komentarz w `.brulion/comments`; `brulion-cli comment list|add`.
- **Kto co zmienił** — **Historia wersji** strony we wspólnym folderze Nextcloud pokazuje wersje z serwera z ich autorami.
- **Notatki i zakreślenia w PDF** — **Zakreśl** i **Dodaj tu notatkę…** zapisane w PDF-ie; **Uczyń przeszukiwalnym** dla skanów.
- **Zaproszenia z Brulionu** — **Zaproś ich** i **Kto jest wolny?** w oknie wydarzenia, przez Twój kalendarz CalDAV.

**Zmiany**
- **Tekst w trakcie nagrywania na Androidzie** — słowa usłyszane do tej pory i miernik poziomu; po zapisie plik M4A.
- **Szukanie w kolejnych dokumentach** — DOC, PPT, RTF, arkusze ODS i slajdy ODP, komentarze, nagłówki i stopki DOCX, obrazki w dokumentach.
- **Fiszki, dalej** — losowa kolejność, wpisywane luki, własne wzorce luk, pomijane tagi i foldery.
- **Terminal innego komputera** — wątek projektu innego komputera albo wątek bez projektu działający tam otwiera terminal na tamtym komputerze.
- **Odtwarzacze i notatki głosowe w przeglądarce** — przez własne elementy multimediów i rejestrator przeglądarki.
- **Ostatnio otwarte notatki od razu** — trzymane jako osobne widoki, z zachowanym przewinięciem.
- **Przypomnienia jako chipy wszędzie** — także w trybie źródła i w edytowanej komórce tabeli.
- **Więcej rysuje Atrament** — Ustawienia, różnice trybu Kod, pole wyszukiwania i chipy listy zadań.

**Poprawki**
- Portale Advanced Canvas i wyśrodkowany tekst w kształtach kart; etykieta linku Markdown sprawdzana pisownią; odpowiedź czatu w karcie przeglądarki w tle przychodzi jako powiadomienie; komputer oddaje pamięć, gdy systemowi jej brakuje; duży notatnik wczytuje się szybciej; tryb Kod liczy linie pliku zmienionego tuż po commicie.

## 0.34.0 — 29 listopada 2026

**Nowe**
- **Od razu gotowe** — każdy widok budowany zawczasu i trzymany; **Ustawienia → Aplikacja → Oszczędzaj pamięć** przywraca dawne oszczędne zasady.
- **Wątki bez projektu z agentem innego komputera** — wątek w **Bez projektu** na telefonie działa z agentem sparowanego komputera, we własnym folderze tam.
- **Zaznaczanie tekstu w czacie z AI** — przeciągnięcie i **Ctrl+C**; na telefonie **Zaznacz tekst** w menu wiadomości.
- **Pobudka, gdy AI pyta** — *Ustawienia → Rozszerzenia → AI → Dzwoń jak budzik, gdy AI o coś pyta*.
- **Vim, dalej** — blok wizualny (**Ctrl+V**), wzorce Vima w / ? :s :g, lista skoków (**Ctrl+O** / **Ctrl+I**).
- **Widoki bazodanowe edytowane w Atramencie** — komórki edytowane, karty i pigułki przeciągane tam, gdzie rysuje je Atrament; przeglądarka plików trybu Kod rysowana Atramentem.
- **Panel Zmiany** — fragmenty nieśledzonych, dodanych i usuniętych plików dodawane do indeksu, cofane albo wyrzucane do kosza.

**Zmiany**
- **Tryb Kod na telefonie** — pole wiadomości nad paskiem nawigacji, opcje nowego wątku w jednym rzędzie.
- **Dwa komputery, jeden projekt** — strona wątku podaje swój komputer; żaden projekt nie chowa drugiego.
- **Tam, gdzie byłeś** — zwolniony widok wraca przewinięty tam, gdzie był.
- **Mniej pamięci tam, gdzie się liczy** — tłumaczenia czytane w miejscu, jedna wtyczka obrazów na format, strony programu oddawane na Windows i Androidzie, lżejszy AppImage.

**Poprawki**
- Kod w tabeli odpowiedzi AI ma ramkę na swoim tekście (bez pustych prostokątów nad nim).
- Nazwa pozycji menu zostaje cała obok długiego opisu.
- Panel dnia w kalendarzu nie zapętla się przy wąskich wierszach; tryb Kod na Windows śledzi `t3.json` bez obserwatora.

## 0.33.0 — 28 listopada 2026

**Nowe**
- **Agenci Twojego komputera na żywo na telefonie** — to, co aplikacja na komputerze uruchomiła sama (wątek trybu Kod, każda rozmowa z agentem), telefon pokazuje w **Na twoich komputerach** w trakcie pracy: odpowiedź, gdy jest pisana, wywołania narzędzi i plan; odpowiedz na pytanie, **zatrzymaj** turę albo napisz następną wiadomość — także ze zdjęciami — w kolejce tam albo od razu. Opcje agenta są te z komputera i zmieniają się tam, wiadomość wstrzymana tam po zatrzymaniu pokazuje się z **Wznów**, a rozmowy zakończone tam niedawno są na liście, nawet gdy udostępnianie zaczęło się po ich końcu. Wątek projektu z komputera prowadzi tury w tamtej aplikacji; `brulion-cli app chat live`, `answer`, `option`, `resume`, `send --steer --pictures` ([[Tryb kodu#Na telefonie]]).
- **Synchronizacja szyfrowana od końca do końca** — karta **Szyfrowanie end-to-end** konta Nextcloud szyfruje nazwy i pliki, zanim opuszczą urządzenie; hasło i klucz odzyskiwania otwierają notatnik gdzie indziej, **Zmień hasło…** zamyka klucz na nowo. Każde urządzenie potrzebuje wersji 0.33 lub nowszej ([[Synchronizacja]]).
- **Tryb Kod pisze za Ciebie** — pusty opis commita pisze AI, a potem zmiany są zatwierdzane; tytuł i opis pull requesta, nazwa gałęzi nowego worktree i **Wygeneruj tytuł na nowo** też pochodzą od AI.
- **Odkładanie i usypianie wątków** — **Odłóż** skończony wątek, **Uśpij** wątek do danej pory, a agent pracuje dalej; nowa wiadomość go przywraca. Pliki upuszczone na wątek zaczynają jego wiadomość ([[Tryb kodu]]).
- **Szukanie w przeglądarce plików** — **Ctrl+F** w zakładce Pliki trybu Kod.
- **Atrament edytuje strony** — **Ustawienia → Edytor → Rysuj edytor Atramentem** pozwala teraz tam edytować strony i dziennik: każdy rodzaj bloku, chipy i menu, pisownia, klawisze Vima, zaznaczanie bloków i przeciąganie.
- **Git trybu Kod z telefonu** — **Zatwierdź…**, **Wypchnij**, **Utwórz pull request…** i **Cofnij tę turę…** w wątku projektu z innego komputera, wykonywane tam; nowy worktree tam z gałęzi wybranej spośród gałęzi tamtego komputera.
- **Tryb Kod** — pojedyncze linie i fragmenty dodawane do indeksu, wyrzucane i cofane; AI nazywa nowe wątki i ich gałęzie; pull requesty pisane przez AI trzymają się szablonu repozytorium; wątki bez projektu (**Zamień w projekt**); Markdown wyrenderowany i lista plików ZIP w przeglądarce plików.
- **Więcej rysuje Atrament** — dziennik, widoki bazodanowe, widoki kalendarza, wyniki wyszukiwania, lista zadań, dźwięki i filmy (za ustawieniami).
- **Szukanie w kolejnych dokumentach** — arkusze, prezentacje ODP, notatki prelegenta PPTX.
- **Odpowiedzi na zaproszenia** — **Twoja odpowiedź** w oknie wydarzenia.
- **Fiszki z wpisywaniem** — **Wpisuj odpowiedź**; algorytm powtórek w ustawieniach notatnika.
- **Zdjęcie i skan** — `/Zdjęcie` (zdjęcie z aparatu w miejscu kursora) i `/Skan dokumentu` (zdjęcia kartek jako jeden PDF: rogi znalezione i poprawiane, wyprostowanie, wygląd skanu).
- **Historia notatnika z GitHuba** — **Historia wersji** pokazuje commity repozytorium ze stroną; **Zatwierdzaj samo** zatwierdza chwilę po ostatniej edycji.
- **Widoki bazodanowe w Atramencie** — `view:board`, `view:calendar` i bloki `base` rysowane Atramentem; kliknięcie komórki tabeli ją edytuje.
- **Strony PDF w przeglądarce plików** — zakładka Pliki trybu Kod.
- **Dwa komputery, jeden projekt** — projekty dwóch komputerów o tym samym id są na telefonie oba.
- **FSRS dopasowany do Ciebie** — **Dopasuj do moich powtórek** w ustawieniach fiszek, `brulion-cli card fit`.
- **Słownik notatnika** — `.brulion/dictionary.txt`, synchronizowany.
- **Rozszerzenia zastępują widoki** — `b.app.replaceView`.
- **Przypomnienia subskrybowanych kalendarzy** — **Dzwoń przypomnieniami wydarzeń** w subskrypcji ICS.
- **Kalendarze z wiersza poleceń** — `brulion-cli calendar add`, `edit`, `delete` (i narzędzia MCP).

**Zmiany**
- **Zdjęcia we właściwą stronę** — zdjęcie zapisane bokiem (orientacja EXIF) stoi prosto wszędzie, a ramki wyszukiwania są tam, gdzie widać słowa.
- **Podzadania przeniesione w innej aplikacji** — zadanie CalDAV przeniesione pod inne (Tasks.org, Thunderbird) przenosi się też w notatkach; seria zmieniona „od tego wystąpienia” od tej pory pokazuje nowe powtarzanie.
- **Wolny i zajęty czas zaproszonych** — konto CalDAV pyta o niego przez swoją skrzynkę planowania (okno wydarzenia jeszcze tego nie pokazuje).
- **Duże pliki bez dużej pamięci** — folder synchronizacji urządzenia kopiuje duże pliki w kawałkach; JEX z Joplina jest czytany plik po pliku.
- **Zdjęcie do czatu z AI przetrwa** — zostaje w szkicu wiadomości, gdy Android zamknął aplikację, kiedy aparat był na wierzchu.

**Poprawki**
- Model na urządzeniu znowu pisze `⏰` w przypomnieniach (pisał `⭐`).

## 0.32.0 — 26 listopada 2026

**Nowe**
- **Klonowanie repozytorium w trybie Kod** — **Sklonuj repozytorium…** (w menu projektów, w pustych widokach i w palecie) robi projekt z repozytorium, którego nie ma jeszcze na tym komputerze, jak w T3 Code: z jednego z Twoich repozytoriów na GitHubie (lista przez GitHub CLI), z `właściciel/nazwa`, z dowolnego adresu gita albo ze strony repozytorium. Klonuje w tle do `~/.brulion/projects/<nazwa>` albo do wybranego folderu (domyślny zmienisz w **Ustawieniach → Rozszerzenia → Tryb kodu → Sklonowane repozytoria**), gdy ssh nie może się zalogować, próbuje https (i odwrotnie), a na koniec otwiera nowy wątek w projekcie ([[Tryb kodu#Projekty]]).
- **Notatki z powrotem z serwera** — gdy z folderu notatnika znikną wszystkie synchronizowane notatki (zgubiona karta pamięci, folder opróżniony przez inny program), synchronizacja jak dotąd się wstrzymuje, zamiast usunąć je na serwerze, a centrum synchronizacji proponuje teraz **Pobierz notatki z serwera** (**Skopiuj notatki z folderu** dla folderu telefonu): jedną synchronizację, która działa jak pierwsza — notatki wracają, a nic nie jest usuwane po żadnej stronie ([[Synchronizacja]]).
- **Atrament do wypróbowania** — własny sposób rysowania interfejsu Brulionu, który ma widok po widoku zastąpić Qt Quick i potrzebować mniej pamięci: **Ustawienia → Rozszerzenia → Tryb kodu → Rysuj terminale Atramentem** rysuje terminal trybu Kod na karcie graficznej, a **Ustawienia → Edytor → Rysuj edytor Atramentem** rysuje strony — na razie tylko do czytania: tekst, nagłówki, cytaty, listy i zadania, z linkami, które się otwierają, i polami zadań, które się zaznaczają; inne bloki zostawiają puste miejsce. Oba są wyłączone, dopóki ich nie włączysz.

**Poprawki**
- **Dodaj projekt…** w palecie otwiera wybór folderu (wcześniej nic nie robiło).

## 0.31.0 — 26 listopada 2026

**Nowe**
- **Tryb Kod — Twoi agenci programiści w Twoich projektach** — Claude Code, Codex albo OpenCode pracuje w wątkach Twojego projektu, jak w T3 Code: wątek we własnym drzewie roboczym gita z wybranej gałęzi (także z pull requesta: `#123`), skrypty projektu z jego `t3.json`, terminal dla każdego wątku z podziałami i szukaniem (PowerShell albo cmd na Windows), Ctrl+P i szukanie w plikach projektu, `@`, by podać agentowi plik, oraz powiadomienie, gdy wątek Cię potrzebuje. Przełączasz górnym przyciskiem paska albo z palety ([[Tryb kodu]]).
- **Zmiany, commity i pull requesty** — panel Zmian pokazuje, co zmieniła tura, niezatwierdzona praca, gałąź albo commit; dodajesz do indeksu, wycofujesz albo odrzucasz plik lub fragment, zatwierdzasz zaznaczone pliki (z wiadomością napisaną przez AI, jeśli chcesz), wypychasz, otwierasz pull request — także do innej bazy albo z forka — i cofasz jedną turę albo wracasz do stanu sprzed niej.
- **Praca, którą widać** — nad odpowiedzią agenta zwinięty dziennik („Czas pracy: 25 s · zmieniono 1 plik · uruchomiono 1 polecenie”) rozwija się do planu i wywołań narzędzi z wynikami i diffami; Ctrl+F szuka w wątku; **Edytuj od tego miejsca** może przywrócić też pliki projektu.
- **Wątki z telefonu** — wątek trybu Kod toczy się dalej na telefonie przez komputer, który udostępnia swoich agentów: tura biegnie tam, w projekcie, a telefon pokazuje jej zmiany.

**Zmiany**
- **Trzecia część pamięci** — Brulion zajmuje około 130 MB piętnaście sekund po starcie zamiast około 400 MB i około 140 MB z ukrytym oknem; przy 10 000 notatek około 280 MB zamiast 700 MB. Widoki, okna dialogowe i menu powstają przy pierwszym użyciu i znikają, gdy są ukryte, a indeks jest o jedną trzecią mniejszy.
- **Rozszerzenia z wiersza poleceń czytają ustawienia notatnika** — w `brulion-cli extension run` `b.app.get` i `b.app.settings()` widzą własne ustawienia notatnika.

## 0.30.0 — 25 listopada 2026

**Nowe**
- **Własny model** — **Dodaj plik modelu…** (pod trzema modelami na urządzeniu) przyjmuje plik GGUF innego modelu — Qwen3, Llama 3.2, Gemma 3, Phi-4 mini, SmolLM… Brulion najpierw czyta, co plik mówi o sobie, i mówi, dlaczego nie może go użyć; pisze do niego w jego formacie czatu (ChatML, Llama 3, Gemma, Phi, Mistral, DeepSeek), pozwala myśleć modelowi, który myśli, i gramatyką trzyma jego wywołania przy narzędziach asystenta. **Mniej narzędzi dla małych modeli** w ustawieniach asystenta daje małemu 8 narzędzi zamiast 12 ([[AI#Własny model]]).
- **Model na urządzeniu na większej liczbie systemów** — AppImage (x86_64, aarch64) i Windows mają llama.cpp i whisper.cpp: model na urządzeniu, szukanie po znaczeniu i transkrypcje działają także tam, a żaden nie jest ładowany przed pierwszym użyciem. Na Androidzie model, który odpowiada albo się pobiera, pracuje dalej przy wygaszonym ekranie i za inną aplikacją (usługa pierwszoplanowa z powiadomieniem).
- **Tekst w trakcie nagrywania** — słowa pojawiają się pod nagrywarką, gdy mówisz, i w polu czatu AI, gdy dyktujesz; dłuższe nagranie staje się akapitami całych zdań, z których każdy zaczyna się od chwili, w której padł (`[[Wykład.m4a#t=83|1:23]]`, kliknięcie odtwarza od tego miejsca) ([[Dźwięk, wideo i notatki głosowe]]).
- **Pytanie na boku** — `/btw` i pytanie albo przycisk z dymkiem obok nazwy rozmowy pyta obok rozmowy w **rozmowie pobocznej**, która ją zna; **Przenieś do rozmowy** wstawia odpowiedź.
- **Agenci budzeni przez podrozmowy** — agent może pozwolić podrozmowie, żeby go obudziła, zamiast czekać: jej koniec wraca jako wiadomość („↩ Podrozmowa … odpowiedziała:”).
- **Archiwizowane same** — **Ustawienia → Rozszerzenia → AI → Archiwizuj rozmowy nieruszane przez** odkłada rozmowy starsze niż dzień, trzy dni, tydzień albo 30 dni (przypięte, odpowiadające i czekające zostają).
- **Sekret, o który prosi agent** — o token, hasło, PIN albo klucz agent prosi w **prywatnej karcie** rozmowy, nigdy w czacie; dostaje go jako plik, który możesz przeczytać tylko Ty, usuwany, gdy kończy odpowiedź ([[AI#Sekret, o który prosi agent]]).
- **Webhooki** — **Uruchamiaj ją też webhookiem** w **Edytuj…** rozmowy według harmonogramu: `POST` na jej własny adres ją uruchamia (GitHub, Home Assistant, cron, skróty iOS; na tym komputerze, w Twoim tailnecie albo przez Twoje proxy) ([[AI#Webhooki]]).
- **Co zużył agent** — wiersz Claude Code i Codeksu w **Ustawienia → Rozszerzenia → Agenci AI** mówi, ile zużył dziś i przez 30 dni, a **Zużycie…** pokazuje to dzień po dniu za 7, 30 albo 90 dni, według modelu i projektu, z kosztem tych samych tokenów przez API; także `brulion-cli acp usage`.
- **Asystent zmienia aplikację** — z modelem w sieci asystent zmienia też sam Brulion, gdy poprosisz: motyw, rozmiar czcionki, akcent, przycisk na górnym pasku, otwarcie widoku.
- **Agent na innym komputerze zmienia aplikację na telefonie** — z **Pozwól mu zmieniać działającą aplikację** w **Edytuj…** agenta jego narzędzia na komputerze zmieniają Brulion na tym urządzeniu, gdy odpowiada, i oglądają go na zrzutach ekranu (przez `brulion-cli acp serve`).
- **Obrazki w przeglądarce** — spinacz w czacie AI wybiera obrazki także w wersji w przeglądarce.

**Zmiany**
- Whisper (rozpoznawanie mowy) liczy mniejszą liczbą wątków na zajętym procesorze, więc transkrypcja nie spowalnia już reszty komputera.

## 0.29.1 — 24 listopada 2026

**Nowe**
- **Eksport HTML z hasłem** — eksport strony, folderu albo notatnika do dokumentu HTML ma przełącznik **Chroń hasłem**: plik jest zaszyfrowany (AES-256, hasło wpisujesz dwa razy) i otwiera się hasłem w aktualnej przeglądarce, także z dysku albo z e-maila. Zapomnianego hasła nie da się odzyskać ([[Import i eksport]]).
- **Obrazki w ciemnym motywie** — obrazek leży na jasnym, przygaszonym tle, więc przezroczyste schematy i skany z ciemnymi liniami są czytelne; nieprzezroczyste zdjęcie je zakrywa. **Ustawienia → Edytor → Jasne tło pod obrazkami w ciemnym motywie** je wyłącza, a **Opcje notatki…** ustawiają je dla jednej notatki (`jasne-tlo`, po angielsku `picture-backing`).
- **Dużo mniej pamięci na obrazki** — obrazek jest dekodowany w rozmiarze swojej ramki i tylko wtedy, gdy jest w widoku albo blisko niego: strona z 40 zdjęciami z telefonu zajmuje najwyżej ok. 0,5 GB zamiast 2,1 GB i przewija się bez zacięć. Zwolniona pamięć wraca do systemu, gdy aplikacja odpoczywa.

**Poprawki**
- Czat z AI na telefonie znów mieści się na ekranie: etykiety rozmowy z agentem zawijają się, zamiast wypychać wiadomości, pole wiadomości i Wyślij za prawą krawędź.
- Drobne wycieki: dwa okna, przycisk powiadomienia rozszerzenia i dwie listy, których nic nie czyściło.

## 0.29.0 — 23 listopada 2026

**Nowe**
- **Dojrzalszy czat z AI** — pisz dalej, gdy odpowiada (wiadomości czekają w kolejce, **Wyślij teraz** przez Ctrl+Enter), **Edytuj od tego miejsca** i **Rozgałęź od tego miejsca** na wiadomości, **Cytuj**, ile agent może zrobić bez pytania (osobno w każdej rozmowie), pliki zmienione w turze z **Cofnij te zmiany**, agenci przekazujący pracę innym agentom, rozmowy według harmonogramu („codziennie o 7:30”), limity subskrypcji Claude Code i Codex obok agenta, dyktowanie na komputerze oraz wykresy, diagramy Mermaid i wzory rysowane w odpowiedziach. Na liście są przypięte i zarchiwizowane rozmowy, szukanie w wiadomościach i znaczki przy rozmowach, które na Ciebie czekają.
- **Zgłoś odpowiedź AI** — **Zgłoś odpowiedź…** w menu odpowiedzi: wybierz powód, zobacz i popraw zgłoszenie, a potem je wyślij — albo tylko ukryj odpowiedź.
- **Przypomnienia słowami** — przypomnienie w edytowanym bloku brzmi „jutro 18:00”, ma swoje menu (odłóż, zmień, usuń), a kursor przeskakuje je jak jeden znak.
- **Tabele z klawiatury** — strzałki i Tab przechodzą między komórkami; Shift ze strzałkami zaznacza komórki do skopiowania, wycięcia, wyczyszczenia albo wklejenia (TSV, CSV, tabele Markdown); pole widoku bazy danych też przechodzi Tabem i strzałkami.
- **Dataview: zapytania w tekście i kalendarze** — `` `= this.file.name` `` pokazuje swoją wartość, a zapytanie `CALENDAR` to miesiąc Twoich stron.
- **Szukanie w dokumentach** — szukanie w całym notatniku czyta też pliki Worda (DOCX), PowerPointa (PPTX), OpenDocument (ODT) i EPUB (`w:dokumenty`).
- **Witryny chronione hasłem** — publikowanie może zaszyfrować każdą stronę i obrazek; odwiedzający otwierają je hasłem, w swojej przeglądarce.
- **Wydarzenia z kalendarza dzwonią** — alarmy wydarzeń CalDAV dzwonią jak Twoje przypomnienia; seria zmieniona „to i następne”, podzadania przeniesione pod inne zadanie, `brulion-cli calendar`.
- **Motywy jako strony** — strona z blokiem ```` ```theme ```` to motyw, który wybierasz w **Ustawienia → Wygląd → Motywy**, synchronizowany z notatnikiem i udostępniany jako plik; **Zapisz wygląd jako stronę motywu**.
- **Pisownia wszędzie** — podkreślenia w trybie źródła Markdown (Ctrl+E) i w blokach, których nie edytujesz, z tymi samymi podpowiedziami.
- **Opcje notatki** — **Opcje notatki…** w menu strony: numery linii w blokach kodu, ramki wokół obrazków, szerokość tekstu i to, czy jej zadania są w Zadaniach — tylko dla tej notatki (właściwości strony, synchronizowane z plikiem). Dla całego urządzenia: **Ustawienia → Edytor → Numery linii w blokach kodu** i **Ramka wokół obrazków** (obrazki leżą teraz na kolorze strony, bez ramki).
- **Fiszki** — ustawienia wtyczki Spaced Repetition (separatory, znacznik końca fiszki, luki z pogrubienia i klamer, foldery jako talie) należą do notatnika, a notatki z tagiem `#review` powtarzasz w całości.
- **Klawisze Vima** — Ctrl+A / Ctrl+X na liczbach, zdania, H M L, makra (`q`, `@`), `:g` i `:normal`.
- **Rozszerzenia** — `b.app.inputRule` (`->` zmienia się w `→` w trakcie pisania), `b.app.tagStyle` (odcień bloków z tagiem `#pilne`), pięć nowych miejsc na ich przyciski (menu karty, drzewo folderów, dolny pasek telefonu, pasek nad klawiaturą, udostępnianie), ustawienia notatnika w `b.app.settings()` oraz wartości makr w Zadaniach, odnośnikach zwrotnych, wynikach zapytań i kopiowanym tekście.
- **Kopie zapasowe** — **Przywróć z pliku…** (**Ustawienia → Kopie zapasowe**) przyjmuje kopię Brulionu skądkolwiek, także innego notatnika, i najpierw mówi, co w niej jest; pliki dowolnej wielkości wracają w małej pamięci, a przeglądarka kompresuje w kopiach także duże pliki.
- **I więcej** — wzory z artykułów w Web Clipperze, polskie instrukcje 144 ćwiczeń w Siłowni, wersja dla Google Play synchronizująca wybrany folder, duże załączniki synchronizowane i importowane w małej pamięci, ustawienia na telefonie jako zwykła lista.

**Poprawki**
- Okno zamknięte nad stroną nie oddaje już klawiatury ukrytemu Dziennikowi.
- Bloki kodu w widokach rozszerzeń tracą płotki i się zawijają.

## 0.28.1 — 22 listopada 2026

**Nowe**
- **Szukanie po znaczeniu** — **Ustawienia → Szukaj → Szukaj po znaczeniu** znajduje notatki po tym, co znaczą, a nie tylko po słowach: „ciasto z jabłkami” znajdzie „Szarlotkę babci”, angielskie zapytanie — polską notatkę. Za pierwszym razem pobiera mały model (Multilingual E5 Small, 126 MB), który potem działa na tym urządzeniu, bez internetu. Domyślnie wyłączone; na komputerze i na Androidzie ([[Szukanie#Szukanie po znaczeniu]]).
- **Nazwy obok widoków** — na komputerze pasek widoków rozsuwa się, gdy zatrzymasz na nim kursor: nazwa notatnika, nazwa każdego widoku z plakietką i skrótem, stan synchronizacji. Rozsuwa się nad panelem stron, więc nic się nie przesuwa, i zwija, gdy kursor odjedzie; Tab też go rozsuwa. Widoki są w grupach oddzielonych kreskami, wybrany ma odcień akcentu i słupek przy krawędzi. **Ustawienia → Wygląd → Układ → Nazwy obok ikon widoków** to wyłącza (nazwy znów pokazują dymki).
- **„Atrament”** — ciepłe, węglowe ciemne tło z ciepłym, papierowo-białym tekstem: **Ustawienia → Wygląd → Ciemne tło → Atrament** (także `--surface ink` i `b.app.settings`).
- **Karty jak w przeglądarce** — na grafitowym i atramentowym tle aktywna karta ma zaokrąglone rogi i łączy się ze stroną jak w przeglądarce.
- **Przycisk panelu bocznego zostaje na miejscu** — schowanie panelu stron już nie przesuwa jego przycisku: panel wysuwa się pod pasek widoków i wraca tak samo, w szerokości, w jakiej go zostawiłeś.
- **Karty przewijają się do widoku** — nowa karta (Ctrl+T) albo wybrana przewija się do widoku; ‹ › na końcach paska, gdy karty się nie mieszczą.
- **Na telefonie** — pasek edycji znika razem z klawiaturą (Wstecz, klawisz samej klawiatury) i wraca po dotknięciu tekstu; podpowiedzi nowej rozmowy z AI przewijają się w miejscu wiadomości, więc pole wiadomości zostaje nad klawiaturą; tabele w odpowiedziach AI wyglądają jak tabele.

**Poprawki**
- Starszy zapis tego, co szukanie po znaczeniu przeczytało, mógł trafić na dysk po zamknięciu notatnika, nadpisując nowszy.

## 0.28.0 — 22 listopada 2026

**Nowe**
- **Nowy wygląd** — grafit zamiast czerni: warstwy szarości, łagodniejsze kształty i kolor akcentu na głównym przycisku każdego widoku (czarne i szaroniebieskie tło zostają: **Ustawienia → Wygląd → Ciemne tło**). Na telefonie: pływający pasek nawigacji, który podpisuje widok, w którym jesteś, okrągły znak notatnika zamiast ☰, podpisane ikony w szufladzie, menu strony wysuwane od dołu, ustawienia jako lista sekcji; tryb czytania i panel boczny w **⋮**. Krótsze opisy w ustawieniach, foldery journals i templates pokazane jako Dziennik i Szablony.
- **Rozmiar interfejsu** — **Ustawienia → Wygląd → Rozmiar interfejsu**: Automatyczny (większy na dużych ekranach — monitor 1440p 115 %, 4K przy 100 % 150 %) albo 90–175 %; także **Powiększ interfejs** (Ctrl+Alt+=), **Pomniejsz interfejs** (Ctrl+Alt+-) i **Rozmiar interfejsu: automatyczny** (Ctrl+Alt+0) w palecie. Na komputerze; telefony zachowują swoje rozmiary.
- **Udostępnij agentów telefonowi** — **Ustawienia → Rozszerzenia → Agenci AI → Udostępnij agentów telefonowi**: komputer uruchamia swoich agentów dla innych urządzeń na otwartym notatniku i pokazuje kod QR do sparowania. W tailnecie adres pochodzi z Tailscale, telefon znajduje agentów w ustawieniach notatnika (**Dodaj** przy każdym), a Twoje własne urządzenia parują się bez kodu ([[AI#Agent na innym komputerze]]).
- **Agent pracuje, gdy telefon śpi** — na Androidzie ciche powiadomienie („Claude Code odpowiada…”, z przyciskiem **Zatrzymaj**) sprawia, że odpowiedź przychodzi przy wygaszonym ekranie; pytanie agenta czeka na telefon (godzinę, `acp serve --question-wait`).
- **Asystent Brulionu w Zed i JetBrains** — `brulion-cli acp agent` ([[Wiersz poleceń i agenci AI#Asystent Brulionu w edytorze]]).
- **claude.ai i ChatGPT z aplikacji** — **Ustawienia → Rozszerzenia → claude.ai i ChatGPT** uruchamia zdalny serwer MCP, dopóki działa Brulion.
- **Aplikacja jako kod** — `b.app` pozwala rozszerzeniom ustawiać motyw i ustawienia oraz dodawać przyciski i pozycje do pasków aplikacji; agenci AI zmieniają działającą aplikację na żywo, każdą zmianę można cofnąć ([[API rozszerzeń]]).
- **Zdjęcia ćwiczeń w Siłowni**, pobierane po otwarciu ćwiczenia.
- **Tabele** — `<br>` w komórce łamie wiersz (nagłówek do trzech linii); pasek przewijania pod tabelą szerszą niż strona.
- **Opcje agentów AI** mówią, co ustawiają: „Model: Opus 5.5”, „Wysiłek: wysoki”, „Tryb: auto”; opcja wł./wył. jest przełącznikiem (**Tryb szybki**).

**Poprawki**
- Rzadka awaria przy zamykaniu (lista budowana jeszcze w chwili zamknięcia okna).
- Zapis po pisaniu w źródle Markdown już nie zatrzymuje okna.

## 0.27.0 — 21 listopada 2026

**Nowe**
- **Twój agent AI na telefonie** — w czacie z AI na telefonie (i w przeglądarce) może odpowiadać Claude Code, Codex albo OpenCode działający na Twoim komputerze, z Twoją subskrypcją: `brulion-cli acp serve` uruchamia tam agenta w kopii notatnika na tamtym komputerze (z `--nextcloud` synchronizowanej przed każdą turą i po niej; na NixOS usługa `services.brulion-acp`). Sparuj raz: zeskanuj aparatem telefonu kod QR, który pokazuje `brulion-cli --format text acp pair`, i stuknij **Sparuj** — albo **Ustawienia → Rozszerzenia → Agenci AI → Dodaj → Agent na innym komputerze…** z adresem i kodem. Wszystko, co agent robi w czacie, działa tak samo, a jego pliki, polecenia i narzędzia Brulionu są tamtego komputera. Telefon może w tym czasie zasnąć, a gdy Android zamknie Brulion w trakcie tury, agent kończy pracę na komputerze i odpowiedź pojawia się po ponownym uruchomieniu Brulionu. Łącz się z komputerem tylko w swojej własnej sieci (tailnet, VPN): [[AI#Agent na innym komputerze]].

## 0.26.0 — 20 listopada 2026

**Nowe**
- **Agenci AI w czacie (ACP)** — **Ustawienia → Rozszerzenia → Agenci AI → Dodaj** ustawia agenta AI, którego uruchamiasz na komputerze: Claude Code (`npx -y @agentclientprotocol/claude-agent-acp`), Codex, Gemini CLI, OpenCode albo **Inny agent…** z własnym poleceniem; **Sprawdź** uruchamia go w folderze notatnika i mówi, czy odpowiada i jakim modelem. Wybrany jako ten, kto odpowiada w rozmowie, odpowiada przez Agent Client Protocol i loguje się sam, więc działa Twoja subskrypcja Claude Pro/Max albo ChatGPT. Czyta i zmienia pliki notatnika przez Brulion (nigdy poza notatnikiem, nigdy zaszyfrowanej strony), uruchamia polecenia w terminalach, których wynik widać w rozmowie, i dostaje narzędzia Brulionu przez `brulion-cli mcp`. Rozmowa pokazuje jego plan i kroki, zmianę pliku jako porównanie wersji i jego pytania (**Allow**, **Reject** …; komunikat z przyciskiem **Otwórz**, gdy jesteś gdzie indziej); jego model, tryb i wysiłek to chipy nad rozmową, zapamiętywane na kolejne sesje, razem z zajętym kontekstem i kosztem; `/` pokazuje jego polecenia; **Zatrzymaj** przerywa jego turę i polecenia. Rozmowa wraca do swojej sesji po ponownym uruchomieniu, zmieniona w międzyczasie dostaje nową, a usunięta ją zamyka. Tylko na komputerze.

## 0.25.0 — 20 listopada 2026

**Nowe**
- **Fiszki** — notatka z tagiem `#fiszki` (albo `#flashcards`) jest talią: `Stolica Peru::Lima` to fiszka, `:::` robi dwie (w obie strony), wiersz `?` — fiszkę z kilku wierszy, a zakreślony tekst (`Najwyższe są ==Rysy==`) i luki Anki `{{c1::…}}` — luki; bloki `#card` z Logseqa działają bez zmian. Brulion pyta o każdą fiszkę tuż przed tym, jak wyleciałaby Ci z pamięci, a termin wyznacza FSRS (jak w Anki): **Fiszki** na pasku bocznym pokazują talie według tagów, stron albo folderów z tym, co czeka dziś, w sesji oceniasz fiszkę: **Znowu**, **Trudne**, **Dobrze** albo **Łatwe** (1–4, **Cofnij** klawiszem U), a **Statystyki** pokazują dni, odsetek zapamiętanych i nadchodzące powtórki. Każda powtórka zapisuje się obok swojej fiszki we własnym formacie wtyczki Spaced Repetition albo Logseqa; `brulion-cli card due` i `card review` pozwalają agentowi Cię przepytać. Zobacz [[Fiszki]].
- **Tablice (canvas)** — pliki `.canvas` w otwartym formacie JSON Canvas z Obsidian Canvas: karty tekstowe, notatki (cała strona albo sekcja), obrazy, rysunki, PDF-y, pliki i adresy stron na nieskończonej powierzchni, w grupach i połączone liniami — **Nowa tablica** w palecie, w menu stron albo w menu folderu; dwuklik dodaje kartę, strona przeciągnięta z paska bocznego staje się kartą, a przeciągnięcie z boku karty ją łączy. Tablica zrobiona w Obsidianie otwiera się taka, jaka jest, a Brulion zmienia tylko to, co zmienisz. Jej notatki i linki są odnośnikami i są w grafie, wyszukiwanie znajduje jej karty, zmiana nazwy strony poprawia tablice, które ją pokazują, synchronizacja scala tablicę karta po karcie (gdy się nie da — **Scal tablice** w centrum synchronizacji), a **Więcej** eksportuje ją jako obraz PNG albo SVG. Zobacz [[Tablice]].
- **Widoki zapytań** — bloki zapytań filtrują po właściwościach stron i bloków z dwoma dwukropkami — `koszt::>100`, `status::"w toku"`, `termin::dziś..+7d`, `właściciel::[[Jan Kowalski]]`, `termin::brak`, `-status::zrobione` —, sortują i grupują po nich i pokazują wyniki przez `widok:tabela`, `widok:tablica`, `widok:galeria`, `widok:kalendarz` albo `widok:lista`: kliknięta komórka zmienia tę jedną właściwość w jej stronie (Ctrl+Z albo **Cofnij** w komunikacie), karta przeciągnięta do innej kolumny albo wpis na inny dzień zapisuje nową wartość, `kolumny:` dodaje kolumny z formułami, a `podsumowanie:` sumy i średnie. Zobacz [[Zapytania]].
- **Bazy z Obsidiana** — plik `.base` otwiera się jako strona ze swoimi widokami (tabela, karty, lista, tablica kanban), filtrami, formułami, sortowaniem, grupami i podsumowaniami jak w Obsidianie; notatka pokazuje widok bazy tam, gdzie ją osadza (`![[Książki.base]]`, `![[Książki.base#Czytam]]`), albo w bloku kodu `base`. Zmiana komórki albo przeciągnięcie karty zapisuje właściwość notatki, a nowe sortowanie albo kolumny wracają do bazy. `brulion-cli query` i `brulion-cli base` wypisują te widoki jako tabele. Zobacz [[Zapytania]].
- **Inne kalendarze** — **Centrum synchronizacji → Kalendarze** (albo **Zarządzaj kalendarzami…** w kalendarzu) subskrybuje kalendarz po adresie (`https://…`, `webcal://…`; tajny adres iCal Kalendarza Google) — tylko do odczytu, pobierany co 1, 6 albo 24 godziny — i łączy konta CalDAV — Nextcloud, Fastmail, iCloud, Radicale, Baïkal…: ich wydarzenia widać w kalendarzu w ich kolorach (**Nowe wydarzenie…**, **Edytuj** i **Usuń** w kalendarzu CalDAV, **Zapisz w dzienniku** w każdym), a zadania stają się liniami zadań na stronie kalendarza, synchronizowanymi w obie strony: stan, daty, priorytet, powtarzanie, przypomnienia i tagi. Gdy naraz miałoby zniknąć wiele zsynchronizowanych zadań, nic nie zostanie usunięte bez Twojego potwierdzenia. Na Androidzie synchronizuje je też sprawdzanie w tle. Zobacz [[Dziennik, kalendarz i szablony]] i [[Synchronizacja]].
- **Zaszyfrowane notatki** — **Zaszyfruj zaznaczenie…** w menu tekstu (albo `/encrypt`) zamienia tekst w zablokowany znaczek, **Zaszyfruj stronę…** zamienia stronę w plik `.mdenc` (nową tworzy **Nowa zaszyfrowana strona…** z palety): w pliku, na innych urządzeniach, na serwerze i w kopiach zapasowych są tylko pomieszane znaki, AES-256-GCM w formatach wtyczki Meld Encrypt do Obsidiana, więc te same notatki otwierają się tam tym samym hasłem. Wpisane hasło jest pamiętane przez 5 minut (**Ustawienia → Prywatność**: od 1 minuty do 1 godziny) i nigdy nigdzie nie jest zapisywane; wyszukiwanie, zadania, przypomnienia i publikowanie pomijają zaszyfrowany tekst. Zapomnianego hasła nie da się odzyskać. Zobacz [[Prywatność i szyfrowanie]].
- **Blokada aplikacji** — **Ustawienia → Prywatność → Ustaw PIN…** (od 4 do 16 cyfr) stawia PIN przed całą aplikacją; na Androidzie **Użyj blokady telefonu** bierze zamiast niego odcisk palca, twarz albo blokadę ekranu (w przeglądarce jest tylko PIN). Brulion blokuje się przy starcie, po wyjściu z niego (od razu albo po chwili), a na komputerze także po chwili bezczynności; **Zablokuj Brulion** w palecie blokuje od razu. Gdy jest zablokowany, nie widać nic z notatek, zaszyfrowane notatki też się blokują, widżety Androida pokazują „Brulion jest zablokowany”, a lista ostatnich aplikacji nie pokazuje jego obrazu. Zobacz [[Prywatność i szyfrowanie]].
- **Szukanie w PDF-ach i obrazach** — szukanie w całym notatniku (Ctrl+Shift+F) czyta też tekst PDF-ów i obrazów notatnika, w tle, na urządzeniu: wynik z PDF-a podaje swoją stronę i otwiera się na niej z podświetlonymi słowami, obraz otwiera się z zaznaczonymi słowami i swoim **Rozpoznanym tekstem**; **Załączniki** pod polem oraz `w:pdf`, `w:obrazy` (`in:pdf`, `in:pictures`) zawężają wyniki. **Ustawienia → Szukaj** włączają rozpoznawanie tekstu (OCR) skanów i zdjęć programem Tesseract — wbudowanym w pakiet Nix z polskim i angielskim; na innych Linuksach i na Windows trzeba zainstalować Tesseract. Na Androidzie PDF-y są czytane od Androida 15, bez OCR; wersja w przeglądarce nie czyta załączników. Zobacz [[Szukanie]].
- **Dźwięk, wideo i notatki głosowe** — `![[Wykład.mp3]]` albo `![[Wycieczka.mp4]]` to odtwarzacz (MP3, M4A, WAV, Ogg, Opus, FLAC, 3GP; MP4, WebM, OGV, MOV, MKV): prędkość od 0,5× do 2×, pełny ekran dla filmu, jedno naraz, a nagranie gra dalej na małym pasku, gdy przejdziesz gdzie indziej; `#t=1:23` zaczyna od danej chwili, a **Kopiuj link do 1:23** kopiuje taki link. `/Notatka głosowa`, mikrofon nad klawiaturą telefonu, **Nagraj notatkę głosową** z palety albo szybka notatka nagrywa do folderu załączników (`Nagranie 2026-11-20 18.30.m4a`), a z pobranym modelem mowy (**Ustawienia → Rozszerzenia → Mowa**: Base 78 MB, Small 252 MB, Large Turbo 547 MB) Brulion spisuje tuż pod nagraniem, co zostało powiedziane, na urządzeniu, modelem Whisper od OpenAI; **Więcej → Spisz tekst** robi to z każdym nagraniem. Odtwarzacze na Linuksie, Windows i Androidzie (przeglądarka otwiera nagranie w nowej karcie); zamiana mowy na tekst w aplikacji na Androida i w pakiecie Nix. Zobacz [[Dźwięk, wideo i notatki głosowe]].
- **AI w edytorze** — z włączonym Asystentem AI zaznacz tekst (albo postaw kursor w bloku, albo zaznacz bloki) i wybierz **Przepisz…** — **Krócej**, **Jaśniej**, **Popraw pisownię i gramatykę**, **Bardziej oficjalnie**, **Swobodniej**, przekład albo własne słowa —, **Pisz dalej** albo **Streść**: w menu tekstu albo bloku, w palecie (**AI: Przepisz…**, Ctrl+Shift+A) i pod ✨ na paskach narzędzi telefonu; w trybie źródła też. Odpowiedź widać na żywo, a przy przepisywaniu także, co się zmienia, słowo po słowie; notatka zmienia się dopiero po **Zastąp** albo **Wstaw**, a jedno **Cofnij** to odwraca. Zobacz [[AI]].
- **Czat z AI potrafi więcej** — kilka rozmów odpowiada naraz (model na urządzeniu po kolei); spinacz dodaje obrazki (z pliku, wklejone albo upuszczone, **Zrób zdjęcie** na telefonie); na Androidzie mikrofon pozwala dyktować; każda wiadomość ma swoją godzinę; menu rozmowy zmienia jej nazwę albo ją usuwa, z **Cofnij**; rozmowę za długą dla małego modelu AI czyta od późniejszego pytania, a linia pokazuje, od którego; namysł modelu jest zwinięty do jednej szarej linijki. Polecenie rozszerzenia z `chat = true` może odpowiadać zamiast asystenta (**Odpowiada: …**). Zobacz [[AI]].
- **Obrazki dla własnego modelu** — Brulion Assistant 1.7B i LFM3 1.7B czytają tylko tekst: gdy pobierzesz też LFM3-VL 2B, Brulion wczyta go do obrazka na ich miejsce (kilka sekund dłużej), a potem wraca do wybranego modelu — w pamięci jest zawsze jeden model. Ustawienia mówią, który model ogląda obrazki za wybrany. Zobacz [[AI]].
- **Twoje notatki w claude.ai i ChatGPT** — `brulion-cli mcp serve` to zdalny serwer MCP przez HTTPS dla własnych łączników claude.ai (także w aplikacji Claude) i ChatGPT: ustaw hasło przez `brulion-cli mcp password`, uruchom serwer za odwrotnym proxy albo tunelem (Tailscale Funnel, Cloudflare Tunnel), dodaj w aplikacji jego adres z `/mcp` i zaloguj się; na stronie logowania decydujesz, czy aplikacja może tylko czytać, czy także pisać, a usuwanie stron jest wyłączone bez `--allow-destructive`. `mcp clients` pokazuje połączone aplikacje, `mcp revoke` je odłącza. Na NixOS: zabezpieczona usługa `services.brulion-mcp`. Zobacz [[Wiersz poleceń i agenci AI]].
- **Publikowanie** — **Publikuj**, trzecia karta widoku **Import i eksport** (także **Opublikuj…** w menu strony, **Opublikuj folder…** w menu folderu, w przeglądzie tagu i w palecie): strona, foldery, tagi albo cały notatnik — jeśli chcesz, ze stronami, do których prowadzą linki — jako **Strony WWW** (strona na notatkę, spis, strony tagów, odnośniki zwrotne, wyszukiwarka) albo **Jeden dokument**, na GitHub Pages, do folderu Nextclouda z publicznym linkiem (jeśli chcesz, z hasłem i datą ważności), na serwer WebDAV albo do folderu. **Podgląd** wymienia, co by się zmieniło, i każdą pominiętą stronę z powodem; publikacja wysyła tylko zmiany (na GitHubie jeden commit), plik zmieniony przez kogoś w miejscu docelowym zostaje zastąpiony dopiero na Twoje polecenie, a **Wycofaj publikację…** usuwa wszystko. Strony z `publikuj: nie`, zaszyfrowane strony i fragmenty, ukryte foldery i kopie konfliktów nigdy nie są publikowane. To samo robi `brulion-cli publish`. Zobacz [[Import i eksport]].
- **Brulion Web Clipper** — rozszerzenie przeglądarki dla Chrome, Chromium, Brave, Edge (od wersji 121) i Firefoksa (od wersji 140): artykuł ze strony, zaznaczenie, cała strona, zrzut ekranu, link albo obrazek trafia do notatnika jako Markdown z obrazkami — jako nowa strona (w `Wycinki`), do dzisiejszego dziennika albo do sekcji nagłówka, według szablonu (Brulionu, w stylu Web Clippera Obsidiana albo Joplina, albo strony z folderu szablonów). Alt+Shift+B je otwiera, Alt+Shift+K od razu wycina. Przeglądarka przekazuje wycinek do `brulion-cli` na tym samym komputerze: **Ustawienia → Aplikacja → Rozszerzenie przeglądarki (Web Clipper) → Połącz przeglądarki** albo `brulion-cli clip install` (na NixOS `programs.brulion.webClipper`). Nie ma go jeszcze w sklepach przeglądarek: jego paczki są wśród plików wydania (`brulion-clipper-…-chrome.zip`, `brulion-clipper-…-firefox.xpi`). Zobacz [[Import i eksport]].
- **Nowe źródła importu** — **CSV** (Excel, LibreOffice, Arkusze Google, Numbers…): strona na wiersz z komórkami jako właściwościami z typami i bazą Obsidiana jako tabelą albo jedna strona z tabelą; karta **Kolumny i właściwości** najpierw przypisuje tytuły, treść i każdą kolumnę, a eksporty ze starego polskiego Excela, separatory `;` i pliki bez wiersza nagłówka Brulion rozpoznaje sam. **Airtable** (CSV z załącznikami albo osobisty token dostępu), **Todoist** (projekty jako strony z zadaniami z sekcjami, podzadaniami, priorytetami, terminami, powtórzeniami, etykietami i komentarzami — przez token API albo z eksportu), **OneNote** (po zalogowaniu w Microsoft z uprawnieniem `Notes.Read`; nie w wersji w przeglądarce) i **Apple Notes** (folder `group.com.apple.notes` skopiowany z Maca). `brulion-cli import <plik, folder albo ZIP>` robi to samo, a `--dry-run` pokazuje plan. Zobacz [[Import i eksport]].
- **Automatyzacja** — linki `brulion://` otwierają stronę (przy nagłówku, bloku albo wierszu), dziennik danego dnia, wyszukiwanie albo widok albo dodają szybką notatkę, zadanie z datami, tekst na końcu albo początku strony czy nową stronę z szablonu: `brulion://task?text=Zadzwoni%C4%87%20do%20mamy&remind=jutro%20o%2018`. **Ustawienia → Automatyzacja** tworzą link i pozwalają go wypróbować. Link, który zapisuje, najpierw pokazuje „Zapisać z linku?”, chyba że ma klucz automatyzacji notatnika (zostaje na tym urządzeniu); link nigdy niczego nie usuwa ani nie nadpisuje. Linux i Windows otwierają je skądkolwiek (`xdg-open`, `start`), przeglądarka po **Zezwól** jako linki `web+brulion:`, a link w notatce da się kliknąć. Na Androidzie: intencje Taskera, Automate i MacroDroida (z kluczem zapis w tle, także przy zamkniętym Brulionie, z rozgłoszeniem wyniku), kafelki Szybkich ustawień **Szybka notatka** i **Nowe zadanie** oraz skróty na ikonie aplikacji. `brulion-cli uri build`, `open` i `run`. Zobacz [[Automatyzacja]].
- **Makra i widoki rozszerzeń na stronach** — `{{ext:silownia/rekord Przysiad}}` w dowolnej notatce pokazuje to, co wylicza rozszerzenie, zawsze aktualne (wpisz `{{`, żeby wybrać; eksport do HTML, PDF i Worda pokazuje wartość), a zmienna szablonu, np. `{{silownia/plan Nogi}}`, wypełnia szablon, gdy zostaje użyty. Blok kodu `view` rysuje widok rozszerzenia na stronie (**Widok: …** w menu ukośnika), a widok może być sekcją panelu bocznego przy stronach albo dniach dziennika — Nawyki pokazują tam odhaczenia dnia. Widoki dostają pola tekstowe, listy wyboru, suwaki, daty, przełączniki i paski postępu, a kod Luau ma kolory składni w blokach `luau` i w trybie źródła. Zobacz [[Rozszerzenia]] i [[API rozszerzeń]].
- **Silnik rozszerzeń** — reakcje słyszą zmiany innych rozszerzeń (`by`) i nowe zdarzenia: `"task"`, `"journal"`, `"open"`, `"day"`, `"timer"`. Rozszerzenie ma własne ustawienia (`b.settings`, przycisk **Ustawienia** przy nim w **Ustawienia → Rozszerzenia**), uruchamia timer (`b.timer`), który odlicza pod górnym paskiem i kończy się powiadomieniem — na Androidzie także przy zamkniętym Brulionie —, dzieli się kodem przez `b.require`, dostaje zaznaczony tekst jako `ctx.selection` i skróty klawiszowe (`key =`, **Ustawienia → Skróty klawiszowe**) i daje się skopiować do innego notatnika. Na komputerze i na Androidzie sprawdzanie typów Luau czyta kod przy każdym zapisie i pokazuje ostrzeżenie z numerem wiersza („działa · 1 ostrzeżenie o typach, wiersz 14: …”); `--!strict` sprawdza też Twoje adnotacje. Nowe funkcje `b` zmieniają pojedyncze bloki i wiersze (`b.insertBlock`, `b.setTask`, `b.setProperty`, `b.replaceLine`…), znajdują strony i bloki po właściwościach i liczą daty (`b.addDays`, `b.weekday`…). `brulion-cli extension diff`, `settings` i `copy`. Zobacz [[API rozszerzeń]].
- **Siłownia** — **Katalog ćwiczeń** z 879 ćwiczeniami (51 Brulionu i free-exercise-db, domena publiczna) do przeszukania po polsku albo po angielsku i zawężenia mięśniem, sprzętem i rodzajem, z mięśniami i opisem wykonania, do dopisania do dzisiejszego treningu albo jako strona; **Objętość**: serie × powtórzenia × ciężar na mięsień i tydzień (mięśnie główne całą, pomocnicze połowę), wobec poprzednich tygodni, z wykresem i mapą ciepła; **Waga**: pomiary jako `- 82,5 kg 18 % rano #waga`, trend i jego zmiana w 7 i 30 dni (`{{ext:silownia/waga}}` gdziekolwiek); kg albo lb w ustawieniach. Każde ćwiczenie w widoku **Dziś** jest kartą z tymi samymi trzema wierszami, a na Androidzie powiadomienie timera przerwy przychodzi też przy zamkniętym Brulionie. Zobacz [[Siłownia]].
- **Klawisze Vima** — **Ustawienia → Edytor → Klawisze Vima** (albo **Klawisze Vima** w palecie, albo na górze **Ustawienia → Skróty klawiszowe**) dają edytorowi bloków i trybowi źródła Markdown tryby Vima — normalny, wstawiania, wizualny i zastępowania — z trybem na pasku stanu (`NORMALNY`, `WSTAWIANIE`): ruchy z licznikami, `f` / `t`, operatory z ruchami i obiektami tekstowymi (`ciw`, `da(`, `yip`), `dd`, `yy`, `p` i `P` na całych blokach, `o` / `O`, `>>` / `<<`, `J`, cofanie po zmianach (`u`, Ctrl+R) i `.`, szukanie (`/`, `?`, `n`, `*`), `:s` i `:%s` (zwykły tekst), `:w`, `:q`, rejestry (`"a`, `"+` dla schowka systemu), znaczniki i zwijanie (`za`, `zR`). Ctrl+R ponawia, Esc wychodzi z trybu skupienia, a skróty aplikacji działają dalej. Zobacz [[Skróty klawiszowe]].

**Zmiany**
- **Przeczytaj i uruchom** — rozszerzenie nowe albo zmienione gdzie indziej zostaje zatwierdzone po przeczytaniu: przycisk pokazuje jego kod — co się zmieniło, odkąd zostało tu zatwierdzone, na zielono i czerwono, albo cały —, co może robić i o co prosi na nowo, a **Uruchom tę wersję** zatwierdza dokładnie tę wersję; gdy synchronizacja zmieni ją w międzyczasie, nic nie zostaje zatwierdzone. Zobacz [[Rozszerzenia]].
- **Nawyki w Luau** — nawyki to wbudowane rozszerzenie, jak Siłownia: **Ustawienia → Rozszerzenia → Nawyki** je wyłączają i włączają, a **Kod nawyków → Edytuj kod** umieszcza ich kod na stronie, którą możesz zmieniać (tak samo **Kod fiszek** i, pod AI, **Kod asystenta**). Widok mówi, ile dzisiejszych nawyków jest zrobionych; prawy przycisk albo przytrzymanie nawyku czy dnia daje do wyboru: zrobione, pominięte, bez odhaczenia, dziennik i definicję; ← → i PgUp / PgDn zmieniają miesiące, a **Ten miesiąc** wraca; nawyk, którego Brulion nie rozumie, albo zapisany dwa razy dostaje kartę, która o tym mówi, a odhaczenia z dwóch notatek dziennika jednego dnia liczą się obie. `{{ext:nawyki/seria Czytanie}}` pokazuje serię. Zobacz [[Nawyki]].
- **Ekran startowy** — mieści się w szerokim oknie (dwie kolumny, bez przewijania przy 1280×800) i stawia na pierwszym miejscu **Ostatnie notatniki**, każdy z folderem i datą ostatniego otwarcia (kliknięcie albo Enter go otwiera); notatnik, którego folderu nie ma, jest oznaczony „Brak folderu” (albo „Niedostępny”, gdy folder sieciowy nie odpowiada), nic nie zostanie tam utworzone, a **Usuń z listy** (×, Delete) zdejmuje go z listy — sam folder zostaje nietknięty. **Otwórz notatnik** otwiera albo tworzy folder (skarbiec Obsidiana — taki, jaki jest), a niżej są **Importuj notatki**, **Otwórz z GitHuba…** i **Wypróbuj przykładowy notatnik**. Lista pamięta do 12 ostatnich notatników (wcześniej 8). Zobacz [[Pierwsze kroki]].
- **Mniejszy APK** — APK na Androida jest ponad dwa razy mniejszy (około 51 zamiast 117 MB): jego biblioteki są skompresowane, a Android rozpakowuje je przy instalacji (około 40 MB więcej na telefonie). Pakiet Nix i AppImage nie zawierają już tablicy symboli programu, czyli jednej trzeciej jego pliku.
- **`--profile <nazwa>`** — aplikacja i `brulion-cli` przyjmują profil w wierszu poleceń; uruchomienia testowe (`--selftest-…`, `--screenshot`) same używają profilu „test” i nie zapełniają już listy ostatnich notatników.

**Poprawki**
- **Dymki czatu z AI** — odpowiedź z kodem w wierszu, tagiem albo datą znów wypełnia swój dymek; kurczył się do kilku liter w wierszu.
- **Windows** — PDF przeczytany przez wyszukiwanie zostaje od razu zamknięty, więc menedżer plików albo Syncthing może zmienić jego nazwę, zastąpić go albo usunąć; plik anulowanej notatki głosowej zostaje usunięty, gdy system go puści; zdalny serwer MCP zapisuje logowania także wtedy, gdy inny program trzyma plik otwarty.

## 0.24.0 — 19 listopada 2026

**Nowe**
- **Własny model asystenta** — w Ustawieniach → AI → Na tym urządzeniu pierwszy jest Brulion Assistant 1.7B: LFM3 1.7B wytrenowany do narzędzi asystenta, dodatek 97 MB do pliku LFM3 1.7B. Robi więcej z tego, o co prosisz (232 z 245 zadań testowych zamiast 174), i odpowiada od razu, kilkudziesięcioma słowami zamiast minut myślenia. Urządzenie, które używa już poprzedniego domyślnego modelu, zostaje przy nim.
- **Czat z AI na żywo** — odpowiedź pojawia się słowo po słowie, a przed nią to, co model myśli, małymi szarymi literami; z modelem na urządzeniu widać też, jak szybko pisze („16,7 tok/s”, z ostatnich dwóch sekund). Tak samo z Claude, z serwerem zgodnym z OpenAI i z modelem na urządzeniu. Zobacz [[AI]].

**Zmiany**
- **Zatrzymaj** zatrzymuje też model: model na urządzeniu przestaje pisać, a połączenie z dostawcą zostaje zamknięte, więc następne pytanie nie czeka za przerwaną odpowiedzią.
- **Asystent nie znajduje już własnej rozmowy**, gdy przeszukuje albo wylicza notatki — rozmowa zawiera Twoje pytanie słowo w słowo, a mały model czytał ją zamiast notatek i tracił na tym minuty na telefonie.
- **Mniej rysowania, gdy AI odpowiada**: wskaźniki pracy AI obracają się skokowo, ✨ na górnym pasku stoi, gdy czat pokazuje odpowiedź, a na nowo układa się tylko pisany akapit — rysowanie okna sześćdziesiąt razy na sekundę zabierało na telefonie procesor modelowi.
- **Płynnie w dużych notatnikach**: notatka zapisuje się w tle, a odświeża się tylko to, co widać na ekranie i czego dotyczy zmiana — w notatniku z 10 000 notatek aplikacja nie staje już na około 0,3 s przy każdej przerwie w pisaniu.
- **Szybszy start i otwieranie**: aplikacja startuje z jedną trzecią obiektów, które tworzyła wcześniej (okna i menu powstają przy pierwszym otwarciu), strona z tysiącami bloków otwiera się o 40 % mniejszym kosztem, a jej odnośniki zwrotne powstają, gdy do nich przewiniesz, duży notatnik wczytuje indeks z jedną trzecią pracy, a przełącznik stron od razu pokazuje ostatnie strony.
- **Bezpieczniejszy zapis**: tuż przed zastąpieniem notatki zapis sprawdza jeszcze raz, czy inny program jej w międzyczasie nie zmienił (także na pendrive'ach i dyskach sieciowych z mało dokładnym czasem plików), a pozostałości przerwanego zapisu są sprzątane.
- **Qt 6.12** — Brulion jest budowany z Qt 6.12 na wszystkich platformach (wersja w przeglądarce z Emscripten 5.0.5); na Linuksie Clangiem, jak na Androidzie i w przeglądarce: aplikacja jest o 3 % mniejsza, `brulion-cli` o 20 %, a AppImage o 5–8 %.
- **Wolny albo nagrzany telefon** pisze dalej: odpowiedź modelu na urządzeniu kończy się dopiero po pięciu minutach bez żadnego postępu, a nie pięć minut po pytaniu.

## 0.23.0 — 16 listopada 2026

**Nowe**
- **Czat z AI** — rozmawiaj z Asystentem AI jak w komunikatorze: Twoje wiadomości po prawej, jego odpowiedzi po lewej, i pytasz dalej — „A w przyszłym tygodniu?”, „Przesuń czynsz na piątek”. Gdy pracuje, mówi, co robi („Czytam „Zakupy”…”), a **Zatrzymaj** je przerywa; o zmianę, którą chce wprowadzić, pyta w rozmowie (**Zgoda**, **Zgoda na wszystkie zmiany tego pytania**, **Nie**); nieudana odpowiedź ma **Spróbuj ponownie**. W szerokim oknie Twoje rozmowy są obok tej, którą czytasz. Każda rozmowa to strona w folderze **AI/**, nazwana od Twojego pierwszego pytania — przeczytasz ją na telefonie, wyszukasz, podlinkujesz; jej zadania nie trafiają do Twoich list, a przypomnienie w odpowiedzi nigdy nie zadzwoni. Zobacz [[AI]].

**Zmiany**
- **Przycisk ✨** otwiera czat: **Nowa rozmowa** (strona na ekranie idzie razem z pytaniem), **Nowa rozmowa obok strony** (w panelu bocznym), **Rozmowy** i **Streść tę stronę** (nowa rozmowa). Odpowiedzi nie trafiają już do dzisiejszej notatki: dziennik z tego dnia dostaje link do rozmowy. W palecie: **Czat z AI** i **AI: nowa rozmowa**.
- **Model na urządzeniu** trzyma swoje wątki na szybkich rdzeniach telefonu, a polecenia asystenta czyta tylko raz: to, co z nich przeczytał, zostaje na urządzeniu na kolejne pytania, także gdy model zostanie wczytany od nowa.
- **Rozszerzenia**: `b.status("…")` mówi, co robi polecenie czekające na odpowiedź (czat pokazuje to pod kropkami AI); `palette = false` trzyma polecenie poza paletą. Zobacz [[API rozszerzeń]].

## 0.22.0 — 15 listopada 2026

**Nowe**
- **Model na tym urządzeniu** — wybierz **Na tym urządzeniu** w **Ustawieniach → Rozszerzenia → AI**, naciśnij **Pobierz**, a Asystent AI odpowiada bez klucza, bez konta i bez internetu: nic, o co pytasz, nie opuszcza urządzenia — także na telefonie. Dwa modele firmy Liquid AI: **LFM3-VL 2B** (1,2 GB) widzi obrazki, **LFM3 1.7B** (1,0 GB) czyta tylko tekst i lepiej przeszukuje notatnik. Jest mały i wolniejszy niż model w chmurze: streszczenie, pytanie o notatkę albo tekst ze sfotografowanego paragonu wychodzą dobrze, długie zadanie w wielu krokach może zejść na manowce; szybki telefon odpowiada w mniej więcej pół minuty. Wczytany zajmuje około 2,5 GB pamięci i zwalnia ją dziesięć minut po ostatniej odpowiedzi. W aplikacji na Androida i w paczce Nix na Linuksa; AppImage, wersja na Windows i przeglądarka jeszcze go nie mają. Zobacz [[AI]].
- **AI ogląda obrazki** — zapytaj o zdjęcie, skan albo zrzut ekranu z notatek („Ile zapłaciłem za mleko? Paragon jest w Zakupach.”), a asystent je obejrzy, gdy model widzi: Claude albo LFM3-VL na urządzeniu. Rozszerzenia podają modelowi obrazki przez `b.ai({ prompt = "…", images = { "paragon.jpg" } })`. Zobacz [[API rozszerzeń]].

**Zmiany**
- **Ekran telefonu nie gaśnie**, dopóki model na urządzeniu odpowiada albo się pobiera: poza ekranem Android spowalnia aplikację, a potem ją zatrzymuje.
- **Rejestr zdarzeń** podaje dla modelu na urządzeniu czas wczytania, czytania i pisania każdej odpowiedzi oraz przebieg pobierania (**Ustawienia → Aplikacja → Rejestr zdarzeń**).
- **Kopia zapasowa Androida** pomija pobrany model: na nowym telefonie pobiera się go od nowa.

## 0.21.1 — 15 listopada 2026

**Nowe**
- **Liczby wpisywane w Siłowni** — liczba między **−** a **+** w „Dziś” Siłowni (i w każdym polu z krokiem w widoku rozszerzenia) jest polem: stuknij, wpisz `82,5` i naciśnij Enter. **−** i **+** z liczby między dwoma krokami przechodzą do najbliższego kroku.
- **Synchronizacja jednym kliknięciem** — ikona synchronizacji na dole paska ikon po lewej synchronizuje od razu (Nextcloud albo GitHub). Kliknięcie prawym przyciskiem albo dłuższe przytrzymanie otwiera centrum synchronizacji, tak samo kliknięcie w trakcie synchronizacji.

**Zmiany**
- **Pisanie na bardzo długich stronach** — litera wpisana w blok zmienia tylko ten blok: strona nie sprawdza już po każdym naciśnięciu klawisza swojej numeracji, pustych wierszy i końca. Na stronie z 5000 bloków własna praca strony przy jednym klawiszu to około jednej dziesiątej tego, co wcześniej; odhaczenie zadania, wcięcie, cofnięcie i ponowienie kosztują około połowy.
- **Synchronizacja, która nie ma nic do zrobienia** — notatki o rozmiarze i czasie z ostatniej synchronizacji nie są już czytane i porównywane: notatnik z 10 000 plików jest sprawdzany w około 0,3 zamiast 0,75 s (nie licząc odpowiedzi serwera), a synchronizacja po kilku zmianach trwa mniej więcej o połowę krócej.
- **Najpierw Strony** — panel stron w pasku bocznym zaczyna się od **Stron**, potem są **Ulubione** i **Ostatnie**. Kolejność wybrana w **Ustawienia → Wygląd → Układ** zostaje.
- **Odporniejszy program** — każde wydanie jest budowane z zabezpieczeniami, z którymi budowane są biblioteki Qt: błąd przy czytaniu uszkodzonej notatki zatrzymuje program, zamiast pozwolić mu działać dalej. Kosztuje to 0–4 % w częściach, które czytają i przeliczają notatki.
- **Potwierdzenie Asystenta AI** mówi, kiedy pokazuje tylko początek zmiany i ile ma ona znaków, a jego tekst się przewija, zamiast kończyć się po 18 wierszach. **Ustawienia → Rozszerzenia → AI** mówią, kiedy adres nie jest szyfrowany (`http://` do innego komputera). Zobacz [[AI]].
- **Rozszerzenia** — widok, którego funkcja nic nie zwraca albo zwraca tekst lub tabelę niebędącą elementem, jest błędem z nazwą rozszerzenia i widoku (wcześniej był pustym widokiem); `nil` wśród dzieci `b.ui.column` albo `b.ui.row` jest pomijany; `b.pages` i `b.blocks` przyjmują jako filtr tylko tabelę i odrzucają datę, która nie jest dniem. Widok z listą stron jednego tagu jest w dużym notatniku setki razy szybszy. Zobacz [[API rozszerzeń]].

**Poprawki**
- **Ukryte foldery pod każdą nazwą** — foldery, których Brulion nigdy nie synchronizuje, nie kopiuje i nie indeksuje (`.git`, `.obsidian`, `.brulion`, `.trash`), są zostawiane w spokoju także pod innymi nazwami, którymi system je otwiera: `.GIT`, `.git.`, `GIT~1` i nazwami z niewidocznymi znakami. Serwer, repozytorium albo kopia zapasowa, które wskazały tam plik, mogły dosięgnąć ustawień innego programu.
- **Tytuły i zadania to tekst** — tytuł strony, zadanie albo nazwa pliku z `<…>` są zawsze pokazywane tak, jak je napisano; niektóre miejsca interfejsu mogły wziąć je za formatowanie.
- **Serwery** — odpowiedź serwera Nextcloud albo WebDAV jest przyjmowana tylko do rozmiaru, o który proszono (serwer, który wysyła bez końca, nie zapełnia już pamięci), lista folderów bez końca zostaje przerwana, a przekierowanie nigdy nie wysyła Twojego loginu pod inny adres albo port.
- **Bardzo długie ciągi akcentów** — nazwa albo link z tysiącami znaków łączących nie zatrzymuje już aplikacji na minuty.
- **Rozszerzenia i zaufanie** — zatwierdzone rozszerzenie zostaje zatwierdzone, gdy edytujesz je tutaj; gdy synchronizacja zmieniła jego kod tuż przed zapisaniem Twojej edycji, scalony kod czeka teraz na **Uruchom**, zamiast działać nieprzeczytany. Kod wśród właściwości strony (frontmatter) nigdy nie działa. `b.replaceBlock` zmienia tylko wiersze notatek: rozszerzenie z prawem zapisu mogło przepisać inne pliki tekstowe w folderze notatnika. Reakcja „change” słyszy Twoje edycje, a nie to, co rozszerzenie samo zapisało.
- **Kopia zapasowa Androida** — kopia systemowa i przeniesienie na nowy telefon nie zabierają już haseł i tokenów (Nextcloud, GitHub, AI): na nowym telefonie Brulion poprosi o nie ponownie.
- **Inni użytkownicy tego komputera** nie mogą już czytać historii i indeksu wyszukiwania Twoich notatników (Linux).
- **Tryb skupienia** — **Esc** znowu z niego wychodzi po zamknięciu menu AI albo pytania asystenta.
- **Wiersz poleceń** — `brulion-cli` pokazuje terminalowi znaki sterujące, które może nieść notatka (sekwencje ucieczki), jako symbole; potok albo plik dostaje każdy bajt.
- **Brulion na własnym serwerze (NixOS)** — aplikacji nie da się już pokazać w ramce na cudzej stronie (`services.brulion-web.frameAncestors`).

## 0.21.0 — 14 listopada 2026

**Nowe**
- **AI pisze rozszerzenia** — poproś [[AI|Asystenta AI]] o nowe polecenie, widok albo reakcję („polecenie, które policzy słowa dzisiejszej notatki”): przeczyta, jak się pisze rozszerzenia, wypróbuje kod na Twoich notatkach, niczego nie zmieniając, i za Twoją zgodą zapisze stronę w **Rozszerzenia/**. Potem kod czeka na Ciebie jak kod z innego urządzenia: przeczytaj stronę i naciśnij **Uruchom**, gdy zgadzasz się z tym, co robi; każda późniejsza zmiana AI znowu czeka. Zobacz [[Rozszerzenia]].
- **Rozszerzenia od agentów** — `brulion-cli extension docs`, `list`, `show`, `check`, `run`, `eval` i `write` (także jako narzędzia MCP) pozwalają agentowi, np. Claude Code, przeczytać API, sprawdzić stronę, wypróbować polecenie, widok albo reakcję (to, co by zapisały, wraca jako różnica) i zapisać stronę. Zobacz [[Wiersz poleceń i agenci AI]].
- **`b.checkExtension(nazwa, tekst)`** próbuje tekst strony jako rozszerzenie, nie zapisując go. Zobacz [[API rozszerzeń]].

**Poprawki**
- **Paczki Nix** — `nix build .#brulion-cli` i sprawdzenia flake'a nie zatrzymują się już na brakującym pliku.

## 0.20.0 — 13 listopada 2026

**Nowe**
- **Notatka jako kod QR** — **Kod QR…** w menu strony (**⋯**, na telefonie **⋮**), w **Więcej** albo **Udostępnij jako kod QR…** w palecie pokazuje notatkę jako kod QR: skieruj na niego aparat innego telefonu, a pojawi się na nim tekst notatki — bez internetu, bez konta i bez żadnej aplikacji po drugiej stronie. **Kod QR…** w menu bloku (albo w **Więcej** zaznaczenia) przekazuje tylko te bloki. **Markdown** daje notatkę tak, jak jest zapisana, **Zwykły tekst** — to, co daje „Kopiuj jako tekst”; **Dołącz tytuł** stawia na początku tytuł strony. Dłuższa notatka dzieli się na kilka kodów podobnej wielkości (**Kod 1 z 3**, ‹ › albo klawisze strzałek), najwyżej dwadzieścia. Zobacz [[Import i eksport]].
- **Opisane skrypty** — dwie nowe strony: [[API rozszerzeń]] (wszystko, co może wywołać kod rozszerzenia, limity i komunikaty o błędach) i [[Przepisy na rozszerzenia]] (dziesięć kawałków do skopiowania: polecenia, widoki z akcjami, reakcje na zapis i zmiany, recenzja napisana przez model). [[Rozszerzenia]] mówią teraz, jak działa kod, a [[AI]] pokazuje model z narzędziami.

**Poprawki**
- **Ścieżka na telefonie** — ścieżka strony na górnym pasku nie wchodzi już pod przyciski (np. **✨**) na wąskich ekranach: gdy jest ciasno, pierwsze części chowają się w **…**, a w końcu zostaje sam tytuł strony.

## 0.19.1 — 13 listopada 2026

**Zmiany**
- **Notatki w Interze** — tekst notatek jest teraz domyślnie pisany **Interem**, czcionką interfejsu, także w pogrubionej kursywie; **Literata** zostaje w **Ustawienia → Edytor → Czcionka → Szeryfowa**, a wybrana wcześniej czcionka zostaje. Zobacz [[Pierwsze kroki]].

## 0.19.0 — 12 listopada 2026

**Nowe**
- **AI, które zna cały notatnik** — **Zapytaj AI…** (przycisk **✨** na górnym pasku albo **AI: zapytaj albo poproś…** w palecie) nie widzi już tylko strony na ekranie: samo przeszukuje i czyta wszystkie notatki — strony, dziennik, zadania z terminami, tagi, przypomnienia — więc możesz zapytać „Co mam do zrobienia w tym tygodniu?” albo „Co pisałem o wyjeździe?”. Poproszone, także je zmienia: dopisze do strony albo dnia, utworzy albo przepisze stronę, zmieni wiersz czy odhaczy zadanie. **Każda zmiana czeka na Twoją zgodę**: okno pokazuje, co AI chce zapisać — **Zgoda**, **Zgoda na wszystkie zmiany tego pytania** albo **Nie**. Odpowiedź trafia do dzisiejszej notatki, a `✏️ Zmienione: [[…]]` wymienia strony, które AI zmieniło. Na własnym serwerze wybierz model, który obsługuje narzędzia. Zobacz [[AI]].
- **Ignorowanie zadań strony** — **Ignoruj zadania z tej strony** w menu strony (**⋯**, na telefonie **⋮**) wyłącza jej pola wyboru — listę do skopiowania, listę do spakowania, notatki z książki — z **Zadań**, kalendarza, zapytań o zadania i widżetów: strona dostaje `zadania: ignoruj` (`tasks: ignore` przy angielskim interfejsie). Na samej stronie działają jak dotąd, a ich przypomnienia dalej dzwonią; **Pokazuj zadania z tej strony w Zadaniach** je przywraca, a zapytanie, które nazywa stronę (`page:`), dalej je pokazuje. Zobacz [[Zadania]].
- **Własny agent** — rozszerzenia dostają `b.search` (wyszukiwanie w całym notatniku), `b.query` (język zapytań: zadania, terminy, tagi, przypomnienia) i `b.ai` z narzędziami, które model wywołuje, a rozszerzenie wykonuje. Zobacz [[Rozszerzenia]].

**Zmiany**
- **Pytania rozszerzeń** — wiersze pytania po pierwszym widać pod jego tytułem (co zmiana zapisze); na telefonie, gdy takie pytanie jest otwarte, powiadomienia przesuwają się na górę, a „Pytam AI…” pokazuje się raz na pytanie.

## 0.18.1 — 12 listopada 2026

**Nowe**
- **Stuknij datę, żeby ją zmienić** — stuknięcie albo kliknięcie znacznika daty (📅, ⏳, 🛫, ✅, ➕, ❌) otwiera na nim okno daty z kalendarzem i godziną — w notatkach, wynikach zapytań, wstawionych blokach, tabelach i w widoku **Zadania** (tam reszta wiersza zadania nadal otwiera jego notatkę). Menu spod prawego przycisku albo przytrzymania zostaje. Zobacz [[Zadania]].
- **Osobne przypomnienie przy dacie** — **+** w oknie daty, obok **Przypomnienia** i **Alarmu**, dodaje przypomnienie albo alarm zaraz za datą, która zostaje: okno mówi, że data zostaje, **Dodaj** je zapisuje, a `Ctrl+Z` cofa. Zadanie ma jeden termin, więc drugiego okno nie dodaje. Zadanie z datą ma na końcu wiersza przycisk z kalendarzem jako **+** do tego samego. Zobacz [[Przypomnienia i alarmy]].
- **AI pod ręką** — gdy **Ustawienia → Rozszerzenia → AI → Asystent AI** jest włączony, górny pasek ma przycisk **✨**, także na telefonie: **Zapytaj o tę stronę…**, **Streść tę stronę** i **Ustawienia AI…**. W dzienniku pyta o dzisiejszą notatkę; przycisk kręci się, gdy model odpowiada. Zobacz [[AI]].

**Zmiany**
- **Ustawienia w zakładkach na telefonie** — w wąskim oknie sekcje ustawień są zakładkami u góry, jedna sekcja naraz, zamiast jednej długiej listy do przewijania.
- **Pole nad klawiaturą** — pole ustawień blisko końca krótkiej sekcji znów przewija się nad klawiaturę ekranową.

## 0.18.0 — 12 listopada 2026

**Nowe**
- **Rozszerzenia w notatniku** — jak w Emacsie i TiddlyWiki Twój notatnik może nieść własny kod. Strona z tagiem `rozszerzenie` (albo `extension`) jest rozszerzeniem: kod w jej blokach `luau` dodaje polecenia do palety, własne widoki i reakcje na zapis i zmiany, a wszystko wokół kodu to dokumentacja. Zapisz stronę, a jej kod od razu zadziała od nowa; błąd wskazuje wiersz strony (w rogu strony jest przycisk do niego), a wersja sprzed błędu działa dalej. Kod, który przyszedł z innego urządzenia, synchronizacji albo importu, działa na urządzeniu dopiero po zatwierdzeniu (**Uruchom** w rogu strony albo w **Ustawieniach → Rozszerzenia**); to, co piszesz w Brulionie na tym urządzeniu, zostaje zatwierdzone. **Nowe rozszerzenie** (Ustawienia → Rozszerzenia albo paleta) zapisuje stronę z przykładem. **Ustawienia → Rozszerzenia → Kod Siłowni → Edytuj kod** zamienia źródło Siłowni w stronę Twojego notatnika, która działa zamiast wbudowanej; **Przywróć** wraca do wbudowanej. Zobacz [[Rozszerzenia]].
- **Konsola Luau** — **Konsola Luau** w palecie wykonuje kod Luau z API notatnika: `b.today()`, `#b.pages({})`, `b.blocks({ tag = "projekt" })`. Wartości pojawiają się poniżej, zmienne zostają na następny wiersz, ↑ i ↓ przywołują to, co już wpisałeś, a wszystko, co wypisują rozszerzenia, też tam trafia. **Uruchom blok Luau** wykonuje blok `luau` pod kursorem i pokazuje wynik.
- **AI, także na telefonie** — **Ustawienia → Rozszerzenia → AI**: Claude (klucz API z platform.claude.com), dowolne API zgodne z OpenAI (OpenAI, OpenRouter) albo własny serwer (Ollama, LM Studio, bez klucza), model i **Sprawdź**. Klucz zostaje tylko na tym urządzeniu. **Asystent AI** (włączany tamże) dodaje do palety **AI: zapytaj o tę stronę** i **AI: streść tę stronę**: odpowiedź trafia do dzisiejszej notatki pod Twoje pytanie. Rozszerzenia z uprawnieniem `ai` mogą pytać model przez `b.ai`. Subskrypcji Claude ani ChatGPT nie użyją inne aplikacje; klucz API jest rozliczany za użycie. Zobacz [[AI]].

**Zmiany**
- **Szybsze otwieranie stron** — licznik słów liczy stronę raz, zaraz po jej pokazaniu, zamiast dwa razy przed: strona z 5000 bloków otwiera się mniej więcej o jedną trzecią szybciej.
- **Siłownia** — ćwiczenia z treningu (punkty `- [ ]` pod punktem dnia z `#trening`) nie trafiają już do Zadań; sam punkt z tagiem nadal tak, a zapytanie z `tag:trening` pokaże wszystkie.

## 0.17.0 — 11 listopada 2026

**Nowe**
- **Siłownia** — dziennik treningowy w Twoim dzienniku, pierwsze rozszerzenie Brulionu (napisane w Luau, małym języku skryptowym działającym w piaskownicy). Włącz ją w **Ustawieniach → Rozszerzenia → Siłownia**. Serie zapisujesz jak zwykłe notatki (`[[Przysiad]] 100 kg 5×5`, `MC+10 kg 3×8`, `5 km 27:30`), strona z tagiem `plan-treningowy` to plan, a **Zacznij trening** wpisuje go do dzisiejszej notatki z ciężarami z ostatniej sesji — większymi, gdy wszystkie serie wyszły. Widok **Siłownia** ma dzisiejszy trening (odhaczanie ćwiczeń, − / + dla ciężaru i powtórzeń ostatniej serii, dodawanie i usuwanie serii, timer przerwy z powiadomieniem) i postęp każdego ćwiczenia (rekord, wykres i sesje). Wszystko zostaje zwykłym Markdownem. Zobacz [[Siłownia]].
- **Termin, przypomnienie czy alarm** — okno daty ma nad kalendarzem wybór: sama data, **Przypomnienie** albo **Alarm**. To okno przycisku z kalendarzem przy zadaniu, **Wybierz datę…**, poleceń **Termin** i **Zaplanowane**, **Zmień datę…** na chipie daty oraz dat w wynikach zapytań, tabelach, Zadaniach i kalendarzu. Wybór Przypomnienia albo Alarmu pyta o godzinę (domyślną godzinę przypomnień z ustawień) i zapisuje `⏰ 2026-11-12 09:00` albo `⏰! 2026-11-12 09:00` zamiast daty 📅 ⏳ 🛫, w jej miejscu i z jej regułą 🔁; jedno Ctrl+Z to cofa. Zobacz [[Przypomnienia i alarmy]].

## 0.16.4 — 11 listopada 2026

**Nowe**
- **Data zadania jednym stuknięciem** — zadanie bez daty ma mały przycisk z kalendarzem na końcu pierwszego wiersza: na komputerze, gdy wskażesz zadanie myszą albo je edytujesz, na telefonie podczas edycji. To samo robi chip **Dodaj datę** w wierszu Zadań. Menu ma **Dziś**, **Jutro** i **Następny tydzień** (pierwszy dzień przyszłego tygodnia), każde ze swoją datą, oraz **Wybierz datę…** z kalendarzem. Dzień trafia na koniec pierwszego wiersza zadania jako termin (`📅 2026-11-12`), a jedno Ctrl+Z (albo **Cofnij** w Zadaniach) go cofa. Zadania zrobione i anulowane, zadania, które mają już datę (`📅`, `⏳`, logseqowe `SCHEDULED:`/`DEADLINE:`), i strony tylko do odczytu nie mają przycisku. Zobacz [[Zadania]].

**Zmiany**
- **Szukanie gotowe do pisania** — przy każdym pokazaniu Szukaj (z dolnej nawigacji, skrótem albo po powrocie z innego widoku) pole ma kursor, a poprzednie zapytanie jest zaznaczone, więc pisanie je zastępuje. Na telefonie od razu wysuwa się klawiatura.

## 0.16.3 — 10 listopada 2026

**Zmiany**
- **Widoki gotowe od początku** — chwilę po otwarciu notatnika, gdy jego indeks jest gotowy, Zadania, Kalendarz, Dziennik, Wszystkie strony i Szukaj są budowane w tle, jeden po drugim, więc nawet pierwsze przejście do nich jest natychmiastowe (na telefonie trwało 0,5–1 s). Widok, który jeszcze się buduje, zostaje dokończony od razu, gdy go otworzysz, a widok zbudowany w ten sposób bierze klawiaturę dopiero wtedy, gdy jest pokazany. Robi to tylko główny panel okna; drugi panel podziału widoku i osobne okno strony niczego nie budują zawczasu.
- **Przypomnienia w edytowanym bloku** — przypomnienie `⏰ …` albo alarm `⏰! …` w edytowanym bloku zostaje chipem w swoich kolorach zamiast zamieniać się w zwykły tekst. Kliknięcie albo stuknięcie otwiera okno daty i godziny, a kursor zostaje na miejscu; zmianę cofa jedno Ctrl+Z. Chip pokazuje datę tak, jak jest zapisana w notatce; w trybie źródła Markdown i w komórkach tabel nadal jest tekstem. Zobacz [[Przypomnienia i alarmy]].

## 0.16.2 — 10 listopada 2026

**Zmiany**
- **Dowiązania do plików i folderów** — notatka albo załącznik, który jest dowiązaniem symbolicznym, nie jest już pokazywany, czytany ani zmieniany: zsynchronizowane albo skopiowane dowiązanie mogło włączyć do notatnika dowolny Twój plik. Dowiązanie do folderu w notatniku działa jak dotąd; dowiązanie do folderu spoza notatnika jest uwzględniane tylko przy włączonym *Ustawienia → Notatnik → Uwzględniaj dowiązania do folderów spoza notatnika*. To ustawienie jest zapisane tylko na tym urządzeniu, nigdy w synchronizowanej konfiguracji, i dotyczy też `brulion-cli`, serwera MCP i synchronizacji w tle na Androidzie. Urządzenie, które w chwili aktualizacji już korzystało z takiego dowiązania, ma je włączone, więc nic, co pokazywało, nie znika, a synchronizacja niczego nie usuwa z serwera.
- **Limity przeciw złośliwym notatkom** — tabele, obliczenia, zegar w `:LOGBOOK:` (włączony zegar liczy najwyżej 366 dni), zagnieżdżanie list (eksporty i schowek zachowują 100 poziomów, głębsze elementy idą na ostatnim), wyrażenia Dataview oraz wartości i wyniki tworzone przez zapytanie (kopiowanie też liczy się jako praca) mają granice daleko powyżej wszystkiego, co realne: notatka zrobiona, by zawiesić albo wyłączyć aplikację, kończy się zamiast tego komunikatem. Notatki ponad 1 GB nie są czytane, a wiersz żądania MCP ponad 16 MiB jest odrzucany.
- **Dataview** — liczone są tylko wiersze, które zapytanie pokazuje (do 74% mniej pracy), a odczyt pól `klucz:: wartość` nie zwalnia już przy długich notatkach. Błąd w niepokazywanym wierszu nie psuje już zapytania.

**Poprawki**
- Nextcloud: gdy nie udało się zapisać ani usunąć hasła aplikacji w pęku kluczy systemu, nic o tym nie mówiło; teraz mówi komunikat.
- Windows: obrazek z adresem innego komputera (`file://serwer/…`, `\\serwer\udział`) wczytuje się tylko wtedy, gdy leży w otwartym notatniku.
- Cały kod został przejrzany i uproszczony (inteligentne wskaźniki, C++20, wytyczne Qt) bez zmian w tym, co widzisz; jest trochę szybszy.

## 0.16.1 — 9 listopada 2026

**Uwaga**
- Wersja 0.16.0 nie została opublikowana: jej testy nie przeszły na serwerach budujących. Autotest aplikacji klikał link na stronie, która jeszcze wracała do miejsca, w którym była przewinięta, a test edytora rysunków wykrył błąd poprawiony niżej. Wszystkie nowości 0.16.0, opisane niżej, są dostępne od tej wersji.

**Zmiany**
- **Widoki zostają gotowe** — Dziennik, Strony, Szukaj, Zadania i Kalendarz zostają w swojej karcie po pierwszym pokazaniu: powrót do nich jest natychmiastowy (budowanie od nowa trwało na telefonie 0,5–1 s) i wracają przewinięte tam, gdzie były. Widok opuszczony w ten sposób najpierw kończy edycję. Inne widoki nadal powstają od nowa przy otwarciu.

**Poprawki**
- Na zajętym urządzeniu przyciski świeżo otwartego widoku mogły tracić podpowiedzi i przestać zmieniać kolor: na pasku narzędzi rysunku pióro zostawało podświetlone po wybraniu innego narzędzia. Sprzątanie nieużywanej pamięci w Qt, robione od Qt 6.8 małymi krokami, mogło uznać je za nieużywane, gdy widok dopiero powstawał; Brulion każe mu teraz pracować za jednym razem, jak dawniej.

## 0.16.0 — 8 listopada 2026

**Nowe**
- **Notatniki na GitHubie** — repozytorium GitHub albo jeden folder gałęzi to notatnik na każdej platformie, także w przeglądarce, bez gita: **Otwórz z GitHuba…** na ekranie startowym przyjmuje adres repozytorium albo folderu na github.com, a *Centrum synchronizacji → GitHub → Trzymaj ten notatnik na GitHubie* łączy notatnik, który już masz. Nowe wersje przychodzą przy otwarciu notatnika, co 15 minut, gdy Brulion jest na wierzchu, i po **Pobierz najnowszą wersję**; notatka zmieniona po obu stronach jest scalana wiersz po wierszu, a gdy się nie da, wersja z GitHuba zostaje obok Twojej w **Konfliktach**. Twoje zmiany wracają tylko na Twoją prośbę: jako commit albo jako pull request z własnej gałęzi (w Twoim forku, gdy repozytorium nie jest Twoje). Publiczne repozytoria nie wymagają konta; do wysyłania zmian wklej osobisty token dostępu — zostaje na tym urządzeniu i trafia tylko do GitHuba. Zobacz [[Synchronizacja#GitHub|GitHub]].
- **Zapytania Dataview** — blok kodu z językiem `dataview`, ze skarbca wspólnego z Obsidianem, pokazuje wyniki zamiast kodu: LIST, TABLE z kolumnami i TASK, z FROM (tagi, foldery, linki), WHERE, SORT, GROUP BY, FLATTEN i LIMIT, polami strony, polami `klucz:: wartość` i funkcjami Dataview. Tylko do odczytu, z wyjątkiem odhaczania zadań. Nic nie jest uruchamiane jako skrypt: `dataviewjs`, `CALENDAR` i funkcje z wyrażeniami regularnymi mówią, że nie są obsługiwane. Zobacz [[Zapytania#Zapytania Dataview z Obsidiana|Zapytania Dataview]].
- **Otwórz w przeglądarce** — strona pobierania sama uruchamia wersję w przeglądarce z najnowszego wydania, bez pobierania (GitHub Pages trzymają ją obok strony); na Macu, iPhonie, iPadzie i Chromebooku to główny przycisk.
- **Dokumentacja w przeglądarce** — **Dokumentacja Brulionu** (przełącznik notatników, Ctrl+Shift+B) jest też w wersji w przeglądarce, offline, jak na komputerze i Androidzie.

**Zmiany**
- **Android: ekran alarmu** — czarny (piksele OLED wyłączone), z dużą godziną, datą, przypomnieniem i jego stroną, **Zrobione** i **Otwórz notatkę** jako chipy, a na dole suwak: przeciągnij dzwonek w lewo, by odłożyć, w prawo na OK. Samo stuknięcie niczego nie odpowiada (dzwonek się trzęsie), więc muśnięcie w kieszeni go nie wyciszy; puszczony za wcześnie wraca na miejsce. Z TalkBackiem są zamiast tego dwa zwykłe przyciski.
- **Import z Logseqa** zachowuje szufladki `:LOGBOOK:` zadań, więc ich zmierzony czas i historia statusów przechodzą razem z nimi; eksport do Obsidiana je pomija (Obsidian pokazałby je jako tekst). Zobacz [[Zadania#Licznik czasu|Licznik czasu]].

**Poprawki**
- Dzień dziennika, którego notatkę usunięto (do kosza, innym programem, przez synchronizację), nie pokazuje już jej tekstu; niezapisane jeszcze zmiany nadal zostają i są zapisywane ponownie.

## 0.15.0 — 8 listopada 2026

**Uwaga**
- Wersja 0.14.2 nie została opublikowana: na Windows jej testy wykazały, że strona pokazana znów w swojej karcie wraca teraz chwilę później tam, gdzie była przewinięta — to jedna z poprawek 0.14.2 — i to przesuwało link, który self-test miał kliknąć. Test czeka teraz, aż link będzie widoczny; w aplikacji nic się nie zmienia. Wszystkie nowości 0.14.2, opisane niżej, są dostępne od tej wersji.

**Nowe**
- **Menu z klawiatury** — strzałki przechodzą po każdym menu (menu kontekstowe, menu wiersza paska bocznego z klawisza Menu, **Więcej** na górnym pasku…), a Enter wybiera pozycję; zamknięcie menu oddaje fokus tam, gdzie był, a edytowany tekst zachowuje zaznaczenie.
- **Wszystkie polecenia w menu „/”** — samo **/** (i przycisk poleceń na pasku narzędzi telefonu) pokazuje wszystkie polecenia i się przewija; zaczyna od najczęstszych — Zadanie: do zrobienia, Nagłówek 1, Nagłówek 2, Tabela, Przypomnienie…, Termin…, Plik…, Obraz… — potem bloki tekstu, daty, wstawki, dane, a pozostałe statusy zadań na końcu.
- **Wybór dnia w agendzie** — nagłówek dnia w agendzie kalendarza wybiera dzień (stuknięcie albo kliknięcie; na komputerze też strzałki w górę i w dół i Enter): jego numer dostaje ciemne kółko, panel boczny go pokazuje, a na telefonie otwiera się arkusz dnia, by dodać zadanie albo przypomnienie. Lista zostaje na miejscu.
- **Android: Wstecz najpierw oddala** — w przybliżonym bloku systemowe Wstecz oddala o jeden poziom, zanim opuści stronę; w dzienniku wraca do całego dnia.
- **Strona pobierania** — strona Brulionu na GitHub Pages (ta z repozytorium F-Droid) otwiera się bezpośrednimi linkami do plików najnowszego wydania, z ich rozmiarami, i dużym przyciskiem dla Twojego systemu: Android, Windows, Linux albo wersja w przeglądarce.

**Zmiany**
- **Tryb do czytania to oko** — przycisk na górnym pasku, menu strony i paleta pokazują oko: otwarta książka znów należy do dziennika (na telefonie oba stały jeden nad drugim), **Dokumentacja Brulionu** ma znak zapytania, a „Otwórz w głównym widoku” w panelu bocznym strzałkę linku zewnętrznego. Zobacz [[Dokument i konspekt#Tryb do czytania|Tryb do czytania]].
- **Miesiąc na komputerze znów pokazuje wpisy** — siatka miesiąca pokazuje wpisy z tytułami, gdy używasz myszy, a komórka ma co najmniej 72 px, zamiast ikon z telefonu; w wąskiej komórce wpis pokazuje tytuł bez godziny, która jest w jego podpowiedzi i w panelu dnia. Ekrany dotykowe zachowują ikony.
- **Kosz** — wiersz pokazuje **Przywróć** i menu **⋯** (także prawy przycisk albo przytrzymanie) z **Usuń na zawsze…**; **Opróżnij kosz** to zwykły przycisk z czerwonym tekstem, a jego potwierdzenie zostaje czerwone.
- **Potwierdzenia pokazują nazwę w ramce** — usuwanie strony i podobne pokazują jej nazwę tak, jak ją zapisano, z ikoną, w ramce nad komunikatem.
- **Pytanie przed tym, czego nie da się cofnąć** — **Wyczyść historię…** w historii synchronizacji najpierw pyta; *Ustawienia → Wygląd* kończy **Przywróć domyślny wygląd…**, które pyta i mówi, co przywraca (kolor akcentu, tła, wielkość tekstu, czcionki, gęstość, odstęp wierszy), a co zostaje (motyw, układ, szerokość tekstu). Pozycja, która usuwa, jest ostatnia w swoim menu, oddzielona kreską; „Nie powtarzaj” i „Bez priorytetu” to zwykłe wybory, nie czerwone.
- **Okna mówią przy polu, co jest nie tak** — okno zmiany nazwy zaznacza zajętą nazwę przy polu; okno nowego folderu nie przyjmuje nazwy istniejącego folderu (przy dowolnej wielkości liter), nazwy ukrytej ani pliku na drodze i mówi dlaczego.
- **Nowe przypomnienie w kalendarzu zapisuje tylko wybraną godzinę** — godzina wpisana w oknie dodawania obowiązuje po Enterze, po wyjściu z pola albo po Dodaj, nigdy w trakcie pisania („25:00” nie zmienia się już w 02:00); dla dzisiaj szybkie godziny, które minęły, są wyłączone, a miniona godzina jest wskazana.
- **Przejdź do strony w PDF-ie** (Ctrl+G) bierze wpisane cyfry — pokazana strona jest zaznaczona, pierwsza cyfra ją zastępuje — a strony, której PDF nie ma, dotyczy komunikat przy polu.
- **Na telefonie** — filtry wyszukiwania zajmują dwa wiersze (zakres sam w pierwszym, Zamień…, folder i liczba wyników pod nim), więc widok nie wychodzi już poza ekran; długi komunikat wyszukiwania w PDF-ie (PDF bez tekstu) ma własny wiersz, a × zostaje na ekranie; kolory akcentu mieszczą się w jednym wierszu (albo w dwóch równych); Wstecz z konfliktu synchronizacji wraca do listy konfliktów.
- **Rysunki** — zwykły papier ma pustą kartkę zamiast kwadratu prostokąta, Duplikuj własną ikonę, a Zaznaczanie i Kształty mały trójkącik: drugie kliknięcie otwiera ich menu.
- **Minione dni w agendzie** są wyróżnione kolorami zamiast przygaszenia, więc ich tekst zostaje czytelny.

**Poprawki**
- Nazwy w oknach, podpowiedziach, chipach i pustych widokach są pokazywane tak, jak je zapisano: strona nazwana ze znacznikami HTML („<b>Ważne”) nie wychodzi już pogrubiona ani nie może udawać innej nazwy. Wartość z „<” nie czyta się już w menu jako „&lt;”.
- Etykiety i nazwy serii wykresów pokazują to, co tabela, bez `**`, `*` ani nawiasów linków.
- Wiersze Zadań i karty nawyków stoją w kolumnie swojego nagłówka, zamiast wisieć w lewo.
- Notatki dzienne w pasku bocznym i tytuły kart i okien dni zmieniają się razem z językiem; karta rejestru zdarzeń nazywa się „Rejestr zdarzeń”, a karty widoków mają swoje ikony; podpowiedzi klawiszy uwzględniają własne skróty, a strzałki są pokazywane jako ↑ ↓ ← →.

## 0.14.2 — 7 listopada 2026

**Zmiany**
- **Tryb do czytania na górnym pasku** — przycisk z **książką**, który włącza tryb do czytania, przeniósł się z przycisków nagłówka strony i menu **Więcej** na górny pasek, na stronach i w dzienniku przy każdej szerokości; jest podświetlony, gdy tryb do czytania jest włączony. Menu strony (**⋯**), paleta, **Ctrl+Shift+E** i *Ustawienia → Edytor* przełączają go jak wcześniej. Zobacz [[Dokument i konspekt#Tryb do czytania|Tryb do czytania]].

**Poprawki**
- Okno ikony strony znów pokazuje emoji — siatka do wyboru była pusta.
- Folder w ścieżce na górnym pasku (strona w folderze) znów otwiera ten folder we Wszystkich stronach, a nie listę wszystkich stron.
- Przełączenie dnia w dzienniku na tryb źródła (Ctrl+E) znów otwiera go jako stronę w trybie źródła.
- **Więcej opcji eksportu…** w oknie eksportu strony znów otwiera widok Import i eksport z wybraną stroną i formatem.
- Powrót do strony przewiniętej tylko w obrębie nagłówka (nad pierwszym blokiem) wraca w to samo miejsce.

## 0.14.1 — 7 listopada 2026

**Uwaga**
- Wersja 0.14.0 nie została opublikowana: jej testy wykazały, że nowy tor paska przewijania, który naciśnięciem przewija o ekran, liczył się w sprawdzaniu rozmiaru celów dotykowych jako osobny cel szeroki na 9 pikseli. Pasek przewijania nie jest takim celem — to samo robią kółko, klawisze i przeciąganie strony — więc sprawdzanie pomija teraz jego tor, tak jak sam pasek. W aplikacji nic się nie zmienia. Wszystkie nowości 0.14.0, opisane niżej, są dostępne od tej wersji.

## 0.14.0 — 7 listopada 2026

**Nowe**
- **Tryb do czytania** — strony i dziennik tylko do czytania: stuknięcie albo kliknięcie otwiera linki, obrazy, PDF-y i osadzone notatki, zwija i przybliża bloki, ale nigdy nie zaczyna edycji, więc na telefonie klawiatura nie wyskakuje w trakcie czytania i nic nie zmienia notatki przez przypadek. Włączasz go przyciskiem z **książką** obok gwiazdki w nagłówku strony, poleceniem „Tryb do czytania” w menu strony (**⋯**), w menu **Więcej** albo w palecie, skrótem **Ctrl+Shift+E** albo w *Ustawienia → Edytor*; Brulion pamięta go na tym urządzeniu. Zaznaczanie i kopiowanie, wyszukiwanie, filtr tabeli, historia wersji, eksport i druk działają dalej; to, co zmieniłoby notatkę, pokazuje powiadomienie z przyciskiem **Edytuj**, który wyłącza tryb do czytania. Zobacz [[Dokument i konspekt#Tryb do czytania|Tryb do czytania]].
- **Kółko myszy jak w przeglądarce** — na komputerze każdy ząbek kółka przewija o tyle samo (trzy wiersze), płynnie, niezależnie od tego, jak szybko kręcisz; wcześniej odległość zależała od szybkości, a szybkie ząbki przewijały mniej. Naciśnięcie toru paska przewijania obok suwaka przewija o ekran w stronę wskaźnika, płynnie, i powtarza to, dopóki trzymasz; Shift+naciśnięcie przeskakuje tam jak dawniej. Przewijanie touchpadem zostaje bez zmian.

**Zmiany**
- **Telefon: dolna nawigacja tylko z widokami** — domyślnie Dziennik, Strony (wszystkie strony i foldery), Szukaj, Zadania i Kalendarz. Szybka notatka to **+** na górnym pasku, pasek boczny otwiera przycisk menu (trzy kreski) albo przesunięcie od lewej krawędzi, a pole wyszukiwania na górnym pasku jest tylko wtedy, gdy dolny pasek nie ma Szukaj. Pasek ma kolor strony z cienką krawędzią u góry. Jego pięć widoków wybierzesz w *Ustawienia → Wygląd → Układ*; widoki wybrane wcześniej zostają, a dochodzi piąty. Zobacz [[Pierwsze kroki#Pasek boczny|Pasek boczny]].
- **Miesiąc w kalendarzu na telefonie: ikony zamiast kropek** — dzień pokazuje małą ikonę dla każdego rodzaju otwartego wpisu, od najpilniejszego: czerwony wykrzyknik — zaległe, bursztynowy dzwonek — przypomnienie lub alarm, niebieski kalendarz — termin, fioletowa klepsydra — zaplanowane. Zrobione wpisy nie mają ikony, a krótka szara kreska pod numerem dnia oznacza wpis w dzienniku. Zobacz [[Dziennik, kalendarz i szablony#Kalendarz|Kalendarz]].
- **Płynniejsze przewijanie długich stron** — strona do 1000 bloków (300 na telefonie i w przeglądarce) tworzy wszystkie bloki przy otwarciu — widoczne od razu, resztę w tle — więc przewijanie nie buduje już i nie usuwa bloków po drodze. Zajmuje to trochę więcej pamięci, około 0,1–0,2 MB na blok.
- **Mniejsza aplikacja** — aplikacja na Androida ma 93 MB zamiast 106 MB, wersja w przeglądarce 55 MB zamiast 61 MB (17 MB do pobrania zamiast 18,5 MB), a program na Linuksa 68 MB zamiast 78 MB.
- **Graf: lepiej widoczne linki** — linie między notatkami w grafie i w lokalnym grafie są mocniejsze i nigdy cieńsze niż piksel, więc w dużym grafie nie giną już w tle.
- Zakładka panelu bocznego przy prawej krawędzi telefonu pokazuje tylko strzałkę, bez liczby odnośników; odnośniki są wymienione w panelu.

## 0.13.1 — 7 listopada 2026

**Uwaga**
- Wersja 0.13.0 nie została opublikowana: jej testy wykazały, że tekst zapisany w PDF-ie nowymi wbudowanymi czcionkami tracił niektóre znaki — myślnik między słowami, „fi” — przy kopiowaniu i wyszukiwaniu. Naprawione w tej wersji (poniżej). Wszystkie nowości 0.13.0, opisane niżej, są dostępne od tej wersji.

**Poprawki**
- Wbudowane czcionki nie łączą już liter w ligatury ani nie podmieniają myślnika na kontekstowy: tekst w PDF-ach zrobionych tymi czcionkami zachowuje każdy znak przy kopiowaniu, wyszukiwaniu i zaznaczaniu.

## 0.13.0 — 7 listopada 2026

**Nowe**
- **Wygląd „Nocny”** — nowy domyślny wygląd: ciemny i zwarty, na prawdziwej czerni (ekrany OLED oszczędzają baterię), z **koralowym** akcentem; w jasnym motywie koral jest ciemniejszy. Koralowy to nowy kolor akcentu w *Ustawienia → Wygląd*; czerwony i pozostałe kolory zostają. Przypomnienia i alarmy (`⏰`) są bursztynowe przy każdym akcencie, więc nie mylą się z akcentem ani z zaległymi zadaniami na czerwono. Zobacz [[Pierwsze kroki#Wygląd|Wygląd]].
- **Wbudowane czcionki** — Brulion ma swoje czcionki: Inter w interfejsie, Literata w notatkach (wybór „Szeryfowa”) i JetBrains Mono w kodzie, wzorach i datach. Notatki wyglądają tak samo na każdym urządzeniu i w przeglądarce; nadal można wybrać dowolną zainstalowaną czcionkę.
- **Panel boczny w sekcjach** — panel boczny składa się z rozwijanych sekcji, każda z licznikiem: dla strony **Konspekt**, **Odnośniki**, **Wzmianki bez linku** i **Lokalny graf** (strony połączone z nią linkami); dla dnia w dzienniku **Plan dnia** (przypomnienia i daty dnia według godzin, z kolorowymi paskami), **Zadania** (otwarte zadania na ten dzień, zaległe na czerwono), **Rok temu** (wpis z tego dnia rok wcześniej), **Odnośniki** i **Kalendarz**. Kliknięcie tytułu sekcji zwija ją albo rozwija. Zobacz [[Linki i odnośniki zwrotne]].
- **Panel boczny na telefonie** — mała zakładka przy prawej krawędzi, z liczbą odnośników, albo przycisk panelu w górnym pasku otwiera panel boczny jako szufladę z prawej; dotknięcie przyciemnionej strony, przesunięcie w prawo albo Wstecz go zamyka. Gest „wstecz” Androida omija zakładkę.
- **Pasek stanu** — na komputerze cienki pasek wzdłuż dołu okna pokazuje stan synchronizacji (zielone „zsynchronizowano”), edytowany blok („Blok 3 z 12”), liczbę słów i klawisz palety poleceń.

**Zmiany**
- Karty są kwadratowe, aktywna ma u góry koralową krawędź.
- *Wszystkie strony*: folder dziennika (prowadzi do niego ścieżka wpisu) zawsze pokazuje swoje notatki dzienne, w kolejności dat, a jego wiersz je liczy.

## 0.12.1 — 6 listopada 2026

**Uwaga**
- Wersja 0.12.0 nie została opublikowana: na Windows autotest przeglądarki PDF widział, jak PDF otwarty ponownie na stronie 2 kończył na stronie 3 — poprawione w tej wersji (niżej). Wszystkie nowości wersji 0.12.0, opisane poniżej, są dostępne od tej wersji.

**Zmiany**
- **Kalendarz z ikony w zasobniku jednym kliknięciem na Linuksie** — kliknięcie ikony Brulionu w zasobniku otwiera teraz kalendarz na każdym pulpicie (dotąd tylko na Windows); *Ustawienia → Aplikacja → Kliknięcie ikony w zasobniku → Okno* przywraca okno. Pod Waylandem w KDE Plasma (i na innych pulpitach z layer shell) kalendarz otwiera się w prawym dolnym rogu ekranu, przy panelu, zamiast tam, gdzie postawi go pulpit. Zobacz [[Dziennik, kalendarz i szablony#Kalendarz z ikony w zasobniku|Kalendarz z ikony w zasobniku]].

**Poprawki**
- Przeglądarka PDF: strona, do której skoczono, zanim wczytały się prawdziwe rozmiary stron (PDF otwarty ponownie na swojej stronie, na wolnym komputerze), zostaje bieżącą stroną. Wcześniej przy stronach różnej wielkości widok mógł skończyć na innej stronie, a Wstecz nie wracało na właściwą.

## 0.12.0 — 6 listopada 2026

**Nowe**
- **Podzadania pod swoim zadaniem** — widok **Zadania** pokazuje podzadania (punkty `- [ ]` wcięte pod zadaniem) pod ich zadaniem, wcięte według głębokości i w kolejności z notatki, także zrobione, w sekcji tego zadania. Podzadanie pilniejsze niż ta sekcja — zaległe pod zadaniem na później albo otwarte pod zrobionym — zostaje osobno we własnej sekcji. Filtry działają na podzadania jak na każde zadanie. Widżet na ekranie głównym Androida zostaje płaską listą. Zobacz [[Zadania#Podzadania|Podzadania]].
- **Zwijanie podzadań** — zadanie z podzadaniami zwija je strzałką przed licznikiem postępu (**3/5**) albo klawiszami Lewo / Prawo. Zwinięcie to tylko stan widoku: nic nie jest zapisywane w pliku.
- **Dokumentacja po angielsku** — dokumentacja w aplikacji jest teraz także po angielsku, a dokumentacja („Dokumentacja Brulionu”) i przykładowy notatnik idą za językiem interfejsu; doszedł angielski przykładowy notatnik. Angielski interfejs ma angielskie przykłady (nawyki takie jak `habit:: every day`, reguły powtarzania).

**Zmiany**
- Na telefonie i w wąskich oknach przycisk ☰ jest zawsze pierwszy w górnym pasku, także przy otwartej klawiaturze. Na Androidzie nie ma strzałki wstecz: systemowe Wstecz albo gest chodzi po tej samej historii.
- Płynniejsze przewijanie stron: blok wchodzący na ekran układa tekst raz zamiast dwa do czterech razy, a pasek przewijania wykonuje na klatkę około jednej trzeciej dotychczasowej pracy. Zmiana szerokości okna na stronie z 300 blokami trwa 26 ms zamiast 34 ms.

## 0.11.2 — 6 listopada 2026

**Uwaga**
- Wersja 0.11.1 nie została opublikowana: na Windows ten sam test edytora co w 0.11.0 sprawdzał jeszcze w jednym miejscu, czy edytowany blok wrócił na ekran, zanim edytor zdążył go tam przewinąć, a nowy test odroczonych wywołań zakładał kolejność zdarzeń, której Windows nie gwarantuje — poprawione w tej wersji. Wszystkie nowości wersji 0.11.0, opisane poniżej, są dostępne od tej wersji.

## 0.11.1 — 5 listopada 2026

**Uwaga**
- Wersja 0.11.0 nie została opublikowana: wydanie zatrzymał test edytora, który na wolniejszych maszynach do budowania (Windows, Linux z dodatkowymi sprawdzeniami pamięci) widział, że po wyjściu z przybliżonego bloku edytowany blok nie wraca od razu na ekran. Odroczone przewinięcie edytora szło po innych zaplanowanych zadaniach zamiast przed nimi — poprawione w tej wersji. Wszystkie nowości wersji 0.11.0, opisane poniżej, są dostępne od tej wersji.

## 0.11.0 — 5 listopada 2026

**Zmiany**
- Cały interfejs (ponad 18 tysięcy wiązań i funkcji QML) jest przy budowaniu aplikacji kompilowany do C++, zamiast wykonywany w czasie działania przez interpreter JavaScriptu. Wygląd i działanie się nie zmieniają; odciąża to procesor przy otwieraniu widoków, przewijaniu i pisaniu, zwłaszcza na słabszych telefonach.

## 0.10.3 — 5 listopada 2026

**Uwaga**
- Wersja 0.10.2 nie została opublikowana: wydanie zatrzymały dwa testy — test interfejsu, w którym dymek z podpowiedzią zasłaniał przycisk, i sprawdzenie wiersza poleceń w pakiecie Nix — poprawione w tej wersji. Wszystkie nowości wersji 0.10.0–0.10.2, opisane poniżej, są dostępne od tej wersji.

## 0.10.2 — 5 listopada 2026

**Uwaga**
- Wersja 0.10.1 nie została opublikowana: wydanie zatrzymał test rysika w przeglądarce, który zakładał jasną kartkę rysunku, a domyślny wygląd jest teraz ciemny — poprawione w tej wersji. Wszystkie nowości wersji 0.10.1 i 0.10.0, opisane poniżej, są dostępne od tej wersji.

## 0.10.1 — 5 listopada 2026

**Uwaga**
- Wersja 0.10.0 nie została opublikowana: wydanie zatrzymały dwa testy interfejsu, które na wolniejszych maszynach do budowania (Windows, Nix) klikały, zanim menu i lista sekcji były gotowe — poprawione w tej wersji. Wszystkie nowości wersji 0.10.0, opisane poniżej, są dostępne od tej wersji.

**Nowe**
- **Wprowadzenie przy pierwszym uruchomieniu** — kilka kroków, które można pominąć: język, wygląd, uprawnienia potrzebne przypomnieniom na tym urządzeniu (z próbnym powiadomieniem) i ustawienia pierwszego notatnika. Uruchomisz je ponownie w **Ustawienia → Ogólne → Uruchom wprowadzenie ponownie**. Po aktualizacji z wcześniejszej wersji wprowadzenie się nie pokazuje.

**Zmiany**
- Domyślny język interfejsu to angielski, a domyślny wygląd — ciemny, z czarnym tłem. Polski wybierzesz we wprowadzeniu albo w **Settings → General** (Ustawienia → Ogólne).

## 0.10.0 — 5 listopada 2026

**Nowe**
- **Przypomnienia z innych urządzeń na Androidzie** — przypomnienie dopisane na komputerze (także przez agenta AI z `brulion-cli`) zadzwoni na telefonie, choć Brulion jest zamknięty. Co jakiś czas Android sam sprawdza w tle ostatnio otwarty notatnik — przy Nextcloud najpierw go synchronizuje — i nastawia to, co znalazł: nowe przypomnienia dochodzą, a usunięte i przesunięte znikają albo się przesuwają. Jak często (15 min, 30 min, godzina albo wcale), wybierzesz w **Ustawienia → Przypomnienia → Sprawdzaj notatki w tle**; pod ustawieniem widać ostatnie sprawdzenie. Zobacz [[Przypomnienia i alarmy#Przypomnienia z innych urządzeń|Przypomnienia z innych urządzeń]].
- **Pasek widoków przy lewej krawędzi** — na górze notatnik (jego pierwsza litera przełącza notatniki), pod nim ikony widoków z dymkami, na dole stan synchronizacji i Ustawienia. Zostaje, gdy schowasz panel stron; na telefonie to lewa kolumna menu. Kolejność sekcji panelu stron (Ulubione, Ostatnie, Strony) zmienisz w **Ustawienia → Wygląd → Układ**. Zobacz [[Pierwsze kroki#Pasek boczny|Pasek boczny]].
- **Szukaj albo wpisz polecenie** — pole na górnym pasku otwiera szybkie przejście do strony; `>` na początku przełącza na polecenia, a ostatnia pozycja listy szuka słów w treści notatek. Zobacz [[Pierwsze kroki#Szukanie i przechodzenie|Szukanie i przechodzenie]].
- **Nowe menu Więcej** — akcje strony jako ikony (Ulubione, Nazwa, Przenieś, Historia), przełącznik **Tryb** (Dokument, Konspekt, Źródło), na komputerze **Otwórz w** (nowa karta, okno, panel boczny, podział), a widoki notatnika w podmenu **Notatnik**.
- **Repozytorium F-Droid** — Brulion ma własne repozytorium F-Droid (https://janusz-bit.github.io/brulion/): dodajesz je raz w F-Droid, a nowe wersje przychodzą same.
- **Wersja w przeglądarce w jednym pliku** — plik `brulion-web-….html` z wydania otwierasz z dysku, bez serwera i bez internetu; notatki zostają w przeglądarce także po pobraniu nowszej wersji pliku.

**Zmiany**
- Synchronizacja z Nextcloud czeka chwilę, gdy ten sam notatnik synchronizuje właśnie sprawdzanie w tle na Androidzie, i próbuje ponownie sama.

## 0.9.1 — 5 listopada 2026

**Uwaga**
- Wersja 0.9.0 nie została opublikowana: wydanie zatrzymały błędy znalezione przez testy i przy budowaniu, poprawione w tej wersji — między innymi drukowanie i sprawdzanie pisowni w AppImage oraz budowanie wersji na Windows. Wszystkie nowości wersji 0.9.0, opisane poniżej, są dostępne od tej wersji.

## 0.9.0 — 4 listopada 2026

**Nowe**
- **Karty, podział widoku i osobne okna** — kilka stron otwartych naraz, każda w swojej karcie z własną historią (wstecz / dalej) i miejscem przewinięcia. **Ctrl+T** otwiera nową kartę, **Ctrl+W** ją zamyka, **Ctrl+Tab** / **Ctrl+Shift+Tab** i **Ctrl+1…9** przełączają; stronę z paska bocznego czy listy otworzysz w nowej karcie środkowym przyciskiem myszy albo **Ctrl+kliknięciem**, a link — środkowym przyciskiem lub z jego menu. **Podziel widok** pokazuje drugą stronę obok, a na komputerze **Otwórz w nowym oknie** daje stronie osobne okno. Karty zapamiętują się dla każdego notatnika; na telefonie przełącza się je kwadracikiem z liczbą kart na górnym pasku. Zobacz [[Skróty klawiszowe#Karty, podział widoku i okna|Karty, podział widoku i okna]].
- **Sprawdzanie pisowni** — błędne słowa w edytowanym bloku są podkreślone, po polsku i angielsku. Prawy przycisk (na telefonie dotknięcie słowa) pokazuje podpowiedzi, **Dodaj do słownika** i **Ignoruj**; kod, linki, adresy, tagi, daty i wzory są pomijane. Na komputerze sprawdza Hunspell ze słownikami dołączonymi do aplikacji, na Androidzie systemowe sprawdzanie pisowni klawiatury; w przeglądarce sprawdzania nie ma. **Ustawienia → Edytor**. Zobacz [[Sprawdzanie pisowni|Sprawdzanie pisowni]].
- **Podgląd linku** — po najechaniu myszą na `[[stronę]]`, `[[stronę#nagłówek]]` albo `((blok))` pojawia się dymek z jego treścią; kliknięcie nazwy otwiera stronę, a linki w dymku działają. Na ekranie dotykowym podglądu nie ma (przytrzymanie otwiera menu linku). Zobacz [[Linki i odnośniki zwrotne#Podgląd linku|Podgląd linku]].
- **Notatki tygodniowe i miesięczne** — obok dziennych: `journals/2026-W45.md` (tydzień ISO) i `journals/2026-11.md`, z własnym folderem, formatem nazwy i szablonem (zmienne `{{week}}`, `{{month}}`, `{{end}}`). Otwiera je numer tygodnia albo tytuł miesiąca w kalendarzu, **Ctrl+Alt+W** i **Ctrl+Alt+M**, paleta poleceń oraz `brulion-cli week` i `month`. Zobacz [[Dziennik, kalendarz i szablony#Notatki tygodniowe i miesięczne|Notatki tygodniowe i miesięczne]].
- **Nawyki** — punkt z `habit:: codziennie` (albo `pn, śr, pt`, `3 razy w tygodniu`, `co miesiąc 15.`) to nawyk, a jego odhaczenie to zadanie z `#nawyk` w notatce dziennej. Widok **Nawyki** ma dzisiejsze odhaczenia, serię bieżącą i najdłuższą, skuteczność i siatkę miesiąca; `brulion-cli habit list`, `tick` i `skip`. Zobacz [[Nawyki|Nawyki]].
- **Zależności między zadaniami** — `🆔 abc123` i `⛔ abc123` z Obsidian Tasks działają: zadanie czeka, aż zadanie o tym identyfikatorze zostanie zrobione, a Zadania, wyniki zapytań i edytor pokazują, na co czeka. **Dodaj zależność…** w menu zadania; w zapytaniach `is:blocked`, `-is:blocked` i `is:blocking`. Zadanie z podzadaniami ma licznik „3/5”. Zobacz [[Zadania#Zależności między zadaniami|Zależności między zadaniami]].
- **Licznik czasu przy zadaniu** — **Uruchom licznik czasu** w menu zadania zapisuje czas w szufladce `:LOGBOOK:` zadania, jak Logseq; działa jeden licznik naraz, także po ponownym uruchomieniu. **Czas pracy** w Zadaniach podsumowuje dni, strony, tagi i zadania, a `brulion-cli task start`, `stop` i `time` robią to samo z wiersza poleceń. Ustawienie **Zapisuj zmiany statusu zadań** (domyślnie wyłączone) dopisuje każdą zmianę statusu do `:LOGBOOK:`. Zobacz [[Zadania#Licznik czasu|Licznik czasu]].
- **Sortowanie, filtrowanie i CSV w tabelach** — menu kolumny ma **Sortuj rosnąco** i **Sortuj malejąco** (liczby, daty, tekst po polsku; wiersze z podsumowaniem zostają na miejscu) oraz **Filtruj wiersze**, które ukrywa wiersze tylko w widoku. Tabelę skopiujesz albo zapiszesz jako CSV, a `/Tabela z CSV…` wstawia tabelę z pliku. Zobacz [[Tabele i wykresy|Tabele i wykresy]].
- **Wykresy** — blok ```` ```chart ```` rysuje wykres słupkowy, liniowy albo kołowy z tabeli powyżej, bloku `calc` albo zapytania, w kolorach motywu; `/Wykres` go wstawia. Eksport HTML zawiera wykres jako obraz SVG. Zobacz [[Tabele i wykresy|Tabele i wykresy]].
- **Szukanie w dzienniku przez wiele dni** — **Ctrl+F** w strumieniu dziennika liczy trafienia we wszystkich dniach („3 z 12 · 4 dni”), **Enter** przechodzi do kolejnego dnia z trafieniem, a „Zamień wszystko” zmienia wszystkie dni i cofa się jednym **Cofnij**. Zobacz [[Pierwsze kroki#Szukanie i przechodzenie|Szukanie i przechodzenie]].
- **Eksport jednej strony, druk, PDF i Word** — menu strony i paleta poleceń mają **Eksportuj stronę…** (Markdown, Markdown z załącznikami w ZIP, HTML, PDF, Word, Pandoc; zapis, na Androidzie także do Pobranych, w przeglądarce pobranie, Markdown i HTML również do schowka) i **Drukuj…** (**Ctrl+P**: systemowe okno drukowania na komputerze i na Androidzie, w przeglądarce jej drukowanie). PDF (z wbudowanymi czcionkami, A4 albo Letter według regionu) i Word (DOCX: nagłówki, listy, zadania, tabele, obrazy, linki) robi sam Brulion, bez Pandoca i LaTeX-a; oba formaty są też w eksporcie całego notatnika. Zobacz [[Import i eksport#Jedna strona|Jedna strona]].
- **Przeglądarka PDF: tekst, spis treści, linki, hasła** — tekst PDF-a zaznaczysz myszą albo przytrzymaniem palca i skopiujesz (**Ctrl+C**). Spis treści przenosi do rozdziału, linki w PDF-ie działają (adresy `http`, `https` i `mailto`), PDF z hasłem prosi o hasło (nie jest nigdzie zapisywane), a **Dwie strony obok siebie** pokazuje je parami. Istniejące adnotacje są widoczne. Na Androidzie zaznaczania, linków i haseł na razie nie ma, a spis treści jest tylko w wersjach z popplerem (Linux, NixOS). Zobacz [[Dokument i konspekt#PDF-y|PDF-y]].
- **Inne załączniki w innej aplikacji** — **Otwórz w innej aplikacji** działa też dla dokumentów Office i OpenDocument, EPUB, RTF, audio i wideo; plik jest sprawdzany po rozszerzeniu i zawartości, więc program przemianowany na `.docx` nie zostanie uruchomiony.
- **Ikona i okładka strony** — **Dodaj ikonę…** w menu strony daje stronie emoji albo ikonę, widoczną przed tytułem, w drzewku, ulubionych, przełączniku stron i przed linkami do niej. **Dodaj okładkę…** wstawia obraz z notatnika albo z internetu jako pas u góry strony. Zapis jak we wtyczkach Iconize i Banners do Obsidiana (`icon`, `banner`). Zobacz [[Tagi i właściwości#Ikona i okładka strony|Ikona i okładka strony]].
- **Kolorowe zakreślenia** — **Zakreśl…** w menu edytora (na telefonie zakreślacz na pasku) zakreśla zaznaczenie jednym z 9 kolorów, zmienia kolor albo usuwa zakreślenie. Zapis `<mark style="background: …">` jak we wtyczce Highlightr do Obsidiana. Zobacz [[Dokument i konspekt#Kolorowe zakreślenia|Kolorowe zakreślenia]].
- **Statystyki i tryb skupienia** — w rogu strony liczba słów (przy zaznaczeniu — zaznaczenia), a w menu strony słowa, znaki i czas czytania. **F8** włącza tryb skupienia: bez paska bocznego, górnego paska i dolnej nawigacji, sam tekst na środku. **Przewijanie jak w maszynie do pisania** trzyma pisany wiersz na środku ekranu. Zobacz [[Dokument i konspekt#Statystyki i tryb skupienia|Statystyki i tryb skupienia]].
- **Własne skróty klawiszowe** — **Ustawienia → Skróty klawiszowe** zmienia skrót każdego polecenia z palety (także tych, które domyślnie żadnego nie mają), wykrywa skróty zajęte przez inne polecenia i przywraca domyślne. Zobacz [[Skróty klawiszowe#Własne skróty|Własne skróty]].
- **Wyrównywanie i rozkładanie w rysunkach** — panel **Styl** wyrównuje zaznaczenie do lewej, środka, prawej, góry albo dołu i rozkłada trzy i więcej elementów równo w poziomie lub w pionie (**Ctrl+Shift+strzałki**, **Alt+H**, **Alt+V**). Zobacz [[Rysunki#Styl zaznaczenia|Styl zaznaczenia]].
- **Napisy w każdym kształcie** — trójkąt, gwiazda, dymek i inne kształty z listy mają napis w środku, jak prostokąt; excalidraw.com też go pokaże. Zobacz [[Rysunki#Kształty i strzałki|Kształty i strzałki]].
- **Schowek z excalidraw.com** — **Ctrl+C** / **Ctrl+V** (albo **Kopiuj** i **Wklej** w menu) przenoszą elementy między Brulionem a excalidraw.com w obie strony. Zobacz [[Rysunki#Duplikowanie elementów i pliki Excalidraw|Rysunki]].
- **Strony PDF w edytorze rysunku** — **Poprzednia** / **Następna strona PDF** (**PgUp** / **PgDown**) w rysunku na stronie PDF-a otwiera rysunek sąsiedniej strony, a gdy go nie ma, tworzy go i wstawia do notatki obok bieżącego. Zobacz [[Rysunki#Notatki na slajdach i PDF-ach|Notatki na slajdach i PDF-ach]].
- **Obrazy w rysunkach z Obsidiana** — obrazy z sekcji „Embedded Files” rysunków `*.excalidraw.md` widać w edytorze i podglądach, a eksport HTML i Pandoc pokazuje takie rysunki jako obrazy. Zobacz [[Rysunki#Rysunki z Obsidiana (Excalidraw)|Rysunki z Obsidiana]].

**Zmiany**
- Tagi i daty mają zaokrąglone tło także w odnośnikach zwrotnych, Zadaniach, osadzonych stronach, tabelach i wynikach zapytań, a długie wiersze tych list kończą się „…” (wcześniej tekst z formatowaniem nie był przycinany).
- **Ctrl+kliknięcie** w odnośnikach zwrotnych i w podglądzie linku otwiera stronę w nowej karcie; panel boczny jest w menu i pod **Ctrl+Enter**.
- Indeks notatnika buduje się jednorazowo od nowa po aktualizacji (nowe dane o zadaniach i nawykach).

## 0.8.1 — 3 listopada 2026

**Nowe**
- **Diagramy Mermaid** — blok ```` ```mermaid ```` rysuje się w notatce jako diagram w kolorach motywu, jasnego albo ciemnego: schematy blokowe (`flowchart` albo `graph`, kierunki `TD`, `LR`, `BT`, `RL`), diagramy sekwencji (`sequenceDiagram`) i wykresy kołowe (`pie`). `/Diagram` wstawia gotowy schemat do przerobienia, a kliknięcie diagramu pokazuje źródło z podglądem na żywo; przy błędzie widać, w którym wierszu. Brulion rysuje diagramy sam, bez internetu i bez uruchamiania czegokolwiek z notatki, więc diagram z synchronizacji albo importu jest bezpieczny (polecenia `click` i linki są pomijane). Eksport HTML zawiera diagramy jako obrazy SVG, a w pliku zostaje samo źródło. Inne typy diagramów na razie pokazują źródło. Zobacz [[Diagramy|Diagramy]].

**Uwaga**
- Wersja 0.8.0 nie została opublikowana: wydanie zatrzymały błędy w testach i w budowaniu na Androida, a nie w działaniu aplikacji. Wszystkie jej nowości, opisane poniżej, są dostępne od tej wersji.

## 0.8.0 — 3 listopada 2026

**Nowe**
- **Automatyczne kopie zapasowe** — Brulion sam robi kopię notatnika: zwykłe archiwum ZIP z notatkami, załącznikami i ustawieniami notatnika, które rozpakujesz dowolnym programem. Codziennie albo co tydzień (nic się nie zmieniło — nowej kopii nie ma), z wybraną liczbą zachowanych kopii; najstarsza znika dopiero po udanym zapisie nowej. Kopie są w prywatnym folderze aplikacji albo w folderze, który wskażesz (np. na pendrive'ie). **Przywróć** najpierw pokazuje, ile plików zastąpi, ile wróci, a ile trafi do kosza, potem robi kopię bezpieczeństwa obecnego stanu i na czas przywracania wstrzymuje synchronizację z Nextcloudem. Wszystko w **Ustawienia → Kopie zapasowe**; kopie automatyczne są domyślnie włączone, a w przeglądarce wyłączone. Zobacz [[Kopie zapasowe|Kopie zapasowe]].
- **Znajdź i zamień w notatce** — **Ctrl+F** otwiera pasek szukania w otwartej notatce, a **Ctrl+H** od razu z polem zamiany (na telefonie: menu strony → **Znajdź i zamień…**). Trafienia są podświetlone, **Enter** i **Shift+Enter** przechodzą między nimi, a przyciski „Aa”, „ąa” i „Słowo” uwzględniają wielkość liter, polskie znaki i całe słowa. „Zamień wszystko” cofa jedno **Ctrl+Z**. Zobacz [[Pierwsze kroki#Szukanie i przechodzenie|Szukanie i przechodzenie]].
- **Zamiana w całym notatniku** — **Zamień w notatniku** (menu **Więcej**, paleta poleceń, „Zamień…” w wyszukiwaniu) pokazuje każde trafienie „przed → po”; odznaczasz, czego nie chcesz zmieniać, a trafienie w linku jest oznaczone, bo link zacząłby prowadzić gdzie indziej. Po zamianie **Cofnij** przywraca notatki, a ich poprzednie wersje są też w historii wersji. Zobacz [[Pierwsze kroki#Szukanie i przechodzenie|Szukanie i przechodzenie]].
- **Klikalne części tagu zagnieżdżonego** — w `#praca/raporty` kliknięcie `#praca` otwiera tag nadrzędny `praca`, a kliknięcie `raporty` cały tag `praca/raporty`; tag zostaje jedną etykietą. Zobacz [[Tagi i właściwości#Tag to link do strony|Tag to link do strony]].
- **Usuwanie z cofaniem** — po przeniesieniu strony, załącznika albo folderu do kosza z menu **Więcej** i ze **Wszystkich stron** powiadomienie ma **Cofnij**. W drzewku stron usuwa klawisz `Delete`, a paleta poleceń ma **Przenieś do kosza**. Wiersz poleceń ma `brulion-cli file delete`, który przenosi do kosza także załączniki. Zobacz [[Synchronizacja#Historia wersji i kosz|Historia wersji i kosz]].

## 0.7.1 — 2 listopada 2026

**Uwaga**
- Wersja 0.7.0 nie została opublikowana: wydanie zatrzymał błąd w jednym z testów, a nie w aplikacji. Wszystkie jej nowości, opisane poniżej, są dostępne od tej wersji.

## 0.7.0 — 2 listopada 2026

**Nowe**
- **Więcej kształtów w rysunkach** — lista kształtów ma 11 nowych pozycji: **Trójkąt**, **Trójkąt prostokątny**, **Równoległobok**, **Trapez**, **Pięciokąt**, **Sześciokąt**, **Gwiazda**, **Strzałka blokowa**, **Dymek**, **Serce** i **Chmurka**. W pliku to zwykłe zamknięte linie Excalidraw, więc excalidraw.com i Obsidian też je pokażą i pozwolą edytować. Zobacz [[Rysunki#Kształty i strzałki|Kształty i strzałki]].
- **Zmiana rozmiaru i obracanie uchwytami** — zaznaczenie ma na ramce kwadraty do zmiany rozmiaru i kółko do obracania, przy `Shift` z zachowaniem proporcji albo co 15°. Narzędzie **Zaznacz** działa lassem albo prostokątem, a **Więcej** ma **Obróć o 90°**, **Odbij w poziomie** (`Shift+H`), **Odbij w pionie** (`Shift+V`), **Grupuj** (`Ctrl+G`) i **Rozgrupuj** (`Ctrl+Shift+G`). Zobacz [[Rysunki#Zmiana rozmiaru i obracanie|Zmiana rozmiaru i obracanie]].
- **Styl zaznaczenia w rysunkach** — przycisk **Styl** nad zaznaczeniem: wypełnienie i jego wzór, grubość i rodzaj linii, rogi, początek i koniec linii, rozmiar tekstu i krycie. Każdy wybór to jeden krok cofania. Zobacz [[Rysunki#Styl zaznaczenia|Styl zaznaczenia]].
- **Wiersze i kolumny tabel** — menu komórki (prawy przycisk, na telefonie **Więcej** na pasku nad klawiaturą) ma **Wiersz** i **Kolumna**: wstawianie, przenoszenie, usuwanie i wyrównanie kolumny. W komórce **Ctrl+Enter** wstawia wiersz poniżej, **Alt+↑/↓** przenosi wiersz, a **Alt+←/→** kolumnę. Formuły nadal wskazują te same komórki: po wstawieniu wiersza nad `B2` odwołanie zmieni się na `B3`, a odwołanie do usuniętego wiersza lub kolumny staje się `REF!`, co komórka pokazuje jako `#ERR`. Zobacz [[Obliczenia#Tabele z formułami|Tabele z formułami]] i [[Skróty klawiszowe#Komórka tabeli|Komórka tabeli]].
- **Sprzątanie** — nowy widok (menu **Więcej** i paleta poleceń) z notatkami i załącznikami, do których nie prowadzi żaden link, tag ani zapytanie. Zaznaczasz, co przenieść do kosza: notatki, załączniki albo pojedyncze pliki, a **Cofnij** przywraca je wszystkie. Dzienników, szablonów, ulubionych i plików ukrytych tam nie ma. Zobacz [[Synchronizacja#Historia wersji i kosz|Historia wersji i kosz]].
- **Komunikat o nowej wersji na Androidzie i Windows** — raz dziennie Brulion pyta GitHuba o najnowsze wydanie, a gdy jest nowsze, pod górnym paskiem pojawia się komunikat. **Zobacz na GitHubie** otwiera stronę wydania, a krzyżyk ukrywa komunikat do następnej wersji. GitHub widzi adres urządzenia, nic o notatkach nie jest wysyłane. Wyłączysz to w **Ustawienia → Aplikacja → Sprawdzaj nowe wersje**. Zobacz [[Pierwsze kroki#Nowa wersja|Nowa wersja]].

## 0.6.3 — 2 listopada 2026

**Nowe**
- **Własny kolor tła rysunku** — w menu **Tło rysunku** (na telefonie w **Więcej**) pozycja **Kolor tła…**: dowolny kolor z siatki albo wpisany jako `#fff9db`, z podglądem atramentu na tym tle i ostrzeżeniem, gdy atrament byłby słabo widoczny. Linie i kratka papieru dopasowują się do koloru. Kolor zapisuje się w rysunku, można go cofnąć, a przy scalaniu wersji z dwóch urządzeń zostaje ten zmieniony. Zobacz [[Rysunki#Jasne i ciemne tło|Jasne i ciemne tło]].

## 0.6.2 — 2 listopada 2026

**Nowe**
- **Dowolny plik jako link** — polecenie `/Plik…` wstawia w miejscu kursora link `[[raport.docx]]` do pliku dowolnego typu; można wybrać kilka plików naraz, także w wersji w przeglądarce. Plik spoza notatnika trafia do folderu załączników (taki sam plik, który już tam jest, nie jest kopiowany drugi raz), a plik z notatnika zostaje na swoim miejscu. Notatka, obraz i PDF otwierają się po kliknięciu jak zwykle, a inne pliki w Brulionie tylko do odczytu, jako tekst. Zobacz [[Dokument i konspekt#Obrazy i pliki|Obrazy i pliki]].

## 0.6.1 — 1 listopada 2026

**Nowe**
- **Podgląd PDF** — PDF osadzony w notatce (`![[wykład.pdf]]`, także `![[wykład.pdf#page=3]]` jak w Obsidianie) pokazuje miniaturę strony na białej kartce, z nazwą pliku i liczbą stron. Kliknięcie otwiera przeglądarkę PDF w aplikacji: przewijanie stron, powiększanie (palcami, `Ctrl` + kółkiem, przyciskami, dopasowanie do szerokości, dwukrotne stuknięcie), „Strona 3 z 12” z przejściem do strony, szukanie w tekście bez polskich znaków i wielkości liter (na Androidzie od wersji 15), **Otwórz w innej aplikacji** i **Rysuj na tej stronie** — rysunek na czytanej stronie trafia do notatki zaraz pod PDF-em, więc notatki na slajdach robisz prosto z PDF-a. Odnośnik `[[wykład.pdf#page=3]]` otwiera PDF na tej stronie, a **Wstecz** albo `Esc` go zamyka. PDF chroniony hasłem pokazuje kłódkę zamiast błędu. W wersji w przeglądarce PDF otwiera się w nowej karcie z wbudowaną przeglądarką PDF. Zobacz [[Dokument i konspekt#PDF-y|PDF-y]].
- **Klikalne części linku do strony w folderze** — w linku `[[Firma/Adam Nowak]]` każda część ścieżki to osobny link, jak przestrzenie nazw w Logsequ: **Firma** otwiera stronę „Firma” (po ścieżce, nazwie albo aliasie, jak zwykły link), a gdy takiej strony nie ma — listę stron folderu **Firma** we **Wszystkich stronach**; gdy nie ma ani strony, ani folderu, kliknięcie tworzy stronę jak link do nieistniejącej strony. **Adam Nowak** otwiera, jak dotąd, stronę `Firma/Adam Nowak`. Części dzieli szary ukośnik, a część pod kursorem jest podkreślona (na telefonie — pod palcem). Prawy przycisk albo przytrzymanie na części otwiera jej menu (**Otwórz** albo **Pokaż folder**, **Otwórz w panelu bocznym**, **Kopiuj link** albo **Kopiuj ścieżkę folderu**). Link z własnym tekstem (`[[Firma/Adam Nowak|Adam]]`) zostaje jednym linkiem, a podczas edycji bloku tekst wygląda jak dotąd. Działa też w wynikach zapytań, tabelach, osadzonych stronach, właściwościach, **Zadaniach** i odnośnikach. Z klawiatury: **Alt+Enter** w edytowanym bloku otwiera (część) linku pod kursorem, **Alt+Shift+Enter** — w panelu bocznym; czytniki ekranu widzą każdą część i każdy link w tekście jako osobny link. Zobacz [[Linki i odnośniki zwrotne#Linki do stron w folderach|Linki do stron w folderach]].

**Poprawki**
- Kliknięcie PDF-a (i innego załącznika, który nie jest obrazem ani notatką, np. DOCX albo ZIP) nie otwiera już jego zawartości w edytorze jako tekstu — wpisany znak mógł nadpisać plik. Takie pliki otwierają się teraz tylko do odczytu.
- W wersji w przeglądarce PDF osadzony w notatce nie zajmuje już pamięci kopią całego pliku.
- **Android: puste okno przy starcie** — gdy system tworzy okno Brulionu od nowa w chwili, gdy aplikacja dopiero startuje (np. zmiana kolorów motywu systemu tuż po uruchomieniu albo zaraz po włączeniu telefonu), okno nie zostaje już puste: Brulion sam uruchamia się jeszcze raz i otwiera notatnik, także notatkę z dotkniętego powiadomienia albo okno tekstu udostępnionego z innej aplikacji.

## 0.6.0 — 1 listopada 2026

**Nowe**
- **Ciemne tło rysunków** — przycisk **Tło rysunku** w edytorze rysunku (na telefonie w menu **Więcej**) ma trzy możliwości: **Jak motyw** (domyślnie: rysunek ciemnieje i jaśnieje razem z motywem Brulionu, od razu), **Jasne** i **Ciemne**. Na ciemnej kartce kolory są dopasowane jak w ciemnym trybie Excalidraw — atrament jasny, kolory czytelne, linie papieru przygaszone, a zakreślacz zostaje widoczny. Kolory zapisane w rysunku się nie zmieniają, a wybór zapisuje się w pliku. Podglądy rysunków w notatkach i widok obrazu też idą za motywem, a rysunek „jak motyw” ciemnieje również w Obsidianie z ciemnym motywem i w przeglądarce, która używa ciemnego motywu. Zobacz [[Rysunki#Jasne i ciemne tło|Jasne i ciemne tło]].
- **Edycja właściwości strony** — panel **Właściwości** ma teraz pola według typu: tekst (z działającymi linkami), liczba (także „3,5” i „1 200”), pole wyboru, data (także „jutro”, „w piątek”), data i godzina, lista, tagi i aliasy. Właściwości dodasz (**Ctrl+;** albo **Dodaj właściwość** w menu strony — także na stronie bez żadnych właściwości), zmienisz im nazwę albo typ i usuniesz bez edycji tekstu; podpowiedzi pokazują klucze i wartości z całego notatnika. Tagi i aliasy dodasz i usuniesz też w nagłówku strony. Zmienia się tylko ta jedna właściwość — komentarze, kolejność i zapis reszty nagłówka zostają bez zmian — w nagłówku YAML i w stylu Logseq (`klucz:: wartość`). Każdą zmianę cofniesz, a rozwinięty panel zostaje rozwinięty. Zobacz [[Tagi i właściwości#Edycja w panelu Właściwości|Edycja w panelu Właściwości]].
- **Kształty, strzałki, tekst i zaznaczanie lassem w rysunkach** — nowe narzędzia w edytorze rysunku: **Kształty** (prostokąt, elipsa, romb, linia i strzałka; z `Shift` kwadrat, koło i kąty co 15°), **Tekst** w czterech rozmiarach (także etykiety wewnątrz kształtów) i **Zaznacz** — lasso albo stuknięcie zaznacza elementy, które przesuniesz, zduplikujesz, przekolorujesz, przeniesiesz na wierzch albo na spód lub usuniesz z paska nad zaznaczeniem. Skróty jak w Excalidraw (V, R, O, D, L, A, T, `Ctrl+D`, `Ctrl+A`, `Delete`, strzałki), każda zmiana to jeden krok cofania. Na telefonie trzymanym pionowo narzędzia mają na pasku własny wiersz, więc wszystkie są na ekranie. Elementy zapisują się jako zwykłe elementy Excalidraw, więc excalidraw.com otwiera je do dalszej edycji. Zobacz [[Rysunki#Kształty i strzałki|Kształty i strzałki]] i [[Rysunki#Zaznaczanie lassem|Zaznaczanie lassem]].
- **Rysunki z Obsidiana** — pliki `*.excalidraw.md` wtyczki Excalidraw dla Obsidiana otwierają się w edytorze rysunków, widać je w notatkach (`![[Rysunek.excalidraw]]`, `![[Rysunek.excalidraw.md]]`, a także `![[Rysunek]]`) i jako obraz po otwarciu z listy stron, a zapisują się w tym samym formacie: Brulion zmienia tylko scenę rysunku i wpisy zmienionych tekstów, a frontmatter, notatki z tyłu rysunku i reszta pliku zostają bajt w bajt — Obsidian otworzy je dalej. Pliki `.excalidraw` też się edytuje. Obrazy wklejone w Obsidianie widać na razie jako szare prostokąty, a rysunki z ramkami tylko się ogląda. Zobacz [[Rysunki#Rysunki z Obsidiana (Excalidraw)|Rysunki z Obsidiana]].
- **Otwórz w Brulionie i udostępnianie poza Androidem** — na komputerze pliki `.md` i `.txt` otworzysz w Brulionie z menedżera plików (na Windows **Otwórz za pomocą → Brulion** dodaje instalator, na Linuksie **Otwórz za pomocą → Inny program → Brulion** — wpis pulpitu z pakietu Nix i z AppImage; w obu przypadkach bez zmiany programu domyślnego, także na pulpicie bez żadnych programów domyślnych). Pojawia się to samo okno **Zapisz w Brulionie** co na Androidzie: plik trafia do dzisiejszego dziennika albo jako nowa strona, a oryginał zostaje nietknięty; plik z otwartego notatnika po prostu się otwiera, a kilka plików naraz trafia do jednego okna, także gdy Brulion już działa. Wersja w przeglądarce zainstalowana jako aplikacja (Chrome lub Edge na Androidzie) jest w menu **Udostępnij** innych aplikacji — tekst i odnośniki trafiają do tego samego okna, także gdy Brulion jest już otwarty w innej karcie. Zobacz [[Dziennik, kalendarz i szablony|Dziennik, kalendarz i szablony]].
- **Notatki na slajdach i PDF-ach** — rysunek może leżeć na obrazie albo stronie PDF z wykładu: polecenie `/Rysunek na obrazie lub PDF` (także `/slajd`, `/pdf`) i **Wstaw rysunek na obrazie lub PDF…** w menu bloku wstawiają rysunek na wybranym obrazie, a z PDF-a — po jednym rysunku na każdą stronę wybraną w oknie z miniaturami stron (także wpisanych, np. „1-3, 7”; najwyżej 60 naraz). W edytorze rysunku menu **Papier** ma **Podkład z obrazu lub PDF…**, **Inna strona PDF…** i **Usuń podkład**. Podkładu nie zetrze gumka ani nie zaznaczy lasso, na ciemnej kartce ciemnieje jak tryb nocny czytnika PDF, a jego obraz jest w pliku rysunku, więc Obsidian, przeglądarka i excalidraw.com pokazują slajd z notatkami. PDF-y działają na Androidzie, Windows i Linuksie (pakiet Nix i AppImage), w przeglądarce — obrazy. Zobacz [[Rysunki#Notatki na slajdach i PDF-ach|Notatki na slajdach i PDF-ach]].
- **Scalanie rysunków** — kopię konfliktową rysunku od Syncthinga (`Rysunek.sync-conflict-….svg`, także rysunków z Obsidiana `*.excalidraw.md`) centrum synchronizacji pokazuje jako dwa rysunki obok siebie z podglądem wyniku i liczbą elementów w każdym, a przycisk **Scal rysunki** łączy linie i kształty z obu wersji w jeden rysunek. Linie starte tylko na jednym urządzeniu po takim scaleniu wracają. Poprzednia wersja zostaje w historii wersji, a kopia trafia do kosza — chyba że to rysunek z Obsidiana, którego kopia ma inne notatki (frontmatter, notatki z tyłu): wtedy kopia zostaje, a centrum pokazuje, czym różnią się notatki, żebyś przeniósł je przed jej usunięciem. Nextcloud scala rysunek zmieniony na dwóch urządzeniach sam, element po elemencie, zamiast zostawiać kopię (to, co starto na jednym urządzeniu, znika). Zobacz [[Rysunki#Zapisywanie i synchronizacja|Zapisywanie i synchronizacja]].

**Zmiany**
- **Wygodniejsza szerokość tekstu** — domyślna szerokość tekstu w edytorze to teraz 680 px (ok. 85 znaków w wierszu zamiast ok. 95), więc długie akapity czyta się łatwiej. Kto woli szerzej, wybierze **Szeroka** albo **Pełna** w **Ustawienia → Edytor → Szerokość tekstu**; **Wąska** ma teraz 600 px. Wybrana wcześniej **Normalna** albo **Wąska** przechodzi na nową szerokość, a własna szerokość zostaje bez zmian.
- **Spokojniejszy wygląd** — `#tagi` i daty w tekście to zaokrąglone etykiety jak w nagłówku strony (jaśniejsze tło z odstępem w środku), więc nie wyglądają jak zaznaczenie, a `kod` i ==wyróżnienia== mają zaokrąglone rogi. Punkty list w dokumencie są wszędzie tymi samymi kropkami, a zagnieżdżone listy mają cienkie linie wcięć jak konspekt; linie wcięć w konspekcie są wyraźniejsze, a drzewo stron w pasku bocznym i w szufladzie ma takie same pod strzałkami folderów. Pasek boczny, notatkę i panel boczny dzieli jedna cienka linia zamiast podwójnej. W trybie dokumentu nagłówki mają więcej miejsca nad sobą i pod sobą. Obliczenia (blok `calc`) są pisane czcionką i rozmiarem notatki zamiast małej czcionki o stałej szerokości, a cyfry wyników mają równą szerokość, więc nadal stoją w kolumnie (wyrównanie wejść spacjami już się nie zachowa); ramka pojawia się tylko podczas edycji. Wyniki wyszukiwania (tytuł i fragment) są w jednym kroju pisma, cytowane bloki w **Linkach** pod stroną mają ten sam rozmiar co w panelu bocznym, a licznik na karcie **Linki** jest szary zamiast czerwonego. Lista palety poleceń i szybkiego przechodzenia kończy się na całym wierszu i od razu pokazuje pasek przewijania, a na komputerze wszystkie jej wiersze mają jedną wysokość (opis, np. folder strony, stoi obok nazwy); notatka za paletą i za oknami na środku ekranu blednie, zamiast tylko ciemnieć. Przełącznik pokazuje swój stan także znakiem na suwaku (ptaszek, gdy jest włączony, krzyżyk, gdy wyłączony), wyłączony jest wyraźniejszy (kontrast 3:1), a w ciemnym motywie wybrana opcja przełącznika opcji jest wyraźnie jaśniejsza i przełączniki opcji nie mają ramki.
- **Telefon: + Notatka w dolnym pasku i większe pola dotyku** — szybka notatka to przycisk **+ Notatka** w dolnym pasku (przed **Menu**) zamiast okrągłego przycisku nad treścią, więc nic już nie zasłania tekstu, kalendarza ani wyników wyszukiwania; wyłączysz go jak dotąd w **Ustawienia → Wygląd → Układ**. Przyciski dolnego paska dzielą jego szerokość według długości nazw, więc „Kalendarz” czy „Dziennik” mieszczą się w całości także przy większym rozmiarze tekstu i na wąskich telefonach. Szufladę otwiera **Menu** w dolnym pasku (albo przesunięcie od lewej krawędzi), a górny pasek ma przycisk menu (trzy kreski) tylko wtedy, gdy dolnego paska nie ma: przy otwartej klawiaturze i w edytorze rysunku; poza tym tytuł zaczyna się na krawędzi treści. Punkty list, numery, daty dni w dzienniku, tytuł strony i pasek pod dniem łatwiej trafić palcem. W szufladzie wiersze są niższe (44 px), więc mieści się w niej więcej stron, „⋯” przy stronach jest cichsze, a **Importuj notatki** stoi w tym samym rytmie co pozostałe pozycje nawigacji. Przełącznik trybu notatki (dokument / konspekt) jest w menu strony **⋯** zamiast obok tytułu, a strona, która zaczyna się od własnego tytułu, ma przyciski (gwiazdka, menu) na końcu wiersza swoich tagów zamiast w osobnym wierszu nad nimi.
- **Panel Właściwości** — na telefonie klucz i wartość stoją obok siebie (jak na komputerze), więc rozwinięty panel mieści wszystkie właściwości i początek notatki; gdy któryś klucz jest za długi na swoją kolumnę (np. „ostatnia aktualizacja”), wszystkie klucze stoją nad wartościami, więc żaden nie jest ucięty. Rozwinięty panel nie ma ramki, a tagi i aliasy nie powtarzają się wtedy pod tytułem strony (są w panelu); zwinięty nie powtarza tagów i aliasów widocznych w nagłówku, a daty pokazuje jak rozwinięty (np. „czw, 29 paź”). Wartości mają ten sam rozmiar co nazwy (także w trakcie edycji), wiersze list (tagi, aliasy, listy) tę samą wysokość co pozostałe, strony i osoby na liście to jednakowe wypełnione etykiety (stronę poznasz po ikonie), a między panelem a tekstem notatki jest więcej miejsca. Na telefonie etykiety list nie mają ×: usuwa je menu etykiety (przytrzymanie, a zwykłą pozycję listy albo alias wystarczy stuknąć — jak etykiety pod tytułem strony; oba menu są takie same), przycisk „+” nigdy nie stoi sam w wierszu, a w ciemnym motywie rozwinięty panel jest jaśniejszy od strony.
- **Pasek boczny i strony tagów** — sekcja **Ulubione** pojawia się dopiero, gdy oznaczysz gwiazdką pierwszą stronę, a **Ostatnie** pomijają stronę, która jest otwarta (zaznacza ją drzewo). Na stronie tagu **Widok tagu** to przycisk **#** obok tytułu, a **Zadania z tym tagiem** są w menu strony **⋯** (na komputerze też), więc notatka zaczyna się wyżej. Odnośniki pod stroną nie powtarzają się, gdy pokazuje je panel boczny (karta **Linki**); po jego zamknięciu albo przejściu na inną kartę wracają od razu.
- **Ustawienia** — wiersze oddzielają cienkie linie, a na telefonie ustawienia nie są w ramce (nagłówek i wiersze zaczynają się przy tej samej krawędzi). Krótki wybór i przycisk (np. **Jasne tło** albo **Wybierz…**) stoją obok opisu także na telefonie, a tylko te, które się obok nie mieszczą (np. **Motyw**, **Rozmiar tekstu**), są pod opisem na całą szerokość, z możliwie równymi opcjami — strona ustawień jest dzięki temu krótsza.
- **Kalendarz** — wybrany dzień to ciemne kółko przy numerze (jak w wyborze daty), komórki nie mają już tła weekendu ani dni innego miesiąca, a alarm w siatce nie jest pełnym bursztynowym paskiem. Ukończone wpisy nie są przekreślone, tylko szare z ptaszkiem, a anulowane przekreślone z krzyżykiem — jak w **Zadaniach**, w miesiącu, tygodniu i panelu dnia. W dniu najpierw są wpisy do zrobienia, przyciski dnia (**Otwórz dziennik**, **Dodaj zadanie**, **Dodaj przypomnienie**) to równa lista pod datą, a pusty plan dnia to krótka uwaga zamiast obrazka.
- **Import z Trilium: rysunek to jeden plik** — notatka typu *canvas* z Trilium staje się teraz jednym plikiem rysunku SVG (obraz narysowany przez Trilium ze sceną Excalidraw w środku) zamiast obrazu i osobnego pliku `.excalidraw`. Otworzysz go w edytorze rysunków i dalej rysujesz, przesuwasz i zmieniasz elementy; excalidraw.com też go otworzy, a inne programy pokażą obraz z Trilium. Obrazy wklejone do rysunku w Trilium są w nim, a nie w osobnych plikach. Zobacz [[Rysunki#Rysunki i inne programy|Rysunki i inne programy]].
- **Rysunki z Excalidraw z kształtami da się edytować** — rysunek z excalidraw.com z kształtami, strzałkami, tekstem albo wklejonymi obrazami nie jest już tylko do oglądania: Brulion rysuje go sam (gładko, tekst swoją czcionką) i możesz w nim rysować, przesuwać i zmieniać elementy. Tylko do oglądania zostają rysunki z ramkami albo osadzonymi stronami internetowymi. Zmiany z innego urządzenia przy otwartym rysunku łączą się teraz element po elemencie (przesunięte tu i tam zostaje przesunięte). Zobacz [[Rysunki#Rysunki i inne programy|Rysunki i inne programy]].
- **Szybsze otwieranie dużych notatników i mniej pamięci** — notatki indeksują się na kilku rdzeniach naraz, a gotowy indeks zostaje zapisany na urządzeniu (w danych Brulionu, nie w notatniku), więc przy kolejnym otwarciu Brulion analizuje od nowa tylko notatki zmienione od ostatniego razu (wszystkie pliki nadal czyta, żeby to sprawdzić). Notatnik z 10 000 notatek jest na komputerze w pełni zaindeksowany po niecałej sekundzie zamiast ok. 1,9 s, a indeks zajmuje o 60 % mniej pamięci (cała aplikacja: ok. 340 zamiast 510 MB). Na komputerze i telefonie wyszukiwanie jest kompletne od chwili, gdy indeks jest gotowy. Przeglądarka też zapamiętuje gotowy indeks (osobno od historii wersji i ustawień, więc gdy zabraknie jej miejsca, przepada tylko on) i przy kolejnych wizytach od razu ma pełne wyszukiwanie; przy pierwszej wizycie wyszukiwanie, jak dotąd, dobudowuje się chwilę po wczytaniu notatek. `brulion-cli` korzysta z tego samego indeksu co aplikacja. Pierwsze otwarcie po aktualizacji Brulionu buduje indeks od nowa. Zobacz [[Format plików|Format plików]].
- **Telefon: dolna nawigacja wraca po schowaniu klawiatury** — gdy schowasz klawiaturę przyciskiem Wstecz albo jej własnym klawiszem, a pisanie trwa dalej, dolny pasek z Dziennikiem, Kalendarzem i Zadaniami znów jest na ekranie, a pasek narzędzi leży tuż nad nim (tak samo narzędzia zaznaczenia bloków). Wysuwana klawiatura zakrywa nawigację i pasek wjeżdża razem z nią, bez podskoku. Dotknięcie przycisku nawigacji kończy pisanie i otwiera ten widok. Działa w aplikacji na Androida i w wersji w przeglądarce na telefonie. Zobacz [[Pierwsze kroki#Pisanie na telefonie|Pisanie na telefonie]].
- **Mniejsza aplikacja, systemowe okna wyboru plików** — wersja na Androida jest o ok. 15 MB mniejsza (do pobrania o ok. 4,6 MB mniej), wersja na Windows o ok. 7 MB (instalator o 3 MB), AppImage o ok. 4,5 MB, a wersja w przeglądarce pobiera przy pierwszej wizycie ok. 2,3 MB mniej, więc przy wolniejszym łączu otwiera się o ok. sekundę szybciej. Okna wyboru plików i folderów (import, eksport, „Obraz…”, dziennik zdarzeń, dźwięk przypomnień, folder notatnika) są wszędzie systemowe: na Androidzie, w Windows i na Linuksie z GNOME albo KDE jak dotąd, a AppImage pokazuje okno pulpitu przez xdg-desktop-portal na każdym pulpicie z portalem, także w GNOME i XFCE (bez portalu — okno Brulionu, w jego kolorach: tło, tekst i akcent, również ciemne). W przeglądarce wybierzesz kilka plików do importu albo kilka obrazów naraz; plik ponad limit (512 MB importu, 200 MB obrazu) zostaje pominięty bez wczytywania, a gdy wybrane pliki razem przekroczyłyby 1,5 GB importu albo 512 MB obrazów, dalsze nie są wczytywane (import mówi o tym jak na komputerze, pominięte obrazy są wymienione). Zobacz [[Import i eksport#Import|Import]].
- **Szybsze odświeżanie w dużych notatnikach** — po każdym zapisie Zadania, Kalendarz, przypomnienia, bloki zapytań i widżety na Androidzie przeliczają tylko zmienioną notatkę zamiast całego notatnika: w notatniku z 10 000 notatek ta praca trwa na komputerze ok. 6 ms zamiast ok. 112 ms, więc pisanie przy otwartej liście zadań albo kalendarzu już się przy zapisie nie zacina. Wyniki są dokładnie takie jak wcześniej.
- **Szybsze cofanie na długich stronach** — Ctrl+Z i Ctrl+Shift+Z nie wczytują już całej strony od nowa, tylko zmieniają bloki, których dotyczy krok: na stronie z 5000 bloków cofnięcie trwa tyle co Enter (na komputerze ok. 13 zamiast 33 ms). Zwinięte bloki, przybliżenie i otwarty edytor zostają po cofnięciu na miejscu, także gdy cofnięcie zmienia ich tekst, a wklejony tekst Markdown, szablon albo zmiana trybu notatki zajmują w historii cofania tylko zmienione bloki.
- **Płynny graf** — widok **Graf** układa się w osobnym wątku, a rysuje go karta graficzna: od pierwszej chwili można go przesuwać, powiększać i przeciągać strony, a przeciągana strona idzie za palcem bez opóźnienia. Mały graf rozwija się płynnie przez ok. sekundę, duży (notatnik z 10 000 notatek, 4000 stron w grafie) pokazuje się po ok. 0,1 s zamiast ok. 1 s, a przesuwanie i powiększanie w trakcie układania odpowiada 2–3 razy szybciej, nawet na komputerze bez karty graficznej. Na telefonie graf animuje się 60 razy na sekundę zamiast 30. Z ustawieniem **Ogranicz animacje** graf nie rozwija się na ekranie: chwilę kręci się kółko, a potem pojawia się gotowy układ. Zobacz [[Linki i odnośniki zwrotne#Graf|Graf]].

**Poprawki**
- **Wersja w przeglądarce na telefonie: pasek narzędzi leży na klawiaturze** — w Brave na Androidzie między paskiem formatowania a klawiaturą był pusty pas (Brave podaje za małą wysokość widocznej części strony, gdy chowa swój dolny pasek). Teraz przeglądarka sama zmniejsza stronę nad klawiaturą, więc pasek przylega do niej w Brave, Chrome i Firefoksie (w Chrome i Brave między nimi zostaje tylko pasek autouzupełniania samej przeglądarki), a górny pasek aplikacji nie ucieka już z ekranu po stuknięciu w blok nisko na stronie.
- **Enter w przybliżonym nagłówku albo akapicie** — w konspekcie, po „Przybliż” na nagłówku albo akapicie, Enter na końcu (albo w środku) tekstu wstawiał blok poza przybliżeniem i kursor znikał. Teraz przybliżenie się kończy, a nowy blok pojawia się pod nim z kursorem; Ctrl+Z wraca do przybliżenia. W przybliżonym punkcie listy Enter w środku tekstu przenosi resztę do nowego podpunktu, który zostaje widoczny (także gdy punkt nie miał dzieci albo był zwinięty). Cofanie i ponawianie nie zostawiają już kursora w ukrytym bloku: przybliżenie, które go nie obejmuje, się kończy, a zwinięte punkty nad nim się rozwijają. Oddalenie (strzałka albo ścieżka nad blokami) w trakcie pisania w podpunkcie zwiniętego punktu rozwija go, więc pisany blok zostaje na ekranie.
- **Telefon: szuflada bez pustych pasów** — na Androidzie szuflada (**Menu**) liczyła paski systemu dwa razy: nad nazwą notatnika był pusty pas, a pasek synchronizacji na dole był za wysoki i zasłaniał ostatnie strony drzewa (np. „Przepisy”). Teraz nazwa notatnika jest tuż pod paskiem stanu, a pasek synchronizacji tuż nad paskiem nawigacji (przyciskami albo kreską gestów), więc w drzewie mieści się kilka wierszy więcej.
- **Telefon: szuflada pokazuje otwartą stronę i nowy folder** — wiersz otwartej strony w drzewie („Pokazuj otwartą stronę”), nowego folderu i strony z „Pokaż w drzewie” lądował czasem pod paskiem synchronizacji na dole szuflady, a stuknięcie w niego otwierało Synchronizację. Teraz drzewo przewija się tak, żeby cały wiersz był widoczny — także gdy szuflada otwiera się po schowaniu klawiatury albo po zmianie rozmiaru okna — dopóki sam nie przewiniesz listy.
- **Rysik rysuje z naciskiem** — w edytorze rysunku rysik rysował tylko jak mysz: linia miała wszędzie tę samą grubość (warstwa powiadomień Brulionu zasłaniała kartkę przed rysikiem), a na Androidzie palec po rysiku dalej rysował, zamiast przesuwać kartkę. Teraz linia grubieje przy mocniejszym nacisku, a drugi koniec rysika i przycisk boczny ścierają. Zobacz [[Rysunki#Rysik, palec i mysz|Rysik, palec i mysz]].
- **Wersja w przeglądarce: drugi koniec rysika ściera** — gumka na drugim końcu rysika rysowała w przeglądarce jak pióro, zamiast ścierać.
- **Rysunki: cofnięcie po zapisie a zmiany z innego urządzenia** — zmiana cofnięta albo ponowiona (Ctrl+Z, Ctrl+Shift+Z) po zapisie rysunku liczy się teraz jak każda nowa zmiana. Łączenie z wersją z innego urządzenia (przy otwartym rysunku, **Scal rysunki** w centrum synchronizacji, Nextcloud) i wtyczka Excalidraw w Obsidianie nie biorą jej już za starszą wersję — wcześniej to, co narysowano po cofnięciu, mogło zniknąć, a cofnięta zmiana wrócić.
- **Wersja w przeglądarce: rysunek zapisuje się po ostatniej linii** — zwłaszcza w Firefoksie wszystko, co Brulion robi z opóźnieniem, potrafiło stanąć: ostatnia linia rysunku zostawała niezapisana (zapis przychodzi 1,2 s po zmianie), dopóki nie zmieniło się coś innego. Teraz takie zapisy przychodzą zawsze.

## 0.5.0 — 28 października 2026

**Nowe**
- **Rysunki w notatkach** — polecenie `/Rysunek` (na telefonie także przycisk **Rysunek** nad klawiaturą) wstawia rysunek i otwiera go do rysowania: pióro z naciskiem rysika, zakreślacz, gumka (także drugim końcem rysika), kolory i grubości, papier gładki, w linie albo w kratkę, cofanie. Gdy rysujesz rysikiem, palce tylko przesuwają i powiększają kartkę; na telefonie bez rysika rysuje palec. Rysunek to plik SVG w załącznikach: Obsidian pokazuje go jako obraz, excalidraw.com otwiera do edycji, Syncthing go synchronizuje, a zmiany z dwóch urządzeń łączą się linia po linii. Kliknięcie rysunku w notatce otwiera go ponownie. Zobacz [[Rysunki|Rysunki]].
- **Import z Microsoft To Do** — **Importuj notatki → Microsoft To Do → Zaloguj się w Microsoft**: wpisujesz kod na microsoft.com/devicelogin (także na telefonie), a Brulion pobiera wszystkie listy — każda staje się stroną z zadaniami: stan, ważność, termin, przypomnienie, powtarzanie, kategorie jako tagi, notatka, kroki, linki i pliki. Logowanie wymaga własnej, bezpłatnej rejestracji aplikacji w Microsoft Entra — przewodnik prowadzi przez nią krok po kroku. Bez niej zaimportujesz plik JSON zapisany z Graph Explorera. Zobacz [[Import i eksport#Microsoft To Do|Microsoft To Do]].
- **Menu na znacznikach i linkach** — prawy przycisk myszy albo przytrzymanie palcem otwiera menu także na 🔁 (zmiana reguły, gotowe reguły, „Nie powtarzaj”), na priorytecie (od „Najwyższy” do „Bez priorytetu”), na linku do dnia `[[2026-10-20]]` (otwórz, kopiuj, przesuń datę), na `#tagu` i na `[[linku]]` („Otwórz”, „Otwórz w panelu bocznym”, „Kopiuj link”). Menu przypomnienia ma podmenu **Powtarzanie** i **Priorytet**. Menu dat działa też w wynikach zapytań, we wstawionych blokach, w komórkach tabel, w widoku **Zadania** i w kalendarzu — zmiana trafia do notatki z zadaniem i cofniesz ją przyciskiem **Cofnij**. Zmienia się tylko ten jeden znacznik. W widoku Zadania przytrzymanie tagu otwiera teraz menu tagu (strona tagu jest w nim, a także pod Ctrl+kliknięciem). Zobacz [[Zadania|Zadania]] i [[Linki i odnośniki zwrotne|Linki i odnośniki zwrotne]].
- **Ustawienia ze skarbca Obsidiana** — folder Obsidiana otwarty jako notatnik sam przejmuje folder, nazwy plików i szablon dziennika, folder szablonów i folder załączników z ustawień Obsidiana (`.obsidian/`), dopóki notatnik nie ma własnych ustawień. **Ustawienia → Notatnik** pokazują, co przejął, a **Zapisz w notatniku** zapisuje to w `.brulion/config.json`. Zobacz [[Import i eksport#Skarbiec Obsidiana bez importu|Skarbiec Obsidiana bez importu]].
- **Zaznaczanie bloków z kilku dni dziennika** — w widoku **Dziennik** zaznaczysz bloki kilku dni naraz: Shift+kliknięciem w blok innego dnia, przeciągnięciem myszą, Shift+strzałkami za brzeg dnia albo na telefonie stuknięciem w blok innego dnia. Takie zaznaczenie kopiujesz (także jako tekst), a bloki każdego dnia trafiają do schowka po linku do tego dnia. Zobacz [[Dokument i konspekt#Zaznaczanie i kopiowanie|Zaznaczanie i kopiowanie]].
- **Zmiana nazwy na serwerze dociera jako zmiana nazwy** — folder albo strona, którym zmieniono nazwę albo które przeniesiono na innym urządzeniu albo w Nextcloudzie w przeglądarce, dostają tu tę samą nową nazwę. Notatki nie są pobierane od nowa i nie trafiają do kosza, a ich historia wersji, ulubione i zwinięte bloki idą za nimi. Stronę, której nazwę zmienisz w Brulionie, synchronizacja przenosi na serwerze jednym poleceniem, tak jak folder — także gdy zaraz potem piszesz w niej dalej. Zobacz [[Synchronizacja#Foldery|Foldery]].
- **Zdjęcia z internetu: powiększenie, wklejanie i eksport** — kliknięcie pokazanego zdjęcia otwiera je na całe okno (dopasowane albo w rzeczywistym rozmiarze). Wklejony adres obrazu („Kopiuj adres obrazu” w przeglądarce) i fragment strony ze zdjęciami Brulion proponuje od razu zapisać w notatniku. Eksport do HTML i Pandoca pyta, czy zostawić adresy zdjęć, czy dołączyć ich kopie. Zobacz [[Linki i odnośniki zwrotne#Zdjęcia z internetu|Zdjęcia z internetu]].
- **Wygląd na twoją miarę** — nowa sekcja **Ustawienia → Wygląd**: kolor akcentu (sześć gotowych albo własny — Brulion sam dba, żeby tekst w nim był czytelny), białe tło zamiast papieru i czarne tło dla ekranów OLED, czcionka interfejsu, zwarta gęstość na komputerze, a w części **Układ** — które pozycje pokazuje pasek boczny, jakie cztery przyciski ma dolna nawigacja na telefonie i czy widać przycisk szybkiej notatki. W **Ustawieniach → Edytor** dowolna zainstalowana czcionka notatek i kodu oraz odstęp między wierszami. Motyw, rozmiar tekstu i ograniczenie animacji przeszły z sekcji Ogólne do Wyglądu. Zobacz [[Pierwsze kroki#Wygląd|Wygląd]].
- **Powiadomienia Windows z przyciskami i autostart** — na Windows przypomnienia i alarmy są teraz powiadomieniami Windows z przyciskami **Drzemka** i **OK**, a kliknięcie otwiera notatkę. Alarm zostaje na ekranie i dzwoni, aż odpowiesz; dźwięk wybierzesz spośród dźwięków powiadomień Windows (także **Odtwórz próbkę**). Nowy przełącznik **Ustawienia → Aplikacja → Uruchamiaj po zalogowaniu** (i zadanie w instalatorze) uruchamia Brulion ukryty w zasobniku zaraz po zalogowaniu, żeby przypomnienia dzwoniły od początku dnia. Zobacz [[Przypomnienia i alarmy#Powiadomienia|Powiadomienia]].
- **Udostępnij → Brulion** — na Androidzie Brulion jest w menu **Udostępnij** innych aplikacji: stronę z przeglądarki, zaznaczony tekst albo pliki `.md` i `.txt` (także kilka naraz) zapiszesz w dzisiejszym dzienniku albo jako nową stronę. Przed zapisaniem tekst można poprawić, a tytuł strony zmienić; nic nie zapisuje się bez Twojej zgody i nic nie nadpisuje istniejących stron. Zobacz [[Dziennik, kalendarz i szablony|Dziennik, kalendarz i szablony]].
- **Widżety na Androidzie** — na ekranie głównym telefonu: **Zadania — Mój dzień** (zaległe i dzisiejsze zadania, w większym widżecie także jutrzejsze), **Kalendarz** (miesiąc z kropkami i agenda — najpierw zadania z godziną) i **Notatki** (dzisiejszy dziennik, szybka notatka, ulubione i ostatnie strony). Stuknięcie w zadanie otwiera notatkę na tym wierszu, a **+** dodaje zadanie bez otwierania aplikacji: dzień, godzinę i alarm wybierasz przyciskami, a zadanie trafia do dzisiejszego dziennika od razu, także przy zamkniętym Brulionie. Zobacz [[Zadania#Widżety na Androidzie|Widżety na Androidzie]].
- **„Zrobione” w powiadomieniu przypomnienia** — przypomnienie przy zadaniu ma w powiadomieniu przycisk **Zrobione** obok **Drzemka** i **OK**: oznacza zadanie jako zrobione (`[x]` z datą `✅`, zadanie cykliczne dostaje następny termin) bez otwierania notatki. Działa na Linuksie, na Windows, na Androidzie (także na ekranie alarmu i przy zamkniętej aplikacji — zmiana trafia do notatki przy następnym uruchomieniu, z datą stuknięcia) i na banerze przegapionych przypomnień. Zobacz [[Przypomnienia i alarmy#Powiadomienia|Powiadomienia]].
- **Kalendarz z ikony w zasobniku** — na komputerze ikona Brulionu obok zegara otwiera mały kalendarz, jak zegar w Windows 7 i 10: dzisiejsza data, miesiąc z kropkami i zadania i przypomnienia wybranego dnia, a do tego **Otwórz Brulion** i **Szybka notatka…**. Kliknięcie zadania pokazuje ten dzień w oknie Brulionu, a kliknięcie obok chowa kalendarz. Na Windows otwiera go samo kliknięcie ikony, na Linuksie pozycja **Kalendarz** w jej menu. Zobacz [[Dziennik, kalendarz i szablony#Kalendarz z ikony w zasobniku|Kalendarz z ikony w zasobniku]].

**Zmiany**
- **Kliknięcie ikony w zasobniku na Windows** otwiera teraz kalendarz zamiast okna. Dawne zachowanie przywrócisz w *Ustawienia → Aplikacja → Kliknięcie ikony w zasobniku → Okno*. Podwójne kliknięcie zawsze pokazuje okno.
- **Menu zdjęcia z internetu** otwierasz teraz prawym przyciskiem myszy albo przytrzymaniem palca (kliknięcie powiększa zdjęcie). W menu jest nowa pozycja **Powiększ**.
- **Szybsze kopiowanie bloków na komputerze z Linuksem** — sformatowana wersja kopii (dla poczty i edytorów dokumentów) powstaje dopiero wtedy, gdy wklejasz ją do takiego programu. Skopiowanie całej strony z 5000 bloków zajmuje teraz kilka milisekund zamiast około 40, a wklejenie do Brulionu, edytora kodu czy terminala w ogóle jej nie tworzy.

**Poprawki**
- **Enter na początku tekstu zadania** wstawia nad nim puste zadanie, tak jak w zwykłym punkcie listy. Tekst zostaje w swoim bloku razem ze statusem (zrobione zadanie nie wraca jako niezrobione) i podpunktami — wcześniej blok dzielił się za ukrytym `[ ]`, a tekst przechodził do nowego bloku. Zobacz [[Dokument i konspekt|Dokument i konspekt]].
- **Ponowienie (Ctrl+Shift+Z) nie gubi pustego akapitu** — po Enterze na początku akapitu albo nagłówka i cofnięciu ponowienie przywraca też wstawiony pusty blok, a kursor wraca do niego.
- Eksport HTML i Pandoc: zdjęcie wstawione jako `![[https://…/kot.jpg]]` było „brakującym załącznikiem” — teraz jest zdjęciem.
- Wersja w przeglądarce: zdjęcie z internetu, którego strona nie pozwala pobrać innym witrynom (CORS) albo spod `http://` w Brulionie otwartym przez `https://`, pokazuje ten powód zamiast „Brak połączenia”. Zapytania o zdjęcia nie wysyłają już nagłówków, przez które część serwerów odrzucała je w przeglądarce.
- **Pasek przewijania nie skacze** — w długich stronach, w dzienniku, w widoku **Zadania**, w agendzie kalendarza, w historii wersji i w rejestrze zdarzeń suwak paska przesuwa się tylko razem z treścią, zamiast skakać tam i z powrotem podczas przewijania. Jego położenie liczy się w blokach (w dzienniku: w dniach), więc przez bardzo długi dzień przesuwa się wolniej niż przez krótki, a zwinięte bloki się nie liczą.

## 0.4.5 — 26 października 2026

**Nowe**
- **Zdjęcia z internetu** — obraz spod adresu `https://…` w notatce, `![opis](https://example.com/kot.jpg)` albo poleceniem `/` → **Obraz z internetu…**. Brulion nic nie pobiera, dopóki nie klikniesz **Pokaż** (w **Ustawieniach → Edytor** włączysz pokazywanie bez pytania). Pobrane zdjęcie działa też bez sieci, a **Zapisz w notatniku** zapisuje jego kopię w załącznikach. Zobacz [[Linki i odnośniki zwrotne#Zdjęcia z internetu|Zdjęcia z internetu]].
- **Wersja na Windows (testowa)** — instalator albo wersja przenośna (ZIP) dla Windows 10 i 11. Przypomnienia pokazuje ikona w zasobniku systemowym.

**Poprawki**
- Synchronizacja Nextcloud na telefonie z Androidem i na Windows: gdy na innym urządzeniu zmieniła się tylko wielkość liter w nazwie folderu (`projekty` → `Projekty`), notatki z tego folderu mogły trafić do kosza. Teraz folder zmienia nazwę.
- Zapis notatki, który system na chwilę odrzucił (np. gdy plik sprawdza program antywirusowy), jest ponawiany.

## 0.4.4 — 25 października 2026

**Nowe**
- **Eksport dla programu Pandoc** — format „Pandoc Markdown (ZIP)” w widoku **Import i eksport**: jeden dokument `.md` z całym notatnikiem, folderem albo stroną i załącznikami, do których prowadzą linki. `pandoc "Notatnik.md" -o "Notatnik.docx"` w rozpakowanym folderze zrobi z niego plik Worda (także LibreOffice, PDF albo EPUB). Linki `[[…]]` i odwołania do bloków prowadzą do miejsc w dokumencie, osadzenia są wstawione, a wzory, callouty, tabele, zadania i przypisy zostają wzorami, ramkami, tabelami, polami wyboru i przypisami. Daty i przypomnienia są zapisane słowami („termin: 2026-10-20”). Zobacz [[Import i eksport#Dokument dla programu Pandoc|Import i eksport]].

## 0.4.2 — 24 października 2026

**Nowe**
- **Zmiana daty z menu** — kliknij znacznik daty (📅, ⏳, 🛫, ✅, ➕, ❌) prawym przyciskiem myszy albo przytrzymaj go palcem: „Zmień datę…” (kalendarz z godziną), „Dziś”, „Jutro”, „Dzień później”, „Tydzień później”, „Usuń datę”. Na przypomnieniu ⏰ menu ma „Zmień datę i godzinę…”, „Godzinę później”, „Jutro o tej porze”, „Tydzień później”, przełącznik „Alarm” i „Usuń przypomnienie”. Zmienia się tylko ta data — reszta wiersza zostaje bez zmian — a zmianę cofniesz `Ctrl+Z`. Zwykłe kliknięcie znacznika dalej zaczyna edycję. Działa w notatkach i w dzienniku. Zobacz [[Zadania|Zadania]] i [[Przypomnienia i alarmy|Przypomnienia i alarmy]].

## 0.4.1 — 24 października 2026

**Zmiany**
- **Usunięty widok „Zaznacz tekst”** z wersji 0.4.0 — na telefonie nie działał dobrze. Do kopiowania zaznaczaj całe bloki: przytrzymaj tekst bloku na telefonie, a na komputerze użyj Shift+strzałek, przeciągnięcia myszą albo Ctrl+klik. Fragment kilku akapitów zaznaczysz znak po znaku w trybie źródła Markdown (`Ctrl+E` albo **Więcej → Źródło Markdown**). Zobacz [[Dokument i konspekt|Dokument i konspekt]].

## 0.4.0 — 24 października 2026

**Uwaga**
- **Tagi są teraz linkami do stron** (jak w Logseq): kliknięcie `#praca` otwiera stronę „praca”, a jej odnośniki pokazują bloki z tym tagiem. Dawny widok tagu (podtagi, zadania, strony oznaczone w całości) jest pod „Widok tagu” w nagłówku strony i na liście tagów. Zmiana nazwy strony poprawia też tagi, które ją nazywają. Zobacz [[Tagi i właściwości|Tagi i właściwości]].
- **Przeniesienie albo zmiana nazwy strony może poprawić linki i tagi w innych notatkach**, żeby dalej prowadziły do tych samych plików: gdy dwie strony mają tę samą nazwę, `[[Dom]]` staje się `[[Projekty/Dom]]`, a `#dom` — `#Projekty/Dom`. Za stroną idą też filtry zapytań (`path:`, `page:`, `tag:`, `ref:`) i linki Markdown. Przed przeniesieniem widać, ile notatek się zmieni.
- **Nextcloud synchronizuje teraz także foldery** — puste foldery w obie strony, a zmiana nazwy folderu idzie na serwer jedną operacją. Puste foldery, które zostały po zmianach nazw w starszych wersjach, pojawią się raz po drugiej stronie; usuń niepotrzebne, usunięcie też się zsynchronizuje. Gdy cały notatnik leży w jednym folderze, zmienisz jego nazwę i jeszcze przed synchronizacją usuniesz albo zmienisz w nim notatkę, Brulion zapyta o potwierdzenie usunięć. Zobacz [[Synchronizacja|Synchronizacja]].
- **Na komputerze przeciąganie myszą po tekście zaznacza bloki** zamiast przewijać stronę — przewijasz kółkiem albo touchpadem (palcem na ekranie dotykowym jak dotąd).
- **Na telefonie podczas pisania chowa się dolna nawigacja**, a pasek narzędzi siedzi na klawiaturze. Na Androidzie 11–14 okno sięga teraz pod paski systemowe, jak na 15 i nowszych.

**Nowe**
- **Przenoszenie stron i folderów** — „Przenieś do…” w menu strony i folderu w drzewie (prawy przycisk myszy albo „⋯” na telefonie), w menu **Więcej**, w menu strony, na liście stron i w palecie poleceń; na komputerze także przeciągnięcie myszą na folder albo na nagłówek „Strony” (główny folder notatnika). Linki, osadzenia, odwołania do nagłówków i bloków, tagi i filtry zapytań wskazujące na przeniesione pliki są poprawiane, a przeniesienie cofniesz z komunikatu. „/” w nowej nazwie przenosi stronę (np. `Archiwum/Dom`). Zobacz [[Pierwsze kroki|Pierwsze kroki]].
- **Nowe foldery wszędzie** — „Nowy folder” w menu „+” przy nagłówku „Strony” (także w głównym folderze), w palecie poleceń i w oknie przenoszenia. Nowa strona trafia od razu do folderu otwartej strony; w oknie nowej strony możesz to zmienić.
- **Drzewo folderów** pokazuje otwartą stronę, sortuje po polsku (liczby według wartości), ma folder dziennika na górze z czytelnymi datami i pamięta rozwinięte foldery także po zmianie nazwy. „Wszystkie strony” przeglądają foldery po kolei („Z podfolderami”).
- **Kopiowanie odnośnika do punktu, nagłówka i strony** — menu bloku → „Kopiuj odnośnik”: `((id))`, `[[Strona#^id]]`, `[[Strona#Nagłówek]]` albo osadzenie. Menu bloku otworzysz prawym przyciskiem myszy na każdym bloku (także akapicie i nagłówku), a na telefonie przyciskiem „Więcej” na pasku nad klawiaturą; `Ctrl+Shift+C` kopiuje `((id))`, są też polecenia w palecie. Kliknięty odnośnik przewija do celu i go podświetla. Zobacz [[Linki i odnośniki zwrotne|Linki i odnośniki zwrotne]].
- **Zaznaczanie i kopiowanie grup bloków** — Shift+strzałki, przeciągnięcie myszą, Shift+klik i Ctrl+klik (pojedyncze punkty), a na telefonie przytrzymanie tekstu bloku: uchwyty, tryb „Pojedynczo” i pasek zaznaczenia. Kopiuj, Wytnij, Usuń, Kopiuj jako tekst, wcięcia i przenoszenie całych bloków z ich punktami; tekst z innych aplikacji (HTML) wkleja się jako Markdown. Zobacz [[Dokument i konspekt|Dokument i konspekt]].
- **„Zaznacz tekst”** — cała strona jako jeden tekst do zaznaczania znak po znaku przez akapity (na Androidzie systemowymi uchwytami); w menu strony, w **Więcej** i w palecie poleceń.
- **Pasek narzędzi zawsze przy klawiaturze** (telefon) — w dzienniku, na stronie, w komórkach tabeli i w trybie źródła; podąża za wysuwaną klawiaturą. Okna, menu i komunikaty nie chowają się pod klawiaturą ani nie zasłaniają pisanej linii.
- **Wiersz poleceń dla agentów AI** — `brulion-cli` czyta i zapisuje notatki, dziennik, zadania, przypomnienia z polskimi datami („jutro 9:00”), zapytania, tagi i odnośniki, przenosi strony; wyniki w JSON. `brulion-cli mcp` to serwer MCP dla agentów, a po włączeniu w ustawieniach (*Aplikacja → Dla programistów*) agent może też sterować otwartą aplikacją (`brulion-cli app …`). Zobacz [[Wiersz poleceń i agenci AI|Wiersz poleceń i agenci AI]].

**Zmiany**
- `#` podpowiada tagi i strony, a filtr `ref:` w zapytaniach obejmuje też tagi. Zobacz [[Zapytania|Zapytania]].
- Odnośniki strony pokazują bloki z jej tagiem; strona, której jeszcze nie ma, pokazuje, co już do niej prowadzi.
- Zmiana nazwy albo przeniesienie folderu dziennika, szablonów, załączników albo nowych stron aktualizuje ustawienia notatnika.
- Linia dopisana przez inny program (np. agenta albo synchronizację) obok miejsca, w którym piszesz, scala się bez konfliktu.
- Notatkę dziennika zmienisz albo przeniesiesz jak plik (w drzewie, na liście stron, `F2`); widok dziennika według daty tych poleceń nie ma.

**Poprawki**
- Edytor nie przeskakuje na górę strony, gdy nagłówek strony zmieni wysokość, np. po zwężeniu okna.
- Wyniki zapytań nie nachodzą na tekst pod nimi, znacznik „dziś” w kalendarzach przechodzi o północy, okno przypomnienia zmienia język razem z aplikacją, a wyniki obliczeń idą za zawijanym tekstem.
- Android: pierwsza pozycja wysokiego menu nie chowa się pod paskiem stanu, a słowo dopiero pisane na klawiaturze (Gboard) liczy się w oknach nowej strony, folderu, szybkiej notatki i zmiany nazwy.
- Usunięty albo przemianowany pusty folder od razu znika z drzewa; nazwy nowych folderów są oczyszczane jak nazwy stron, a nazwa, przez którą folder byłby ukryty, jest odrzucana.
- Pisanie nie gubi klawiatury, gdy plik zmieni się z zewnątrz.
- Odnośnik do bloku, w którym jest Markdown, pokazuje sam tekst bloku.

## 0.3.7 — 22 października 2026

**Nowe**
- **Lista zmian** — ta strona: wszystkie zmiany Brulionu od pierwszej wersji, od najnowszej, z uwagami, gdy trzeba coś zrobić samemu. Link do niej jest w [[Spis treści|Spisie treści]].

## 0.3.6 — 22 października 2026

**Uwaga**
- Wzory zapisane od 0.3.3 jako `\(…\)` albo `\[…\]` pokazują się teraz jako zwykły tekst w nawiasach — zamień je na `$…$` i `$$…$$`.
- Wywołanie funkcji z przecinkiem, który może być i dziesiętny, i rozdzielać argumenty (np. `round(2,5)`), daje teraz błąd — dopisz średnik albo użyj kropki.
- Jeśli dwa notatniki na tym urządzeniu synchronizują się z jednym folderem Nextcloud (mogły to ustawić wersje 0.3.1–0.3.5), żaden z nich się nie synchronizuje, także po „Synchronizuj teraz”. Stan synchronizacji na dole paska bocznego mówi, z którym notatnikiem dzielą folder; w centrum synchronizacji wybierz „Wybierz inny folder” i podaj nowy folder dla jednego z nich.
- Po „Wyloguj” włącz synchronizację Nextcloud w każdym notatniku osobno.
- Jeśli w 0.3.0 otwierałeś dokumentację przy włączonym Nextcloudzie, jej strony mogły trafić do Twojego notatnika. Znajdziesz je w widoku **Tagi** pod tagiem `dokumentacja` i możesz je bezpiecznie usunąć — zobacz [[Synchronizacja|Synchronizacja]].

**Nowe**
- **Menu statusu zadania** — kliknij pole wyboru zadania prawym przyciskiem myszy albo przytrzymaj je palcem i wybierz: Do zrobienia, W toku, Zrobione, Oczekujące, Anulowane albo Bez statusu (zadanie staje się wtedy zwykłym punktem). Działa wszędzie, gdzie widać pole zadania: w notatce i dzienniku, w wynikach zapytań, we wstawionych blokach, w odnośnikach zwrotnych, na stronach tagów, w kalendarzu i w widoku Zadania. Zwykłe kliknięcie nadal odhacza zadanie. Zobacz [[Zadania|Zadania]].
- **Ctrl+Shift+Enter** otwiera to samo menu w edytorze, a na telefonie — przytrzymanie przycisku **Zadanie** na pasku nad klawiaturą.
- **Status poleceniem `/`** — „Zadanie: do zrobienia”, „Zadanie: w toku”, „Zadanie: zrobione”, „Zadanie: oczekujące”, „Zadanie: anulowane” i „Zadanie: bez statusu”. Wystarczą też słowa takie jak `/czeka`, `/odłożone`, `/bez`, `/todo` czy `/done`.
- **Dokumentacja aktualizuje się razem z aplikacją** — dochodzą nowe strony, te, których nie zmieniałeś, dostają nową wersję (poprzednia zostaje w historii strony), a niezmienione strony, których nowa wersja już nie ma, trafiają do kosza. Strony, które zmieniłeś albo usunąłeś, zostają takie, jak je zostawiłeś. Dotąd dokumentacja założona w starszej wersji nie dostawała nowych stron ani poprawek — na przykład strony [[Wzory matematyczne|Wzory matematyczne]] z 0.3.3.
- **Linux: aktualizacja AppImage** — wydania mają pliki `.zsync`, więc AppImage (także z wcześniejszych wersji) zaktualizujesz przez AppImageUpdate, Gear Lever albo AppImageLauncher.

**Zmiany**
- **Kiedy dolar zaczyna wzór** — tuż przed otwierającym `$` i tuż po zamykającym nie może stać litera ani cyfra, a `$` po spacji niczego nie zamyka. Dzięki temu `Netflix 15$, Spotify 10$`, `10$/h` czy `$PATH:$HOME` zostają zwykłym tekstem i nie połykają linków ani przypomnień. Wzór w tekście nie przechodzi przez pustą linię, a samotny `$$` albo niezamknięty `$` nie ukrywa już dalszych wzorów. Zobacz [[Wzory matematyczne|Wzory matematyczne]].
- **Ukośnik i nawias to zwykły nawias** — `\(` i `\[` znów pokazują nawias, jak w Obsidianie i jak zapisują je importy z innych programów; w 0.3.3–0.3.5 nawiasy znikały, a tekst między nimi stawał się wzorem. Wzory to `$…$`, `$$…$$` i blok `math`.
- **Wzór między liniami `$$`** — gdy każdy `$$` stoi w osobnej linii, wszystkie linie między nimi należą do jednego wzoru, także te zaczynające się od `+`, `-`, `>` albo `1.` — nie rozpadają się na listę ani cytat, również w punkcie konspektu. Pusta linia przerywa taki wzór.
- **Co we wzorze, to wzór** — tag, link, termin zadania czy przypomnienie wpisane wewnątrz wzoru nie trafiają już do tagów, odnośników ani kalendarza, a takie przypomnienie nie dzwoni (edytor i tak pokazywał je jako część wzoru). Identyfikator bloku (`^id`, `id::`) i `collapsed::` działają zawsze.
- **Dolary w imporcie** — import tekstu z HTML, Evernote, Google Keep, baz Notion, Trilium i kalendarzy dopisuje ukośnik przed `$` tam, gdzie dwa dolary utworzyłyby wzór: `Cena $10, Netflix 15$` zapisze się jako `Cena \$10, Netflix 15$`. Dolary bez pary, kod, adresy i wartości właściwości zostają bez zmian. Zobacz [[Import i eksport|Import i eksport]].
- **Przecinek dziesiętny w funkcjach** — w wywołaniu bez średnika przecinek między cyframi jest dziesiętny, gdy tylko to odczytanie pasuje do funkcji: `sqrt(2,25)` daje 1,5 (dotąd błąd). Gdy pasują oba odczytania, jak w `round(2,5)` czy `zaokr(netto * 1,23)`, Brulion pokazuje błąd zamiast zgadywać (dotąd `round(2,5)` dawało po cichu 2). Zobacz [[Obliczenia|Obliczenia]].
- **Tekst obrazu tylko do odczytu** — „Pokaż jako tekst” pokazuje plik bez możliwości edycji (dotąd przypadkowo wpisany znak zapisywał się w miejsce obrazu), z dużego pliku tylko pierwsze 200 KB, i od razu widać w nim zmiany pliku na dysku, np. z synchronizacji. Ctrl+E przełącza między obrazem a tekstem w obie strony, a menu **Więcej** przy obrazie ma „Pokaż jako tekst” i „Pokaż obraz” zamiast zmiany trybu notatki.
- **Nextcloud: własny folder dla każdego notatnika** — Brulion proponuje folder na serwerze osobno dla każdego notatnika: przy pierwszym koncie „Notatki”, dla kolejnych notatników ich nazwę (np. „Praca”, a gdy jest zajęta — „Praca 2”). Folderu, z którym synchronizuje się już inny notatnik na tym urządzeniu (ani folderu w nim albo nad nim), nie zapiszesz — Brulion powie, który to notatnik. Dotąd każdy notatnik dostawał propozycję „Brulion”. Zobacz [[Synchronizacja|Synchronizacja]].
- **Nextcloud: „Wyloguj”** wyłącza synchronizację we wszystkich notatnikach na tym urządzeniu, bo hasło aplikacji jest wspólne, a zapisanie innego serwera albo użytkownika wyłącza ją w pozostałych notatnikach. Dotąd inne notatniki mogły same zacząć wysyłać notatki na nowe konto.

**Poprawki**
- **Bezpieczeństwo wzorów** — zsynchronizowana albo zaimportowana notatka nie może już przez wzór z `\left<` … `\right>` wstawić własnego HTML (zdalnego obrazka wczytywanego bez kliknięcia, skryptu w eksporcie HTML). Interfejs Brulionu w ogóle nie wczytuje niczego z sieci; synchronizacja działa jak dotąd.
- **Stabilność wzorów** — bardzo głęboko zagnieżdżony wzór nie wywraca już aplikacji (część głębsza niż 48 poziomów pokazuje się jako źródło), a notatka z setkami tysięcy niezamkniętych `\sqrt[` nie zamraża jej na wiele sekund.
- **Rysowanie wzorów** — poprawnie wychodzą `\left\{`, `\big\{` i `\left\|` (zbiory, funkcje określone przedziałami), `\bigcup`, `\bigcap` i podobne, `\limits`, `\nolimits` i `\displaystyle`, emoji albo `𝔸` w indeksie czy potędze, `\&` i nawiasy klamrowe w komórkach macierzy oraz macierz w macierzy. `\text{…}` pokazuje `\&`, `\%` i `\$` jako same znaki.
- **Eksport HTML** pokazuje jako wzór także blok `math`, który jest punktem konspektu albo dziennika (tak zapisuje go `/Wzór matematyczny` w konspekcie); inne bloki kodu w punktach listy wychodzą jako kod.
- **Import z Trilium** — wzór, który w akapicie odczytałby się inaczej niż w Trilium (np. przez `$` w tekście obok), zostaje kodem ze źródłem LaTeX, jak przed 0.3.3, a słowo z krzyżykiem (np. `#pilne`) w tekście obok dolarów nie staje się już przypadkiem tagiem.
- **Przeglądarka: emoji zamiast pustych kwadratów** — dzwonki przypomnień i alarmów (`⏰`, `🔔`), znaczniki zadań i inne emoji rysuje teraz własna czcionka zapasowa Brulionu (Noto Emoji i Noto Sans Math, licencja SIL OFL 1.1): jednokolorowo, w kolorze tekstu. Działa też dla dłoni z odcieniem skóry z klawiatury telefonu i dla symboli wśród tekstu pisanego cyrylicą czy po grecku.
- **Linux: emoji i symbole** — bez czcionki z emoji Brulion używa tych samych czcionek zapasowych, a symbol osadzenia bloku ⧉ i rzadkie symbole matematyczne rysuje nimi także obok kolorowej czcionki emoji.
- **Bloki kodu (błąd z 0.3.5)** — zmiana w bloku kodu, pod którym jest identyfikator `^id` (dopisywany przez „Kopiuj odwołanie do bloku” i `((`), właściwość `id::` albo dalszy tekst tego samego punktu, nie zamienia już po zapisie reszty strony (albo dzieci punktu) w kod. Linia `` ``` `` wpisana w niezamkniętym bloku kodu znów go zamyka.
- **Kod zaczęty w akapicie** — linia `` ``` `` wpisana w akapicie albo punkcie listy i wklejony kod bez zamknięcia dostają linię zamykającą, a sama linia otwierająca (np. `` ```js ``) zamyka się, gdy przejdziesz do innego bloku. Kod nie zabiera więc kolejnych bloków razem z ich zadaniami i przypomnieniami. Enter i wklejanie między tymi liniami działają jak w bloku kodu. Zobacz [[Dokument i konspekt|Dokument i konspekt]].
- Enter na końcu zadania, którego tekst zaczyna się od `` ```js ``, zaczyna kolejne zadanie zamiast wstawiać do niego blok kodu.
- Zadanie, którego tekst zaczyna się od kodu w linii, pokazuje się w widoku Zadania w całości, a import z Logseq nie gubi tego kodu.
- **Dokumentacja** — na Androidzie jej otwarcie nie wyłącza już alarmów i przypomnień Twojego notatnika. Po ponownym uruchomieniu otwiera się Twój notatnik, a nie dokumentacja; szybka notatka trafia do Twojego notatnika, a dotknięcie przypomnienia podczas czytania otwiera notatkę w Twoim notatniku. Dokumentacja znika też z listy ostatnich notatników. Zobacz [[Przypomnienia i alarmy|Przypomnienia i alarmy]].
- Powrót do notatnika, którego folder zniknął (usunięty, przeniesiony, na odłączonej karcie), przez Ctrl+Shift+B albo menu „Przełącz notatnik” nie tworzy już w jego miejscu pustego notatnika: Brulion ostrzega, że folder jest niedostępny, i usuwa go z listy ostatnich.
- **Nextcloud: ustawienia z 0.3.0** trafiają do notatnika, który był wtedy synchronizowany. Od 0.3.1 przejmował je pierwszy otwarty notatnik — także inny, np. gdy synchronizowany leżał na niepodłączonej karcie — i to on synchronizował się ze starym folderem. Notatnik, który tak stracił ustawienia, po ponownym włączeniu synchronizacji wraca do swojego folderu.
- **Nextcloud: jeden folder, jedna synchronizacja** — ten sam folder notatnika otwarty inną ścieżką (np. na Androidzie `/sdcard/…` i `/storage/emulated/0/…`) ma jedno ustawienie synchronizacji; dotąd włączenie jej przez drugą ścieżkę mogło połączyć notatnik z innym folderem na serwerze.
- **Obrazy** — pod otwartym obrazem widać notatki, które go osadzają albo do niego linkują; zakładka Linki w panelu bocznym znów je pokazuje (od 0.3.4 była przy obrazie pusta). Mały obraz nie jest rozciągany przy dopasowaniu do widoku. Formaty, których urządzenie nie odczyta (WebP i AVIF na Androidzie, w przeglądarce i w pakiecie dla NixOS), są nazwane zamiast błędu wczytywania — także w obrazie osadzonym w notatce. W wąskim widoku przycisk rozmiaru jest ikoną lupy, więc widać nazwę pliku.
- **Zegar** — przeciąganie wskazówki działa także wtedy, gdy zaczniesz od liczby (np. od zaznaczonej wartości), a dotknięcie środka tarczy nie przełącza już na minuty. Na telefonie trzymanym poziomo tarcza się zmniejsza, a pola godzin i minut stają obok niej, więc cały zegar widać bez przewijania. Obramowanie fokusu pokazuje się tylko przy obsłudze klawiaturą.
- Po wybraniu domyślnej godziny przypomnień na zegarze (*Ustawienia → Notatnik*) godzina zmieniona na innym urządzeniu od razu się pokazuje, a wyjście z pola nie zapisuje już starej wartości.
- **Tryb źródła na telefonie** — tekst przewijasz palcem, dotknięcie stawia kursor, a przytrzymanie zaznacza słowo; dotąd tekstu nie dało się przewinąć dalej niż pierwszy ekran.
- Nazwy folderów, notatników i stron w menu i w ścieżce nawigacji pokazują się dokładnie tak, jak są zapisane — nazwa wyglądająca jak znaczniki HTML (np. z synchronizacji albo importu) nie zmienia już wyglądu.
- **Przeglądarka** — strona powitalna przykładowego notatnika odsyła do stron dokumentacji w repozytorium projektu, a nie do notatnika dokumentacji, którego w przeglądarce nie ma.
- Wersja w przeglądarce i uruchamiana przez `nix run github:janusz-bit/brulion` pokazuje właściwy numer wersji (po wydaniu 0.3.5 pokazywała jeszcze 0.3.4).
- **Strony dokumentacji** poprawione tam, gdzie nie zgadzały się z aplikacją — m.in. domyślną godzinę przypomnień ustawiasz w *Ustawienia → Notatnik*, a Ctrl+Enter po „zrobione” wraca do braku statusu. Strona [[Przypomnienia i alarmy|Przypomnienia i alarmy]] wyjaśnia, który notatnik przypomina, a [[Spis treści|Spis treści]] — jak aktualizuje się dokumentacja.

## 0.3.5 — 21 października 2026

**Nowe**
- **Godzina na zegarze** — godzinę w oknie przypomnienia, w oknie dodawania w kalendarzu i domyślną godzinę przypomnień w ustawieniach wybierasz na okrągłym zegarze, jak w Androidzie: godziny 00–11 na zewnętrznym pierścieniu, 12–23 na wewnętrznym, minuty opisane co pięć, a dokładną minutę ustawisz dotknięciem albo przeciągnięciem po tarczy. Zegar obsługuje też klawiaturę, a godzinę nadal możesz wpisać ręcznie.

**Zmiany**
- **Bloki kodu** — linia `` ``` `` wpisana albo wklejona w bloku kodu zostaje jego treścią: Brulion sam wydłuża ukryte ogrodzenie bloku. Enter otwiera blok kodu także po linii z dłuższym ogrodzeniem i z dowolną nazwą języka, a osadzony blok kodu pokazuje sam kod, bez linii ogrodzenia.

## 0.3.4 — 20 października 2026

**Nowe**
- **Obrazy jako zdjęcia** — kliknięcie osadzonego obrazu albo linku do pliku obrazu pokazuje samo zdjęcie, dopasowane do widoku. Kliknięcie na nim (albo przycisk „Pokaż naturalny rozmiar”) pokazuje naturalną wielkość, którą przesuwasz, przeciągając; „Dopasuj do widoku” wraca.

**Zmiany**
- Plik obrazu nie jest już wczytywany do edytora jako tekst — wychodziły z tego nieczytelne znaki. Ten starszy widok otwiera „Pokaż jako tekst” w pasku obrazu albo Ctrl+E, a „Pokaż obraz” w menu strony wraca do zdjęcia.

## 0.3.3 — 20 października 2026

**Nowe**
- **Wzory matematyczne** — LaTeX w notatce Brulion od razu rysuje jako czytelny wzór, bez internetu i bez uruchamiania kodu: w tekście między `$…$`, w osobnej linii między `$$…$$` albo w bloku `math` (także `latex` i `tex`), który edytujesz w miejscu i wstawiasz poleceniem `/Wzór matematyczny`. Brulion rozumie greckie litery, indeksy i potęgi, ułamki, pierwiastki, macierze, układy równań (`cases`) i wyrównanie (`aligned`); `\$` to sam znak dolara. Plik zachowuje źródło LaTeX, a eksport HTML pokazuje gotowe wzory. W 0.3.3–0.3.5 wzorami były też `\(…\)` i `\[…\]` — od 0.3.6 to znów zwykłe nawiasy.
- **Import z Trilium** przenosi wzory jako wzory, a nie jako kod.
- **Dokumentacja** — nowa strona [[Wzory matematyczne|Wzory matematyczne]] z żywymi przykładami. Do dokumentacji założonej we wcześniejszej wersji trafiła dopiero w 0.3.6.

## 0.3.2 — 20 października 2026

**Poprawki**
- Menu „Przełącz notatnik” otwiera wybrany notatnik albo dokumentację pierwszym kliknięciem — dotąd pierwsze kliknięcie nic nie robiło.

## 0.3.1 — 19 października 2026

**Zmiany**
- **Nextcloud w każdym notatniku osobno** — włączenie synchronizacji i folder na serwerze należą teraz do notatnika, a serwer i konto zostają wspólne. Inny notatnik, także dokumentacja, startuje bez synchronizacji. Dotychczasowe ustawienie przejmuje pierwszy notatnik otwarty po aktualizacji (poza dokumentacją i przykładowym notatnikiem).

**Poprawki**
- Notatki nie przechodzą już między notatnikami. W 0.3.0 synchronizacja Nextcloud była wspólna dla wszystkich notatników, więc po przełączeniu notatnika (np. do dokumentacji) ten sam folder na serwerze synchronizował się z drugim notatnikiem i notatki jednego trafiały do drugiego.

## 0.3.0 — 19 października 2026

**Nowe**
- **Dokumentacja napisana w Brulionie** — osobny notatnik „Dokumentacja Brulionu”: 14 stron z żywymi przykładami (tryby, linki, tagi, zadania, przypomnienia, obliczenia, zapytania, dziennik i szablony, synchronizacja, import i eksport, skróty, format plików). Powstaje przy pierwszym otwarciu i możesz go dowolnie edytować. Zacznij od [[Spis treści|Spisu treści]]. W przeglądarce, która ma jeden notatnik, dokumentacji nie ma.
- **Szybkie przełączanie notatników** — przycisk „Przełącz notatnik” obok nazwy notatnika w pasku bocznym otwiera menu z ostatnimi notatnikami, dokumentacją i pozycją „Otwórz inny notatnik…”.
- **Ctrl+Shift+B** przenosi do dokumentacji i z powrotem do poprzedniego notatnika; to samo polecenie znajdziesz w palecie poleceń (Ctrl+K).

## 0.2.1 — 19 października 2026

**Nowe**
- **Rejestr zdarzeń** pokazuje, co robiły aplikacja i synchronizacja, także podczas poprzednich uruchomień. Otwierasz go z *Ustawienia → Aplikacja → Rejestr zdarzeń*, z *Ustawienia → Synchronizacja*, z centrum synchronizacji albo wpisując „rejestr” w palecie poleceń (Ctrl+K). Wpisy możesz filtrować (np. Synchronizacja, Sieć, Notatnik, same ostrzeżenia i błędy) i przeszukiwać, także bez polskich znaków.
- **Rejestr łatwo wysłać**, gdy coś nie działa. **Kopiuj** działa wszędzie, na Androidzie są też **Udostępnij** i **Zapisz w Pobranych**, na komputerze **Zapisz jako…** i **Otwórz folder**, a w przeglądarce **Pobierz**. Hasła, hasła aplikacji, tokeny i ciasteczka Brulion usuwa, zanim cokolwiek trafi do rejestru; treści notatek rejestr nie zawiera (nazwy notatek i adres serwera mogą się w nim pojawić). Rejestr zostaje na urządzeniu, dopóki sam go nie udostępnisz, a w przeglądarce obejmuje tylko bieżącą sesję.
- **Szczegółowy rejestr** (przełącznik w *Ustawienia → Aplikacja*) zapisuje też każde żądanie do serwera. Gdy synchronizacja sprawia kłopot, włącz go, powtórz synchronizację i dopiero wtedy wyślij rejestr.
- **Postęp synchronizacji na żywo** w centrum synchronizacji: etap (np. „Sprawdzanie plików na serwerze… folder 12 z ok. 40”), przesyłane pliki i czas trwania, a przycisk **Zatrzymaj** przerywa synchronizację.
- **Historia synchronizacji** — ostatnie 20 przebiegów na tym urządzeniu: kiedy i dlaczego się zaczęły, ile trwały, co przesłały i jakie były błędy (opisane po polsku). **Szczegóły** pokazują, na co poszedł czas, ile było zapytań do serwera i których plików nie udało się zsynchronizować. Przebiegi, które czekają na Ciebie (konflikt do scalenia, wstrzymane masowe usuwanie), są wyróżnione.

**Zmiany**
- NixOS: instalacja z flake’a (`nix build`, `nix run`, `programs.brulion`) nie kompiluje już i nie uruchamia testów, więc trwa krócej.

**Poprawki**
- **Synchronizacja nie trwa bez końca** — gdy serwer Nextcloud przestaje odpowiadać, po ok. 20 s pojawia się ostrzeżenie, a po 3 minutach bez postępu przebieg kończy się błędem z podanym powodem. Brulion sam ponawia synchronizację: widzisz, kiedy będzie kolejna próba, i przycisk **Spróbuj teraz**.

## 0.2.0 — 18 października 2026

**Nowe**
- **Import z Trilium Notes** — eksport ZIP („Ta notatka i wszystkie jej elementy podrzędne”, w formacie HTML albo Markdown) z Trilium 0.10x, TriliumNext 0.9x i zadam/trilium 0.6x. Drzewo notatek staje się stronami i folderami, notatki dnia trafiają do dziennika, etykiety stają się tagami i właściwościami, relacje linkami, a obrazy i pliki załącznikami. Zobacz [[Import i eksport|Import i eksport]].
- Dla programistów: APK na Androida zbudujesz przez Nix: `nix build github:janusz-bit/brulion/v0.2.0#brulion-android`.

**Zmiany**
- **Szybszy start** — przy notatniku z 10 000 notatek okno pojawia się na komputerze po ok. 0,2 s zamiast 0,45 s, a na słabszym urządzeniu po 0,5 s zamiast 2,3 s; treść dziennika też pojawia się wcześniej. W przeglądarkach opartych na Chromium ponowne otwarcie Brulionu jest o mniej więcej jedną czwartą szybsze, bo przeglądarka zapamiętuje skompilowany kod aplikacji.
- **Duże notatki nie zamrażają aplikacji** — po starcie i po każdym autozapisie bardzo dużej notatki (od ok. 200 KB) Brulion przestawał reagować: na komputerze na 0,9–1,6 s, na słabszym urządzeniu nawet na kilkanaście sekund. Teraz to najwyżej ułamek sekundy. Wyszukiwanie w dużych notatkach też jest szybsze.
- **Szybsze widoki i pisanie** — widok Zadania otwiera się dwa razy szybciej, Kalendarz i Agenda o 10–30 % szybciej, a graf na słabszym urządzeniu układa się w 2,6 s zamiast ponad 40 s. Na bardzo długich stronach (tysiące bloków) znaki pojawiają się na słabszym urządzeniu mniej więcej dwa razy szybciej. Podpowiedzi bloków po `((` i stron po `[[` też są szybsze.
- **Szybszy import długich list z HTML** (np. z Evernote albo Notion) — 20 000 punktów wczytuje się w 0,2 s zamiast 13 s.
- **Mniejsze pliki do pobrania** — APK na Androida jest mniejszy (87,1 → 84,9 MB), choć teraz zawiera OpenSSL, a plik aplikacji w przeglądarce — o ponad pół megabajta.
- **Zapytania na ekranie dotykowym** — blok zapytania pokazuje najpierw 20 wyników zamiast 50 (przy pracy myszą nadal 50); resztę dodaje przycisk **Pokaż jeszcze**.
- **Tabele** — przy pracy myszą przyciski **Wiersz** i **Kolumna** pod tabelą pojawiają się po zaznaczeniu tabeli albo w trakcie edycji komórki, a nie po samym najechaniu kursorem, więc tabela nie rośnie pod kursorem podczas przewijania. Na ekranie dotykowym przyciski są widoczne zawsze.

**Poprawki**
- **Android: HTTPS i Nextcloud działają** — w aplikacji brakowało OpenSSL, więc każde połączenie HTTPS kończyło się błędem „TLS initialization failed”, a test połączenia zgłaszał niezaufany certyfikat nawet przy poprawnym serwerze. Teraz APK zawiera OpenSSL 3, a Brulion ufa też certyfikatom CA zainstalowanym przez Ciebie w telefonie, więc własny serwer Nextcloud z własnym CA działa jak na komputerze.
- **Przewijanie bez skoków** — długi dziennik, duże strony i widok Zadania nie szarpią, a treść nie przeskakuje (wcześniej nawet o ponad 1500 px). Na Androidzie przewijanie rzutem palca startuje z prędkością palca (wcześniej ok. 0,7 tej prędkości), a złapanie trwającego rzutu nie szarpie.
- **Android: wpisane daty i godziny są przyjmowane** — data wpisana na klawiaturze dotykowej w oknie przypomnienia albo daty przepadała, a godzina liczyła się tylko wtedy, gdy stuknięcie gdzie indziej przeniosło fokus. Teraz wpis zatwierdzają Enter, wyjście z pola, schowanie klawiatury i przycisk **Zapisz**; tak samo działają okna terminu i powtarzania. Klawisz akcji na klawiaturze to teraz „Gotowe” zamiast „Dalej”.
- **Android: eksport podpowiada nazwę pliku** — systemowe okno zapisu otwierało się z pustą nazwą, a teraz proponuje np. `Brulion-2026-10-18.zip` w folderze Pobrane.
- **Przeglądarka: indeksowanie nie staje w połowie** — indeks notatek zatrzymywał się, dopóki nie poruszyłeś myszą; teraz kończy się sam.
- **Import: bezpieczne nazwy stron** (we wszystkich formatach) — nazwy zastrzeżone w Windows (`CON`, `NUL`…) dostają `_`, więc taki notatnik zsynchronizuje się także z Windows, a niewidoczne znaki zmieniające kierunek tekstu znikają z nazw plików.

## 0.1.1 — 16 października 2026

**Nowe**
- **Dźwięk przypomnień i alarmów** — w *Ustawienia → Przypomnienia* wybierasz osobno **Dźwięk przypomnień** i **Dźwięk alarmów**: Domyślny, Dzwonek albo Cisza; **Odtwórz próbkę** pozwala go posłuchać. To ustawienie dotyczy tylko tego urządzenia.
- **Dźwięk na Androidzie** — **Wybierz dzwonek…** otwiera systemową listę dzwonków (także tych, które dodałeś sam); jest też tryb Wibracja i przycisk **Ustawienia powiadomień systemowych**.
- **Dźwięk na Linuksie** — dźwięk z motywu dźwiękowego pulpitu albo własny plik `.oga`, `.ogg` lub `.wav`; odtwarza go usługa powiadomień pulpitu (np. w GNOME albo KDE Plasma).
- **Dźwięk w przeglądarce** — do wyboru Domyślny albo Cisza; alarm z dźwiękiem domyślnym pika przez kilka sekund, gdy karta Brulionu jest otwarta.
- **Import notatek łatwiej znaleźć** — **Importuj notatki** jest w menu **Więcej** (⋮) i w szufladzie na telefonie; nowy notatnik ma przycisk importu pod pustym dziennikiem, a ekran powitalny — kartę „Notatki w innej aplikacji?”.
- **Android: import z telefonu** — **Wybierz pliki…** (przytrzymanie palca zaznacza kilka plików), **Wybierz folder…** (np. cały skarbiec Obsidiana albo graf Logseq) albo wpisana ścieżka. Format Brulion rozpoznaje sam, po zawartości plików, a duży folder ani pliki z Dysku Google nie zawieszają aplikacji.

**Zmiany**
- Pusty folder w drzewie stron na pasku bocznym po rozwinięciu pokazuje napis „Pusty folder”.

**Poprawki**
- **Android: stuknięcie robi to, co powinno** — stuknięcie palcem w pozycję szuflady, listy Wszystkie strony, ulubionych lub widoku Zadania albo w punkt bloku otwierało menu kontekstowe, więc strona, folder ani zadanie się nie otwierały. Teraz menu kontekstowe otwiera przytrzymanie palca (albo prawy przycisk myszy).

## 0.1.0 — 15 października 2026

Pierwsze wydanie Brulionu — na Androida, Linuksa i do przeglądarki. Od początku umie:

- **Dwa tryby notatki** — konspekt z blokami, wcięciami, zwijaniem i przybliżaniem (jak w Logseq) albo dokument z ciągłym tekstem i podglądem na żywo (jak w Obsidianie). Tryb wybierasz przy tworzeniu strony i zmieniasz w każdej chwili — zobacz [[Dokument i konspekt|Dokument i konspekt]].
- **Dziennik** ze stroną na każdy dzień i szablony — zobacz [[Dziennik, kalendarz i szablony|Dziennik, kalendarz i szablony]].
- **Linki** między stronami, odwołania do bloków, odnośniki zwrotne i graf powiązań, a do tego tagi i właściwości — zobacz [[Linki i odnośniki zwrotne|Linki i odnośniki zwrotne]] oraz [[Tagi i właściwości|Tagi i właściwości]].
- **Wyszukiwanie** w treści wszystkich notatek (także bez polskich znaków) i szybkie przechodzenie do stron.
- **Zadania** zgodne z wtyczką Obsidian Tasks: terminy, priorytety, powtarzanie, widok Zadania i kalendarz (miesiąc, tydzień, agenda) — zobacz [[Zadania|Zadania]].
- **Przypomnienia i alarmy** (`⏰` i `⏰!`) — na Androidzie działają także przy zamkniętej aplikacji i po restarcie telefonu. Daty możesz wpisywać słowami, po polsku albo po angielsku. Zobacz [[Przypomnienia i alarmy|Przypomnienia i alarmy]].
- **Obliczenia** w blokach `calc` (zmienne, procenty, jednostki, waluty), tabele z formułami jak w arkuszu i rachunki w tekście — zobacz [[Obliczenia|Obliczenia]].
- **Zapytania** — blok `query` na bieżąco zbiera zadania i bloki z całego notatnika; zobacz [[Zapytania|Zapytania]].
- **Synchronizacja** przez Syncthing (zwykły folder, scalanie kopii konfliktów) albo Nextcloud/WebDAV (w tle, scalanie trójstronne, ochrona przed masowym usuwaniem) — zobacz [[Synchronizacja|Synchronizacja]].
- **Historia wersji i kosz** — poprzednie wersje notatki porównasz i przywrócisz, a usunięte strony odzyskasz.
- **Import** z Obsidiana, Logseq, Notion, Evernote, Google Keep, Joplin, Simplenote, Roam, Bear, plików Markdown i TXT, HTML i iCalendar oraz **eksport** do 9 formatów: ZIP z Markdownem, układ Obsidiana, układ Logseq, witryna HTML, jeden plik HTML, JSON, iCalendar, OPML i CSV zadań — zobacz [[Import i eksport|Import i eksport]].
- Paleta poleceń (Ctrl+K), szybka notatka do dziennika, pasek narzędzi nad klawiaturą na telefonie i „Przykładowy brulion” z notatkami do wypróbowania.
- Interfejs po polsku (angielski do wyboru), jasny i ciemny motyw.
- **Platformy** — Android 9 lub nowszy (APK arm64), Linux (AppImage x86_64 i aarch64, pakiet dla NixOS) i przeglądarka, także zainstalowana jako aplikacja i bez internetu.
