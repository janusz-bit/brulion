---
tags: [dokumentacja]
brulion: document
---
# Zadania

Zadanie to punkt listy z polem wyboru. Zapis jest zgodny z wtyczką Obsidian Tasks, więc zadania zostają czytelne w innych programach.

## Statusy
| Zapis | Status |
|---|---|
| `- [ ]` | do zrobienia |
| `- [/]` | w toku |
| `- [x]` | zrobione |
| `- [-]` | anulowane |
| `- [>]` | oczekujące (odłożone) |

**Ctrl+Enter** w bloku przełącza status po kolei (brak → do zrobienia → w toku → zrobione → brak). Kliknięcie pola wyboru odhacza zadanie albo przywraca je do zrobienia. Znaczniki Logseq (`TODO`, `DOING`, `DONE`, `LATER`, `NOW`, `WAITING`, `CANCELED`) też są zadaniami.

## Wybór statusu
Każdy status możesz wybrać od razu, na trzy sposoby:

- **Menu statusu** — kliknij pole wyboru prawym przyciskiem myszy albo przytrzymaj je palcem. Menu ma pozycje Do zrobienia, W toku, Zrobione, Oczekujące, Anulowane i Bez statusu; bieżący status jest zaznaczony. Działa wszędzie, gdzie widać pole zadania: w notatce i dzienniku, w wynikach [[Zapytania|zapytań]], we wstawionych blokach, w odnośnikach zwrotnych, na stronach tagów, w kalendarzu i w widoku Zadania.
- **Klawiatura** — **Ctrl+Shift+Enter** w edytowanym (albo zaznaczonym) bloku otwiera to samo menu; strzałki wybierają status, Enter zatwierdza, Escape zamyka.
- **Polecenie `/`** — wpisz w bloku `/` i początek nazwy: „Zadanie: do zrobienia”, „Zadanie: w toku”, „Zadanie: zrobione”, „Zadanie: oczekujące”, „Zadanie: anulowane”, „Zadanie: bez statusu”. Wystarczą też słowa takie jak `/czeka`, `/odłożone`, `/anul`, `/bez`, `/todo`, `/doing`, `/done`. Tekst polecenia znika, reszta bloku i kursor zostają.

Na telefonie przytrzymaj przycisk **Zadanie** na pasku nad klawiaturą — otworzy się menu statusu (krótkie dotknięcie przełącza status po kolei).

Blok, który nie był zadaniem, staje się zadaniem. **Bez statusu** usuwa pole wyboru (i datę ✅ lub ❌), tekst zostaje zwykłym punktem listy. Zadania zapisane znacznikami Logseq zachowują swój styl: `TODO` staje się `DOING`, `LATER` — `NOW`, oczekujące to `WAITING`. Zmianę statusu w otwartej notatce cofniesz przez Ctrl+Z, a w widoku Zadania i w kalendarzu — przyciskiem „Cofnij” w powiadomieniu.

## Terminy i daty
Znaczniki można dopisać gdziekolwiek w pierwszej linii zadania:

| Znacznik | Znaczenie |
|---|---|
| `📅 2026-10-20` | termin (deadline) |
| `⏳ 2026-10-18` | zaplanowane na dzień |
| `🛫 2026-10-16` | początek |
| `✅ 2026-10-14` | data wykonania (dopisywana sama) |
| `➕ 2026-10-10` | data utworzenia |
| `⏰ 2026-10-19 18:00` | przypomnienie — zobacz [[Przypomnienia i alarmy|Przypomnienia i alarmy]] |

Po terminie, zaplanowaniu i początku możesz dopisać godzinę: `📅 2026-10-20 15:00`.

**Szybkie dodanie daty** — zadanie bez terminu ma na końcu wiersza mały przycisk z kalendarzem: na komputerze widać go, gdy wskażesz zadanie myszą albo je edytujesz, na telefonie podczas edycji zadania. Otwiera menu z pozycjami **Dziś**, **Jutro** i **Następny tydzień** (każda ze swoją datą) oraz **Wybierz datę…** z kalendarzem. Data trafia na koniec pierwszego wiersza zadania jako `📅 2026-10-20`, a `Ctrl+Z` ją cofa. W widoku **Zadania** to samo menu otwiera chip **Dodaj datę** pod takim zadaniem. Przy zadaniu, które ma już datę, ten przycisk jest **+**: otwiera okno daty gotowe do dodania przypomnienia albo alarmu, a data zostaje.

**Zmiana daty bez szukania jej w tekście** — kliknij (na telefonie stuknij) znacznik daty (📅, ⏳, 🛫, ✅, ➕, ❌): otwiera się okno daty na tej dacie, z kalendarzem i godziną — także w wynikach zapytań, we wstawionych blokach, w tabelach i w widoku **Zadania**. **+** obok **Przypomnienia** i **Alarmu** dodaje zamiast tego osobne przypomnienie albo alarm, zapisane zaraz za datą, która zostaje (zadanie ma jeden termin, więc drugiego okno nie dodaje). Prawy przycisk myszy na znaczniku albo przytrzymanie go palcem otwiera menu: „Zmień datę…”, „Dziś”, „Jutro”, „Dzień później”, „Tydzień później” i „Usuń datę”. Zmienia się tylko ta data — reszta wiersza zostaje, jak była, a zmianę cofniesz (`Ctrl+Z`). Żeby edytować tekst, kliknij obok znacznika.

Menu działa wszędzie, gdzie widać znacznik: w notatce i w dzienniku, w komórkach tabel, w wynikach [[Zapytania|zapytań]] i we wstawionych blokach (zmiana trafia wtedy do notatki, w której zadanie jest zapisane, a powiadomienie ma przycisk **Cofnij**), w widoku **Zadania** (na znacznikach pod zadaniem) i w kalendarzu (na wpisie dnia).

Znaczniki to zwykłe emoji. Gdy system nie ma czcionki z emoji (Brulion w przeglądarce, niektóre Linuksy), Brulion rysuje je własną czcionką — jednokolorowe, w kolorze tekstu.

Nie musisz znać tych znaczników na pamięć. Po wpisaniu `📅` (albo wybraniu „Termin…” z menu `/`) wystarczy napisać po polsku lub angielsku: „jutro”, „w piątek”, „za 3 dni”, „15 października”, „15.10 18:30”. Brulion wstawi datę w postaci `RRRR-MM-DD` — w pliku zawsze zostaje data, nigdy słowa.

## Priorytety
`🔺` najwyższy, `⏫` wysoki, `🔼` średni, `🔽` niski, `⏬` najniższy. Brak znacznika to zwykły priorytet. Logseqowe `[#A]`, `[#B]`, `[#C]` też są rozumiane.

Priorytet zmienisz z menu: prawy przycisk myszy na znaczniku priorytetu (na telefonie przytrzymanie) daje „Najwyższy” … „Najniższy” i „Bez priorytetu”; bieżący jest zaznaczony. Logseqowy `[#B]` zostaje w zapisie Logseqa (`[#A]`, `[#B]`, `[#C]`).

## Powtarzanie
Znacznik `🔁` z regułą: `🔁 every week`, `🔁 every 2 days`, `🔁 every month on the 15th`, `🔁 every weekday`, `🔁 every year`. Dodatek `when done` liczy następny termin od dnia wykonania, a nie od pierwotnego terminu.

Po polsku reguły można wpisać tak: „codziennie”, „co 3 dni”, „w dni robocze”, „co tydzień w poniedziałek, piątek”, „co miesiąc 15.”, „co miesiąc ostatniego”, „co rok”, „po wykonaniu”. Brulion zapisze je w postaci kanonicznej.

Po odhaczeniu zadania cyklicznego Brulion dopisuje jego następne wystąpienie nad ukończonym.

Regułę zmienisz z menu: prawy przycisk myszy na znaczniku 🔁 (na telefonie przytrzymanie) daje „Zmień regułę…”, gotowe reguły („Codziennie”, „W dni robocze”, „Co tydzień”, „Co 2 tygodnie”, „Co miesiąc”, „Co roku”), przełącznik „Od daty wykonania” (`when done`) i „Nie powtarzaj”. Zmienia się tylko reguła — w `🔁 co tydzień kupić mleko` tekst „kupić mleko” zostaje.

## Zależności między zadaniami
Zadanie może czekać na inne — zapis jak we wtyczce Obsidian Tasks: zadanie, na które się czeka, ma identyfikator `🆔 fund01`, a zadanie czekające — `⛔ fund01` (kilka identyfikatorów po przecinku: `⛔ fund01,sciany`).

```
- [ ] Wylać fundament 🆔 fund01
- [ ] Postawić ściany ⛔ fund01 📅 2026-11-20
```

Zadanie jest **zablokowane**, dopóki któreś z zadań, na które czeka (w dowolnej notatce), nie jest zrobione ani anulowane. W notatce, w wynikach zapytań i w widoku Zadania znacznik `⛔` pokazuje tekst zadania, na które się czeka — na czerwono, póki nie jest zrobione; kliknięcie zaznacza to zadanie na liście (albo otwiera jego notatkę, gdy lista go nie pokazuje). W widoku Zadania zadanie zrobione lub anulowane nigdy nie jest zablokowane i nie zgłasza problemu. Identyfikator, którego nie ma żadne zadanie, niczego nie blokuje (znacznik ma znak zapytania, widok Zadania pisze „Brakująca zależność”); zadania czekające na siebie nawzajem są oznaczone „Cykl zależności”. Następne wystąpienie zadania cyklicznego nie przejmuje jego identyfikatora: wykonanie zadania odblokowuje to, co na nie czekało.

Zależność dodasz bez pisania znaczników: w menu statusu zadania (prawy przycisk albo przytrzymanie pola wyboru) wybierz **Dodaj zależność…** i znajdź zadanie, na które to ma czekać. Brulion sam nada mu identyfikator (sześć znaków) i dopisze znaczniki w kolejności Obsidian Tasks. To samo jest w palecie poleceń (**Ctrl+K**: „Dodaj zależność zadania…”).

W [[Zapytania|zapytaniach]] `is:blocked` (`jest:zablokowane`) wybiera zadania zablokowane, a `-is:blocked` — te, które można zrobić już teraz.

## Podzadania
Zadanie z zadaniami wciętymi pod nim pokazuje licznik postępu, np. **3/5**: zrobione podzadania na tle wszystkich (na dowolnej głębokości). Anulowane podzadania się nie liczą — ani jako zrobione, ani jako czekające. Licznik widać w notatce, w wynikach zapytań i w widoku Zadania.

W widoku **Zadania** podzadania są pod swoim zadaniem, wcięte według głębokości i w kolejności z notatki (także zrobione), w sekcji tego zadania. Podzadanie pilniejsze niż ta sekcja — zaległe pod zadaniem na później albo otwarte pod zrobionym — zostaje osobno we własnej sekcji. Filtry działają na podzadania jak na każde zadanie. Zadanie z podzadaniami można je zwinąć: kliknij strzałkę przed licznikiem (**3/5**) albo naciśnij Lewo / Prawo. Zwinięcie to tylko stan widoku — nic nie jest zapisywane w pliku. Widżet na ekranie głównym Androida zostaje płaską listą.

## Licznik czasu
W menu statusu zadania jest **Uruchom licznik czasu** (i **Zatrzymaj licznik czasu**, gdy działa); w palecie poleceń — „Licznik czasu zadania” i „Zatrzymaj licznik czasu”. Działa jeden licznik naraz: uruchomienie nowego zatrzymuje poprzedni. Czas trafia do pliku, w szufladkę `:LOGBOOK:` pod zadaniem, w zapisie Logseqa — dlatego licznik przetrwa zamknięcie aplikacji i dotrze na inne urządzenia:

```
- [ ] Napisać raport
  :LOGBOOK:
  CLOCK: [2026-11-03 Tue 10:00:00]--[2026-11-03 Tue 10:25:00] =>  00:25:00
  :END:
```

Godziny są lokalne (tak jak na zegarze). Zadanie pokazuje łączny czas, np. „⏱ 1 h 05 min”, a przy działającym liczniku „od 10:00”. **Czas pracy** w widoku Zadania podsumowuje czas widocznych zadań (filtry działają) dziś, w tym tygodniu, w tym miesiącu albo w ogóle — według dni, stron, tagów albo zadań.

**Historia statusów** — w *Ustawieniach → Edytor* możesz przełączyć „Zapisuj zmiany statusu zadań” (domyślnie włączone). Każda zmiana statusu dopisuje do `:LOGBOOK:` wiersz z godziną, np. `State "DONE" from "DOING" [2026-11-03 Tue 10:25]`, a status **W toku** uruchamia licznik czasu i zatrzymuje go przy zmianie na inny — jak w Logsequ.

**Import z Logseqa** zachowuje szufladki `:LOGBOOK:` zadań, więc ich czas i historia statusów przechodzą razem z nimi. **Eksport do Obsidiana** pomija szufladki (Obsidian pokazałby je jako tekst).

## Zadania z kalendarzy CalDAV
Zadania kalendarza CalDAV (Zadania w Nextcloud, Thunderbird, Tasks.org przez DAVx⁵, Przypomnienia Apple…) mogą żyć w notatkach jako zwykłe linie zadań — zobacz [[Dziennik, kalendarz i szablony#Inne kalendarze: subskrypcje i CalDAV|Inne kalendarze]]. Trafiają na stronę kalendarza (`Kalendarze/Praca.md`), a podzadanie pod swoje zadanie:

```markdown
- [ ] Kupić mleko #zakupy ⏫ 📅 2026-11-21 ⏰ 2026-11-21 17:30 ^c8ox0d31vdpib
  Pełnotłuste, dwa kartony
```

- Status, tekst, termin 📅, data zaplanowania ⏳, priorytet, data wykonania ✅, powtarzanie 🔁, przypomnienia ⏰, **tagi na końcu** tekstu (kategorie w drugiej aplikacji) i linie pod zadaniem (jego opis) przechodzą w obie strony.
- `^…` na końcu wiąże linię z jej zadaniem w kalendarzu. Nie usuwaj go; linię możesz przenieść w dowolne miejsce notatnika.
- Nowe otwarte zadanie zapisane na stronie kalendarza trafia do kalendarza. Zadanie usunięte w drugiej aplikacji znika ze strony, a linia usunięta tutaj jest usuwana tam — chyba że druga strona w międzyczasie je zmieniła: wtedy wraca.
- Wykonanie zadania cyklicznego jak zawsze dopisuje nad nim jego następne wystąpienie; zadanie w kalendarzu przechodzi na następny termin.
- Przenieś podzadanie pod inne zsynchronizowane zadanie (albo na najwyższy poziom), a zadanie w kalendarzu pójdzie za nim przy następnej synchronizacji — i odwrotnie: zadanie, które inna aplikacja przeniosła pod inne, przenosi się też w notatce (gdy oba zadania są na tej samej stronie).

## Widok Zadania
Widok **Zadania** zbiera zadania z całego notatnika: pole szybkiego dodawania, filtry i sekcje Zaległe, Dziś, Jutro, W tym tygodniu, Później, Bez daty, Zrobione. Tekst wpisany w pole szybkiego dodawania zostaje w nim, aż go dodasz albo zamkniesz Brulion. Na komputerze aplikacja zapyta przed zamknięciem. „Pokaż jako zapytanie” zamienia bieżące filtry w blok [[Zapytania|zapytania]], który możesz wkleić do notatki. Kliknięcie tagu w zadaniu filtruje listę po tym tagu; Ctrl+kliknięcie otwiera stronę tagu, a prawy przycisk (na telefonie przytrzymanie) — menu tagu: „Filtruj po tagu”, „Otwórz stronę tagu”, „Widok tagu”, „Otwórz w panelu bocznym”, „Kopiuj tag”. Prawy przycisk albo przytrzymanie znacznika pod zadaniem (termin, zaplanowanie, początek, przypomnienie, powtarzanie, priorytet) otwiera jego menu; zmianę cofniesz przyciskiem **Cofnij** w powiadomieniu. Pod zadaniem widać też, na co czeka („Czeka na: …” — kliknięcie otwiera to zadanie), ile zadań czeka na nie, postęp podzadań i zapisany czas.

Zadania z terminami pokazuje też kalendarz ([[Dziennik, kalendarz i szablony|Dziennik, kalendarz i szablony]]).

**Ignorowanie zadań strony** — gdy pola wyboru na stronie nie są Twoimi zadaniami (lista do skopiowania, lista rzeczy do spakowania, notatki z książki), wybierz w menu strony (**⋯**, na telefonie **⋮**) **Ignoruj zadania z tej strony**. Strona dostaje właściwość `zadania: ignoruj` (`tasks: ignore` przy angielskim interfejsie), a jej zadania znikają z **Zadań**, kalendarza, zapytań o zadania i widżetów; na samej stronie działają jak dotąd, a ich przypomnienia dalej dzwonią. **Pokazuj zadania z tej strony w Zadaniach** w tym samym menu je przywraca. Zapytanie, które nazywa stronę (`page:`), dalej je pokazuje.

## Widżety na Androidzie
Na ekranie głównym telefonu postawisz widżety Brulionu (przytrzymaj puste miejsce → **Widżety** → **Brulion**):

- **Zadania — Mój dzień** — zaległe i dzisiejsze zadania jak w widoku Zadania; większy widżet pokazuje też jutrzejsze. Stuknięcie w zadanie otwiera notatkę na tym wierszu.
- **Kalendarz** — miesiąc z kropkami i agenda wybranego dnia: najpierw wpisy z godziną. Niski widżet pokazuje samą agendę.
- **Notatki** — **Dziennik dziś**, **Szybka notatka**, ulubione i ostatnie strony.

Przycisk **+** dodaje zadanie bez otwierania aplikacji: wpisz tekst, wybierz **Dziś**, **Jutro**, **Bez terminu** albo **Data…**, ewentualnie **Godzina…** (przypomnienie) i **Alarm**, i stuknij **Dodaj**. Zadanie trafia na koniec dzisiejszego dziennika — tak jak z aplikacji, na przykład `- [ ] Kupić żółty ser 📅 2026-10-28` — od razu, także gdy Brulion jest zamknięty. Słowa w tekście nie są tu datami: „jutro o 9” zostaje tekstem, dzień i godzinę wybierasz przyciskami. Gdy wpisu nie da się zapisać od razu (na przykład folder notatnika jest akurat niedostępny), czeka, a Brulion dopisze go po otwarciu — nic z tego, co wpiszesz, nie ginie.

Widżety pokazują stan z chwili, gdy Brulion był ostatnio otwarty: zmiany z innych urządzeń zobaczysz po otwarciu aplikacji. O północy same przenoszą zadania na nowy dzień. Zadanie odhaczysz w aplikacji, przyciskiem **Zrobione** w powiadomieniu przypomnienia albo dotykając kółka obok niego w widżecie **Zadania**: od razu znika z widżetu, a notatka zmieni się przy następnym otwarciu Brulionu.
