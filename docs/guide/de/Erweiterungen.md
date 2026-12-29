---
tags: [dokumentation]
aliases: [Erweiterung, Luau, Luau-Konsole, Skripte, Extensions]
brulion: document
---
# Erweiterungen

Brulion kann Code ausführen, der in deinem Notizbuch steht — so wie Emacs deine Init-Datei ausführt und TiddlyWiki seinen eigenen Code in Tiddlern aufbewahrt. Eine **Erweiterung** ist eine Seite mit dem Tag `extension` (oder `rozszerzenie`): Der Code in ihren `luau`-Blöcken fügt der Palette Befehle hinzu, eigene Ansichten — für sich, innerhalb einer Seite oder im Seitenbereich —, Makros, die einen Wert im Text jeder Notiz anzeigen, Variablen für Vorlagen und Reaktionen auf Speichern und Änderungen. Die Codeblöcke werden in den Farben von Luau angezeigt. Die Sprache ist Luau, ein kleines, schnelles Lua mit Typen; der Code liest und schreibt nur das geöffnete Notizbuch, mit Zeit- und Speichergrenzen, und erreicht nie Dateien, das Netzwerk oder andere Apps.

Brulions eigene Module [[Gewohnheiten]], [[Training]], [[Lernkarten]] und der [[KI|KI-Assistent]] werden als integrierte WebAssembly-Plugins mit derselben `brulion`-API ausgeliefert: **Einstellungen → Erweiterungen** (den Assistenten: **Einstellungen → KI**) schaltet jedes davon ein oder aus, und du kannst ihren Code mit einer Erweiterungsseite im Notizbuch überschreiben (siehe unten).

Diese Seite zeigt dir den Einstieg. [[Erweiterungs-API]] listet alles auf, was der Code aufrufen kann, und [[Rezepte für Erweiterungen]] hat fertige Stücke zum Kopieren.

## Deine erste Erweiterung
**Einstellungen → Erweiterungen → Neue Erweiterung** (oder **Neue Erweiterung** in der Palette, Ctrl+K) schreibt eine Seite mit einem Beispiel in den Ordner `Extensions` und öffnet sie:

````markdown
---
tags: [extension]
description: Meine erste Erweiterung.
---
```luau
brulion.command("hallo", function(ctx)
    return "Hallo! Heute ist " .. brulion.today()
end, { label = "Hallo" })
```
````

Öffne die Palette und führe **Hallo** aus: Der Text, den die Funktion zurückgibt, erscheint unten als Meldung. Ändere den Code, und die Seite speichert sich selbst — Brulion lädt ihn **sofort** neu. Alles rund um die Codeblöcke (Überschriften, Notizen, Beispiele in anderen Sprachen) ist Dokumentation für dich.

## So funktioniert es
Der Code der Seite läuft einmal, wenn sie geladen wird, von oben nach unten, und sagt, was die Erweiterung hat: `brulion.command` einen Befehl, `brulion.view` eine Ansicht, `brulion.on` eine Reaktion. Danach ruft Brulion diese Funktionen auf — einen Befehl, wenn du ihn wählst, eine Ansicht, wenn sie angezeigt wird. Alles, was der Code mit dem Notizbuch tun kann, steckt in einer Tabelle, `brulion`: `brulion.today()`, `brulion.pages()`, `brulion.read("Home")`, `brulion.query("type:tasks status:open")` und der Rest der [[Erweiterungs-API]].

Variablen leben nur, bis die Seite erneut gespeichert oder Brulion geschlossen wird. Was bleiben soll, gehört in deine Notizen.

## Ein Befehl zur angezeigten Seite
Ein Befehl bekommt `ctx`: `ctx.page` ist der Name der angezeigten Seite (ein leerer Text, wenn keine angezeigt wird). Was die Funktion zurückgibt, wird als Meldung angezeigt.

```luau
brulion.command("count-words", function(ctx)
    if ctx.page == "" then
        return "Öffne zuerst eine Seite."
    end
    local words = 0
    for _ in (brulion.read(ctx.page) or ""):gmatch("%S+") do
        words += 1
    end
    return `{ctx.page}: {words} Wörter`
end, { label = "Wörter dieser Seite zählen" })
```

Mit `block = true` nach dem Label arbeitet der Befehl mit dem Block unter dem Cursor: `ctx.block` enthält seinen Text, seinen Aufgabenstatus und die `ref`, mit der der Code ihn ändern kann, und die Palette bietet den Befehl nur an, solange du in einer Notiz bist.

## Fragen und ändern
`brulion.ask("…")` fragt dich nach einer Textzeile, `brulion.choose("…", { "A", "B" })` zeigt eine Liste zur Auswahl, `brulion.form` fragt mehrere Dinge auf einmal ab — Zahlen mit − und +, Textzeilen. Um Notizen zu ändern, braucht die Seite die Berechtigung `write`:

````markdown
---
tags: [extension]
permissions: [write]
---
```luau
brulion.command("note", function(ctx)
    local text = brulion.ask("Was notieren?")
    if text == "" then
        return nil
    end
    brulion.appendToJournal(brulion.today(), "- " .. os.date("%H:%M") .. " " .. text)
    return "Im heutigen Journal notiert"
end, { label = "Notiz mit Uhrzeit" })
```
````

`brulion.appendToJournal` hängt etwas an die Notiz eines Tages an und `brulion.appendToPage` an eine beliebige Seite, `brulion.write` legt eine Seite an oder ersetzt sie, `brulion.replaceBlock` ändert eine Zeile, `brulion.insertBlock`, `brulion.removeBlock`, `brulion.setTask` und `brulion.setProperty` fügen einen Block hinzu, entfernen einen, haken ihn ab oder geben ihm eine Eigenschaft — und alle verweigern den Dienst, wenn sich die Zeile geändert hat, seit der Code sie gelesen hat, sodass eine Synchronisierung, die mittendrin ankommt, nie überschrieben wird.

## Wenn etwas schiefgeht
Ein Fehler nennt die **Zeile der Seite**: In der Ecke der Seite steht „Fehler in Zeile 14: …“ mit einer Schaltfläche zu dieser Zeile, ebenso unter **Einstellungen → Erweiterungen** und in der **Luau-Konsole**. Solange du noch tippst, läuft die Version vor dem Fehler weiter — halb geschriebener Code nimmt dir nie eine funktionierende Erweiterung weg. `print(…)` schreibt in die Luau-Konsole: der schnellste Weg zu sehen, was dein Code gerade in der Hand hat. Auf einem Computer und unter Android liest Brulion außerdem bei jedem Speichern die **Typen** des Codes: Eine Funktion, die es nicht gibt (`brulion.raed`), ein Name, den du nie definiert hast, ein Aufruf mit zu vielen Argumenten erscheinen als Warnung mit ihrer Zeile in der Ecke der Seite („läuft · 1 Typwarnung, Zeile 14: …“) — bevor diese Zeile überhaupt läuft. Eine Warnung hält den Code nie an. `--!strict` als erste Zeile des Codes prüft auch deine eigenen Typannotationen. Die Meldungen, denen du begegnen kannst, erklärt [[Erweiterungs-API#Fehler]].

## Code von anderen Geräten
Seiten kommen von überall her: aus einer Synchronisierung, einem Import, einem geteilten Ordner. Deshalb läuft der Code einer Seite auf einem Gerät erst, nachdem du ihn dort **freigegeben** hast: In der Ecke der Seite steht „neu oder anderswo geändert — lies sie, dann führe sie aus“ mit **Lesen und ausführen**, und ebenso unter **Einstellungen → Erweiterungen**. Diese Schaltfläche zeigt zuerst den Code: was sich geändert hat, seit du ihn auf diesem Gerät freigegeben hast — die hinzugefügten Zeilen grün, die entfernten rot —, oder alles, wenn er hier neu ist, was er tun darf und worum er bittet, was er vorher nicht hatte. **Diese Version ausführen** gibt genau das frei, was du gelesen hast: Ändert eine Synchronisierung den Code, während du ihn liest, wird nichts freigegeben, und das Fenster sagt es dir und zeigt die neue Version, wenn du sie sehen willst. Die Freigabe umfasst die gesamte Seite (einschließlich des Textes rund um den Code), sodass eine Bearbeitung direkt im Notizeditor — ebenso wie Änderungen aus Synchronisierung, Import oder einem anderen Programm — vor dem Ausführen der neuen Version eine erneute Freigabe verlangt; das Speichern im Quellcode-Editor für Erweiterungen vermerkt die Freigabe auf diesem Gerät.

Was eine Erweiterung über das Lesen hinaus tun darf, steht auf ihrer Seite:

```markdown
---
tags: [extension]
permissions: [write]
---
```

`write` (`zapis`) erlaubt ihr, Notizen zu ändern, `ai`, ein KI-Modell zu fragen (siehe [[KI]]), `app` (`aplikacja`), Brulion selbst zu ändern — seine Einstellungen, Farben, Symbolleiste und Menüs (siehe [[Erweiterungs-API]], „Die App“). Eine Seite freizugeben, gibt ihre Berechtigungen frei; bittet sie später um mehr, braucht sie eine neue Freigabe.

## Die Luau-Konsole
Die **Luau-Konsole** in der Palette führt eine Zeile Luau nach der anderen aus, mit der API des Notizbuchs: `brulion.today()`, `#brulion.pages({})` (wie viele Seiten), `brulion.blocks({ tag = "project" })`. Ein Wert erscheint darunter; Variablen bleiben für die nächste Zeile erhalten; ↑ und ↓ holen zurück, was du getippt hast. Was Erweiterungen mit `print()` ausgeben, erscheint dort auch, mit ihren Fehlern. **Luau-Block ausführen** (die Palette, der Cursor in einem `luau`-Block einer beliebigen Seite) führt diesen Block aus und zeigt das Ergebnis als Meldung.

Das funktioniert auch in dieser Dokumentation: Setz den Cursor in den Code von „Wörter dieser Seite zählen“ oben und wähle **Luau-Block ausführen** — der Befehl ist dann in der Palette, bis die Erweiterungen neu geladen werden. Die Beispiele der [[Erweiterungs-API]] und der [[Rezepte für Erweiterungen]] kannst du genauso ausprobieren.

## Ansichten und Reaktionen
Eine Ansicht ist eine Funktion, die zurückgibt, was angezeigt werden soll, gebaut aus Brulions eigenen Bausteinen (`brulion.ui.heading`, `text`, `link`, `button`, `check`, `stepper`, `menu`, `card`, `month`, `table`, `chart`); mit einem `label` steht sie in der Palette:

```luau
brulion.view("projects", function(params)
    local links = {}
    for _, name in brulion.pages({ tag = "project" }) do
        table.insert(links, brulion.ui.link(name))
    end
    return brulion.ui.column({ brulion.ui.heading("Projekte"), brulion.ui.column(links) })
end, nil, { label = "Projekte" })
```

Eine Reaktion läuft, wenn etwas geschieht: `brulion.on("save", function(e) … end)`, nachdem dieses Gerät eine Seite gespeichert hat (`e.page`), `brulion.on("change", function(e) … end)`, nachdem sich Notizen irgendwo geändert haben — auch durch eine andere Erweiterung (`e.pages`) —, `"task"`, wenn eine Aufgabe abgehakt wird, `"journal"`, wenn die Notiz eines Tages angelegt wird, `"open"`, `"day"` und `"timer"` (alle unter [[Erweiterungs-API#Reaktionen]]). Eine Reaktion, die immer wieder scheitert, wird ausgeschaltet, bis die Erweiterung neu geladen wird.

## Einstellungen, Tastenkürzel und Timer
Eine Erweiterung kann eigene **Einstellungen** haben (`brulion.settings`): **Einstellungen → Erweiterungen** zeigt für sie **Einstellungen** an, gespeichert auf diesem Gerät. Jeder ihrer Befehle steht unter **Einstellungen → Tastenkürzel**, wo du ihm eine Taste geben kannst. Und `brulion.timer` startet einen eigenen Timer, der in jeder Ansicht unter der oberen Leiste herunterzählt und am Ende sagt, was die Erweiterung möchte. Die Einzelheiten stehen in der [[Erweiterungs-API]].

## In einem anderen Notizbuch
Eine Erweiterung ist eine Seite ihres Notizbuchs. Um sie in einem anderen zu verwenden, hat **Einstellungen → Erweiterungen** in ihrer Zeile eine Schaltfläche zum Kopieren: Wähle das Notizbuch, und die Seite kommt dorthin — mit den Seiten gemeinsamen Codes, die sie verwendet (`brulion.require`) —, dort auf diesem Gerät freigegeben. Eine Seite dort mit anderem Text wird erst ersetzt, wenn du zustimmst.

## In deinen Notizen: Makros, Ansichten und Bereiche
- Ein **Makro** zeigt, was eine Erweiterung berechnet, direkt im Text einer beliebigen Notiz, immer aktuell: `{{ext:silownia/rekord Squat}}` zeigt deine beste Kniebeuge, `{{ext:nawyki/seria Lesen}}` die Serie einer Gewohnheit. Tippe `{{`, um eines auszuwählen. Ein Makro einer Erweiterung, die auf diesem Gerät noch nicht gelaufen ist, zeigt ein Schloss; ein Klick fragt, ob sie laufen soll.
- Eine **Ansicht in einer Seite**: Ein `view`-Codeblock, dessen erste Zeile eine Ansicht nennt — `nawyki/month`, `silownia/today` —, zeichnet sie in die Seite und funktioniert dort so wie für sich allein. **Ansicht: …** im Slash-Menü schreibt einen solchen Block.
- Ein **Bereich**: Eine Ansicht kann ein Abschnitt des Seitenbereichs neben Seiten oder Tagen des Journals sein — die [[Gewohnheiten]] zeigen dort die Häkchen des Tages.
- Eine **Vorlagenvariable** füllt eine Vorlage, wenn sie verwendet wird: `{{silownia/plan Beine}}` schreibt das Training eines Plans hinein.
[[Erweiterungs-API]] zeigt, wie du sie schreibst.

## Von KI geschrieben
Bitte den [[KI|KI-Assistenten]] um eine — in einer neuen Unterhaltung des KI-Chats (✨ → **Neue Unterhaltung**): „ein Befehl, der die Wörter der heutigen Notiz zählt“. Er liest, wie Erweiterungen geschrieben werden, probiert seinen Code an deinen Notizen aus, ohne etwas zu ändern, und schreibt mit deinem Ja die Seite nach **Extensions/**. Ein Agent wie Claude Code tut dasselbe über [[Befehlszeile und KI-Agenten|die Befehlszeile]]: Er liest die API (`brulion-cli extension docs`), probiert seinen Code aus (`extension eval`, `extension run` — was der Code schreiben würde, kommt als Diff zurück) und schreibt die Seite (`extension write`). So oder so wartet der Code auf dich wie Code von einem anderen Gerät: Lies die Seite und drück **Lesen und ausführen**, wenn du mit dem einverstanden bist, was er tut. Jede spätere Änderung durch die KI wartet erneut.

## Der Code von Training, Gewohnheiten, Lernkarten und Assistent
Das [[Training]], die [[Gewohnheiten]], die [[Lernkarten]] und der [[KI|KI-Assistent]] sind ebenfalls Erweiterungen. **Einstellungen → Erweiterungen → Der Code des Trainings** (oder **Der Code der Gewohnheiten**, **Der Code der Lernkarten** oder unter KI **Der Code des Assistenten**) **→ Code bearbeiten** schreibt den Quelltext in eine Seite deines Notizbuchs (`Extensions/Gym`, `Extensions/Habits`, `Extensions/Flashcards`, `Extensions/AI assistant`), einen Abschnitt pro Überschrift, und ab dann läuft er **von dieser Seite**: Ändere ihn, speichere, und die Änderung wirkt. **Wiederherstellen** legt die Seite in den Papierkorb, und der eingebaute Code läuft wieder.

## WebAssembly-Plugins (WASM)
Neben schnellen Luau-Skripten in Notizen führt Brulion binäre **WebAssembly-Plugins (WASM)** in einer reinen Rust-Sandbox (`wasmi`) aus — auf dem Desktop, unter Android, in `brulion-cli` und in der Browser-WASM-Ausgabe, mit derselben `brulion`-API und demselben `brulion.ui`-Ansichtsbaum. Alle vier eingebauten Module (**Training**, **Gewohnheiten**, **Lernkarten**, **KI-Assistent**) werden als kompilierte WASM-Plugins ausgeliefert.

Ein eigenes WASM-Plugin liegt im Notizbuch **als Markdown-Notiz im Spezialordner** `Erweiterungen/` (oder `Plugins/` / `Wtyczki/`), mit Metadaten (`tags: [plugin, wasm]`, `permissions: [write]`, `sha256`), optionaler Beschreibung und entweder einem eingebetteten Base64-Block ```` ```wasm+gzip ```` / ```` ```wasm ```` oder einem Verweis `wasm: datei.wasm` im selben Ordner.

Erstellen und Verpacken eines WASM-Plugins (in Rust mit `plugins/brulion-plugin-sdk`, oder in TinyGo, Zig, C oder AssemblyScript):

```bash
# 1. Für wasm32-unknown-unknown bauen
cargo build --release --target wasm32-unknown-unknown

# 2. Die .wasm-Datei in eine Markdown-Notiz unter Erweiterungen/ verpacken
brulion-cli --vault ~/Notizen wasm pack target/wasm32-unknown-unknown/release/mein_plugin.wasm \
  --title "Mein Plugin" --permissions write

# 3. In der Dry-Run-Sandbox prüfen und ausführen
brulion-cli --vault ~/Notizen wasm check "Erweiterungen/Mein Plugin.md"
brulion-cli --vault ~/Notizen wasm run "Erweiterungen/Mein Plugin.md" hello
```

Die vollständige ABI-v1-Referenz und Beispiele für mehrere Sprachen stehen in `docs/WASM-PLUGINS.md`.

## Mehr erfahren
- [[Erweiterungs-API]] — jede Funktion von `brulion`, wie ein Block aussieht, die Grenzen und die Fehlermeldungen.
- [[Rezepte für Erweiterungen]] — Befehle, Ansichten und Reaktionen zum Kopieren.
- [[KI]] — `brulion.ai`: ein Modell aus deinem eigenen Code fragen.
- Für alle, die Brulion bauen: `docs/EXTENSIONS.md`, `docs/WASM-PLUGINS.md` und `docs/SYNTAX.md` §13 im Quellcode.
