---
tags: [dokumentation]
brulion: document
---
# Rechtschreibprüfung

Brulion unterstreicht die Wörter rot, die sein Wörterbuch nicht kennt — auf Deutsch, auf Englisch und auf Polnisch, auch in mehreren Sprachen zugleich. Es prüft den Block, den du gerade bearbeitest, und den Markdown-Quelltext (Ctrl+E); der Rest der Seite bleibt ohne Unterstreichungen, solange du nicht **Auf der ganzen Seite unterstreichen** einschaltest (siehe Einstellungen unten). Eine Notiz in einer anderen Sprache kann das mit der Eigenschaft `lang` sagen (z. B. `lang: es`): ohne Wörterbuch für diese Sprache unterstreicht Brulion darin nichts.

## Korrigieren
- **Auf einem Computer** klickst du mit der rechten Maustaste auf das unterstrichene Wort. Oben im Menü stehen die Vorschläge — ein Klick setzt das korrigierte Wort ein (Ctrl+Z macht das rückgängig). Brulion sucht sie, wenn sich das Menü öffnet (bis dahin steht dort „Vorschläge werden gesucht…“), sodass sich eine Notiz voller Namen oder Wörter in einer anderen Sprache öffnet, ohne auf sie zu warten. Darunter:
  - **„…“ zum Wörterbuch hinzufügen** — das Wort kommt in dein persönliches Wörterbuch und wird nicht mehr unterstrichen,
  - **Ignorieren** — das Wort wird nicht mehr unterstrichen, bis du Brulion schließt.
- **Auf Telefonen und Tablets** tippst du auf das unterstrichene Wort — es erscheinen dieselben Vorschläge.
- **In einem Block, den du nicht bearbeitest,** klickst du mit der rechten Maustaste auf das unterstrichene Wort: dieselben Vorschläge, **Zum Wörterbuch hinzufügen** und **Ignorieren**. Ein Vorschlag korrigiert den Block, ohne ihn zu öffnen (Ctrl+Z macht das rückgängig). Der Text eines Links `[Beschreibung](Adresse)` wird dort erst unterstrichen, während du den Block bearbeitest. Auf Telefonen und Tablets tippst du auf den Block, um ihn zu bearbeiten, und dann auf das Wort.
- **Im Markdown-Quelltext** (Ctrl+E) klickst du mit der rechten Maustaste auf das unterstrichene Wort — auf Telefonen und Tablets tippst du darauf. Auch dort macht Ctrl+Z eine Korrektur rückgängig.

Das Wort, das du gerade tippst, wird erst unterstrichen, wenn du es zu Ende geschrieben hast.

## Was geprüft wird
Nur gewöhnlicher Text. Brulion überspringt:
- `Code im Text`, Codeblöcke, Berechnungen (`calc`) und Abfragen,
- im Markdown-Quelltext auch die Eigenschaften am Anfang der Datei (den Frontmatter-Bereich zwischen `---`-Zeilen) und Formeln zwischen `$$`-Zeilen,
- `[[Seite]]`-Links, Blockverweise, Web- und E-Mail-Adressen (der Text eines Links `[Beschreibung](Adresse)` wird geprüft),
- `#Tags`, Datumsangaben, Erinnerungen, Wiederholungen und Prioritäten von Aufgaben (📅 ⏰ 🔁 ⏫…),
- Formeln `$…$`, Eigenschaftsnamen `schlüssel::`, die Wörter `TODO`/`DONE`, Kommentare `%%…%%`,
- Zahlen und Wörter mit Ziffern (`mp3`, `COVID-19`), Abkürzungen in Großbuchstaben (`PDF`, `NASA`), Namen wie `iPhone`, Dateinamen und Pfade.

Wörter mit Bindestrich (`well-known`) und mit Apostroph (`don't`) werden als Ganzes oder in Teilen geprüft. Eine Abkürzung mit Punkt (`e.g.`, `np.`) ist richtig, wenn das Wörterbuch sie mit dem Punkt kennt.

## Einstellungen
**Einstellungen → Editor**:
- **Rechtschreibung prüfen** — schaltet das Unterstreichen ein und aus.
- **Auf der ganzen Seite unterstreichen** — unterstreicht auch in den Blöcken, die du nicht bearbeitest. Standardmäßig aus (unter Android ginge auch jedes Wort auf dem Bildschirm an die Rechtschreibprüfung des Systems).
- **Sprachen der Rechtschreibprüfung** — wähle *Englisch*, *Polnisch*, *Deutsch* oder mehrere zugleich (standardmäßig prüft Brulion die Sprache der App zusammen mit Englisch). Ein Wort ist richtig, wenn irgendeine der gewählten Sprachen es kennt.
- **Persönliches Wörterbuch** — die Liste der hinzugefügten Wörter: Hier fügst du Wörter hinzu oder entfernst sie.

Das persönliche Wörterbuch gehört zum Notizbuch: Es wird im Notizbuch gespeichert (in der Datei `.brulion/dictionary.txt`, ein Wort pro Zeile) und wandert mit ihm durch die Synchronisierung — mit Nextcloud, einem synchronisierten Ordner, Syncthing sowie GitHub/GitLab/Forgejo — und in Sicherungen (nach dem Wiederherstellen, einer Synchronisierung oder einer Änderung von außen lädt es automatisch neu, und eine ältere Sicherung ohne die Datei löscht sie nie), sodass ein auf dem Telefon hinzugefügtes Wort auch auf dem Computer bekannt ist. Wörter, die zur selben Zeit auf zwei Geräten hinzugefügt werden, bleiben beide erhalten, und ein auf einem Gerät entferntes Wort verschwindet auch auf dem anderen. Ein Notizbuch, das zum ersten Mal mit dieser Version geöffnet wird, beginnt mit den Wörtern, die dieses Gerät vorher hatte (sie waren eine Einstellung des Geräts, für alle Notizbücher).

Ein als `München` hinzugefügtes Wort ist auch als `MÜNCHEN` richtig, aber nicht als `münchen`. Ein kleingeschrieben hinzugefügtes Wort (`brulion`) ist auch am Satzanfang richtig (`Brulion`).

## Auf verschiedenen Geräten
- **Computer (Linux, Windows, macOS)** — Die Desktop-Pakete bringen eigene Hunspell-Wörterbücher (`.aff`/`.dic`) für Englisch (`en_US`), Polnisch (`pl_PL`) und Deutsch (`de_DE`) mit, sodass die Rechtschreibprüfung sofort funktioniert, ohne dass Systemwörterbücher installiert sein müssen. Brulion durchsucht zuerst Benutzerordner (`DICPATH`, `BRULION_SPELL_DICTIONARY_DIRS`) — damit kannst du ein mitgeliefertes Wörterbuch überschreiben —, danach die gebündelten Wörterbücher und für weitere Sprachen auch System- und LibreOffice-Wörterbücher (`$XDG_DATA_HOME`/`$XDG_DATA_DIRS`, `/usr/share/hunspell`, `/usr/share/myspell`, unter NixOS `/run/current-system/sw/share/hunspell` und `~/.nix-profile/share/hunspell`, unter macOS `~/Library/Spelling` und `/Library/Spelling`, unter Windows `%APPDATA%`/`%LOCALAPPDATA%\hunspell`, LibreOffice-Erweiterungen). Gibt es für eine gewählte Sprache kein Wörterbuch, unterstreicht Brulion ohne echtes Wörterbuch keine Wörter.
- **Android** — die eigene Prüfung der App bleibt standardmäßig aus, sodass Androids native WebView-/Tastatur-Rechtschreibprüfung mit den Systemwörterbüchern übernimmt.
- **Browser** — ohne lokale Hunspell-Wörterbücher bleibt Brulions eigene Prüfung standardmäßig aus, und die eingebaute Rechtschreibprüfung des Browsers prüft den bearbeiteten Text.
