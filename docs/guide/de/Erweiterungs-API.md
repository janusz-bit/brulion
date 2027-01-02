---
tags: [dokumentation]
aliases: [Plugin-API, WASM-API, ABI v2, Extension API]
brulion: document
---
# Erweiterungs-API

Alle Host-Fähigkeiten für ein Brulion-WebAssembly-[[Erweiterungen|Plugin]] (Plugin Kernel ABI v2, geschrieben in **Blood `v0.0.30`** oder **Rust** mit `brulion-plugin-sdk`) liegen unter dem Namensraum `brulion`. Diese Seite dokumentiert alle Host-Operationen, UI-Knoten, Plätze, Reaktionen, Capability-Seams, Grenzen und Fehler; [[Rezepte für Erweiterungen]] zeigt vollständige Blood- und Rust-Plugins in Aktion.

Um Ausdrücke auf dem Desktop interaktiv zu testen (mit installierter Blood-Toolchain), öffne die **Plugin-Konsole** (Blood Scratch, standardmäßig schreibgeschützt) oder führe `brulion-cli app eval 'brulion.today()'` aus. Zum sicheren Offline-Testen dienen `brulion-cli plugin test <ordner>`, `brulion-cli plugin check <ordner>` und `brulion-cli wasm run <plugin> <befehl>`.

## Konventionen und ABI-v2-Vertrag
- Eine **Seite** wird wie in einem Link benannt: Titel, Alias oder Pfad (`Projekte/Haus`). Ein Tag des Journals heißt wie sein ISO-Datum: `2026-11-13`.
- Ein **Datum** ist ISO-Text (`2026-11-13`), mit Uhrzeit `2026-11-13 09:00` (lokale Uhrzeit).
- Fehlende Werte kommen als JSON `null` zurück (z. B. `brulion.read` einer fehlenden Seite). Ungültige Argumente, fehlende Berechtigungen oder veraltete `ref` liefern einen Host-Fehler (`HOST_STATUS_ERR`, im Rust-SDK `Err(String)`).
- Rückgabewerte sind Kopien; Änderungen daran verändern keine Notiz, bis eine Schreiboperation aufgerufen wird.
- **ABI-v2-Exporte**: `memory`, `brulion_abi_version() -> 2`, `brulion_alloc(len) -> ptr`, `brulion_dealloc(ptr, len)`, `brulion_manifest() -> (ptr, len)`, `brulion_call(req_ptr, req_len) -> (ptr, len)` sowie optional `brulion_dispose() -> 0`.
- **Host-Importe (Zero-WASI-Allowlist)**: ausschließlich `brulion.host_call(op_ptr, op_len, args_ptr, args_len) -> (status, len)` und `brulion.host_read_result(dst_ptr, dst_len) -> i32`. Jeder WASI-Import wird fail-closed abgelehnt.

## Lesen
Lesen erfordert keine Berechtigung.

| Operation | Rückgabe |
|---|---|
| `brulion.pages(filter?)` | Namen aller Seiten (samt Journaltagen) alphabetisch; Filter `tag`, `prop` (Text oder Liste) oder `paths: true` (Pfade wie `Projekte/Haus.md`) |
| `brulion.page(name)` | `{ name, path, tags, props, date }` oder `null`, falls fehlend |
| `brulion.read(name)` | vollständiger UTF-8-Text der Seite oder `null` |
| `brulion.blocks(filter)` | Blöcke nach `{ page }`, `{ tag }` (optional `journal`, `from`, `to`) oder `{ prop }` (mit verschachtelten `children`) |
| `brulion.search(text, limit?)` | Volltext-Suchtreffer, beste zuerst (Standard 20, max. 200) |
| `brulion.query(text, limit?, offset?)` | eine [[Abfragen]]-Abfrage: `{ total, items }` (Standard 50, max. 1000 pro Aufruf; Seitenwechsel per `offset`) |
| `brulion.lines(name)` | rohe Zeilen `{ text, ref }` für zeilenweise Änderungen, oder `null` |
| `brulion.attachments()` | Nicht-Notiz-Dateien im Notizbuch (Bilder, PDFs, Audio) als relative Pfade |
| `brulion.links()` | aufgelöste Links zwischen Notizen `{ source, target, count }`, sortiert nach `source`, `target` |
| `brulion.revision()` | streng steigende Zahl bei jeder Notizbuch-Änderung (zum Caching von Ansichten) |
| `brulion.checkExtension(name, text)` | prüft einen älteren Erweiterungs-Notiztext; alte Luau-Notizen liefern `{ ok: false, error: "luau_removed" }` |

`brulion.blocks({ tag })` findet Blöcke, die das Tag direkt tragen. `brulion.query("tag:projekt")` erfasst auch untergeordnete Blöcke und Untertags wie `#projekt/haus`.

## Ein Block
`brulion.blocks`, `brulion.search`, `brulion.query` und Befehlskontext `params.block` beschreiben einen Block einheitlich:

| Feld | Bedeutung |
|---|---|
| `text` | erste Zeile ohne Aufzählungszeichen und Kontrollkästchen, inkl. Tags, Daten und Links |
| `plain` | reiner Text ohne Tags, Aufgabendaten und Linkklammern |
| `task` | `" "` offen, `"x"` erledigt, `"/"` in Arbeit, `"-"` abgebrochen, `">"` aufgeschoben oder `null` |
| `page`, `date` | Seitenname und ISO-Tag (im Journal) |
| `tags` | kleingeschriebene Tags ohne `#` |
| `props` | Blockeigenschaften (`key:: value`) |
| `children` | untergeordnete Blöcke (`brulion.blocks` und `params.block`) |
| `ref` | Compare-and-Swap-Verweis für Schreiboperationen; schlägt mit `stale` fehl, wenn sich die Zeile geändert hat |
| `path`, `line` | Dateipfad im Notizbuch und 1-basierte Zeilennummer |
| `excerpt` | passender Textausschnitt (`brulion.search`) |
| `due`, `scheduled`, `start`, `reminder` | Aufgabendaten und Erinnerungszeiten (`brulion.query`) |

## Schreiben
Um Notizen zu ändern, muss das Plugin `write` sowohl im Manifest (`declaredCaps` / `permissions`) als auch im Frontmatter seiner Notiz in `Erweiterungen/` (`permissions: [write]`) angeben und auf diesem Gerät freigegeben sein. Die Desktop-**Plugin-Konsole** (Blood Scratch) ist standardmäßig schreibgeschützt, solange `--allow-write` nicht gesetzt wird.

| Operation | Wirkung |
|---|---|
| `brulion.appendToJournal(date, text)` | hängt Text an das Journal dieses Tages an (legt aus Vorlage an); Fehler bei gesperrten verschlüsselten Tagen |
| `brulion.appendToPage(name, text)` | hängt an eine beliebige Seite an (legt sie bei Bedarf an) |
| `brulion.write(name, text)` | legt eine Seite an oder ersetzt sie samt Ordnern; lehnt gleichzeitige Änderungen mit `stale:` ab |
| `brulion.replaceBlock(ref, text, task?)` | ersetzt die erste Zeile eines Blocks unter Erhalt von Einrückung/Punkt/Daten; liefert neuen `ref` |
| `brulion.insertBlock(ref, text, where?)` | fügt Zeilen `"after"` (Standard), `"before"` oder als `"child"` ein; liefert ersten neuen `ref` |
| `brulion.removeBlock(ref)` | entfernt den Block samt Unterblöcken |
| `brulion.setTask(ref, status)` | setzt den Aufgabenstatus (`"x"`, `" "`, `"/"`, `"-"`, `">"`) inkl. Abschlussdatum; liefert neuen `ref` |
| `brulion.setProperty(ref, key, value)` | setzt oder entfernt (`null` / `""`) eine Eigenschaft `key:: value`; liefert `ref` |
| `brulion.setProperties(ref, pairs)` | setzt mehrere Eigenschaften in einem Schreibvorgang; liefert `ref` |
| `brulion.replaceLine(ref, text)` | ersetzt die gesamte Rohzeile; liefert neuen `ref` |
| `brulion.insertLine(ref, text, where?)` | fügt Rohzeilen `"after"` oder `"before"` ein; liefert ersten neuen `ref` |
| `brulion.removeLine(ref)` | entfernt genau diese Zeile |

## Hilfsfunktionen

| Operation | Rückgabe |
|---|---|
| `brulion.today()`, `brulion.now()` | heutiges Datum (`2026-11-13`) und aktuelle lokale Zeit (`2026-11-13 09:05`) |
| `brulion.daysBetween(a, b)` | Tagesabstand zwischen zwei ISO-Daten |
| `brulion.addDays(date, n)`, `brulion.addMonths(date, n)` | kalenderfeste Datumsarithmetik |
| `brulion.weekday(date)`, `brulion.weekStart()` | Wochentag `1` (Mo) … `7` (So) und Wochenbeginn des Notizbuchs |
| `brulion.weekdayName(n, form?)`, `brulion.monthName(n, form?)` | lokalisierte Namen (`"full"`, `"short"`, `"of"`) |
| `brulion.sorted(list)` | sprachgerechte natürliche Sortierung (`Kapitel 2` vor `Kapitel 10`, korrekte Umlaute/Diakritika) |
| `brulion.fold(text)`, `brulion.lower(text)` | Kleinschreibung ohne Akzente (`Żółw` → `zolw`) und Unicode-Kleinschreibung (`GRÜSSE` → `grüße`) |
| `brulion.plain(text)` | entfernt Tags und Linksyntax aus einer Zeile |
| `brulion.parseRecurrence(text)`, `brulion.parseWeekdays(text)` | liest Wiederholungsregeln und Wochentagslisten (DE/EN/PL) |
| `brulion.formatRecurrence(rule, lang?)` | formatiert eine Wiederholung in `"en"`, `"pl"` oder `"de"` |
| `brulion.formatNumber(n, decimals?)` | lokal formatierte Zahl (Dezimalkomma in deutschen/polnischen Notizbüchern) |
| `brulion.toUtc(datetime)`, `brulion.fromUtc(text)` | wandelt lokale `YYYY-MM-DD HH:mm` in/aus UTC um |
| `brulion.lang()`, `brulion.uiLang()` | Sprache des Notizbuchs und der Oberfläche (`"en"`, `"pl"`, `"de"`) |
| `brulion.log(text)` | schreibt eine Zeile in das Protokoll der Plugin-Konsole |
| `brulion.status(text)` | vorübergehende Statusmeldung bei längeren Aufrufen (`""` löscht) |
| `brulion.timer` (`timer.set`), `brulion.stopTimer` (`timer.clear`), `brulion.timer.list` | startet, stoppt und listet Plugin-Timer |
| `brulion.notify(text, opts?)` | sendet eine Benachrichtigung (`{ title?, page? }`), max. 10/Stunde je Plugin |
| `brulion.data(name, key?)` | schreibgeschützte Datenpakete für eingebaute Plugins (`null` bei eigenen Plugins) |

## Manifest, Befehle, Ansichten und Aktionen
`brulion_manifest()` liefert ein JSON-Objekt (max. 64 KiB) mit `abiVersion: 2`, `id`, `name`, `version`, `description`, `icon`, `sourceLang` (`"blood"` oder `"rust"`), `requires`, `declaredCaps`, `permissions`, `commands`, `views`, `contributions`, `decorators`, `replaceViews`, `inputRules`, `tagStyles`, `theme`, `hooks`, `middleware`, `middlewarePriority`, `macros`, `variables`, `settings`, `toolsets`, `seams` sowie eingebetteten `docs` (`readme`, `readmeMarkdown`, `topics`, `topicMarkdown`).

- **Befehle** (`kind: "command"`, `name`): `{ name, label, block?, palette?, key?, chat? }`. `params` enthält `page`, `block`, `selection`, `folder`, `path`, `shared`, `messages`/`omitted` sowie `args`. Ein zurückgegebener Text oder `{ message, tone?, button? }` erscheint als Meldung.
- **Ansichten** (`kind: "view"`, `name`) & **Aktionen** (`kind: "action"`, `name`, `action`): `{ name, label?, icon?, panel?, actions? }`. Ansichten müssen rein lesend bleiben (keine Schreibvorgänge, Fragen oder KI-Aufrufe). Bedienelemente rufen Aktionen mit `args` auf; danach wird die Ansicht automatisch neu gezeichnet.

| UI-Baustein (`brulion.ui.*`) | Darstellung |
|---|---|
| `column`, `row`, `card`, `grid` | vertikale Spalte, horizontale Steuerungsreihe, Karte und mehrspaltiges Raster |
| `heading`, `text`, `mutedText`, `styledText`, `markdown`, `divider` | Überschrift, Text / dezenter / farbiger Text mit Symbol, gerendertes Markdown, Trennlinie |
| `link(page, label?, line?)`, `open(label, view, params?, opts?)`, `run(label, command, opts?)` | Seitenlink, andere Ansicht öffnen, Plugin-Befehl ausführen |
| `button(label, action, args?, opts?)`, `menu(items, label?)`, `check`, `stepper` | Aktions-Schaltflächen (`primary`, `tone`, `icon`, `hint`, `key`), Kontextmenüs, Kontrollkästchen, Zahlen-Stepper |
| `input`, `select`, `slider`, `date`, `toggle`, `progress` | ein-/mehrzeiliges Textfeld, Auswahlmenü, Schieberegler, Datumsauswahl, Schalter, Fortschrittsbalken |
| `stats`, `table`, `chart`, `month`, `heatmap`, `pictures`, `empty` | Kennzahlen-Kacheln, Tabellen, Linien-/Balkendiagramme, Monatskalender, Heatmap, Bildreihe, Leerzustand |
| `header`, `tabs`, `timerBanner`, `pager` | Seitenkopf, Ansichts-Tabs, aktiver Timer-Balken, Zeitraum-Pager (`←`/`→`) |
| `builtinSlot(slot, fallback?)` | bettet in einem `wrap`-Dekorator Brulions eingebauten Inhalt für `slot` ein (bis zu 4 Ebenen, automatischer Rückfall bei Fehler) |

Ansichten lassen sich auch über ```` ```view ````-Codeblöcke (`<plugin-id>/<view-name>`) in Seiten einbetten oder im Seitenbereich verankern (`panel: "page" | "journal" | "sidebar" | "true"`).

## Makros und Vorlagenvariablen
- **Makros** (`kind: "macro"`, `name`): für `{{ext:<plugin>/<makro> argumente}}` (`params`: `args`, `text`, `page`, `path`, `date`). Schreibgeschützt, 250-ms-Budget, max. 400 Zeichen; liefert Text, Zahl oder Inline-UI-Knoten (`text`, `link`, `heading`).
- **Vorlagenvariablen** (`kind: "variable"`, `name`): für `{{<plugin>/<variable>}}` beim Anwenden einer Vorlage (`params.date`). Schreibgeschützt, 1-s-Budget; liefert einmalig eingefügtes Markdown.

## Reaktionen (Hooks)
Deklariere Ereignisnamen in `hooks` des Manifests und behandle `kind: "hook"`, `name: "<ereignis>"`:

| Ereignis | Wann | Nutzdaten (`params`) |
|---|---|---|
| `"save"` | direkt nach dem Speichern einer Seite auf diesem Gerät | `page`, `path` |
| `"change"` | nach Notizänderungen aus beliebiger Quelle (gebündelt) | `pages`, `paths`, `by`, `sources` (`"app"`, `"extension"`, `"sync"`, `"other"`) |
| `"task"` | Aufgabenstatus wurde geändert | Blockfelder plus `task`, `previous`, `source`, `by` |
| `"journal"` | eine neue Tagesnotiz wurde angelegt | `date`, `page`, `path`, `source`, `by` |
| `"open"` | Notizbuch wurde geöffnet | `date` |
| `"day"` | Tageswechsel während Brulion läuft | `date`, `previous` |
| `"timer"` | eigener Plugin-Timer ist abgelaufen (`late: true` nach Neustart) | `label`, `seconds`, `late` |
| `"route"` | angezeigte Ansicht oder Seite hat gewechselt | `view`, `page`, `path`, `date`, `previous`, `extension`, `name` |

Reaktionen hören niemals eigene Schreibvorgänge, begrenzen Plugin-Kaskaden auf 4 Runden, können keine interaktiven Fragen stellen und unterliegen stündlichen Kontingenten. Die Browser-Ausgabe führt keine Reaktionen aus.

## Fragen, Einstellungen, Timer, Benachrichtigungen und KI
- **Interaktive Rückfragen** (nur in Befehlen und Aktionen; transparentes WASM-Suspend/Resume): `brulion.ask(frage)`, `brulion.choose(frage, optionen)` (bis 500), `brulion.form(titel, felder)` (bis 50).
- **Einstellungen**: `settings` im Manifest (oder `brulion.settings`); gerätelokales Lesen/Schreiben über `brulion.setting(key)` und `brulion.setSetting(key, value)` (64 KiB, nie synchronisiert).
- **Timer & Benachrichtigungen**: `brulion.timer(sekunden, { label?, message? })` (Alias `timer.set`), `brulion.stopTimer()` (`timer.clear`), `brulion.timer.list()` und `brulion.notify(text, { title?, page? })` (max. 10/Stunde, 1000 Zeichen).
- **KI** (braucht `permissions: [ai]`): `brulion.ai(frageOderOptionen)` (`prompt`, `system`, `model`, `maxTokens`, `effort`, `thoughts`, `messages`, `tools`; 5-Minuten-Limit; `images` liefert derzeit einen Fehler; im Browser deaktiviert) sowie `brulion.aiModel()`.

## Die App
`brulion.app.*` liest und gestaltet Brulion selbst. Lesen braucht keine Berechtigung; Änderungen benötigen `permissions: [app]`. Alle Registrierungen hängen an der Plugin-Generation und werden beim Entladen oder Neuladen sauber zurückgenommen.

| Operation | Wirkung |
|---|---|
| `brulion.app.state()` | aktuelle `view`, `page`, `date`, `dark`, `touch`, `narrow`, `width`, `height`, `platform`, `language` |
| `brulion.app.commands()`, `brulion.app.run(id)` | listet oder startet Befehle der Palette (`"go.calendar"`, `"theme.toggle"`) |
| `brulion.app.settings()`, `brulion.app.get(key)`, `brulion.app.set(key, value)` | liest/ändert erlaubte Geräte- und Notizbucheinstellungen |
| `brulion.app.navigate(view)`, `brulion.app.open(page, opts?)`, `brulion.app.back()` | navigiert zu Ansichten und öffnet Seiten (Seitenbereich oder Zeile) |
| `brulion.app.toast(text, opts?)` | zeigt eine Meldung mit optionalem Ton und Aktions-Schaltfläche |
| `brulion.app.theme(tokens)` | überschreibt Design-Tokens (`bg`, `fg`, `accent`, `radius`, `space`, Schriften, `light`/`dark`) |
| `brulion.app.contribute(slot, item)`, `brulion.app.remove(slot, id)`, `brulion.app.contributions()` | verwaltet Einträge an 15 Plätzen (`toolbar`, `statusbar`, `sidebar`, `pageMenu`, `blockMenu`, `slash`, `tabMenu`, `folderMenu`, `bottomNav`, `keyboardToolbar`, `share`, `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`) |
| `brulion.app.decorate(spec)`, `brulion.app.decorators(slot?)` | registriert/listet typisierte Platz-Dekoratoren über 5 Kardinalitäten (`single`, `list`, `keyed`, `chain`, `wrap`) inkl. `agents.toolCard`, `note.blockRenderer` (eingebaute Blöcke `calc`, `dataview`, `mermaid`, `chart`, `base`, `view` bleiben geschützt) und `agents.mentionProvider`; `settings` und `extensions` sind geschützt |
| `brulion.app.inputRule(rule)`, `brulion.app.inputRules()` | ergänzt/listet Tippregeln neben Brulions 9 eingebauten Typografieregeln (`->`, `<-`, `--`, `...` usw.) |
| `brulion.app.tagStyle(style)`, `brulion.app.tagStyles()` | färbt Blöcke nach Tag mit Design-Tönen oder `#rrggbb` |
| `brulion.app.replaceView(view, target)`, `brulion.app.replacedViews()` | ersetzt `"journals"`, `"tasks"`, `"calendar"`, `"habits"`, `"graph"`, `"allPages"`, `"tags"` oder `"search"` durch eine Plugin-Ansicht |

## Capability-Seams, Middleware und gemeinsamer Code
- **Capability-Seams** (Manifest `seams` + `toolsets`):
  - `tools` (`kind: "tool"`, `action: toolset_id`, `name: tool_name`) — umschaltbare Agenten-Werkzeuge (64-KiB-Ausgabelimit).
  - `prompt-sections` (`kind: "seam"`, `name: "prompt-sections"`) — liefert `{ title, markdown }` (8 KiB/Plugin, 32 KiB/Runde, als nicht vertrauenswürdige Daten eingezäunt).
  - `importer`, `exporter`, `webhook-trigger` (`kind: "seam"`) — reine Transformationen; der Host erzwingt Notizbuch-Grenzen, Base64-/Größenlimits und sichere Dateinamen.
- **Begrenzte Middleware** (Manifest `middleware` + `middlewarePriority`, `kind: "middleware"`): geordnete `waterfall`-Kette (max. 8 Plugins, 250 ms & 25M Fuel je Schritt): `agent/pre-step` (fail-open), `tools/pre-execute` (fail-closed; kann Nutzerbestätigungen nie automatisch freigeben), `tools/post-execute` (fail-open Schwärzung/Kürzung) und `agent/turn-stopping` (max. 2 Fortsetzungen).
- **Code teilen**: Teile Hilfsfunktionen zur Kompilierzeit über Blood-Pakete oder Rust-Crates und gib Laufzeitabhängigkeiten im Manifest über `requires` an (Zyklusprüfung aktiv; ein dynamisches `brulion.require` gibt es nicht).

## Grenzen
Standardgrenzen pro Aufruf: 64 MiB linearer Speicher, 16 MiB IPC, 64 KiB Manifest, 500M Instruktions-Fuel (~5 s für Befehle/Ansichten; 250 ms Makros, 1 s Vorlagenvariablen, 100M Seam-Fuel, 25M / 250 ms Middleware-Schritt), max. JSON-Tiefe 64. Ansichten rendern bis zu 2000 Zeilen und 24 Bedienelemente pro Reihe; `brulion.blocks` bis 20 000 Blöcke; `brulion.ai` bis 200 000 Zeichen; `brulion.choose` bis 500 Optionen; `brulion.form` bis 50 Felder; Timer-Beschriftung 100 Zeichen; Benachrichtigungen 1000 Zeichen und 10/Stunde; Plugin-Einstellungen 64 KiB.

## Fehler

| Meldung | Bedeutung |
|---|---|
| `permission denied: write` / `ai` / `app` | Plugin-Notiz oder Manifest fehlt die Berechtigung oder wartet auf Freigabe |
| `stale: the block changed since it was read` | Block/Zeile wurde seit dem Lesen geändert; neu lesen und erneut versuchen |
| `not a block reference` | übergib einen `ref` aus `blocks`, `query`, `search` oder `params.block` |
| `the task status must be one character` | übergib `" "`, `"x"`, `"/"`, `"-"` oder `">"` |
| `invalid date` | Datum muss gültiges ISO `YYYY-MM-DD` sein |
| `out of fuel` / `timeout` | Ausführung überschritt das Instruktions- oder Zeitlimit |
| `zero-WASI violation` / `forbidden import` | `.wasm` importiert Funktionen außerhalb von `brulion.host_call` / `brulion.host_read_result` |
| `luau_removed` | früherer Luau-Code wird nicht mehr unterstützt; baue ein Blood- oder Rust-WASM-Plugin |
| `blood_toolchain_unavailable` | Desktop Blood Scratch bzw. Blood-Builds benötigen die externe `blood`-Toolchain |
| `A view cannot wait for a question or for AI` | rufe `ask`/`choose`/`form`/`ai` nur in Befehlen oder Ansichtsaktionen auf, nie beim Zeichnen von Ansichten oder in Hooks |
| `a macro or a template variable cannot change notes` | Makros und Vorlagenvariablen sind strikt schreibgeschützt |

## Was in der App funktioniert und bekannte Lücken

Einige der oben beschriebenen Funktionen sind in der aktuellen Desktop-App noch nicht angebunden (sie funktionieren in der Erweiterungs-Engine oder in der Befehlszeile und sind für künftige Updates vorgemerkt):

* **Ein neuer Tag** — die Reaktion `"day"` läuft, ist aber noch nicht durch eine automatisierte App-Prüfung abgedeckt.
* **Timer und Benachrichtigungen** — `brulion.timer`, `brulion.stopTimer` und `brulion.notify` funktionieren in der Desktop-App (Countdown-Leiste unter der oberen Leiste in jeder Ansicht, Stopp-Schaltfläche, Erhalt über Neustarts hinweg, Abschlussbenachrichtigung und `"timer"`-Reaktion, Begrenzung und Seitenlink). `brulion.timer.list`, `brulion.ui.timerBanner`, `brulion.ui.grid`, `brulion.ui.mutedText` und `brulion.ui.styledText` haben noch keine eigenen automatisierten Desktop-Prüfungen.
* **Plätze in der Oberfläche: Kontext, Telefon und Teilen** — alle fünfzehn Beitragsplätze und typisierten Platz-Dekoratoren (`brulion.app.decorate`, `brulion.app.decorators` und `brulion.ui.builtinSlot` über die Modi `single`, `list`, `keyed`, `chain` und `wrap`, darunter `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`, `agents.toolCard`, `note.blockRenderer` und `agents.mentionProvider`) funktionieren in der Desktop-App, ein Eintrag mit `run` führt diesen Befehl der Befehlspalette aus, und ein vorgeschlagenes `key` funktioniert, solange nichts anderes es belegt, und steht in Einstellungen → Tastenkürzel. In der Desktop- und Android-App erfährt ein Befehl, der von einem Eintrag ausgeführt wird, weiterhin nur die Seite, auf der er benutzt wurde (`ctx.page`): `ctx.block`, `ctx.selection`, `ctx.path`, `ctx.folder` und `ctx.shared` erreichen nur die Befehle, die die Browser-Ausgabe ausführt. `bottomNav` und `keyboardToolbar` sind noch nicht durch eine automatisierte App-Prüfung bei Telefonbreite abgedeckt, `share` nicht unter Android; das Teilen von Dateien übergibt nur ihren Text (kein `ctx.shared.files`), und das Teilen-Ziel des Browsers und „Öffnen mit“ zeigen keine Teilen-Aktionen.
* **Makros, Vorlagenvariablen, Ansichtsblöcke und Seitenbereich-Ansichten** — Plugin-Makros zeigen berechnete Werte (sowie Fehler oder fehlende Freigabe), Vorlagenvariablen werden in Vorlagen aufgelöst, Ansichtsblöcke für Erweiterungen stellen ihre Ansichten dar, und Seitenbereich-Ansichten erscheinen im Inspektor. Keine automatisierte Prüfung der Desktop-App deckt sie bisher ab.
* **Eingaberegeln, Tag-Farben und ersetzte Ansichten** — `brulion.app.inputRule` (neben den 9 eingebauten Eingaberegeln), `brulion.app.tagStyle` (im Editor, in der Leseansicht und beim Export einzelner Seiten), `brulion.app.replaceView("journals", ...)` sowie die Parameter ersetzter Ansichten funktionieren in der Desktop-App.
* **Weitere fehlende App-Funktionen** — Luau-Scripting wurde entfernt; Plugins laufen als WebAssembly-Module (Blood oder Rust). Das Erstellen eines neuen Plugins aus der Befehlspalette, das Kopieren in ein anderes Notizbuch, Chat-Partner (`chat = true`) sowie Einstellungen für eigene Plugins stehen in der Desktop-App noch nicht bereit. `brulion.checkExtension` hat noch keine eigene automatisierte Desktop-Prüfung.
* **Statuszeile (`brulion.status`)** — von einer Erweiterung gesendeter Statustext wird in der Desktop-App derzeit ignoriert.
