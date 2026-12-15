---
tags: [dokumentacja]
brulion: document
---
# Fiszki

Fiszka to pytanie z odpowiedzią, które chcesz zapamiętać: słówko, stolica, data, wzór. Brulion pyta o każdą fiszkę tuż przed tym, zanim byś ją zapomniał — o łatwą rzadko, o trudną częściej — więc kilka minut dziennie wystarcza, żeby pamiętać setki fiszek. Termin powtórki wyznacza algorytm **FSRS**, ten sam, którego używa Anki.

Fiszki to zwykłe wiersze Twoich notatek, zapisane tak, jak zapisują je wtyczka **Spaced Repetition** Obsidiana i **Logseq**, więc notatnik wspólny z tymi aplikacjami działa w obu: każda powtórka zapisuje się obok swojej fiszki, w ich własnym formacie. Fiszki to [[Rozszerzenia|rozszerzenie]] wbudowane w Brulion i włączone od początku; **Ustawienia → Rozszerzenia → Fiszki** je wyłączają i włączają, ustawiają, ile nowych fiszek dziennie się uczysz i jakie tagi robią z notatki talię.

## Jak pisać fiszki
Notatka staje się **talią**, gdy ma tag `#fiszki` (albo `#flashcards`, albo tag pod nim: `#fiszki/hiszpański`) — gdziekolwiek: we właściwościach albo w osobnym wierszu. W takiej notatce:

| Piszesz | Dostajesz |
|---|---|
| `Stolica Peru::Lima` | fiszkę: pytanie przed `::`, odpowiedź po nim |
| `żółw:::turtle` | dwie fiszki, w obie strony: żółw → turtle i turtle → żółw |
| pytanie, wiersz `?`, odpowiedź | fiszkę z kilku wierszy; odpowiedź kończy się na pustym wierszu |
| pytanie, wiersz `??`, odpowiedź | to samo, w obie strony |
| `Najwyższe są ==Rysy== w ==Tatrach==.` | lukę: fiszkę na każdą zakreśloną część, którą pytanie ukrywa jako `[…]` |
| `W ==2;;Toruniu== urodził się ==1;;Kopernik;;astronom==` | luki z numerami: fiszkę na każdy numer; tekst po `;;` to podpowiedź pokazana zamiast `[…]` |
| `{{c1::Żółw::zwierzę}} jest powolny` | luki Anki, numerowane tak samo |

Wiersz w rodzaju `stolica:: Warszawa` — jedno słowo, `::` i spacja, nie punkt listy — to właściwość, nie fiszka; napisz `stolica :: Warszawa` albo `- stolica:: Warszawa`. Fiszki w kodzie — w blokach i w `kodzie w wierszu` — się nie liczą.

W **Logsequ** fiszka to blok z tagiem `#card`: blok jest pytaniem, a bloki pod nim odpowiedzią. `{{cloze Paryż}}` w nim jest ukryte, gdy padnie pytanie, a `{{cloze Paryż \\ miasto}}` pokazuje podpowiedź `(miasto)`. Fiszki z Logseqa działają w Brulionie bez zmian.

## Fiszki z obrazem
Obraz też może być fiszką: zakryj jego części i pytaj, co jest pod nimi — części serca, miasta na mapie, kości dłoni. Wstaw obraz w osobnym wierszu notatki z talią (`![[Serce.png]]`), otwórz **Fiszki → Obrazy**, wybierz go i przeciągnij po nim, żeby narysować maskę na każdej części. Każdej masce nadaj **etykietę** — odpowiedź — i, jeśli chcesz, **podpowiedź**; maski jednej **grupy** są pytane razem, a każda grupa to osobna fiszka. **Zapisz maski** wpisuje je do notatki pod obrazem:

```markdown
Serce — budowa
![[Serce.png]]
%%occlusion 1 10 10 20 10;;Aorta;;tętnica%%
%%occlusion 2 50 50 10 10;;Lewa komora%%
```

Każdy wiersz `%%occlusion …%%` to jedna maska: jej grupa, potem gdzie jest i jaka jest duża, w procentach obrazu, potem etykieta i podpowiedź. To komentarz Obsidiana, więc Obsidian pokazuje sam obraz. W sesji maski fiszki zakrywają obraz — maski innych grup są tylko obrysowane — a **Pokaż odpowiedź** odsłania je z etykietami. **Powiększ obraz** go powiększa; **Edytuj maski** otwiera go znów w edytorze.

## Ustawienia fiszek
Wtyczka Spaced Repetition pozwala zmienić sposób zapisu fiszek i Brulion ma te same ustawienia. Są zapisane w notatniku (w jego `.brulion/config.json`), więc każde urządzenie czyta Twoje notatki tak samo — **Ustawienia → Rozszerzenia → Fiszki**:

- **Separatory** — tekst między pytaniem a odpowiedzią (`::`, a w obie strony `:::`) i wiersz dzielący fiszkę z kilku wierszy (`?`, a w obie strony `??`) mogą być dowolne, na przykład `->` i `<->`. Puste pole wyłącza separator.
- **Koniec fiszki z kilku wierszy** — ustaw na przykład `---`, a fiszka trwa do wiersza, w którym jest tylko to, więc może mieć puste wiersze.
- **Luki** — oprócz zakreśleń, jak w `a ==b==`, lukami mogą być tekst `**pogrubiony**` albo w `{{klamrach}}`; luki Anki, `{{c1::…}}`, są zawsze. W notatce-talii edytor rysuje każdą lukę tak, jak zapyta o nią fiszka — odpowiedź nad przerywaną koralową linią, obok jej numer i podpowiedź — a pogrubienie poza talią zostaje zwykłym pogrubieniem.
- **Foldery jako talie** — każda notatka w folderze jest czytana, z tagiem czy bez, a jej fiszki są w talii tego folderu: `Języki/Hiszpański` staje się `#języki/hiszpański`.
- **Tagi notatek do powtórki** — który tag sprawia, że cała notatka jest do powtórki (domyślnie `#review`; zob. „Notatki do powtórki” niżej).

## Talie
**Fiszki** na pasku bocznym (i na dolnym pasku telefonu, gdy je tam wybierzesz) pokazują, ile fiszek czeka dziś — ta sama liczba jest na ich ikonie. Karta **Talie** pokazuje talie **według tagów** — `#fiszki/hiszpański` z podtaliami pod nim —, **według stron** albo **według folderów**, każdą z liczbą fiszek do powtórki i nowych, których możesz się dziś nauczyć. Stuknięcie talii zaczyna jej sesję; jej menu **⋯** daje też naukę z wyprzedzeniem i statystyki talii. **Ucz się wszystkich** (albo Enter) to nauka wszystkich talii naraz.

Żeby uczyć się tylko fiszek ze strony, którą czytasz, uruchom **Powtórz fiszki z tej strony** z palety poleceń (Ctrl+K).

## Sesja
Fiszka pokazuje pytanie, duże, a nad nim stronę i nagłówki, z których pochodzi. Przypomnij sobie odpowiedź, potem:

- **Pokaż odpowiedź** (spacja) — odpowiedź pojawia się pod kreską; z włączonym **Wpisuj odpowiedź** (*Ustawienia → Rozszerzenia → Fiszki*) najpierw ją wpisujesz, a **Sprawdź** mówi, czy była dobra;
- oceń, jak dobrze ją znałeś: **Znowu** (1) — zapomniałeś, **Trudne** (2), **Dobrze** (3), **Łatwe** (4). Każdy przycisk mówi, kiedy fiszka wróci: nowa za minutę albo dziesięć, dopóki jej nie umiesz, znana za dni, tygodnie, miesiące;
- **Cofnij** (U) cofa ostatnią ocenę — fiszka wraca z pokazaną odpowiedzią;
- **Edytuj** otwiera notatkę w wierszu fiszki; menu **⋯** potrafi zacząć fiszkę od nowa.

Nowe fiszki przychodzą po powtórkach, najwyżej 20 dziennie (Ustawienia zmieniają tę liczbę). Gdy wszystko zrobione, Brulion mówi, kiedy następna powtórka; **Ucz się z wyprzedzeniem** daje jutrzejsze powtórki, a możesz też nauczyć się dziesięciu kolejnych nowych fiszek. Karta **Statystyki** pokazuje, ile fiszek oceniłeś każdego dnia, ile powtórek zapamiętałeś (celem jest około 90 %), ile fiszek jest nowych, w nauce, młodych i dojrzałych i ile wróci w kolejnych dniach.

## Notatki do powtórki
Nie wszystko jest pytaniem. Żeby od czasu do czasu wrócić do całej notatki — artykułu, planu, strony z notatek — oznacz ją tagiem **`#review`** (własny tag ustawisz w ustawieniach). Na karcie **Talie** pojawia się wpis **Notatki do powtórki** z liczbą notatek na dziś i nowych; dotknięcie otwiera je po kolei: notatka wygląda tak, jak się czyta, można ją przewijać, a **Edytuj** otwiera ją w edytorze.

Przeczytaj, potem oceń, jak dobrze ją znasz: **Trudne** (1), **Dobrze** (2) albo **Łatwe** (3) — każdy przycisk pokazuje, za ile dni notatka wróci. **Pomiń** (S) zostawia notatkę na później, **Cofnij** (U) cofa ostatnią ocenę. Notatka, której jeszcze nie powtarzałeś, jest nowa; ta, której termin minął, idzie pierwsza — najdłużej czekająca najwcześniej.

Stan trafia do właściwości notatki, tak jak zapisuje go wtyczka Spaced Repetition, a nic innego w notatce się nie zmienia:

```markdown
---
tags: [review]
sr-due: 2026-11-23
sr-interval: 3
sr-ease: 250
---
```

`sr-due` to dzień, w którym notatka wraca, `sr-interval` — dni między dwiema ostatnimi powtórkami, `sr-ease` — jak łatwa jest dla Ciebie notatka (250 = 2,5×; Łatwe podnosi, Trudne obniża). Wtyczka lekko rozkłada notatki na kolejne dni, żeby sto notatek powtórzonych jednego dnia nie wróciło wszystkie naraz. Te liczby — bazowa łatwość, premia za „łatwe”, odstęp po „trudne”, najdłuższy odstęp i rozkładanie na dni — to ustawienia notatnika: *Ustawienia → Rozszerzenia → Fiszki*, jak we wtyczce.

Nowa notatka nie zaczyna od samej bazowej łatwości: jak we wtyczce, Brulion patrzy na notatki, do których prowadzą jej linki, i te, które linkują do niej, i zaczyna ją bliżej ich łatwości — tym bliżej, im więcej linków i im ważniejsze w notatniku są te notatki (ich PageRank) — a potem w pół drogi do łatwości jej własnych fiszek, jeśli je ma. Notatki na jeden dzień i nowe notatki przychodzą od najważniejszych.

## Gdzie zapisują się powtórki
Po powtórce wiersz fiszki dostaje na końcu komentarz — niewidoczny w Brulionie, w trybie czytania Obsidiana i w Logsequ:

```markdown
Stolica Peru::Lima <!--SR:!fsrs,2026-11-23T08:00:00.000Z,3,3.17,5.28,2,2,0,0,2026-11-20T08:00:00.000Z-->
```

To własny format wtyczki Spaced Repetition, więc wtyczka ustawiona na FSRS kontynuuje od niego (a fiszki, które zaplanowała algorytmem SM-2 — `<!--SR:!2026-11-25,10,250-->` — Brulion też kontynuuje). Fiszka z Logseqa dostaje właściwości Logseqa `card-…::`, więc Logseq wie, kiedy o nią zapytać. Sam tekst fiszki nigdy się nie zmienia.

Każda ocena to też wiersz dziennika powtórek, jednej strony na miesiąc: `Fiszki/Powtórki 2026-11` (w angielskim notatniku `Flashcards/Reviews 2026-11`). Z niego biorą się statystyki; możesz go usunąć w każdej chwili, wtedy tylko statystyki zaczną się od nowa.

Gdy już trochę powtarzasz (co najmniej 64 powtórki w odstępie dnia lub więcej), **Ustawienia → Rozszerzenia → Fiszki → Dopasuj do moich powtórek** dopasowuje FSRS do Twojej pamięci: czyta dziennik powtórek i szuka parametrów, które najlepiej przewidują, co zapamiętałeś, a co zapomniałeś. Zostają w notatniku, więc każde urządzenie planuje potem z nimi; **Użyj domyślnych** wraca do parametrów samego FSRS.

Powtórka zmienia jeden wiersz, więc dwa urządzenia, które powtarzają różne fiszki jednej notatki, scalają się czysto przez Nextcloud, a gdy powtórzysz tę samą fiszkę na obu, zostaje późniejsza powtórka. Z Syncthingiem dzieje się to samo, gdy scalisz kopię konfliktu w centrum synchronizacji.

Jeśli korzystasz z odmiany **recall** wtyczki Spaced Repetition i trzyma ona stan w `tracked_files.json` (w `.obsidian/plugins/obsidian-spaced-repetition-recall/` albo tam, gdzie wskazują jej ustawienia), Brulion czyta i ten stan, i zapisuje w nim każdą powtórkę, nie zmieniając niczego innego w pliku — możesz więc uczyć się dalej w obu aplikacjach.

> [!tip] Z wiersza poleceń
> `brulion-cli card due` wypisuje fiszki do nauki, a `brulion-cli card review <id> dobrze` ocenia jedną — tak może Cię przepytać agent AI; podobnie `brulion-cli card notes --due` i `brulion-cli card review-note <strona> dobrze` dla notatek do powtórki; zobacz [[Wiersz poleceń i agenci AI]].

## Spróbuj
Ta strona też jest talią: fiszki poniżej czekają w **Fiszkach**.

#fiszki/brulion

Gdzie Brulion zapisuje powtórkę fiszki?::obok fiszki, w komentarzu wtyczki Spaced Repetition
Jaki algorytm wyznacza terminy powtórek?::FSRS
Co cofa Cofnij w sesji?
?
Ostatnią ocenę — fiszka wraca z pokazaną odpowiedzią.

Brulion pyta o fiszkę tuż przed tym, zanim byś ją ==zapomniał==.
