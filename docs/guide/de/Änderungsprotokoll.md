---
tags: [dokumentation]
aliases: [Änderungen, Versionsgeschichte, Versionshinweise, Changelog]
brulion: document
---
# Änderungsprotokoll

Hier findest du, was sich in jeder Version von Brulion geändert hat, die neueste zuerst. Die vollständigen Versionshinweise mit Downloads stehen auf GitHub: https://github.com/janusz-bit/brulion/releases

## 0.54.0 — 24. Dezember 2026

**Text und Daten gehen nicht verloren**
- **Zeitplan der Lernkarten, Favoriten und gespeicherte Abfragen** — sie kamen erst beim ordnungsgemäßen Schließen des Notizbuchs auf die Festplatte und konnten bei einem Neustart verloren gehen. Jetzt wird jede Änderung sofort gespeichert, auch unter Android.
- **Beschädigte Dateien** — eine abgeschnittene oder nicht lesbare Datei mit Gewohnheiten, Makros oder Freigaben von Erweiterungen galt als leer, und die nächste Änderung überschrieb sie. Jetzt sagt Brulion es dir und lässt die Datei, wie sie ist.
- **Änderungen durch eine Synchronisierung oder ein anderes Programm** — ein offener Block, eine Tabellenzelle, eine Eigenschaft, ein Titel oder die Ansicht „Quelltext“ konnte den alten Text über eine solche Änderung schreiben. Jetzt schreibt ein Feld, in das du nichts getippt hast, auch nichts, und wenn du getippt hast, verschwindet keiner der beiden Texte ohne Hinweis.
- **Quelltextmodus** — ließ sich eine Notiz nicht speichern, sagte Brulion nichts davon, und der Text war weg, sobald du die Notiz verlassen hast. Jetzt sagt es dir das, behält den Text im Editor, versucht es von selbst erneut und fragt, bevor du die Notiz verlässt oder die App beendest. Unter macOS schließen das Beenden über das Dock und das Abmelden die App weiterhin ohne Frage.
- **Eine Notiz im eigenen Fenster** — nachdem du ein anderes Notizbuch geöffnet hattest, konnte ein solches Fenster dort in die Notiz mit demselben Namen schreiben. Jetzt speichert es deinen Text und schließt sich mit seinem Notizbuch. Lässt sich der Text nicht speichern, bleibt das Fenster offen, nennt sein Notizbuch und speichert den Text, sobald du dieses Notizbuch wieder öffnest; verloren geht nur nicht gespeicherter Text einer verschlüsselten Notiz, und Brulion sagt es dir.
- **Vim-Tasten und eingefügte Listen** — nach `o`, `O` oder `i` getippter Text konnte verschwinden, und `dd` leerte den Block nur. Beides funktioniert jetzt, und eine als reiner Text eingefügte Liste behält ihre Form.
- **Die ersten Buchstaben** — was du direkt nach dem Öffnen der Befehlspalette tippst, wird nicht mehr gelöscht, und Enter führt dort die gewählte Zeile aus, nicht die unter dem ruhenden Mauszeiger. Ctrl+J setzt den Cursor in das heutige Journal, sodass du gleich tippen kannst.
- **Eine Frage, bevor Arbeit verworfen wird** — das Zeichenbrett, ein neuer Kalendertermin, die Meldung einer KI-Antwort und der Schreibassistent fragen, bevor sie sich mit ungespeicherter Arbeit schließen. Kommentare und PDF-Notizen behalten ihre Entwürfe, solange Brulion läuft.
- **Unterblöcke** — in einer Notiz, die Tabs und Leerzeichen mischt, konnte das Ausrücken oder Verschieben eines Blocks ändern, welcher Block unter welchem steht. Jetzt steht in der Datei die Gliederung, die du siehst; dafür kann Brulion die Einrückung der betroffenen Blöcke neu schreiben.
- **Konflikte** — **Beide behalten** setzte die Eigenschaften der anderen Version mitten in den Text; jetzt hat die Notiz nur einen Satz Eigenschaften und beide Texte. Eine neue Konfliktkopie meldet Brulion sofort.
- **Alle ersetzen** — Brulion fragt zuerst und überspringt Seiten, die sich seit der Vorschau geändert haben; das Ersetzen lässt sich rückgängig machen.

**Verschlüsselte Notizen und App-Sperre**
- **Eine PIN sperrt dich nicht mehr aus** — nach einem Neustart zeigte eine App mit PIN einen Fehler statt des Sperrbildschirms. Im Browser öffnete ein Neuladen der Seite das Notizbuch ohne die PIN; beides ist behoben.
- **Eine Sperre für alle Fenster** — das eigene Fenster einer Notiz und die Schnellnotiz folgten der Sperre nicht. Jetzt gilt sie in jedem Fenster, und einmal Entsperren öffnet alle. Was du gerade tippst, wird nach dem Entsperren gespeichert; mit der Sperre verloren geht nur Text in einer verschlüsselten Notiz, der noch nicht gespeichert war. Solange Brulion gesperrt ist, bekommt ein Skript, das die App steuert, keine Namen und Texte deiner Notizen.
- **Beschädigte Sperrdatei** — ist die Datei der App-Sperre beschädigt, öffnet sich Brulion wie bisher ohne PIN, sagt es dir jetzt aber, damit du eine neue PIN festlegen kannst.
- **Android-Widgets** — sie zeigen keine Aufgaben und Titel mehr, solange Brulion gesperrt ist.
- **Verschlüsselte Notizen sperren sich rechtzeitig** — eine offene verschlüsselte Notiz konnte nach Ablauf ihrer Zeit auf dem Bildschirm bleiben. Jetzt wird sie nach 5 Minuten ohne Nutzung oder nach der Zeit, die du wählst, gespeichert und ausgeblendet, auch wenn der Computer inzwischen im Ruhezustand war. Eine früher eingestellte Zeit bleibt; auch 1 Minute lässt sich jetzt wählen.

**Zeichnungen, PDFs und Anhänge**
- **Beschädigte Zeichnungen** — eine Zeichnungsdatei, die sich nicht lesen ließ, öffnete sich als leere Seite, und das Speichern ersetzte sie. Jetzt nennt Brulion die Datei und den Grund, lässt sie unverändert und speichert, was du zeichnest, als neue Zeichnung.
- **Anderswo geänderte Zeichnungen** — das Speichern ersetzte eine Zeichnung, die sich auf einem anderen Gerät oder in einer anderen App geändert hatte, während du sie geöffnet hattest. Jetzt sagt Brulion das und lässt die Datei, wie sie ist: Speichere deine Zeichnung unter einem anderen Namen, dann hast du beide.
- **Excalidraw-Notizen** — das Format **Excalidraw-Notiz** stand zur Wahl, aber das Speichern darin schlug immer fehl, ebenso das Speichern einer Zeichnung, die aus einer Excalidraw-Datei geöffnet war. Jetzt wird beides gespeichert, und eine Zeichnung aus einer Excalidraw-Datei kommt mit allem, was du nicht geändert hast, in diese Datei zurück. Ein Link auf eine solche Zeichnung, wie Obsidian ihn schreibt, öffnet die Zeichnung und kein leeres Zeichenbrett mehr.
- **Import aus Excalidraw** — ein zweiter Import derselben Datei ersetzt die Zeichnung nicht mehr, die du seitdem bearbeitet hast.
- **Aufräumen und Bases** — **Aufräumen** bietet `.base`-Dateien nicht mehr als ungenutzte Anhänge an.
- **Aufräumen und andere Dateien** — auch Canvas-Dateien, das Hintergrundbild einer Canvas-Gruppe, Zeichnungen, verschlüsselte Notizen, Favoriten, Dateien von Plugins, deine eigenen Erweiterungen und die Seite deines Designs bietet es nicht mehr an.
- **PDF-Seiten** — Seiten im Hochformat sind nicht mehr gestaucht, und PDFs, Zeichnungen und andere Anhänge öffnen sich in ihren eigenen Ansichten.

**Erweiterungen**
- **Menüeinträge, die funktionieren** — **Gewohnheit abhaken** und **Satz eintragen** schreiben jetzt wirklich in deine Notizen. Einträge, die nichts taten (etwa zum Erstellen einer Lernkarte und „Cloze“), sind weg.
- **Einstellungen und Befehle** — die Einstellungen der eingebauten Erweiterungen wirken, Befehle, die es nicht gibt, werden nicht mehr angeboten, und die Befehlspalette enthält auch die Befehle deiner eigenen Erweiterungen, wenn der **Eingeschränkte Modus** aus ist. **Diese Version ausführen** schaltet die Erweiterung ein, und in den Apps für Computer und Android antwortet `brulion.ai` über den Anbieter aus **Einstellungen → KI**.
- **Seite „Erweiterungs-API“** — diese Anleitung sagt jetzt, welche Teile der API die App noch nicht hat.

**Training, Gewohnheiten und Lernkarten**
- **Eine Einheit und eine Pausenzeit** — die Ansicht „Training“ ignorierte die Einheit und die Pausenzeit aus ihren Einstellungen; jetzt stellen beide Stellen dasselbe ein. Das Abhaken eines Satzes rechnet sein Gewicht nicht mehr um.
- **Gewichte ohne Einheit** — eine Zeile wie `60 5×5` wird in der Einheit des Trainings gelesen, ein Training übernimmt die Pausenzeit seines Plans (`rest::`), und ein Steigerungsschritt in kg oder lb wird richtig umgerechnet.
- **Zwei Trainings an einem Tag** — ein eingetragener Satz kam immer in das erste, auch wenn das ein Lauf in einer einzigen Zeile war. Jetzt kommt er in das Training, das seine Übung enthält oder plant.
- **Zeiten und Nachkommastellen in Plänen** — aus einem geplanten Plank (`3×60 s`) wurden Wiederholungen und aus 61,25 kg wurden 61,3 kg. Jetzt behält ein Plan seine Zeiten, Distanzen und Gewichte, und **Satz eintragen** fragt beim Plank nach der Zeit.
- **Gewohnheiten im Journal** — eine Gewohnheit, die du in der App abhakst, steht jetzt auch als Zeile in der Journalnotiz des Tages, und ein Häkchen, das du in der Notiz änderst, erscheint in der Ansicht **Gewohnheiten**. Hat ein Tag noch keine Notiz, legt Brulion sie aus der Journalvorlage an. Häkchen in deinen Notizen, die 0.53.0 nicht zählte, zählen jetzt, deshalb kann sich die Erfüllung ändern; in älteren Versionen abgehakte Tage bleiben erledigt. Ein Tag, dessen Notiz verschlüsselt ist, bekommt keine Zeile.
- **Zeitpläne von Gewohnheiten** — Zeitpläne wie `alle 2 Tage` oder `jeden Monat am 15.` zählten als täglich. Jetzt werden sie so gelesen, wie sie dastehen, und einer, den Brulion nicht versteht, ist als Problem markiert. Die Erfüllung zählt ab dem Beginn der Gewohnheit, und zusätzliche Häkchen verlängern keine Serie, deshalb können sich deine Zahlen ändern.
- **Lernkarten** — die Schalter **Antwort eingeben** und **Ordner als Stapel** lassen sich anklicken, und jede Zeile `Q :: A` eines Blocks wird als eigene Karte angezeigt.

**Aufgaben, Suche und Schreiben**
- **Abhängigkeiten von Aufgaben** — die Aufgabenansicht zeigt, worauf eine Aufgabe wartet, und markiert eine fehlende Aufgabe oder eine zyklische Abhängigkeit; ein Klick auf `⛔` zeigt die andere Aufgabe in der Liste. Die Details einer Aufgabe bleiben im Fenster, auch im geteilten, statt sich unter der ganzen Liste zu öffnen.
- **Graph** — der Schalter **Tags** fügt Tags hinzu und keine fehlenden Seiten mehr.
- **Suche, Tags und Kalender** — ein fehlerhafter regulärer Ausdruck wird gemeldet, statt keine Ergebnisse zu zeigen, die Seite eines Tags kann mehr als die ersten Blöcke zeigen, und ein Monatswechsel nimmt auch den ausgewählten Tag mit.
- **Rechtschreibprüfung** — eine Notiz mit vielen unbekannten Wörtern lässt die App nicht mehr einfrieren, und eine Korrektur ändert das angeklickte Wort und nicht ein anderes Vorkommen.
- **Schreibassistent** — die Stil-Schaltflächen lassen sich anklicken, und Stil, Sprache und deine Anweisung kommen alle beim Modell an.
- **Agenten** — `@` in einer Nachricht im Thread eines Projekts bietet dessen Dateien und Ordner an.
- **Antworten der Agenten** — auf einem ausgelasteten Computer konnte eine Antwort oder deine Frage im Thread fehlen, mittendrin abbrechen oder doppelt dastehen. Jetzt steht jede einmal da. Auch was ein Agent geschrieben hat, bevor du ihn anhältst, bleibt erhalten, ebenso eine Nachricht, die noch wartet, wenn du den Agenten anhältst, einen anderen wählst oder Brulion beendest. Nach der ersten Nachricht eines Threads bleibt der Cursor im Feld, sodass du gleich die nächste schreiben kannst.

**Android und kleine Bildschirme**
- **Tippen und Berühren** — die Leiste über der Tastatur folgt dem Feld, das du bearbeitest, Enter beginnt auf dem Telefon in Chats eine neue Zeile, kleine Schaltflächen sind leichter zu treffen, und **Alle Seiten** hat eine Schaltfläche **Auswählen**.
- **Verlassen mit der Home-Taste** — Text in einem Feld einer Notiz, das noch offen war, ging verloren, wenn Android die App später beendete. Jetzt wird er beim Verlassen gespeichert, und das Feld bleibt offen, sodass du weiterschreiben kannst.
- **Erinnerungen** — die Einstellungen zeigen, ob die Akkuoptimierung von Android sie verzögern kann, mit einer Schaltfläche, um das zu ändern.
- **Schrift- und Anzeigegröße** — wurden sie in Android bei geöffnetem Brulion geändert, lag die Seite unter der Statusleiste, der gerade getippte Text ging verloren, und „Zurück“ schloss die App statt eines offenen Fensters. Das passiert nicht mehr. Der erste Tipp oder Klick auf eine Tabellenzelle öffnet sie jetzt, auch am Computer.
- **Schriftgröße und Zoom** — manchmal ignorierte Brulion nach dem Start die in Android eingestellte Schriftgröße, und der in Brulion eingestellte **UI- & Editor-Zoom** war weg, sobald die Tastatur erschien. Jetzt werden beide miteinander multipliziert; wenn du beide nutzt, kann der Text deshalb größer sein als bisher. **Aussehen zurücksetzen** beendet auch den Zoom sofort.
- **Ein seltenes Einfrieren** — Brulion konnte aufhören zu reagieren, während Android sein Fenster neu erstellte. Diese Ursache ist beseitigt.

**Fenster, Menüs und Einfügen**
- **Menüs per Rechtsklick** — Tabs, Links, Suchergebnisse, Kalendertermine und Agenten-Threads haben jetzt ein eigenes Menü, auch per langem Drücken oder mit der Menütaste.
- **Formatierter Text** — von einer Webseite oder aus einem Dokument kopierter Text wird als Markdown eingefügt; Ctrl+Shift+V fügt ihn als reinen Text ein.
- **Tastatur und kleine Fenster** — nach dem Schließen eines Menüs oder Dialogs kehrt der Tastaturfokus dorthin zurück, wo er war, und Menüs bleiben im Fenster. Der Fokusmodus (F8) drückt den Text nicht mehr in einen schmalen Streifen, und die Einstellung **Quelltextmodus** wirkt.
- **Start und Tastenkürzel** — das Fenster öffnet sich ohne Aufblitzen in deinem Design, das Tray-Menü ist von Anfang an in deiner Sprache, und unter Windows laden Browser-Tastenkürzel wie F5 Brulion nicht mehr neu.
- **macOS 13.3 oder neuer** — die Oberfläche braucht eine neuere Web-Engine, als ältere macOS-Versionen haben, deshalb ist das angegebene Minimum von macOS 11 gestiegen.
- **Striche und Anführungszeichen auf dem Mac** — macOS machte beim Tippen aus `--` einen langen Strich und aus geraden Anführungszeichen typografische; das machte ein CSS-Snippet, eine Abfrage oder den Befehl eines Agenten unbrauchbar. Jetzt bleiben sie so, wie du sie tippst; Brulions eigene Ersetzung von `--` in Notizen funktioniert wie bisher.

## 0.53.0 — 20. Dezember 2026

**Vereinheitlichter Agenten-Arbeitsbereich & mobile UX**
- **Einheitliche Agenten-Seitenleiste (`web`)** — vereint Code- und Agentenmodus in einer einzigen Seitenleiste (**Projekte / Geräte / Notizen**) mit 3-px-Korallen-Aktivindikator (`DESIGN.md`), zweizeiliger Titelkürzung und kompakter einzeiliger Fußleiste (`Agenten · Geräte · Nutzung · ⚡`) und ersetzt die doppelte Seitenleisten-Aufteilung sowie den älteren manuellen ACP-Agenten-Reiter (Erkennung und Verwaltung bleiben in `AcpAgentsManagerModal`).
- **Zentrale Thread-Ansicht, rechtes Dock & Terminal-Feinschliff (`web`)** — verbindet die einheitliche Thread-Ansicht (Live-ACP-Plan-Checkliste, Inline-Berechtigungsfreigaben mit JSON-Details und Markierungen unsichtbarer Unicode-Zeichen, einklappbare Werkzeugaufrufe mit Inline-Diffs sowie Streaming-GFM-Renderer `AgentMarkdown` mit anklickbaren `path/to/file.rs:42`-Pfaden) mit dem rechten Register-Dock **Änderungen | Dateien | Verlauf**, einem unteren PTY-Terminal-Dock (korrigierter `cursorCol`-Cursor, Autofokus, Scrollback und Modal-Fokus/Escape), Offline-Cache-Badges in `RemoteThreadCanvas`, vollständiger Nocny-2-/Papier-2-Token-Hygiene sowie mobilem Feinschliff (`412×915`), der die überflüssige untere `mobile-pill` im Agentenmodus ausblendet.

**Live-Sync für KI-Chats & Agenten-Threads ausschließlich über Tailscale/ACP**
- **Ausschluss vom Tresor-Sync & kollisionsfreie IDs (`brulion-sync`, `brulion-app-shell`)** — schließt `.brulion/chats/` gemäß `docs/DECISIONS.md` aus dem regulären Tresor-Sync (`Nextcloud/WebDAV`, Ordner-Sync, Syncthing-`.stignore`, GitHub) aus; ersetzt fortlaufende Thread- und Nachrichten-Zähler durch UTC-ms + monotonen Zähler + 8-Byte-`brulion_crypto::system_random`-IDs, damit Neustarts und unabhängige Geräte nie kollidieren; und verschiebt beim Löschen älterer `ai-note-*`-Threads passende `AI/*.md`-Dateien in `.trash/`.
- **Weitergeleitete Transkripte, Fernverwaltung & Offline-Cache (`brulion-acp`, `brulion-ipc`, `brulion-cli-serve`, `src-tauri`, `web`)** — ergänzt weitergeleitete Transkript-Abfragen `GET /acp/v1/chats/page?device=<id>` (mit strengen Roh- und JSON-Größenlimits) sowie das Entfernen und Umbenennen per `POST /acp/v1/chats/delete` und `POST /acp/v1/chats/rename` (samt `acp_remote_thread_delete` und `acp_remote_thread_rename`); stabilisiert kanonische `AI/thread--<tid>.md`-Pfade zwischen laufendem und gestopptem Zustand, setzt gestoppte ACP-Threads in `host_chat_send` fort, beendet verknüpfte Live-ACP-Sitzungen beim Löschen, reicht `_meta["brulion/code"]` und `_meta["brulion/notes"]` weiter und ergänzt einen begrenzten, atomaren (`0o600`) lokalen Offline-Cache (`remote-threads-cache.json`), der beim Entkoppeln geleert wird.

**Rich-Markdown & sichere `file://`-Links im Agenten-Chat**
- **Gemeinsamer Chat-Markdown-Renderer & sichere `file://`-Auflösung (`web`)** — ersetzt doppelte Mini-Parser in `AgentsView`, `RemoteThreadCanvas` und `ChatSidePane` durch den gemeinsamen GFM-Renderer `ChatMarkdownBody` (ausgerichtete Tabellen, Blockzitate, verschachtelte Listen, Aufgabenlisten `- [ ]` / `- [x]`, Überschriften, `---`-Trennlinien, Referenzlink-Definitionen, CRLF, `~~~`-Zäune und offene Streaming-Codeblöcke) und verarbeitet formatierte Markdown-Linktexte mit sicherer `file://`-Auflösung (öffnet Projektzeilen `#L10` / `#L10-L20` im Dateien-Dock und Tresor-Notizen direkt in Brulion, ohne `<a href="file://...">` auszugeben und mit nicht anklickbarer Darstellung von Ordnern sowie Pfaden außerhalb des Tresors).

**Offline-first-YouTube-Einbettungen & kategorisiertes `/`-Slash-Menü**
- **Offline-first-YouTube-Einbettungen (`brulion-markdown`, `brulion-app-editor`, `brulion-io`, `brulion-app-shell`, `brulion-cli`, `web`)** — ergänzt einen linearen, größenbegrenzten `youtubeembed`-Parser (`#![forbid(unsafe_code)]`) für Obsidian-Syntax `![](url)` / `![[url|Titel]]`, das Logseq-Makro `{{video url}}` und offizielle `<iframe>`-Snippets (prüft 11-stellige IDs, Zeitstempel, Playlists und Shorts und weist fremde Hosts sowie fehlerhaftes Markup ab); zeigt `YouTubeEmbedCard`-Vorschauen ohne Netzwerkanfragen mit optionalem Sandbox-Player auf `youtube-nocookie.com`, statischem HTML-Export `<figure class="youtube-embed">`, RPC-Typ `RichYouTubeEmbedBlock` sowie `youtubeEmbeds` in `brulion-cli page read --rich-blocks` und MCP `brulion_page_read`.
- **Kategorisiertes `/`-Menü & `/youtube`-/`/x`-Auswahl (`web`)** — entfernt das stille Abschneiden nach 14 Einträgen im `/`-Menü, gliedert Befehle in 6 Kategorien mit fixierter Kopfzeile und 85 EN/PL/DE-Übersetzungen, ergänzt echte Brulion-Notizfunktionen (Callouts `[!TIP]` / `[!WARNING]` / `[!NOTE]-`, Zitat `>`, Notiz-/Blockeinbettungen `![[]]` / `(())`, Formeltabellen `=sum(above)`, Inline-Rechnung `` `= expr` ``, `query`, Kanban `view:board`, `base`, LaTeX `math`, Fälligkeits-/Erinnerungs-/Alarmkürzel `📅 ` / `⏰ ` / `⏰! `, `habit::`, `#workout`, Lernkarten `::`, Lückentext `{{c1::}}`, Texthervorhebung, Fußnote `^[]`, Kommentar `%%%%`, Eigenschaft `key::`, Makro `{{}}`, Inline-`AES-256`-Verschlüsselung und `TemplatePickerModal`) und fügt integrierte `/youtube`- und `/x`-Panels in `BlockItem` und `BlockOutliner` hinzu.

**Verschachtelter Ordnerbaum & mobile Navigation**
- **Rekursiver eingerückter Ordnerbaum & Einzeltipp-Umschalten mobil (`web`)** — ersetzt die flache Ordnerliste in der Desktop-Seitenleiste (`PageTree`) und der mobilen Schublade (`MobileChrome`) durch einen gemeinsamen rekursiven Ordnerbaum (`folderTree.ts`) mit vertikalen Führungslinien (`--brulion-tree-guide`), geöffneten/geschlossenen Ordnersymbolen, kurzen Blattnamen statt abgeschnittener Pfade, rekursiven Seitenzahlen je Teilbaum, automatischem Aufklappen beim Anlegen von Seiten/Unterordnern sowie komplettem Auf-/Zuklappen; behebt das doppelte Antippen zum Einklappen auf Smartphones, startet Benutzerordner mobil eingeklappt (sofern sie nicht die aktive Seite enthalten), korrigiert das Standard-Einklappen des Journals für das Rust-Backend (`systemKind === 'journals'`), schützt `:hover` mit `@media (hover: hover)` und verhindert einen doppelten Journal-Eintrag in der mobilen Schublade, wenn die untere Leiste im Agentenmodus ausgeblendet ist.

## 0.52.0 — 20. Dezember 2026

**Bilder & Offline-first-X-Beitragseinbettungen**
- **Kopieren, Teilen & Bilder auf dem Desktop einfügen (`web`, `src-tauri`, `brulion-android`)** — ermöglicht das Kopieren in die Zwischenablage und native Teilen von Notizbuchbildern auf Desktop, Android und im Web (inklusive Schließen einer Vault-Jail-Lücke in `brulion-android` und begrenztem PNG-Dekodierspeicher); stellt das echte Einfügen von Bildern auf dem Desktop über den nativen Dateidialog, das `/image`-Slash-Menü, Zwischenablage-Einfügen und Drag-and-Drop wieder her.
- **Offline-first-Einbettung von X-Beiträgen (`brulion-markdown`, `web`, `src-tauri`)** — stellt eigenständige X-/Twitter-Beitragslinks als lokal zwischengespeicherte Offline-Karten mit optionalem Live-Widget (Opt-in), strenger Host-/Sandbox-Prüfung und konsistentem Verhalten zwischen Lese- und Bearbeitungsmodus dar.

**Sync-Konflikte & Zuverlässigkeit**
- **Platzierung der Konfliktanzeige & sofortiges Bereinigen (`web`, `brulion-app-shell`, `src-tauri`)** — platziert das Konfliktsymbol direkt neben der Synchronisierungssteuerung und entfernt gelöste Sync-Konflikte sofort aus Hauptfenster und Seitenleiste ohne Neuladen.
- **PTY-Ausgabepuffer-Race & ACP-Korrekturen (`src-tauri`, `web`)** — behebt eine Race-Condition in `PtySessionHandle` (`src-tauri/src/code_pty.rs`), sodass `info()` und `snapshot()` erst nach vollständigem Leeren beider `stdout`- und `stderr`-Lese-Threads bis EOF `running = false` und `exit_code` melden (kein Verlust abschließender Ausgaben bei schnellen Befehlen); korrigiert zudem ACP-Rollback-Isolation und X-Embed-Regressionen.

**KI-Agentensteuerung: 200 CLI-Befehle, Live-IPC & Windows Named Pipes**
- **`brulion-cli` mit 200 Befehlen, semantischer Suche & TLS (`brulion-cli`, `brulion-semantic`)** — erweitert `brulion-cli` und MCP auf 200 Befehle mit `page read --rich-blocks` (einschließlich X-Einbettungen), lokaler hybrider `search --semantic` (`local-ngram-tfidf-v1`) sowie vollständigem CRUD für Kommentare, Papierkorb, Konflikte, Vorlagen, Konfiguration und Erweiterungsschalter; verdrahtet echtes `rustls`-TLS in `mcp serve` und `acp serve`, ergänzt `app hooks serve`, automatische MCP-Tresor-Aktualisierung und Shell-State-KI-Fallback.
- **Live-IPC-Parität, Befehlspalette & Windows Named Pipes (`src-tauri`, `web`)** — implementiert 13 bislang nur angedeutete IPC-Steuerungsmethoden, Navigations-/Einstellungsparität und einen echten Remote-MCP-Supervisor; stellt 55 Aktionen der Befehlspalette, ACP-Thread-Orchestrierung und Bildaktionen über Live-IPC bereit; ergänzt einen sicheren Windows-Named-Pipe-Fernsteuerungsserver (`WindowsPipeControl`) mit Windows-CI-Integrationstests.

**Sicherheitshärtung, QA & Release-Prozess**
- **Bedrohungsmodell, BiDi-Warnungen & Parser-Härtung (`docs`, `rust`, `web`)** — ergänzt `docs/THREAT_MODEL.md` und klare Anti-Stub-Standards, zeigt Warnungen vor bidirektionalen und unsichtbaren Zeichen in ACP-Threads an, ergänzt ein statisches Rekursions-Audit, Parser-Limit-Ladder-Tests, `scripts/devloop.sh`, strengere Workspace-Lints (`clippy.toml`), Abhängigkeits-Allowlists und Unwrap-Härtung.
- **Hover-/Popover-QA & Versionshinweise (`tests`, `scripts`, `.github`)** — erweitert Desktop- und Mobile-QA-Sweeps auf Hover-Steuerelemente, Dropdowns, Popovers und Kontextmenüs; schließt Unit-Test-Lücken und stabilisiert zeitabhängige Tests in Plugins, Web und Tauri; standardisiert knappe englischsprachige GitHub-Versionshinweise.

## 0.51.0 — 19. Dezember 2026

**ACP-first-Steuerung für T3Code & Notizen**
- **Zwei-Modus-Agentenansicht & eigene ACP-Agenten (`web`, `src-tauri`, `brulion-app-shell`)** — baut Agenten zu einer ACP-first-Steuerung (BYOS) rund um ACP-Coding-Agenten um (**Claude Code, Codex, OpenCode, Antigravity, Gemini CLI** sowie benutzerdefinierte ACP-Agenten über `acp_agents_manage` und `AcpAgentsManagerModal`) mit zwei Modi: **T3Code** (Code-Projekte, isolierte `git worktree`-Arbeitsbereiche je Thread inkl. Basis-Branch-Auswahl oder Scratch-Ordner — standardmäßig strikt vom Notizbuch-MCP isoliert) und **Notizen** (bindet `brulion-cli mcp --vault` nur bei aktiviertem Notizzugriff an); entfernt direkte API-Modell- und „KI konfigurieren“-Hinweise aus Agenten, ergänzt Live-ACP-Sitzungsoptionen (`AgentsAcpOptionsBar` / `acp_session_set_option`), Warteschlange/Steer (`AgentsQueueBar` / `acp_session_queue`, `acp_session_resume_queue`) sowie 57 neue EN/PL/DE-Übersetzungen.
- **Auto-Orchestrator, Live-Notizzugriff & Agenten-Delegierung (`src-tauri`, `brulion-app-shell`, `web`)** — ergänzt `acp_thread_send` zum automatischen Auswählen, Starten und Fortsetzen von ACP-Sitzungen pro Thread (ohne manuellen Sitzungsstart), Anlegen von `git worktree`- bzw. Scratch-Verzeichnissen, Einreihen/Steuern laufender Turns und einmaliger Übergabe des Gesprächskontexts bei Agenten- oder Berechtigungswechsel; ergänzt `acp_thread_set_notes_access` zum Umschalten des Notizbuch-MCP-Zugriffs im laufenden Thread auch in Code-Projekten (sauberer Neustart ruhender Sitzungen mit Übergabekontext); ergänzt `acp_thread_delegate` (`/delegate`-Befehl und `AcpDelegateModal`) zum Delegieren von Teilaufgaben an andere ACP-Agenten als verknüpften Unter-Thread im selben oder einem neuen `git worktree`; und erweitert `AgentThread`-RPC und 3-Wege-Sync abwärtskompatibel um `notesAccess`, `acpAgentId`, `acpSessionId`, `worktreePath`, `branch`, `envMode`, `targetDeviceId`, `parentThreadId`, `forkFromMessageId` und `branchLabel`.

**NixOS-Autostart & Paketierung**
- **NixOS-Wrapper-Auflösung & Autostart-Selbstheilung (`src-tauri`, `nix`)** — löst beim Aktivieren von **Bei Anmeldung starten** unter NixOS `.brulion-wrapped`-Store-Pfade (`makeWrapper` / `wrapGAppsHook3`) auf stabile Nix-Profil-Wrapper auf (mit Fallback auf benachbartes `bin/brulion` bei `nix run`), schreibt `X-KDE-autostart-phase=2` und repariert veraltete `~/.config/autostart/io.github.januszbit.brulion.desktop`-Einträge beim Start automatisch (deaktivierte Einträge, Home-Manager-Symlinks und eigene Starter bleiben unangetastet); ergänzt `git` und `python3` in `nix/packages/tauri.nix` (`nativeCheckInputs`) und ruft `python3` in ACP-Unit-Tests direkt auf, sodass `nix build .#brulion` und NixOS-VM-Tests sauber in der Sandbox laufen; und behebt eine asynchrone Race-Condition im Status-Badge von `MediaSemanticUi.test.tsx`.

## 0.50.4 — 18. Dezember 2026

**UI-/UX-Korrekturen für Desktop, Smartphone, Tablet & Android**
- **Zeichenbrett, PDF-Betrachter, Dialoge & Vim (`web`, `brulion-app-shell`, `src-tauri`)** — korrigiert die SVG-Deckkraftskala beim Zeichnen (`0..1` ↔ ganzzahliges `5..100`, keine unsichtbaren `opacity="0.05"`-Exporte mehr) und klappt das Stilpanel auf Smartphones standardmäßig ein; portiert Dialoge direkt in `document.body` und unterdrückt überlagernde WebKitGTK-Scrollleisten über geöffneten Modalen; synchronisiert `settings.vimMode` mit dem aktiven `vimModeEnabled` und hält `.shell-statusbar` im Modus `VIM -- INSERT --` einzeilig; ergänzt `ResizeObserver`-Breitenanpassung im PDF-Betrachter (kein linkes Abschneiden mehr auf Desktop und Smartphone), eine 268 px breite Seitenleiste für alle drei Reiter sowie nicht umbrechendes `/ totalPages`; und verdrahtet interaktive native Luau-VM-Abfragen (`brulion.choose`/`ask`/`form` inkl. verketteter Rückfragen) samt LCS-Diff-Reihenfolge.
- **Responsives Layout, Kontrast, Lokalisierung & Overlays (`web`, `brulion-app-shell`)** — verbreitert die Tablet-Leiste auf 90 px mit zweizeiligen zentrierten Beschriftungen und blendet sie in Einstellungen, Agenten und Projekten samt Zurück-Leiste aus; behebt Umbrüche in der vertikalen Split-Leiste, verbreitert den gerahmten Desktop-Rand auf 108 px, schärft Eingabefelder und sekundäre Schaltflächen in Papier 2 (Integrationen, Import/Export, Veröffentlichen), korrigiert die Suchlupe in den Tastenkürzeln, übersetzt alle 19 Importer, 13 Exporter und integrierten Erweiterungseinstellungen (`silownia`, `nawyki`, `fiszki`, `asystent`) in EN/PL/DE und behebt Probleme in `AppLockModal`, `ScanView` (Polygonfüllung & Stylesheet), `QuickCapture`, `TrayCalendarPopup`, `CalendarDayView`, `VaultSwitcher`, `LogsView`, `RemotePublishPanel`, `SlashMenu`/`BlockMenu` (Aufklappen am unteren Rand), `AndroidShareSheet`, polnischen Pluralformen, Bildeinbettungen/Lightbox sowie automatisierten Desktop- und Mobile-QA-Sweeps.

**Natives Android & mobile Plattform**
- **Alarme, Schnellerfassung, Widgets, KI & Zurück (`brulion-android`, `web`)** — packt `AlarmActivity` in ein `ScrollView` und bestätigt Alarme erst nach erfolgreicher Sperrbildschirm-Entsperrung; vergrößert Touch-Ziele (`>= 44–48dp`), ersetzt Emoji durch Vektoren und ergänzt TalkBack-Beschreibungen in `QuickAddActivity` und Widgets; bewahrt Widget-Eingänge bis zum Speichern und schützt Alarme/Widgets im Dokumentations-Tresor; hält `AgentService` für Remote-Läufe aktiv inklusive funktionierendem Stopp; macht KI-Modellauswahl und Computer-Kopplung auf Android zugänglich; leitet Erinnerungseinstellungen und CalDAV-Ereignisalarme an den nativen Planer weiter (inkl. verpasster Erinnerungen ohne Wiederholung); erzwingt `uriPolicy` bei `brulion://`-Links, nutzt Foto-Import in `ScanView` und blendet nicht berechtigte Mikrofon-/Kameraknöpfe aus; gleicht englische Standardressourcen an die App-Sprache an; repariert Erinnerungs-, Listen- und Bildtasten der mobilen Tastaturleiste; und schließt Ansichts-Panels bei Android-Zurück in Bases, Suche, Aufgaben, Agenten und PDF-Betrachter.

**Editor, KI, Code-Modus, Erinnerungen, Sync & Browser-WASM**
- **Editor, KI, Code-Modus & Browser-WASM (`web`, `src-tauri`, `brulion-app-shell`)** — führt parallele externe Änderungen beim Autospeichern im Quelltextmodus zusammen; verhindert, dass `page.create`, `page.extract`, Schnellnotiz, `brulion://new` und Transkripte bestehende Notizen oder Case-Twins überschreiben; initialisiert `aiConfig` beim Start, steuert lokalen GGUF-`llama-server` und `WritingDialog`, bewahrt Teilantworten bei abgebrochenen KI-Streams und speichert fehlgeschlagene KI-/ACP-Turns; verhindert das Abfangen von Live-PTY-Tasten im Code-Modus und korrigiert literale Git-Pathspecs sowie CRLF/`--`/`++`-Hunk-Staging; zeigt Notizbuchbilder in der Browser-WASM-Ausgabe über `blob:`-URLs an und prüft lokale Notizen vor WebDAV-Schreib-/Löschvorgängen erneut; sucht Aufgaben bei „Erledigt“/„Schlummern“ neu; liest Desktop-CalDAV-Erinnerungen aus dem Backend-`state_dir` und bewahrt exakte Zeitpunkte bei Zeitumstellungen; akzeptiert `"cancel"` im Desktop-Löschschutz; und stabilisiert Graph-Einstellungen, Kalenderbereich, Anhänge sowie PDF-/Web-Verlauf.
- **Sicherheit & Datenintegrität (`rust`, `src-tauri`)** — bindet gespeicherte WebDAV-/Nextcloud-, Syncthing-, Git-, CalDAV- und Veröffentlichungs-Geheimnisse an Zieltyp und Server-Origin; räumt verwaiste Secret-Drop-Dateien nach Abstürzen auf und gibt `OsSecretFs`-`flock`-Sperren bei Unlock und `Drop` explizit frei; löscht den lokalen Seitenverlauf beim Verschlüsseln einer Auswahl; lässt Nicht-UTF-8- und unlesbare Notizen bei allen Schreibvorgängen, Eigenschaften, Zeichnungen, globalem Ersetzen, Erinnerungen, Training und Automatisierung unangetastet (inkl. EOL/BOM und CAS); bewahrt `protect_salt` und Teilmanifeste nach abgebrochener Veröffentlichung; und versieht `brulion-cli` mit einem Standard-HTTP-Treiber für Remote-Veröffentlichung und Cloud-Import.

## 0.50.3 — 17. Dezember 2026

**KI-Agenten & Remote-Threads (T3-Code-Neugestaltung)**
- **T3-Code-Desktop-Layout & Hell-/Dunkel-Hierarchie (`AgentsView`, `agentsUnified`, `ChatRichCards`)** — gestapelte Chat-Tabs und dauerhafte Automatisierungsleisten durch eine einzelne 48-px-Kopfzeile ersetzt (Doppelklick-Umbenennung und dezente `Code`/`Änderungen`/`Terminal`-Schalter); Seitenleiste mit klarer Flächentrennung, Live-Thread-Suche, einklappbaren Ordnern **Projekte → Geräte → Notizen**, neutraler aktiver Auswahl ohne Korallenstreifen, Hover-Aktionen mit sauberer Auslassung und schlanker zweizeiliger Fußleiste neu aufgebaut; zentrierten Draft-Hero direkt über dem schwebenden `rounded-2xl`-Composer ergänzt (Modell-/ACP-Agentenauswahl, Moduswähler, runder `↑`/`■`-Senden-/Stopp-Knopf und ruhige `BranchToolbar`); Bildlaufleiste bündig an den Fensterrand der 736-px-Spalte gerückt sowie Nutzerblasen, Listeneinzüge, einzeilige `WorkLog`-/Denkzeilen und Plan- + Freigabekarte verfeinert.
- **Remote-Threads & Mobil-Feinschliff (`RemoteThreadCanvas`)** — `RemoteThreadCanvas` 1:1 an T3 Code angeglichen (einzelne Desktop-Kopfzeile ohne Doppelung, zentrierte Zeitleiste, ruhige Aktivitätszeilen, schwebender Composer, `DiffPanel`-Änderungsansicht und bündiges Remote-PTY-Dock) und die Smartphone-Agenten-Ansicht (`412×915`) von fünf Zeilen auf eine 46-px-Leiste mit Schublade und einzeiliger Composer-Fußzeile verdichtet.

**Tailscale-ACP-Kopplung**
- **Codefreies Tailnet-Pairing & `http://`-Schema (`brulion-cli`, `src-tauri`)** — `LocalApiWhois` und `TailnetTrust` in `brulion-cli acp serve` für `--tailscale` und `--tailscale-serve` verdrahtet (inkl. `--no-tailnet-trust`, `--tailnet-user` und Standard-`public_url` `https://{dns}` für `--tailscale-serve`); Tailscale-Host-URLs, Kopplungs-URIs, QR-Codes und `.brulion/config.json`-Angebote auf `http://` über WireGuard korrigiert; `AcpSharePanel`-Schalter dauerhaft über `acp_share_configure` gespeichert, Live-Neustart beim Umschalten im laufenden Betrieb und Ein-Klick-Neustart nach Port-Änderung ergänzt sowie explizite Schaltfläche **Tailscale prüfen** für neue Profile ohne Verletzung der Datenschutz-Voreinstellung hinzugefügt.

## 0.50.2 — 16. Dezember 2026

**Lizenz**
- **Auf MIT-Lizenz umgestellt** — Lizenz von Brulion im gesamten Repository, in Manifesten und Quelltextköpfen von AGPL-3.0-or-later auf MIT umgestellt.

**Härtung von Sicherheit, Verschlüsselung & Datenschutz**
- **Verschlüsselte Notizen & App-Sperre** — löscht beim Sperren von Notizen und Tresor sämtliche entschlüsselten Kopien aus aktiver Ansicht, Split-Ansicht, Stapel, Gliederung, Blöcken, Rückverweisen, Statistiken, Kommentaren, Verlauf, QR-Code und Inline-Zustand (`scrubLockedNotes`); bereinigt Klartext-Verlauf und Kommentarzitate beim Verschlüsseln; schützt `.mdenc`-Dateien vor Automatisierungsregeln und `page.merge` mit atomarem `AddTag`; verhindert Datenverlust bei Nicht-UTF-8-Dateien in `encryption.encryptNote`; unterbindet Windows-WebView2-Autofill-Klartextlecks; misst PIN-Wartezeiten monoton; und schwärzt Automatisierungsschlüssel (`key`) sowie erfassten Text in Deep-Link-Protokollen.
- **Web-, MCP-, ACP- & Publish-Sicherheit** — entfernt `dangerouslySetInnerHTML` aus Chat-SVG-Vorschauen und Kopplungs-QR-Codes und entfernt SVG-Verarbeitungsanweisungen, Kommentare und CDATA; erzwingt `Origin`, `POST /mcp`, `Content-Type: application/json` und App-Sperre im Desktop-MCP-HTTP-Server; setzt Fail-Closed-Gerätebereiche in ACP für Streams, Turns und Projekte durch; begrenzt HTTP-In-Flight- und Loopback-Puffer sowie Webhook-Fristen; öffnet Projekte unter Windows über `tauri_plugin_opener::open_path` statt `cmd /C start`; blockiert Schreiben und Löschen über Symlinks bei der Ordnerveröffentlichung; und begrenzt Tiefe, Speicher und Backtracking in `brulion-qtjson`, `brulion-pdfoutline`, `brulion-diagram`, `brulion-vim`, `brulion-periodic`, `brulion-qxml` und `brulion-dates`.

**Synchronisierung, CalDAV, Android & Zuverlässigkeit**
- **Synchronisierung & CalDAV** — „Erlauben“ im Löschschutz löscht nur noch die genehmigte Liste; echte Nextcloud-WebDAV-Synchronisierung in `brulion-cli acp serve --nextcloud`; CalDAV verarbeitet 507-gekürzte Listen, 50-Runden-Limits, `calendar-multiget`-GET-Fallbacks, Bestätigung geleerter Kalender, Alarme in der herbstlichen Zeitumstellungsstunde sowie Groß-/Kleinschreibung bei `MAILTO:`; Ordnerveröffentlichung entfernt veraltete Dateien und WebDAV bewahrt Teilmanifeste bei Abbrüchen; Seitenumbruch für Forgejo/Gitea-Bäume und Todoist-Listen; Schutz von Schlüsselbund-Sentinels bei Lesefehlern.
- **Android, Editor, Plugins & Web-Oberfläche** — Android-Hintergrundautomatisierung liest Schlüssel und `uriPolicy` aus dem Tauri-Konfigurationsverzeichnis; SAF-Ordnersynchronisierung schützt gegen Größenabweichungen im 2-Sekunden-Fenster, verlorene Löschungen und gleichzeitige lokale Bearbeitungen; bewahrt CRLF-Zeilenenden, UTF-8-Grenzen, Graphem-Cluster und IME-Komposition in Editor, KI-Schreiben, `asystent`, `fiszki`, `silownia`, `calc`, `chart`, `dataview`, `luau`, `ipcDomInput` und Web Clipper; und behebt Race-Conditions und Verlauf-Fehler in `appStore`, `PdfViewer`, `DrawingBoard`, `GymView`, `GraphView`, `CanvasView`, `HabitsView`, `CalendarEventDialog`, `SearchView`, `Backups` und `CodeView`.

**Automatische Tests & CI**
- **Testausbau im gesamten Stack** — umfassende Unit-, Property-/Fuzz-, Integrations- und E2E-Suites in Rust-Crates (`brulion-qurl`, `brulion-qtjson`, `brulion-qxml`, `brulion-publish`, `brulion-pdfoutline`, `brulion-rpc-tsgen`, `brulion-app-chats`, `brulion-app-sync`, `brulion-app-workspace-ops`, `brulion-caldav`, `brulion-cli-serve`, `brulion-secretdrop`, `brulion-webhook`, `brulion-host`), integrierten WASM-Plugins (`fiszki`, `nawyki`, `asystent`, `silownia`), `src-wasm`, `src-tauri`, Android-Kotlin-JVM-Helfern, Web-Ansichten/Shell, Web Clipper (feindliche Seiten & gepacktes Chrome-Paket), NixOS-KVM-VM-Tests (`web-vm` & `acp-vm`), verschlüsselten Syncthing-Konflikten, echter Apache-WebDAV-Veröffentlichung sowie verschlüsselten Notizen (WASM + Desktop E2E).

## 0.50.1 — 16. Dezember 2026

**Android-Kaltstartleistung**
- **Schnellpfad im Backend (`brulion-app-shell`)** — vermeidet das synchrone Kompilieren der vier integrierten WASM-Plugins bei `extensions.list`, begrenzt `journal.list`-Dateizugriffe auf das angeforderte Limit statt der gesamten Journalhistorie und speichert Erweiterungs-Overlay-Scans während `app.bootstrap` zwischen.
- **Nativer Android- & Tauri-Start (`src-tauri`)** — verlagert Binder-Aufrufe aus `BrulionAndroidPlugin.load` (`ReminderNotifier.ensureChannels`, Standard-Launcher-Verknüpfungen und das Entfernen angetippter Benachrichtigungen) über `OffMainThread` auf den Worker-Thread, gibt Asset-Bereiche für Notizbuch und Trainingsfotos vor dem Öffnen des Starttors frei und öffnet `StartupGate` in `finish_setup` sofort, während Webhooks, MCP/Chat-Hooks-Autostart und der Geräte-Publisher in einem Hintergrund-Startthread laufen.
- **Zweistufiger Frontend-Bootstrap & verzögerte Ansichten (`web`)** — teilt `useAppStore.bootstrap()` in 7 kritische First-Paint-RPCs (`app.bootstrap`, `tree.list`, `journal.list`, `tabs.state`, `settings.get`, `lock.status`, `layout.get`) plus asynchrone Phase-2-Hydrierung mit Schutz vor veralteten Antworten bei Tresorwechsel und parallelen View-Ladern; lagert `TasksView`, `SearchView`, `AllPagesView`, `TagsView`, `CommandPalette` und `ChatSidePane` über `lazyWithPreload` aus (Haupt-JS-Bundle von 1 284 kB auf 1 145 kB verkleinert); staffelt das Idle-Preloading und verschiebt den Android-Verknüpfungs-/Widget-Abgleich hinter den ersten Frame.

**Korrekturen für mobiles Journal & Bildbetrachter**
- **Vollbild-Bildbetrachter mit Zoom, Schwenken & Pinch-to-Zoom** — `ImageLightbox` nutzt nun begrenztes `translate3d + scale`, sodass vergrößerte Bilder oben/links nicht abgeschnitten werden und die Werkzeugleiste frei bleibt; unterstützt Pinch-to-Zoom, Mausrad-Zoom um den Mauszeiger, Doppeltippen/Doppelklick, Ziehen zum Verschieben, Zurücksetzen per Klick auf die Prozentanzeige sowie `+`/`-`/`0`-Kürzel; Journal und Anhänge öffnen nun denselben Vollbildbetrachter.
- **Kein horizontales Scrollen im mobilen Journal** — begrenzt `.ofm-embed`-Container, Bilder mit expliziter Breite (z. B. `![[foto.png|800]]`), mobile Größengriffe sowie lange URLs und Inline-Code (`overflow-wrap: anywhere`) innerhalb von `.note-canvas--mobile` und dem mobilen Scroll-Container, sodass Tagesüberschriften und Trennlinien sauber ausgerichtet bleiben.

## 0.50.0 — 15. Dezember 2026

**Geräteübergreifende Agenten & Code-Modus**
- **Vom Telefon veröffentlichte Threads auf dem Desktop** — das mobile Brulion veröffentlicht seine lokalen Threads (`POST /devices/publish`) und beantwortet weitergeleitete Anfragen (`GET /devices/inbox?wait=`), sodass gekoppelte Computer Telefon-Threads live auflisten, verfolgen und steuern können, während abgelaufene `504`-Anfragen sauber aus dem Posteingang entfernt werden.
- **Interaktives Remote-PTY-Terminal** — entfernte Code-Projekte öffnen in `RemoteThreadCanvas` auf Desktop und Smartphone ein interaktives PTY-Terminal (geordnete UTF-8-Eingabe, Größenanpassung, Stoppen, automatische Wiederverbindung, mobile Schnelltasten, `StdPtyFactory` ohne `unsafe` in `brulion-cli acp serve` und automatisches Aufräumen beim Verlassen).
- **Bildanhänge in entfernten Threads** — der Remote-Composer hängt PNG-, JPEG-, WebP- und GIF-Bilder an (Auswahl, Einfügen, Drag-and-Drop; dreifach nach Byte-Signatur, Endung und Größenlimit mit lokalisierten Ablehnungen auf Deutsch, Englisch und Polnisch geprüft), überträgt sie über `POST /acp/v1/chats/send` an ACP-Agenten und zeigt sie über das streng begrenzte `GET chats/picture` im Verlauf an.
- **Zuverlässigkeit im Code-Modus** — bewahrt die Tastenreihenfolge im lokalen PTY-Terminal über FIFO-Warteschlangen und einen nicht blockierenden Schreib-Thread, leitet Projekt-Composer-Nachrichten an verknüpfte aktive ACP-Sitzungen weiter, lädt den Git-Status im Änderungen-Panel beim Öffnen und nach Agenten-Zügen neu, lässt `brulion-cli app chat start --project` einen echten Agenten-Thread anlegen und meldet die Textauswahl (`selection`) in `brulion-cli app`.

**Obsidian-Kompatibilität, Bases & Blockkommentare**
- **Advanced-Canvas-Portale und Bases-Kartenansicht** — native Darstellung von Obsidian-Advanced-Canvas-Portalen und der Bases-Kartenansicht.
- **Touch-Bereichsauswahl und gebündeltes Speichern in Bases** — Touch-Bereichsauswahl mit Eckgriffen, schwebende Kopieren/Einfügen/Leeren-Leiste (`en`/`pl`/`de`), gebündeltes Schreiben mehrerer Zellen per RPC `bases.saveCells` auch in eingebetteten Ansichten sowie vollständige Tastaturgitter-Dokumentation in den Handbüchern, der Kürzelliste und `DESIGN.md`.
- **Feinschliff für Blockkommentare** — Kommentieren von Blöcken aus der Textauswahl im Lesemodus und über das Blockmenü (vergibt `` `^id` `` erst beim Absenden), Scrollen und Hervorheben des Zielblocks beim Klick auf das Blockabzeichen sowie ein neuer Abschnitt im Handbuch auf Deutsch, Englisch und Polnisch.

**Suche, Training, Lernkarten, Browser-WASM & Leistung**
- **Volltextsuche in Anhängen** — stellt die Textsuche in PDF-, DOCX-, PPTX-, ODT- und EPUB-Anhängen wieder her.
- **Offline-Trainingsfotos und vollständiger Katalog auf jeder Plattform** — speichert `free-exercise-db`-Fotos lokal für das Offline-Training (mit Cache-Leeren in den Einstellungen) und stellt den kompletten Katalog mit 879 Übungen über `gym.exercises` in `brulion-app-shell` auf Desktop, Android und Browser-WASM bereit.
- **Lernkarten-Kompatibilität** — unterstützt den FSRS-Zustand aus `tracked_files.json` sowie Bildverdeckungskarten (Picture Occlusion).
- **Worker-Start, WASM-Quarantäne-Snapshots & Lokalisierung** — öffnet Notizbücher in `brulion-app-shell` auf Hintergrund-Worker-Threads (L1), ergänzt Auflisten, Herunterladen, Wiederherstellen und Löschen von Quarantäne-Snapshots in den Browser-WASM-Sicherungen, vereinheitlicht „Lernkarten“ und integrierte Erweiterungsnamen im Deutschen, teilt die Inline-Token-Regex-Factory zwischen `InlineMarkdown` und `clickCaretOffset` und ergänzt dynamische Tauri-Befehls-/Ereignis-Vertragstests sowie `--remap-path-prefix`-Hinweise für eigene WASM-Plugins.

## 0.49.0 — 15. Dezember 2026

**Leistung, Gerätezustand & Datenschutz**
- **Schnellerer Kaltstart und dauerhafter Index-Cache** — Notizbücher öffnen parallel zur WebView aus einem dauerhaften `index-cache.bin` (nur geänderte Notizen werden neu geparst), mit verzögert geladenen Wörterbüchern, Browser-Parität und CSS-Teilen, inkrementellen Wortzählungen und dateiweiser Überwachung externer Änderungen.
- **Einheitlicher privater Gerätezustand und Datenschutz-Standards** — Desktop-App und `brulion-cli` teilen einen benutzerexklusiven Gerätezustandsordner (`<app data>/vaults/<id>`) mit zeitzonenbewusster Cache-Identität und nahtloser Migration aus dem alten `.brulion/state`; Android verschiebt den Gerätezustand aus synchronisierten Ordnern in den privaten App-Speicher und schließt `vaults`, `.brulion-keystore` sowie `models` von Android Auto Backup und Geräteübertragung aus; neue Profile lassen Webbilder standardmäßig aus (auch in Erweiterungsansichten).

**Funktionen & Ansichten**
- **Geräteübergreifende Agenten und Code-Modus** — Live-Sichtbarkeit, Streaming und Fernsteuerung von Agenten-Threads über Geräte hinweg, synchronisierte `.brulion/chats/`-Threads, Loopback-Freigabeport unter Windows, isolierte Tailscale-Abfrage und IPC-isolierte `previewUrl`-Fenster im Code-Modus.
- **Bases-Tastaturgitter, Touch-Drag-and-Drop, Blockkommentare & Trainingsmedien** — vollständige Tastaturnavigation, Bereichsauswahl, TSV-Kopieren/Einfügen, Löschen und Rückgängig in Bases-Tabellen; Touch-Drag-and-Drop per Pointer Events in Bases und Kalender; Blockkommentare mit Abzeichen, einem Schreibvorgang pro Kommentar und Sicherungs-/GitHub-/WebDAV-Sync; Übungsfotos und Demovideos in Trainingskatalog und laufenden Einheiten.
- **Lernkarten, Todoist & vollständiges Deutsch** — Cloze-Darstellung in Blöcken, Überschriften, Callout-Titeln, Fußnotendefinitionen, Lesemodus und Seitengliederung mit PageRank-Gewichtung über `brulion.links`; Todoist-Import für erledigte Aufgaben, archivierte Projekte und Kommentare mit lokalisierten `brulion-tr`-Warnungen live in jedem Host; vollständige Deutsch-Unterstützung in Abfragen, Daten, Prioritäten, Gewohnheiten, Web Clipper und Store-Texten.

**Zuverlässigkeit, Synchronisierung & Pakete**
- **Konfliktlösung und sicheres Speichern** — `ConflictResolver` in `brulion-app-shell` für Zeichnungen, Whiteboards, Markdown, `.brulion/comments/`, `.brulion/config.json` und `.brulion/chats/*.json` (mit deterministischer Priorität für Original-Chats); Compare-and-Swap-Schreibschutz für ganze Notizen (`page.write`, KI-Übernahme, Android-Teilen), Schutz ungesicherter Canvas-Änderungen vor Hintergrund-Neuladen, React-Error-Boundaries, Medienschutz (`.webm`-Videoeinbettung und WebKitGTK-Plugin-Prüfung) sowie Editor-Korrekturen (Klick-zu-Cursor-Position, SlashMenu-Klicks, Tastendruck-Puffer beim Blockteilen, Anhängezeilen-Autovervollständigung & `Alt+Enter`, Eingaberegeln-Timing).
- **Browser-WASM, Wörterbücher & F-Droid** — die Browser-WASM-Ausgabe schützt ungelesene/beschädigte Snapshots, erzwingt Ein-Tab-Besitz, behebt WebDAV-Sync, versioniert WASM-Dateien per Build-ID und zeigt bei Speicherfehlern einen lokalisierten Hinweis mit Wiederholen und JSON-Export; Desktop-Pakete bündeln Hunspell-Wörterbücher für `en_US`, `pl_PL` und `de_DE` (mit Live-Neuladen des persönlichen Wörterbuchs); wiederhergestelltes eigenes F-Droid-Repository auf GitHub Pages mit separaten `versionCode`s je ABI (`arm64-v8a` + `armeabi-v7a`), Google-Play-Härtung und reproduzierbare integrierte `.wasm`-Plugins.

## 0.48.0 — 13. Dezember 2026

**Schnellnotiz, Erinnerungen & Aufgaben**
- **Die Schnellnotiz liest Daten und verliert keinen Tastendruck** — eine erfasste Zeile mit Datum wird zur Aufgabe: „jutro o 18“ bekommt eine Erinnerung (⏰), „w piątek“ ein Fälligkeitsdatum (📅), über den neuen RPC `journal.capture` (derselbe Parser wie `brulion-cli capture`), und die Meldung sagt, was aus der Zeile wurde; was getippt wird, während sich das Schnellnotiz-Fenster öffnet, bleibt erhalten, und das Fenster wird versteckt statt geschlossen, sodass jede weitere Notiz sofort erscheint; `Strg+N` → Titel → `Enter` behält den Cursor und den nach dem Umbenennen getippten Text.
- **Das Banner verpasster Erinnerungen im Journal funktioniert** — „Erledigt“ schließt die richtige Aufgabe ab, „Zurückstellen“ verschiebt die richtige Zeile um die eingestellte Zeit, jeder Eintrag öffnet seine Notiz, und „Verwerfen“ bleibt gespeichert (neuer RPC `reminders.dismissMissed`); `- ⏰`-Punkte unter erledigten Aufgaben erscheinen nicht mehr, wiederkehrende Erinnerungen zeigen ihr letztes verpasstes Vorkommen, Alarme zuerst.
- **Aufgaben, Kalender & Android-Erinnerungen** — das Bearbeiten einer Aufgabe behält CRLF, Inline-Code und das Alarm-Kennzeichen `⏰!`, und eine Erinnerung nur mit Uhrzeit bekommt das Datum der Aufgabe; das Erinnerungs-Popover in Aufgaben hat Datum, Uhrzeit, Alarm und Speichern, und „+1 h“ geht über Mitternacht; die Tagesansicht des Kalenders hakt die richtige Aufgabe ab; Android-Erinnerungen haben stabile Schlüssel, und die Android-App stürzt beim Start nicht mehr ab.

**Sicherungen, Kern & CLI**
- **Sicherungen und Einstellungen** — Sicherungen enthalten nicht mehr alle früheren Sicherungen (`.brulion-backups` wird ignoriert, und ein eigener Sicherungsordner lässt die Archive dieses Notizbuchs aus); ein erneut geöffnetes Notizbuch behält seine Geräteeinstellungen.
- **Kern- und CLI-Korrekturen** — Umbenennen und Verschieben schreiben Notizen, die kein UTF-8 sind, nie mit U+FFFD neu, und Lesen folgt keinen symbolischen Links aus dem Notizbuch hinaus; `remind list` rechnet in Ortszeit, „w pon. o 9“ behält die Uhrzeit, „o 24:00“ wird verstanden, und Straßennamen sowie Versionsnummern werden nicht mehr als Daten gelesen; Geldbeträge verlieren bei halben Groschen keinen Groschen mehr; behoben: Suche mit `in:journals`/`in:pages`, erneuter Import von `İ`/`ẞ`-Endungen, lange polnische und CJK-Titel sowie `task depend` für eine Aufgabe, die auf sich selbst wartet.

**Nocny-2-Feinschliff**
- **Chips, Zustände und Ansichten** — Aufgaben-Chips zeigen Lucide-Symbole und Daten in der Sprache der Oberfläche statt der Emoji der Notiz (auch im Lesemodus und in Suchergebnissen), dazu Chips für 🔁-Regeln und ✅/❌-Daten; Aufgabenzustände in Worten („In Arbeit“, „Abgebrochen“, „Wartet“) und Prioritäten als Pfeile; ein gleichmäßiges 3×2-Raster der Inspektor-Tabs mit „+N weitere“; Punkte in schmalen Monatszellen des Kalenders und „+N weitere“ in einer Zeile; Schalter in den Einstellungen; Meldungen mit einem Symbol markiert; Berechnungen in Textfarbe; die Symbole der Leiste in der Befehlspalette; „Kopieren“ im Codeblock, barrierefreie Namen und Anführungszeichen auf Polnisch und Deutsch.

## 0.47.0 — 13. Dezember 2026

**Agenten, KI-Chat & Obsidian-/Logseq-Parität**
- **Native Antigravity-ACP/IDE-Unterstützung, Live-KI-Chat & ACP-Streaming** — integriert **Antigravity** (`agy acp`-Erkennung, `agy login`-Hinweis) als ACP-Coding-Agenten und **In IDE öffnen** (`agy --goto`) in Desktop, CLI und Code-Modus; benennt das Tauri-v2-ACP-Ereignis in `brulion://acp-event` um, ergänzt anführungszeichenbewusstes Befehls-Splitting, Fallback-Polling, übersichtliche Freigabekarten mit einklappbarem Roh-JSON sowie einklappbare abgeschlossene Tool-Aufrufe mit Edit-Diff-Vorschau; behebt Desktop-KI-Chat-Streaming und Ollama/OpenAI-SSE-Tool-Aufrufe (doppelter `model`/`modelOverride`-Schlüssel entfernt), setzt den konfigurierten Standard-Modellnamen für neue Threads und aktiviert Markdown-Rendering im KI-Chat.
- **Obsidian-Bases-Werkzeugleiste, Stapel-Seitenleiste & geteilter Arbeitsbereich** — ergänzt eine kompakte Bases-Werkzeugleiste (diakritikunabhängiger Zeilenfilter, Inline-Sortierung ASC/DESC, einklappbare Tabellengruppierung, `+ Neu`-Schnellerfassung mit Vererbung von `file.hasTag(...)`-Tags, eigene `file.name`-Anzeigenamen und rechtsbündige Zahlen/Summen); ergänzt im Inspektor den Logseq-ähnlichen **Stapel**-Tab mit einklappbaren Markdown-Vorschaukarten (`Shift+Klick` stapeln, `Alt+Klick` teilen bei Wiki-Links und im Seitenbaum), horizontalen/vertikalen Teilungswechsel, Fenstertausch, ziehbaren 25–75-%-Trenner, dauerhaften Eigenschaften-Zustand auf dem Desktop, Prosa-vs.-Gesamtdokument-Wortzahl-Tooltip und PDF-Zitat ins Journal.
- **JSON Canvas, Dateirouting, Such-Brotkrumen & Ansichten** — verbessert JSON Canvas mit farbigen kubischen Bézier-Kanten samt Pfeilspitzen, kontrastreichen Pillen-Beschriftungen über Karten, Live-Markdown- und Eigenschafts-/Tag-Vorschauen in `file`-Knoten sowie klaren Gruppen-Kopfzeilen; leitet `.base` und `.canvas` sauber an `BasesView` / `CanvasView` über `openPage`, Links, IPC und den Schnellwechsler `Ctrl+O`; schärft die Suchpräzision (blendet unscharfe Fehltreffer bei exakten oder diakritikbereinigten Treffern aus) samt Logseq-Elternblock-Pfaden (` › `), strukturierten Einkarten-Transklusionen, sauberen `↩`-Fußnoten, bereinigten `[#A]`/`[#B]`/`[#C]`-Aufgabenabzeichen, Graph-Label-Konturen mit deterministischem Layout und worttreuer Kalender-Kürzung.

**Mobiles Layout, Sicherheit & Zuverlässigkeit**
- **Überarbeitetes 412×915-Smartphone-Layout & Desktop-Feinschliff** — gibt reichen Notizblöcken im Dokument-/Gliederungsmodus auf Smartphones volle Breite (Callouts, Tabellen, `calc`, Mermaid, LaTeX, Transklusionen), schrumpft mobile Bearbeiten-Schaltflächen auf kompakte Symbole, hält Tabellen ohne abgeschnittene Spalten scrollbar, korrigiert Display-LaTeX-Umbruch und breite Mermaid-Diagramme, dehnt die mobile Inspektor-Schublade auf volle Breite mit ausgewogenem 3×2-Tab-Raster, ordnet Agenten-Tabs im 2×2-Raster mit direktem Projekte-Knopf, klappt mobile Suchfilter ein, kompaktiert Bases auf 2 Zeilen, setzt Kalender-`+` in die Kopfzeile, vergrößert den mobilen Graph, richtet den Journal-Kopf bündig aus, erhöht den unteren Abstand über der mobilen Leiste und korrigiert Desktop-Leisten-Fokus-Tooltips, Fußzeilen-Trennlinie und Erweiterungsslot-Abstände.
- **Sicherheit, Code-Modus & WASM-/Erweiterungs-Korrekturen** — erzwingt die App-Sperre serverseitig in `AppShell::handle_rpc` und im IPC-Server, verschärft SHA-256-Freigaben für Erweiterungen und `.wasm`-Dateien samt `.stignore`-Ausschluss, ergänzt Schutz vor bösartigem `brulion_alloc`, strengen SVG-Sanitizer, `GET /mcp`-Authentifizierung & Host-DNS-Rebinding-Schutz, CSPRNG-Kopplungscodes ohne Tailscale-Auto-Trust-Umgehung, CalDAV-SSRF-Umleitungsschutz, PBKDF2-Iterationslimit und `io_publish`-Pfad-Traversal-Schutz; ergänzt gekürzte Diff-Vorschauen (`>256 KiB`) und exakte 1-basierte UTF-16-Treffermarkierung bei der Repo-Suche im Code-Modus, begrenzt die Höhe des WASM-Freigabedialogs, behebt die `ExtensionsView`-VM-Neuladeschleife und schaltet Browser-WASM-Einstellungsbereiche frei.

## 0.46.2 — 13. Dezember 2026

**Erweiterungen, Modularität & Sicherheit**
- **Deaktivierte Erweiterungen verschwinden aus jedem Menü & bleiben dauerhaft aus** — das Deaktivieren integrierter Erweiterungen (`Siłownia`, `Nawyki`, `Fiszki`, sowie `Asystent` im Web) bleibt nach dem Neuladen in Browser-WASM und Desktop erhalten, entfernt sie sofort aus Desktop-Leiste, mobilem Menü/Leiste, `Agents ▾`-Wechsler, Befehlspalette und Einstellungen → Layout und blockiert veraltete Tabs, Verlauf und RPCs zentral.
- **Modulares Erweiterungs-Runtime & strenge Freigaben** — ergänzt ein zentrales Zielregister, generische `<ExtensionSlot>`-Slots, `ExtensionHostView` und `replaceView` (mit dauerhaftem Schutz von Einstellungen und Erweiterungen in Rust und Web); `extensions_vm` und `brulion-app-shell` führen Notizbuch-Erweiterungen (`page:`, `wasm:`, `file:`) und bearbeitete Überschreibungen erst nach Aktivierung und ausdrücklicher Freigabe aus (einschließlich Hash begleitender `.wasm`-Dateien), entladen deaktivierte Erweiterungen und instanziieren keine unbestätigten WASM-Dateien beim Auflisten.

**Speicherung, Shell & UI/UX-Korrekturen**
- **Strukturelle WASM- & Desktop-Speicherung** — ersetzt die statische WASM-Speicherliste durch monoton steigende `TrackingFs`-Revisionen (`persistenceRevision()`), sodass jede schreibende RPC-Methode automatisch in IndexedDB gesichert wird; Öffnen/Schließen der Offline-Dokumentation löscht kein Benutzernotizbuch mehr, Produktions-WASM fällt nicht mehr still auf Mock-Daten zurück, `shell-state.json` bewahrt alle 6 Automatisierungsabschnitte (Geheimnisse im Schlüsselbund) sowie unbekannte Schlüssel, `TrackingFs` unterdrückt eigene Watcher-Echos für alle RPCs, und gelöschte Markdown-`#nawyk`-Gewohnheiten bleiben per Tombstone gelöscht.
- **Shell-Tastatur, Overlay-Stapel, Tabs & Tablet** — Code-Mode-Terminals behalten alle Tastenkombinationen (`Ctrl+W`, `Ctrl+N`, `Ctrl+K`, `?`, `Alt+Pfeile`), Intro-/Startbildschirme sperren Hintergrundkürzel, ein gemeinsamer Overlay-Stapel schließt per `Escape` nur den obersten Dialog (unter Beachtung von `preventDefault()` und Fokusfalle in mobilen Menüs), das Schließen aktiver Tabs oder Löschen von Seiten wählt den Nachbar-Tab sauber aus, und Tablets (`720–899 px`) erhalten ein ausblendbares Inspektor-Blatt (`Ctrl+\`).
- **Editor, Kalender & Nocny-2-Feinschliff** — begrenzt `::`-Lernkarten auf Lernkarten-Decks, korrigiert lokale Daten in `{{date}}`/Schnellerfassung/„in einer Stunde“ über Mitternacht, verbessert Datumsvorschläge, IME-Komposition, Rücktaste hinter eingeklappten Blöcken, Popover-Positionierung, Kalender-Deduplizierung (unter Erhalt von Alarmen und mehreren Uhrzeiten) und Browser-CalDAV-Hinweise; setzt die One-Warm-Light-Regel in Inspektor und Befehlspalette um, behebt den Überlauf in Erweiterungen, entfernt die doppelte „Design“-Überschrift, zeigt ehrlichen lokalen Sync-Status in der mobilen Schublade und entfernt Monospace aus Hinweistexten.

## 0.46.1 — 12. Dezember 2026

**Korrekturen an Editor, Ansichten & Oberfläche**
- **Editor, Rückgängig & Rechtschreibprüfung** — verhindert den Verlust von Blockbearbeitungen nach `ArrowUp`/`ArrowDown` an Blockgrenzen, beseitigt falsche Konflikthinweise bei `Ctrl+Z` nach der Speichernormalisierung, behebt `Escape` → `Ctrl+Z` sowie den Sprung aus Suchergebnissen zur Zielzeile, korrigiert Fokusmodus (`F8` + `Escape`), angeheftete Tabs (`Ctrl+W`), eigene Tastenkürzel, Fokus-Wiederherstellung in Dialogen sowie das Speichern beim Schließen und fällt nicht mehr auf das englische Wörterbuch (`en_US`) zurück, wenn das Wörterbuch der Oberflächensprache fehlt.
- **Linux-PDF-Vorschau, Einstellungen & Ansichten** — ersetzt das leere WebKitGTK-PDF-`<iframe>` in Anhängen und PDF-Tabs durch den Canvas-PDF-Renderer; trennt das Scrollen von Navigation und Inhalt in den Einstellungen; hält überfällige Aufgaben im Tag-Tab des Inspektors unter Überfällig; korrigiert Notiz-Composer, Audioaufnahme, Tabelleneditor, Folien (ignoriert `---`/`--` in Codeblöcken), Web-Ansicht, Lesemodus (keine doppelte `<h1>`), lokalisierte Statusleisten-Zähler, Tray-Kalender, mobile Bases-Tabs, Barrierefreiheit/Übersetzungen der Schalter und SVG-Bereinigung in KI-Chat-Karten.

**Korrekturen für Android, Browser-WASM & Desktop-Backend**
- **Android-Alarme & natives Plugin** — entkoppelt die 90-Tage-Erinnerungssynchronisierung vom Monatswechsel im Kalender, sodass geplante AlarmManager-Alarme nicht mehr gelöscht werden; enthält 24 Korrekturen im Kotlin-Plugin für Erinnerungstöne, App-Sperre (`FLAG_SECURE` und Biometrie), Android-15/16-Alarm- und IME-Abstände, Wiederherstellung der Zurück-Geste nach dem Fortsetzen, atomare Ordnerschreibvorgänge, Prüfung von Automatisierungs-Empfängern, Quick-Add-Aufräumen, paketweise Rechtschreibprüfung und Manifest-Zusammenführung.
- **Browser-WASM & E2EE** — speichert Backups und Einstellungen dauerhaft in WASM-Snapshots, blockiert unverschlüsselte WebDAV-Uploads bei aktiver E2EE, repariert das WebCrypto-BRL1-Entschlüsselungsformular veröffentlichter Seiten, verbessert strukturierte RPC-Fehler und `vault.close`, nutzt lokale Daten in der PWA-Laufzeit und schützt vor fehlerhaftem `wasm-opt < 117`.
- **Desktop-Backend (Rust & Tauri)** — ergänzt den Header `anthropic-version` in `brulion-ai`, härtet das Linux-PTY-Terminal (`TIOCSCTTY`, `SIGHUP`, vollständige Schreibvorgänge), korrigiert Fensterziehen, AppImage-Autostart, `brulion://capture`-Deduplizierung, robuste D-Bus-Erinnerungen, notizbuchbezogene Löschschutz-Speicher, Textextraktion aus PDF-1.5+-Objektströmen, Schutz gegen leere WAV-Dateien und Android-sichere Schlüsselbundpfade.

## 0.46.0 — 12. Dezember 2026

**Neu & Zurück aus 0.38**
- **Einrichtungsassistent & Startbildschirm** — beim ersten Start führt ein 4-Schritte-Assistent durch Sprache, Design und Akzentfarbe, Erinnerungen/Berechtigungen sowie Notizmodus und Notizbuchordner; der Startbildschirm listet zuletzt geöffnete Notizbücher mit Live-Ordnerstatus, Suchen-/Entfernen-Aktionen samt Rückgängig sowie Schnellzugriffen für Nextcloud, GitHub und Import.
- **Ältere Qt-Notizbücher & Nextcloud-Migration** — das Update vom früheren Qt-Brulion übernimmt die Nextcloud-Synchronisierung, stellt bestehende Bilder und PDFs sauber dar (einschließlich `#page=N`-Links), öffnet `.pdf`-, `.canvas`- und `.svg`/`.excalidraw`-Wiki-Links und importiert vorhandene `AI/*.md`-Gespräche.
- **Geheimnisse bleiben außerhalb des Zwischenablageverlaufs** — Wiederherstellungsschlüssel, URI-Link-Schlüssel, Webhook-/Chat-Hook-Tokens und Kopplungscodes werden beim Kopieren als vertraulich markiert (`x-kde-passwordManagerHint` unter Linux, verdeckte Zwischenablage unter macOS, Ausschluss vom Verlauf unter Windows, ausgeblendete Vorschau unter Android).
- **WebView-Wiederherstellung unter Linux** — endet der WebKitGTK-Seitenprozess, lädt Brulion die Ansicht automatisch neu (bis zu dreimal pro Minute) und zeigt einen Hinweis statt eines eingefrorenen Fensters.

**Editor-, Journal- & Desktop-Korrekturen**
- **Getippter Blocktext geht nicht verloren** — Eingaben in einem Block oder in der Zeile für neue Blöcke werden beim Ansichtswechsel per Kürzel (`Ctrl+,`, `Ctrl+J`, `Ctrl+W`, `Ctrl+Tab`), über das Tray-Menü oder Deep-Links gespeichert; ändert ein anderes Programm (Syncthing, Nextcloud, externer Editor) die Seite — oder sogar denselben Block — bleibt dein Text mit einem Hinweis direkt darunter erhalten.
- **Tage, Wochen und Monate ohne leere Dateien** — das Öffnen eines Journaltags ohne Notiz (Zu Tag gehen, Kalender, Gestern / Morgen) sowie von Diese Woche / Dieser Monat zeigt die Vorlage an und schreibt die Datei erst bei der ersten Änderung.
- **Zuverlässige Ereignisse, Suche & Navigation** — Desktop-Ereignisse werden einmalig abonniert (`brulion://`-Links laufen genau einmal ohne doppelte Seiten, Update-Prüfungen wiederholen sich nicht bei jeder Bearbeitung, Fernsteuerungsanfragen gehen nicht verloren); die Suche fokussiert sofort ihr Eingabefeld; Befehlsnavigation läuft einmal; der Erweiterungs-Quelltextdialog zeigt seinen Inhalt sofort; macOS überwacht symbolisch verknüpfte Notizbücher; und die Android-Zurück-Geste schließt das Teilen-Menü.
- **Desktop-Fernsteuerung & echte E2E-Tests** — `brulion-cli app` (`find`, `click`, `type`, `key`, `wait`, `inspect`, `screenshot`) sowie `--size WxH` steuern das laufende Desktop-Fenster mit echten WebKitGTK-PNG-Screenshots unter Linux, abgesichert durch E2E-Tests der echten App auf Linux, macOS, Windows und einem Android-Emulator sowie generierte Rust-zu-TypeScript-RPC-Typen.

## 0.45.1 — 11. Dezember 2026

**Zurück aus 0.38**
- **Journal-Stream** — jeder Tag beginnt direkt mit seinem Datum, dem Heute-/Gestern-Abzeichen, „Als Seite öffnen“ (ein Klick auf das Datum öffnet sie ebenfalls) und seinen Blöcken darunter, mit „N Tage mit Notizen“ und „Zu Tag gehen…“ oben sowie einer dünnen Linie zwischen den Tagen. Schnelleingabe, Wochen-/Monatskarten, Heute-Leiste, Tagesplan/-aufgaben und An diesem Tag verlassen den Stream und bleiben über den Tag-Tab der Seitenleiste, die Statusleiste, die Befehlspalette und „Zu Tag gehen…“ erreichbar.
- **Ein Klick auf einen fehlenden `[[Link]]` erstellt die Seite** — ein Klick auf einen nicht aufgelösten `[[Wiki-Link]]` in Notizen, im Lesemodus, im Journal, in Aufgaben, Lernkarten oder Tabellenzellen prüft zuerst Frontmatter-Aliase und legt sonst eine neue leere Seite an (behält Ordnerpfade bei, nutzt die Journal-Vorlage für Daten und erstellt keine Seiten aus fehlenden Anhängen oder im Dokumentations-Notizbuch).

**Pakete**
- **Android & Nix** — schlankere Android-APKs durch gestripptes `libc++_shared.so` und parallele Per-ABI-Release-Builds; Nix-Flake mit `flake-parts`, `import-tree` und `git-hooks-nix` strukturiert, bei unveränderten Paketen und Modulen.

## 0.45.0 — 11. Dezember 2026

**Zurück aus 0.38**
- **Das Update von Brulion 0.38 behält dein Notizbuch** — der erste Start nach dem Update von der Qt-App, am Computer und auf Android, öffnet dein bisheriges Notizbuch mit den zuletzt geöffneten Notizbüchern, Sprache, Design und Akzentfarbe. Neue Installationen folgen dem hellen oder dunklen Design des Systems.
- **Dokumentmodus** — Notizen mit `brulion: document` öffnen sich als fortlaufender Text mit gewöhnlichen Listen (•, 1.). Der Umschalter über einer Notiz bietet Dokument · Gliederung · Quelltext · Lesen, und der Titel wird nicht als Überschrift wiederholt.
- **Befehlspalette und Tasten** — etwa 25 Befehle sind zurück (Journal von gestern und morgen, zurück und vor, Tabs, umbenennen, in den Papierkorb, Link kopieren, Verlauf, Export, QR-Code, Notizmodus, System-Design, Sprache, Über), ebenso Alt+←/→, Ctrl+W, Ctrl+Tab und F2.
- **Ein Tab beim Navigieren** — eine Ansicht oder Seite zu öffnen ersetzt den aktuellen Tab; Ctrl+T oder Ctrl+Enter im Schnellwechsler öffnet einen neuen.

**Korrekturen**
- **Enter zerstört keinen polnischen Text mehr** — Block teilen, Einrücken und die Eingaberegeln zählten die Cursorposition nach Buchstaben wie ą oder ż und nach Emoji falsch.
- **Berechnungen im Journal** — `calc`-Blöcke, Tabellenformeln und Einbettungen in Journaltagen zeigen wieder ihre Ergebnisse.
- **Rechtschreibprüfung mit echten Wörterbüchern** — die auf dem Computer installierten Hunspell-Wörterbücher statt einer kurzen Wortliste, die richtige Wörter markierte; ohne Wörterbuch arbeitet die Prüfung des Systems.
- **Lernkarten** — `::` in Code, Kommentaren und Formeln ergibt keine Karte mehr, verschachtelte Stapel sind zurück, und beide Seiten zeigen Formatierung und Links.
- **Lesbare Listen** — Aufgaben, Tags, der Kalender und die Seitenleiste zeigen Links und Text statt rohem Markdown.
- **`brulion-cli app`** findet die laufende Desktop-App wieder; das ZIP der Browser-Ausgabe läuft unter jedem Pfad.

## 0.44.2 — 10. Dezember 2026

**Mobile & Gliederung**
- **Kein versehentliches Markieren von Blöcken beim Touch-Scrollen** — beschränkt das zeilenübergreifende Bereichsmarkieren in der Gliederung auf Mauszeiger, sodass Finger- und Stift-Scrollen keine Blöcke mehr markiert oder nach `pointercancel` hängen bleibt; bricht langes Drücken auf dem Aufzählungspunkt bei `pointercancel`, Container-Scrollen oder Bewegung (`> 8 px`) sauber ab; erhöht die Schwelle für bewusstes langes Drücken auf `500 ms`; verhindert, dass der nachfolgende Klick die Auswahl sofort wieder aufhebt oder hineinzoomt; und deaktiviert konkurrierende native Textauswahl während Drag-and-Drop und Blockauswahlmodus.

## 0.44.1 — 10. Dezember 2026

**Korrekturen & Editor**
- **Quelltext-Autospeichern, Lesemodus, eingebettete `query`-Blöcke & reicher Editor** — automatisches Speichern mit Entprellen und Flush beim Modus-/Seitenwechsel im Quelltextmodus (`Ctrl+S`); vollständiges Rendern von Callouts, GFM-Tabellen, Codeblöcken, `query`/`dataview`/`calc`/`mermaid`/`chart`-Blöcken und mehrstufigen Aufgaben im Lesemodus; Live-Auswertung eingebetteter ```` ```query ````-Blöcke in der Gliederung; gestapelte Grenzen bei `\sum`, Inline-Berechnungen `` `= expr` `` und Markdown in Tabellenzellen; keine doppelten Aufgaben-Metadaten neben Chips; einheitliche Wort-/Zeichenzähler in Seitenkopf und Statusleiste; Schutz gegen leere Seitentitel sowie eigene Darstellung unverknüpfter `[[Wiki-Links]]`.
- **Kompakter Desktop-Seitenkopf, Ordner, Kürzel & Layout** — ersetzt die 7-zeilige Desktop-Seitenleiste durch eine kompakte Werkzeugzeile, einklappbare Eigenschaften, gruppiertes `⋯`-Menü und ruhigen Lesemodus; Ordnererstellung und Seitenverschieben (`folder.create` / `page.move`) samt Kontextmenü im Seitenbaum; funktionierende Kürzel (`Ctrl+,`, `Ctrl+/`, `Ctrl+E`, `Ctrl+T`, Titelfokus bei `Ctrl+N`); kein vertikales Verspringen der linken Leiste beim Hover; korrigiertes Skizzen-Werkzeugleisten-/Zoom-Layout; scrollbare Tableiste mit ‹ ›; mehrzeiliges Bearbeiten auf Smartphones und **Bases** in der mobilen Schublade.

**Browser-WASM, Persistenz & Feinschliff**
- **Einstellungspersistenz, Live-Sprachwechsel, Rechtschreibung, Tresor-Reset & WASM-Backups** — Theme und Sprache bleiben beim Neuladen erhalten; Live-Sprachwechsel aktualisiert sofort alle Daten und Beschriftungen (inkl. deutscher `Woche`-Anzeige und `#trainingsplan`-Tag); erweiterte eingebaute EN/PL/DE-Wörterbücher mit Flexion; sauberer Zustands-Reset beim Notizbuchwechsel; sofortige Kalender-/Alarm-Aktualisierung; korrigierte WASM-Erweiterungs-Live-Ansicht; **ZIP herunterladen** und **Browser-Snapshot (JSON)** Export/Import unter Einstellungen → Backups; behobener Import/Export-Absturz; deduplizierte, automatisch verschwindende Toasts; echte Browser-Uhr in `MemFs`; `tasks: ignore` wird nicht als offene Aufgabe gezählt; sowie Korrekturen für Schalter, Tag-Highlights/-Zähler, Sicherheits-PIN-Status, Inspektor, Such-Operator-Chips, Modal-Felder, Segment-Hervorhebungen, Abschneiden in Training/Gewohnheiten/Alle Seiten/Agenten/Kalender und Pluralformen.

## 0.44.0 — 10. Dezember 2026

**Neu**
- **Vollständige Parität bei Editor, Ansichten & Einstellungen** — Outliner-Drag-and-Drop, Sammelaktionen, BlockMenu, Rechtschreibprüfung, WritingDialog, mehrstufige Aufgaben, Autovervollständigung, Vim & FindBar; reiche Inline-Blöcke, interaktive Tabellen/Bases, typisierte Eigenschaften & Medienkacheln; `ScanView`, Stift-/Textmarker-`DrawingBoard`, `<canvas>`-`PdfViewer`, Code-Modus mit PTY & Git-Hunk-Staging, Canvas-Mehrfachauswahl/Ausrichten/PNG+SVG-Export sowie vereinheitlichte Kartenmenüs und Einstellungen mit Themen, Layout & Tastenkürzeln (keine unangebundenen Kern-Crates).
- **Erinnerungen, CalDAV, Produktivität, Sync/Backups & Import/Export** — Desktop-Erinnerungsplaner & vollständige **Einstellungen → Erinnerungen**; Tages-/Wochenansichten im Kalender, Multi-Konto-CalDAV (CRUD/RSVP) & VALARM-Planung; dauerhafte Aufgabenfilter/-abfragen/Zeiterfassung, Gewohnheiten-Kalender/Heatmap, Lernkarten-FSRS-Optimierer/Antwort-Eingabe/Statistik & eigene **Trainingsbuch**-Ansicht; Hintergrund-Sync-/Backup-Zeitpläne, Löschschutz, 3-Wege-Merge, System-Schlüsselbunde, Git-Assistenten, Cloud-Import, PDF-/BRL1-Export, Remote-Veröffentlichung, QR-Scanner & Web Clipper.
- **Lokales LLM (GGUF), Streaming-KI-Werkzeuge, Remote-ACP, Whisper & Automatisierungen** — lokale GGUF-Inferenz auf dem Gerät, Streaming-KI-Chat mit Notizbuch-Werkzeugen & Berichten, Remote-ACP-Agentenfreigabe, lokale semantische E5-Suche, Whisper-Diktat & Medienplayer; reaktive Notizbuch-Automatisierungen, Benutzermakros, Erweiterungs-UI-Slots, MCP-Server-Supervisor & Chat-Hooks-Server.

**Plattformen, PWA & Pakete**
- **Volle Android- & Desktop-Plattformparität** — Android-Startbildschirm-Widgets, Share Target, Schnelleinstellungen-Kacheln, Quick Add, Biometrie, SAF-Speicher & Hintergrunddienste; Desktop-CLI-IPC-Server, Schnellerfassung, Tray-Kalender-Popup, abkoppelbare Seitenfenster, globale Timer-/Update-Banner, Ereignisprotokoll-Ansicht & Einführungsassistent.
- **WASM-PWA, Browser-Funktionsparität & Tauri-v2-Paketmanifeste** — installierbare Browser-PWA (`manifest.webmanifest`, Offline-`sw.js`, PNG-Symbole, Installations-/Update-Banner, Statusleisten-Pille & PWA-Karte unter **Einstellungen → Anwendung**); WebDAV-/Nextcloud-Sync im Browser mit CORS-Hinweisen, direkter KI-Chat (OpenAI/Ollama/Anthropic), GitHub/CalDAV, Web-Crypto-`BRL1`-Veröffentlichung, hybride semantische Suche, lokale Automatisierungen, PDF-Anmerkungen & Web-Benachrichtigungen; alle 6 Store-Manifeste (Flathub, F-Droid, Homebrew, AUR, Winget, Inno Setup) auf Tauri v2 aktualisiert.

## 0.43.0 — 9. Dezember 2026

**Neu**
- **Verlustfreie Obsidian-Tresor-Parität & einheitliche RPC-Shell (133 Methoden)** — verlustfreies direktes Öffnen, Importieren und Round-Trip-Exportieren als `obsidian-zip` (erhält `.canvas`, `.base`, `.excalidraw`, `.obsidian/*.json` und `snippets/*.css` samt Pfad-Umschreibung beim Verschieben); vollständiges Obsidian Flavored Markdown (Bildabmessungen, alle 13 klappbaren Callout-Familien, Fußnoten, KaTeX-Mathematik, 15 reine Rust-Mermaid-Diagrammtypen, Lightbox, `cssclasses`, 6-Farben-Markierungen); **Obsidian Bases** (Tabelle/Board/Karten/Liste/Kalender), **JSON Canvas 1.0**-Editor & SVG-Export, **PDF-Tab**, **Web-Viewer** mit Clipper, typisierte **YAML-Eigenschaften** & **Alle Eigenschaften**, Obsidian-Suchoperatoren & **Suche erklären**, Suchen & Ersetzen in der Datei, **Notizen-Komponist** (Zusammenführen/Auslagern), **Folien**, **Audio-Rekorder**, **Visueller Tabellen-Editor**, klickbare Gliederung / Fußnoten / Unverknüpfte Erwähnungen / Ausgehende Links / Lokaler Graph im Inspektor, erweiterter **Globaler Graph**, **Lesezeichen**, **Einzigartige/Zufällige Notiz**, Live-**CSS-Snippets**, **Eigene Tastenkürzel**, **Arbeitsbereiche**, **Gestapelte Tabs**, Teilen rechts/unten, Live-Wortzähler in der Statusleiste und **Eingeschränkter Modus** (133 JSON-RPC-Methoden und 19 Ansichten auf Desktop, Android und Web-WASM).
- **Reine Rust-WebAssembly-Plugin-Laufzeit (`wasmi`) & alle 4 integrierten Plugins als WASM** — neues `brulion-wasm-plugins`-Crate über `wasmi` mit JSON-over-Memory-ABI v1, Fuel-/Speicher-Sandboxing, interaktivem `ask`/`choose`/`form`/`ai`-Suspend/Resume, Plugin-Notizen im Spezialordner (`Erweiterungen/`, `Plugins/`, `Wtyczki/` mit eingebetteten `wasm+gzip`-Blöcken oder begleitenden `.wasm`-Dateien), Rust-Gast-SDK (`plugins/brulion-plugin-sdk`) sowie Portierung aller vier integrierten Plugins (**Gewohnheiten**, **Trainingsbuch**, **Lernkarten**, **KI-Assistent**) nach `wasm32-unknown-unknown` — identisch auf Desktop, Android, `brulion-cli` (inkl. neuer Befehle `wasm list`, `wasm pack`, `wasm check`, `wasm run` — insgesamt 187 Befehle) und im Browser-WASM neben Luau.
- **Notizbücher erstellen/löschen & eingebettete Offline-Dokumentation** — Erstellen und sicheres Löschen mehrerer Notizbücher (`vault.delete`, mit Schutz zwischen Aus-Liste-Entfernen und Ordner-Löschen auf Desktop/Android sowie Browser-Speicher-Löschung & Multi-Vault-Snapshots in Web-WASM), DEFLATE-komprimierte Offline-Dokumentation (`docs/guide/de`, `en`, `pl`, 35 Seiten pro Sprache) über Tresor-Wechsler, Seitenleiste, mobile Schublade, Einstellungen, Befehlspalette und `Ctrl+Shift+B`, sowie verbesserte `#heading`/`^block`-Wikilink-Auflösung.

**Pakete & mobile Korrekturen**
- **Schlanke Android-APKs pro ABI & komprimierte integrierte Ressourcen** — aufgeteilte signierte Android-Sideload-APKs für `arm64-v8a` und `armeabi-v7a` mit DEFLATE-komprimierten `.so`-Bibliotheken und `lld --icf=safe` neben dem universellen 4-ABI-Google-Play-`.aab` (16-KB-Seitenausrichtung) sowie DEFLATE-Kompression eingebetteter Erweiterungsquellen und Datenkataloge zur Bauzeit mit bedarfsgerechtem Entpacken.
- **Stabile Android-15/16-IME-Ansicht & Korrekturen für mobile Einstellungen / Sync** — verhindert visuelles Viewport-Verschieben und leere Bereiche beim Öffnen der Bildschirmtastatur unter Chromium M139+ (`AndroidInsetsObserver` + `interactive-widget=resizes-content`), verhindert falsches Umschalten ins Querformat beim Tippen, scrollt aktive Formularfelder (auch in Einstellungen) in den sichtbaren Bereich, behebt horizontales Abschneiden von Schaltflächen und Pfaden in mobilen Einstellungen und verbessert Kontrast sowie Lokalisierung unter **Einstellungen → Synchronisation**.

## 0.42.3 — 8. Dezember 2026

**Android & Touch-UX**
- **Nativer Android-Zurück-Gestus, Edge-to-Edge-IME-Docking, Querformat-Mobilmodus & `fontScale`** — neuer `AndroidBackHandler` (`OnBackPressedCallback`) mit priorisiertem Schließen (Popover → Modal → Schublade/Inspektor → Editorfokus → Verlauf → Beenden) und `AndroidInsetsObserver`, damit `MobileKeyboardBar` auf Android 15/16 sauber über der Tastatur andockt; Smartphones im Querformat bleiben in der mobilen Oberfläche statt auf ein 3-Spalten-Desktop-Layout umzuschalten, und die Typografie skaliert über `rem`-Tokens mit dem System-`fontScale`.
- **Touch-Bottom-Sheets & Befehlspalette** — Modellauswahl in **Agenten**, Seitenaktionsmenü sowie `/`- / `[[`- / `#`- / Datumsmenüs öffnen sich mobil als vollbreite Panels über `MobileKeyboardBar` oder der unteren Leiste; **Befehlspalette** und **Schnellwechsel** bieten ein antippbares `×` statt `Esc` ohne Desktop-Tastenkürzel.
- **Verschlankte mobile `Agenten` & aufgeräumte `MobileChrome`** — reduziert die mobile Kopfzeile von **Agenten** von 7 auf 2 kompakte Zeilen samt Bottom-Sheet **Threads & Geräte**; Haupt-Tabs zeigen keinen überflüssigen `←`-Pfeil mehr, auf Unterseiten ersetzt `←` den Avatar, der Inspektor-Button wandert konflikt­frei in die obere Leiste mit `role="dialog"` und `×`, die Sync-Schaltfläche führt direkt zu **Einstellungen → Synchronisation**, und doppelte H1-Titel werden ausgeblendet.

**Korrekturen & Alltagsansichten**
- **Outliner-Einrückung, schnelle `⏰`-Erinnerungen, Suche, Kalender, Erweiterungen/Tags/Tresore & Graph/Canvas** — reservierter linker Klapp-Slot sorgt auf Mobilgeräten und Desktop für klare Einrückung untergeordneter Blöcke; leerer `Heute`-Button im leeren Tagebuch entfernt; schnelle `⏰`-Presets (`09:00`, `14:00`, `18:00`, `+1 Std.`, eigene Uhrzeit) und `Ohne Termin` in **Aufgaben**; zuletzt geöffnete Seiten & beliebte Tags in **Suche**; lesbare Tagesüberschrift und Monats-Wischgeste im **Kalender**; korrigierte mobile Layouts in **Erweiterungen**, **Tags** und **Tresoren**; einklappbare Filter/Werkzeuge in **Graph**/**Canvas**; verbesserte Leerzustände in **Gewohnheiten**/**Lernkarten** sowie korrigierte Pluralformen.

## 0.42.2 — 8. Dezember 2026

**Neu**
- **Dynamisches Hinzufügen von Blöcken im Logseq-Stil** — ersetzt das untere Eingabeformular auf Notizseiten durch einen Inline-Ghost-Block (`Block hinzufügen…` / `Zum Schreiben klicken…`) und eine anklickbare Leerfläche unter dem Inhalt (auch unter jedem Tag im Tagebuch); flüssiges Weiterschreiben per `Enter`, Einrücken mit `Tab`/`Shift+Tab`, Inline-Aufgaben mit `Ctrl+Enter`, Ausrücken/Zusammenführen mit `Backspace`, Navigation mit `ArrowUp`/`ArrowDown`, Sprung aus dem Seitentitel per `Enter`, automatisches Entfernen leerer Blöcke beim Verlassen und `[[`/`#`/`/`-Autovervollständigung.

**Korrekturen**
- **Linux-Luau-Erweiterungen & AppImage unter glibc 2.41+** — setzt `LC_NUMERIC=C` vor der GTK-Initialisierung, sodass integrierte Luau-Erweiterungen (`silownia.luau`, `asystent.luau`) auf polnischen und deutschen Systemen ohne `Malformed number`-Fehler laden; ersetzt das alte `AppRun.wrapped`-Binary durch einen portablen Bash-Starter gegen `SIGSEGV` auf glibc 2.41–2.44+ (NixOS, Arch, Fedora).
- **Inspektor, Einstellungen, Seitenleiste, Agenten, Tagebuch & Suche** — dynamische lokalisierte Wochenleiste im Inspektor (`Tag`), echte App-Version unter **Einstellungen → Über**, scrollbare linke Leiste mit fixierter Fußgruppe (kein Abschneiden von **Einstellungen** bei 800 px), Startkarte bei **Agenten** mit `+ Neuer Thread in Notizen` / `+ Neuer Thread im Projekt` (Desktop & Smartphone), eingeklappte leere Tagesübersicht und einzeilige Segment-Tabs.
- **Android 16 (Edge-to-Edge, Suche & Standard-Notizbuch)** — native `WindowInsets` (`statusBars | displayCutout` und `navigationBars`) werden als `--brulion-safe-top`/`--brulion-safe-bottom` an CSS übergeben, doppeltes WebView-Lösch-`×` in der Suche ausgeblendet und neue private Android-Installationen standardmäßig `Brulion` (`B`) benannt (bestehende `vault`-Ordner bleiben beim Update erhalten).

## 0.42.1 — 8. Dezember 2026

**Android & Mobiles Redesign**
- **Von v0.38.3 inspirierte mobile Oberfläche** — nahtlose `--brulion-bg`-Titelleiste mit rundem korallenfarbenem Notizbuch-Avatar, kontextuellem `←`-Zurück-Button, `Ordner > Seite`-Breadcrumb, aufgeräumtem Benachrichtigungs-Badge, `⋮`-Überlaufmenü, gruppierter Seitenleiste mit einklappbarem Ordnerbaum und schwebender 4-Tab-Pille mit Scroll-Ausblendung.
- **Tagebuch & Notiz sofort im Blick** — kompakte Schnellerfassungs-Pille mit rundem korallenfarbenem `+`, einzeilige periodische Chips, zweizeiliger Tageskopf (`Heute · Montag` + Literata-Datum) und standardmäßig eingeklappte Tagesübersicht auf Smartphones; Seitenaktionen in einer kompakten oberen Tag-/Stern-/`···`-Zeile mit einklappbaren Eigenschaften und korallenfarbenem Punkt am aktiven Block.
- **Monochrome Tastatur-Werkzeugleiste** — kompakte 44-px-`BrulionIcon`-Symbolleiste (Einzug, hoch/runter, Aufgabe, Link, Tag, `/`, Datum, Erinnerung, Rückgängig/Wiederholen, Tastatur ausblenden) mit zuverlässiger Fokuserkennung, die Nicht-Notiz-Eingabefelder wie Agenten nicht verdeckt.
- **Native Android-Systemleisten & WebView-Ergonomie** — neuer `set_system_bars`-Befehl in `brulion-android` synchronisiert Kontrast von Status-/Navigationsleiste und Hintergrundfarbe bei `Nocny 2` ↔ `Papier 2`, blendet WebView-Scrollbalken und Overscroll-Glow aus, verhindert weißes Aufblitzen beim Start und aktiviert Edge-to-Edge.

**Korrekturen**
- **Mobile Ansichten (Einstellungen, Aufgaben, Suche, Kalender & Agenten)** — zweispaltigen CSS-Fehler in den mobilen Einstellungen behoben (sauberes 1-Spalten-Layout mit 2-spaltigen Designkarten), rote Wisch-Ecken und doppelte Titel bei Aufgaben entfernt, Lösch-`×` und proportionalen Modusumschalter in der Suche ergänzt, farbige Kalender-Punkte eingeführt sowie Überlauf und Eingabeabstand bei Agenten korrigiert.

## 0.42.0 — 8. Dezember 2026

**Neu & Redesign**
- **Randloses Nocny 2 & alle 226 ursprünglichen Brulion-SVG-Icons** — seitliche Randlinien sind standardmäßig für eine ruhige Schreibfläche ausgeblendet (umschaltbar unter **Einstellungen → Erscheinungsbild**), alle 226 originalen `assets/icons/*.svg`-Icons wurden über `<BrulionIcon />` wiederhergestellt, ergänzt um die einklappbare Tagesübersicht (Daily Brief), die schwebende Auswahl-Werkzeugleiste (`B`, `I`, `Code`, `[[Link]]`, `Verschlüsseln`, `Kommentar`, `KI fragen`), `[[Link]]`-Hover-Vorschauen, sauberere `→`-Lernkarten, dezente `^blockId`-Marker und `← Von: ...`-Zurücknavigation.
- **Natives App-Gefühl (keine Browser-Klick-/Fokus-Rechtecke)** — entfernt Browser-Tipphighlights, Maus-/Touch-Fokusrahmen, versehentliche Textauswahl auf Bedienelementen, Overscroll-Bounce sowie Webview-`F5`/`Ctrl+R`/Kontextmenüs bei voller Tastaturnavigation (`:focus-visible`) und Textauswahl in Notizen, Chat, Diffs und Terminal.
- **Vereinheitlichter Modus Agenten + Code (T3-Code-Layout)** — fasst **Agenten** und **Code** mit einklappbarer Seitenleiste und `Agenten ▾`-Wechsler zusammen (nie zwei konkurrierende Seitenleisten), mit den Abschnitten **Notizen / Projekte / Geräte (Tailscale)**, `5 Std.`/`7 T.`-Nutzungsleiste, durchsuchbarer Modellauswahl nach Anbieter, Live-Plan-Checkliste mit Fortschrittsbalken, Inline-Freigabekarten mit `1 / 2 / 3`-Kürzeln sowie einblendbarem **Änderungen (Diff)**-Panel und **Terminal**-Dock.
- **Einstellungssuche & Status-Pills, Graph Cockpit & mobiles UX** — mehrsprachige (`PL`/`EN`/`DE`) Suche in den Einstellungen mit gruppierter Navigation und Status-Pills, interaktives **Graph Cockpit** (Pan/Zoom/Filter/Ziehen + Live-Seitenvorschau), Aufgabendetail-Inspektor und mobile Wischgesten, Deduplizierung von Aufgaben/Erinnerungen am selben Tag im Kalender, aufklappbare Suchtreffer (`N Notizen · M Treffer`) und eine mobile Bearbeitungsleiste über der Tastatur.
- **Schnellerer Start (<500 kB Code-Splitting), visuelle PDF-Vorschau & Fitness-Schnellzugriff** — Lazy-Loading verkleinert das Haupt-JS-Bundle von `892 kB` auf `312 kB`, ergänzt eine visuelle PDF-Seitenvorschau synchron zu Gliederung und Anmerkungen sowie direkten **Fitness (`silownia.luau`)**-Schnellzugriff mit dem originalen `dumbbell`-Icon in Befehlspalette und Erweiterungen.

## 0.41.0 — 8. Dezember 2026

**Neu**
- **Vollständige Funktionsparität vor dem Rust-Neubau auf reinem Rust + Tauri v2 + React/Vite/WASM** — alle übrigen Subsysteme sind Ende-zu-Ende in `brulion-app-shell` (104 typisierte RPCs für Desktop, Android und WASM), im nativen Tauri-v2-Backend (83 Befehle) und in der Nocny-2-React-Oberfläche angebunden.
- **Ende-zu-Ende-verschlüsselte Synchronisation, `.mdenc` / Inline-Verschlüsselung & App-Sperre** — AES-SIV + 64-KiB-AES-256-GCM-Sync (`brulion-sync`), Obsidian-Meld-Encrypt-kompatible `.mdenc`-Notizen & Inline-Verschlüsselung ``%%🔐...🔐%%`` (`brulion-encryption`) sowie kryptografische PBKDF2-SHA512-App-Sperre mit automatischer Sperre und Fehlversuchs-Backoff (`brulion-applock`).
- **Interaktive Blöcke, Lesemodus & Editor-Funktionen** — Live-Blöcke für `calc`, `dataview`, `mermaid` und `chart`, 3-Stufen-Modus (Gliederung / Quelltext / Lesemodus), geteilte Ansicht (Split View), `/`-Befehlsmenü mit natürlicher Datums-/Erinnerungs-/Alarmerkennung (`brulion-dates`), Vim-Modus (`brulion-vim`), verschachtelte Kommentare (`brulion-comments`), Seiten-Icons/-Cover, Live-`theme::`-Seiten sowie SVG-Zeichenbrett + Excalidraw-Import (`brulion-drawing`).
- **Notizbuch-Verwaltung, 19-Format-Import, 12-Format-Export & geschützte Websites** — Papierkorb & Wiederherstellung, Versionsverlauf mit Diff & Rollback, Aufräumen, periodische Wochen-/Monatsnotizen, Vorlagen, Seiten- & Notizbuchstatistiken, mehrteiliges SVG-QR-Teilen (`brulion-qr`), 19 native Importer, 12 Exporter (inkl. `paper-html`) und passwortgeschützte statische Websites (`brulion-publish`).
- **Sandboxed-Luau-Erweiterungs-VM & Trainingsbuch** — echte `brulion-extensions`-Luau-Engine für das integrierte Trainingsbuch (`silownia.luau` + Offline-Übungslexikon), Gewohnheiten (`nawyki.luau`), Lernkarten (`fiszki.luau`), Assistent (`asystent.luau`) und eigene Erweiterungen mit deklarativem View-Renderer und interaktiver Luau-Konsole.
- **GitHub/GitLab/Codeberg-Sync, CalDAV, Syncthing & Automatisierung** — Repository-Sync (`brulion-github`), CalDAV-Kalenderabonnements & bidirektionale VTODO-Aufgaben (`brulion-caldav`), Syncthing-Status & `.stignore`-Helfer, geplante KI-Gespräche (`brulion-schedule`) und lokale Webhook-Automatisierung (`brulion-webhook`).
- **Code-Modus, echte ACP-Coding-Agenten, PDF/Medien/Dokumentenscan & semantische Suche** — lokales Git (`brulion-gitcli`), Dateibrowser & ANSI-Terminal (`brulion-term`), lokale stdio-ACP-Agenten (`brulion-acp`) mit Tool-Freigabekarten, Token-/Kostenstatistik (`brulion-agentusage`), Abo-Limits (`brulion-agentlimits`), flüchtige Secret-Drop-Karten (`brulion-secretdrop`), Tailscale-Kopplung (`brulion-tailscale`), PDF-Gliederung & Anmerkungen (`brulion-pdfoutline`), `#t=`-Zeitstempel & Transkripte (`brulion-media`), SSRF-geschützte Web-Bilder (`brulion-webpicture`), mehrseitiger JPEG-Scan als PDF (`brulion-docscan`) und lokale hybride semantische Suche (`brulion-semantic`).

## 0.40.0 — 7. Dezember 2026

**Änderungen**
- **100 % reines Rust + Tauri v2 + React/Vite/WASM (kein C++/Qt)** — der gesamte bisherige C++-, Qt-6-, QML-, CMake-, Emscripten- und `brulion-bridge`-Code (`-1,84 Mio.` Zeilen) wurde entfernt; `packages.brulion` unter NixOS baut nun die Tauri-v2-Desktop-App neben dem reinen Rust-`brulion-cli`, und `services.brulion-web` liefert das Rust+WASM-Paket aus.
- **Echte Nextcloud-/WebDAV- & Ordner-Synchronisation** — bidirektionaler Drei-Wege-Merge und Konflikterkennung über `brulion-sync` auf Desktop und Android (`rustls-tls`) mit geschützter `0600`-Speicherung der Zugangsdaten, Verbindungstest und Konfigurationsbereich unter **Einstellungen → Synchronisation**.
- **Echte KI-Anbieter (Anthropic & OpenAI-kompatibel)** — Live-Antworten in **Agenten** über `brulion-ai` für die Anthropic Messages API sowie OpenAI-kompatible Endpunkte (OpenAI, OpenRouter, Ollama) mit begrenztem Kontext der aktiven Seite, geschütztem API-Schlüssel, Verbindungstest und **Einstellungen → KI**.
- **Native Tauri-v2- & Android-Integration** — dauerhafte Speicherung von Design-, Sprach- und Tray-Einstellungen über Neustarts hinweg; lokalisiertes Willkommens-Tagebuch für neue Notizbücher; nativer Desktop-Ordnerdialog, externes Öffnen von Links, echte Bildvorschauen aus dem Notizbuch, sauberes Beenden aus dem Tray sowie Android-Berechtigungen und native Erinnerungs-/Alarmplanung mit direktem Öffnen der Notiz.

**Korrekturen**
- **Re-entrant RPC in Rust+WASM** — die globalen Bridge-Closures von `brulion-wasm` wurden von `FnMut` auf `Fn` umgestellt, damit Event-Listener (wie `vault.changed`) keine Rekursionsfehler mehr im Browser auslösen; ergänzt durch eine Playwright-E2E-Testsuite für Desktop und Mobilgeräte.

## 0.39.1 — 7. Dezember 2026

**Korrekturen**
- **Erststart (Android & Desktop)** — Tauri v2 öffnet oder erstellt das Standard-Notizbuch (`~/Brulion` auf dem Desktop; `/storage/emulated/0/Brulion` wenn beschreibbar oder `<app_data>/vault` auf Android) bei Neuinstallationen und fehlendem `lastVault` automatisch, statt mit `vault_not_open` abzubrechen.
- **Lesbare RPC-Fehler & Wiederherstellung** — `{ code, message }`-Ablehnungen aus Tauri werden als `RpcCallError` normalisiert (nie mehr `[object Object]`), ein Start ohne geöffnetes Notizbuch öffnet sauber den Notizbuch-Wechsler, und die Fehleransicht bietet einen „Erneut versuchen“-Knopf.
- **Safe-Area-Abstand oben für Android 15/16 (Edge-to-Edge)** — mobile Titelleiste, Schubladen und Benachrichtigungen berücksichtigen `env(safe-area-inset-top)`, sodass keine Elemente unter der System-Statusleiste liegen.
- **Notizbuch-Pfade & Kalenderbereich** — `~`-Pfade werden im Tauri-Backend aufgelöst, Pfadvorschläge für neue Notizbücher folgen dem übergeordneten Ordner des aktiven Notizbuchs und der Kalender lädt dynamisch den aktuellen Monat.

## 0.39.0 — 7. Dezember 2026

**Änderungen**
- **Reiner Rust-Kern & einheitliche Shell (`brulion-app-shell`)** — 117 reine Rust-Crates übernehmen Notizbuch-Parsing, Indexierung, Volltextsuche (FTS), Gliederungs- und Dokument-Editor, Aufgaben, Kalender, Erinnerungen, Rechnungen und Formeln, Dataview/Bases, Lernkarten (FSRS), Gewohnheiten, Canvas, Synchronisation (Nextcloud/WebDAV, GitHub, CalDAV), verschlüsselte Notizen, App-Sperre, Luau-Erweiterungen sowie Import und Export in 12 Formaten.
- **Tauri-v2-Desktop- & Android-Shells + Nocny-2-React/Vite-Oberfläche** — native plattformübergreifende Pakete für Linux x86_64 & aarch64 (`.AppImage`, `.deb`, `.rpm`), Windows x86_64 (NSIS-`.exe`, `.msi`, portables `.zip`), macOS Apple Silicon (`.dmg`) und Android (universelles `.apk` + Play-`.aab`) mit nativem System-Tray, Dateiüberwachung, exakten Alarmen und vollständiger Lokalisierung auf Deutsch, Englisch und Polnisch.
- **Eigenständige Rust+WASM-Browser-Edition (`brulion-wasm`)** — läuft direkt in jedem modernen Browser mit IndexedDB-/localStorage-Speicherung, live auf GitHub Pages veröffentlicht und als `brulion-web-wasm-0.39.0.zip` zum Selbsthosten herunterladbar.
- **Eigenständiges `brulion-cli` in reinem Rust (183 Befehle)** — eigenständige Binärdateien ohne Qt für Linux x86_64/aarch64, Windows x86_64 und macOS arm64, einschließlich vollständiger MCP-/ACP-Remote-Server, OAuth 2.1, Hooks und NixOS-Flake-Unterstützung (`brulion-cli` / `brulion-tauri`).

**Hinweis**
- Erste offizielle Veröffentlichung auf Basis von Rust, Tauri v2 und der React/Vite/WASM-Oberfläche; `v*`-Tags bauen und veröffentlichen Releases ab jetzt über `.github/workflows/tauri-release.yml`, während der bisherige Qt-6.12-Workflow als manueller Rückfallweg erhalten bleibt.

## 0.38.3 — 6. Dezember 2026

**Änderungen**
- **Agenten** — eine Runde, die nach ihrem Ende Arbeit im Hintergrund laufen lässt, sagt das unter ihrer Antwort („Claude Code wartet auf 2 Aufgaben, die im Hintergrund laufen, und geht weiter, wenn sie enden.“); endet solche Arbeit, geht der Agent von selbst weiter, und der Thread zeigt diese Runde als laufend („Arbeitet seit …“, Stopp) mit seiner Antwort wie jede Runde.

**Korrekturen**
- Eine Zelle mit escapeter Pipe (`\|`) zerstört die Tabelle nicht mehr: der Block bleibt in jedem Leser eine Tabelle, so wie markdown-it sie liest.
- Der Pfad eines Ordners in einem GitHub-Notizbuch wird Segment für Segment abgeschnitten: die Leerzeichen um den Ordnersnamen bleiben, und ein Pfad zweimal gelesen ändert nichts.

**Hinweis**
- Der Umzug nach Rust geht weiter, ohne dass in der App etwas geändert wird: Notizbuch, Suche, Rechnungen, Sync und die Logik des Code-Modus werden Crate für Crate portiert, jedes gegen das C++ getestet, das es ersetzt.

## 0.38.2 — 6. Dezember 2026

**Änderungen**
- **Wartung** — in der App ändert sich nichts: das Wischen über eine Aufgabe auf dem Telefon („Morgen“, „Löschen“) wird auch auf einem ausgelasteten Rechner zuverlässig getestet, und die Test-Builds für Windows und Linux bekommen mehr Zeit.

## 0.38.1 — 6. Dezember 2026

**Änderungen**
- **Agenten** — eine entstehende Antwort ohne leeren Aufzählungspunkt und ohne bloße Überschrift; der eingeschaltete Änderungen-Knopf ohne roten Rahmen; eine Runde ohne Änderungen lässt das Änderungen-Panel eingeklappt; beschriftete Terminal-Werkzeuge; größere Zeilennummern in Diffs, „Gedanken“ und die Frage eines neuen Threads.
- **Kalender** — eine Aufgabe und ihre Erinnerung am selben Tag sind ein Eintrag mit Glocke; volle Wochen bekommen mehr Platz; volle Titel beim Überfahren.
- **Notizen** — Linkvorschläge unter dem Cursor, außer das Fenster hat darunter keinen Platz; Suchtreffer in Bernstein; ein kräftigerer Einklapp-Pfeil; die Zahl der Leiste an der Ecke ihres Symbols; Liniensymbole für die Design-Befehle; Darstellung beginnt mit Design und Textgröße.
- **Telefon** — ein dunklerer Hintergrund hinter der Schublade, luftigere Zeilen.

## 0.38.0 — 5. Dezember 2026

**Änderungen**
- **Agenten** — in einem blinden UX-Vergleich mit T3 Code und Obsidian gemessen, sieben Runden: ein ruhiger neuer Thread, eine Spalte der Orte neben der Thread-Liste, ein Thread, der oben beginnt, mit der Freigabekarte unter dem Schritt, der auf dich wartet („Wartet auf dich“, „Schreibt die Antwort…“), „Wartet auf Freigabe“ in der Liste, der Diff der Runde erst nach deren Ende, Öffnen in… im eigenen Menü, Commit während einer Runde zurückhaltend, Stopp mit seiner Taste.
- **Änderungen-Panel und Terminal** — Diffs in Syntaxfarben; „Keine Änderungen in dieser Runde“ zeigt, was noch nicht committet ist; das Terminal behält seine Höhe, hat eine Maximieren-Taste, beschriftete Werkzeuge und lesbare Farben und klappt in einem niedrigen Fenster das Änderungen-Panel ein.
- **Designs** — Einstellungen → Darstellung zeigt System, Hell und Dunkel als Vorschau; ein Design-Befehl in der Palette zeigt den Wechsel vor Enter.
- **Suche und Einklappen** — lesbare Treffer auf bernsteinfarbener Markierung, der Ordner neben dem Titel eines Treffers, beschriftete Suchoptionen mit „1 von 4“ an eigenem Platz, Einklapp-Pfeile ohne Überfahren und „N verborgen“ an einem eingeklappten Block.
- **Kalender** — Einträge in zwei Zeilen, „+N weitere“ und „Demnächst“ an einem leeren Tag.
- **Leichter zu lesen** — größerer Nebentext, gedämpfter Text mit mindestens 4,5:1 Kontrast, der Fokus-Tooltip nicht mehr über der Seitenleiste, keine Rechtschreibmarken auf Tastennamen, Einstellungen ohne Seitenbaum.
- **Telefon** — die Schublade als eine flache Liste mit großen Zeilen; ein Cursor, der nie verschwindet.
- **Rust** — jeder Build linkt Rust und rechnet SHA-2 darin; Markdown, der Index, Canvases, Dataview, Datenbankansichten, Erinnerungen, Anhänge und die Sync-Engine sind portiert und geprüft, von der App noch nicht benutzt.

## 0.37.0 — 4. Dezember 2026

**Änderungen**
- **Ein Agenten-Thread, dem man folgen kann** — während der Agent arbeitet, zeigt ein Block über seiner Antwort live die Arbeitszeit, seinen Plan als Checkliste und den laufenden Tool-Aufruf (die fertigen eingeklappt); danach bleibt eine leise Zeile „Arbeitszeit: N s“. Tool-Aufrufe sind standardmäßig in eine Zusammenfassungszeile eingeklappt. Esc hält den Agenten an.
- **Freigaben in Worten** — die Karte nennt den Befehl und seine Beschreibung, das rohe JSON unter Details; antworten mit 1…9, Enter oder Esc.
- **Gut lesbare Antworten** — in Inter, Codeblöcke mit Kopieren und Syntaxfarben (auch während die Antwort eintrifft), eingefärbte Diff-Zeilen, lange Zeilen seitlich scrollbar, Tabellen mit Linien, Dateipfade als Links.
- **Der Rahmen des Code-Modus** — die Änderungen-Leiste neben dem Thread, nie darüber, aktualisiert während eines Zugs; Agenten öffnet den letzten Thread oder einen neuen in deinem Projekt; Thread-Zeilen mit ihrem Alter; der Cursor des Terminals bleibt sichtbar, und das mit Strg+J geöffnete Terminal übernimmt die Tastatur; die Benachrichtigung eines Agenten-Threads öffnet ihn im Code-Modus.
- **Agenten mit deinen Notizen** — die Gespräche des KI-Chats stehen in Agenten unter Notizen.
- **Tastatur** — die Befehlspalette versteht polnische und deutsche Wörter, stellt starke Treffer nach vorn und behält die Tastatur beim Start; Neue Seite aus der Palette legt „Unbenannt“ mit markiertem Titel an; Strg+J setzt den Cursor ans Ende von heute; Strg+/ zeigt die Tastenkürzel.
- **Farbschema** — standardmäßig das des Systems (dunkel, wenn das System keines nennt); ein Sonne/Mond-Knopf in der Leiste wechselt es mit einer Überblendung.
- **Suche und Editor** — Ergebnisse zeigen Tabellen als Zellen, heben die Wörter hervor, sagen „+N weitere in dieser Notiz“ und öffnen sich mit der Suchleiste; der Cursor landet nie hinter einer abschließenden `^id`; Rechtschreibung standardmäßig nur im bearbeiteten Block unterstrichen (Einstellungen → Editor → „Auf der ganzen Seite unterstreichen“), gar nicht in einer Notiz, deren Sprache kein Wörterbuch hat; keine Beschriftungen in Großbuchstaben.
- **Einstellungen → KI** — claude.ai und ChatGPT, KI-Agenten und das Modell auf dem Gerät haben einen eigenen Tab. Der Schnellnotiz-Knopf ist aus der oberen Leiste und der Pille am Telefon verschwunden (die Schnellnotiz bleibt in der Palette, unter Strg+Umschalt+N, im Launcher und im Tray).
- **Erweiterungen** — die Luau-API heißt jetzt `brulion`; `b` bleibt als alter Name und funktioniert weiter, neuer Code schreibt `brulion`. `brulion.app.settings()` hat kein `captureButton` mehr.

## 0.36.8 — 3. Dezember 2026

**Änderungen**
- **Ein Coding-Thread wie in T3 Code** (neues Aussehen) — der Kopfbereich zeigt *Projekt / Thread* mit einem ⋯-Menü (umbenennen, suchen, Nebenfrage, als Seite öffnen); Gespräch und Nachrichtenfeld teilen sich eine Spalte in der Mitte, die Antworten des Agenten als schlichter Text; das Nachrichtenfeld ist eine Karte mit der Wahl, wer antwortet und mit welchem Modell (links die Agenten, rechts ihre Modelle mit einer Suche, die Modelle von OpenCode nach Anbieter gruppiert), den Freigaben, den Optionen des Agenten, einem Bild, dem Diktieren und dem runden Senden-Knopf; darunter, wo der Agent arbeitet, und der Branch.

## 0.36.7 — 3. Dezember 2026

**Änderungen**
- **Wieder von Qt gezeichnet** — Atrament, Brulions eigener Renderer, ist pausiert: die Ansichten werden wie vor 0.36.0 gezeichnet, und seine Schalter (Einstellungen → Editor, Einstellungen → Code-Modus) sind weg.
- **Agenten im neuen Aussehen** — der Bereich heißt Agenten; seine eine Hauptaktion beginnt ein neues Gespräch.
- **Deine Geräte unter Agenten** (neues Aussehen) — was auf dich wartet und was auf jedem deiner Geräte arbeitet, danach die Geräte selbst: deine anderen Computer, Telefone und Browser mit ihren Gesprächen, die du von jedem aus verfolgst und steuerst; ein Telefon oder der Browser teilt sie über den Computer, mit dem es gekoppelt ist; deine Computer im Tailnet stehen mit Koppeln in der Liste; Einstellungen → KI → Geräte: was jedes hier darf.
- **Das Modell auf dem Gerät und lange Seiten** — eine für es zu lange Seite kommt als ihr Anfang, ihr Ende und die Zeilen mit den Wörtern der Frage.
- **Mehr vom neuen Aussehen** — Alle Seiten, Tags, der Graph, der PDF-Betrachter, Bilder, Canvas, Zeichnungen (mit ihren Werkzeugleisten), Töne und Videos sowie Obsidian Bases; Abschnittsüberschriften im Satzstil; der Monat im Kalender auf dem Telefon ohne Wochennummern; der Rand neben den Notizen ohne seine Linie über die Seite (seine Markierungen bleiben).

**Korrekturen**
- Agenten leuchten nicht mehr in der unteren Leiste oder der Seitenleiste, während aus dem Code-Modus geöffnete Einstellungen zu sehen sind.

## 0.36.5 — 2. Dezember 2026

**Korrekturen**
- 0.36.4 wurde getaggt, aber nicht veröffentlicht: der Toasts-Selbsttest auf dem Telefon im Windows-Release klickte „Rückgängig“, bevor Atrament die Schaltfläche gezeichnet hatte. Der Test wartet jetzt darauf; 0.36.0–0.36.3 wurden zuvor durch feste Novemberdaten, die Startreihenfolge der App, das Tagesblatt in der schmalen Agenda und den Eintrag „Link kopieren“ im Blockmenü angehalten.
- Veröffentlichungen laden die App nicht mehr zu Google Play hoch. Das Play-AAB bleibt als Artefakt für ein manuelles Hochladen in der Play Console (docs/GOOGLE_PLAY.md).

**Hinweis**
- Das ist die erste veröffentlichte Version von 0.36.

## 0.36.4 — 2. Dezember 2026

**Korrekturen**
- 0.36.3 wurde getaggt, aber nicht veröffentlicht: der Shell-Selbsttest im Windows-Release suchte den Eintrag „Link kopieren“ des Blockmenüs, bevor dessen Delegat ihn gezeigt hatte. Der Test wartet jetzt auf den Eintrag; 0.36.0–0.36.2 wurden zuvor durch feste Novemberdaten, die Startreihenfolge der App und das Tagesblatt in der schmalen Agenda angehalten.

**Hinweis**
- Der Tag v0.36.4 wurde nicht veröffentlicht: die Veröffentlichung hielt der Toasts-Selbsttest unter Windows an.

## 0.36.3 — 2. Dezember 2026

**Korrekturen**
- 0.36.2 wurde getaggt, aber nicht veröffentlicht: auf dem aarch64-Release-Runner schickte der schmale Agendatest Escape an die Liste, bevor das Tagesblatt den Tastaturfokus hatte; das Blatt blieb über der Journal-Schaltfläche. Der Test schließt das Blatt jetzt über den Dialog; 0.36.0 und 0.36.1 wurden zuvor durch feste Novemberdaten und die Startreihenfolge der App angehalten.

**Hinweis**
- Der Tag v0.36.3 wurde nicht veröffentlicht: die Veröffentlichung hielt der Shell-Selbsttest unter Windows an.

## 0.36.2 — 1. Dezember 2026

**Korrekturen**
- 0.36.0 und 0.36.1 wurden getaggt, aber nicht veröffentlicht: die Veröffentlichungstests nutzten feste Novemberdaten und die Startreihenfolge der App unterschied sich zwischen den Builds. Ein gespeicherter Journalplatz wartet jetzt auf seinen Tag, und die Startreihenfolge passt zum Build (auch im Nix-Paket).
- Aufgaben und Alle Seiten behalten auf dem Telefon im neuen Aussehen eine Leiste, mit Chips, die am Ende ausblenden; die nächste Erinnerung und die Zeit bis dahin stehen in Bernstein in der Statusleiste, mit einer Schaltfläche zur Notiz.
- Die Suche im neuen Aussehen hebt Treffer in Tinte statt Koralle hervor; der Kalendertag nutzt „Plan des Tages“; Schriften, die nach dem ersten Frame kommen, erreichen Atraments Listen und die Seiten-Sonde im Browser.
- Die Windows-App startet über Atraments eigene Win32-Plattform mit eigener Ereignisschleife; auf Android folgt die Bibliothek der Startreihenfolge des Builds, und ein Tastendruck bricht einen Klick nicht ab, während der Fokus wandert.

**Hinweis**
- Der Tag v0.36.2 wurde nicht veröffentlicht: die Veröffentlichung hielt der schmale Agendatest an. Die Tags 0.36.0 und 0.36.1 hielt derselbe Test mit Novemberdaten an.

## 0.36.1 — 1. Dezember 2026

**Neu**
- **Ansichten mit Atrament gezeichnet, jetzt standardmäßig** — die Listen, der Kalender (Monat und Woche auch auf dem Telefon mit einem Wisch geblättert), die Suche, die Nachrichten des KI-Chats, Dateiansicht und Diff des Code-Modus, die Einstellungen, der Graph (mit zwei Fingern zoomen), Canvases, der PDF-Betrachter, Bilder, der Audio- und Videobildschirm, das Papier des Zeichen-Editors, die Seiten von Training, Lernkarten und Gewohnheiten, eingebettete Datenbankansichten, die Hinweise, die Statusleiste und die untere Leiste des Telefons. **Einstellungen → Anwendung → Für Entwickler → Ansichten mit Atrament zeichnen** schaltet es aus.
- **Ein neues Aussehen zum Ausprobieren** — **Einstellungen → Darstellung → Neues Aussehen**: echtes Schwarz und kühles Papier, Notizen in Literata und ein **Rand**, dessen Marken eine Erinnerung (Bernstein) oder eine überfällige Aufgabe (Karmin) zeigen; **Gliederungsstil → Linien** zeichnet die Punkte wie Haltestellen einer Linie. Die Aufgaben sind schon darin (Überfälliges zuerst, Chips ohne abgeschnittene Wörter, Wischen für Morgen oder Löschen); Alle Seiten nennt die Systemordner in deiner Sprache; der Graph hält seine Beschriftungen im Bild.
- **Die Schrift deiner Notizen im mit Atrament gezeichneten Editor** (Literata im neuen Aussehen); SVG-Bilder in Notizen zeichnet Brulion selbst.
- **Für Erweiterungen** — `b.ui.header`, `b.ui.tabs`, `b.ui.timer`, `b.ui.pager` und ein Symbol für `b.ui.run`.

**Änderungen**
- **Auf dem Telefon leichter zu treffen** — Atraments Bedienelemente nehmen einen Druck im Umkreis von 48 dp an; Zeilen von Schaltern und Kontrollkästchen sind 44 px hoch.
- **Schnellerer formatierter Text** — HTML einfügen, Importe und der Word-Export über Brulions eigenen HTML-Leser; das Nix-Paket liest PDFs über PDFium.
- **Freier Speicher zurückgegeben**, sobald die App nicht mehr im Vordergrund ist.

**Korrekturen**
- Ein eingefügter Link bietet nicht mehr an, „1 Bild aus dem Internet“ zu speichern; eine Aufgabe auf einer Seite mit Datenbankansicht schließt die App nicht mehr; der Graph zoomt auf dem Telefon wieder mit zwei Fingern; ein Klick auf die Leiste der Ansichten geht nicht mehr verloren, während der Fokus wandert; Bilder im Word-Export bleiben PNG oder JPEG, richtig herum gedreht.

**Hinweis**
- Atrament zeichnet auf seinen eigenen Plattformen unter Linux mit Wayland standardmäßig über die Grafikkarte; Bildschirmleser, Eingabemethoden, Ziehen und Ablegen und die Dateiauswahl des Systems funktionieren dort; das Journal öffnet sich auf Android ohne Qt Quick (in deiner Sprache, für den Finger) und merkt sich die Stelle; unter Windows folgen Bildschirmleser dem Cursor durch Absätze und lesen die Formatierung.
- Version 0.36.0 wurde getaggt, aber nicht veröffentlicht: ihre Veröffentlichung hielten Tests mit Novemberdaten an.

## 0.35.0 — 29. November 2026

**Neu**
- **Brulion auf Deutsch** — die App, die Kommandozeile, das Dokumentations- und das Beispielnotizbuch, die eingebauten Erweiterungen sowie Daten, Wiederholungen und Rechnungen in deutschen Wörtern.
- **Notizbücher auf Codeberg, GitLab oder einem eigenen Server** — synchronisiert wie ein GitHub-Notizbuch, jeder Server mit eigenem Token.
- **Ein Notizbuch, das ein Git-Repository ist (Computer)** — die Synchronisierung zeigt Branch und Änderungen; **Mit Git synchronisieren** committet, setzt auf die Commits des Servers auf und pusht.
- **Kommentare in einem geteilten Notizbuch** — Menü der Seite → **Kommentare**: Threads, Antworten, **Erledigen**; eine Datei pro Kommentar in `.brulion/comments`; `brulion-cli comment list|add`.
- **Wer was geändert hat** — der **Versionsverlauf** einer Seite in einem geteilten Nextcloud-Ordner zeigt die Versionen des Servers mit ihren Autoren.
- **Notizen und Markierungen in PDFs** — Markierungen und Notizen werden ins PDF geschrieben; Scans lassen sich durchsuchbar machen.
- **Einladungen aus Brulion** — Einladen und freie Zeiten im Termindialog, über deinen CalDAV-Kalender.

**Änderungen**
- **Text während der Aufnahme auf Android** — die bisher gehörten Wörter und die Pegelanzeige; nach dem Speichern eine M4A-Datei.
- **Suche in weiteren Dokumenten** — DOC, PPT, RTF, ODS-Tabellen und ODP-Folien, Kommentare, Kopf- und Fußzeilen in DOCX, Bilder in Dokumenten.
- **Mehr Lernkarten** — zufällige Reihenfolge, getippte Lücken, eigene Lückenmuster, ausgelassene Tags und Ordner.
- **Das Terminal eines anderen Computers** — ein Thread im Projekt eines anderen Computers oder ein dort laufender Thread ohne Projekt öffnet sein Terminal dort.
- **Player und Sprachnotizen im Browser** — über die eigenen Medienelemente und den Rekorder des Browsers.
- **Zuletzt geöffnete Notizen sofort bereit** — als eigene Ansichten behalten, mit ihrer Scrollposition.
- **Erinnerungen überall als Chips** — auch im Quelltextmodus und in einer bearbeiteten Tabellenzelle.
- **Mehr von Atrament gezeichnet** — Einstellungen, die Diffs des Code-Modus, das Suchfeld und die Chips der Aufgabenliste.

**Korrekturen**
- Portale von Advanced Canvas und zentrierter Text in geformten Karten; die Beschriftung eines Markdown-Links wird auf Rechtschreibung geprüft; eine Chat-Antwort in einem Browser-Tab im Hintergrund kommt als Benachrichtigung; der Computer gibt Speicher zurück, wenn dem System welcher fehlt; ein großes Notizbuch lädt schneller; der Code-Modus zählt die Zeilen einer Datei, die gleich nach einem Commit geändert wurde.

## 0.34.0 — 29. November 2026

**Neu**
- **Sofort bereit** — jede Ansicht wird im Voraus aufgebaut und behalten; **Einstellungen → App → Speicher sparen** bringt die sparsamen Regeln von früher zurück.
- **Threads ohne Projekt mit dem Agenten eines anderen Computers** — ein Thread unter **Kein Projekt** auf dem Telefon läuft mit dem Agenten eines gekoppelten Computers, dort in einem eigenen Ordner.
- **Text im KI-Chat auswählen** — ziehen und **Ctrl+C**; auf dem Telefon **Text auswählen** im Menü der Nachricht.
- **Geweckt, wenn die KI fragt** — *Einstellungen → Erweiterungen → KI → Wie ein Wecker klingeln, wenn die KI fragt*.
- **Mehr Vim** — visueller Block (**Ctrl+V**), Vims eigene Suchmuster in / ? :s :g, die Sprungliste (**Ctrl+O** / **Ctrl+I**).
- **Datenbankansichten in Atrament bearbeiten** — Zellen bearbeiten, Karten und Pills ziehen, wo Atrament sie zeichnet; der Dateibetrachter des Code-Modus wird von Atrament gezeichnet.
- **Bereich „Änderungen“** — Abschnitte nicht verfolgter, hinzugefügter und gelöschter Dateien lassen sich stagen, zurücknehmen oder in den Papierkorb verschieben.

**Änderungen**
- **Code-Modus auf dem Telefon** — das Nachrichtenfeld über der Navigationsleiste, die Optionen eines neuen Threads in einer Zeile.
- **Zwei Computer, ein Projekt** — die Seite eines Threads nennt ihren Computer; keines der beiden Projekte verdeckt das andere.
- **Wieder da, wo du warst** — eine freigegebene Ansicht kehrt an ihre alte Scrollposition zurück.
- **Weniger Speicher, wo es zählt** — Übersetzungen werden an Ort und Stelle gelesen, ein Bild-Plugin pro Format, Speicherseiten des Programms gehen unter Windows und Android an das System zurück, ein schlankeres AppImage.

**Behoben**
- Inline-Code in einer Tabelle einer KI-Antwort bekommt seinen Rahmen um den eigenen Text (keine leeren Kästen mehr darüber).
- Der Name eines Menüeintrags bleibt neben einer langen Beschreibung vollständig.
- Der Tagesbereich des Kalenders gerät bei schmalen Zeilen nicht mehr in eine Endlosschleife; der Code-Modus unter Windows folgt `t3.json` ohne Dateiüberwachung.

## 0.33.0 — 28. November 2026

**Neu**
- **Die Agenten deines Computers live auf dem Telefon** — was die Desktop-App selbst ausführt (ein Thread im Code-Modus, jede Unterhaltung mit einem Agenten), zeigt das Telefon unter **Auf deinen Computern**, während der Agent arbeitet: die Antwort, während sie geschrieben wird, Werkzeugaufrufe und Plan; beantworte seine Frage, halte ihn mit **Stoppen** an oder schreib die nächste Nachricht — auch mit Bildern —, die sich dort einreiht oder sofort in die laufende Runde einfließt. Die Optionen des Agenten sind die des Computers und werden dort geändert, eine Nachricht, die dort nach dem Stoppen zurückgehalten wird, erscheint mit **Fortsetzen**, und Unterhaltungen, die dort vor Kurzem endeten, stehen in der Liste, auch wenn das Teilen erst nach ihrem Ende begann. Ein Thread aus einem Projekt des Computers führt seine Runden in der App dort aus; `brulion-cli app chat live`, `answer`, `option`, `resume`, `send --steer --pictures` ([[Code-Modus#Auf dem Telefon]]).
- **Ende-zu-Ende-verschlüsselte Synchronisierung** — die Karte **Ende-zu-Ende-Verschlüsselung** des Nextcloud-Kontos verschlüsselt Namen und Dateien, bevor sie das Gerät verlassen; ein Passwort und ein Wiederherstellungsschlüssel öffnen das Notizbuch anderswo, **Passwort ändern…** versiegelt den Schlüssel neu. Jedes Gerät braucht 0.33 oder neuer ([[Synchronisierung#Ende-zu-Ende-Verschlüsselung]]).
- **Der Code-Modus schreibt für dich** — eine leere Commit-Nachricht schreibt die KI, dann wird committet; Titel und Beschreibung eines Pull Requests, der Branch-Name eines neuen Worktrees und **Titel neu erzeugen** kommen ebenfalls von der KI.
- **Threads abschließen und schlummern lassen** — schließe einen fertigen Thread mit **Abschließen** ab, lass einen mit **Schlummern** bis zu einer Uhrzeit ruhen, während sein Agent arbeitet; eine neue Nachricht holt ihn zurück. Auf einen Thread gezogene Dateien beginnen eine Nachricht darin ([[Code-Modus]]).
- **Suchen im Dateibetrachter** — **Ctrl+F** im Dateien-Tab des Code-Modus.
- **Atrament bearbeitet Seiten** — mit **Einstellungen → Editor → Editor mit Atrament zeichnen** bearbeitest du jetzt auch Seiten und das Journal in Atrament: jede Art von Block, Chips und Menüs, Rechtschreibung, Vim-Tasten, Blockauswahl und Ziehen zum Verschieben.
- **Git des Code-Modus vom Telefon aus** — **Committen…**, **Pushen**, **PR erstellen…** und **Diese Runde zurücknehmen…** für einen Thread aus einem Projekt eines anderen Computers, dort ausgeführt; ein neuer Worktree dort aus einem Branch, den du unter den Branches dieses Computers auswählst.
- **Code-Modus** — einzelne Zeilen und Abschnitte werden gestagt, verworfen und zurückgenommen; die KI benennt neue Threads und ihre Branches; von der KI geschriebene Pull Requests folgen der Vorlage des Repositorys; Threads ohne Projekt (**In ein Projekt umwandeln**); im Dateibetrachter wird Markdown gerendert, und ZIP-Dateien werden aufgelistet.
- **Mehr von Atrament gezeichnet** — das Journal, Datenbankansichten, die Ansichten des Kalenders, Suchergebnisse, die Aufgabenliste, Audio und Videos (über seine Einstellungen einzuschalten).
- **Suche in mehr Dokumenten** — Tabellenkalkulationen, ODP-Präsentationen, Sprechernotizen in PPTX.
- **Einladungen beantworten** — **Deine Antwort** im Dialog eines Termins.
- **Lernkarten mit getippter Antwort** — **Antwort eintippen**; der Wiederholungsalgorithmus in den Einstellungen des Notizbuchs.
- **Foto und Scan** — `/Foto` (das Foto der Kamera an der Cursorposition) und `/Dokument scannen` (Fotos von Seiten als ein einziges PDF: Ecken gefunden und korrigiert, begradigt, im Aussehen eines Scans).
- **Der Verlauf eines GitHub-Notizbuchs** — **Versionsverlauf** listet die Commits des Repositorys zu einer Seite auf; **Automatisch committen** committet eine Weile nach der letzten Bearbeitung.
- **Datenbankansichten in Atrament** — `view:board`-, `view:calendar`- und `base`-Blöcke werden von Atrament gezeichnet; ein Klick auf eine Tabellenzelle bearbeitet sie.
- **PDF-Seiten im Dateibetrachter** — im Dateien-Tab des Code-Modus.
- **Zwei Computer, ein Projekt** — Projekte zweier Computer mit derselben ID stehen auf dem Telefon beide in der Liste.
- **FSRS, an dich angepasst** — **An meine Wiederholungen anpassen** in den Einstellungen der Lernkarten, `brulion-cli card fit`.
- **Das eigene Wörterbuch des Notizbuchs** — `.brulion/dictionary.txt`, synchronisiert.
- **Erweiterungen ersetzen Ansichten** — `b.app.replaceView`.
- **Erinnerungen abonnierter Kalender** — **Erinnerungen von Terminen klingeln lassen** bei einem ICS-Abo.
- **Kalender über die Befehlszeile** — `brulion-cli calendar add`, `edit`, `delete` (und die MCP-Werkzeuge).

**Änderungen**
- **Fotos richtig herum** — ein seitlich gespeichertes Foto (EXIF-Ausrichtung) wird überall aufrecht gezeigt, und die Markierungen der Suche darin sitzen dort, wo du die Wörter siehst.
- **In einer anderen App verschobene Unteraufgaben** — eine CalDAV-Aufgabe, die unter eine andere Aufgabe verschoben wurde (Tasks.org, Thunderbird), wandert auch in deinen Notizen dorthin; eine Serie, die „ab diesem Termin“ geändert wurde, zeigt ab dann ihre neue Wiederholung.
- **Frei/Belegt-Zeiten der Eingeladenen** — ein CalDAV-Konto fragt sie über seinen Planungs-Postausgang (Scheduling Outbox) ab (im Dialog des Termins noch nicht angezeigt).
- **Große Dateien ohne viel Speicher** — die Synchronisierung über einen Ordner des Geräts kopiert große Dateien stückweise; ein Joplin-JEX wird Datei für Datei gelesen.
- **Ein Foto für den KI-Chat bleibt erhalten** — es bleibt im Entwurf der Nachricht, wenn Android die App geschlossen hat, während die Kamera im Vordergrund war.

**Behoben**
- Das Modell auf dem Gerät schreibt bei Erinnerungen wieder `⏰` (es schrieb `⭐`).

## 0.32.0 — 26. November 2026

**Neu**
- **Ein Repository im Code-Modus klonen** — **Repository klonen…** (im Menü der Projekte, in den leeren Ansichten und in der Befehlspalette) macht aus einem Repository, das noch nicht auf diesem Computer liegt, ein Projekt, wie in T3 Code: eines deiner GitHub-Repositorys (über die GitHub CLI aufgelistet), `owner/name`, eine beliebige Git-Adresse oder die Seite eines Repositorys. Es klont im Hintergrund nach `~/.brulion/projects/<name>` oder in einen Ordner deiner Wahl (**Einstellungen → Erweiterungen → Code-Modus → Geklonte Repositorys** ändert den Standardordner), versucht es mit https, wenn ssh sich nicht anmelden kann (und umgekehrt), und öffnet einen neuen Thread im Projekt, wenn es fertig ist ([[Code-Modus#Projekte]]).
- **Die Notizen zurück vom Server** — wenn alle synchronisierten Notizen aus dem Notizbuchordner verschwinden (eine verlorene Speicherkarte, ein von einem anderen Programm geleerter Ordner), hält die Synchronisierung weiterhin an, statt sie auf dem Server zu löschen, und die Synchronisierungszentrale bietet jetzt **Notizen vom Server herunterladen** an (**Notizen aus dem Ordner kopieren** bei einem Ordner auf dem Telefon): eine Synchronisierung, die wie die allererste abläuft — die Notizen kommen zurück, und auf keiner Seite wird etwas gelöscht ([[Synchronisierung]]).
- **Atrament zum Ausprobieren** — Brulions eigene Art, seine Oberfläche zu zeichnen, die Qt Quick Ansicht für Ansicht ablösen und weniger Speicher brauchen soll: **Einstellungen → Erweiterungen → Code-Modus → Terminals mit Atrament zeichnen** zeichnet das Terminal des Code-Modus auf der Grafikkarte, und **Einstellungen → Editor → Editor mit Atrament zeichnen** zeichnet Seiten — vorerst nur zum Lesen: Text, Überschriften, Zitate, Listen und Aufgaben, mit Links, die sich öffnen, und Aufgabenkästchen, die sich abhaken lassen; andere Blöcke lassen ihren Platz leer. Beide bleiben aus, bis du sie einschaltest.

**Behoben**
- **Projekt hinzufügen…** in der Befehlspalette öffnet die Ordnerauswahl (es tat nichts).

## 0.31.0 — 26. November 2026

**Neu**
- **Code-Modus — deine Coding-Agenten in deinen Projekten** — Claude Code, Codex oder OpenCode arbeitet in Threads eines deiner Projekte, wie in T3 Code: ein Thread in seinem eigenen Git-Worktree aus einem Branch deiner Wahl (auch aus einem Pull Request: `#123`), die Skripte des Projekts aus seiner `t3.json`, ein Terminal für jeden Thread mit Teilung und Suche (PowerShell oder cmd unter Windows), Ctrl+P und Suche in den Dateien des Projekts, `@`, um dem Agenten eine Datei zu geben, und eine Benachrichtigung, wenn ein Thread dich braucht. Du wechselst mit der oberen Schaltfläche der Leiste oder über die Befehlspalette ([[Code-Modus]]).
- **Änderungen, Commits und Pull Requests** — der Bereich „Änderungen“ zeigt, was eine Runde, die noch nicht committete Arbeit, der Branch oder ein Commit geändert hat; du stagest, unstagest oder verwirfst eine Datei oder einen Abschnitt, committest die Dateien, die du ankreuzt (die Nachricht auf Wunsch von der KI geschrieben), pushst, öffnest einen Pull Request — auch gegen einen anderen Basis-Branch oder aus einem Fork — und nimmst eine Runde zurück oder kehrst zum Stand vor ihr zurück.
- **Arbeit, der du folgen kannst** — über der Antwort eines Agenten öffnet sich ein eingeklapptes Protokoll („Arbeitszeit: 25 s · 1 Datei geändert · 1 Befehl ausgeführt“) zum Plan und zu den Werkzeugaufrufen mit ihren Ergebnissen und Diffs; Ctrl+F findet Text in einem Thread; **Ab hier bearbeiten** kann auch die Dateien des Projekts zurücksetzen.
- **Threads vom Telefon aus** — ein Thread des Code-Modus geht auf dem Telefon weiter, über den Computer, der seine Agenten teilt: Die Runde läuft dort, im Projekt, und das Telefon zeigt ihre Änderungen.

**Änderungen**
- **Ein Drittel des Speichers** — Brulion braucht fünfzehn Sekunden nach dem Start etwa 130 MB statt etwa 400 MB und etwa 140 MB mit verborgenem Fenster; mit 10.000 Notizen etwa 280 MB statt 700 MB. Ansichten, Dialoge und Menüs werden bei der ersten Verwendung erstellt und freigegeben, wenn sie verborgen sind, und der Index ist um ein Drittel kleiner.
- **Erweiterungen auf der Befehlszeile lesen die Einstellungen des Notizbuchs** — in `brulion-cli extension run` sehen `b.app.get` und `b.app.settings()` die eigenen Einstellungen des Notizbuchs.

## 0.30.0 — 25. November 2026

**Neu**
- **Ein eigenes Modell** — **Modelldatei hinzufügen…** (unter den drei Modellen auf dem Gerät) nimmt eine GGUF-Datei eines anderen Modells — Qwen3, Llama 3.2, Gemma 3, Phi-4 mini, SmolLM… Brulion liest zuerst, was die Datei über sich selbst sagt, und sagt dir, warum, wenn es sie nicht verwenden kann; es spricht mit dem Modell in dessen Chat-Format (ChatML, Llama 3, Gemma, Phi, Mistral, DeepSeek), lässt ein Modell, das denkt, denken und hält seine Werkzeugaufrufe mit einer Grammatik bei den Werkzeugen des Assistenten. **Weniger Werkzeuge für kleine Modelle** in den Einstellungen des Assistenten gibt einem kleinen Modell 8 statt 12 Werkzeuge ([[KI#Ein eigenes Modell]]).
- **Das Modell auf dem Gerät auf mehr Systemen** — das AppImage (x86_64, aarch64) und Windows bringen llama.cpp und whisper.cpp mit: Das Modell auf dem Gerät, die Suche nach Bedeutung und Transkriptionen funktionieren auch dort, und keines davon wird vor seiner ersten Verwendung geladen. Unter Android arbeitet ein Modell, das antwortet oder heruntergeladen wird, bei ausgeschaltetem Bildschirm und hinter einer anderen App weiter (ein Vordergrunddienst mit eigener Benachrichtigung).
- **Text während der Aufnahme** — die Wörter erscheinen unter dem Rekorder, während du sprichst, und im Feld des KI-Chats, während du diktierst; eine längere Aufnahme wird zu Absätzen aus ganzen Sätzen, jeder beginnt mit dem Zeitpunkt, an dem er gesprochen wurde (`[[Vorlesung.m4a#t=83|1:23]]`, ein Klick spielt ab dort ab) ([[Audio, Video und Sprachnotizen]]).
- **Eine Nebenfrage** — `/btw` und eine Frage oder die Schaltfläche mit der Sprechblase neben dem Namen der Unterhaltung fragt neben der Unterhaltung in einem **Nebenchat**, der sie kennt; **In die Unterhaltung übernehmen** holt die Antwort hinein.
- **Agenten, die ihren übergeordneten Agenten wecken** — ein Agent kann sich von einer Sub-Unterhaltung wecken lassen, statt auf sie zu warten: Ihr Ende kommt als Nachricht zurück („↩ Sub-conversation … answered:“).
- **Von selbst archiviert** — **Einstellungen → Erweiterungen → KI → Unberührte Unterhaltungen archivieren** legt Unterhaltungen beiseite, die älter sind als ein Tag, drei Tage, eine Woche oder 30 Tage (angeheftete, antwortende und wartende bleiben).
- **Ein Geheimnis, um das der Agent bittet** — nach einem Token, einem Passwort, einer PIN oder einem Schlüssel wird in einer **privaten Karte** der Unterhaltung gefragt, nie im Chat; der Agent bekommt es als Datei, die nur du lesen kannst und die gelöscht wird, wenn seine Antwort endet ([[KI#Ein Geheimnis, um das der Agent bittet]]).
- **Webhooks** — **Auch per Webhook starten** unter **Bearbeiten…** einer geplanten Unterhaltung: Ein `POST` an ihre eigene Adresse startet sie (GitHub, Home Assistant, cron, iOS-Kurzbefehle; auf diesem Computer, in deinem Tailnet oder über einen eigenen Proxy) ([[KI#Webhooks]]).
- **Was ein Agent verbraucht hat** — die Zeile von Claude Code und Codex unter **Einstellungen → Erweiterungen → KI-Agenten** sagt, was er heute und in 30 Tagen verbraucht hat, und **Verbrauch…** zeigt es Tag für Tag für 7, 30 oder 90 Tage, nach Modell und Projekt, mit den Kosten derselben Tokens über die API; außerdem `brulion-cli acp usage`.
- **Der Assistent ändert die App** — mit einem Modell im Netzwerk ändert der Assistent auf Wunsch auch Brulion selbst: das Design, die Schriftgröße, eine Akzentfarbe, eine Schaltfläche in der oberen Leiste, das Öffnen einer Ansicht.
- **Ein Agent auf einem anderen Computer ändert die App auf dem Telefon** — mit **Ihm erlauben, die laufende App zu ändern** unter **Bearbeiten…** des Agenten ändern seine Werkzeuge auf dem Computer Brulion auf diesem Gerät, während er antwortet, und sehen es sich auf Bildschirmfotos an (über `brulion-cli acp serve`).
- **Bilder im Browser** — die Büroklammer des KI-Chats wählt auch in der Browserversion Bilder aus.

**Änderungen**
- Whisper (Spracherkennung) rechnet auf einem ausgelasteten Prozessor mit weniger Threads, sodass eine Transkription den Rest des Computers nicht mehr ausbremst.

Ältere Versionen findest du auf Englisch im Änderungsprotokoll der englischen Dokumentation und auf GitHub: https://github.com/janusz-bit/brulion/releases
