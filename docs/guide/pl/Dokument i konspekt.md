---
tags: [dokumentacja]
brulion: document
---
# Dokument i konspekt

Każda notatka ma jeden z dwóch trybów. **Zawartość pliku jest taka sama** — zmienia się tylko sposób pokazywania i edycji.

| Tryb | Wygląd | Dobry do |
|---|---|---|
| **Dokument** (jak Obsidian) | ciągły tekst: nagłówki, akapity, zwykłe listy | opisów, artykułów, notatek ze spotkań |
| **Konspekt** (jak Logseq) | punkt z kropką dla każdego bloku, wcięcia, zwijanie, przybliżanie | dziennik, listy myśli, planowanie |

Ta strona jest dokumentem; [[Zadania|Zadania]] też. Dziennik domyślnie jest konspektem.

## Wybór i przełączanie trybu
- Nowa strona (Ctrl+N) dostaje tryb wybrany ostatnio; „Nowa strona w folderze…” w palecie poleceń o niego pyta.
- Później przełączysz go na komputerze ikoną obok tytułu, a wszędzie w menu strony **⋯** („Przełącz na dokument” / „Przełącz na konspekt”) albo poleceniem „Przełącz tryb notatki” w palecie; na telefonie ikony obok tytułu nie ma — tryb zmienisz w menu strony.
- Domyślne tryby nowych stron i dziennika ustawisz w *Ustawienia → Notatnik*. Notatnik utworzony przez Brulion pisze nowe strony tak jak dziennik: wprowadzenie pyta o to raz, a przykładowy notatnik tworzy nowe strony jako konspekty.
- Wybór zapisuje się w samej notatce jako właściwość `brulion: document` albo `brulion: outline`, więc na każdym urządzeniu wygląda tak samo.
- Notatki bez tego klucza zgadują tryb po zawartości: strona z samych punktów otwiera się jako konspekt, strona z nagłówków i akapitów jako dokument.

## Opcje notatki
Menu strony **⋯** → **Opcje notatki…** ustawia, jak pokazywać tę jedną notatkę, niezależnie od ustawień urządzenia:
- **Zadania w Zadaniach i kalendarzu** — wyłączone: pola wyboru zostają na stronie, ale jej zadania nie trafiają na listy zadań (lista rzeczy do spakowania, lista kontrolna do kopiowania).
- **Numery linii w blokach kodu**, **Ramki wokół obrazków**, **Jasne tło pod obrazkami** (w ciemnym motywie) — Jak w ustawieniach, Włączone albo Wyłączone.
- **Szerokość tekstu** — Jak w ustawieniach, Wąska, Normalna, Szeroka albo Pełna.

Wybory zapisują się w notatce jako właściwości (`numery-linii: true`, `ramki: false`, `jasne-tlo: false`, `szerokosc-tekstu: szeroka`, `zadania: ignoruj`; przy angielskim interfejsie `line-numbers`, `picture-frames`, `picture-backing`, `text-width`, `tasks: ignore`), więc notatka wygląda tak samo na każdym urządzeniu. „Jak w ustawieniach” z powrotem usuwa właściwość.

## Bloki
Blokiem jest każdy punkt listy, a poza listami — każdy akapit, nagłówek, tabela, cytat, blok kodu. Kliknij blok, żeby go edytować; poza edycją widzisz go sformatowanego.

| Klawisze | Działanie |
|---|---|
| Enter | podziel blok w miejscu kursora (nowy blok); na początku tekstu: pusty blok nad nim (przy zadaniu puste zadanie — tekst zostaje ze swoim statusem i podpunktami) |
| Shift+Enter | nowa linia wewnątrz bloku |
| Tab / Shift+Tab | wcięcie / wysunięcie bloku razem z dziećmi |
| Alt+↑ / Alt+↓ | przeniesienie bloku z dziećmi |
| Ctrl+. | zwinięcie / rozwinięcie dzieci (konspekt) |
| Esc | koniec edycji i zaznaczenie bloku |
| Shift+↑ / Shift+↓ | zaznaczenie kilku bloków (z edytowanego: gdy zaznaczenie tekstu dojdzie do brzegu bloku) |
| Ctrl+A dwa razy | tekst bloku, potem wszystkie bloki |
| Ctrl+C / Ctrl+X / Ctrl+V | kopiuj / wytnij / wklej — zaznaczone bloki albo tekst w bloku |
| Ctrl+Enter | zmiana statusu zadania |

W konspekcie kliknij kropkę bloku, żeby się do niego **przybliżyć** — widzisz tylko ten blok i jego dzieci. Strzałka nad blokiem albo przycisk Wstecz na Androidzie oddala o jeden poziom. Enter w przybliżonym punkcie listy dodaje nowy podpunkt, który zostaje widoczny. Nagłówek i akapit nie mają dzieci: Enter w przybliżonym nagłówku albo akapicie (poza jego początkiem) kończy przybliżenie i dodaje nowy blok pod nim — Ctrl+Z wraca do przybliżenia. W dokumencie Enter na pustym punkcie listy kończy listę, a Tab działa tylko na punktach listy.

**Bloki kodu:** wpisz `` ``` `` z nazwą języka (np. `` ```js ``) i naciśnij Enter. W bloku kodu widzisz sam kod — linie ogrodzenia oraz identyfikator bloku (`^id`) pod nim są ukryte. Linia `` ``` `` wpisana w kodzie zostaje kodem: Brulion sam wydłuża ogrodzenie. Gdy zaczniesz kod linią `` ``` `` w akapicie albo punkcie listy, Brulion dopisze linię zamykającą na końcu bloku, więc kod nie obejmie kolejnych bloków. Poza listą samą linię otwierającą (np. `` ```js `` bez Entera) Brulion zamyka, gdy przejdziesz do innego bloku — zostaje pusty blok kodu. Enter i wklejanie między tymi liniami działają jak w bloku kodu. **Ustawienia → Edytor → Numery linii w blokach kodu** numerują linie każdego bloku kodu po lewej (zawinięta linia ma jeden numer); numery nie są częścią tekstu, więc kopiowany kod ich nie zawiera.

## Zaznaczanie i kopiowanie
W edytowanym bloku zaznaczasz tekst jak zwykle. Zaznaczenie, które wychodzi poza blok, obejmuje **całe bloki** razem z ich dziećmi (także zwiniętymi) — tak samo w dokumencie (akapity, nagłówki, punkty list) i w konspekcie.

- **Klawiatura:** Esc zaznacza edytowany blok, Shift+↑ / Shift+↓ powiększa i zmniejsza zaznaczenie, Ctrl+A dwa razy zaznacza wszystkie bloki.
- **Mysz:** Shift+kliknięcie zaznacza od edytowanego (albo zaznaczonego) bloku do klikniętego — także obliczeń, tabeli, zapytania, obrazu czy kropki; przeciągnięcie z jednego bloku na drugi zaznacza wszystkie po drodze, a przy krawędzi okna strona sama się przewija. Przeciągnięcie myszą nie przewija już strony — przewija kółko i touchpad. Ctrl+kliknięcie dobiera pojedynczy blok do zaznaczenia albo go z niego wyjmuje — tak zaznaczysz na przykład punkty 1., 3. i 5., z przerwami między nimi; Shift+kliknięcie zaznacza potem znowu ciąg bloków od ostatnio dobranego.
- **Telefon:** przytrzymaj palec na bloku (nie edytowanym: na tekście, obliczeniach, komórce tabeli, zapytaniu) — blok zostaje zaznaczony, klawiatura znika, a na dole pojawiają się narzędzia zaznaczenia. Nie odrywając palca, przesuń go, żeby zaznaczyć więcej. Potem stuknięcie w inny blok przesuwa koniec zaznaczenia, a dwa okrągłe uchwyty na początku i końcu zaznaczenia pozwalają je poprawić. Przycisk „Pojedynczo” w narzędziach zaznaczenia sprawia, że stuknięcia dobierają albo wyjmują pojedyncze bloki (z przerwami, bez uchwytów); drugie stuknięcie w niego to wyłącza. „Gotowe” albo Wstecz kończy zaznaczanie. Przycisk „Zaznacz” jest też w pasku nad klawiaturą i w menu kropki (przytrzymanej). Wewnątrz edytowanego bloku przytrzymanie dalej zaznacza słowo z uchwytami systemu.
- **Co z zaznaczeniem:** Kopiuj, Wytnij, Usuń (Ctrl+Z albo „Cofnij” w powiadomieniu „Usunięto…” / „Wycięto…” przywraca), wcięcie i wysunięcie, przeniesienie w górę i w dół, status zadania — wszystko naraz. Zaznaczenie z przerwami kopiujesz, wycinasz i usuwasz tak samo, a wcięcia i przenoszenie działają tylko na bloki zaznaczone bez przerw — Brulion mówi wtedy, dlaczego nic się nie stało. Gdy zaznaczony jest jeden blok z dziećmi, Ctrl+Enter zmienia status tylko jemu. Na komputerze przy dwóch i więcej blokach u góry jest pasek z tymi przyciskami; prawy przycisk myszy na zaznaczonym bloku otwiera menu działające na całe zaznaczenie. Ctrl+V zastępuje zaznaczone bloki zawartością schowka.
- **Co trafia do schowka:** bloki jako Markdown — wklejone do Brulionu, Obsidiana albo zwykłego pola tekstowego zostają listą z wcięciami, a w poczcie czy edytorze dokumentów wklejają się sformatowane (lista, nagłówki, pola zadań). „Kopiuj jako tekst” (menu *Więcej* przy zaznaczeniu, menu bloku) daje zwykły tekst: punktory •, ☐ i ☑ zamiast pól zadań, bez znaczników. Za duże zaznaczenie (ponad ok. 800 KB) nie jest kopiowane — Brulion o tym mówi, zamiast uciąć tekst.
- **Kilka dni dziennika naraz:** w widoku **Dziennik** zaznaczenie może objąć bloki kilku dni. Zaznacz blok w jednym dniu i kliknij z Shiftem blok innego dnia, przeciągnij myszą z jednego dnia do następnego albo Shift+↓ / Shift+↑ przejdź za ostatni / pierwszy blok dnia; na telefonie, gdy zaznaczanie jest włączone, stuknij blok innego dnia. Dni pomiędzy są zaznaczone w całości. Takie zaznaczenie można tylko **skopiować** (Kopiuj, Ctrl+C, „Kopiuj jako tekst”): bloki każdego dnia trafiają do schowka po linku do tego dnia (`[[2026-10-27]]`, w zwykłym tekście po dacie, np. „wtorek, 27 października 2026”). Wytnij, Usuń, wcięcia i przenoszenie są wtedy wyszarzone i mówią „Na kilku dniach naraz działa tylko kopiowanie”. Kliknięcie w blok, Esc albo „Gotowe” kończy zaznaczenie we wszystkich dniach. Przeciągając myszą, przewiniesz dziennik o mniej więcej ekran poza dzień, w którym zaczęło się zaznaczanie — dłuższe zaznaczenie zrób kółkiem myszy i Shift+kliknięciem.
- **Wklejanie:** tekst skopiowany ze strony WWW, z edytora dokumentów albo z poczty przychodzi jako Markdown (listy, nagłówki, linki, pogrubienia): od razu widać jego zwykły tekst, a chwilę później zastępuje go Markdown. Jego bloki stają się blokami z zachowanymi wcięciami, jeden punkt listy wklejony w punkt nie dostaje drugiego znacznika (zadanie zostaje zadaniem), a tekst za kursorem przechodzi na koniec ostatniego wklejonego bloku (wklejenie kilku bloków to jeden krok cofania). Cel zachowują tylko linki do stron WWW i adresów e-mail, a zostają tylko obrazy z adresem w sieci (pozostałe są pomijane, komunikat mówi ile). Ctrl+Shift+V (Cmd+Shift+V na Macu) wkleja zamiast tego zwykły tekst. Zwykły tekst — także Markdown skopiowany z Obsidiana, terminala albo edytora kodu oraz to, co wkleja Ctrl+Shift+V — trafia do bloku tak, jak jest: nic nie jest pogrubiane, zamieniane w link ani porządkowane. Tylko jego strukturę bloków notatka czyta tak, jak czyta swoje (inaczej plik notatki miałby `- - a` i po otwarciu byłby inną listą): lista staje się punktami z zachowanym zagnieżdżeniem, kilka akapitów — blokami, jeden wiersz zaczynający się od `- ` wnosi sam tekst bez kreski; jeden wiersz zwykłego tekstu i wklejenie do bloku kodu zostają dokładnie takie, jakie są, a jedno cofnięcie zabiera całe wklejenie.

**Kawałki kilku akapitów** (koniec jednego i początek następnego): zaznacz całe bloki i skopiuj je albo przełącz stronę na źródło Markdown (Ctrl+E, menu *Więcej* → *Tryb* → „Źródło”) i tam zaznacz dokładnie te znaki — przeciągnięciem myszy, a na telefonie przytrzymaniem słowa.

## Menu `/`
Wpisz `/` na początku bloku, a pojawi się lista wszystkich poleceń — przewiń ją albo wpisz kilka liter, żeby ją zawęzić. Zaczyna się od najczęstszych: zadanie, nagłówki, tabela, przypomnienie, termin, plik i obraz; niżej są kod, cytat, ramka, linia pozioma, alarm, powtarzanie, daty, obraz z internetu, zdjęcie, skan dokumentu, rysunek, osadzenie, odwołanie do bloku, szablon, tabela z CSV, obliczenia, zapytanie, diagram, wykres, wzór i pozostałe statusy zadań. Polskie znaki w filtrze są opcjonalne.

## Podpowiedzi podczas pisania
- `[[` — strony; gdy wpisanej nazwy nie ma jeszcze w notatniku, pierwsza pozycja, „Utwórz stronę…”, wstawia link do nowej strony o tej nazwie. Enter wybiera podświetloną pozycję: najlepiej pasującą istniejącą stronę (do nowej przejdziesz strzałką w górę), a gdy nic nie pasuje — nową stronę,
- `((` — bloki z całego notatnika,
- `#` — tagi,
- po `📅`, `⏳`, `⏰` albo `@` — daty słowami: „jutro o 9”, „w piątek 18:00”.

## Ramki, wyróżnienia, komentarze
> [!note] Ramka
> Rodzaje: `note`, `tip`, `warning`, `danger`, `info`, `todo`, `quote`. Wpisujesz `> [!tip] Tytuł`, a w kolejnych liniach `> treść`.

==Zakreślenie== piszesz między podwójnymi znakami równości, ~~przekreślenie~~ w `~~tyldach~~`, a komentarz widoczny tylko w edycji w `%%procentach%%`.

### Kolorowe zakreślenia
Zakreślenie może mieć kolor: <mark style="background: #FF5582A6;">czerwony</mark>, <mark style="background: #BBFABBA6;">zielony</mark>, <mark style="background: #ADCCFFA6;">niebieski</mark> i inne. Zaznacz tekst w edytowanym bloku, kliknij go prawym przyciskiem i wybierz **Zakreśl…** (na telefonie przycisk z zakreślaczem na pasku nad klawiaturą), a potem kolor. Gdy kursor albo zaznaczenie jest w zakreśleniu, ten sam wybór zmienia jego kolor, a **Usuń zakreślenie** je zdejmuje. Każdą zmianę cofniesz (Ctrl+Z).

W pliku kolorowe zakreślenie wygląda tak, jak zapisuje je wtyczka Highlightr do Obsidiana: `<mark style="background: #FF5582A6;">tekst</mark>` — więc Obsidian, GitHub i Pandoc pokażą je bez Brulionu. Brulion czyta też `<mark class="hltr-red">` i inne kolory, ale zawsze pokazuje je w jednym z dziewięciu kolorów swojej palety: nic z wyglądu zapisanego w notatce (styl, skrypt) nie trafia do aplikacji. Domyślny kolor to zwykłe zakreślenie między podwójnymi znakami równości.

## Tryb źródła
**Ctrl+E** pokazuje cały plik jako surowy Markdown z podświetleniem składni. Przydaje się do hurtowych zmian; kolejne naciśnięcie wraca do bloków. Na telefonie tekst przesuwasz palcem, dotknięcie stawia kursor, a przytrzymanie zaznacza słowo. (Do kopiowania fragmentów kilku bloków nie musisz już przechodzić do źródła: zobacz [[#Zaznaczanie i kopiowanie|Zaznaczanie i kopiowanie]].)

## Statystyki i tryb skupienia
W prawym dolnym rogu strony (w szerokim oknie) widać, ile ma słów i znaków i ile zajmie jej przeczytanie — przy zaznaczeniu tekstu albo bloków liczby dotyczą zaznaczenia. Najedź na nie, a zobaczysz też liczbę znaków bez spacji. To samo jest zawsze na górze menu strony (**⋯** obok tytułu), także na telefonie. Licznik wyłączysz w *Ustawienia → Edytor → Liczba słów*.

Brulion liczy to, co czytelnik widzi: bez znaczników Markdown, nagłówka YAML i właściwości `klucz:: wartość`, identyfikatorów bloków, dat zadań i przypomnień, komentarzy `%%…%%`, obrazów i osadzeń; link liczy się jako jego tekst (`[[Strona|etykieta]]` to „etykieta”), a bloki kodu, zapytań, obliczeń i diagramów oraz wzory w `$$` nie liczą się wcale. Słowo to wszystko między odstępami, co ma choć jedną literę albo cyfrę: „biało-czerwony”, „m.in.”, „3,14” i adres strony to po jednym słowie, a samotny myślnik „—” czy emoji — żadne. Twarda spacja po „w” albo „i” rozdziela słowa, a między cyframi („1 000 000”) nie. Czas czytania liczony jest dla 200 słów na minutę.

**Tryb skupienia** (F8, w palecie „Tryb skupienia” albo *Ustawienia → Edytor*) chowa pasek boczny, górny pasek, panel boczny i dolną nawigację — na stronie i w dzienniku zostaje sam tekst, na środku ekranu. Wychodzisz z niego klawiszem F8, Esc (kiedy edytor nie potrzebuje go już do zamknięcia podpowiedzi czy zaznaczenia), przyciskiem w prawym górnym rogu albo gestem Wstecz na telefonie. Brulion pamięta go na tym urządzeniu, także po ponownym uruchomieniu; inne widoki (zadania, kalendarz, ustawienia) pokazują swoje paski jak zwykle.

**Przewijanie jak w maszynie do pisania** (*Ustawienia → Edytor*, albo „Przewijanie jak w maszynie do pisania” w palecie) trzyma wiersz, w którym piszesz, na środku ekranu — także w trybie źródła i w dzienniku. Pod ostatnim blokiem jest wtedy miejsce, by i ostatni wiersz mógł stanąć na środku.

## Tryb do czytania
**Tryb do czytania** pokazuje strony i dziennik tylko do czytania: stuknięcie albo kliknięcie otwiera linki, obrazy, PDF-y i osadzone notatki, zwija i przybliża bloki — ale nigdy nie zaczyna edycji, więc na telefonie klawiatura nie wyskakuje w trakcie czytania i nic nie zmienia notatki przez przypadek. Włączasz go i wyłączasz przyciskiem z **okiem** na górnym pasku, poleceniem „Tryb do czytania” w menu strony (**⋯**) albo w palecie, skrótem **Ctrl+Shift+E** albo w *Ustawienia → Edytor*. Brulion pamięta go na tym urządzeniu, dla wszystkich stron i dziennika.

Podczas czytania nadal zaznaczysz i skopiujesz bloki (także „Kopiuj link” — oprócz linku do bloku, który nie ma jeszcze identyfikatora, bo ten trzeba by dopisać do notatki), przeszukasz notatkę skrótem Ctrl+F, przefiltrujesz tabelę, zobaczysz historię wersji, wyeksportujesz i wydrukujesz stronę. To, co zmieniłoby notatkę — stuknięcie w tekst albo pole zadania, menu statusu zadania, Delete, Ctrl+V, Ctrl+Z, Ctrl+E — pokazuje zamiast tego powiadomienie z przyciskiem **Edytuj**, który wyłącza tryb do czytania. Rysunek otwiera się jako obraz; „Edytuj rysunek” otwiera go do rysowania. Zmiany z synchronizacji i z innych urządzeń pojawiają się od razu.

## Komentarze do strony i jej bloków
W notatniku, który dzielisz z innymi, możesz omówić notatkę, nie zmieniając jej tekstu. Komentarze są w karcie **Komentarze** panelu bocznego (na telefonie w wysuwanym od dołu arkuszu): otwierasz ją z menu strony (**⋯** obok tytułu) → **Komentarze**. Każdy komentarz to osobny plik w folderze `.brulion/comments/` notatnika, więc synchronizuje się razem z notatkami, a sama notatka zostaje taka, jaka była. (To nie są komentarze `%%…%%` opisane wyżej — te są ukrytym tekstem w środku notatki).

- **Do strony:** wpisz w formularzu u góry karty swoje imię (puste: „Brulion”), jeśli chcesz — cytowany fragment, i komentarz.
- **Do bloku:** zaznacz tekst w bloku i naciśnij **Komentarz** na pasku, który pojawia się nad zaznaczeniem — tak samo w edytorze i w trybie do czytania — albo otwórz menu bloku (**⋯** na końcu wiersza, prawy przycisk myszy na bloku albo przytrzymanie punktora na telefonie) i wybierz **Skomentuj blok**, żeby skomentować cały blok bez zaznaczania. Formularz pisze wtedy „Do bloku” i słowa bloku; jego **×** sprawia, że komentarz dotyczy całej strony. Blok bez identyfikatora dostaje go (`^k3f9ab` na końcu wiersza) dopiero wtedy, gdy wyślesz komentarz — porzucony komentarz nie zmienia notatki. Jeśli blok został w międzyczasie usunięty, komentarz nie zostaje wysłany, a Brulion mówi dlaczego.
- **Jak je znaleźć:** w edytorze blok z komentarzami ma na końcu wiersza znaczek z dymkiem i liczbą otwartych wątków (znak ✓, gdy wszystkie są rozwiązane). Znaczek otwiera kartę tylko z wątkami tego bloku; **Pokaż wszystkie** wraca do wszystkich wątków strony. Nad każdym wątkiem o bloku widać słowa bloku: naciśnięcie ich przewija notatkę do bloku, na chwilę go wyróżnia i pokazuje tylko jego wątki (na telefonie arkusz się zamyka, żeby blok był widoczny). Naciśnięcie słów bloku w wierszu nad formularzem znów przenosi do bloku.
- **Wątki:** **Odpowiedz** odpowiada na komentarz (odpowiedź należy do bloku swojego wątku), **Rozwiąż** / **Otwórz ponownie** oznacza wątek jako załatwiony albo znów otwarty, a kosz go usuwa. Komentarze strony idą za nią, gdy zmienisz jej nazwę albo ją przeniesiesz.

## Obrazy i pliki
Wklej obraz (Ctrl+V), upuść pliki na stronę albo użyj `/Obraz…` — okno wyboru plików przyjmie kilka obrazów naraz, także w przeglądarce. Pliki trafiają do folderu załączników (`assets/`) i są osadzane jako `![[plik.png]]`.

W ciemnym motywie obraz leży na jasnym tle, więc diagram albo skan z ciemnymi liniami na przezroczystym tle nie znika w ciemnej stronie; zdjęcia wyglądają tak samo. **Ustawienia → Edytor → Jasne tło pod obrazkami w ciemnym motywie** to wyłącza (np. dla białych logo zrobionych na ciemne strony), a **Opcje notatki…** (wyżej) ustawiają to dla jednej notatki. Rysunki mają własną ciemną wersję i nigdy go nie dostają.

Plik dowolnego typu wstawisz jako link poleceniem `/Plik…`: w tekście pojawi się `[[raport.docx]]` (kilka wybranych plików — kilka linków). Plik spoza notatnika trafia do folderu załączników, a plik, który już jest w notatniku, zostaje na swoim miejscu. Notatka, obraz, PDF, nagranie i film otwierają się po kliknięciu jak zwykle, a inne pliki w Brulionie tylko do odczytu, jako tekst.

Kliknięcie osadzonego obrazu pokazuje samo zdjęcie dopasowane do widoku (mały obraz zostaje w naturalnej wielkości, bez rozmywającego powiększania). Gdy zdjęcie jest większe od widoku, kliknięcie na nim albo przycisk „Pokaż naturalny rozmiar” (na telefonie i w wąskim widoku ikona lupy) pokazuje je w naturalnej wielkości z możliwością przeciągania. Pod zdjęciem są notatki, które je osadzają albo do niego linkują (na szerokim ekranie także w panelu bocznym, w zakładce Linki).

„Pokaż jako tekst” w pasku albo w menu Więcej (albo Ctrl+E) pokazuje plik jako tekst — tylko do odczytu, przydatne dla plików SVG (treść binarnego obrazu to nieczytelne znaki; z dużego pliku widać pierwsze 200 KB; zmiana pliku, np. z synchronizacji, od razu się tu pokazuje); „Pokaż obraz” albo ponownie Ctrl+E wraca do zdjęcia. Jeśli urządzenie nie ma dekodera danego formatu (np. WebP albo AVIF na telefonie lub w przeglądarce), Brulion pisze o tym zamiast pokazywać błąd — także w obrazie osadzonym w notatce.

Nagrania i filmy są odtwarzaczami — zobacz [[Dźwięk, wideo i notatki głosowe]]. Inne pliki, które nie są notatką, obrazem, PDF-em, nagraniem ani filmem (np. DOCX albo ZIP), otwierają się tylko do odczytu jako tekst — nic, co wpiszesz, ich nie nadpisze.

### Zdjęcia i skany
`/Zdjęcie` (albo `/aparat`) robi zdjęcie aparatem telefonu i wstawia je do notatki w miejscu kursora (`![[photo-….jpg]]`, w folderze załączników); na komputerze bez aparatu prosi zamiast tego o plik obrazu.

**Skanuj aparatem** w menu **Więcej** notatki, a na telefonie w widoku **Załączniki** (albo **Zeskanuj dokument do PDF** w palecie poleceń), zamienia zdjęcia kartek w jeden PDF: zrób zdjęcie strony albo zaimportuj obrazy, także kilka naraz — zostaną stronami w kolejności, w jakiej poda je system, często według nazw; stronę przesuniesz, przeciągając jej miniaturę albo strzałkami w sekcji **Strona**. Brulion szuka kartki na każdym zdjęciu i zaznacza jej cztery rogi; gdy jej nie znajdzie, ustaw rogi ręcznie. Przeciągnij róg, który leży źle; **Przywróć cały kadr** ustawia je w rogach zdjęcia, **Wykryj narożniki** szuka kartki jeszcze raz. Wybierz wygląd strony: **Oryginał**, **Kolor**, **Szarość** (cień lampy wyrównany, papier biały) albo **Cz-b**. Dla strony ze zdjęciem, na przykład dowodu osobistego, wybierz **Kolor** albo **Oryginał**: pozostałe dwa są do pisma i zdjęcie w nich blaknie. Strona zostaje wyprostowana, jakby leżała płasko w skanerze: jej miniatura pokazuje to, co trafi do PDF. **Zachowaj stronę** i **Dodaj stronę** przechodzą do kolejnego zdjęcia; nieudaną stronę usuwa jej przycisk z koszem. **Zapisz jako PDF** składa wszystkie strony w jeden PDF w załącznikach notatnika, a gdy zaznaczono **Wstaw link do bieżącej notatki**, dopisuje link do niego na końcu notatki — każda strona jest tak duża, jak pozwala A4 przy jej kształcie. W wersji przeglądarkowej PDF jest zamiast tego pobierany i żadna notatka nie dostaje linku. Zamknięcie skanu ze stronami najpierw pyta.

Gdy telefon zamknie Brulion, kiedy aparat jest otwarty (bo potrzebuje pamięci), zdjęcie trafia na koniec swojej notatki. Strony skanu, którego jeszcze nie zapisano, nie zostają.

## PDF-y
PDF osadzony w notatce (`![[wykład.pdf]]`, tak jak obraz: wklejony, upuszczony albo wybrany przez `/Obraz…`) pokazuje **miniaturę pierwszej strony** — białą kartkę w cienkiej ramce, także w ciemnym motywie — a pod nią nazwę pliku i liczbę stron. `![[wykład.pdf#page=3]]` (zapis z Obsidiana) pokazuje trzecią stronę. Miniatura rysuje się raz i zostaje w pamięci podręcznej urządzenia, więc dziennik przewija się płynnie, a po ponownym uruchomieniu widać ją od razu.

Kliknięcie miniatury, odnośnik `[[wykład.pdf]]` (albo `[[wykład.pdf#page=3]]` — od razu na trzeciej stronie) lub plik wybrany w drzewie czy szybkim przełączaniu otwiera **przeglądarkę PDF**:
- strony przewijasz w pionie; rysują się dopiero, gdy do nich dojdziesz, więc nawet gruby skrypt otwiera się od razu;
- **powiększanie**: dwoma palcami, `Ctrl` + kółko myszy, przyciski **+** i **−** albo procent w pasku (np. 100 %, 200 %, **Dopasuj do szerokości**); dwukrotne stuknięcie przełącza między szerokością strony a dwukrotnym powiększeniem; powiększoną stronę przesuwasz palcem albo myszą;
- **„Strona 3 z 12”** w pasku (na telefonie „3/12”) — stuknij, żeby przejść do wybranej strony;
- **szukanie** (lupa, `Ctrl+F`) bez polskich znaków i wielkości liter: „gesla” znajdzie „gęślą”; trafienia są podświetlone, a `Enter` / strzałki przechodzą do następnego. W skanie (PDF bez warstwy tekstu) nie ma czego szukać — Brulion to powie. Na Androidzie szukanie działa od wersji 15; na starszych lupy nie ma;
- **zaznaczanie tekstu**: przeciągnij myszą po stronie (kursor zmienia się w pionową kreskę) albo przytrzymaj palec na słowie — zaznaczy się całe słowo — i nie odrywając go, przesuń dalej. **Kopiuj** nad zaznaczeniem, `Ctrl+C` albo prawy przycisk myszy kopiuje tekst do schowka, **Zakreśl** obok zaznacza go w samym PDF-ie (widzą to też inne aplikacje do PDF-ów), `Ctrl+A` zaznacza całą bieżącą stronę, `Esc` albo stuknięcie obok kończy zaznaczanie. Zaznaczenie obejmuje jedną stronę. W skanie (bez warstwy tekstu) nie ma czego zaznaczać; na Androidzie zaznaczania jeszcze nie ma;
- **spis treści** — przycisk z listą w pasku, gdy PDF ma spis (zakładki): pokazuje rozdziały z numerami stron, zaznacza ten, w którym jesteś, a stuknięcie przenosi do rozdziału. Na Androidzie przycisku jeszcze nie ma;
- **linki w PDF-ie**: odnośnik do innej strony tego PDF-a (np. w spisie treści na pierwszej stronie) przenosi tam, a adres strony WWW albo e-mail otwiera się w przeglądarce czy programie pocztowym — tak jak linki w notatkach, tylko `http`, `https` i `mailto`; skrypty i uruchamianie programów z PDF-a nigdy nie działają. Po najechaniu myszą widać, dokąd prowadzi link;
- **dwie strony obok siebie** (menu powiększenia, na telefonie **⋯**) — jak w otwartej książce; z **Okładką osobno** pierwsza strona stoi sama, a dalej 2–3, 4–5… Brulion pamięta ten wybór na urządzeniu;
- **adnotacje** zapisane w PDF-ie (zakreślenia, notatki, pieczątki) są widoczne na stronach; zakreślenia dodasz przyciskiem **Zakreśl** przy zaznaczeniu, notatkę — **Dodaj notatkę tutaj…** w menu prawego przycisku myszy (tam, gdzie kliknięto) albo **Notatka** obok zaznaczenia; prawy przycisk (albo przytrzymanie palcem) na adnotacji zmienia tekst notatki albo ją usuwa; inne rodzaje w innej aplikacji (**Otwórz w innej aplikacji**);
- **Rysuj na tej stronie** — robi rysunek, którego podkładem jest bieżąca strona (zobacz [[Rysunki#Notatki na slajdach i PDF-ach|Notatki na slajdach i PDF-ach]]);
- **Otwórz w innej aplikacji** (w menu **⋯** albo **Więcej**) — przekazuje PDF systemowej aplikacji do PDF-ów, np. żeby go wydrukować albo dopisać adnotacje;
- **Wstecz**, `Esc` albo `Alt+←` zamyka przeglądarkę. Pod ostatnią stroną są notatki, które osadzają PDF albo do niego linkują.

PDF **chroniony hasłem** pokazuje kłódkę, nazwę i rozmiar pliku oraz pole na hasło: wpisz je i stuknij **Otwórz PDF** (albo naciśnij `Enter`). Przy złym haśle Brulion poprosi o nie jeszcze raz. Hasła nigdzie nie zapisuje — przy każdym otwarciu PDF-a trzeba je wpisać od nowa — dlatego miniatura takiego PDF-a w notatce zostaje kłódką, a **Rysuj na tej stronie** nie jest wtedy dostępne. Na Androidzie systemowy moduł PDF nie otwiera jeszcze plików z hasłem: tam zostaje komunikat „Ten PDF jest chroniony hasłem — Brulion go nie otworzy.”, a **Otwórz w innej aplikacji** przekaże plik programowi, który to umie. Uszkodzony PDF pokazuje tyle, ile się da, a strona, której nie da się narysować, mówi o tym zamiast zawieszać aplikację.

**Inne załączniki** — dokumenty Worda i LibreOffice, arkusze, prezentacje, e-booki, pliki tekstowe i CSV (`.docx`, `.xlsx`, `.pptx`, `.odt`, `.ods`, `.odp`, `.epub`, `.doc`, `.xls`, `.ppt`, `.rtf`, `.txt`, `.csv`, `.tsv`) — Brulion pokazuje tylko do odczytu jako tekst, a przycisk **Otwórz w innej aplikacji** w pasku (i w menu **Więcej**) przekazuje je programowi, który je otwiera. Brulion sprawdza przy tym nie tylko nazwę, ale i początek pliku: program, skrypt, strona HTML czy archiwum — także przemianowane na `.docx` — nigdy nie trafią do innej aplikacji.

**W przeglądarce** Brulion nie rysuje PDF-ów: osadzony PDF jest kafelkiem pliku, a kliknięcie go albo odnośnika otwiera PDF w **nowej karcie**, gdzie przewijanie, powiększanie i szukanie daje wbudowana przeglądarka PDF. Gdy przeglądarka zablokuje nową kartę, PDF się pobiera, a Brulion to mówi.

Zobacz też: [[Linki i odnośniki zwrotne|Linki i odnośniki zwrotne]], [[Skróty klawiszowe|Skróty klawiszowe]].
