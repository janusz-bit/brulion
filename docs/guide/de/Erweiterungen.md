---
tags: [dokumentation]
aliases: [Erweiterung, Plugin, Plugins, WASM, WebAssembly, Blood Scratch, Plugin-Konsole, Extensions]
brulion: document
---
# Erweiterungen

Brulion führt **WebAssembly-Plugins (WASM)** in einer reinen Rust-Sandbox (`wasmi`) auf dem Desktop, unter Android, in `brulion-cli` und in der Browser-Ausgabe aus (Plugin Kernel ABI v2). Ein Plugin ergänzt Befehle in der Befehlspalette, interaktive Ansichten — eigenständig, in einer Seite eingebettet oder im Seitenbereich —, typisierte UI-Plätze und Dekoratoren, Makros mit Live-Werten in Notizen, Vorlagenvariablen, Reaktionen auf Notizbuch-Ereignisse sowie Capability-Seams für KI-Agenten (Toolsets, Prompt-Abschnitte, Importer, Exporter, Webhook-Auslöser und begrenzte Middleware).

Plugins werden in **Blood (`v0.0.30`)** (empfohlen) oder **Rust** (`brulion-plugin-sdk`) geschrieben und in Zero-WASI-WebAssembly-Module kompiliert, die das geöffnete Notizbuch ausschließlich über die Host-API `brulion` erreichen — mit festen Fuel-, Speicher- und IPC-Grenzen und ohne Zugriff auf Dateisystem, Netzwerk oder andere Programme. *(Das frühere Luau-Scripting wurde in Plugin Kernel Stage 2 entfernt.)*

Brulions eigene Module [[Gewohnheiten]], [[Training]], [[Lernkarten]] und der [[KI|KI-Assistent]] werden als kompilierte eingebaute WebAssembly-Plugins über dieselbe `brulion`-API ausgeliefert: **Einstellungen → Erweiterungen** schaltet jedes ein oder aus (den Assistenten: **Einstellungen → KI**), und du kannst jedes eingebaute Plugin mit einer eigenen Plugin-Notiz in `Erweiterungen/` überschreiben (unten).

Diese Seite zeigt den Einstieg. [[Erweiterungs-API]] listet alle Host-Operationen, UI-Bausteine, Plätze, Seams, Grenzen und Fehlermeldungen auf, und [[Rezepte für Erweiterungen]] bietet sofort baubare Blood- und Rust-Beispiele.

## Dein erstes Plugin
Nutze `brulion-cli` (oder bitte einen KI-Coding-Agenten mit Brulions Skill `brulion-extensions`), um ein eigenständiges ABI-v2-Plugin anzulegen, zu testen, zu prüfen und zu verpacken:

```sh
# 1. Ein Blood- (oder --lang rust) ABI-v2-Plugin anlegen
brulion-cli plugin new hallo-plugin --lang blood

# 2. Unit-Tests, Zero-WASI-Audit und Dry-Run-Tests in wasmi ausführen
brulion-cli plugin test ./hallo-plugin
brulion-cli plugin check ./hallo-plugin

# 3. In den Ordner Erweiterungen/ deines Notizbuchs verpacken (nie automatisch freigegeben)
brulion-cli --vault ~/Notizen plugin apply ./hallo-plugin --vault-note
```

Dabei entsteht eine Markdown-Plugin-Notiz im Spezialordner deines Notizbuchs (`Erweiterungen/`, `Plugins/` oder `Wtyczki/`) mit YAML-Frontmatter (`tags: [plugin, wasm]`, `permissions`, `sha256`), deiner Dokumentation und einem eingebetteten Base64-Block ```` ```wasm+gzip ```` (oder `--raw` für unkomprimiertes ```` ```wasm ```` bzw. `--link` für eine Begleitdatei `wasm: datei.wasm`):

````markdown
---
tags: [plugin, wasm]
description: Minimales Hallo-Plugin.
permissions: []
sha256: <Hex-Digest>
---
# Hallo-Plugin

```wasm+gzip
<Base64-kodierte gzip-komprimierte .wasm-Binärdatei>
```
````

Öffne die Notiz in Brulion (oder **Einstellungen → Erweiterungen**), prüfe die angeforderten Berechtigungen samt SHA-256-Hash und klicke auf **Lesen und ausführen**, um es auf diesem Gerät freizugeben. Öffne dann die Befehlspalette (`Ctrl+K`) und führe **Hello (hallo-plugin)** aus. Aller Text rund um den ```` ```wasm+gzip ````-Block ist gewöhnliche Markdown-Dokumentation und bleibt bei Aktualisierungen über `plugin apply --vault-note` erhalten.

## So funktioniert es
Jedes Plugin exportiert einen kompakten ABI-v2-Vertrag (`brulion_abi_version() -> 2`, `brulion_alloc`, `brulion_dealloc`, `brulion_manifest`, `brulion_call` und optional `brulion_dispose`) und importiert nur zwei Host-Funktionen (`brulion.host_call` und `brulion.host_read_result` — null WASI-Imports).

1. Beim Laden ruft Brulion einmal `brulion_manifest()` auf, um `commands`, `views`, `contributions`, `decorators`, `replaceViews`, `inputRules`, `tagStyles`, `theme`, `hooks`, `middleware`, `macros`, `variables`, `settings`, `toolsets`, `seams` und eingebettete `docs` zu erfassen.
2. Wenn du einen Befehl startest, eine Ansicht öffnest, eine Schaltfläche anklickst oder ein Hook/Seam feuert, ruft Brulion `brulion_call(req)` mit `{ kind, name, action, params }` auf.
3. Innerhalb von `brulion_call` spricht das Plugin über die Host-API `brulion.*` mit dem Notizbuch (`today`, `pages`, `read`, `query`, `appendToJournal`, `replaceBlock`, `ui.*`, `app.*` und mehr in [[Erweiterungs-API]]).

Zustand im Arbeitsspeicher des Plugins lebt nur bis zum Neuladen oder Schließen von Brulion. Alles Dauerhafte gehört in deine Notizen.

## Berechtigungen und gerätelokale Freigabe
Notizen kommen von überall: aus Synchronisierung, Importen, geteilten Ordnern und von KI-Agenten. Eine Plugin-Notiz läuft auf einem Gerät niemals, bevor du ihren genauen SHA-256-Hash und ihre Berechtigungen dort ausdrücklich **freigegeben** hast:

```markdown
---
tags: [plugin, wasm]
permissions: [write]
sha256: <Hex-Digest>
---
```

- **Nur lesen** (`permissions: []`): liest Notizen, Abfragen, Links und Anhänge; kann nichts verändern.
- **`write`** (`zapis`): darf Notizen, Blöcke, Aufgaben und Eigenschaften anlegen oder ändern (jede Block-/Zeilenänderung prüft den Compare-and-Swap-`ref`, damit gleichzeitige Synchronisierungen nie still überschrieben werden).
- **`ai`**: darf `brulion.ai` über den in **Einstellungen → KI** eingerichteten Anbieter aufrufen (siehe [[KI]]).
- **`app`** (`aplikacja`): darf Design-Tokens, Einstellungen, UI-Beiträge, typisierte Platz-Dekoratoren, Eingaberegeln, Tag-Stile und ersetzte Ansichten anpassen (siehe [[Erweiterungs-API#Die App]]).

Ist eine Plugin-Notiz neu oder anderswo geändert worden, markiert Brulion sie als **wartend auf Freigabe**; **Lesen und ausführen** zeigt SHA-256-Hash, Metadaten und neu angeforderte Berechtigungen. Die Freigabe wird ausschließlich lokal auf diesem Gerät gespeichert (nie im Notizbuch synchronisiert und nie von `brulion-cli` geschrieben). Jede Änderung an Binärdatei oder Berechtigungen erfordert eine neue Freigabe. Der **Eingeschränkte Modus** unter **Einstellungen → Erweiterungen** pausiert sofort alle nicht eingebauten Plugins (sowie überschriebene eingebaute).

## Temporäres Testen und die Plugin-Konsole (Blood Scratch)
Beim Entwickeln auf dem Desktop kannst du Plugins testen, ohne dein Notizbuch zu verändern:

- **Temporäres Live-Laden**: `brulion-cli app load mein-plugin --project ./mein-plugin` (oder `--wasm datei.wasm`) lädt das Plugin nur für diese Sitzung in den Speicher (beim Beenden wieder weg). Nur-lesende Plugins starten sofort; privilegierte Berechtigungen (`write`, `ai`, `app`) warten auf ausdrückliche Freigabe in der App. Jede Live-Änderung erscheint im Menü **Live** der oberen Leiste und lässt sich mit einem Klick rückgängig machen. Zum dauerhaften Übernehmen dient `brulion-cli plugin export mein-plugin`.
- **Plugin-Konsole / Blood Scratch**: Öffne **Plugin-Konsole** aus der Palette (oder führe `brulion-cli app eval 'brulion.today()'` auf dem Desktop mit installierter Blood-Toolchain aus), um einzelne Blood-Ausdrücke am geöffneten Notizbuch auszuwerten. Sie ist **standardmäßig schreibgeschützt** (`--allow-write` erlaubt Schreibzugriffe) und sammelt `brulion.log`-Ausgaben sowie Plugin-Fehler (`brulion-cli app console`).

## Ansichten, Plätze, Dekoratoren und Reaktionen
- **Ansichten**: Eine Ansicht liefert einen deklarativen UI-Baum (`column`, `card`, `heading`, `text`, `link`, `button`, `check`, `stepper`, `menu`, `month`, `table`, `chart`, `heatmap`, `input`, `select`, `slider`, `date`, `toggle`, `progress`, `header`, `tabs`, `timerBanner`, `pager`, `builtinSlot`). Schaltflächen und Eingaben lösen benannte **Aktionen** aus, und die Ansicht zeichnet sich bei Notizänderungen selbstständig neu.
- **Typisierte UI-Plätze & Dekoratoren**: Plugins tragen Einträge zu 15 Plätzen bei (`toolbar`, `statusbar`, `sidebar`, `pageMenu`, `blockMenu`, `slash`, `tabMenu`, `folderMenu`, `bottomNav`, `keyboardToolbar`, `share`, `page.header`, `page.footer`, `agents.composer.controls`, `agents.composer.below`) und registrieren typisierte Dekoratoren (`single`, `list`, `keyed`, `chain`, `wrap`) — darunter `agents.toolCard`, `note.blockRenderer` und `agents.mentionProvider`. `wrap`-Dekoratoren betten Brulions Original-UI per `brulion.ui.builtinSlot` ein (bis zu 4 Ebenen tief, mit automatischem Rückfall bei Fehlern); **Einstellungen** und **Erweiterungen** sind geschützt und können nie ersetzt oder umhüllt werden.
- **Reaktionen**: Deklariere `hooks` (`save`, `change`, `task`, `journal`, `open`, `day`, `timer`, `route`) im Manifest, damit Brulion dein Plugin bei Ereignissen aufruft. Wiederholt fehlschlagende Hooks werden bis zum Neuladen automatisch pausiert.

## In deinen Notizen: Makros, Ansichten und Bereiche
- **Makros**: `{{ext:silownia/rekord Squat}}` oder `{{ext:nawyki/seria Lesen}}` zeigt Live-Werte mitten im Text jeder Notiz (tippe `{{` zur Auswahl). Nicht freigegebene Plugins zeigen bis zur Freigabe ein Schloss.
- **Eingebettete Ansichten**: Ein `view`-Codeblock, dessen erste Zeile `<plugin-id>/<view-name>` nennt (z. B. `nawyki/month`, `silownia/today`), rendert die interaktive Ansicht direkt auf der Seite.
- **Seitenbereiche**: Setze `panel: "page"`, `"journal"`, `"sidebar"` oder `"true"` bei einer Manifest-Ansicht, um sie neben Seiten, neben Journaltagen oder in der linken Seitenleiste einzublenden.
- **Vorlagenvariablen**: `{{<plugin-id>/<variable>}}` erzeugt beim Anwenden einer Vorlage einmalig Markdown.

## Seams, Toolsets, Profile und Presets
ABI-v2-Plugins erweitern KI-Abläufe sowie Import und Export sauber:
- **Capability-Seams**: `tools` (umschaltbare Agenten-Toolsets über `toolsets`), `prompt-sections` (bereinigte, als nicht vertrauenswürdige Daten eingezäunte Kontextblöcke), `importer`, `exporter` und `webhook-trigger`.
- **Begrenzte Middleware**: geordnete `waterfall`-Hooks (`agent/pre-step`, fail-closed `tools/pre-execute`, `tools/post-execute` und `agent/turn-stopping` auf höchstens 2 Fortsetzungen begrenzt).
- **4-Schichten-Profile & Agenten-Presets**: Steuere aktive Toolsets und Presets auf Ebene der Voreinstellungen, des Notizbuchs (`.brulion/profile.toml` oder ein ```` ```brulion-plugins ````-Block — reine Daten, gibt niemals Code frei), des Geräts/Projekts oder des Threads (`brulion-cli wasm profile`, `wasm toolset`, `wasm presets`, `wasm seams`).

## Eingebaute Plugins: Training, Gewohnheiten, Lernkarten und Assistent
[[Training]] (`silownia`), [[Gewohnheiten]] (`nawyki`), [[Lernkarten]] (`fiszki`) und der [[KI|KI-Assistent]] (`asystent`) werden als kompilierte WebAssembly-Plugins in Brulion ausgeliefert. Schalte jedes unter **Einstellungen → Erweiterungen** ein oder aus (oder per `brulion-cli wasm toggle <id> --enable|--disable`).

Um ein eingebautes Plugin anzupassen oder zu ersetzen, verpacke dein eigenes kompiliertes `.wasm` mit `overrides: <id>` im Frontmatter nach `Erweiterungen/` (z. B. `brulion-cli wasm pack mein_training.wasm --overrides silownia --permissions write`) und gib es auf deinem Gerät frei. Entfernst oder deaktivierst du die Überschreibungsnotiz, läuft sofort wieder das eingebaute Plugin.

## Mit einem KI-Agenten erstellt
Jeder KI-Coding-Agent (Claude Code, Codex, Antigravity oder ein ACP-Agent) kann Brulions API und eingebettete Plugin-Dokumentation lesen (`brulion-cli extension docs`, `brulion-cli plugin docs`, `brulion-cli wasm inspect --app`), ein Blood- oder Rust-Plugin anlegen (`plugin new`), Tests und Sandbox-Regeln prüfen (`plugin test`, `plugin check`), es im Probelauf testen (`wasm run`) und nach `Erweiterungen/` verpacken (`plugin apply --vault-note`). Brulion liefert zudem den eigenen Agenten-Skill **`brulion-extensions`** mit `brulion-cli` aus. Jedes von einem Agenten erstellte oder geänderte Plugin wartet vor der Ausführung weiterhin auf deine ausdrückliche Freigabe in Brulion.

## Mehr erfahren
- [[Erweiterungs-API]] — jede `brulion.*`-, `brulion.app.*`- und `brulion.ui.*`-Operation, Manifestfelder, Seams, Grenzen und Fehlermeldungen.
- [[Rezepte für Erweiterungen]] — sofort baubare Blood- und Rust-Beispiele für ABI v2.
- [[KI]] — `brulion.ai` und Plugin-Toolsets für KI-Agenten.
- [[Befehlszeile und KI-Agenten]] — die Befehle `brulion-cli plugin …` und `wasm …`.
- Für Entwickler: `docs/EXTENSIONS.md`, `docs/WASM-PLUGINS.md`, `docs/PLUGIN-KERNEL.md` und `docs/SYNTAX.md` §13 im Repository.
