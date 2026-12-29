---
tags: [dokumentacja]
aliases: [Rysunek, Rysowanie, Notatki odręczne, Schematy, Kształty, Notatki na slajdach, Podkład]
brulion: document
---
# Rysunki

W notatce możesz rysować i pisać odręcznie — rysikiem na tablecie, palcem na telefonie albo myszką na komputerze — a także tworzyć schematy z prostokątów, elips, linii, strzałek i tekstu. Rysunek to zwykły obraz w notatniku, więc widać go także w Obsidianie, w przeglądarce i w menedżerze plików, a Syncthing synchronizuje go jak każdy inny plik.

## Nowy rysunek
Wpisz w bloku `/Rysunek` i naciśnij Enter albo wybierz **Wstaw rysunek** w menu bloku (prawy przycisk myszy albo przytrzymanie punktora). Na telefonie jest też przycisk **Rysunek** na pasku nad klawiaturą. Otworzy się tablica rysunkowa. **Zapisz rysunek** zapisuje rysunek w folderze `assets`, a gdy zaznaczone jest **Osadź w bieżącej notatce**, wstawia go do notatki jako `![[…svg]]`.

Notatka pokazuje rysunek jako obraz. Żeby rysować dalej, otwórz tablicę rysunkową i wybierz rysunek z listy **Zapisane SVG** albo kliknij link do jego pliku (`[[…svg]]`): link otwiera tablicę z tym rysunkiem.

## Narzędzia
- **Zaznacz** (V) — wybierz **Zaznaczanie prostokątem** albo **Lasso** w przełączniku trybu, zobacz niżej [[#Zaznaczanie lassem|Zaznaczanie lassem]].
- **Rączka** (H) — przesuwa kartkę bez rysowania.
- **Pióro** (P) — linia grubieje, gdy mocniej naciskasz rysik. Myszką i palcem linia reaguje na dynamikę ruchu jak prawdziwy atrament.
- **Zakreślacz** (M) — szeroka, półprzezroczysta linia, np. do zaznaczania fragmentów notatek z wykładu.
- **Kształty** — **Prostokąt** (R), **Elipsa** (O), **Linia** (L) i **Strzałka** (A), zobacz niżej [[#Kształty i strzałki|Kształty i strzałki]].
- **Tekst** (T) — zobacz niżej [[#Tekst|Tekst]].
- **Gumka** (E) — usuwa każdą linię, kształt albo tekst, którego dotknie. Drugi koniec rysika (gumka na rysiku) albo wciśnięty przycisk na rysiku ściera zawsze, bez przełączania narzędzia.
- **Panel stylu** (przycisk z suwakami) — kolory kreski i wypełnienia, grubości (1–24 px), rodzaj linii (ciągła, kreskowana, kropkowana), krycie (5–100%), czułość nacisku i odrzucanie dłoni (tryb samego rysika).
- **Papier** — gładki, w kropki, w kratkę, w linie albo izometryczny, z regulacją odstępu.
- **Tło rysunku** — jasna albo ciemna kartka, zobacz niżej [[#Jasne i ciemne tło|Jasne i ciemne tło]].
- **Cofnij** i **Ponów** (`Ctrl+Z`, `Ctrl+Shift+Z`) — cofają linie, kształty, tekst, starcie gumką, zmiany zaznaczenia (przesunięcie, rozmiar, obrót, styl, grupowanie, duplikowanie, usunięcie) oraz zmianę papieru i tła.
- **Dopasowanie / powiększenie** i **Gotowe** — powrót do notatki.

## Kształty i strzałki
Wybierz **Prostokąt** (R), **Elipsę** (O), **Linię** (L) albo **Strzałkę** (A) z paska narzędzi:
- Przeciągnij po kartce — kształt rośnie razem z ruchem rysika, palca albo myszy. Z wciśniętym `Shift` prostokąt staje się kwadratem, elipsa kołem, a linia i strzałka przyciągają się do kątów.
- Kolor kreski, wypełnienie, grubość, styl linii i krycie bierze z panelu stylu.
- Narzędzie zostaje wybrane, więc możesz narysować kilka kształtów po kolei; pióro wybierzesz klawiszem P.
- Istniejące rysunki z Excalidraw zawierające romby albo zamknięte wielokąty dalej otwierają się, wyświetlają i zapisują bez straty.

## Tekst
- Wybierz **Tekst** (T) i stuknij w kartkę — pojawia się pole do pisania. `Enter` zaczyna nowy wiersz.
- Kliknięcie obok pola, `Esc` albo `Ctrl+Enter` kończy pisanie. Pusty tekst znika.
- Stuknij w istniejący tekst, żeby go poprawić (albo kliknij dwukrotnie narzędziem **Zaznacz**).
- Pole zamknięte bez zmian niczego w rysunku nie zmienia — tekst z Excalidraw zostaje taki, jaki był.
- Na telefonie widok dostosowuje się tak, żeby pisany tekst był nad klawiaturą.

## Zaznaczanie lassem
Wybierz **Zaznacz** (V) i obrysuj rysikiem, palcem albo myszką to, co chcesz zaznaczyć — zaznaczy się wszystko, co jest przynajmniej w połowie w środku. Kliknij **Zaznacz** jeszcze raz, gdy jest już wybrane (on też ma małą strzałkę w rogu), a wybierzesz sposób: **Lassem** albo **Prostokątem** (przeciągasz prostokąt zamiast obrysowywać). Brulion pamięta wybór na tym urządzeniu. Stuknięcie zaznacza jeden element, stuknięcie w puste miejsce zdejmuje zaznaczenie, a `Shift` dodaje do zaznaczenia (myszką).
- **Przeciągnij** wewnątrz ramki zaznaczenia, żeby je przesunąć. Strzałki przyczepione do przesuwanych kształtów idą za nimi.
- Nad zaznaczeniem, a gdy nie ma tam miejsca, pod nim, pojawia się pasek: **Grupuj** (`Ctrl+G`), **Rozgrupuj** (`Ctrl+Shift+G`), **Na wierzch**, **Przesuń wyżej**, **Przesuń niżej**, **Na spód**, **Duplikuj** (`Ctrl+D`) i **Usuń** (`Delete`). Grupa zaznacza się i przesuwa w całości.
- Klawisze: strzałki przesuwają zaznaczenie (z `Shift` dziesięć razy dalej), `Esc` je zdejmuje.
- Grupy z Excalidraw zaznaczają się w całości. Elementów zablokowanych w Excalidraw — ani napisów w zablokowanych kształtach — nie da się zaznaczyć, zetrzeć ani zmienić.
- Gdy **Rysuj palcem** jest wyłączone, palec tylko przesuwa kartkę — dłoń oparta na zaznaczeniu go nie przesunie.

## Zmiana rozmiaru i obracanie
Zaznaczenie ma na ramce uchwyty — przeciągnij je rysikiem, myszką albo palcem (przy włączonym **Rysuj palcem**):
- **Kwadraty w rogach i na środkach boków** zmieniają rozmiar, a przeciwległy róg albo bok zostaje na miejscu. `Shift` zachowuje proporcje. Grubość linii się nie zmienia.
- **Kółko nad ramką** (pod ramką, gdy nad nią nie ma miejsca) obraca zaznaczenie; z `Shift` co 15°. Ramka jednego elementu obraca się razem z nim.
- Obraz i tekst zachowują proporcje (obraz bez nich z `Shift`), a większy tekst ma po prostu większe litery. Kilka zaznaczonych elementów skaluje się razem z rogów ramki, zawsze z zachowaniem proporcji.
- Napis w kształcie zawija się na nowo, a kształt nie zrobi się mniejszy, niż potrzeba, żeby go pomieścić. Strzałki przyczepione do kształtu idą za nim.
- `Esc` w trakcie przeciągania rezygnuje ze zmiany.

## Styl zaznaczenia
Panel stylu po lewej stronie tablicy zmienia też to, co jest zaznaczone: **Kreska** i **Wypełnienie** (kolor), **Grubość**, rodzaj linii (ciągła, kreskowana, kropkowana) i **Krycie**. Gdy nie ma go na ekranie, pokazuje go przycisk z suwakami na pasku narzędzi. Każdy wybór to jeden krok cofania.

## Jasne i ciemne tło
Przycisk **Tło rysunku** (słońce z księżycem, słońce albo księżyc na pasku narzędzi) ma trzy możliwości:
- **Jak motyw** (domyślnie) — rysunek jest jasny w jasnym motywie Brulionu i ciemny w ciemnym, a zmienia się od razu, gdy przełączysz motyw (także wieczorem, gdy motyw idzie za systemem);
- **Jasne** — zawsze biała kartka (albo w wybranym kolorze tła);
- **Ciemne** — zawsze ciemna kartka, także w jasnym motywie.

Wybór zapisuje się w pliku rysunku, więc każde urządzenie pokaże go tak samo. Działa i w edytorze rysunku, i w podglądzie w notatce, i w widoku samego obrazu.

Na ciemnej kartce kolory są dopasowane tak samo jak w ciemnym trybie Excalidraw: atrament jest jasnoszary, niebieski, czerwony i fioletowy jaśniejsze, linie papieru ciemniejsze. Zakreślacz zostaje w swoim kolorze, tylko trochę mocniejszy, żeby był widoczny na ciemnym tle, a pismo pod nim dało się przeczytać. Same kolory w pliku się nie zmieniają: przełączenie z powrotem na jasne tło pokaże dokładnie to, co narysowałeś.

W innych programach:
- rysunek z tłem **Ciemne** jest ciemny wszędzie;
- rysunek z tłem **Jak motyw** jest ciemny w Obsidianie z ciemnym motywem (na komputerze także wtedy, gdy system jest jasny), a w przeglądarkach i zwykle też na GitHubie, gdy używają ciemnego motywu — plik ma w środku opis ciemnych kolorów dla przeglądarek (`prefers-color-scheme`). Program, który go nie rozumie, pokaże jasny rysunek;
- **excalidraw.com** pokazuje rysunek w swoim motywie, niezależnie od tego wyboru.

## Notatki na slajdach i PDF-ach
Rysunek może leżeć na obrazie, slajdzie wyeksportowanym jako obraz albo stronie PDF — piszesz wtedy prosto po slajdach z wykładu. Taki obraz pod rysunkiem to **podkład**.

**Wstawianie z notatki.** Wpisz w bloku `/Rysunek na obrazie lub PDF` (albo krócej `/slajd`, `/pdf`, `/podkład`, `/wykład`) albo wybierz w menu bloku **Wstaw rysunek na obrazie lub PDF…** i wskaż plik:
- **obraz** (zdjęcie tablicy, slajd zapisany jako PNG albo JPEG) — powstaje jeden rysunek „slajd (rysunek).svg” i od razu otwiera się do rysowania; zaczyna z **jasnym** tłem, bo zdjęcie ma swoje kolory;
- **PDF** — otwiera się okno ze stronami pliku jako miniaturami. Stuknij strony, które chcesz (stuknięcie drugi raz je odznacza), wybierz **Wszystkie** albo **Żadna**, albo wpisz je w polu **Strony**, np. `1-3, 7` (miniatury i pole zmieniają się razem). Z klawiatury: `Tab` przechodzi do miniatur, strzałki między nimi, `Spacja` zaznacza stronę. **Wstaw rysunki (N)** tworzy po jednym rysunku na stronę — „wykład 3 s. 4.svg” — pierwszy w miejscu kursora, kolejne w osobnych blokach pod nim, po kolei. Naraz wstawisz najwyżej 60 stron. Przygotowanie stron trwa chwilę (pasek postępu „Strona 3 z 12…”); **Anuluj** przerywa. Jeden rysunek otwiera się od razu, kilka zostaje w notatce. Całe wstawienie cofniesz jednym `Ctrl+Z` (pliki rysunków zostają w załącznikach, jak przy `/Rysunek`).

**Rysuj na tej stronie** w przeglądarce PDF (zobacz [[Dokument i konspekt#PDF-y|PDF-y]]) robi rysunek na stronie, którą właśnie czytasz — „wykład 3 s. 4.svg” — i od razu go otwiera. Rysunek trafia do notatki, z której otwarto PDF, jako osobny blok zaraz pod blokiem z tym PDF-em (także gdy w międzyczasie przesunął się w notatce); PDF otwarty z drzewa albo szybkiego przełączania, bez notatki, dodaje rysunek do dzisiejszego dziennika (Brulion to powie). **Wstecz** z edytora rysunku wraca do przeglądarki na tę samą stronę, kolejne **Wstecz** — do notatki, w której rysunek już jest pod PDF-em. Gdy ta notatka ma już rysunek na tej stronie, przycisk najpierw proponuje go otworzyć (**Otwórz rysunek „…”**) albo zrobić **Nowy rysunek na tej stronie** — nie powstaje przypadkiem drugi plik.

Plik spoza notatnika Brulion kopiuje do folderu załączników, jak obrazy. Plik, który już jest w notatniku (np. PDF zsynchronizowany do folderu wykładu), zostaje na swoim miejscu — na Androidzie też, gdy wskażesz go w pamięci telefonu, na karcie pamięci albo w Pobranych — a ten sam plik wybrany drugi raz nie jest kopiowany ponownie. Jeśli z wybranego pliku nie powstanie żaden rysunek (anulujesz wybór stron, PDF jest chroniony hasłem albo uszkodzony, obrazu nie da się pokazać), skopiowany plik znika z załączników.

**Podkład w edytorze rysunku.** Otwórz przycisk **Podkład** na pasku narzędzi, żeby wybrać obraz albo załącznik PDF z notatnika, wskazać numer strony PDF, ustawić przezroczystość, przełączyć widoczność albo usunąć podkład.

Podkład pozostaje pod kreskami i jest zablokowany: gumka go nie ściera, zaznaczenie go nie łapie, a **Na spód** kładzie elementy nad nim.

**Gdzie działa PDF.** Renderowanie stron PDF jako podkładu działa w aplikacji na komputer i Androida. Wersja przeglądarkowa nie renderuje stron PDF w środku (PDF otwiera się tam w nowej karcie) — podkładem może być obraz, a rysunki zrobione na innym urządzeniu zachowują swoją scenę i edytują się normalnie.

## Duplikowanie elementów i pliki Excalidraw
Użyj **Duplikuj** (`Ctrl+D` albo przycisku duplikowania na pasku zaznaczenia), żeby skopiować zaznaczone elementy wewnątrz rysunku. Do wymiany rysunków z **excalidraw.com** i wtyczką Excalidraw dla Obsidiana otwieraj lub importuj w notatniku pliki `.svg` (z osadzoną sceną), `.excalidraw` albo `.excalidraw.md` — zobacz niżej [[#Rysunki i inne programy|Rysunki i inne programy]].

## Rysik, palec i mysz
- **Rysik** rysuje. **Palce** wtedy nie rysują, tylko przesuwają kartkę (jeden palec) i powiększają ją (dwa palce) — możesz więc oprzeć dłoń na ekranie. Dopóki rysik dotyka ekranu, dłoń niczego nie zmienia: nie przesuwa kartki i nie przerywa linii.
- Na telefonie bez rysika **palec rysuje**, a kartkę przesuwasz i powiększasz dwoma palcami. Gdy Brulion pierwszy raz zobaczy rysik, przestawia się na rysowanie rysikiem. Sam wybierzesz to przełącznikiem **Rysuj palcem**.
- W wersji w przeglądarce rysik działa tak samo — z naciskiem i drugim końcem jako gumką — o ile przeglądarka przekazuje stronie nacisk rysika (robią to m.in. Chrome i Edge).
- **Myszką** rysujesz z wciśniętym lewym przyciskiem. Kartkę przesuwasz środkowym albo prawym przyciskiem, kółkiem lub ze wciśniętą spacją, a powiększasz z `Ctrl` i kółkiem albo gestem na touchpadzie.

## Zapisywanie i synchronizacja
**Zapisz rysunek** zapisuje rysunek, a notatka z jego obrazem SVG pokazuje nowy wygląd. Gdy zamykasz niezapisany rysunek albo wyłączasz Brulion na komputerze, zanim go zapiszesz, Brulion pyta, zanim odrzuci zmiany.

W widoku **Tablica** jest mała tablica na szybki rysunek: **Szkic / Rysunek**. **Zapisz w notatniku** robi z niego plik rysunku, który wygląda tak, jak go narysowano, i otwiera się na tablicy rysunkowej. Niezapisany szkic jest na miejscu, gdy wrócisz do tego widoku, dopóki nie wyłączysz Brulionu; na komputerze Brulion wcześniej o niego pyta.

Obok nazwy pliku wybierasz format: **Obraz SVG** albo **Notatka Excalidraw** (`.excalidraw.md`), którą otwiera wtyczka Excalidraw dla Obsidiana. SVG trafia zawsze do folderu `assets`, a notatka Excalidraw do folderu, który wpiszesz; bez folderu — też do `assets`. Gdy wpiszesz sam folder (`Szkice/`), rysunek w nim dostanie nazwę z daty i godziny. Rysunek otwarty z pliku Excalidraw zapisuje się w tym samym pliku.

**Osadź w bieżącej notatce** jest zaznaczone dla SVG. Dla notatki Excalidraw zaznaczasz je sam, bo w Brulionie notatka pokazuje taki rysunek jako kartę z tekstem, a nie jako obraz.

Gdy ten sam rysunek zmieni się na innym urządzeniu (Syncthing, Nextcloud) albo w innym programie, kiedy masz go otwarty, Brulion nie zastępuje zmienionego pliku. Mówi o tym przy zapisie, a twój rysunek zostaje otwarty: wpisz dla niego inną nazwę i zapisz jeszcze raz. Masz wtedy oba rysunki. Nie zastępuje też innego rysunku, gdy wpiszesz jego nazwę.

Gdy rysunek zmieni się na dwóch urządzeniach, zanim się zsynchronizowały, **Nextcloud scala go sam**: zostaje to, co dorysowano na obu, a znika to, co zostało starte. Rysunku nigdy nie skleja się wiersz po wierszu, więc nie da się go w ten sposób zepsuć.

Gdy **Syncthing** zostawi kopię konfliktową rysunku (`Rysunek.sync-conflict-….svg`) — albo Nextcloud nie umiał scalić rysunku sam, na przykład z ramką z excalidraw.com — w **Centrum synchronizacji → Konflikty** zobaczysz obie wersje i wynik scalenia, z liczbą elementów w każdej. **Scal rysunki** łączy linie i kształty z obu wersji: twoja wersja zostaje taka, jaka była, a dochodzi to, co jest tylko w kopii. Linie starte tylko na jednym urządzeniu wrócą — zetrzyj je jeszcze raz. Poprzednia wersja rysunku zostaje w historii wersji (także bardzo duża, z wklejonymi zdjęciami), a kopia trafia do kosza, więc wszystko da się cofnąć. Rysunek, którego Brulion nie scali (z ramką albo osadzoną stroną), zachowasz w jednej z wersji: **Zachowaj moją** albo **Zachowaj kopię**.

Pliku rysunku, którego nie da się odczytać — uszkodzonego, urwanego przez przerwaną synchronizację, większego niż 16 MB albo obrazu SVG bez rysunku w środku — Brulion nigdy nie zastępuje. Podaje jego nazwę i powód, a to, co wtedy narysujesz, zapisuje jako nowy rysunek. Import pliku Excalidraw też niczego nie zastępuje: gdy nazwa jest zajęta, nowy rysunek dostaje numer, np. „plan 2.svg”.

## Rysunki i inne programy
Plik rysunku to obraz SVG z ukrytą w środku sceną Excalidraw:
- **Obsidian**, **Logseq**, przeglądarki i menedżery plików pokazują go jako zwykły obraz;
- **excalidraw.com** otwiera go do edycji (przeciągnij plik na stronę) — kształty, strzałki i tekst z Brulionu są tam zwykłymi elementami Excalidraw;
- rysunek z Excalidraw wyeksportowany jako SVG z opcją **Embed scene** Brulion też otworzy i możesz go dalej edytować: pismo odręczne, kształty, strzałki, tekst i wklejone obrazy. Brulion rysuje je gładko — „ręczny” wygląd z Excalidraw zostaje w pliku, ale w Brulionie kreski są proste — a tekst pokazuje swoją czcionką, więc może wyjść odrobinę poza swoje pole. Strzałek łamanych Brulion nie układa na nowo, tylko przesuwa;
- rysunki (*canvas*) z **Trilium** import zapisuje jako takie same pliki SVG: obraz narysowany przez Trilium ze sceną Excalidraw w środku i obrazami wklejonymi do rysunku — otworzysz je w edytorze rysunków jak każdy inny rysunek (zobacz [[Import i eksport|Import i eksport]]);
- tablica rysunkowa pokazuje obrazy z rysunku; ten, którego nie da się pokazać, ma na niej ramkę, która o tym mówi, i zostaje w pliku;
- **ramek** i **osadzonych stron internetowych** nie ma na tablicy rysunkowej Brulionu, ale zostają w pliku, gdy zapisujesz rysunek (zmienisz je w excalidraw.com). W ciemnym motywie taki rysunek też ciemnieje, jak w ciemnym trybie Excalidraw, a wklejone do niego zdjęcia i emoji zachowują swoje kolory.

Pliki **`.excalidraw`** (excalidraw.com: „Save to disk”, wtyczki Excalidraw dla Logseq i Obsidiana w trybie zgodności) Brulion też otwiera i edytuje — zapisuje je dalej jako `.excalidraw` i zmienia w nich tylko to, co zmieniłeś.

## Rysunki z Obsidiana (Excalidraw)
Rysunki wtyczki **Excalidraw dla Obsidiana** to pliki `*.excalidraw.md` (na przykład `Rysunek 2026-10-28 14.32.05.excalidraw.md`) — notatki, których nagłówek (frontmatter) ma klucz `excalidraw-plugin`. Brulion rozpoznaje je po tym kluczu, także gdy nazwa nie kończy się na `.excalidraw.md`.
- **W notatce** `![[Rysunek.excalidraw.md]]` pokazuje się jako karta z tekstem tego pliku, a nie jako obraz. Kliknięcie tytułu karty otwiera edytor rysunków. Obsidian i eksporty Brulionu pokazują w tym miejscu obraz.
- **Z listy stron, linku albo wyszukiwania** taki plik otwiera się na tablicy rysunkowej. Notatek „z tyłu” rysunku tam nie widać: edytujesz je w Obsidianie.
- **Edycja:** pismo odręczne, kształty, strzałki, tekst i zaznaczanie działają tak samo jak w rysunkach Brulionu.
- **Zapis w tym samym formacie:** w bloku `## Drawing` ze sceną Brulion zmienia tylko to, co zmieniłeś (skompresowany — `compressed-json` — zostaje skompresowany, `json` zostaje JSON-em), a poza nim tylko wpisy w „Text Elements” tekstów, które zmieniłeś albo usunąłeś (tekst tylko przesunięty, przekolorowany albo przeniesiony razem z kształtem zachowuje swoje linki). Frontmatter, notatki z tyłu rysunku, linki elementów („Element Links”), osadzone pliki („Embedded Files”) i znaczniki `%%` zostają bajt w bajt. Obsidian otworzy rysunek dalej, a to, co starłeś w Brulionie, zniknie też w Obsidianie, nawet jeśli ma ten rysunek otwarty.
- **Obrazy wklejone w Obsidianie** (sekcja „Embedded Files”, np. `Pasted Image ….png`) zostają w swoich plikach; w rysunku są tylko odnośniki, jak w Obsidianie. Tablica rysunkowa je pokazuje. Obraz, którego nie ma w notatniku, wzór LaTeX i adres mają na niej ramkę, która o tym mówi, i zostają w rysunku, gdy go zapiszesz. Gdy zapisujesz rysunek jako SVG albo plik `.excalidraw`, Brulion szuka obrazów tak, jak Obsidian szuka linków w tym rysunku, i wkłada je do nowego pliku. Wzory LaTeX i adresy z tej sekcji, a także obraz, którego nie ma w notatniku, są tam szarymi prostokątami.
- **Eksport:** w eksporcie do HTML (strona i dokument) i do Pandoca taki rysunek jest obrazem — wstawiony do notatki, wskazany linkiem `![[Rysunek.excalidraw]]` i na swojej własnej stronie — a nie tekstem wtyczki. Brulion bierze eksport wtyczki leżący obok (`Rysunek.excalidraw.svg` albo `.png`), a gdy go nie ma, sam robi z rysunku obraz SVG (z wklejonymi obrazami).
- **Ograniczenia:** link w tekście zmienionym w Brulionie staje się zwykłym tekstem. **Ramki** i **osadzone strony** zostają w pliku, ale zmienisz je tylko w Obsidianie; podglądem takiego rysunku jest eksport wtyczki obok (`Rysunek.excalidraw.svg` albo `.png`), a gdy go nie ma — rysunek z przerywanymi ramkami w miejscu tych elementów. Rysunku w bardzo starym formacie wtyczki (bez bloku kodu) nie da się zapisać w miejscu: otwórz go raz w Obsidianie albo zapisz pod inną nazwą (kopia zachowa notatki i odnośniki do obrazów).
- **Synchronizacja:** gdy taki rysunek zmieni się na dwóch urządzeniach naraz, Nextcloud scala go element po elemencie, jak rysunki Brulionu, i nigdy nie skleja go wiersz po wierszu. Notatki z tyłu rysunku i frontmatter zostają z tej wersji, w której je zmieniono; gdy zmieniono je na obu urządzeniach, Nextcloud zachowa obie wersje (kopię konfliktu).
- **Kopia konfliktowa z innymi notatkami:** gdy kopia takiego rysunku (od Syncthinga albo Nextclouda) ma inne notatki niż twój rysunek — frontmatter, notatki z tyłu, linki, osadzone pliki — centrum synchronizacji nigdy nie nazwie jej „taką samą” ani „starszą”. **Scal rysunki** połączy elementy obu wersji w twoim rysunku (z twoimi notatkami), a kopia zostanie na miejscu. Wtedy centrum pokaże „Różnią się tylko notatki wokół rysunku” i porównanie notatek obu wersji: przenieś w Obsidianie to, czego potrzebujesz, i dopiero potem **Usuń kopię**. Gdy rysunek jest otwarty w Brulionie, wersja z innego urządzenia łączy się z twoją kreska po kresce.
- Nowy rysunek jest plikiem SVG, chyba że przy zapisie wybierzesz **Notatka Excalidraw**.

Zobacz też [[Format plików|Format plików]] i [[Linki i odnośniki zwrotne|Linki i odnośniki zwrotne]].
