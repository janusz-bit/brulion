---
tags: [dokumentacja]
brulion: document
---
# Sprawdzanie pisowni

Brulion podkreśla na czerwono słowa, których nie zna słownik — po polsku, po angielsku i po niemiecku, także w kilku językach naraz. Sprawdza blok, który właśnie edytujesz, i źródło Markdown (Ctrl+E); reszta strony zostaje czysta, dopóki nie włączysz **Podkreślaj na całej stronie** (zob. Ustawienia niżej). Notatka pisana w innym języku może to powiedzieć właściwością `lang` (np. `lang: es`): bez słownika tego języka Brulion niczego w niej nie podkreśla.

## Poprawianie
- **Na komputerze** kliknij podkreślone słowo prawym przyciskiem myszy. Na górze menu są podpowiedzi — kliknięcie wstawia poprawione słowo (Ctrl+Z je cofa). Brulion szuka ich, gdy menu się otwiera (do tego czasu widać „Szukanie podpowiedzi…”), więc notatka pełna nazwisk czy słów w innym języku otwiera się bez czekania na nie. Pod nimi:
  - **Dodaj „…” do słownika** — słowo trafia do słownika użytkownika i nie będzie już podkreślane,
  - **Ignoruj** — słowo przestaje być podkreślane do zamknięcia Brulionu.
- **Na telefonie i tablecie** dotknij podkreślonego słowa — pojawią się te same podpowiedzi.
- **W bloku, którego nie edytujesz**, kliknij podkreślone słowo prawym przyciskiem: te same podpowiedzi, **Dodaj do słownika** i **Ignoruj**. Podpowiedź poprawia blok bez otwierania go (Ctrl+Z ją cofa). Tekst linku `[opis](adres)` jest tam podkreślany dopiero podczas edycji bloku. Na telefonie i tablecie dotknij bloku, żeby go edytować, a potem dotknij słowa.
- **W źródle Markdown** (Ctrl+E) kliknij podkreślone słowo prawym przyciskiem — na telefonie i tablecie dotknij go. Ctrl+Z cofa poprawkę także tam.

Słowo, które właśnie piszesz, nie jest podkreślane, dopóki go nie skończysz.

## Co jest sprawdzane
Tylko zwykły tekst. Brulion pomija:
- `kod w tekście`, bloki kodu, obliczenia (`calc`) i zapytania,
- w źródle Markdown także właściwości na początku pliku (nagłówek między liniami `---`) i wzory między liniami `$$`,
- linki `[[Strona]]`, odwołania do bloków, adresy stron i e-maili (tekst linku `[opis](adres)` jest sprawdzany),
- `#tagi`, daty, przypomnienia, powtarzanie i priorytety zadań (📅 ⏰ 🔁 ⏫…),
- wzory `$…$`, nazwy właściwości `klucz::`, słowa `TODO`/`DONE`, komentarze `%%…%%`,
- liczby i słowa z cyframi (`mp3`, `COVID-19`), skróty wielkimi literami (`PDF`, `NASA`), nazwy w rodzaju `iPhone`, nazwy plików i ścieżki.

Słowa z łącznikiem (`biało-czerwony`) i z apostrofem (`don't`) są sprawdzane w całości albo po częściach. Skrót z kropką (`np.`, `e.g.`) jest poprawny, jeśli słownik zna go z kropką.

## Ustawienia
**Ustawienia → Edytor**:
- **Sprawdzaj pisownię** — włącza i wyłącza podkreślanie.
- **Podkreślaj na całej stronie** — podkreśla także w blokach, których nie edytujesz. Domyślnie wyłączone (na Androidzie każde słowo z ekranu trafiałoby też do systemowego sprawdzania pisowni).
- **Języki pisowni** — wybierz *Angielski*, *Polski*, *Niemiecki* albo kilka naraz (domyślnie Brulion sprawdza język aplikacji razem z angielskim). Słowo jest poprawne, jeśli zna je którykolwiek z wybranych języków.
- **Słownik użytkownika** — lista dodanych słów: tu je dopiszesz albo usuniesz.

Słownik użytkownika należy do notatnika: jest zapisany w notatniku (plik `.brulion/dictionary.txt`, jedno słowo w wierszu) i przechodzi z nim przez synchronizację — przez Nextcloud, synchronizowany folder, Syncthing oraz GitHuba/GitLaba/Forgejo — a także trafia do kopii zapasowych (po przywróceniu kopii, synchronizacji lub zmianie z zewnątrz wczytuje się od nowa automatycznie, a starsza kopia bez niego nigdy go nie usuwa), więc słowo dodane w telefonie zna też komputer. Słowa dodane na dwóch urządzeniach w tym samym czasie zostają oba, a słowo usunięte na jednym urządzeniu znika także na drugim. Notatnik otwarty pierwszy raz w tej wersji zaczyna od słów, które to urządzenie miało wcześniej (były ustawieniem urządzenia, wspólnym dla wszystkich notatników).

Słowo dodane jako `Kraków` jest poprawne także jako `KRAKÓW`, ale nie jako `kraków`. Słowo dodane małymi literami (`brulion`) jest poprawne także na początku zdania (`Brulion`).

## Na różnych urządzeniach
- **Komputer (Linux, Windows, macOS)** — pakiety na komputer zawierają wbudowane słowniki Hunspell (`.aff`/`.dic`) dla angielskiego (`en_US`), polskiego (`pl_PL`) i niemieckiego (`de_DE`), więc sprawdzanie pisowni działa od razu bez instalowania słowników w systemie. Brulion sprawdza najpierw foldery użytkownika (`DICPATH`, `BRULION_SPELL_DICTIONARY_DIRS`) — można nimi nadpisać wbudowany słownik — potem słowniki dołączone do aplikacji, a dla pozostałych języków także słowniki systemowe i LibreOffice (`$XDG_DATA_HOME`/`$XDG_DATA_DIRS`, `/usr/share/hunspell`, `/usr/share/myspell`, na NixOS `/run/current-system/sw/share/hunspell` i `~/.nix-profile/share/hunspell`, na macOS `~/Library/Spelling` i `/Library/Spelling`, na Windows `%APPDATA%`/`%LOCALAPPDATA%\hunspell`, rozszerzenia LibreOffice). Gdy dla wybranego języka nie ma słownika, Brulion nigdy nie podkreśla słów bez prawdziwego słownika.
- **Android** — własny korektor aplikacji jest domyślnie wyłączony, dzięki czemu podkreślaniem zajmuje się natywne sprawdzanie pisowni Androida i klawiatury.
- **Przeglądarka** — bez lokalnych słowników Hunspell własny korektor Brulionu pozostaje domyślnie wyłączony, a edytowany tekst sprawdza wbudowany korektor przeglądarki.
