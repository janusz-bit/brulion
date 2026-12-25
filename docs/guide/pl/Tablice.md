---
tags: [documentation]
aliases: [Tablica, Kanwa, Canvas, Obsidian Canvas, JSON Canvas, Mapa myśli, Tablica korkowa]
brulion: document
---
# Tablice

**Tablica** (canvas) to biała tablica: karty rozłożone swobodnie na nieskończonej powierzchni i połączone liniami. Kartą może być krótki tekst (Markdown), jedna z twoich notatek, inny plik notatnika albo adres strony internetowej. Grupy obejmują kilka kart ramką z etykietą. Przydaje się do planowania projektu, map myśli, tablic inspiracji, mapy powiązań między notatkami albo ściany karteczek przed egzaminem.

Tablica to plik `.canvas` w otwartym formacie **JSON Canvas** — tym samym, którego używa Obsidian Canvas. Tablica zrobiona w Obsidianie otwiera się i daje edytować w Brulionie, i odwrotnie; Brulion zmienia tylko to, co zmienisz, a resztę pliku zostawia bajt w bajt (także ustawienia wtyczek Obsidiana, których nie zna).

## Nowa tablica
- W widoku **Tablica** przycisk **Nowa tablica** tworzy pustą tablicę w głównym folderze notatnika i ją otwiera. Jej plik dostaje nazwę z numerem (`canvas-….canvas`). Tablic nie ma na liście stron na pasku bocznym: żeby zmienić nazwę, zmień nazwę pliku w folderze notatnika albo w Obsidianie.
- Tablica otwiera się z listy u góry widoku **Tablica**, z linku `[[Plan.canvas]]`, z wyszukiwania i z szybkiego przełącznika (`Ctrl+O`). Ta, którą doda inny program albo synchronizacja, sama pojawia się na tej liście.

## Dodawanie kart
- **Dodaj kartę** kładzie na tablicy kartę tekstową; kliknij ją dwukrotnie, żeby pisać. Tekst to Markdown: nagłówki, listy, `**pogrubienie**`, `[[linki]]`, `#tagi`, zadania.
- **Dodaj notatkę** pozwala wybrać stronę notatnika, **Dodaj link WWW** przyjmuje adres, a **Dodaj grupę** dodaje ramkę z etykietą.
- Żeby połączyć dwie karty, zaznacz jedną, naciśnij **Połącz** i kliknij drugą.

## Co pokazują karty
- **Karta tekstowa** pokazuje sformatowany Markdown.
- **Karta notatki** pokazuje tytuł strony, jej pierwsze tagi i właściwości oraz początek tekstu. Kliknij ją dwukrotnie albo kliknij jej tytuł, żeby otworzyć stronę.
- Obrazy, rysunki, PDF-y i inne pliki na tablicy zrobionej w Obsidianie pokazują swoją nazwę. Linki WWW pokazują adres, a kliknięcie go otwiera.

## Poruszanie się
- **Przesuwanie tablicy**: przytrzymaj `Spację` i przeciągnij albo przeciągnij środkowym przyciskiem myszy. Na ekranie dotykowym przeciągnij jednym palcem.
- **Powiększ** i **Pomniejsz** są na pasku narzędzi, a **Dopasuj** pokazuje całą tablicę, o ile mieści się przy 35%.
- Na telefonie **Narzędzia** na pasku pokazują przyciski cofania, siatki, eksportu i powiększenia.

## Zaznaczanie i edycja
- Kliknij kartę albo linię, żeby ją zaznaczyć; `Shift`+kliknięcie dodaje kartę do zaznaczenia. Myszą przeciągnij po pustym miejscu, żeby zaznaczyć kilka kart prostokątem; `Ctrl+A` zaznacza wszystkie.
- Przeciągnij zaznaczone karty, żeby je przesunąć. Przeciągnij prawy dolny róg karty, żeby zmienić jej rozmiar. **Przyciągaj do siatki** wyrównuje przy tym karty.
- Kliknij dwukrotnie kartę tekstową albo grupę, żeby zmienić jej tekst; `Esc` albo kliknięcie obok kończy edycję.
- Gdy zaznaczona jest jedna karta, na pasku narzędzi są **Połącz**, kolory i **Usuń kartę**. Gdy zaznaczona jest linia, są pole etykiety, kolory i **Usuń**.
- Gdy zaznaczonych jest kilka kart, pasek na tablicy wyrównuje je, rozmieszcza równo, koloruje, duplikuje albo usuwa.
- **Cofnij** i **Ponów** (`Ctrl+Z`, `Ctrl+Shift+Z`) działają dla każdej zmiany oprócz etykiety i koloru linii. `Ctrl+D` duplikuje zaznaczone karty, a `Del` je usuwa.
- Strzałki przesuwają zaznaczone karty o jeden punkt, z `Shift` o dziesięć, a przy włączonej siatce o jej krok; `Esc` czyści zaznaczenie.

## Linki, wyszukiwanie i zmiana nazw
- Notatki na tablicy i `[[linki]]` w jej kartach tekstowych liczą się jako linki: **odnośniki** notatki pokazują tablicę (kliknięcie ją otwiera), graf też.
- **Wyszukiwanie** znajduje tablice po tekście ich kart; wynik otwiera tablicę.
- Gdy **zmienisz nazwę albo przeniesiesz** stronę lub plik, każda tablica, która go pokazuje albo do niego linkuje, nadąża: Brulion zmienia ścieżkę w pliku tablicy.
- Zadania i przypomnienia napisane na karcie tablicy są tam tylko tekstem: nie pojawiają się w **Zadaniach** i nigdy nie dzwonią.
- **Portale Advanced Canvas** z Obsidiana (`portal`, `interdimensionalEdges`) pokazują miniaturowy podgląd docelowej tablicy (tylko do odczytu) z otwieraniem kliknięciem, chronią przed brakującymi albo cyklicznymi odwołaniami i zachowują bezstratnie wszystkie pola wtyczki przy zapisie.

## Zapis, synchronizacja i eksport
- Tablica zapisuje się sama chwilę po każdej zmianie. Gdy inne urządzenie albo Obsidian zmieni ją, kiedy jest otwarta, obie wersje łączą się karta po karcie. Jeśli jej plik jest uszkodzony albo zsynchronizowany tylko w części, zostaje taki, jaki jest: Brulion mówi o tym, zatrzymuje Twoje zmiany i zapisuje je, gdy plik da się znowu odczytać.
- Gdy ta sama tablica zmieniła się na dwóch urządzeniach, synchronizacja scala ją karta po karcie (karta przesunięta na jednym i poprawiona na drugim zachowuje obie zmiany). Gdy to niemożliwe, wybierz w oknie **Konflikty synchronizacji**, którą wersję zachować. **Zachowaj obie** łączy karty obu na jednej tablicy; gdy jeden z plików jest uszkodzony, można zachować tylko jedną wersję.
- **Eksportuj** na pasku narzędzi → **Eksportuj PNG** albo **Eksportuj SVG** pobiera obraz całej tablicy albo **Tylko zaznaczone karty**.

> [!example] Spróbuj
> W widoku **Tablica** naciśnij **Nowa tablica**, potem dwa razy **Dodaj kartę**, rozsuń karty i połącz je.
