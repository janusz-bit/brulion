#include "demovault.h"

#include "dates/languages.h"
#include "markdown/journal.h"
#include "text/text.h"
#include "vault/vault.h"
#include "vault/vaultconfig.h"

#include <QDir>
#include <QDirIterator>
#include <QFile>
#include <QHash>
#include <QJsonObject>
#include <QSet>

#include <algorithm>

using namespace Qt::StringLiterals;

namespace brulion::shell {

namespace {

QString iso(QDate d)
{
    return d.toString(Qt::ISODate);
}

/// The next `dayOfWeek` strictly after `from`.
QDate nextWeekday(QDate from, int dayOfWeek)
{
    int delta = (dayOfWeek - from.dayOfWeek() + 7) % 7;
    return from.addDays(delta == 0 ? 7 : delta);
}

/// The next 10th of a month (today when it is the 10th).
QDate nextTenth(QDate from)
{
    if (from.day() <= 10)
        return QDate(from.year(), from.month(), 10);
    const QDate next = from.addMonths(1);
    return QDate(next.year(), next.month(), 10);
}

/// `text` with each "{name}" of `vars` replaced by its value.
QString fill(QStringView text, const QHash<QString, QString> &vars)
{
    QString out = text.toString();
    for (const auto &[name, value] : vars.asKeyValueRange())
        out.replace(u'{' + name + u'}', value);
    return out;
}

/// The documentation pages in `language` (a dates::uiLocales() code: src/app/shell/guide/<language>/*.md,
/// embedded as :/guide/<language>/...), written in Brulion's own Markdown: the notes of the
/// notebook "Brulion Documentation" (notebook::docsNotebookFolder()). Paths are relative to the
/// language's folder.
QList<DemoFile> guideFiles(const QString &language)
{
    QList<DemoFile> out;
    const QString root = u":/guide/"_s + language + u'/';
    QDirIterator it(root, { u"*.md"_s }, QDir::Files, QDirIterator::Subdirectories);
    while (it.hasNext()) {
        QFile file(it.next());
        if (!file.open(QIODevice::ReadOnly))
            continue;
        const QString path = it.filePath().mid(root.size());
        out.append({ path, QString::fromUtf8(file.readAll()) });
    }
    std::ranges::sort(out, {}, &DemoFile::path);
    return out;
}

// ---- Content: Polish ---------------------------------------------------------------------------

namespace pl {

const auto kWelcome = uR"md(---
tags: [przewodnik]
aliases: [Przewodnik, Start]
brulion: document
---
# Witaj w Brulionie

Brulion to notatnik w zwykłych plikach Markdown. Działa bez internetu — na komputerze, na telefonie i w przeglądarce. To jest **przykładowy brulion**: wszystko tutaj możesz edytować, klikać i psuć.

> [!tip] Od czego zacząć?
> Otwórz [[{today}|dzisiejszy dziennik]] (Ctrl+J) i zapisz pierwszą myśl. Każdy punkt listy (linia zaczynająca się od myślnika) to osobny blok.

## Dokument i konspekt
Każda notatka ma jeden z dwóch trybów. Przełączysz go ikoną obok tytułu strony, w menu strony albo poleceniem „Przełącz tryb notatki” (Ctrl+K).

- **Dokument**, jak w Obsidianie — tak wygląda ta strona. Akapity, nagłówki i listy czyta się jak zwykły tekst; kliknij akapit, żeby go zmienić.
- **Konspekt**, jak w Logsequ — tak wyglądają dziennik i [[Remont mieszkania]]. Każdy punkt to blok z kropką, który można wcinać, zwijać i przybliżać.

Tryb jest zapisany w samej notatce (właściwość `brulion: document` albo `brulion: outline`), więc na każdym urządzeniu wygląda tak samo. Nową stronę od razu tworzysz w wybranym trybie, a domyślne tryby ustawisz w Ustawieniach → Notatnik.

## Konspekt
- Każdy punkt listy to **blok**. Kliknij go, żeby edytować.
  - Tab wcina blok razem z jego dziećmi, Shift+Tab go wysuwa.
  - Alt+↑ i Alt+↓ przesuwają blok w górę i w dół.
    - W konspekcie kliknij kropkę przy bloku, żeby się do niego przybliżyć.
- Enter dzieli blok w miejscu kursora; w dokumencie Enter w pustym punkcie kończy listę.
- Ctrl+. zwija i rozwija dzieci bloku w konspekcie.

## Linki i odwołania
- Link do strony: [[Remont mieszkania]]. Strona jeszcze nie istnieje? Kliknięcie ją utworzy: [[Pomysły na prezenty]].
- Link z własnym podpisem: [[Książki 2026|moja lista lektur]].
- Link do nagłówka: [[Przepisy#Szarlotka babci]].
- Odwołanie do bloku z innej strony: ((budzet1)) — tekst pojawia się tutaj, a zmieniasz go u źródła.
- Każda strona pokazuje w panelu bocznym **odnośniki zwrotne**, czyli strony, które do niej prowadzą.

## Tagi
- Tagi zaczynają się od #: #przewodnik, #pomysł, #projekt/dom (tag zagnieżdżony).
- Tag ze spacjami: #[[do przeczytania]].
- Tag to link do strony: kliknij go, a otworzy się jego strona, pod którą są wszystkie bloki z tym tagiem.

## Zadania
- [ ] Zwykłe zadanie — kliknij pole wyboru albo naciśnij Ctrl+Enter; prawy przycisk myszy (na telefonie przytrzymanie) pokaże wszystkie stany
- [ ] Zadanie z terminem 📅 {in2}
- [ ] Zadanie zaplanowane na jutro ⏳ {tomorrow}
- [/] Zadanie w toku
- [x] Zadanie wykonane ✅ {yesterday}
- [ ] Ważne zadanie ⏫ 📅 {in3}
- [ ] Podlać kwiaty 🔁 every week on Saturday 📅 {nextSaturday}
- Po odhaczeniu zadania cyklicznego Brulion sam dopisze jego następne wystąpienie. Reguły powtarzania można wpisywać po polsku: „co tydzień”, „co 2 dni”, „w dni robocze”.

## Przypomnienia i alarmy
- Zadzwonić do mamy ⏰ {tomorrow} 18:00
- [ ] Oddać książkę do biblioteki 📅 {in3} ⏰ {in2} 09:00
- Pobudka na pociąg ⏰! {nextMonday} 05:45
  - Z wykrzyknikiem to **alarm**: głośny i dzwoni, dopóki go nie wyłączysz.
- Przypomnienie bez godziny ⏰ {in5}
  - Zadzwoni o domyślnej godzinie z ustawień notatnika.
- Daty wpisuj po polsku: „jutro o 9”, „w piątek 18:00”, „za 2 godziny” — w pliku zostaje zawsze `RRRR-MM-DD GG:MM`.
- Na telefonie przypomnienia działają nawet przy zamkniętej aplikacji.

## Fiszki
Strona [[Hiszpański]] to talia fiszek: wiersz `el perro::pies` to pytanie i odpowiedź, a ==zakreślenie== w akapicie to luka do uzupełnienia. Otwórz **Fiszki** na pasku bocznym, odsłoń odpowiedź spacją i oceń klawiszami 1–4, jak dobrze ją znasz — Brulion zapyta znowu tuż przed tym, zanim byś ją zapomniał, a powtórkę zapisze obok fiszki.

## Obliczenia
Blok `calc` liczy linia po linii, z jednostkami, procentami i przecinkiem dziesiętnym:

```calc
cena = 12,50
ilość = 4
cena * ilość
rabat = 15%
ans - rabat
5 km to mi
3 h + 20 min
20% z 150
```

Rachunki miesięczne z etykietami i sumą:

```calc
Czynsz: 2400 zł
Prąd: 180 zł
Internet: 60 zł
suma
```

Obliczenie w tekście też działa: rok ma `= 52 * 7` dni w pełnych tygodniach.

## Tabele z formułami
Komórka zaczynająca się od `=` to formuła: `[Kolumna]` to komórka z tego samego wiersza, `above` — wszystko powyżej.

| Produkt | Cena | Ilość | Razem |
|---|---:|---:|---:|
| Farba | 89 | 3 | =[Cena]*[Ilość] |
| Wałek | 25 | 2 | =[Cena]*[Ilość] |
| Taśma | 12 | 4 | =[Cena]*[Ilość] |
| Suma | | | =sum(above) |

## Zapytania
Blok `query` zbiera zadania i bloki z całego notatnika. Otwarte zadania na najbliższy tydzień:

```query
type:tasks status:open due:<=+7d sort:due
```

## Osadzenia
- Osadzona sekcja innej strony: ![[Przepisy#Szarlotka babci]]
- Obraz z folderu załączników: ![[plan-mieszkania.svg]]
- Osadzony blok: !((budzet1))
- Tablica z kartami, notatką, obrazem i połączeniami (Obsidian Canvas): [[Plan remontu.canvas]]

## Ramki (callouty)
> [!note] Notatka
> Ramki mają rodzaje: note, tip, warning, danger, info, todo, quote.

> [!warning] Zapisywanie
> Zmiany zapisują się same — nie ma przycisku „Zapisz”. Poprzednie wersje strony znajdziesz w jej historii.

## Szablony
- Szablony leżą w folderze `templates/`. Nowy dziennik powstaje z szablonu [[templates/journal|journal]].
- Zmienne: `{{date}}`, `{{time}}`, `{{weekday}}`, `{{title}}`. Szablon wstawisz poleceniem `/szablon`.

## Kalendarz i dziennik
- Każdy dzień ma własną stronę w folderze `journals/` — zajrzyj do [[{yesterday}]] i [[{weekAgo}]].
- Kalendarz pokazuje terminy 📅, zaplanowane ⏳, przypomnienia ⏰ i dni z wpisami w dzienniku.

## Synchronizacja
- **Syncthing**: notatnik to zwykły folder. Udostępnij go w Syncthing (na Androidzie w Syncthing-Fork) i wskaż ten sam folder w Brulionie na każdym urządzeniu. Kopie konfliktowe (`*.sync-conflict-*`) Brulion pomaga scalić.
- **Nextcloud**: Ustawienia → Synchronizacja — adres serwera, użytkownik i hasło aplikacji. Zmiany z kilku urządzeń są scalane, a tekst nigdy nie ginie.
- Historia zmian każdej strony jest zapisywana na urządzeniu: menu strony → Historia.

## Import i eksport
- Import z Obsidiana, Logseqa, Notion, Evernote, Google Keep, Joplina, Simplenote, Roama, Beara oraz plików Markdown, TXT i HTML.
- Eksport do archiwum ZIP z Markdownem, strony HTML, JSON, iCalendar (zadania i przypomnienia), OPML i CSV.

## Dokumentacja
{docs}

## Skróty klawiszowe
| Skrót | Działanie |
|---|---|
| Ctrl+K | paleta poleceń |
| Ctrl+O | przejdź do strony |
| Ctrl+J | dzisiejszy dziennik |
| Ctrl+N | nowa strona |
| Ctrl+Shift+F | szukaj |
| Alt+← / Alt+→ | wstecz / dalej |
| Ctrl+E | tryb źródła Markdown |
| Ctrl+Enter | zmień status zadania |
| Ctrl+Shift+Enter | menu statusu zadania |
| Tab / Shift+Tab | wcięcie / wysunięcie bloku |

%%Ten komentarz widać tylko podczas edycji.%%
==Zakreślenie== i ~~przekreślenie~~ też działają.
)md"_s;

/// The welcome page's "Dokumentacja" section: where the documentation notebook is.
const auto kDocsNotebook =
        uR"md(Pełna dokumentacja jest w osobnym notatniku „Dokumentacja Brulionu” (tryby, linki, zadania, przypomnienia, obliczenia, zapytania, synchronizacja, skróty). Otworzysz go przyciskiem „Przełącz notatnik” (pierwsza litera nazwy notatnika na górze paska ikon po lewej) albo skrótem Ctrl+Shift+B — i tak samo wrócisz.)md"_s;

const auto kToday = uR"md(- Pierwszy dzień z [[Witaj w Brulionie|Brulionem]] #przewodnik
- [ ] Przejrzeć [[Remont mieszkania]] i zamówić farbę 📅 {in2}
- Spotkanie z ekipą remontową ⏰ {tomorrow} 17:30
- Przeczytane dziś: 40 stron „Lalki” — [[Książki 2026]]
- Pomysł na obiad: [[Przepisy#Pierogi ruskie|pierogi ruskie]] #pomysł
  - albo żurek, jeśli będzie zakwas
- Szybkie notatki (Ctrl+Shift+N, na telefonie skrót na ikonie Brulionu) trafiają właśnie tutaj.
)md"_s;

const auto kYesterday = uR"md(- [x] Kupić taśmę malarską ✅ {yesterday}
- Rozmowa z sąsiadem o hałasie podczas remontu — [[Remont mieszkania]]
  - Ustaliliśmy prace w godzinach 9–17.
- Spacer po parku, 8 km #zdrowie
- Wydatki dnia:

```calc
Kawa: 14 zł
Bilet: 4,40 zł
Zakupy: 86,30 zł
suma
```
- Trening A #trening
  plan:: [[Plan treningowy A]]
  - [x] Przysiad 82,5 kg 5×5
  - [x] Wyciskanie leżąc 62,5 kg 5×5
  - [x] Wiosłowanie sztangą 55 kg × 5, 5, 5, 5, 4 @9
- 81,4 kg #waga
)md"_s;

const auto kWeekAgo = uR"md(- Początek remontu! #projekt/dom
  - Plan: ![[plan-mieszkania.svg]]
- [x] Wybrać kolor ścian w salonie ✅ {weekAgo}
- Skończona „Ferdydurke” — [[Książki 2026]]
- Żółć, ćma, źdźbło, łąka — Brulion lubi polskie znaki.
- Trening A #trening
  plan:: [[Plan treningowy A]]
  - [x] Przysiad 80 kg 5×5
  - [x] Wyciskanie leżąc 60 kg 5×5
  - [x] Wiosłowanie sztangą 52,5 kg 5×5
- 82,1 kg 21 % #waga
)md"_s;

// The gym (Settings → Extensions → Gym): a plan, its workouts and weigh-ins on more days.
const auto kThreeDaysAgo = uR"md(- Bieganie w parku #trening
  - [x] Bieg 5 km 27:30
  - [x] Podciąganie MC × 8, 7, 6
  - [x] Deska 3×60 s
- 81,8 kg rano #waga
)md"_s;

const auto kTwoWeeksAgo = uR"md(- Trening A #trening
  plan:: [[Plan treningowy A]]
  - [x] Przysiad 77,5 kg 5×5
  - [x] Wyciskanie leżąc 57,5 kg 5×5
  - [x] Wiosłowanie sztangą 50 kg 5×5
- 82,6 kg 22 % #waga
)md"_s;

const auto kGymPlan = uR"md(tags:: plan-treningowy
przerwa:: 2 min

- Przysiad 5×5
- Wyciskanie leżąc 5×5
- Wiosłowanie sztangą 5×5
)md"_s;

const auto kRemont = uR"md(---
tags: [projekt/dom]
status: w toku
brulion: outline
---
# Remont mieszkania

- Budżet całkowity to 12 000 zł — nie przekraczamy! ^budzet1
- Ekipa zaczyna o 9:00, kończy o 17:00 (umowa z sąsiadami z [[{yesterday}]]).

## Kosztorys
| Pozycja | Cena | Ilość | Razem |
|---|---:|---:|---:|
| Farba 10 l | 189 | 3 | =[Cena]*[Ilość] |
| Panele (m²) | 65 | 32 | =[Cena]*[Ilość] |
| Listwy (mb) | 18 | 40 | =[Cena]*[Ilość] |
| Robocizna | 4500 | 1 | =[Cena]*[Ilość] |
| **Razem** | | | =sum(above) |

Ile zostaje w budżecie:

```calc
budżet = 12000
farba = 189 * 3
panele = 65 * 32
listwy = 18 * 40
robocizna = 4500
budżet - farba - panele - listwy - robocizna
```

## Zadania
- [x] Wybrać kolor ścian ✅ {weekAgo}
- [ ] Zamówić farbę ⏫ 📅 {in2}
- [ ] Zerwać stare panele ⏳ {in3}
- [ ] Odebrać listwy z marketu 📅 {in5} ⏰ {in5} 16:00
- [ ] Zapłacić ratę za robociznę 🔁 every month on the 10th 📅 {next10th}

## Notatki
- Kolory: „Szałwiowa zieleń” w salonie, ciepła biel w kuchni. #pomysł
- Wszystkie otwarte zadania projektu zbiera zapytanie poniżej.

```query
type:tasks path:Projekty status:open sort:due
```
)md"_s;

const auto kBooks = uR"md(---
tags: [czytanie]
---
# Książki 2026

| Tytuł | Autor | Strony | Ocena |
|---|---|---:|---:|
| Lalka | Bolesław Prus | 680 | 5 |
| Ferdydurke | Witold Gombrowicz | 320 | 4 |
| Solaris | Stanisław Lem | 240 | 5 |
| Bieguni | Olga Tokarczuk | 420 | 4 |
| **Razem / średnia** | | =sum(above) | =avg(above) |

## Do przeczytania
- [/] Lalka — Bolesław Prus #[[do przeczytania]]
  - Czytam 40 stron dziennie.
- [ ] Księgi Jakubowe — Olga Tokarczuk #[[do przeczytania]]
- [ ] Cesarz — Ryszard Kapuściński #[[do przeczytania]]

Te same książki jako tablica — przeciągnij kartę do innej kolumny, a zmieni się stan zadania:

```query
type:tasks page:this tag:[[do przeczytania]] widok:tablica
```

Ile dni zostało do końca „Lalki”?

```calc
strony = 680
przeczytane = 200
(strony - przeczytane) / 40
```

> [!quote] Stanisław Lem
> Nie chcemy zdobywać kosmosu, chcemy tylko rozszerzyć Ziemię do jego granic.
)md"_s;

const auto kRecipes = uR"md(---
tags: [kuchnia]
brulion: document
---
# Przepisy

## Pierogi ruskie
- Składniki (ok. 40 sztuk):
  - 500 g mąki, 250 ml ciepłej wody, 2 łyżki oleju
  - 1 kg ziemniaków, 300 g twarogu, 2 cebule
- Zagnieść ciasto i odstawić na 30 minut.
- Gotować 2–3 minuty od wypłynięcia.

## Szarlotka babci
- Jabłka: szara reneta, dużo cynamonu.
- Kruche ciasto: 300 g mąki, 200 g masła, 100 g cukru, 3 żółtka.

> [!tip] Na większą blachę
> Pomnóż składniki przez 1,5:

```calc
mąka = 300
masło = 200
mąka * 1,5
masło * 1,5
```

## Żurek
- [ ] Kupić zakwas na żurek #zakupy ⏰ {nextSaturday} 10:00
- Biała kiełbasa, jajka, majeranek, chrzan.
)md"_s;

const auto kJournalTemplate = uR"md(## Plan dnia
- [ ]

## Notatki
-
)md"_s;

const auto kMeetingTemplate = uR"md(---
tags: [spotkanie]
---
# {{title}}
Data: {{date}} {{time}}

## Uczestnicy
-

## Ustalenia
-

## Zadania
- [ ]
)md"_s;

const auto kPlanSvg = uR"svg(<svg xmlns="http://www.w3.org/2000/svg" width="480" height="300" viewBox="0 0 480 300">
  <rect x="0" y="0" width="480" height="300" fill="#fbf7ee"/>
  <g fill="none" stroke="#1f2430" stroke-width="4">
    <rect x="20" y="20" width="440" height="260"/>
    <line x1="260" y1="20" x2="260" y2="180"/>
    <line x1="20" y1="180" x2="200" y2="180"/>
    <line x1="320" y1="180" x2="460" y2="180"/>
  </g>
  <g fill="#9fc3e6" opacity="0.35">
    <rect x="22" y="22" width="236" height="156"/>
  </g>
  <g font-family="sans-serif" font-size="18" fill="#1f2430">
    <text x="90" y="105">Salon</text>
    <text x="320" y="105">Kuchnia</text>
    <text x="70" y="240">Sypialnia</text>
    <text x="330" y="240">Łazienka</text>
  </g>
  <text x="240" y="296" font-family="sans-serif" font-size="12" fill="#e2574c" text-anchor="middle">plan mieszkania — remont</text>
</svg>
)svg"_s;

// A deck of flashcards (docs/SYNTAX.md §15): a few cards reviewed already (the Spaced Repetition
// plugin's SM-2 comments: one due today, one tomorrow), the others new.
const auto kDeck = uR"md(---
tags: [fiszki/hiszpański]
---
# Hiszpański

Słówka na pierwszy tydzień. Każdy wiersz z `::` to fiszka — otwórz **Fiszki** na pasku bocznym, żeby się ich uczyć. Wiersz `:::` działa w obie strony, a pytanie z wierszem `?` i odpowiedzią pod nim to fiszka z kilku wierszy.

## Zwierzęta
el perro::pies <!--SR:!{today},4,250-->
el gato::kot <!--SR:!{tomorrow},6,260-->
la tortuga:::żółw
el caballo::koń

## Zwroty
¿Cómo estás?
?
Jak się masz? — odpowiedz: *Estoy bien, gracias.*

Hiszpańskie ==ser== to „być” na stałe, a ==estar== — „być” chwilowo.

## Liczby
#fiszki/hiszpański/liczby

uno::jeden
dos::dwa
tres::trzy
)md"_s;

/// A canvas (docs/SYNTAX.md §2 "Canvases"): the renovation on one board, as Obsidian writes it.
const auto kCanvas = uR"json({
	"nodes":[
		{"id":"5a1c0e7f3b9d2a46","type":"group","x":-480,"y":-300,"width":1000,"height":660,"label":"Remont mieszkania","color":"4"},
		{"id":"b81f4d2c6e0a9375","type":"text","text":"# Plan\n\n- [x] Wybrać kolor ścian\n- [ ] Zamówić farbę\n- [ ] Zerwać stare panele\n\nBudżet: 12 000 zł #projekt/dom","x":-450,"y":-260,"width":330,"height":260,"color":"4"},
		{"id":"c4e2a9b7d1f05863","type":"file","file":"Projekty/Remont mieszkania.md","subpath":"#Kosztorys","x":-80,"y":-260,"width":570,"height":320},
		{"id":"d9b3f6a0c2e74158","type":"file","file":"assets/plan-mieszkania.svg","x":-450,"y":40,"width":330,"height":290},
		{"id":"e7a5c1d8b4f20396","type":"text","text":"Kolory: **szałwiowa zieleń** w salonie, ciepła biel w kuchni.","x":-80,"y":110,"width":360,"height":110,"color":"3"},
		{"id":"f2d8b6e4a0c71935","type":"text","text":"Dwukrotne kliknięcie w puste miejsce dodaje kartę. Przeciągnij z kółka na boku karty na inną kartę, żeby je połączyć.","x":600,"y":-260,"width":320,"height":150,"color":"6"},
		{"id":"a3c9e1f7b5d04682","type":"link","url":"https://jsoncanvas.org","x":600,"y":-40,"width":320,"height":140}
	],
	"edges":[
		{"id":"1b2c3d4e5f607182","fromNode":"b81f4d2c6e0a9375","fromSide":"right","toNode":"c4e2a9b7d1f05863","toSide":"left","label":"koszty"},
		{"id":"2c3d4e5f60718293","fromNode":"d9b3f6a0c2e74158","fromSide":"right","toNode":"e7a5c1d8b4f20396","toSide":"left"},
		{"id":"3d4e5f6071829304","fromNode":"f2d8b6e4a0c71935","fromSide":"bottom","toNode":"a3c9e1f7b5d04682","toSide":"top","toEnd":"none","color":"6"}
	]
}
)json"_s;
} // namespace pl

// ---- Content: English --------------------------------------------------------------------------

namespace en {

const auto kWelcome = uR"md(---
tags: [guide]
aliases: [Guide, Start]
brulion: document
---
# Welcome to Brulion

Brulion is a notebook made of plain Markdown files. It works offline — on your computer, on your phone and in the browser. This is the **sample notebook**: everything here is yours to edit, click and break.

> [!tip] Where to start?
> Open [[{today}|today's journal]] (Ctrl+J) and write down your first thought. Every list item (a line starting with a dash) is a block of its own.

## Documents and outlines
Every note is in one of two modes. Switch it with the icon next to the page title, in the page menu or with the “Toggle note mode” command (Ctrl+K).

- A **document**, as in Obsidian — like this page. Paragraphs, headings and lists read like ordinary text; click a paragraph to change it.
- An **outline**, as in Logseq — like the journal and [[Home renovation]]. Every item is a block with a bullet that you can indent, collapse and zoom into.

The mode is stored in the note itself (the property `brulion: document` or `brulion: outline`), so the note looks the same on every device. A new page can start in either mode, and Settings → Notebook sets the default ones.

## Outliner
- Every list item is a **block**. Click it to edit it.
  - Tab indents a block together with its children, Shift+Tab outdents it.
  - Alt+↑ and Alt+↓ move a block up and down.
    - In an outline, click the bullet of a block to zoom into it.
- Enter splits the block at the cursor; in a document, Enter on an empty item ends the list.
- Ctrl+. collapses and expands the children of a block in an outline.

## Links and references
- A link to a page: [[Home renovation]]. The page does not exist yet? A click creates it: [[Gift ideas]].
- A link with a label of its own: [[Books 2026|my reading list]].
- A link to a heading: [[Recipes#Grandma's apple pie]].
- A reference to a block on another page: ((budget1)) — its text shows up here, and you change it at the source.
- Every page lists its **backlinks** in the side panel: the pages that link to it.

## Tags
- Tags start with #: #guide, #idea, #project/home (a nested tag).
- A tag with spaces: #[[to read]].
- A tag is a link to a page: click it to open its page, with every block that has the tag below it.

## Tasks
- [ ] A plain task — click the checkbox or press Ctrl+Enter; a right-click (a long press on a phone) shows every status
- [ ] A task with a due date 📅 {in2}
- [ ] A task scheduled for tomorrow ⏳ {tomorrow}
- [/] A task in progress
- [x] A finished task ✅ {yesterday}
- [ ] An important task ⏫ 📅 {in3}
- [ ] Water the plants 🔁 every week on Saturday 📅 {nextSaturday}
- When you tick off a recurring task, Brulion adds its next occurrence by itself. Repeat rules are written in plain English: “every week”, “every 2 days”, “every weekday”.

## Reminders and alarms
- Call Mom ⏰ {tomorrow} 18:00
- [ ] Return the book to the library 📅 {in3} ⏰ {in2} 09:00
- Wake up for the train ⏰! {nextMonday} 05:45
  - With an exclamation mark it is an **alarm**: loud, and it keeps ringing until you turn it off.
- A reminder without a time ⏰ {in5}
  - It goes off at the default time from the notebook's settings.
- Type dates in plain English: “tomorrow at 9”, “friday at 6pm”, “in 2 hours” — the file always keeps `YYYY-MM-DD HH:MM`.
- On a phone, reminders work even when the app is closed.

## Flashcards
The page [[Spanish]] is a deck of flashcards: the line `el perro::dog` is a question and its answer, and a ==highlight== in a paragraph is a gap to fill. Open **Flashcards** in the sidebar, show the answer with Space and grade with 1–4 how well you knew it — Brulion asks again just before you would forget it, and saves the review next to the card.

## Calculations
A `calc` block calculates line by line, with units, percentages and variables:

```calc
price = 12.50
quantity = 4
price * quantity
discount = 15%
ans - discount
5 km to mi
3 h + 20 min
20% of 150
```

Monthly bills with labels and a total:

```calc
Rent: $1800
Electricity: $90
Internet: $45
sum
```

A calculation inside a sentence works too: a year has `= 52 * 7` days in full weeks.

## Tables with formulas
A cell that starts with `=` is a formula: `[Column]` is the cell of that column in the same row, `above` — everything above it.

| Item | Price | Qty | Total |
|---|---:|---:|---:|
| Paint | 32 | 3 | =[Price]*[Qty] |
| Roller | 9 | 2 | =[Price]*[Qty] |
| Tape | 4 | 4 | =[Price]*[Qty] |
| Sum | | | =sum(above) |

## Queries
A `query` block gathers tasks and blocks from the whole notebook. Open tasks for the coming week:

```query
type:tasks status:open due:<=+7d sort:due
```

## Embeds
- A section of another page, embedded: ![[Recipes#Grandma's apple pie]]
- A picture from the attachments folder: ![[floor-plan.svg]]
- An embedded block: !((budget1))
- A canvas of cards, a note, a picture and connections (Obsidian Canvas): [[Home renovation plan.canvas]]

## Callouts
> [!note] Note
> Callouts come in several kinds: note, tip, warning, danger, info, todo, quote.

> [!warning] Saving
> Changes save themselves — there is no “Save” button. Earlier versions of a page are in its history.

## Templates
- Templates live in the `templates/` folder. A new journal page is made from the [[templates/journal|journal]] template.
- Variables: `{{date}}`, `{{time}}`, `{{weekday}}`, `{{title}}`. Insert a template with the `/template` command.

## Calendar and journal
- Every day has a page of its own in the `journals/` folder — take a look at [[{yesterday}]] and [[{weekAgo}]].
- The calendar shows due dates 📅, scheduled dates ⏳, reminders ⏰ and the days with journal entries.

## Sync
- **Syncthing**: a notebook is an ordinary folder. Share it in Syncthing (on Android in Syncthing-Fork) and choose the same folder in Brulion on every device. Brulion helps you merge conflict copies (`*.sync-conflict-*`).
- **Nextcloud**: Settings → Sync — the server address, your user name and an app password. Changes from several devices are merged, and no text is ever lost.
- The history of every page is kept on the device: page menu → History.

## Import and export
- Import from Obsidian, Logseq, Notion, Evernote, Google Keep, Joplin, Simplenote, Roam and Bear, and from Markdown, TXT and HTML files.
- Export to a ZIP archive of Markdown, to HTML pages, JSON, iCalendar (tasks and reminders), OPML and CSV.

## Documentation
{docs}

## Keyboard shortcuts
| Shortcut | Action |
|---|---|
| Ctrl+K | command palette |
| Ctrl+O | go to page |
| Ctrl+J | today's journal |
| Ctrl+N | new page |
| Ctrl+Shift+F | search |
| Alt+← / Alt+→ | back / forward |
| Ctrl+E | Markdown source mode |
| Ctrl+Enter | change the task status |
| Ctrl+Shift+Enter | task status menu |
| Tab / Shift+Tab | indent / outdent a block |

%%This comment is only visible while you edit.%%
==Highlights== and ~~strikethrough~~ work too.
)md"_s;

/// The welcome page's "Documentation" section: where the documentation notebook is.
const auto kDocsNotebook =
        uR"md(The full documentation is in a separate notebook, “Brulion Documentation” (modes, links, tasks, reminders, calculations, queries, sync, shortcuts). Open it with the “Switch notebook” button (the first letter of the notebook's name at the top of the icon bar on the left) or with Ctrl+Shift+B — and come back the same way.)md"_s;

const auto kToday = uR"md(- My first day with [[Welcome to Brulion|Brulion]] #guide
- [ ] Go through [[Home renovation]] and order the paint 📅 {in2}
- Meeting with the renovation crew ⏰ {tomorrow} 17:30
- Read today: 40 pages of “Middlemarch” — [[Books 2026]]
- Dinner idea: [[Recipes#Pancakes|pancakes]] #idea
  - or tomato soup, if I get fresh basil
- Quick notes (Ctrl+Shift+N, on a phone the shortcut on Brulion's icon) land right here.
)md"_s;

const auto kYesterday = uR"md(- [x] Buy masking tape ✅ {yesterday}
- Talked to the neighbor about the noise during the renovation — [[Home renovation]]
  - We agreed on working hours: 9:00–17:00 only.
- A walk in the park, 8 km #health
- Today's expenses:

```calc
Coffee: $4.50
Bus ticket: $2.75
Groceries: $38.20
sum
```
- Workout A #workout
  plan:: [[Workout plan A]]
  - [x] Squat 82.5 kg 5×5
  - [x] Bench press 62.5 kg 5×5
  - [x] Barbell row 55 kg × 5, 5, 5, 5, 4 @9
- 81.4 kg #weight
)md"_s;

const auto kWeekAgo = uR"md(- The renovation starts! #project/home
  - Plan: ![[floor-plan.svg]]
- [x] Choose the color of the living room walls ✅ {weekAgo}
- Finished “Frankenstein” — [[Books 2026]]
- Café, naïve, Zürich, Łódź, żółć — Brulion is at home with any alphabet.
- Workout A #workout
  plan:: [[Workout plan A]]
  - [x] Squat 80 kg 5×5
  - [x] Bench press 60 kg 5×5
  - [x] Barbell row 52.5 kg 5×5
- 82.1 kg 21% #weight
)md"_s;

// The gym (Settings → Extensions → Gym): a plan, its workouts and weigh-ins on more days.
const auto kThreeDaysAgo = uR"md(- A run in the park #workout
  - [x] Running 5 km 27:30
  - [x] Pull-up BW × 8, 7, 6
  - [x] Plank 3×60 s
- 81.8 kg morning #weight
)md"_s;

const auto kTwoWeeksAgo = uR"md(- Workout A #workout
  plan:: [[Workout plan A]]
  - [x] Squat 77.5 kg 5×5
  - [x] Bench press 57.5 kg 5×5
  - [x] Barbell row 50 kg 5×5
- 82.6 kg 22% #weight
)md"_s;

const auto kGymPlan = uR"md(tags:: workout-plan
rest:: 2 min

- Squat 5×5
- Bench press 5×5
- Barbell row 5×5
)md"_s;

const auto kRenovation = uR"md(---
tags: [project/home]
status: in progress
brulion: outline
---
# Home renovation

- The total budget: 12,000 dollars — not a cent more! ^budget1
- The crew starts at 9:00 and finishes at 17:00 (as agreed with the neighbors on [[{yesterday}]]).

## Cost estimate
| Item | Price | Qty | Total |
|---|---:|---:|---:|
| Paint (gallon) | 45 | 6 | =[Price]*[Qty] |
| Flooring (sq ft) | 4 | 350 | =[Price]*[Qty] |
| Baseboards (ft) | 2 | 400 | =[Price]*[Qty] |
| Labor | 4500 | 1 | =[Price]*[Qty] |
| **Total** | | | =sum(above) |

What is left of the budget:

```calc
budget = 12000
paint = 45 * 6
flooring = 4 * 350
baseboards = 2 * 400
labor = 4500
budget - paint - flooring - baseboards - labor
```

## Tasks
- [x] Choose the wall colors ✅ {weekAgo}
- [ ] Order the paint ⏫ 📅 {in2}
- [ ] Pull up the old floor ⏳ {in3}
- [ ] Pick up the baseboards from the store 📅 {in5} ⏰ {in5} 16:00
- [ ] Pay the crew's monthly installment 🔁 every month on the 10th 📅 {next10th}

## Notes
- Colors: “Sage green” in the living room, warm white in the kitchen. #idea
- The query below gathers every open task of the project.

```query
type:tasks path:Projects status:open sort:due
```
)md"_s;

const auto kBooks = uR"md(---
tags: [reading]
---
# Books 2026

| Title | Author | Pages | Rating |
|---|---|---:|---:|
| Frankenstein | Mary Shelley | 280 | 4 |
| Solaris | Stanisław Lem | 204 | 5 |
| The Left Hand of Darkness | Ursula K. Le Guin | 304 | 5 |
| Pride and Prejudice | Jane Austen | 432 | 4 |
| **Total / average** | | =sum(above) | =avg(above) |

## To read
- [/] Middlemarch — George Eliot #[[to read]]
  - Reading 40 pages a day.
- [ ] Dune — Frank Herbert #[[to read]]
- [ ] The Remains of the Day — Kazuo Ishiguro #[[to read]]

The same books as a board — drag a card to another column and the task's status changes:

```query
type:tasks page:this tag:[[to read]] view:board
```

How many days until I finish “Middlemarch”?

```calc
pages = 880
finished = 200
(pages - finished) / 40
```

> [!quote] Stanisław Lem, Solaris
> We don't want to conquer the cosmos, we simply want to extend the boundaries of Earth to the frontiers of the cosmos.
)md"_s;

const auto kRecipes = uR"md(---
tags: [cooking]
brulion: document
---
# Recipes

## Pancakes
- Ingredients (about 12 pancakes):
  - 200 g flour, 300 ml milk, 1 egg, 3 tablespoons of melted butter
  - 1 tablespoon of sugar, 2 teaspoons of baking powder, a pinch of salt
- Whisk the wet and the dry ingredients separately, then stir them together — a few lumps are fine.
- Cook on a hot pan until bubbles appear, then flip.

## Grandma's apple pie
- Apples: tart ones, like Granny Smith, and plenty of cinnamon.
- Shortcrust pastry: 300 g flour, 200 g butter, 100 g sugar, 3 egg yolks.

> [!tip] For a bigger baking tin
> Multiply the ingredients by 1.5:

```calc
flour = 300
butter = 200
flour * 1.5
butter * 1.5
```

## Tomato soup
- [ ] Buy fresh basil #shopping ⏰ {nextSaturday} 10:00
- Ripe tomatoes, an onion, two cloves of garlic, a splash of cream.
)md"_s;

const auto kJournalTemplate = uR"md(## Plan for the day
- [ ]

## Notes
-
)md"_s;

const auto kMeetingTemplate = uR"md(---
tags: [meeting]
---
# {{title}}
Date: {{date}} {{time}}

## Attendees
-

## Decisions
-

## Action items
- [ ]
)md"_s;

const auto kPlanSvg = uR"svg(<svg xmlns="http://www.w3.org/2000/svg" width="480" height="300" viewBox="0 0 480 300">
  <rect x="0" y="0" width="480" height="300" fill="#fbf7ee"/>
  <g fill="none" stroke="#1f2430" stroke-width="4">
    <rect x="20" y="20" width="440" height="260"/>
    <line x1="260" y1="20" x2="260" y2="180"/>
    <line x1="20" y1="180" x2="200" y2="180"/>
    <line x1="320" y1="180" x2="460" y2="180"/>
  </g>
  <g fill="#9fc3e6" opacity="0.35">
    <rect x="22" y="22" width="236" height="156"/>
  </g>
  <g font-family="sans-serif" font-size="18" fill="#1f2430">
    <text x="80" y="105">Living room</text>
    <text x="320" y="105">Kitchen</text>
    <text x="70" y="240">Bedroom</text>
    <text x="330" y="240">Bathroom</text>
  </g>
  <text x="240" y="296" font-family="sans-serif" font-size="12" fill="#e2574c" text-anchor="middle">floor plan — renovation</text>
</svg>
)svg"_s;
const auto kDeck = uR"md(---
tags: [flashcards/spanish]
---
# Spanish

Words for the first week. Every line with `::` is a flashcard — open **Flashcards** in the sidebar to study them. A line with `:::` works both ways, and a question with a line `?` and the answer under it is a card of several lines.

## Animals
el perro::dog <!--SR:!{today},4,250-->
el gato::cat <!--SR:!{tomorrow},6,260-->
la tortuga:::turtle
el caballo::horse

## Phrases
¿Cómo estás?
?
How are you? — answer: *Estoy bien, gracias.*

Spanish ==ser== is "to be" for good, and ==estar== — "to be" for now.

## Numbers
#flashcards/spanish/numbers

uno::one
dos::two
tres::three
)md"_s;

/// A canvas (docs/SYNTAX.md §2 "Canvases"): the renovation on one board, as Obsidian writes it.
const auto kCanvas = uR"json({
	"nodes":[
		{"id":"5a1c0e7f3b9d2a46","type":"group","x":-480,"y":-300,"width":1000,"height":660,"label":"Home renovation","color":"4"},
		{"id":"b81f4d2c6e0a9375","type":"text","text":"# Plan\n\n- [x] Choose the wall colour\n- [ ] Order the paint\n- [ ] Rip out the old floor\n\nBudget: $3,000 #project/home","x":-450,"y":-260,"width":330,"height":260,"color":"4"},
		{"id":"c4e2a9b7d1f05863","type":"file","file":"Projects/Home renovation.md","subpath":"#Cost estimate","x":-80,"y":-260,"width":570,"height":320},
		{"id":"d9b3f6a0c2e74158","type":"file","file":"assets/floor-plan.svg","x":-450,"y":40,"width":330,"height":290},
		{"id":"e7a5c1d8b4f20396","type":"text","text":"Colours: **sage green** in the living room, warm white in the kitchen.","x":-80,"y":110,"width":360,"height":110,"color":"3"},
		{"id":"f2d8b6e4a0c71935","type":"text","text":"Double-click an empty spot to add a card. Drag from the circle on a card's side onto another card to connect them.","x":600,"y":-260,"width":320,"height":150,"color":"6"},
		{"id":"a3c9e1f7b5d04682","type":"link","url":"https://jsoncanvas.org","x":600,"y":-40,"width":320,"height":140}
	],
	"edges":[
		{"id":"1b2c3d4e5f607182","fromNode":"b81f4d2c6e0a9375","fromSide":"right","toNode":"c4e2a9b7d1f05863","toSide":"left","label":"costs"},
		{"id":"2c3d4e5f60718293","fromNode":"d9b3f6a0c2e74158","fromSide":"right","toNode":"e7a5c1d8b4f20396","toSide":"left"},
		{"id":"3d4e5f6071829304","fromNode":"f2d8b6e4a0c71935","fromSide":"bottom","toNode":"a3c9e1f7b5d04682","toSide":"top","toEnd":"none","color":"6"}
	]
}
)json"_s;
} // namespace en

// ---- Content: German ---------------------------------------------------------------------------

namespace de {

const auto kWelcome = uR"md(---
tags: [einführung]
aliases: [Einführung, Start]
brulion: document
---
# Willkommen bei Brulion

Brulion ist ein Notizbuch aus einfachen Markdown-Dateien. Es funktioniert offline — auf deinem Computer, auf deinem Handy und im Browser. Das hier ist das **Beispiel-Notizbuch**: Alles hier gehört dir — zum Bearbeiten, Anklicken und Kaputtmachen.

> [!tip] Wo fange ich an?
> Öffne [[{today}|das heutige Journal]] (Ctrl+J) und schreib deinen ersten Gedanken auf. Jeder Listenpunkt (eine Zeile, die mit einem Bindestrich beginnt) ist ein eigener Block.

## Dokumente und Gliederungen
Jede Notiz hat einen von zwei Modi. Du wechselst ihn mit dem Symbol neben dem Seitentitel, im Seitenmenü oder mit dem Befehl „Notizmodus umschalten“ (Ctrl+K).

- Ein **Dokument**, wie in Obsidian — so wie diese Seite. Absätze, Überschriften und Listen liest du wie gewöhnlichen Text; klick auf einen Absatz, um ihn zu ändern.
- Eine **Gliederung**, wie in Logseq — so wie das Journal und [[Wohnungsrenovierung]]. Jeder Punkt ist ein Block mit einem Aufzählungspunkt, den du einrücken, einklappen und heranzoomen kannst.

Der Modus steht in der Notiz selbst (die Eigenschaft `brulion: document` oder `brulion: outline`), deshalb sieht die Notiz auf jedem Gerät gleich aus. Eine neue Seite kann in beiden Modi beginnen, und unter Einstellungen → Notizbuch legst du die Standardmodi fest.

## Outliner
- Jeder Listenpunkt ist ein **Block**. Klick darauf, um ihn zu bearbeiten.
  - Tab rückt einen Block samt seinen Unterblöcken ein, Shift+Tab rückt ihn aus.
  - Alt+↑ und Alt+↓ verschieben einen Block nach oben und nach unten.
    - Klick in einer Gliederung auf den Aufzählungspunkt eines Blocks, um in ihn hineinzuzoomen.
- Enter teilt den Block an der Cursorposition; in einem Dokument beendet Enter in einem leeren Punkt die Liste.
- Ctrl+. klappt die Unterblöcke eines Blocks in einer Gliederung ein und aus.

## Links und Verweise
- Ein Link auf eine Seite: [[Wohnungsrenovierung]]. Die Seite gibt es noch nicht? Ein Klick legt sie an: [[Geschenkideen]].
- Ein Link mit eigener Beschriftung: [[Bücher 2026|meine Leseliste]].
- Ein Link auf eine Überschrift: [[Rezepte#Omas Apfelkuchen]].
- Ein Verweis auf einen Block einer anderen Seite: ((budget1)) — sein Text erscheint hier, ändern kannst du ihn an der Quelle.
- Jede Seite zeigt im Seitenbereich ihre **Rückverweise**: die Seiten, die auf sie verlinken.

## Tags
- Tags beginnen mit #: #einführung, #idee, #projekt/wohnung (ein verschachtelter Tag).
- Ein Tag mit Leerzeichen: #[[zu lesen]].
- Ein Tag ist ein Link auf eine Seite: Klick darauf, und seine Seite öffnet sich, darunter alle Blöcke mit diesem Tag.

## Aufgaben
- [ ] Eine einfache Aufgabe — klick auf das Kästchen oder drück Ctrl+Enter; ein Rechtsklick (auf dem Handy langes Drücken) zeigt alle Status
- [ ] Eine Aufgabe mit Fälligkeitsdatum 📅 {in2}
- [ ] Eine für morgen geplante Aufgabe ⏳ {tomorrow}
- [/] Eine Aufgabe in Arbeit
- [x] Eine erledigte Aufgabe ✅ {yesterday}
- [ ] Eine wichtige Aufgabe ⏫ 📅 {in3}
- [ ] Blumen gießen 🔁 every week on Saturday 📅 {nextSaturday}
- Wenn du eine wiederkehrende Aufgabe abhakst, trägt Brulion ihr nächstes Vorkommen von selbst ein. Wiederholungsregeln kannst du auf Deutsch schreiben: „jede Woche“, „alle 2 Tage“, „werktags“.

## Erinnerungen und Alarme
- Mama anrufen ⏰ {tomorrow} 18:00
- [ ] Das Buch in die Bücherei zurückbringen 📅 {in3} ⏰ {in2} 09:00
- Aufstehen für den Zug ⏰! {nextMonday} 05:45
  - Mit Ausrufezeichen ist es ein **Alarm**: laut, und er klingelt, bis du ihn ausschaltest.
- Eine Erinnerung ohne Uhrzeit ⏰ {in5}
  - Sie meldet sich zur Standardzeit aus den Einstellungen des Notizbuchs.
- Daten schreibst du einfach auf Deutsch: „morgen um 9“, „Freitag um 18 Uhr“, „in 2 Stunden“ — in der Datei steht immer `JJJJ-MM-TT HH:MM`.
- Auf dem Handy funktionieren Erinnerungen auch dann, wenn die App geschlossen ist.

## Karteikarten
Die Seite [[Spanisch]] ist ein Stapel Karteikarten: Die Zeile `el perro::der Hund` ist eine Frage mit ihrer Antwort, und eine ==Hervorhebung== in einem Absatz ist eine Lücke zum Ausfüllen. Öffne **Karteikarten** in der Seitenleiste, deck die Antwort mit der Leertaste auf und bewerte mit 1–4, wie gut du sie wusstest — Brulion fragt erneut, kurz bevor du sie vergessen würdest, und speichert die Wiederholung neben der Karte.

## Rechnungen
Ein `calc`-Block rechnet Zeile für Zeile, mit Einheiten, Prozenten, Variablen und Dezimalkomma:

```calc
preis = 12,50
menge = 4
preis * menge
rabatt = 15%
ans - rabatt
5 km in mi
3 h + 20 min
20% von 150
```

Monatliche Rechnungen mit Beschriftungen und einer Summe:

```calc
Miete: 950 €
Strom: 85 €
Internet: 40 €
summe
```

Eine Rechnung mitten im Satz geht auch: Ein Jahr hat in vollen Wochen `= 52 * 7` Tage.

## Tabellen mit Formeln
Eine Zelle, die mit `=` beginnt, ist eine Formel: `[Spalte]` ist die Zelle dieser Spalte in derselben Zeile, `above` — alles darüber.

| Artikel | Preis | Menge | Gesamt |
|---|---:|---:|---:|
| Farbe | 32 | 3 | =[Preis]*[Menge] |
| Farbroller | 9 | 2 | =[Preis]*[Menge] |
| Klebeband | 4 | 4 | =[Preis]*[Menge] |
| Summe | | | =sum(above) |

## Abfragen
Ein `query`-Block sammelt Aufgaben und Blöcke aus dem ganzen Notizbuch. Offene Aufgaben für die kommende Woche:

```query
type:tasks status:open due:<=+7d sort:due
```

## Einbettungen
- Ein Abschnitt einer anderen Seite, eingebettet: ![[Rezepte#Omas Apfelkuchen]]
- Ein Bild aus dem Anhangsordner: ![[grundriss.svg]]
- Ein eingebetteter Block: !((budget1))
- Ein Canvas mit Karten, einer Notiz, einem Bild und Verbindungen (Obsidian Canvas): [[Renovierungsplan.canvas]]

## Callouts
> [!note] Notiz
> Callouts gibt es in mehreren Arten: note, tip, warning, danger, info, todo, quote.

> [!warning] Speichern
> Änderungen speichern sich von selbst — einen „Speichern“-Button gibt es nicht. Frühere Versionen einer Seite findest du in ihrem Verlauf.

## Vorlagen
- Vorlagen liegen im Ordner `templates/`. Eine neue Journalseite entsteht aus der Vorlage [[templates/journal|Journal]].
- Variablen: `{{date}}`, `{{time}}`, `{{weekday}}`, `{{title}}`. Eine Vorlage fügst du mit dem Befehl `/template` ein.

## Kalender und Journal
- Jeder Tag hat eine eigene Seite im Ordner `journals/` — schau mal in [[{yesterday}]] und [[{weekAgo}]].
- Der Kalender zeigt Fälligkeiten 📅, geplante Termine ⏳, Erinnerungen ⏰ und die Tage mit Journaleinträgen.

## Synchronisierung
- **Syncthing**: Ein Notizbuch ist ein gewöhnlicher Ordner. Teile ihn in Syncthing (auf Android in Syncthing-Fork) und wähle in Brulion auf jedem Gerät denselben Ordner. Beim Zusammenführen von Konfliktkopien (`*.sync-conflict-*`) hilft dir Brulion.
- **Nextcloud**: Einstellungen → Synchronisierung — die Serveradresse, dein Benutzername und ein App-Passwort. Änderungen von mehreren Geräten werden zusammengeführt, und kein Text geht je verloren.
- Der Verlauf jeder Seite wird auf dem Gerät gespeichert: Seitenmenü → Verlauf.

## Import und Export
- Import aus Obsidian, Logseq, Notion, Evernote, Google Keep, Joplin, Simplenote, Roam und Bear sowie aus Markdown-, TXT- und HTML-Dateien.
- Export als ZIP-Archiv mit Markdown, als HTML-Seiten, JSON, iCalendar (Aufgaben und Erinnerungen), OPML und CSV.

## Dokumentation
{docs}

## Tastenkürzel
| Tastenkürzel | Aktion |
|---|---|
| Ctrl+K | Befehlspalette |
| Ctrl+O | zu Seite springen |
| Ctrl+J | heutiges Journal |
| Ctrl+N | neue Seite |
| Ctrl+Shift+F | suchen |
| Alt+← / Alt+→ | zurück / vorwärts |
| Ctrl+E | Markdown-Quelltextmodus |
| Ctrl+Enter | Aufgabenstatus ändern |
| Ctrl+Shift+Enter | Menü des Aufgabenstatus |
| Tab / Shift+Tab | Block einrücken / ausrücken |

%%Dieser Kommentar ist nur beim Bearbeiten sichtbar.%%
==Hervorhebungen== und ~~Durchstreichen~~ funktionieren auch.
)md"_s;

/// The welcome page's "Dokumentation" section: where the documentation notebook is.
const auto kDocsNotebook =
        uR"md(Die vollständige Dokumentation steht in einem eigenen Notizbuch, „Brulion-Dokumentation“ (Modi, Links, Aufgaben, Erinnerungen, Rechnungen, Abfragen, Synchronisierung, Tastenkürzel). Du öffnest es mit dem Button „Notizbuch wechseln“ (der erste Buchstabe des Notizbuchnamens oben in der Symbolleiste links) oder mit Ctrl+Shift+B — und kommst auf demselben Weg zurück.)md"_s;

const auto kToday = uR"md(- Mein erster Tag mit [[Willkommen bei Brulion|Brulion]] #einführung
- [ ] [[Wohnungsrenovierung]] durchgehen und die Farbe bestellen 📅 {in2}
- Treffen mit den Handwerkern ⏰ {tomorrow} 17:30
- Heute gelesen: 40 Seiten „Buddenbrooks“ — [[Bücher 2026]]
- Idee fürs Abendessen: [[Rezepte#Kartoffelpuffer|Kartoffelpuffer]] #idee
  - oder Linsensuppe, wenn es frische Würstchen gibt
- Schnellnotizen (Ctrl+Shift+N, auf dem Handy die Verknüpfung am Symbol von Brulion) landen genau hier.
)md"_s;

const auto kYesterday = uR"md(- [x] Malerkrepp kaufen ✅ {yesterday}
- Mit dem Nachbarn über den Lärm während der Renovierung gesprochen — [[Wohnungsrenovierung]]
  - Wir haben uns auf Arbeitszeiten geeinigt: nur von 9:00 bis 17:00.
- Ein Spaziergang im Park, 8 km #gesundheit
- Ausgaben heute:

```calc
Kaffee: 3,80 €
Busticket: 3,20 €
Einkäufe: 42,60 €
summe
```
- Training A #workout
  plan:: [[Trainingsplan A]]
  - [x] Kniebeuge 82,5 kg 5×5
  - [x] Bankdrücken 62,5 kg 5×5
  - [x] Langhantelrudern 55 kg × 5, 5, 5, 5, 4 @9
- 81,4 kg #weight
)md"_s;

const auto kWeekAgo = uR"md(- Die Renovierung beginnt! #projekt/wohnung
  - Plan: ![[grundriss.svg]]
- [x] Wandfarbe fürs Wohnzimmer aussuchen ✅ {weekAgo}
- „Die Verwandlung“ ausgelesen — [[Bücher 2026]]
- Äpfel, Öl, Übermut, Straße — Brulion kommt mit Umlauten und ß bestens zurecht.
- Training A #workout
  plan:: [[Trainingsplan A]]
  - [x] Kniebeuge 80 kg 5×5
  - [x] Bankdrücken 60 kg 5×5
  - [x] Langhantelrudern 52,5 kg 5×5
- 82,1 kg 21 % #weight
)md"_s;

// The gym (Settings → Extensions → Gym): a plan, its workouts and weigh-ins on more days.
// (Its tags and keys stay English — #workout, #weight, workout-plan, rest::, BW: the gym extension
// reads English and Polish words only and writes the English ones in any notebook but a Polish one.)
const auto kThreeDaysAgo = uR"md(- Laufen im Park #workout
  - [x] Laufen 5 km 27:30
  - [x] Klimmzüge BW × 8, 7, 6
  - [x] Unterarmstütz 3×60 s
- 81,8 kg morgens #weight
)md"_s;

const auto kTwoWeeksAgo = uR"md(- Training A #workout
  plan:: [[Trainingsplan A]]
  - [x] Kniebeuge 77,5 kg 5×5
  - [x] Bankdrücken 57,5 kg 5×5
  - [x] Langhantelrudern 50 kg 5×5
- 82,6 kg 22 % #weight
)md"_s;

const auto kGymPlan = uR"md(tags:: workout-plan
rest:: 2 min

- Kniebeuge 5×5
- Bankdrücken 5×5
- Langhantelrudern 5×5
)md"_s;

const auto kRenovation = uR"md(---
tags: [projekt/wohnung]
status: in Arbeit
brulion: outline
---
# Wohnungsrenovierung

- Das Gesamtbudget: 12.000 Euro — kein Cent mehr! ^budget1
- Die Handwerker fangen um 9:00 an und hören um 17:00 auf (so mit den Nachbarn am [[{yesterday}]] abgesprochen).

## Kostenvoranschlag
| Posten | Preis | Menge | Gesamt |
|---|---:|---:|---:|
| Wandfarbe (10 l) | 55 | 4 | =[Preis]*[Menge] |
| Laminat (m²) | 25 | 32 | =[Preis]*[Menge] |
| Sockelleisten (m) | 6 | 40 | =[Preis]*[Menge] |
| Arbeitslohn | 4500 | 1 | =[Preis]*[Menge] |
| **Gesamt** | | | =sum(above) |

Was vom Budget übrig bleibt:

```calc
budget = 12000
farbe = 55 * 4
laminat = 25 * 32
leisten = 6 * 40
arbeitslohn = 4500
budget - farbe - laminat - leisten - arbeitslohn
```

## Aufgaben
- [x] Wandfarben aussuchen ✅ {weekAgo}
- [ ] Farbe bestellen ⏫ 📅 {in2}
- [ ] Alten Boden herausreißen ⏳ {in3}
- [ ] Sockelleisten im Baumarkt abholen 📅 {in5} ⏰ {in5} 16:00
- [ ] Monatsrate an die Handwerker zahlen 🔁 every month on the 10th 📅 {next10th}

## Notizen
- Farben: „Salbeigrün“ im Wohnzimmer, warmes Weiß in der Küche. #idee
- Die Abfrage unten sammelt alle offenen Aufgaben des Projekts.

```query
type:tasks path:Projekte status:open sort:due
```
)md"_s;

const auto kBooks = uR"md(---
tags: [lesen]
---
# Bücher 2026

| Titel | Autor | Seiten | Bewertung |
|---|---|---:|---:|
| Die Verwandlung | Franz Kafka | 96 | 4 |
| Der Steppenwolf | Hermann Hesse | 288 | 4 |
| Solaris | Stanisław Lem | 240 | 5 |
| Effi Briest | Theodor Fontane | 336 | 5 |
| **Summe / Durchschnitt** | | =sum(above) | =avg(above) |

## Zu lesen
- [/] Buddenbrooks — Thomas Mann #[[zu lesen]]
  - Ich lese 40 Seiten am Tag.
- [ ] Der Vorleser — Bernhard Schlink #[[zu lesen]]
- [ ] Tschick — Wolfgang Herrndorf #[[zu lesen]]

Dieselben Bücher als Board — zieh eine Karte in eine andere Spalte, und der Status der Aufgabe ändert sich:

```query
type:tasks page:this tag:[[zu lesen]] view:board
```

Wie viele Tage noch, bis ich „Buddenbrooks“ ausgelesen habe?

```calc
seiten = 760
gelesen = 200
(seiten - gelesen) / 40
```

> [!quote] Stanisław Lem, Solaris
> Wir wollen den Kosmos gar nicht erobern, wir wollen nur die Erde bis an seine Grenzen ausdehnen.
)md"_s;

const auto kRecipes = uR"md(---
tags: [kochen]
brulion: document
---
# Rezepte

## Kartoffelpuffer
- Zutaten (etwa 12 Stück):
  - 1 kg mehligkochende Kartoffeln, 1 Zwiebel, 2 Eier
  - 3 Esslöffel Mehl, 1 Teelöffel Salz, eine Prise Muskat
- Kartoffeln und Zwiebel fein reiben und gut ausdrücken, dann mit den Eiern, dem Mehl und den Gewürzen verrühren.
- In heißem Öl von beiden Seiten goldbraun braten — dazu Apfelmus.

## Omas Apfelkuchen
- Äpfel: säuerliche, zum Beispiel Boskoop, und reichlich Zimt.
- Mürbeteig: 300 g Mehl, 200 g Butter, 100 g Zucker, 3 Eigelb.

> [!tip] Für eine größere Backform
> Nimm die Zutaten mal 1,5:

```calc
mehl = 300
butter = 200
mehl * 1,5
butter * 1,5
```

## Linsensuppe
- [ ] Frische Wiener Würstchen kaufen #einkaufen ⏰ {nextSaturday} 10:00
- Tellerlinsen, Suppengrün, ein paar Kartoffeln, ein Schuss Essig.
)md"_s;

const auto kJournalTemplate = uR"md(## Tagesplan
- [ ]

## Notizen
-
)md"_s;

const auto kMeetingTemplate = uR"md(---
tags: [besprechung]
---
# {{title}}
Datum: {{date}} {{time}}

## Teilnehmende
-

## Beschlüsse
-

## Aufgaben
- [ ]
)md"_s;

const auto kPlanSvg = uR"svg(<svg xmlns="http://www.w3.org/2000/svg" width="480" height="300" viewBox="0 0 480 300">
  <rect x="0" y="0" width="480" height="300" fill="#fbf7ee"/>
  <g fill="none" stroke="#1f2430" stroke-width="4">
    <rect x="20" y="20" width="440" height="260"/>
    <line x1="260" y1="20" x2="260" y2="180"/>
    <line x1="20" y1="180" x2="200" y2="180"/>
    <line x1="320" y1="180" x2="460" y2="180"/>
  </g>
  <g fill="#9fc3e6" opacity="0.35">
    <rect x="22" y="22" width="236" height="156"/>
  </g>
  <g font-family="sans-serif" font-size="18" fill="#1f2430">
    <text x="80" y="105">Wohnzimmer</text>
    <text x="320" y="105">Küche</text>
    <text x="60" y="240">Schlafzimmer</text>
    <text x="320" y="240">Badezimmer</text>
  </g>
  <text x="240" y="296" font-family="sans-serif" font-size="12" fill="#e2574c" text-anchor="middle">Grundriss — Renovierung</text>
</svg>
)svg"_s;

// A deck of flashcards (docs/SYNTAX.md §15): a few cards reviewed already (the Spaced Repetition
// plugin's SM-2 comments: one due today, one tomorrow), the others new. (The tag keeps
// "flashcards": the decks are found by the tags "flashcards" and "fiszki".)
const auto kDeck = uR"md(---
tags: [flashcards/spanisch]
---
# Spanisch

Wörter für die erste Woche. Jede Zeile mit `::` ist eine Karteikarte — öffne **Karteikarten** in der Seitenleiste, um sie zu lernen. Eine Zeile mit `:::` funktioniert in beide Richtungen, und eine Frage mit einer Zeile `?` und der Antwort darunter ist eine Karte über mehrere Zeilen.

## Tiere
el perro::der Hund <!--SR:!{today},4,250-->
el gato::die Katze <!--SR:!{tomorrow},6,260-->
la tortuga:::die Schildkröte
el caballo::das Pferd

## Redewendungen
¿Cómo estás?
?
Wie geht es dir? — Antwort: *Estoy bien, gracias.*

Spanisch ==ser== ist „sein“ auf Dauer, und ==estar== — „sein“ für den Moment.

## Zahlen
#flashcards/spanisch/zahlen

uno::eins
dos::zwei
tres::drei
)md"_s;

/// A canvas (docs/SYNTAX.md §2 "Canvases"): the renovation on one board, as Obsidian writes it.
const auto kCanvas = uR"json({
	"nodes":[
		{"id":"5a1c0e7f3b9d2a46","type":"group","x":-480,"y":-300,"width":1000,"height":660,"label":"Wohnungsrenovierung","color":"4"},
		{"id":"b81f4d2c6e0a9375","type":"text","text":"# Plan\n\n- [x] Wandfarbe aussuchen\n- [ ] Farbe bestellen\n- [ ] Alten Boden herausreißen\n\nBudget: 12.000 € #projekt/wohnung","x":-450,"y":-260,"width":330,"height":260,"color":"4"},
		{"id":"c4e2a9b7d1f05863","type":"file","file":"Projekte/Wohnungsrenovierung.md","subpath":"#Kostenvoranschlag","x":-80,"y":-260,"width":570,"height":320},
		{"id":"d9b3f6a0c2e74158","type":"file","file":"assets/grundriss.svg","x":-450,"y":40,"width":330,"height":290},
		{"id":"e7a5c1d8b4f20396","type":"text","text":"Farben: **Salbeigrün** im Wohnzimmer, warmes Weiß in der Küche.","x":-80,"y":110,"width":360,"height":110,"color":"3"},
		{"id":"f2d8b6e4a0c71935","type":"text","text":"Ein Doppelklick auf eine freie Stelle fügt eine Karte hinzu. Zieh vom Kreis an der Seite einer Karte auf eine andere Karte, um sie zu verbinden.","x":600,"y":-260,"width":320,"height":150,"color":"6"},
		{"id":"a3c9e1f7b5d04682","type":"link","url":"https://jsoncanvas.org","x":600,"y":-40,"width":320,"height":140}
	],
	"edges":[
		{"id":"1b2c3d4e5f607182","fromNode":"b81f4d2c6e0a9375","fromSide":"right","toNode":"c4e2a9b7d1f05863","toSide":"left","label":"Kosten"},
		{"id":"2c3d4e5f60718293","fromNode":"d9b3f6a0c2e74158","fromSide":"right","toNode":"e7a5c1d8b4f20396","toSide":"left"},
		{"id":"3d4e5f6071829304","fromNode":"f2d8b6e4a0c71935","fromSide":"bottom","toNode":"a3c9e1f7b5d04682","toSide":"top","toEnd":"none","color":"6"}
	]
}
)json"_s;
} // namespace de

/// The sample notebook's texts and paths in one language.
struct SampleTexts {
    QStringView welcome, docsNotebook, today, yesterday, weekAgo;
    QStringView projectPath, project, booksPath, books, recipesPath, recipes;
    QStringView journalTemplate, meetingTemplatePath, meetingTemplate, picturePath, picture;
    QStringView deckPath, deck;
    QStringView canvasPath, canvas;
    QStringView threeDaysAgo, twoWeeksAgo, gymPlanPath, gymPlan;
};

SampleTexts sampleTexts(QStringView language)
{
    switch (dates::uiLocaleOr(language)) {
    case dates::UiLocale::Polish:
        return {pl::kWelcome,
                pl::kDocsNotebook,
                pl::kToday,
                pl::kYesterday,
                pl::kWeekAgo,
                u"Projekty/Remont mieszkania.md",
                pl::kRemont,
                u"Książki 2026.md",
                pl::kBooks,
                u"Przepisy.md",
                pl::kRecipes,
                pl::kJournalTemplate,
                u"templates/Spotkanie.md",
                pl::kMeetingTemplate,
                u"assets/plan-mieszkania.svg",
                pl::kPlanSvg,
                u"Nauka/Hiszpański.md",
                pl::kDeck,
                u"Projekty/Plan remontu.canvas",
                pl::kCanvas,
                pl::kThreeDaysAgo,
                pl::kTwoWeeksAgo,
                u"Plan treningowy A.md",
                pl::kGymPlan};
    case dates::UiLocale::German:
        return {de::kWelcome,
                de::kDocsNotebook,
                de::kToday,
                de::kYesterday,
                de::kWeekAgo,
                u"Projekte/Wohnungsrenovierung.md",
                de::kRenovation,
                u"Bücher 2026.md",
                de::kBooks,
                u"Rezepte.md",
                de::kRecipes,
                de::kJournalTemplate,
                u"templates/Besprechung.md",
                de::kMeetingTemplate,
                u"assets/grundriss.svg",
                de::kPlanSvg,
                u"Lernen/Spanisch.md",
                de::kDeck,
                u"Projekte/Renovierungsplan.canvas",
                de::kCanvas,
                de::kThreeDaysAgo,
                de::kTwoWeeksAgo,
                u"Trainingsplan A.md",
                de::kGymPlan};
    case dates::UiLocale::English:
        break;
    }
    return {en::kWelcome,
            en::kDocsNotebook,
            en::kToday,
            en::kYesterday,
            en::kWeekAgo,
            u"Projects/Home renovation.md",
            en::kRenovation,
            u"Books 2026.md",
            en::kBooks,
            u"Recipes.md",
            en::kRecipes,
            en::kJournalTemplate,
            u"templates/Meeting.md",
            en::kMeetingTemplate,
            u"assets/floor-plan.svg",
            en::kPlanSvg,
            u"Learning/Spanish.md",
            en::kDeck,
            u"Projects/Home renovation plan.canvas",
            en::kCanvas,
            en::kThreeDaysAgo,
            en::kTwoWeeksAgo,
            u"Workout plan A.md",
            en::kGymPlan};
}

} // namespace

QString sampleNotebookFolder(QStringView language)
{
    switch (dates::uiLocaleOr(language)) {
    case dates::UiLocale::Polish:
        return u"Przykładowy brulion"_s;
    case dates::UiLocale::German:
        return u"Beispiel-Notizbuch"_s;
    case dates::UiLocale::English:
        break;
    }
    return u"Sample notebook"_s;
}

QString demoWelcomePage(QStringView language)
{
    switch (dates::uiLocaleOr(language)) {
    case dates::UiLocale::Polish:
        return u"Witaj w Brulionie.md"_s;
    case dates::UiLocale::German:
        return u"Willkommen bei Brulion.md"_s;
    case dates::UiLocale::English:
        break;
    }
    return u"Welcome to Brulion.md"_s;
}

QList<DemoFile> demoVaultFiles(const QDateTime &now, QStringView language)
{
    const SampleTexts texts = sampleTexts(language);
    const QDate today = now.date();
    const QHash<QString, QString> vars{
            {u"today"_s, iso(today)},
            {u"yesterday"_s, iso(today.addDays(-1))},
            {u"weekAgo"_s, iso(today.addDays(-7))},
            {u"tomorrow"_s, iso(today.addDays(1))},
            {u"in2"_s, iso(today.addDays(2))},
            {u"in3"_s, iso(today.addDays(3))},
            {u"in5"_s, iso(today.addDays(5))},
            {u"nextMonday"_s, iso(nextWeekday(today, Qt::Monday))},
            {u"nextSaturday"_s, iso(nextWeekday(today, Qt::Saturday))},
            {u"next10th"_s, iso(nextTenth(today))},
            {u"docs"_s, texts.docsNotebook.toString()},
    };
    const VaultConfig config;
    const auto journal = [&](QDate d) { return markdown::journalPathForDate(d, config); };
    return {
            {demoWelcomePage(language), fill(texts.welcome, vars)},
            {journal(today), fill(texts.today, vars)},
            {journal(today.addDays(-1)), fill(texts.yesterday, vars)},
            {journal(today.addDays(-7)), fill(texts.weekAgo, vars)},
            {texts.projectPath.toString(), fill(texts.project, vars)},
            {texts.booksPath.toString(), fill(texts.books, vars)},
            {texts.recipesPath.toString(), fill(texts.recipes, vars)},
            {config.journalTemplate, texts.journalTemplate.toString()},
            {texts.meetingTemplatePath.toString(), texts.meetingTemplate.toString()},
            {texts.picturePath.toString(), texts.picture.toString()},
            {texts.deckPath.toString(), fill(texts.deck, vars)},
            {texts.canvasPath.toString(), texts.canvas.toString()},
            {journal(today.addDays(-3)), texts.threeDaysAgo.toString()},
            {journal(today.addDays(-14)), texts.twoWeeksAgo.toString()},
            {texts.gymPlanPath.toString(), texts.gymPlan.toString()},
    };
}

QString docsWelcomePage(QStringView language)
{
    switch (dates::uiLocaleOr(language)) {
    case dates::UiLocale::Polish:
        return u"Spis treści.md"_s;
    case dates::UiLocale::German:
        return u"Inhalt.md"_s;
    case dates::UiLocale::English:
        break;
    }
    return u"Contents.md"_s;
}

QList<DemoFile> docsVaultFiles(QStringView language)
{
    return guideFiles(dates::uiLanguage(language));
}

namespace {

/// LocalStore key of the record of written pages: { path: hash of the content written, or "" for
/// a page that was written once but is the user's now (changed or deleted) }.
const QString kDocsRecordKey = u"docs/written"_s;

/// A page as 0.3.0–0.3.5 wrote it (they kept no record): the hash (text::contentHash) of one of
/// its versions and the releases that shipped that version (bit 0 = 0.3.0 … bit 5 = 0.3.5).
struct LegacyPage {
    QStringView path;
    QStringView hash;
    quint8 releases = 0;
};
constexpr quint8 kAllLegacyReleases = 0x3f;
constexpr LegacyPage kLegacyPages[] = {
        {u"Dokument i konspekt.md", u"1a3847db096a68cc", 0x0f},
        {u"Dokument i konspekt.md", u"07a2aa74245cccc9", 0x30},
        {u"Dziennik, kalendarz i szablony.md", u"25c46ab029055233", 0x3f},
        {u"Format plików.md", u"19e3690de1791371", 0x3f},
        {u"Import i eksport.md", u"c778d68e43a33134", 0x3f},
        {u"Linki i odnośniki zwrotne.md", u"85f966d27af2b5da", 0x3f},
        {u"Obliczenia.md", u"157be2d7a7f72eb8", 0x07},
        {u"Obliczenia.md", u"a2a05af0f93b43ca", 0x38},
        {u"Pierwsze kroki.md", u"c95401dd7e00e3f6", 0x3f},
        {u"Przypomnienia i alarmy.md", u"070fac78559b6e07", 0x3f},
        {u"Skróty klawiszowe.md", u"4bc3730c7547924a", 0x3f},
        {u"Spis treści.md", u"47118489593860e9", 0x07},
        {u"Spis treści.md", u"02940f35c901e2a7", 0x38},
        {u"Synchronizacja.md", u"eb52f80bdfbc9f04", 0x01},
        {u"Synchronizacja.md", u"beeea9683e9bd3ba", 0x3e},
        {u"Tagi i właściwości.md", u"eda9f43c799b509f", 0x3f},
        {u"Wzory matematyczne.md", u"e2b44d31e1d076f9", 0x38},
        {u"Zadania.md", u"5a963851985af0cf", 0x3f},
        {u"Zapytania.md", u"8aaa9a048057db33", 0x3f},
};

/// Releases that shipped `path` with content `hash` (0 = none: changed by the user).
quint8 legacyReleases(const QString &path, const QString &hash)
{
    quint8 releases = 0;
    for (const LegacyPage &p : kLegacyPages) {
        if (p.path == path && p.hash == hash)
            releases |= p.releases;
    }
    return releases;
}

/// The record a notebook written by 0.3.0–0.3.5 would have: a page still as one of those
/// versions wrote it is recorded with its hash (so it is updated), any other content of a
/// page they wrote as the user's. A missing page counts as deleted by the user when every
/// release that may have written this notebook (judged by the versions of the unchanged pages)
/// shipped it; a page only some of them had (added later) is left out, so it gets written.
QJsonObject legacyRecord(Vault &vault)
{
    QHash<QString, quint8> shipped; // path -> releases with any version of it
    for (const LegacyPage &p : kLegacyPages)
        shipped[p.path.toString()] |= p.releases;
    QHash<QString, QString> onDisk; // path -> content hash
    quint8 possible = kAllLegacyReleases;
    for (auto it = shipped.cbegin(); it != shipped.cend(); ++it) {
        if (!vault.exists(it.key()))
            continue;
        const QString hash = text::contentHash(vault.readText(it.key()));
        onDisk.insert(it.key(), hash);
        if (const quint8 releases = legacyReleases(it.key(), hash))
            possible &= releases;
    }
    if (!possible) // versions that never shipped together: no conclusion
        possible = kAllLegacyReleases;
    QJsonObject record;
    for (auto it = shipped.cbegin(); it != shipped.cend(); ++it) {
        if (const auto disk = onDisk.constFind(it.key()); disk != onDisk.cend())
            record.insert(it.key(), legacyReleases(it.key(), *disk) ? *disk : QString());
        else if ((it.value() & possible) == possible)
            record.insert(it.key(), QString());
    }
    return record;
}

/// updateDocsVault(); `legacy`: the pages may have been written by 0.3.0–0.3.5 (the Polish ones).
DocsUpdate updateDocs(Vault &vault, const QList<DemoFile> &pages, bool legacy)
{
    DocsUpdate result;
    if (pages.isEmpty())
        return result; // a build without this language's pages: nothing to write, nothing dropped
    LocalStore *store = vault.store();
    QJsonObject record; // none: a new notebook, or one emptied to start over
    if (!vault.markdownFiles().isEmpty() && store->contains(kDocsRecordKey))
        record = store->get(kDocsRecordKey).toObject();
    else if (!vault.markdownFiles().isEmpty() && legacy)
        record = legacyRecord(vault); // written by 0.3.0–0.3.5
    const auto write = [&](const DemoFile &page) {
        if (vault.writeText(page.path, page.content, ChangeSource::Import))
            return true;
        result.ok = false;
        return false;
    };

    QSet<QString> current;
    for (const DemoFile &page : pages) {
        current.insert(page.path);
        const QString hash = text::contentHash(page.content);
        if (!vault.exists(page.path)) {
            if (record.contains(page.path))
                continue; // written before and deleted by the user: stays deleted
            if (!write(page))
                break;
            record.insert(page.path, hash);
            ++result.added;
            continue;
        }
        const QString onDisk = text::contentHash(vault.readText(page.path));
        if (onDisk == hash) {
            record.insert(page.path, hash);
        } else if (record.value(page.path).toString() == onDisk) {
            if (!write(page))
                break;
            record.insert(page.path, hash);
            ++result.updated;
        } else {
            ++result.kept; // the user's text: never overwritten
        }
    }
    if (result.ok) {
        for (const QStringList paths = record.keys(); const QString &path : paths) {
            if (current.contains(path))
                continue;
            // No longer part of the documentation: gone unless the user changed it (then it is
            // simply the user's page from now on).
            if (vault.exists(path) && text::contentHash(vault.readText(path)) == record.value(path).toString()) {
                if (!vault.remove(path, ChangeSource::Import)) {
                    result.ok = false;
                    break;
                }
                ++result.removed;
            }
            record.remove(path);
        }
    }
    store->set(kDocsRecordKey, record);
    // At once, not after the store's usual delay: pages updated to this version but missing from
    // a lost record would count as the user's (no known hash) and never be updated again.
    store->flush();
    return result;
}

} // namespace

DocsUpdate updateDocsVault(Vault &vault, QStringView language)
{
    // Only Polish pages can be 0.3.0–0.3.5's: those releases wrote no other language.
    return updateDocs(vault, docsVaultFiles(language), dates::uiLocaleOr(language) == dates::UiLocale::Polish);
}

DocsUpdate updateDocsVault(Vault &vault, const QList<DemoFile> &pages)
{
    return updateDocs(vault, pages, true);
}

VaultConfig demoVaultConfig()
{
    VaultConfig config;
    config.pageMode = config.journalMode;
    return config;
}

int seedDemoVault(Vault &vault, const QDateTime &now, QStringView language)
{
    int written = 0;
    if (!vault.exists(vaultConfigPath()) && !vault.saveConfig(demoVaultConfig()))
        return -1;
    for (const QList<DemoFile> files = demoVaultFiles(now, language); const DemoFile &file : files) {
        if (vault.exists(file.path))
            continue;
        if (!vault.writeText(file.path, file.content, ChangeSource::Import))
            return -1;
        ++written;
    }
    return written;
}

} // namespace brulion::shell
