---
tags: [dokumentation]
brulion: document
---
# Suche

**Ctrl+Shift+F** (oder **Suche** in der Symbolleiste, auf dem Telefon in der unteren Navigation) durchsucht das ganze Notizbuch: die Titel und den Text deiner Notizen und auch den **Text von PDFs, Dokumenten und Bildern** darin. Akzente und Umlaute sind optional — „cafe“ findet „café“, „Muller“ findet „Müller“, „zolw“ findet „żółw“ —, und das letzte Wort darf der Anfang eines Wortes sein: „determ“ findet „Determinante“. Auch ein kleiner Tippfehler wird verziehen, aber was du genau so getippt hast, steht immer an erster Stelle. Ist die **Suche nach Bedeutung** eingeschaltet (siehe unten), kommen auch Notizen mit ähnlicher Bedeutung hinzu.

## Ergebnisse
- Eine Notiz öffnet sich an der Zeile mit den Wörtern, die hervorgehoben sind (die Suchleiste zeigt „1 von 4“; Enter springt zum nächsten). „+3 weitere in dieser Notiz“ unter einem Ergebnis sagt, wie viele andere Zeilen sie enthalten — ein Klick listet diese Zeilen unter dem Ergebnis auf, jede öffnet die Notiz an ihrer Stelle; eine Tabellenzeile erscheint als ihre Zellen.
- Ein **PDF** zeigt seine Seite — „Seite 3 von 12“ — und wie viele weitere Seiten passen. Es öffnet sich im PDF-Betrachter von Brulion **auf dieser Seite, mit hervorgehobenen Wörtern**; die Pfeile der Suche im Betrachter führen zu den anderen Stellen.
- Ein **Dokument** — Word (DOCX, DOC), PowerPoint (PPTX, PPT), OpenDocument-Text (ODT) oder ein E-Book (EPUB) — zeigt, wo die Wörter stehen: „Folie 3 von 20“ bei einer Präsentation, „Teil 2 von 5“ bei den anderen (ein Teil sind ein paar Absätze; in einem E-Book die Datei eines Kapitels) — und wie viele weitere passen. Es öffnet die Datei schreibgeschützt, mit **In anderer App öffnen** in seiner Leiste; der Auszug unter dem Ergebnis zeigt die Textstelle.
- Ein **Bild** (ein Foto eines Whiteboards, ein Screenshot) öffnet sich mit eingerahmten Stellen der Wörter. **Erkannter Text** in seiner Leiste zeigt alles, was darin gelesen wurde — du kannst es auswählen und kopieren.
- „Erkannter Text“ unter einem Ergebnis bedeutet, dass die Wörter aus einem Bild oder einem Scan gelesen wurden (Texterkennung kann Fehler machen, also suche nach ein paar Wörtern, wenn eines nicht gefunden wird).
- Ein PDF, ein Dokument oder ein Bild lässt sich auch über seinen Dateinamen finden: „vorlesung“ findet „Vorlesung 3.pdf“.

## Die Suche eingrenzen
- **Alle / Seiten / Journal / Anhänge** unter dem Feld.
- Wörter in der Suchanfrage selbst: `in:pdf`, `in:documents`, `in:pictures`, `in:attachments`, `in:notes`, `in:pages`, `in:journals` — z. B. `in:pdf integral`. Polnisch funktioniert auch: `w:załączniki`, `w:dokumenty`, `w:obrazy`, `w:notatki`, `w:dziennik` (außerdem `type:` und `typ:`). Mehrere davon addieren sich: `in:pdf in:pictures`.
- Die Schaltfläche **Ordner** (oder „Im Ordner suchen“ im Menü eines Ordners) — nur ein Ordner und seine Unterordner.

## Suche nach Bedeutung
Die Suche kann Notizen auch danach finden, **was sie bedeuten**, nicht nur nach ihren Wörtern: „Obstkuchen“ findet „Omas Apfelkuchen“, eine englische Suchanfrage findet eine deutsche Notiz, und „kaufte neue Räder“ findet eine Notiz über „ein neues Rad kaufen“ — andere Formen eines Wortes, andere Sprachen, verwandte Wörter. Sie ist **standardmäßig ausgeschaltet**: Schalte sie unter **Einstellungen → Suche → Suche nach Bedeutung** ein. Beim ersten Mal lädt sie ein kleines Modell herunter (Multilingual E5 Small, 126 MB, am besten über WLAN), das danach **auf diesem Gerät und offline** läuft — über deine Notizen wird nirgendwohin etwas gesendet.

- Ergebnisse nach Bedeutung kommen zu den Ergebnissen nach Wörtern hinzu, in der Suche und bei **In den Notizen nach „…“ suchen** im Schnellwechsler (Ctrl+O). Was du genau so getippt hast, zählt weiterhin: Eine Notiz mit deinen Wörtern bleibt unter den Ergebnissen.
- Eine Notiz, die keines deiner Wörter enthält, aber in der Bedeutung nahe ist, wird mit **Ähnlich in der Bedeutung** ✨ markiert; sie öffnet sich an der Textstelle, die deiner Suchanfrage am nächsten ist.
- Brulion liest das Notizbuch nach Bedeutung **im Hintergrund**, mit der niedrigsten Priorität, die neuesten Journaltage zuerst; währenddessen sagt eine Zeile unter den Suchfiltern, wie weit es ist („Notizen werden nach Bedeutung gelesen: 120 von 900“), und die noch nicht gelesenen Notizen werden über ihre Wörter gefunden. Das erste Lesen eines großen Notizbuchs dauert auf einem Computer ein paar Minuten, auf einem Telefon länger; danach werden nur die Notizen, die du änderst, neu gelesen, einen Moment nachdem du aufgehört hast zu tippen.
- Was gelesen wurde, wird **auf diesem Gerät** aufbewahrt (nicht im Notizbuch, es geht also nicht durch die Synchronisierung), und beim erneuten Öffnen des Notizbuchs geht es von dort aus weiter.
- **Entfernen** neben dem Modell löscht es samt dem, was aus jedem Notizbuch gelesen wurde; die Suche läuft dann wieder über Wörter.

Das Modell ist klein, daher ist es gut bei verwandten Wörtern und anderen Sprachen und schwächer bei ganzen Umschreibungen. Verschlüsselter Text wird nie gelesen.

## Wie Anhänge gelesen werden
Brulion liest Anhänge **im Hintergrund, auf diesem Gerät und offline** — nirgendwohin wird etwas gesendet. Der Text eines PDFs ist einen Moment nach dem Öffnen des Notizbuchs bereit; ein langes wird Seite für Seite gelesen, sodass selbst ein 100 MB großer Scan einer Vorlesung den Speicher nicht füllt. Während des Lesens sagt das eine Zeile unter den Suchfiltern („Anhänge werden gelesen… 3 von 40“), mit **Pausieren**. Eine laufende Synchronisierung und das Tippen gehen vor: Das Lesen wartet.

Was gelesen wurde, wird auf diesem Gerät aufbewahrt (nicht im Notizbuch, es geht also nicht durch die Synchronisierung): Eine unveränderte Datei wird nie erneut gelesen, und eine umbenannte oder verschobene behält ihren Text. Eine geänderte Datei wird neu gelesen.

**Dokumente** (DOCX, PPTX, ODT, EPUB), **Tabellen** (XLSX, ODS) und **Präsentationen im ODP-Format** sind ZIP-Dateien voller XML, daher wird ihr Text direkt aus ihnen gelesen, in Lesereihenfolge: Absätze, Textfelder, Fußnoten, der Text der Folien mit ihren Sprechernotizen, die Zellen einer Tabelle Blatt für Blatt (Werte, keine Formeln), die Kapitel eines E-Books der Reihe nach; nichts darin (etwa Makros) wird je ausgeführt. Ein gescanntes PDF, dessen Seiten erkannt wurden, kann diesen Text behalten: **Durchsuchbar machen** im Menü **⋯** des PDFs schreibt die erkannten Wörter als unsichtbaren Text in die Datei, sodass auch andere PDF-Apps sie durchsuchen und auswählen können. Auch **RTF**-Dateien (WordPad, ältere Word-Versionen) werden gelesen: ihre Absätze, polnische Buchstaben eingeschlossen — ebenso die alten Dateien **Word 97–2003 (DOC)** und **PowerPoint 97–2003 (PPT)**: der Text eines Dokuments mit seinen Fußnoten und Kopfzeilen, die Folien einer Präsentation der Reihe nach mit ihren Sprechernotizen. Ein passwortgeschütztes oder beschädigtes Dokument — und eines, das weit größer ist als ein echtes — wird nur über seinen Dateinamen gefunden. Texterkennung ist dafür nicht nötig.

## Texterkennung (OCR)
Eine gescannte PDF-Seite oder ein Bild hat keinen eigenen Text — die **Texterkennung** liest ihn aus dem Bild. Sie ist **standardmäßig ausgeschaltet**, weil sie pro Seite etwa eine Sekunde eines Prozessorkerns braucht (mit der niedrigsten Priorität, sodass der Computer reaktionsschnell bleibt). Schalte sie unter **Einstellungen → Suche → Text in Bildern und Scans erkennen (OCR)** ein. Dann:
- werden Fotos von Notizen und Whiteboards, Screenshots und Scans durchsuchbar,
- ebenso die Bilder in Dokumenten — das Foto eines Whiteboards, in Word eingefügt, eine Folie, die ein einziges Bild ist, eine Abbildung in einem E-Book: Ihre Wörter finden das Dokument auf dieser Seite,
- lässt sich auch eine gescannte Seite im PDF-Betrachter durchsuchen (Ctrl+F), mit hervorgehobenen Wörtern.

Die **Erkennungssprachen** sind automatisch — die Sprache von Brulion und Englisch — oder von Hand gewählt. Werden sie geändert, liest Brulion die erkannten Seiten erneut.

## Einstellungen → Suche
- **In Anhängen suchen** — schaltet das Lesen von PDFs, Dokumenten und Bildern ein und aus.
- **Text in Bildern und Scans erkennen (OCR)** und seine **Sprachen**.
- **In diesem Notizbuch** — wie viele Dateien und Seiten gelesen wurden, was gerade gelesen wird, **Pausieren** / **Fortsetzen**.
- **Auf diesem Gerät gespeicherter Text** — seine Größe; **Leeren** liest jede Datei erneut.
- **Suche nach Bedeutung** — ein und aus (beim ersten Mal wird das Modell heruntergeladen), **Modelldatei** (Herunterladen, Stoppen, Entfernen), **In diesem Notizbuch** — wie viele Notizen sich nach Bedeutung finden lassen.

## Auf verschiedenen Geräten
- **Computer (Linux, Windows)** — PDFs werden überall gelesen. Die Texterkennung verwendet Tesseract: Das Nix-Paket bringt es mit Polnisch und Englisch eingebaut mit; anderswo installierst du es — unter Linux die Pakete `tesseract-ocr`, `tesseract-ocr-pol` und `tesseract-ocr-eng`, unter Windows das Installationsprogramm von Tesseract (UB Mannheim) mit Polnisch — und startest Brulion neu. Einstellungen → Suche sagt dir, wenn es fehlt. Weitere Sprachen: Lege ihre `*.traineddata`-Dateien in den Ordner, den die Einstellungen nennen (für Deutsch z. B. `deu.traineddata`).
- **Android** — der Text von PDFs ab Android 15; keine Texterkennung auf dem Telefon (sie würde die App deutlich größer machen).
- **Browser** — die Webversion liest keine PDFs oder Bilder; sie öffnet sie in einem neuen Tab, wo der eigene Betrachter des Browsers sie durchsucht. Nach Bedeutung sucht sie auch nicht: Die Suche läuft dort über Wörter.
- Die **Suche nach Bedeutung** läuft auf dem Computer offline mit lokalen Embeddings (oder über einen OpenAI-kompatiblen Embeddings-Endpunkt); auf Android und im Browser nutzt Brulion den schlanken lokalen Rust-Fallback oder einen konfigurierten entfernten OpenAI-kompatiblen Embeddings-Endpunkt (auf Android läuft kein lokales GGUF-Modell).
