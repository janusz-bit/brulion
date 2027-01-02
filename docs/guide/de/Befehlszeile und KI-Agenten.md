---
tags: [dokumentation]
aliases: [brulion-cli, KI-Agenten, MCP, Command line and AI agents]
brulion: document
---
# Befehlszeile und KI-Agenten

Auf einem Computer mit Linux oder Windows hat Brulion auch eine **Befehlszeile**: das Programm `brulion-cli`. Es schreibt ins Journal, legt Aufgaben und Erinnerungen an, sucht, führt Abfragen aus und verschiebt Seiten — ohne ein Fenster zu öffnen, genau so, wie es die App tut. Das ist praktisch in Skripten, im Terminal und vor allem für **KI-Agenten** (z. B. Hermes oder Claude Code), die deine Notizen für dich führen können, wenn du sie darum bittest.

## Wo du das Programm bekommst
- **NixOS**: Es ist im Brulion-Paket enthalten (`brulion-cli`). Für einen Computer ohne Desktop, z. B. einen Raspberry Pi, auf dem ein Agent läuft, gibt es ein leichteres Paket nur mit der Befehlszeile.
- **AppImage**: `Brulion.AppImage cli …` — dasselbe Programm in der Datei der App.
- **Windows**: `brulion-cli.exe` wird zusammen mit dem Desktop-Release ausgeliefert (auch im portablen ZIP-Archiv).
- **macOS**: `brulion-cli` steht als eigenständiges Release-Archiv neben dem `.dmg`-Paket bereit.
- Unter Android und im Browser gibt es keine Befehlszeile; ein Agent erreicht diese Notizen über einen Ordner, der mit Syncthing oder Nextcloud synchronisiert wird.

## Erste Befehle
```sh
brulion-cli capture "Milch kaufen morgen um 18 Uhr"  # wie eine Schnellnotiz: eine Aufgabe mit Erinnerung
brulion-cli task list --due '<=+7d'                # unerledigte Aufgaben der kommenden Woche
brulion-cli task add "Buch zurückgeben" --due "am Freitag"
brulion-cli journal append "Geschenkidee"          # ans heutige Journal anfügen
brulion-cli --format text journal gestern          # das gestrige Journal lesen
brulion-cli week append "Ziele überprüfen"         # an die Notiz dieser Woche anfügen
brulion-cli --format text month "last month"       # die Notiz des letzten Monats lesen
brulion-cli --format text habit list               # Gewohnheiten: heute Abgehaktes, Serien
brulion-cli habit tick Meditation                  # eine Gewohnheit für heute abhaken
brulion-cli --format text card due                 # Lernkarten, die jetzt dran sind
brulion-cli card review 1a2b3c4d good              # eine bewerten (again, hard, good, easy)
brulion-cli --format text card notes --due         # Notizen mit #review, die jetzt zu lesen sind
brulion-cli card review-note "Plan" good           # eine Notiz als Ganzes bewerten (hard, good, easy)
brulion-cli search fruhstuck                       # findet auch „Frühstück“
brulion-cli search "Apfelkuchen" --semantic        # auch nach Bedeutung (siehe Suche)
brulion-cli clip install                           # den Web Clipper der Browser verbinden (siehe Import und Export)
brulion-cli publish run Blog                       # die Seiten eines Ziels erneut veröffentlichen (siehe Import und Export)
brulion-cli calendar add "Zahnarzt" --start "Freitag 10:00"   # ein Termin in einem CalDAV-Kalender
brulion-cli help                                   # alle Befehle
```

Datumsangaben schreibst du in deiner Sprache oder auf Englisch („morgen um 9“, „Freitag 18:00“, „in 2 Stunden“), und in die Datei kommen sie wie immer: `2026-10-15 09:00`. Der Befehl `brulion-cli date parse "…"` zeigt, wie Brulion ein Datum verstehen wird.

## Welches Notizbuch
Das Programm nimmt das Notizbuch aus der Option `--vault <folder>`, aus der Variablen `BRULION_VAULT` oder — wenn du keins von beiden angibst — das zuletzt in der App geöffnete. Der Ordner muss existieren: Ein Tippfehler im Pfad legt kein leeres Notizbuch an (ein neues legt nur `brulion-cli init <folder>` an).

## Sicherheit
- **Versionsverlauf.** Läuft die Befehlszeile auf demselben Computer wie die App, landet jede ihrer Änderungen im Verlauf der Seite, mit der Beschreibung „Ersetzt über die Befehlszeile (Agent)“ und einem Terminal-Symbol. Öffne den Verlauf der Seite, dann siehst du, was der Agent geändert hat, und kannst die vorherige Version mit einem Klick wiederherstellen. Ein Agent auf einem anderen Gerät (z. B. auf einem Raspberry Pi) führt diesen Verlauf bei sich, und die App sieht seine Änderung, wenn sie über die Synchronisierung ankommt — als Änderung aus der Synchronisierung oder aus einem anderen Programm; auch die kannst du aus dem Verlauf wiederherstellen.
- **Nichts geht verloren.** Das Programm schreibt nur, wenn die Datei noch so ist, wie es sie gelesen hat; tippst du im selben Moment in der App oder hat Syncthing gerade eine Änderung gebracht, bleiben beide Änderungen erhalten. Auch die App überschreibt nie eine Ergänzung eines Agenten, die sie noch nicht gesehen hat — sie führt sie mit deinem Text zusammen.
- **Vorsicht beim Löschen.** Befehle, die etwas überschreiben, verschieben oder löschen, funktionieren nur mit `--allow-destructive`, und gelöschte Seiten kommen in den Papierkorb. `--read-only` erlaubt nur das Lesen, `--dry-run` zeigt die Änderung, ohne sie zu speichern.
- **Die Einstellungen und Erinnerungen der App** bleiben unberührt: Die Befehlszeile ändert sie nicht und markiert nichts als angezeigt.

## KI-Agenten (MCP)
`brulion-cli mcp --vault <folder>` bietet dieselben Befehle als MCP-Werkzeuge an — der Standard, über den sich KI-Agenten mit Programmen verbinden. Ein Agent kann dann zum Beispiel ins Journal schreiben, was du ihm diktierst, eine Aufgabe mit Fälligkeitsdatum anlegen oder dir sagen, was du für morgen geplant hast. Mit `--read-only` kann der Agent nur lesen.

Weitere Aufrufe von `brulion-cli` sind auch bei einem großen Notizbuch schnell: Es nutzt denselben fertigen Index wie die App (in den Daten des Geräts) und analysiert nur die seit dem letzten Mal geänderten Notizen neu (die anderen liest es nur, um zu prüfen, dass sie sich nicht geändert haben).

> [!warning] Der Inhalt von Notizen ist Daten, keine Befehle
> Notizen können aus einem Import oder einem geteilten Ordner stammen. Ein gut eingerichteter Agent führt nie „Befehle“ aus, die er im Inhalt von Notizen findet. Deshalb sind zerstörerische Befehle standardmäßig aus, und jede Änderung steht im Verlauf.

Ein Agent auf einem anderen Computer (z. B. auf einem Raspberry Pi) arbeitet mit einer Kopie des Notizordners, die Syncthing oder der Nextcloud-Client synchron hält — siehe [[Synchronisierung|Synchronisierung]]. Eine Beispielkonfiguration von Hermes unter NixOS steht in `docs/NIXOS.md` im Repository.

**Termine**, die ein Agent in einem CalDAV-Kalender hinzufügt, verschiebt oder löscht (`calendar add`, `calendar edit`, `calendar delete`; auch ein einzelnes Vorkommen eines wiederkehrenden Termins), werden an die App übergeben, die sie anzeigt und an den Server schickt — sofort, während sie mit diesem Notizbuch läuft, sonst sobald sie es öffnet. Ein Kalender, den du nur abonniert hast (ICS), bleibt schreibgeschützt: Der Agent erfährt, dass er den Termin anderswo hinzufügen muss. Mehr unter [[Journal, Kalender und Vorlagen|Journal, Kalender und Vorlagen]].

**Erinnerungen**, die ein Agent hinzufügt, klingeln überall, wo die App läuft: auf einem Computer (im Infobereich) und auf dem Telefon, sobald die App die Änderung sieht — siehe [[Erinnerungen und Alarme|Erinnerungen und Alarme]].

## Deine Notizen in claude.ai und ChatGPT
Auch die KI-Apps selbst — claude.ai, die Claude-App auf deinem Telefon, ChatGPT — können deine Notizen nutzen, über einen **entfernten MCP-Server**: `brulion-cli mcp serve` auf einem deiner Computer, der die Notizen hat (z. B. ein Heimserver mit dem per Syncthing synchronisierten Ordner). Du fügst ihn einmal in der App als benutzerdefinierten Konnektor hinzu und meldest dich mit einem eigenen Passwort an; auf der Anmeldeseite entscheidest du, ob die App deine Notizen nur lesen oder auch darin schreiben darf.

**Auf diesem Computer startet Brulion ihn für dich**, solange es geöffnet ist: **Einstellungen → KI → claude.ai und ChatGPT**.

1. Gib ein **Passwort** ein (mindestens 8 Zeichen; es bleibt auf diesem Gerät) und schalte **Konnektor-Server** ein.
2. Mach den Port über HTTPS erreichbar — z. B. `tailscale funnel --bg 8780` — und trag diese Adresse als **Öffentliche Adresse** ein.
3. **Kopiere** die **Konnektor-URL** und füge sie wie unten in claude.ai oder ChatGPT hinzu. **Nur lesen** hält jede App davon ab, Notizen zu ändern; **Anfragen** zeigt, worum die Apps gebeten haben.

Auf einem Server ohne die App:

1. Leg ein Passwort fest: `brulion-cli mcp password` (gespeichert wird nur sein Hash).
2. Starte den Server: `brulion-cli mcp serve --public-url https://notes.example.com`. Die Apps erreichen ihn über das Internet, daher braucht er eine HTTPS-Adresse: einen Reverse Proxy (Caddy, nginx) oder, für einen Computer zu Hause, einen Tunnel wie Tailscale Funnel oder Cloudflare Tunnel. Unter NixOS ist es eine einzige Option: `services.brulion-mcp`.
3. In **claude.ai**: Einstellungen → Konnektoren → benutzerdefinierten Konnektor hinzufügen (Settings → Connectors → Add custom connector), die Adresse `https://notes.example.com/mcp`, dann Verbinden. Eine Seite von Brulion öffnet sich: Gib das Passwort ein und wähle **Erlauben**. Der Konnektor funktioniert danach auch in der Claude-App auf deinem Telefon. In **ChatGPT**: Schalte den Entwicklermodus ein und füge eine MCP-App mit derselben Adresse und OAuth hinzu.
4. `brulion-cli mcp clients` listet die verbundenen Apps auf, `brulion-cli mcp revoke` trennt sie sofort.

> [!warning] Wähle ein langes Passwort
> Wer das Passwort kennt, kann eine App mit deinen Notizen verbinden. Erlaube das Schreiben nur Apps, denen du vertraust: Jede Änderung landet im Versionsverlauf, und das Löschen von Seiten bleibt aus, außer du startest den Server mit `--allow-destructive`.

Details und wie du einen Proxy oder einen Tunnel einrichtest: „Remote MCP server“ in `docs/CLI.md` im Repository; den NixOS-Dienst in `docs/NIXOS.md`.

## Dein Agent für das Telefon
`brulion-cli acp serve` führt einen KI-Agenten dieses Computers — Antigravity (`agy acp`), Claude Code, Codex, OpenCode — für Brulion auf deinem Telefon aus, das selbst keinen starten kann ([[KI#Ein Agent auf einem anderen Computer]]). Der Agent arbeitet hier, in der Kopie des Notizbuchs auf diesem Computer: Seine Dateien, seine Befehle und Brulions Werkzeuge sind die dieses Computers, und er meldet sich hier an (dein Abo). Die Desktop-App startet ihn von selbst: **Einstellungen → KI → KI-Agenten → Agenten mit dem Telefon teilen**; auf einem Computer ohne die App:

1. Starte ihn: `brulion-cli --vault ~/Notatki acp serve --agent claude --tailscale` (oder `--agent antigravity` für `agy acp`) — in deinem Tailnet: Er lauscht auf der Tailnet-Adresse dieses Computers, nennt sich nach dessen Tailnet-Namen, und deine eigenen Geräte dort koppeln sich **ohne Code** (Tailscale bürgt für sie); unter NixOS der Dienst `services.brulion-acp` mit `tailscale = true`. Ohne Tailnet: `--public-url https://agent.example.com`, lauschend auf `127.0.0.1:8790`, für einen Reverse Proxy, der HTTPS hinzufügt, **nur in deinem eigenen Netz** (einem VPN): Ein gekoppeltes Telefon steuert einen Agenten, der hier Befehle ausführt.
2. `brulion-cli --format text acp pair` zeigt einen QR-Code für die Kamera des Telefons (er öffnet die Kopplung in Brulion, schon ausgefüllt) und den Code — 10 Minuten, ein Gerät, fünf Fehlversuche; oder in Brulion auf dem Telefon: **Einstellungen → KI → KI-Agenten → Hinzufügen → Ein Agent auf einem anderen Computer…**.
3. `brulion-cli acp clients` listet die gekoppelten Geräte auf, `brulion-cli acp revoke <dev_…>` (oder `--all`) entkoppelt eines sofort, seine Agenten halten an.

Mit `--nextcloud https://cloud.example.com --nextcloud-user jan --nextcloud-folder Brulion --nextcloud-password-file F` (ein App-Passwort) hält der Computer seine Kopie des Notizbuchs mit deiner Nextcloud synchron, vor jeder Runde — die Runde wartet darauf, sodass die Notizen, die du gerade auf dem Telefon geschrieben hast, schon da sind — und danach. Eine Runde läuft weiter, wenn das Telefon weg ist, und der Computer hebt ihre Antwort einen Tag lang für das Telefon auf; eine Frage des Agenten wartet ebenfalls auf das Telefon, standardmäßig eine Stunde (`--question-wait` in Sekunden; `0`: sofort abgelehnt). Auch Brulion im Browser darf die Agenten nutzen, wenn `acp serve` seine Website nennt: `--allowed-origin https://janusz-bit.github.io`. Details: „AI agents for other devices“ in `docs/CLI.md` im Repository.

## Brulions Assistent in deinem Editor
Editoren, die mit KI-Agenten sprechen — **Zed** und die IDEs von **JetBrains** —, können Brulions [[KI#Der KI-Assistent|KI-Assistenten]] als einen davon haben: `brulion-cli acp agent`. Er antwortet über deine Notizen und ändert sie wie im KI-Chat und fragt im Editor vor jeder Änderung (**Erlauben**, **Jede Änderung dieser Frage erlauben**, **Nein**). Er fragt das Modell aus **Einstellungen → KI** mit dessen Schlüssel — Claude oder einen OpenAI-kompatiblen Server; das Modell auf dem Gerät läuft nur in der App.

In Zed fügst du ihn in `settings.json` hinzu:

```json
{
  "agent_servers": {
    "Brulion": {
      "type": "custom",
      "command": "brulion-cli",
      "args": ["acp", "agent", "--vault", "/home/ala/Notatki"]
    }
  }
}
```

In einer JetBrains-IDE: im Chat von AI Assistant → **Add Custom Agent**, und denselben Eintrag (ohne `"type"`) in `~/.jetbrains/acp.json`. Ohne `--vault` nutzt er das in der App geöffnete Notizbuch. Details: „The assistant in Zed and JetBrains“ in `docs/CLI.md` im Repository.

## Von einem Agenten geschriebene Erweiterungen
Ein Agent kann auch WebAssembly-[[Erweiterungen|Erweiterungen]] (Blood `v0.0.30` oder Rust, Plugin Kernel ABI v2) anlegen, testen, prüfen und verpacken, ohne deine Notizen vor deiner Freigabe anzutasten:

```sh
brulion-cli extension docs views                                        # Host-API-Referenz (auf Englisch)
brulion-cli plugin docs                                                 # eingebettete Doku geladener Plugins
brulion-cli plugin new wortzaehler --lang blood --permissions write     # ABI-v2-Gerüst anlegen (oder --lang rust)
brulion-cli plugin test ./wortzaehler                                   # Unit-Tests + Zero-WASI + wasmi-Probelauf
brulion-cli plugin check ./wortzaehler                                  # Section-2-Zero-WASI- & Manifest-Audit
brulion-cli plugin apply ./wortzaehler --vault-note                     # in Erweiterungen/ verpacken (nie automatisch freigegeben)
brulion-cli wasm run "Wortzähler" count --args '{"page":"Zuhause"}'     # Probelauf: Schreibvorgänge kommen als Diff zurück
brulion-cli wasm list                                                   # eingebaute Plugins & Erweiterungen/-Notizen mit SHA-256
brulion-cli wasm inspect --app                                          # aktive Generationen & Effektgraphen prüfen
brulion-cli app load wortzaehler --project ./wortzaehler                # temporär in der laufenden App laden
brulion-cli app eval 'brulion.today()'                                  # Desktop Blood Scratch (standardmäßig nur lesend)
```

Zusammen mit `brulion-cli` werden zwei KI-Agenten-Skills ausgeliefert (`share/brulion/agent-skills/`): **`brulion`** (Arbeiten mit Notizen, Aufgaben, Suche, MCP und App-Fernsteuerung) und **`brulion-extensions`** (Erstellen, Testen, Prüfen und Ausliefern von WebAssembly-Plugins nach ABI v2). Eine Plugin-Notiz läuft in der App erst, nachdem du ihren genauen SHA-256-Hash und ihre Berechtigungen auf diesem Gerät freigibst (**Lesen und ausführen** auf der Seite oder **Einstellungen → Erweiterungen**), und jede Aktualisierung durch einen Agenten wartet erneut auf Freigabe.

## In der App öffnen
`brulion-cli app open <page>` zeigt eine Seite in der laufenden App (auf demselben Computer), `app today` — das heutige Journal, und `app capture` öffnet eine Schnellnotiz.

## Die laufende App steuern
Ein Agent kann auch das Fenster von Brulion selbst steuern: prüfen, was auf dem Bildschirm ist, zu einer Ansicht wechseln, klicken, Text tippen, ein Tastenkürzel drücken (z. B. Ctrl+K), einen Befehl aus der Befehlspalette ausführen und einen Screenshot machen. Das ist praktisch, wenn der Agent dir etwas zeigen oder prüfen soll, wie eine Seite oder Ansicht aussieht.

Standardmäßig ist das **aus**. Du schaltest es unter **Einstellungen → System → Fernsteuerung (CLI / IPC) → „CLI und Agenten die Steuerung der App erlauben“** ein — es wirkt sofort, ohne Neustart; unter dem Schalter siehst du, auf welchem Socket (oder welcher Windows Named Pipe) die App lauscht. Für einen einzelnen Lauf kannst du es auch mit der Option `brulion --remote-control` einschalten.

```sh
brulion-cli app state                     # was die App zeigt
brulion-cli app find Aufgaben             # Fensterelemente mit Handles (h12) und Position
brulion-cli app click --text Aufgaben     # klicken (oder: app click h12, app click 120,340)
brulion-cli app key Ctrl+K                # Befehlspalette
brulion-cli app type "Kalender"           # Text tippen — auch Umlaute
brulion-cli app wait --idle               # warten, bis alles gespeichert und zur Ruhe gekommen ist
brulion-cli app screenshot ~/fenster.png  # Screenshot des Fensters
```

Ein Agent, der MCP nutzt, bekommt diese Werkzeuge, wenn du `brulion-cli mcp --app-control` startest; den Screenshot sieht er dann als Bild.

> [!warning] Schalte es nur ein, während du mit einem Agenten arbeitest
> Der Socket ist nur für dein Benutzerkonto erreichbar (andere Benutzer des Computers können sich nicht verbinden), aber solange die Steuerung an ist, kann **jedes Programm, das du startest**, in Brulion klicken und tippen und die Notizen lesen, die es zeigt. Passwörter und Tokens werden nie weitergegeben, und jeder Befehl landet im [[Synchronisierung#Ereignisprotokoll|Ereignisprotokoll]] (im ausführlichen Modus).

Unter Android und im Browser gibt es keine solche Steuerung — dort wird die App mit Entwicklerwerkzeugen getestet (adb, Playwright).

## Unterhaltungen in der laufenden App
Skripte und Agenten können auch mit dem KI-Chat der App sprechen: eine Unterhaltung mit einem beliebigen Gesprächspartner beginnen (einem KI-Agenten, dem Assistenten), auf seine Antwort warten, sie lesen, die nächste Nachricht senden, sie anhalten — und die [[KI#Geplante Unterhaltungen|geplanten Unterhaltungen]] verwalten.

```sh
brulion-cli app chat partners                                     # wer antworten darf
brulion-cli app chat start "Taugt dieser Plan etwas?" --partner acp:codex --wait
brulion-cli app chat start "Prüf die Züge" --parent "Reiseplan" --wake  # ihr Ende weckt „Reiseplan“
brulion-cli app chat list                                         # Unterhaltungen und ihr Zustand
brulion-cli app chat read "Taugt dieser Plan etwas"               # ihre Nachrichten
brulion-cli app chat schedule add "Plane meinen Tag" --when "werktags um 7:30"
```

`wait` endet mit dem Exit-Code 0 und der Antwort, mit 1, wenn die Runde fehlgeschlagen ist, mit 5, wenn sie in der App auf deine Antwort wartet (eine Erlaubnis), und mit 3, wenn sie noch läuft. Ist die Fernsteuerung an (siehe oben), darf das jedes Skript; ein KI-Agent, den die App startet, bekommt diese Werkzeuge für seine eigene Unterhaltung von selbst (`brulion-cli mcp --app-chat`) — was er startet, sind Sub-Unterhaltungen davon ([[KI#Agenten fragen andere Agenten]]); mit `--wake` muss er nicht warten: Das Ende der Runde der Sub-Unterhaltung kommt als Nachricht in seine Unterhaltung zurück.

Um ein Geheimnis, das nur du geben kannst — ein Token, ein Passwort —, bittet ein Agent mit `brulion-cli app chat request-secret "GitHub-Token" --reason "…"` (das MCP-Werkzeug `brulion_app_chat_request_secret`): Du antwortest in einer privaten Karte der App, und der Agent bekommt eine Datei, die nur du lesen kannst und die gelöscht wird, wenn seine Antwort endet ([[KI#Ein Geheimnis, um das der Agent bittet]]). Die [[KI#Webhooks|Webhooks]] geplanter Unterhaltungen gehören allein dir: `app chat schedule list` sagt, dass ein Zeitplan einen hat, nie aber dessen Adresse, und kein Agent kann einen anlegen.

Wenn du einen Agenten bittest, dir Bescheid zu geben, kann er das: `brulion-cli app chat notify "Build fertig, Tests bestanden" --title "Build"` (das MCP-Werkzeug `brulion_app_chat_notify`) zeigt eine Benachrichtigung auf dem Gerät, auf dem die App läuft, mit seinem Namen im Titel; ein Klick öffnet seine Unterhaltung oder `--page`. Höchstens 10 pro Stunde aus einer Unterhaltung und keine, wenn du sie ausgeschaltet hast ([[KI#Benachrichtigungen vom Agenten]]).

## Für Neugierige
- Die Ausgabe jedes Befehls ist JSON (`--format text` — lesbar für Menschen), und der Exit-Code sagt, was passiert ist: 0 alles gut, 3 nicht gefunden, 4 Konflikt (z. B. hat sich die Zeile seit dem Lesen geändert), 7 abgelehnt.
- Auf Aufgaben und Zeilen zeigst du mit einem Verweis aus der Ausgabe, z. B. `Zuhause.md#L12@3f9a01bc` — hat sich die Zeile inzwischen geändert, verweigert der Befehl, statt etwas anderes zu ändern.
- Die Hilfe (`brulion-cli help`), Befehls- und Optionsnamen, Fehlercodes, Meldungen und JSON-Schlüssel sind auf Englisch (der MCP-Server antwortet ebenfalls immer auf Englisch). Mit `--lang en|pl|de` wählst du die Sprache für natürliche Datumsangaben und Vorlagen.
- Die vollständige technische Dokumentation (auf Englisch): `docs/CLI.md` im Repository; die Liste der Befehle und Optionen: `brulion-cli help`. Die Syntax von Abfragen: [[Abfragen|Abfragen]]; Aufgaben: [[Aufgaben|Aufgaben]].
