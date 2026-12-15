---
tags: [dokumentacja]
brulion: document
---
# Zapytania

Blok z językiem `query` zbiera zadania, bloki, strony albo przypomnienia z całego notatnika i pokazuje je na bieżąco. Zadania można odhaczać prosto w wynikach. Oto strony z tagiem #dokumentacja, czyli wszystkie strony tego notatnika:

```query
type:pages tag:dokumentacja sort:page
```

Wstaw zapytanie poleceniem `/Zapytanie` albo przyciskiem „Pokaż jako zapytanie” w widoku [[Zadania|Zadania]]. Domyślnie wynik ma najwyżej 500 pozycji; dodaj `limit:20`, żeby go skrócić.

## Składnia
- Warunki rozdzielasz spacjami lub nowymi liniami. **Wszystkie** warunki muszą być spełnione; wartości rozdzielone przecinkiem to „lub” (`status:todo,doing`).
- Minus przed warunkiem go odwraca: `-tag:prywatne`, `-kupić`.
- `//` zaczyna komentarz do końca linii, a linia zaczynająca się od `# ` jest komentarzem (na przykład tytułem zapytania).
- Skróty: samo słowo szuka tekstu, `#praca` to `tag:praca`, `[[Strona]]` to `ref:Strona`.
- Klucze i wartości mają odpowiedniki po angielsku, polsku i niemiecku, nie zależą od wielkości liter ani znaków diakrytycznych i można je swobodnie mieszać w jednym zapytaniu (`stan:otwarte termin:jutro`, `art:aufgaben status:offen priorität:hoch fällig:heute`). Niemieckie umlauty i `ß` można też rozpisać (`faellig:` = `fällig:`, `prioritaet:hoechste` = `priorität:höchste`, `groesse` = `größe`), a wartości ze spacjami ujmuje się w cudzysłów (`status:"do zrobienia"`, `status:"in Arbeit"`).
- Gdy zmieniasz nazwę strony albo przenosisz stronę lub folder, filtry `tag:`, `ref:`, `[[…]]`, `page:` i `path:`, które je nazywają, zmieniają się razem z nimi (nazwa ze spacją trafia w `[[…]]`: `tag:[[Mój dom]]`).

## Najważniejsze klucze
| Klucz (polskie / niemieckie odpowiedniki) | Co robi |
|---|---|
| `type:` (`typ:`, `art:`) | `tasks` / `zadania` / `aufgaben`, `blocks` / `bloki` / `blöcke`, `pages` / `strony` / `seiten` (`notizen`), `reminders` / `przypomnienia` / `erinnerungen` |
| `status:` (`stan:`, `zustand:`) | `todo` (`do-zrobienia`, `zu-erledigen`), `doing` (`w-toku`, `in-arbeit`), `done` (`zrobione`, `erledigt`, `fertig`), `cancelled` (`anulowane`, `abgebrochen`, `storniert`), `deferred` (`odłożone`, `zurückgestellt`, `verschoben`, `wartet`), `open` (`otwarte`, `offen` = todo + doing), `closed` (`zamknięte`, `geschlossen`, `abgeschlossen`), `all` (`wszystkie`, `alle`) |
| `priority:` (`priorytet:`, `prio:`, `priorität:`) | `highest` (`najwyższy`, `höchste`), `high` (`wysoki`, `hoch`), `medium` (`średni`, `mittel`), `low` (`niski`, `niedrig`), `lowest` (`najniższy`, `niedrigste`), `none` (`brak`, `keine`, `normal`) |
| `tag:` (`tags:`, `tagi:`) | tag; `projekt` łapie też `projekt/dom` (po niemiecku `tag:` również oznacza tag — dzień to `date:` / `datum:`) |
| `page:` (`strona:`, `seite:`) | strona po tytule, ścieżce albo aliasie; `this` (`ta`, `bieżąca`, `diese`, `aktuelle`, `hier`) to strona z zapytaniem |
| `path:` (`ścieżka:`, `folder:`, `pfad:`, `ordner:`) | początek ścieżki, np. `Projekty/` |
| `ref:` (`link:`, `odnośnik:`, `verweis:`) | elementy linkujące do strony albo oznaczone jej tagiem (`ref:Dom` łapie też `#dom`) |
| `due:` (`termin:`, `fällig:`, `frist:`), `scheduled:` (`zaplanowane:`, `geplant:`), `start:` (`początek:`, `beginn:`, `anfang:`), `done:` (`zrobione:`, `erledigt:`), `created:` (`utworzone:`, `erstellt:`) | warunek na datę zadania |
| `remind:` (`przypomnienie:`, `erinnerung:`) | warunek na datę przypomnienia |
| `date:` (`data:`, `dzień:`, `datum:`) | warunek na datę dziennika |
| `is:` (`jest:`, `ist:`) | `blocked`/`zablokowane`/`blockiert` — zadanie czeka na niezrobione zadanie (`⛔`), `blocking`/`blokujące`/`blockierend` — inne zadanie czeka na nie, `running`/`mierzone`/`läuft`/`laufend` — licznik czasu działa, `tracked`/`z-czasem`/`erfasst`/`mit-zeit` — ma zapisany czas; `-is:blocked` to zadania niezablokowane |
| `sort:` (`sortuj:`, `sortieren:`) | np. `sort:due,-priority` (`sortieren:fällig,-priorität`); minus odwraca; także właściwość: `sort:-koszt` (`datum::` z dwoma dwukropkami zawsze oznacza właściwość) |
| `group:` (`grupuj:`, `gruppieren:`) | `page` (`strona`, `seite`), `due` (`termin`, `fällig`, `frist`), `tag`, `status`, `priority` (`priorytet`, `priorität`)… albo właściwość: `group:etap` |
| `limit:` | maksymalna liczba wyników |
| `klucz::wartość` | właściwość — niżej |
| `view:` (`widok:`, `ansicht:`) | `table` / `tabela` / `tabelle`, `board` / `tablica` / `kanban`, `gallery` / `galeria` / `galerie` (`karten`), `calendar` / `kalendarz` / `kalender`, `list` / `lista` / `liste` — niżej |
| `columns:` (`kolumny:`, `spalten:`), `summary:` (`podsumowanie:`, `zusammenfassung:`) | kolumny widoku i ich sumy, średnie… — niżej |

## Daty w warunkach
Operatory `<`, `<=`, `>`, `>=` poprzedzają wyrażenie; bez operatora data musi mieścić się w danym dniu lub okresie. Wyrażenia dat działają po angielsku, polsku i niemiecku oraz można je mieszać; niemieckie umlauty można rozpisać (`ueberfaellig`, `naechste-woche`, `uebermorgen`), a `_` lub spacje w cudzysłowie zastępują `-` (`termin:"przyszły poniedziałek"`, `fällig:"diese Woche"`):

- dni: `today`/`dziś`/`dzisiaj`/`heute`, `tomorrow`/`jutro`/`morgen`, `yesterday`/`wczoraj`/`gestern`, `pojutrze`/`übermorgen`, `przedwczoraj`/`vorgestern`, `2026-10-15`,
- dni tygodnia (pełne nazwy w liczbie pojedynczej): `poniedziałek`…`niedziela`, `monday`…`sunday`, `montag`…`sonntag` (`sonnabend`), same oznaczają najbliższe wystąpienie po dziś, albo z `ten-`/`przyszły-`/`zeszły-`, `this-`/`next-`/`last-`, `diesen-`/`nächsten-`/`letzten-`/`kommenden-` (np. `termin:piątek`, `fällig:nächsten-montag`),
- przesunięcia: `+7d`, `-2w`, `+1m`, `+1y` (po polsku także `+2t`, `+1r`, `+3dni`, `+2tyg`; po niemiecku `+7tage`, `+1tag`, `-2tagen`, `-2wochen`, `+1monat`, `+1j`, `+1jahr` — `+2t` zostaje polskie dla tygodni),
- okresy: `this-week`, `next-week`, `last-week`, `this-month`, `next-month`, `last-month`, `this-year`, `next-year`, `last-year` (po polsku `ten-tydzień`, `przyszły-miesiąc`, `ten-rok`…; po niemiecku `diese-woche`, `nächste-woche`, `letzte-woche`, `vorwoche`, `dieser-monat`/`nächsten-monat`/`letzter-monat`, `vormonat`, `dieses-jahr`/`nächstes-jahr`/`letztes-jahr`, `vorjahr`…),
- zakres: `today..+7d`, `heute..nächste-woche`, `2026-10-13..2026-10-16`,
- słowa (bez operatora): `overdue` / `zaległe` / `überfällig` (`verspätet`), `none` / `brak` (`bez`) / `keine` (`kein`, `ohne`), `any` / `dowolna` / `beliebig` (`vorhanden`).

Przykład: `due:<=+7d` (albo `fällig:<=+7tage`) oznacza „termin w ciągu tygodnia, łącznie z zaległymi”.

## Przykłady
- `type:tasks status:open tag:praca due:<=+7d sort:due` — otwarte zadania z tagiem #praca na najbliższy tydzień,
- `remind:this-week` — przypomnienia na ten tydzień,
- `type:pages tag:projekt sort:page` — strony projektów,
- `ref:this` — bloki, które linkują do tej strony albo mają jej tag,
- `type:tasks ref:this status:open group:page` — otwarte zadania powiązane z tą stroną, pogrupowane,
- `status:open -is:blocked sort:due` — to, co można zrobić już teraz (bez zadań, które na coś czekają).

Zobacz też [[Przypomnienia i alarmy|Przypomnienia i alarmy]]. Jeśli w zapytaniu jest błąd, w miejscu wyników pojawia się opis, co poprawić.

## Właściwości
Dwa dwukropki filtrują po właściwości — strony (jej nagłówka YAML albo linii `klucz:: wartość` na początku) albo bloku (jego własnych linii `klucz:: wartość`, a gdy ich nie ma — rodzica, a potem strony):

- `status::zrobione`, `status::"w toku"` — tekst (wielkość liter i polskie znaki bez znaczenia); lista pasuje, gdy pasuje któryś jej element,
- `koszt::>100`, `koszt::<=1200`, `koszt::100..200` — liczby jak liczby,
- `termin::<dziś`, `termin::ten-tydzień`, `termin::dziś..+7d` — daty, jak w warunkach na daty wyżej,
- `właściciel::[[Jan Kowalski]]` — link do tej strony (działa też alias),
- `pilne::tak`, `pilne::nie` (także `true` / `false`, `yes` / `no`, `ja` / `nein`, `wahr` / `falsch`) — pole wyboru,
- `nazwa::*dom*` — wzorzec,
- `termin::brak` (`none`, `puste`, `keine`, `leer`) — nie ma takiej właściwości (albo jest pusta), `ocena::dowolna` (`any`, `exists`, `beliebig`, `vorhanden`) — jest,
- `-status::zrobione` — wszystko poza tym; wartości po przecinku to „lub”: `status::planowany,"w toku"`.

Klucz nie zależy od wielkości liter ani polskich znaków (`budzet::` znajdzie `Budżet`); klucz ze spacjami bierzesz w cudzysłów: `"termin oddania"::2026-11-01`. Dla stron `sort:` i `group:` przyjmują też nazwy właściwości (`type:pages sort:-koszt group:status`); `status::` z dwoma dwukropkami zawsze oznacza właściwość, także przy zadaniach.

```text
type:pages tag:projekt status::"w toku",planowany koszt::>100 sort:-koszt
type:tasks etap::zakupy status:open
```

## Widoki: tabele, tablice, galerie, kalendarze
`widok:` pokazuje wyniki inaczej — i pozwala je zmieniać na miejscu:

- `widok:tabela` — tabela: `kolumny:` wybiera kolumny (`tytuł`, `status`, `termin`, `tagi`, `ścieżka`, `zmieniono`… albo dowolna właściwość), a kolumna `"Brutto = koszt * 1.23"` to formuła (funkcje Dataview: `round`, `dateformat`, `length`…). `podsumowanie:koszt=suma,ocena=średnia` dodaje wyniki pod kolumnami (także `min`, `maks`, `mediana`, `liczba`, `unikalne`, `najwcześniej`, `najpóźniej`…). Kliknij komórkę, żeby ją zmienić: Brulion zapisuje tę jedną właściwość w stronie (albo linię `klucz::` zadania) i nie rusza reszty; na tej stronie cofa to Ctrl+Z, a zmiana innej strony ma **Cofnij** w komunikacie. Kliknięcie nagłówka kolumny sortuje po niej; jej menu (prawy przycisk, długie przytrzymanie) przesuwa ją albo ukrywa; **Kolumny** dodaje nową. To zmienia `sort:` i `kolumny:` samego zapytania.
- `widok:tablica` — tablica (kanban): kolumny według `grupuj:` (zadania domyślnie według stanu), karty przeciągasz myszą do innej kolumny — na telefonie po przytrzymaniu palca na karcie. Upuszczenie karty zapisuje wartość kolumny: stan zadania albo właściwość (`grupuj:etap`). **+** w kolumnie dodaje stronę (albo zadanie) z tą wartością.
- `widok:galeria` — karty z okładką strony albo jej pierwszym obrazkiem.
- `widok:kalendarz` — miesiąc z wierszami w ich datach (zadania według terminu, strony według właściwości z datą albo `grupuj:właściwość`); przeciągnij wpis na inny dzień, żeby go przenieść; strzałki zmieniają miesiąc.
- `widok:lista` — jeden wiersz w linii.

**+** u góry tworzy nowy wiersz: stronę w folderze z `ścieżka:` zapytania, z jego `tag:` i wartościami filtrów `klucz::wartość` — albo, dla zadań, zadanie na tej stronie.

Spróbuj: tablica niżej pokazuje zadania tej strony według stanu — przeciągnij kartę do „Zrobione”:

```query
type:tasks page:this widok:tablica
```

- [ ] Przeczytać o widokach
- [/] Wypróbować tablicę
- [ ] Zrobić tabelę moich projektów

```text
type:pages tag:projekt widok:tabela sortuj:-koszt
kolumny:tytuł,status,koszt,termin,"Brutto = koszt * 1.23"
podsumowanie:koszt=suma
```

## Bazy z Obsidiana (Bases)
Plik `.base` z Obsidiana otwiera się w Brulionie jako strona z widokami (tabela, karty, lista, tablica kanban oraz interaktywna mapa offline wyświetlająca notatki z właściwościami `coordinates` albo `latitude`/`longitude`). Filtry (`file.hasTag("książka")`, `file.inFolder("Książki")`, `status != "przeczytana"`), formuły (`cena.toFixed(2)`, `if(…)`), nazwy wyświetlane, sortowanie, grupy, limity i podsumowania działają jak w Obsidianie. Notatka pokazuje widok bazy tam, gdzie ją osadza — `![[Książki.base]]` albo `![[Książki.base#Czytam]]` dla widoku o tej nazwie — a blok kodu z językiem `base` pokazuje YAML bazy wprost w notatce. Zmiana komórki albo przeciągnięcie karty zapisuje właściwość notatki, a zmiana sortowania lub kolumn zapisuje je z powrotem w bazie — zmieniają się tylko te linie. Wyrażenia regularne i funkcje wtyczek mówią, że nie są obsługiwane, zamiast się psuć.

## Tabela bazy z klawiatury
Tabela bazy to siatka komórek, w której pracujesz bez myszy, jak w arkuszu kalkulacyjnym. Kliknij komórkę albo dojdź do tabeli klawiszem Tab: ta komórka ma **kursor komórki** — niebieską ramkę narysowaną wewnątrz niej. Na macOS wszędzie zamiast Ctrl naciskasz Cmd; wszystkie klawisze znajdziesz w [[Skróty klawiszowe#Tabela bazy|Skrótach klawiszowych]].

- **Poruszanie się:** strzałki przechodzą z komórki do komórki i zatrzymują się na krawędzi tabeli; **Home** / **End** idą do pierwszej / ostatniej komórki wiersza, **Ctrl+Home** / **Ctrl+End** — do pierwszej / ostatniej komórki tabeli. **Tab** / **Shift+Tab** przechodzą do następnej / poprzedniej komórki i dalej do następnego / poprzedniego wiersza; za ostatnią komórką (przed pierwszą) fokus wychodzi z tabeli, więc klawiatura nigdy w niej nie utknie.
- **Zaznaczanie:** przytrzymaj **Shift** ze strzałkami, Home albo End — albo kliknij komórkę z Shiftem — żeby zaznaczyć prostokąt między komórką, od której zaczynasz, a kursorem; **Ctrl+A** zaznacza wszystkie komórki, **Esc** wraca do jednej komórki z kursorem. Zaznaczenie kilku komórek jest wypełnione kolorem zaznaczenia.
- **Edycja:** **Enter** albo **F2** otwiera komórkę, tak samo pisanie — to, co wpiszesz, zastępuje wartość komórki (komórka z datą otwiera się ze swoją datą). W polu **Enter** zapisuje, **Tab** / **Shift+Tab** zapisują i przechodzą do następnej / poprzedniej komórki, **Esc** porzuca to, co wpisano, a kliknięcie gdzie indziej zapisuje. Na polu wyboru **spacja** albo **Enter** zaznacza je lub odznacza; na linku w pierwszej kolumnie **Enter** otwiera notatkę wiersza. **Delete** albo **Backspace** czyści zaznaczone komórki (pole wyboru zostaje odznaczone).
- **Kopiowanie i wklejanie:** **Ctrl+C** kopiuje zaznaczone komórki jako tekst rozdzielany tabulatorami, a **Ctrl+X** je wycina — wklej je do arkusza kalkulacyjnego (Excel, LibreOffice, Arkusze Google), a trafią do komórek; komórki skopiowane tam wklejają się z powrotem do tabeli. **Ctrl+V** wypełnia komórki od lewej górnej komórki zaznaczenia tak daleko, jak sięgają skopiowany blok i tabela; nic nie jest zapisywane poza krawędzią tabeli. Jedna skopiowana wartość wypełnia całe zaznaczenie, a blok powtarza się w zaznaczeniu, które jest jego całkowitą wielokrotnością. Komórki, których nie da się edytować (formuła, pole pliku, np. jego nazwa), zostają bez zmian; pole wyboru przyjmuje `true` / `false`, `1` / `0`, `yes` / `no` albo `x`.
- **Cofanie:** **Ctrl+Z** cofa ostatni krok, a **Ctrl+Y** (albo Ctrl+Shift+Z) go ponawia. Wklejenie, wycięcie albo Delete na wielu komórkach to jeden krok: jedno Ctrl+Z — albo **Cofnij** w powiadomieniu, które się wtedy pojawia — przywraca wszystkie te komórki. Tabela pamięta ostatnie 100 kroków, dopóki baza jest otwarta.
- **Podczas zapisu:** zapisywana komórka na chwilę szarzeje; komórka, której zmiany nie udało się zapisać, dostaje czerwoną ramkę, a powiadomienie mówi, ilu komórek nie zmieniono.

Nagłówki grup i wiersz podsumowań nie są komórkami siatki, a wiersze zwiniętej grupy są pomijane.

## Zapytania Dataview z Obsidiana
Skarbiec współdzielony z Obsidianem często ma zapytania wtyczki Dataview. Brulion pokazuje także ich wyniki: blok kodu z językiem `dataview` wypisuje strony, tabelę albo zadania, tylko do odczytu — odhaczyć można jedynie zadania.

```text
TABLE status, budżet AS "Budżet" FROM #projekt WHERE status != "zrobione" SORT budżet DESC
```

- `LIST`, `TABLE` (kolumny z `AS "nazwa"`, `WITHOUT ID` ukrywa kolumnę ze stroną), `TASK` i `CALENDAR` (niżej),
- `FROM #tag`, `FROM "Folder"`, `FROM [[Strona]]` (strony, które do niej linkują), łączone przez `AND`, `OR` i `-`,
- `WHERE`, `SORT … DESC`, `GROUP BY`, `FLATTEN`, `LIMIT`,
- pola z nagłówka YAML i z linii `klucz:: wartość` oraz `file.name`, `file.mtime`, `file.tags`, `file.tasks`…,
- daty, np. `date(today) + dur(7 days)`, i funkcje Dataview (`contains`, `length`, `round`, `dateformat`…).

`CALENDAR termin` pokazuje miesiąc z kropką dla każdej strony w dniu jej daty (tu pola `termin`; `file.day` to data notatki dziennej). Strzałki zmieniają miesiąc; dotknij dnia, żeby otworzyć jego stronę albo wybrać jedną z jego stron.

**Zapytanie w tekście** to kod w linii zaczynający się od `=`, jak w Dataview: ta strona nazywa się `= this.file.name`, a za tydzień będzie `= date(today) + dur(1 week)`. Pokazuje wartość, a w pliku zostaje zapytanie. Ten sam kod to także [[Obliczenia#Rachunki w tekście|rachunek w tekście]]: gdy kalkulator ma wynik (`= 52 * 7`), widać ten wynik; Dataview czyta tylko to, czego kalkulator nie umie policzyć.

Brulion czyta te zapytania sam i nigdy nie uruchamia skryptów: bloki `dataviewjs` i zapytania `$= …` zostają kodem (to JavaScript), a funkcje z wyrażeniami regularnymi mówią, że nie są obsługiwane.
