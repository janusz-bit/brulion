---
tags: [dokumentacja]
brulion: document
---
# Pierwsze kroki

## Notatniki i foldery
Brulion przechowuje notatki jako zwykłe pliki `.md` w wybranym folderze — ten folder to Twój **notatnik**. Nie ma konta ani bazy danych; kopię zapasową zrobisz, kopiując folder, a ten sam folder otworzysz w Obsidianie czy Logsequ.

Przy pierwszym uruchomieniu **ekran startowy** prosi o notatnik: w części **Otwórz albo utwórz notatnik** wybierasz folder — nowy, synchronizowany przez Syncthing albo skarbiec Obsidiana, który otworzy się taki, jaki jest — i klikasz **Otwórz notatnik** (folder, którego jeszcze nie ma, zostanie utworzony). Niżej **Inne sposoby na start**: **Importuj notatki** z innej aplikacji, **Otwórz z GitHuba…** i **Wypróbuj przykładowy notatnik** — „Przykładowy brulion” z notatkami do wypróbowania.

Gdy wracasz na ekran startowy (żaden notatnik nie jest otwarty albo wybierasz „Otwórz inny notatnik…”), na pierwszym miejscu są **Ostatnie notatniki**: każdy z folderem i datą ostatniego otwarcia; kliknięcie albo Enter go otwiera. Notatnik, którego folderu nie ma — usuniętego, przeniesionego, na niepodłączonym dysku — jest oznaczony „Brak folderu” (albo „Niedostępny”, gdy folder sieciowy nie odpowiada); nic nie zostanie tam utworzone, a **Usuń z listy** (× w wierszu albo Delete) zdejmuje go z listy — sam folder zostaje nietknięty. Po podłączeniu dysku notatnik wraca. Notatnik z folderu tymczasowego, który został już wyczyszczony, sam znika z listy.

Między notatnikami przełączasz się w oknie **Notatniki** — otworzysz je przyciskiem z nazwą lub pierwszą literą notatnika na górze paska bocznego (na telefonie: w wysuwanym menu nawigacji), z *Ustawienia → Brulion* albo poleceniem „Przełącz notatnik” w palecie poleceń (`Ctrl+K`). Możesz tam:
- **Dodać nowy notatnik** — wpisz nazwę i ścieżkę folderu (na komputerze możesz też wybrać istniejący folder przyciskiem **Otwórz folder…**, a na Androidzie przełączyć się na folder współdzielony Syncthing).
- **Usunąć notatnik** — kliknij ikonę kosza przy notatniku i wybierz **Usuń tylko z listy** (pliki na dysku pozostają nietknięte) albo **Usuń folder z dysku** (trwale usuwa folder wraz ze wszystkimi notatkami; w przeglądarce usuwa notatnik z pamięci przeglądarki). Po usunięciu aktywnego notatnika Brulion przełącza się automatycznie na kolejny dostępny.
- **Otworzyć Dokumentację Brulionu** — wbudowany poradnik offline dostępny w każdej aplikacji (komputer, Android i przeglądarka). Możesz go też otwierać i zamykać ikoną pomocy na pasku bocznym, w menu mobilnym, w *Ustawienia → O aplikacji*, z palety poleceń oraz skrótem **Ctrl+Shift+B**.

## Pierwszy wpis
1. Otwórz **Dziennik** (Ctrl+J) — to strona na dziś.
2. Zacznij pisać. Każda linia, która zaczyna się od myślnika, to osobny blok.
3. Zmiany zapisują się same; nie ma przycisku „Zapisz”. Gdy inne urządzenie albo program zmieni akurat ten blok, w którym piszesz, zostają oba: zmieniony blok i tuż pod nim to, co wpisano — a Brulion o tym powie.

Strona dnia powstaje dopiero przy pierwszej zmianie — samo zaglądanie niczego nie tworzy.

## Pisanie na telefonie
Gdy piszesz, pasek narzędzi leży tuż nad klawiaturą — w dzienniku i na każdej stronie, także gdy przewijasz. Ma wcięcia, przenoszenie bloków, zadanie, link `[[`, tag `#`, polecenia `/`, termin, przypomnienie, obraz, cofanie i ponawianie oraz **Więcej** (⋯) — menu bloku, np. z kopiowaniem odnośnika do niego; gdy przycisków jest więcej, niż mieści się na ekranie, przesuń pasek palcem w bok. Dolna nawigacja chowa się, gdy klawiatura jest otwarta; pasek boczny otwiera okrągły przycisk notatnika (jego pierwsza litera) w lewym górnym rogu, który jest tam zawsze.

- **Ukryj klawiaturę** (ostatni przycisk paska) kończy pisanie: chowa klawiaturę i pasek, a dolna nawigacja wraca.
- Gdy klawiaturę schowasz przyciskiem Wstecz albo klawiszem na samej klawiaturze, wraca dolna nawigacja (Dziennik, Strony, Szukaj…), a pasek zostaje tuż nad nią z wszystkimi narzędziami — dotknij tekstu, a klawiatura wróci. Przycisk nawigacji kończy pisanie i otwiera swój widok.
- W komórce tabeli pasek ma Cofnij, Ponów, **Następna komórka** i Ukryj klawiaturę; w źródle Markdown (Więcej → Tryb → Źródło) — `[[`, `#`, `/`, Cofnij, Ponów i Ukryj klawiaturę.
- Okna wyświetlane od dołu (szybka notatka, przypomnienie, zmiana nazwy), podpowiedzi przy pisaniu i pola formularzy (np. w ustawieniach) też zawsze leżą nad klawiaturą.

## Nowa strona
- **Ctrl+N**, przycisk z ołówkiem obok nazwy notatnika albo „+” przy sekcji **Strony** w pasku bocznym (→ „Nowa strona”) od razu tworzą stronę: „Bez tytułu”, z zaznaczonym tytułem — wpisz nazwę i naciśnij Enter, by pisać dalej w stronie. Gdy jesteś na stronie w folderze, nowa strona trafi do tego samego folderu. Dostaje tryb wybrany ostatnio (dokument albo konspekt, zobacz [[Dokument i konspekt|Dokument i konspekt]]).
- Jeszcze szybciej: **Ctrl+K**, wpisz `nowa strona Pomysły`, Enter — strona „Pomysły” powstaje i otwiera się z kursorem w środku.
- Żeby najpierw wybrać folder i tryb: **Nowa strona w folderze…** w palecie poleceń (albo Nowa strona z Shift+Enter). Okno pokazuje folder jako „W folderze: Projekty”; krzyżyk przy nim albo „Zmień…” wybiera inne miejsce. Nazwa może też zawierać `/`, wtedy strona trafi do folderu: `Projekty/Dom`.
- Skrót: wpisz w dowolnej notatce `[[Nazwa nowej strony]]` i kliknij link — strona powstanie.

## Szybka notatka
**Ctrl+Shift+N** albo **Szybka notatka** w palecie poleceń (na telefonie: przytrzymaj ikonę Brulionu → **Szybka notatka** albo kafelek w Szybkich ustawieniach) otwiera jedno pole tekstowe. Wpisany tekst trafia na koniec dzisiejszego dziennika (z dokumentacji Brulion najpierw wraca do Twojego notatnika). Daty w nim stają się terminami i przypomnieniami: „zadzwonić do Ani jutro o 9”.

## Szukanie i przechodzenie
- **Ctrl+O** albo pole **Szukaj lub wpisz polecenie…** na górnym pasku — szybkie przejście do strony po kilku literach nazwy. Ostatnia pozycja listy szuka wpisanych słów w treści wszystkich notatek, a znak `>` na początku przełącza na polecenia (jak paleta poleceń).
- **Ctrl+Shift+F** — wyszukiwanie w treści wszystkich notatek, a także PDF-ów, dokumentów i obrazów notatnika ([[Szukanie]]); polskie znaki można pomijać („zolw” znajdzie „żółw”). Gdy otwierasz wyszukiwanie, pole od razu czeka na tekst: poprzednie zapytanie jest zaznaczone, więc pisanie je zastępuje. Na telefonie klawiatura wysuwa się dopiero po dotknięciu pola, więc **Szukaj** w dolnej nawigacji najpierw pokazuje ostatnie wyszukiwania.
- **Ctrl+F** — znajdź w otwartej notatce (na telefonie: menu strony → **Znajdź i zamień…**), **Ctrl+H** — od razu z zamianą. Polskie znaki i wielkość liter można pomijać; przyciski „Aa”, „ąa” i „Słowo” zawężają wyniki. Szukanie obejmuje tekst Markdown notatki, także adresy linków. „Zamień wszystko” cofa jedno **Ctrl+Z**. W strumieniu dziennika szukasz w dniu, w którym piszesz.
- **Globalne szukaj i zamień** (**Ctrl+Shift+H** albo **Szukaj i zamień** w wyszukiwaniu, na telefonie w tamtejszym menu ⋮) — zamiana we wszystkich notatkach. Najpierw widać strony z trafieniami, a z każdej do pięciu zmienianych wierszy, przed zamianą i po niej; odznacz stronę, której nie chcesz zmieniać. Trafienie wewnątrz linku też zostanie zamienione, a link może potem prowadzić gdzie indziej: żeby zmienić nazwę strony razem z linkami, użyj zmiany nazwy. Brulion najpierw pyta i podaje, ile miejsc na ilu stronach zmieni; strony zmienione od czasu podglądu pomija i wymienia. Po zamianie przycisk **Cofnij** przywraca notatki, które nadal mają to, co zostało zapisane, a starą treść każdej zachowuje też **Historia wersji** (po zamianie obejmującej ponad 64 MB tekstu zostaje sama historia). Kosz, rysunki i inne pliki pomijamy.
- **Ctrl+K** — paleta poleceń. Zanim coś wpiszesz, pokazuje ostatnio użyte polecenia i kilka częstych (Przejdź do, Utwórz, Wygląd); pisanie przeszukuje wszystkie polecenia.
- **Alt+←** / **Alt+→** — wstecz i dalej, jak w przeglądarce.

## Pasek boczny
Przy lewej krawędzi okna stoi wąski pasek ikon: na górze przycisk notatnika (otwiera listę notatników), pod nim widoki — Dziennik, Kalendarz, Zadania, Nawyki, Wszystkie strony, Tagi, Graf, Szukaj i inne — w grupach oddzielonych cienkimi kreskami, a na dole stan synchronizacji (kliknięcie synchronizuje od razu) i Ustawienia. Obok jest panel stron: nazwa notatnika z przyciskiem nowej strony i sekcje **Strony** (drzewo folderów), **Ulubione** i **Ostatnie**. **Ulubione** pojawiają się, gdy oznaczysz gwiazdką pierwszą stronę (gwiazdka w nagłówku strony, menu **Więcej** albo menu strony w drzewie), a **Ostatnie** — gdy otworzysz kolejną stronę (otwartej strony tam nie ma, pokazuje ją drzewo). Kolejność sekcji zmienisz w *Ustawienia → Wygląd → Układ*, np. ulubione i ostatnie nad drzewem; *Edytuj jako tekst…* zapisuje tam cały układ w kilku linijkach — także kolejność i grupy paska ikon: `#rail(tasks, journals, |, search, -graph)` stawia Zadania na początku, zaczyna grupę od Szukaj i ukrywa Graf, `#tabs(-bar)` chowa pasek kart (karty pokazuje wtedy przełącznik kart na górnym pasku), a `#more(-qrCode, -history)` chowa pozycje menu ⋮. Zapisany w bloku `brulion-layout` notatki ustawień notatnika jest układem notatnika: pokazuje go każde urządzenie z włączonym *Używaj układu notatnika*. Gdy zatrzymasz kursor myszy na pasku ikon, rozsunie się on nad panelem stron i pokaże nazwę każdej ikony (a pod kursorem jej skrót); gdy odjedziesz, znów się zwęzi. Jeśli wolisz dymki, wyłącz *Nazwy obok ikon widoków* w *Ustawienia → Wygląd → Układ*. Przycisk po lewej stronie górnego paska chowa panel stron — pasek ikon zostaje. Na telefonie pasek boczny otwiera okrągły przycisk notatnika w lewym górnym rogu albo przesunięcie palca od lewej krawędzi ekranu — jedna przewijana lista: wiersz notatnika (dotknięcie zmienia notatnik), widoki, których nie ma dolny pasek, każdy z nazwą, potem strony; u dołu stan synchronizacji, Motyw i Ustawienia; pływający pasek na dole ma najczęściej używane widoki: Dziennik, Strony (wszystkie strony i foldery), Szukaj, Zadania i Kalendarz, a ten, w którym jesteś, pokazuje obok ikony swoją nazwę (przytrzymanie ikony pokazuje nazwę). Na Androidzie górny pasek nie ma strzałki wstecz: do poprzedniego widoku wraca systemowy przycisk lub gest Wstecz.

## Foldery
Foldery porządkują strony jak katalogi na dysku: strona `Projekty/Dom` to plik `Dom.md` w folderze `Projekty`.
- **Nowy folder**: „+” przy sekcji **Strony** → „Nowy folder” (w głównym folderze notatnika) albo menu folderu → „Nowy folder…” (w nim). Nazwy z niedozwolonymi znakami są poprawiane, a ukryte (z kropką na początku, np. `.prywatne`) odrzucane.
- **Menu** strony lub folderu w drzewie otwiera prawy przycisk myszy albo przytrzymanie palcem; na telefonie także przycisk „⋯” przy każdym wierszu. Folder ma tam m.in. „Pokaż strony folderu”, „Szukaj w folderze” i „Eksportuj folder…”, strona — „Kopiuj link”.
- **Przenoszenie**: „Przenieś do…” (w menu drzewa, w menu **Więcej** strony, na liście **Wszystkie strony** i w palecie poleceń) pokazuje foldery z wyszukiwaniem, a ostatni wiersz „Nowy folder „…”” od razu zakłada folder o wpisanej nazwie. Przed przeniesieniem widać, ile linków się zmieni. Na komputerze stronę lub folder możesz też przeciągnąć myszą na inny folder (zamknięty otworzy się po chwili) albo na nagłówek **Strony** — do głównego folderu; Esc przerywa przeciąganie. Ukośnik w oknie zmiany nazwy (F2) też przenosi: „Archiwum/Dom” (w tytule edytowanym w nagłówku strony ukośnik jest zwykłym znakiem tytułu).
- Linki i tagi zawsze prowadzą dalej do tej samej strony (zobacz [[Linki i odnośniki zwrotne#Zmiana nazwy i przenoszenie|Zmiana nazwy i przenoszenie]]). Przeniesienie folderu dziennika, szablonów albo załączników poprawia też ustawienia notatnika.
- Dzień dziennika to też zwykły plik: w drzewie, na liście **Wszystkie strony**, klawiszem F2 i w menu **Więcej** dnia otwartego jako strona („Otwórz jako stronę”) zmienisz mu nazwę albo go przeniesiesz — np. wpis zapisany pod złą datą. Widok **Dziennik** pokazuje dni po datach i tych poleceń nie ma.
- Drzewo samo pokazuje i podświetla otwartą stronę (wyłączysz to w menu „+” → „Pokazuj otwartą stronę”), a „Zwiń wszystkie” zamyka wszystkie foldery. Folder dziennika jest na górze, dni od najnowszego.
- **Wszystkie strony** w folderze („Pokaż strony folderu” albo okruszki nad stroną) pokazują jego podfoldery nad stronami — tak przeglądasz notatnik folder po folderze także na telefonie. „Z podfolderami” decyduje, czy lista obejmuje też strony podfolderów.

Widoki bez własnego przycisku — centrum synchronizacji, kosz, porządki — otworzysz z palety poleceń (Ctrl+K, na telefonie ⋮ → **Paleta poleceń**), a import i eksport są w *Ustawienia → Import i eksport*; **Ustawienia** są też na dole paska ikon. Menu **Więcej** (⋯) notatki ma to, co robisz z tą notatką: jej historię, eksport, szyfrowanie, ikonę i okładkę, a na komputerze także **Otwórz w nowym oknie**. Tryby (**Dokument**, **Konspekt**, **Źródło**, **Czytanie**) są na pasku pod tytułem, a na telefonie na górze tego menu. Dziennik zdarzeń jest w *Ustawienia → Aplikacja* i w palecie.

## Wygląd
W *Ustawienia → Wygląd* dopasujesz Brulion do siebie — osobno na każdym urządzeniu (motyw z notatnika kładzie się na to, niżej):
- **Nowy wygląd** — przebudowa Brulionu, która właśnie trwa: prawdziwa czerń nocą i chłodny papier za dnia, warstwy zamiast kresek, notatki szeryfową Literatą i **margines** po lewej stronie tekstu, którego znaczniki mówią, co w notatce czeka na Ciebie — bursztynowy przypomnienie, karminowy zaległe zadanie (na komputerze z godziną albo liczbą dni; kliknięcie otwiera przypomnienie lub termin). Każdy kolor ma jedno zadanie: koral to „tu jesteś” i główny przycisk, karmin zaległe i usuwanie, bursztyn przypomnienia, fiolet tagi i agentów. Nowy wygląd zastępuje wybór tła; **Styl konspektu → Linie** rysuje punkty jako pierścienie połączone liniami, jak przystanki na planie tramwajów. Widoki przechodzą na niego po kolei; wyłączenie wraca do dotychczasowego.
- **Motyw** jasny, ciemny albo zgodny z systemem — trzy karty, każda z małym obrazkiem strony w tym motywie i z twoim akcentem; **kolor akcentu** (koralowy — domyślny —, czerwony, niebieski, zielony, morski, fioletowy, grafitowy albo **Własny…** — dowolny kolor z siatki lub wpisany jako `#3b7dd8`). Akcent wyróżnia dzisiejszy dzień, bieżącą kartę i zaznaczenia; tam, gdzie wybrany kolor byłby nieczytelny, Brulion sam bierze jego jaśniejszy albo ciemniejszy odcień. Ostrzeżenia i usuwanie zostają czerwone, przypomnienia i alarmy bursztynowe.
- **Jasne tło**: papier albo białe; **ciemne tło**: grafit (domyślne: warstwy szarości), atrament (ciepłe, węglowe warstwy z ciepłym tekstem), granat albo czerń (oszczędza baterię na ekranach OLED).
- **Rozmiar tekstu**, **czcionka interfejsu** (wbudowana Inter albo dowolna zainstalowana) i **gęstość** — zwarta mieści więcej na ekranie komputera (na telefonie przyciski zostają duże).
- **Układ**: które pozycje i sekcje pokazuje pasek boczny, w jakiej kolejności są Strony, Ulubione i Ostatnie, i jakie pięć widoków ma dolna nawigacja na telefonie. Ukryte widoki zostają w palecie poleceń i pod skrótami.

Czcionkę notatek (bezszeryfowa — Inter, domyślna —, szeryfowa — Literata — albo **Inna…**), czcionkę kodu (JetBrains Mono), rozmiar tekstu i **odstęp między wierszami** ustawisz w *Ustawienia → Edytor*. „Przywróć domyślny wygląd” wraca do kolorów i czcionek z początku. Brulion ma te trzy czcionki w sobie, więc notatki wyglądają tak samo na każdym urządzeniu. W przeglądarce nie ma wyboru czcionek — działają tylko wbudowane.

### Motywy
**Motyw** to strona notatnika z tagiem `#motyw` i blokiem `theme`: kolory Brulionu w trybie jasnym i ciemnym, czcionki, zaokrąglenie rogów i ilość miejsca między elementami — zapisane jako dane, nic w nim się nie uruchamia. *Ustawienia → Wygląd → Motywy* wypisuje strony motywów z notatnika obok pozycji **Brak**, każdą z jej kolorami w obu trybach; kliknięcie od razu ją włącza, ponad ustawieniami powyżej. Wybrany motyw należy do notatnika: po synchronizacji pokazuje go każde urządzenie, które idzie za notatnikiem. **Tylko na tym urządzeniu** zostawia zamiast tego własny wybór tego urządzenia — telefon może nosić ciemniejszy.

````markdown
---
tags: [motyw]
opis: Papier za dnia, morska zieleń zawsze.
---
```theme
accent: #1f8a80
radius: 9
jasny:
  bg: #f4ecd8
ciemny:
  bg: #14110c
```
````

Zmień stronę, a motyw od razu za nią pójdzie. Wiersz, którego Brulion nie może użyć — nazwa z literówką, kolor, który nim nie jest, czcionka, której nie ma na tym urządzeniu — zostaje pominięty, a reszta działa; stonowana notka na dole strony mówi, który wiersz i dlaczego. **Zapisz wygląd jako stronę motywu** zapisuje obecny wygląd na nowej stronie: żeby podzielić się motywem, skopiuj plik jego strony do innego notatnika albo go wyślij. Nazwy kolorów są te same co w [[API rozszerzeń#Aplikacja|brulion.app.theme]].

Na komputerze wzdłuż dołu okna biegnie cienki **pasek stanu**: po lewej stan synchronizacji (zielone „zsynchronizowano”; kliknięcie synchronizuje od razu), po prawej liczba słów otwartej strony i klawisz palety poleceń.

## Szybkość i pamięć
Brulion ma od razu gotowy każdy widok nawigacji: chwilę po otwarciu notatnika buduje w tle dziennik, Zadania, kalendarz, Wszystkie strony, Szukaj, Tagi, graf, Ustawienia i tryb kodu i trzyma je, także gdy jesteś w innej aplikacji albo okno jest ukryte. Przejście do nich i powrót do Brulionu pokazują je więc od razu, przewinięte tam, gdzie je zostawiłeś. Tak samo kilka ostatnio otwartych notatek: wracając do jednej z nich (Wstecz, link, przełącznik), widzisz ją od razu, w tym samym miejscu. Kosztuje to więcej pamięci. Na urządzeniu, które ma jej mało, włącz **Ustawienia → Aplikacja → Oszczędzaj pamięć**: nieużywane widoki, menu i okna dialogowe są wtedy zwalniane i tworzone od nowa, gdy są potrzebne, a chwilę po wyjściu z Brulionu oddaje on to, co trzyma. W obu trybach, gdy system zgłasza brak pamięci (Android, a na komputerze, gdy pamięci zostaje bardzo mało), Brulion zwalnia to, co ukryte.

## Nowa wersja
Na Androidzie i Windows Brulion raz dziennie pyta GitHuba o najnowsze wydanie. Gdy jest nowsze, pod górnym paskiem pojawia się komunikat, a **Zobacz na GitHubie** otwiera stronę wydania, skąd je pobierzesz. Krzyżyk ukrywa komunikat do następnej wersji. GitHub widzi adres urządzenia, nic o Twoich notatkach nie jest wysyłane. Wyłączysz to w **Ustawienia → Aplikacja → Sprawdzaj nowe wersje**.

## Co dalej
- [[Dokument i konspekt|Dokument i konspekt]]
- [[Linki i odnośniki zwrotne|Linki i odnośniki zwrotne]]
- [[Spis treści|Spis treści]]
