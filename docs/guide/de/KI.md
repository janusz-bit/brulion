---
tags: [dokumentation]
aliases: [Künstliche Intelligenz, KI-Assistent, Claude, ChatGPT, Ollama, Modell auf dem Gerät, AI]
brulion: document
---
# KI

Brulion kann ein KI-Modell zu deinen Notizen befragen — auf dem Computer wie auf dem Telefon. Der **KI-Assistent** erledigt das für dich, und deine eigenen [[Erweiterungen]] können es mit `brulion.ai`.

## Welches Modell und was es kostet
Öffne **Einstellungen → KI** und wähle:

- **Claude** — ein Schlüssel von platform.claude.com (**API keys**). Ist kein Modell angegeben, fragt Brulion `claude-opus-5-5`; `claude-haiku-5-5` ist schneller und viel günstiger.
- **OpenAI-kompatibel** — OpenAI, OpenRouter oder ein eigener Server: Ollama oder LM Studio auf deinem Computer (die Adresse, z. B. `http://192.168.1.10:11434/v1`, und der Name des Modells). Ein eigener Server braucht keinen Schlüssel und kostet nichts; das Telefon erreicht ihn zu Hause oder über Tailscale. Eine `http://`-Adresse ist nicht verschlüsselt — die Einstellungen weisen darauf hin: in deinem Heimnetz in Ordnung, überall sonst verwende `https://`.
- **Auf diesem Gerät** — ein kleines Modell, das in Brulion selbst läuft: kein Schlüssel, kein Konto, kein Internet. Siehe [[#Ein Modell auf diesem Gerät]] weiter unten.

Drück auf **Prüfen**: Das Modell antwortet „OK“, oder du siehst, was nicht stimmt.

> [!note] Abos
> Ein Abo von Claude Pro/Max oder ChatGPT Plus funktioniert nur in den eigenen Apps dieser Firmen; andere Apps verwenden einen API-Schlüssel, der separat nach Nutzung abgerechnet wird. Eine Frage zu einer Notiz kostet einen Bruchteil eines Cents. Mit einem Abo lass stattdessen diese Apps an deine Notizen — auf dem Computer erledigt das **Einstellungen → KI → claude.ai und ChatGPT**: [[Befehlszeile und KI-Agenten#Deine Notizen in claude.ai und ChatGPT]] — oder lass ihren eigenen Agenten im KI-Chat antworten, auf dem Computer oder, über einen deiner Computer, auf dem Telefon: [[#Ein eigener KI-Agent (ACP)]].

Der Schlüssel bleibt **nur auf diesem Gerät** (nicht im Notizbuch, nicht in der Synchronisierung, nicht in den Protokollen). Notizen gehen nur dann an den Anbieter, wenn du darum bittest oder wenn eine Erweiterung es tut, die du mit der Berechtigung `ai` freigegeben hast.

## Ein Modell auf diesem Gerät
Ist **Auf diesem Gerät** gewählt, läuft das Modell in Brulion — auch auf dem Telefon —, und nichts, was du fragst, verlässt das Gerät. Wähle eines von drei Modellen — Brulions eigenes, für den Assistenten gemacht (die Voreinstellung), und zwei von Liquid AI: LFM3 1.7B, aus dem es entstanden ist, und LFM3-VL 2B — und drück auf **Herunterladen** (am besten über WLAN; auf einem Telefon geht es hinter einer anderen App und bei ausgeschaltetem Bildschirm weiter — eine Benachrichtigung zeigt, wie weit es ist, mit **Stoppen**; ein abgebrochener Download macht dort weiter, wo er war):

| Modell | Größe | Gut für |
|---|---|---|
| **Brulion Assistant 1.7B** („Brulion“ in den Einstellungen; die Voreinstellung) | 1,1 GB | nur Text; LFM3 1.7B, trainiert für den **KI-Assistenten** — das beste darin, mit ihm dein Notizbuch zu bearbeiten; antwortet sofort, ohne nachzudenken; teilt seine große Datei mit LFM3 1.7B (ist jenes schon da, nur 92 MB mehr) |
| **LFM3 1.7B** | 1,0 GB | nur Text; durchsucht das Notizbuch und ändert Notizen besser als LFM3-VL 2B |
| **LFM3-VL 2B** | 1,2 GB | **sieht Bilder**: Fotos, Scans, Bildschirmfotos und den Text darauf |

Was dich erwartet:

- Es ist **klein**. Die Zusammenfassung einer Seite, eine Frage zu einer Notiz, der Text eines fotografierten Kassenbons gelingen gut; eine lange Aufgabe mit vielen Schritten kann aus dem Ruder laufen, und in anderen Sprachen als Englisch formuliert es schlichter als Claude. Für ernsthafte Arbeit wähle Claude.
- Es ist **langsamer** als ein Modell in der Cloud, vor allem auf einem Telefon: Ein schnelles Telefon schreibt etwa 15–18 Tokens (Wortteile) pro Sekunde und zeigt seine Gedanken schon nach Sekunden, aber eine Frage, für die es die Notizen durchsuchen muss, kostet es eine Minute oder mehr, ein langsameres Telefon länger. Ein heiß gewordenes Telefon (lange Nutzung, Laden) wird langsamer, bis es abkühlt. Die allererste Frage dauert am längsten — das Modell liest dann die Anweisungen des Assistenten und behält, was es davon gelesen hat, für die folgenden Fragen auf dem Gerät. Während es antwortet, sagt das eine Benachrichtigung, mit **Stoppen**: Es arbeitet bei ausgeschaltetem Bildschirm oder hinter einer anderen App weiter (dort vielleicht langsamer — das Telefon gibt seine schnellsten Kerne zuerst der App auf dem Bildschirm); ist Brulion auf dem Bildschirm, bleibt der Bildschirm so lange an. Danach bleibt das Modell zehn Minuten im Speicher.
- Es belegt etwa **2,5 GB Arbeitsspeicher**, solange es geladen ist, und braucht einen Prozessor aus den letzten Jahren (ein Telefon etwa ab 2018, einen Computer mit AVX2).
- Eine Anfrage, die zu lang dafür ist, wird **gekürzt** — eine lange Seite in der Mitte, ein langes Suchergebnis am Ende — statt abgelehnt.

Die Modelle stammen von Liquid AI, stehen unter deren eigener Lizenz (LFM Open License v1.0) und sind nicht Teil von Brulion: Die App lädt das gewählte von Hugging Face herunter. Brulion Assistant 1.7B ist LFM3 1.7B, von Brulion weitertrainiert, unter derselben Lizenz — Liquid AI hat es weder gemacht, noch empfiehlt es dieses Modell. **Entfernen** löscht seine Dateien (eine Datei, die ein anderes heruntergeladenes Modell braucht, bleibt). Nicht jede Version hat diesen Anbieter: Die Browserversion und manche Desktop-Pakete haben ihn nicht.

### Ein eigenes Modell
**Modelldatei hinzufügen…** (unter den drei Modellen) nimmt die GGUF-Datei eines anderen Modells an — eines, das du selbst heruntergeladen hast, z. B. Qwen3, Llama 3.2, Gemma 3, Phi-4 mini oder SmolLM von Hugging Face. Brulion liest zuerst, was die Datei über sich selbst sagt, und erklärt dir, warum, wenn es sie nicht verwenden kann (kein Modell, ein Adapter, zu groß für den Speicher dieses Geräts, eine Art, die llama.cpp nicht kennt). Auf einem Computer verwendet es die Datei dort, wo sie liegt; auf einem Telefon kopiert es sie in seinen eigenen Speicher (es zeigt, wie weit es ist; die Datei kann groß sein). Die Einstellungen zeigen dann, was es ist — „Qwen3 4B · Q4_K_M · 2,5 GB · Kontext 32 768 · ChatML“ —, und du kannst ihm unter **Name** einen anderen Namen geben, unter **Bilder…** seine Datei zum Sehen hinzufügen (`mmproj-….gguf`, für ein Modell, das sieht) oder es mit **Entfernen** entfernen (eine Datei, die Brulion kopiert hat, verschwindet; deine eigene Datei bleibt, wo sie ist).

Brulion schreibt ihm in seinem eigenen Chatformat (ChatML, Llama 3, Gemma, Phi, Mistral, DeepSeek), lässt ein Modell, das nachdenkt, nachdenken (oder sofort antworten) und beschränkt seine Werkzeugaufrufe auf die Werkzeuge des Assistenten. Ein eigenes Modell wurde nicht für den Assistenten trainiert, es ist also ein Glücksspiel: In unseren Tests schaffte Qwen3 4B zwei Drittel der Aufgaben des Assistenten, die LFM3 1.7B schaffte, Gemma 3 4B und Llama 3.2 3B ein Drittel — die drei Modelle auf dem Gerät erledigen die Arbeit des Assistenten am besten. An der Datei wird nichts geprüft — verwende Dateien von Herstellern, denen du vertraust.

**Kürzere Ergebnisse für andere Modelle.** Ein Modell auf dem Gerät außer Brulion Assistant (das auf den eigenen Werkzeugen des Assistenten trainiert wurde) bekommt vom Assistenten kürzere Werkzeugergebnisse — eine lange Seite in Teilen —, damit es nicht darin untergeht. **Einstellungen → KI → Der Code des Assistenten → Einstellungen → Weniger Werkzeuge für kleine Modelle** gibt einem kleinen Modell außerdem 8 Werkzeuge statt 12 und kürzere Anweisungen: weniger zu lesen bei seiner ersten Frage, aber in unseren Tests schaffte LFM3 1.7B so weniger Aufgaben, deshalb ist es aus.

## Der KI-Assistent
Schalte ihn unter **Einstellungen → KI → KI-Assistent** ein. Du sprichst mit ihm im **KI-Chat**, wie in einem Messenger: deine Nachrichten rechts, die Antworten der KI links, und du kannst weiterfragen — „Und nächste Woche?“, „Verschieb die Miete auf Freitag“. Die obere Leiste hat eine Schaltfläche **✨** — auch auf dem Telefon — mit:

- **Neue Unterhaltung** — frag alles zu deinen Notizen oder bitte darum, etwas darin zu tun. Die Seite auf dem Bildschirm geht mit (im Journal: die heutige Notiz); bevor du die erste Nachricht sendest, kannst du sie wegnehmen (× auf ihrem Chip). Vorschläge helfen beim Einstieg: „Was muss ich diese Woche erledigen?“, „Plane meinen morgigen Tag“.
- **Neue Unterhaltung neben der Seite** — dasselbe im Seitenbereich, neben der Seite, die du liest (in einem breiten Fenster).
- **Unterhaltungen** — jede Unterhaltung, die du geführt hast, die neueste zuerst.
- **Diese Seite zusammenfassen** — eine neue Unterhaltung, die um eine Zusammenfassung der Seite und ihrer Aufgaben bittet; dort kannst du mehr dazu fragen.
- **KI-Einstellungen…** — der Anbieter, der Schlüssel und das Modell.

Die KI **durchsucht und liest das ganze Notizbuch** selbst — Seiten, das Journal, Aufgaben mit ihren Daten, Tags, Erinnerungen —, du kannst also fragen „Was muss ich diese Woche erledigen?“, „Was habe ich über die Reise geschrieben?“ oder „Setz Milch auf meine Einkaufsliste“. Du **siehst die Antwort, während sie geschrieben wird**, Wort für Wort, und darüber, was das Modell denkt, eingeklappt zu einer grauen Zeile — tippe darauf, um alles zu lesen (das Modell auf dem Gerät denkt auf Englisch; Brulion Assistant 1.7B antwortet, ohne nachzudenken; die neueren Modelle von Claude senden eine Zusammenfassung ihrer Überlegungen). Während sie sucht oder liest, sagt sie das: „Suche in den Notizen: ‚Reise‘…“, „Lese ‚Einkaufen‘…“. **Stoppen** bricht sofort ab — auch das Modell hört auf zu schreiben, sodass deine nächste Frage nicht warten muss. Sie **sieht sich auch Bilder** in deinen Notizen an, wenn das Modell sehen kann (Claude, LFM3-VL auf dem Gerät): „Was habe ich für die Milch bezahlt? Der Kassenbon ist in Einkaufen.“ Brulion Assistant 1.7B und LFM3 1.7B lesen nur Text: Ist LFM3-VL 2B ebenfalls heruntergeladen, lädt Brulion es für ein Bild an ihrer Stelle (ein paar Sekunden länger) und macht danach mit dem gewählten Modell weiter — es ist immer nur ein Modell im Speicher, sodass nicht mehr davon belegt wird. Dasselbe findest du in der Palette (Ctrl+K) als **KI: neue Unterhaltung** und **KI-Chat**.

**Auch Erweiterungen.** Bitte um einen neuen Befehl, eine Ansicht oder eine Reaktion — „ein Befehl, der die Wörter der heutigen Notiz zählt“ —, und die KI liest nach, wie Erweiterungen geschrieben werden, probiert ihren Code an deinen Notizen aus, ohne etwas zu ändern, und schreibt die Seite in **Extensions/**. Dann wartet sie auf dich wie Code von einem anderen Gerät: Lies die Seite und drück auf **Lesen und ausführen**, wenn du mit dem einverstanden bist, was sie tut (siehe [[Erweiterungen]]).

**Auch die App.** Mit einem Modell im Netz (Claude, ein eigener Server — nicht das auf dem Gerät, das bei den Werkzeugen bleibt, auf die es trainiert wurde) ändert der Assistent auf deinen Wunsch auch **Brulion selbst**: „wechsle zum dunklen Design“, „mach die Schrift größer“, „ein Sepia-Design mit einem meergrünen Akzent“, „eine Schaltfläche für den Kalender in der oberen Leiste“, „öffne den Graphen“. Er sucht die Einstellung oder den Befehl heraus, den er braucht, und fragt zuerst, wie bei einer Notiz: **Erlauben** ändert die Einstellung sofort; ein Design wird zu einer **Designseite** in **Themes/**, die für das Notizbuch ausgewählt wird (Einstellungen → Darstellung → Designs führt sie auf, und deine anderen Geräte bekommen sie mit dem Notizbuch); eine Schaltfläche wird zu einer kleinen Erweiterung in **Extensions/**, die sie anzeigt, sobald du auf ihrer Seite **Lesen und ausführen** drückst. Seine Antwort nennt dann, was er in der App geändert hat: `⚙️ In the app: …`.

**Änderungen nur mit deinem Ja.** Bevor die KI etwas zu einer Seite oder einem Tag hinzufügt, eine Seite schreibt oder eine Aufgabe abhakt, zeigt die Unterhaltung, was sie schreiben würde: **Erlauben**, **Alle Änderungen dieser Frage erlauben** oder **Nein**. Was du ablehnst, wird nicht geschrieben, und die KI erfährt das. Ihre Antwort nennt dann die Seiten, die sie geändert hat: `✏️ Changed: [[…]]`.

**Jede Unterhaltung ist eine Seite** im Ordner **AI/**, benannt nach deiner ersten Frage — `AI/2026-11-15 Was muss ich diese Woche erledigen` —, und das Journal des Tages bekommt eine Zeile mit einem Link darauf. So kannst du sie später auf dem Telefon lesen, durchsuchen, verlinken oder bearbeiten; der Chat macht mit dem weiter, was auf der Seite steht. Ihre Aufgaben bleiben aus deinen Aufgabenlisten heraus, und eine Erinnerung in einer Antwort klingelt nie (die Seite hat `tasks: ignore`). **Unterhaltung als Seite öffnen** (im Chat) zeigt sie im Editor.

**Diagramme und Formeln** in einer Antwort werden wie in deinen Notizen gezeichnet: ein `chart`-Block unter einer Tabelle der Antwort ([[Tabellen und Diagramme]]), ein `mermaid`-Diagramm ([[Diagramme]]), eine `$$…$$`-Formel ([[Mathematische Formeln]]). Tippe auf eines, um es groß zu sehen; **Quelltext kopieren** — dort oder im Menü der Nachricht — kopiert den Block, damit du ihn in eine Notiz einfügen kannst. Ein eigener KI-Agent (siehe unten) weiß, dass er so antworten darf: Bitte ihn um „ein Ablaufdiagramm des Prozesses“ oder „ein Diagramm dieser Zahlen“.

**Bilder, die Kamera und deine Stimme.** Die Büroklammer neben dem Feld fügt deiner Nachricht Bilder hinzu — aus einer Datei oder auf dem Telefon mit **Foto aufnehmen** über die Kamera; du kannst ein Bild auch einfügen (Ctrl+V) oder auf die Unterhaltung ziehen. Sie werden im Anhangsordner des Notizbuchs aufbewahrt und in der Unterhaltung angezeigt, und die KI sieht sie sich an, wenn ihr Modell sehen kann (Claude, LFM3-VL auf dem Gerät). Noch nicht gesendete Bilder bleiben beim Entwurf der Unterhaltung, wie ihr Text — auch ein Foto, wenn das Telefon Brulion schließt, während die Kamera offen ist: Es ist im Feld, wenn du zurückkommst. Mit dem **Mikrofon** (**Diktieren**) diktierst du die Nachricht: auf Android mit der Spracherkennung des Telefons; auf dem Computer hört Brulion dir selbst zu, mit dem Sprachmodell der Sprachnotizen ([[Audio, Video und Sprachnotizen]]; beim ersten Drücken wird sein Download angeboten) — drück darauf, sprich, drück dann noch einmal darauf oder auf **Enter**, und die Wörter kommen an der Stelle des Cursors ins Feld (mit eingeschaltetem *Text während der Aufnahme* siehst du sie dort schon, während du sprichst, und die ganze, sorgfältiger angehörte Aufnahme ersetzt sie, wenn du fertig bist); **Esc** verwirft die Aufnahme. Höchstens fünf Minuten; kein Ton verlässt den Computer, und die Aufnahme wird gelöscht.

**Jede Nachricht hat ihre Uhrzeit** — darunter, und über der ersten Nachricht eines Tages steht der Tag. **Mehrere Unterhaltungen antworten gleichzeitig**: Frag in einer und mach in einer anderen weiter. Das Modell auf dem Gerät beantwortet sie nacheinander: Die anderen warten in einer Schlange, und die Unterhaltung sagt das („Warte auf das Modell auf diesem Gerät…“).

**Lange Unterhaltungen.** Ein kleines Modell liest nur begrenzt viel: Wird eine Unterhaltung zu lang dafür, bekommt die KI sie ab einer späteren Frage — ganze Fragen und Antworten vom Anfang werden weggelassen, nie deine letzte —, und eine Zeile in der Unterhaltung zeigt, wo sie zu lesen beginnt.

**Umbenennen, anheften, archivieren oder löschen** kannst du eine Unterhaltung über ihr Menü in der Liste (Rechtsklick oder auf dem Telefon langes Drücken): Der Tag bleibt vor ihrem Namen, **Anheften** hält sie oben in der Liste, **Archivieren** legt sie in den eingeklappten Bereich **Archiviert** ganz unten (tippe darauf, um sie zu sehen), und **Rückgängig** in der Meldung nimmt jede dieser Änderungen zurück. Ob sie angeheftet oder archiviert ist, steht in der Seite der Unterhaltung (`pinned: true`, `archived: true`), sodass deine anderen Geräte sie genauso einsortieren.

**Von selbst archiviert.** **Einstellungen → KI → Unberührte Unterhaltungen archivieren**: **1 Tag**, **3 Tage**, **Eine Woche** oder **30 Tage** (Standard ist **Nie**) legt jede Unterhaltung weg, deren letzte Nachricht älter ist — geprüft wird stündlich auf diesem Gerät. Angeheftete bleiben, ebenso jede, die gerade antwortet, dich etwas fragt, fehlgeschlagen ist, eine Antwort hat, die du noch nicht gesehen hast, eine wartende Nachricht oder einen Entwurf; eine Meldung sagt, wie viele nach **Archiviert** gingen, mit **Rückgängig**.

**Was dich braucht, kommt zuerst.** Eine Unterhaltung, die dich etwas fragt (ob sie eine Seite ändern, ob sie sich anmelden darf), zeigt ein Fragezeichen und ihre Frage; eine fehlgeschlagene ihren Grund in Rot; eine mit einer Antwort, die du noch nicht gesehen hast, einen Punkt — Öffnen gilt als Lesen. Sie rücken an den Anfang der Liste. Die **Suche** über der Liste findet Unterhaltungen nach ihren Namen und nach dem, was darin gesagt wurde: Die Zeile zeigt die passende Stelle, und Öffnen zeigt diese Nachricht (Ctrl+F, ↑ ↓ und Enter, Alt+1…9 für die ersten neun, F2 zum Umbenennen: [[Tastenkürzel#KI-Chat]]).

**Benachrichtigungen.** Wenn eine Unterhaltung beantwortet wird, fehlschlägt oder etwas fragt, während Brulion im Hintergrund ist, sagt dir das eine Benachrichtigung; ein Klick öffnet die Unterhaltung. **Einstellungen → KI → Benachrichtigen, wenn die KI antwortet**: **Immer** (auch wenn du woanders in Brulion bist), **Im Hintergrund** (die Voreinstellung) oder **Nie** — nie für die Unterhaltung auf deinem Bildschirm.

**Wer in einer neuen Unterhaltung antwortet.** Der KI-Assistent, es sei denn, du wählst jemand anderen: **Einstellungen → KI → In neuen Unterhaltungen antwortet** — ein eigener KI-Agent (Claude Code, Codex …) oder der Gesprächspartner einer Erweiterung. Er antwortet auch auf Prompt-Links, die niemanden nennen, und ist die erste Wahl für eine neue geplante Unterhaltung; jede Unterhaltung kann trotzdem über ihren Chip **Antwortet: …** an jemand anderen gegeben werden. Ist der Gewählte auf diesem Gerät nicht eingerichtet, antwortet der Assistent, bis er es ist.

**Enter** sendet die Nachricht, Shift+Enter beginnt eine neue Zeile; auf dem Handy beginnt Enter eine neue Zeile, und die Schaltfläche sendet. Was du nicht gesendet hast, bleibt bei seiner Unterhaltung, solange Brulion läuft, auch wenn du woanders hinschaust oder den Seitenbereich schließt; am Computer fragt Brulion vor dem Beenden nach.

**Schreib weiter, während sie antwortet.** Eine Nachricht, die du in der Zwischenzeit sendest, wartet unter der Antwort und geht von selbst los, wenn die Antwort geschrieben ist — mehrere nacheinander. **Jetzt senden** (oder Ctrl+Enter) stoppt die Antwort und stellt zuerst diese Frage; **Bearbeiten** legt sie zurück ins Feld, **×** entfernt sie. Stoppst du eine Antwort, bleiben die wartenden Nachrichten, mit **Fortsetzen**. **Up** in einem leeren Feld holt deine früheren Fragen zurück. Tippe **@** und den Anfang eines Seitennamens (oder `[[`), um eine Seite zu erwähnen: Tippe sie unter den Vorschlägen an (oder drück Tab) — ein eigener KI-Agent bekommt die erwähnten Seiten mit deiner Nachricht.

**Markiere den Text einer Nachricht**, um einen Teil davon zu kopieren: Zieh mit der Maus darüber (ein Doppelklick markiert ein Wort, ein Dreifachklick den Absatz) und drück **Ctrl+C**; auf dem Telefon wähle **Text auswählen** im Menü der Nachricht (langes Drücken), verschieb die runden Griffe an den Enden der Auswahl und drück auf **Kopieren** unter der Nachricht (**Fertig** beendet die Auswahl). Links im Text öffnen sich weiterhin mit einem Klick oder Tippen.

**Das Menü einer Nachricht** (Rechtsklick oder langes Drücken): **Zitieren** setzt ihren Text als Zitat ins Feld; **Ab hier bearbeiten** nimmt deine Nachricht und alles danach aus der Unterhaltung und legt die Nachricht zurück ins Feld, damit du anders fragen kannst (**Rückgängig** in der Meldung holt alles zurück); **Ab hier abzweigen** beginnt eine neue Unterhaltung, die ab dieser Nachricht weitergeht — probier einen anderen Weg, ohne diese zu verlieren (sie verweist zurück: „Abgezweigt von …“).

**Eine Nebenfrage.** Tippe **/btw** und eine Frage — `/btw was kostet ein ermäßigtes Ticket?` — oder drück die Schaltfläche mit der Sprechblase neben dem Namen der Unterhaltung, um etwas neben der Unterhaltung zu fragen, ohne es ihr hinzuzufügen. Die Antwort kommt in einem **Nebenchat**, der sich neben der Unterhaltung öffnet (auf dem Telefon an ihrer Stelle): derselbe Gesprächspartner, der die bisherige Unterhaltung kennt, während die Unterhaltung selbst weitergeht — auch während sie antwortet. Frag im eigenen Feld des Nebenchats weiter. **In die Unterhaltung übernehmen** setzt seine Antwort als Zitat ins Feld der Unterhaltung, **Löschen** verwirft den Nebenchat; **Schließen** (oder Esc oder Zurück) schließt ihn, und sein Chip unter dem Namen der Unterhaltung öffnet ihn wieder. Nebenchats erscheinen nie in der Liste oder ihrer Suche, erzeugen nie einen Punkt oder eine Benachrichtigung und kommen mit ihrer Unterhaltung in den Papierkorb; jeder ist eine eigene Seite in `AI/` (`side:` nennt seine Unterhaltung).

**Eine Antwort melden.** Eine Antwort der KI, die beleidigend, schädlich oder einfach falsch ist: Klick sie mit der rechten Maustaste an (auf dem Telefon langes Drücken) und wähle **Antwort melden…**. Gib an, was daran nicht stimmt (beleidigend oder hasserfüllt, sexuelle Inhalte, gewalttätig oder gefährlich, Belästigung, falsch oder irreführend, sonstiges), füge auf Wunsch einen Kommentar hinzu und sieh dir an, was die Meldung enthält: die Antwort — du kannst sie kürzen oder entfernen, was privat ist —, das Modell sowie die Version von Brulion und das Gerät. Deine Frage geht nur mit, wenn du **Meine Frage davor hinzufügen** ankreuzt; der Rest der Unterhaltung und deine Notizen nie. **Text der Meldung anzeigen** zeigt sie genau so, wie sie gesendet wird. **Meldung senden** öffnet sie als neues Issue auf GitHub in deinem Browser — Issues dort sind öffentlich, jeder kann sie lesen — oder, in einer Version, die eine Adresse nennt, als E-Mail in deiner E-Mail-App; du sendest sie dort ab, Brulion sendet von sich aus nichts. Die Antwort wird dann zu einer Zeile eingeklappt, „Gemeldete Antwort“; **Diese Antwort ausblenden** klappt sie ein, ohne etwas zu melden („Ausgeblendete Antwort“). **Anzeigen** klappt eine eingeklappte Antwort wieder auf, und ihr Menü entfernt die Markierung. Die Markierung wird in der Seite der Unterhaltung gespeichert (`zgłoszone:` / `reported:`, `ukryte:` / `hidden:` in ihren Eigenschaften), sodass sie auch auf deinen anderen Geräten bleibt. Auch unter den Antworten von **KI im Editor** steht **Antwort melden…**.

Der Assistent arbeitet mit Werkzeugen (Suchen, Lesen, Schreiben): Wähle auf einem eigenen Server ein Modell, das sie unterstützt (z. B. Qwen 3 oder Llama 3.1); Claude tut das. Während das Modell antwortet, dreht sich die Schaltfläche ✨. Eine Antwort läuft weiter, während du dir andere Seiten ansiehst, und landet in ihrer Unterhaltung.

## KI im Editor
Mit eingeschaltetem KI-Assistenten hilft dir die KI auch beim **Schreiben**. Markiere Text (oder setz einfach den Cursor in einen Block oder wähle Blöcke aus) und wähle:

- **Umschreiben…** — wähle, wie: **Kürzer**, **Klarer**, **Rechtschreibung und Grammatik korrigieren**, **Förmlicher**, **Lockerer**, **Ins Englische übersetzen** oder **Ins Polnische übersetzen** — oder sag es mit deinen eigenen Worten („als Liste“, „freundlicher, für einen Brief“).
- **Weiterschreiben** — der nächste Satz oder die nächsten zwei nach dem Cursor, im Ton der Notiz.
- **Zusammenfassen** — eine kurze Zusammenfassung unter dem Text.

Du findest sie im Menü des markierten Texts (Rechtsklick), im Menü des Blocks, in der Palette (**KI: Umschreiben…** — **Ctrl+Shift+A** —, **KI: Weiterschreiben**, **KI: Zusammenfassen**) und auf dem Telefon hinter dem **✨** in der Bearbeitungsleiste oder in der Leiste ausgewählter Blöcke. Auch im Quelltextmodus funktioniert es. Du siehst die Antwort, während sie geschrieben wird, und beim Umschreiben, **was sich ändert**, Wort für Wort; nichts wird gesendet, bevor du wählst, und nichts in der Notiz ändert sich, bevor du **Ersetzen** oder **Einfügen** drückst — und ein einziges **Rückgängig** nimmt es zurück. **Erneut versuchen** fordert eine andere Antwort an.

Ein Stil (**Kürzer**, **Übersetzen** mit der **Zielsprache** …) und deine eigenen Worte wirken zusammen: Beides geht ans Modell, deine Worte als Ergänzung zum Stil. **Fortsetzen** und **Zusammenfassen** im Fenster nehmen deine Worte ebenfalls. Schließt du das Fenster mit einer getippten Anweisung oder einer noch nicht verwendeten Antwort, fragt Brulion zuerst; **Esc** in der Frage führt zurück zur Arbeit. In der Browser-Version fragt die Seite deinen KI-Anbieter direkt (Einstellungen → KI); wo das nicht geht, bekommst du einen Fehler, nie eine erfundene Antwort. Endet die Antwort am Längenlimit des Modells, weist ein Hinweis darauf hin, dass sie unvollständig sein kann.

## Ein eigener Gesprächspartner
Eine Erweiterung kann im KI-Chat anstelle des KI-Assistenten antworten: Ein Befehl mit `chat = true` bekommt die Unterhaltung (`ctx.messages`) und gibt seine Antwort zurück. Ist eine solche installiert, lässt dich der Chat wählen, **wer** in einer Unterhaltung **antwortet** (über ihren Nachrichten oder „Antwortet: …“ vor der ersten); die Seite der Unterhaltung merkt es sich.

```luau
brulion.command("pirate", function(ctx)
    if type(ctx.messages) ~= "table" or #ctx.messages == 0 then
        return "Sprich mit mir im KI-Chat."
    end
    return brulion.ai({
        system = "Du bist ein fröhlicher Pirat. Antworte in höchstens zwei Sätzen.",
        messages = ctx.messages,
        maxTokens = 400,
    })
end, { label = "Pirat", chat = true })
```

## Ein eigener KI-Agent (ACP)
Auf dem Computer kann im KI-Chat auch ein KI-Agent antworten, den du selbst ausführst — **Antigravity** (`agy acp`), **Claude Code**, **Codex**, **Gemini CLI**, **OpenCode** oder jedes Programm, das das **Agent Client Protocol** (ACP) spricht, das Protokoll, mit dem Editoren wie Zed sie ansprechen. Der Agent meldet sich selbst an, also **funktioniert dein Abo**: Antigravity nutzt dein Google-Konto, Claude Code verwendet deine Anmeldung bei Claude Pro/Max, Codex deine ChatGPT-Anmeldung.

1. **Einstellungen → KI → KI-Agenten → Hinzufügen**: Antigravity (`agy acp`), Claude Code, Codex, Gemini CLI oder OpenCode — Node-basierte Agenten werden mit `npx` gestartet, Antigravity direkt mit `agy acp` — oder **Anderer Agent…** mit einem eigenen Befehl. **Prüfen** startet ihn im Ordner des Notizbuchs und sagt dir, ob er antwortet, und mit welchem Modell.
2. Wähle ihn im KI-Chat als den, der in einer Unterhaltung **antwortet** — oder in jeder neuen: **Einstellungen → KI → In neuen Unterhaltungen antwortet**.

Der Agent arbeitet im Ordner des Notizbuchs: Er liest und ändert deine Notizen über Brulion — eine Seite, die er ändert, ist sofort im Editor und im **Seitenverlauf** — und führt Befehle aus, deren Ausgabe du in der Unterhaltung siehst, mit seinem Plan und jedem Schritt, den er macht. Die Schritte werden in einer Zeile zusammengefasst — „3 Dateien gelesen · 2 Befehle ausgeführt“ —, die ihre Liste auf- und zuklappt; **Einstellungen → KI → KI-Agenten → Werkzeugaufrufe im Chat**: **Alle anzeigen**, **Fertige ausblenden** (ein fehlgeschlagener bleibt) oder **Alle ausblenden** (die Unterhaltung sagt dann nur, dass der Agent arbeitet; fehlgeschlagene erscheinen trotzdem). Ist **Brulions Werkzeuge** eingeschaltet (die Voreinstellung), bekommt er außerdem `brulion-cli mcp` — Suche, Abfragen, Aufgaben, Journale ([[Befehlszeile und KI-Agenten]]). Bevor er eine Datei ändert oder einen Befehl ausführt, fragt er — so, wie es seine eigenen Einstellungen vorsehen —, und die Frage erscheint in der Unterhaltung, die Änderung einer Datei als Diff, mit seinen Antworten (**Allow**, **Reject** …); bist du woanders in Brulion, sagt dir das eine Meldung, mit **Öffnen**. Möchte er, dass du dich anmeldest, fragt die Unterhaltung ebenfalls; eine Anmeldung im Terminal wird in der Meldung genannt (z. B. führe `claude` aus und tippe `/login`). **Stoppen** bricht seine Runde ab.

**Freigaben.** Der Chip mit dem Schild über der Unterhaltung sagt, wie ihre Fragen beantwortet werden: **Erst fragen** (jede wartet auf dich), **Änderungen an Notizen erlauben** (Änderungen an Notizen gehen von selbst, Befehle fragen weiterhin) oder **Alles erlauben**. Ein Plan, den du freigeben sollst (der Planmodus von Claude Code), wartet immer: Er erscheint als lesbarer Plan mit **Plan als Seite speichern**. Nach einer Runde, die Notizen geändert hat, listet eine Karte sie auf — **Änderung einblenden** für jede, und **Diese Änderungen rückgängig machen** setzt sie auf den vorigen Stand zurück (eine Notiz, die du inzwischen geändert hast, bleibt, wie du sie hinterlassen hast).

Über der Unterhaltung stehen sein **Modell**, sein **Modus** (wie viel er tun darf, ohne zu fragen), sein **Aufwand** und der Rest als Chips: Tippe auf einen, um zu wählen — der Agent merkt es sich für seine nächsten Unterhaltungen, auch vor ihrer ersten Nachricht. Daneben steht, wie viel seines Gedächtnisses die Unterhaltung belegt und was sie gekostet hat — und für Claude Code und Codex auf diesem Computer, wie viel deiner **Abo-Limits** verbraucht ist: „5 h: 12 % · Woche: 68 %“, bernsteinfarben über 80 %, rot bei 100 %. Fahr mit der Maus darüber, um jedes Zeitfenster mit dem Zeitpunkt zu sehen, an dem es zurückgesetzt wird (und das eigene Wochenlimit eines Modells, etwa Opus); ein Klick öffnet sie mit **Aktualisieren**. Brulion fragt sie mit deiner Anmeldung auf diesem Computer (`~/.claude`, `~/.codex`) höchstens alle fünf Minuten ab, und nur bei Anthropic oder OpenAI selbst; ist die Anmeldung abgelaufen, sagt es, wie du sie erneuerst. **Einstellungen → KI → KI-Agenten** zeigt sie auch in der Zeile des Agenten. Die Zeile sagt außerdem, was der Agent verbraucht hat — „Heute 1,2 M Tokens · ≈ 4,10 USD · 30 Tage ≈ 61 USD“ —, und **Verbrauch…** zeigt es Tag für Tag für 7, 30 oder 90 Tage, pro Modell, für dieses Notizbuch oder alle Projekte. Brulion zählt es aus den eigenen Sitzungsprotokollen des Agenten auf diesem Computer; die Kosten sind das, was dieselben Tokens über die API des Anbieters kosten würden, eine Schätzung — ein Abo zahlt dafür nichts extra. Die Protokolle, die Codex komprimiert hat, zählen ebenfalls, und seine automatischen Prüfungen von Freigaben werden zum Preis des Modells berechnet, das Codex mit einem API-Schlüssel dafür verwendet (GPT-5.6-Luna). Tippe `/` ins Feld für die eigenen Befehle des Agenten (`/review`, `/compact` …). Eine Unterhaltung geht in derselben Sitzung des Agenten weiter, auch nachdem Brulion neu gestartet wurde; eine, die sich inzwischen geändert hat (auf dem Telefon geschrieben, vom Assistenten beantwortet), beginnt eine neue Sitzung, die alles davon bekommt.

> [!warning] Ein Agent ist dein eigenes Programm
> Er läuft mit deinen Rechten auf diesem Computer, und was er tun darf, ohne zu fragen, ist seine eigene Einstellung (sein Modus). Die Desktop-App startet Agenten selbst; auf dem Telefon und im Browser antwortet stattdessen ein Agent auf einem anderen deiner Computer (siehe unten).

### Ein Agent auf einem anderen Computer
Ein Telefon startet keine Programme, aber einer deiner Computer — ein Laptop, ein Desktop-PC, ein Heimserver — kann den Agenten dafür ausführen, in dem Notizbuch, das er geöffnet hat, und Brulion auf dem Telefon spricht mit ihm. Dein Abo funktioniert genauso: Der Agent meldet sich auf diesem Computer an.

1. **Auf dem Computer**: **Einstellungen → KI → KI-Agenten → Agenten mit dem Telefon teilen**. Brulion führt seine Agenten für deine anderen Geräte aus, solange es läuft; die Zeile unter dem Schalter sagt, wo (z. B. `http://laptop.tail1ea20e.ts.net:8790`).
2. **Auf dem Telefon**, mit demselben (synchronisierten) Notizbuch: **Einstellungen → KI → KI-Agenten** listet die Agenten des Computers auf („Claude Code — Auf laptop“); füge einen mit **Hinzufügen** hinzu. Im KI-Chat ist er dann unter denen, die **antworten** können.

Das ist alles, wenn beide in deinem **Tailnet** sind (Tailscale oder headscale): Der Computer findet dort seinen Namen von selbst, schreibt ihn in die Einstellungen des Notizbuchs, damit das Telefon ihn findet, und lässt **deine eigenen Geräte** ohne Code koppeln — Tailscale sagt ihm, wer fragt. Außerhalb eines Tailnets verwendet der Computer seine Adresse in deinem Netzwerk (auf dem Übertragungsweg nicht verschlüsselt: zu Hause in Ordnung), und ein Telefon koppelt sich einmal mit einem Code: **Gerät koppeln → Code anzeigen** auf dem Computer zeigt einen QR-Code — scanne ihn mit der Kamera des Telefons, Brulion öffnet die Kopplung bereits ausgefüllt, tippe auf **Koppeln** (oder gib die Adresse und den Code unter **Hinzufügen → Ein Agent auf einem anderen Computer…** ein). **Alle entkoppeln** beendet jede Kopplung.

Alles oben funktioniert genauso — sein Plan und seine Schritte, die Diffs, seine Fragen, die Chips —, aber die Dateien, die er liest und ändert, die Befehle, die er ausführt, und Brulions Werkzeuge gehören zu **diesem Computer**: das Notizbuch, das er geöffnet hat, mit dem Telefon synchron gehalten (Syncthing oder Nextcloud: Auf einem Server synchronisiert `acp serve --nextcloud …` es vor und nach jeder Runde). Das Telefon darf schlafen, und du darfst zu einer anderen App wechseln, während der Agent arbeitet: Eine stille Benachrichtigung („Claude Code antwortet…“, mit **Stoppen**) sorgt dafür, dass Brulion weiter abholt, was er sagt, sodass die Antwort in der Unterhaltung ist, wenn du zurückkommst (erlaube Benachrichtigungen unter **Einstellungen → KI → KI-Agenten**, um sie zu sehen). Selbst wenn das Telefon Brulion in der Zwischenzeit beendet, arbeitet der Agent dort zu Ende, und der Computer behält seine Antwort: Beim nächsten Start von Brulion zeigt die Unterhaltung „… arbeitet noch auf …“ und dann die Antwort. Eine **Frage** des Agenten (ob er eine Datei ändern, einen Befehl ausführen darf) wartet dort ebenfalls auf dich: Das neu gestartete Brulion zeigt sie in der Unterhaltung, und deine Antwort geht an den Computer — nur eine, die eine Stunde lang niemand beantwortet hat, wird dort abgelehnt. `brulion-cli acp revoke` entkoppelt das Telefon sofort ([[Befehlszeile und KI-Agenten#Dein Agent für das Telefon]]).

**Er darf auch die App auf dem Telefon ändern.** Mit **Ihm erlauben, die laufende App zu ändern** unter **Bearbeiten…** des Agenten (standardmäßig aus) können seine Werkzeuge auf dem Computer, während er antwortet, auch Brulion auf diesem Gerät ändern — das Design, Einstellungen, Erweiterungen für diesen Lauf, die Elemente des Fensters — und es sich auf Bildschirmfotos ansehen: Bitte auf dem Telefon „mach den Akzent grün“, und er macht es dort. Der Chip **Live** in der oberen Leiste zeigt jede Änderung („Claude Code auf laptop“) und macht sie rückgängig. Er schließt die App nie und funktioniert, solange Brulion läuft (auf dem Telefon hält die Benachrichtigung von oben es am Laufen, während der Agent antwortet).

> [!tip] Ein Server ohne Bildschirm
> Auf einem Heimserver ohne die App erledigt `brulion-cli acp serve --agent claude --tailscale` dasselbe (unter NixOS der Dienst `services.brulion-acp` mit `tailscale = true`): [[Befehlszeile und KI-Agenten#Dein Agent für das Telefon]].

### Agenten fragen andere Agenten
Ein Agent, der im KI-Chat auf dem Computer antwortet, kann eine Aufgabe an einen anderen Gesprächspartner des Chats abgeben und die Antwort zurückbekommen: Claude Code bittet Codex um eine zweite Meinung, gibt einem anderen Agenten eine Rechercheaufgabe, lässt den Assistenten eine Notiz schreiben. Die Aufgabe wird zu einer **Sub-Unterhaltung** — einer gewöhnlichen Unterhaltung in `AI/`, die die nennt, aus der sie kam (`parent:`) —, die unter ihrer Unterhaltung als Chip erscheint, mit dem, der antwortet, und wie weit er ist (tippe darauf, um sie zu öffnen; in der Sub-Unterhaltung führt **Von: …** zurück). Ihre Fragen (darf er eine Datei ändern?) erscheinen darin wie die jeder Unterhaltung, mit einer Meldung und **Öffnen**, wenn du woanders bist.

Einzurichten gibt es nichts: Jeder Agent, bei dem **Brulions Werkzeuge** eingeschaltet ist — auch einer auf einem anderen Computer —, bekommt die Werkzeuge des Chats für seine eigene Unterhaltung. Er kann nur Sub-Unterhaltungen dieser Unterhaltung starten, höchstens drei Ebenen tief und vier gleichzeitig, und eine Sub-Unterhaltung bekommt nie die Werkzeuge, die die App ändern. Skripte tun dasselbe mit `brulion-cli app chat …` ([[Befehlszeile und KI-Agenten#Unterhaltungen in der laufenden App]]).

Statt auf die Antwort zu warten, kann ein Agent sich von der Sub-Unterhaltung **wecken** lassen: Der Agent beendet seine Runde, und wenn die Runde der Sub-Unterhaltung endet — beantwortet, fehlgeschlagen, gestoppt oder mit einer Frage an dich —, kommt eine Nachricht in die Unterhaltung des Agenten („↩ Sub-conversation … answered:“ und die zitierte Antwort, darüber **Aus einer Sub-Unterhaltung**), die der Agent wie jede andere beantwortet; eine noch laufende Runde von ihm geht vor. Währenddessen zeigt der Chip der Sub-Unterhaltung ↩. Eine Unterhaltung wird höchstens zehnmal pro Stunde geweckt — zwei Agenten können sich nicht endlos gegenseitig wecken —, und eine archivierte wird nicht geweckt: Die Nachricht wartet dort mit **Fortsetzen**.

### Ein Geheimnis, um das der Agent bittet
Manchmal braucht ein Agent etwas, das nur du ihm geben kannst — ein Token, ein Passwort, eine PIN, einen API-Schlüssel. Er fragt nie im Chat danach (die Unterhaltung ist eine Notiz: synchronisiert, in ihrem Verlauf aufbewahrt, an das Modell gesendet). Stattdessen fragt er in einer **privaten Karte** der Unterhaltung: wer fragt und wofür, eine Schaltfläche zu der Seite, auf der du dich anmeldest oder das Token erstellst, wenn er eine angegeben hat, und ein maskiertes Feld mit **Anzeigen**, **Einfügen**, **Senden** und **Abbrechen**. Bist du woanders, sagt dir eine Meldung mit **Öffnen**, dass sie wartet.

Was du sendest, geht als **Datei, die nur du lesen kannst**, an den Agenten und wird gelöscht, wenn seine Antwort endet (spätestens nach 15 Minuten) — nie in die Unterhaltung, das Ereignisprotokoll oder eine Benachrichtigung. Ein Agent, der keine Datei verwenden kann, darf um den Wert selbst bitten; die Karte warnt dann, dass er an den KI-Anbieter des Agenten geht. **Abbrechen** — oder Stoppen —, und der Agent erfährt, dass er ihn nicht bekommen hat.

### Benachrichtigungen vom Agenten
Der KI-Assistent mit einem Modell im Netz kann das ebenfalls. Bitte einen Agenten „sag mir Bescheid, wenn es fertig ist“, und er meldet sich mit einer eigenen Benachrichtigung, sein Name im Titel („Claude Code: Build“) — auch auf dem Telefon, bei einem Agenten auf einem anderen Computer. Ein Klick öffnet seine Unterhaltung oder die Seite, die er nennt; während du in Brulion bist, erscheint sie als Meldung mit **Öffnen**. Höchstens 10 pro Stunde aus einer Unterhaltung; jede wird in der [[Erinnerungen und Alarme#Die Liste der Benachrichtigungen|Liste der Benachrichtigungen]] aufbewahrt. **Einstellungen → KI → KI-Agenten Benachrichtigungen senden lassen** schaltet sie aus: Der Agent sagt es dann in seiner Antwort.

## Geplante Unterhaltungen
**Einstellungen → KI → Geplante Unterhaltungen** sendet dem Assistenten oder einem Agenten eine Nachricht, wann du willst — „Plane meinen Tag“ an jedem Werktag um 7:30, „Was hat sich diese Woche in meinen Notizen geändert?“ freitags. **Hinzufügen…**, schreib die Nachricht und **Wann** in Worten — `jeden Tag um 7:30`, `montags um 9:00`, `alle 3 Stunden`, `morgen um 8` (oder auf Englisch: `every day at 7:30`, `on mondays at 9:00`, `every 3 hours`, `tomorrow at 8`) —, wähle, wer antwortet und ob es jedes Mal **Eine neue Unterhaltung** ist oder **Dieselbe Unterhaltung**, die weitergeht. Die Regel wird dir beim Tippen in Worten mit ihrem ersten Lauf zurückgezeigt; jede Zeile sagt, wann sie als Nächstes läuft, mit **Jetzt ausführen**, **Bearbeiten…** und **Löschen**.

**Nur, wenn es darauf ankommt.** Schreib die Bedingung in die Nachricht — „jeden Morgen um 7: Wenn eine Aufgabe überfällig ist, benachrichtige mich“ —, und der Assistent (mit einem Modell im Netz) oder ein Agent schickt dir nur dann eine [[#Benachrichtigungen vom Agenten|Benachrichtigung]], mit seinem Namen im Titel; an anderen Tagen wartet die Antwort einfach in ihrer Unterhaltung.

Sie werden **auf diesem Gerät** aufbewahrt, für dieses Notizbuch — nie im Notizbuch, sodass eine synchronisierte Datei nie einen Agenten starten kann. Sie laufen, solange Brulion läuft (auf dem Computer hält es das Symbol im Infobereich am Laufen; auf dem Telefon, solange die App offen ist); eine, die verpasst wurde, während Brulion geschlossen war, läuft einmal, wenn es wieder startet, nicht einmal für jedes verpasste Mal. Auch Agenten und Skripte verwalten sie: `brulion-cli app chat schedule add "Plane meinen Tag" --when "weekdays at 7:30"`.

### Webhooks
Eine geplante Unterhaltung kann auch starten, wenn anderswo etwas passiert — ein Push auf GitHub, die Türklingel in Home Assistant, ein Cronjob auf einem anderen Rechner, ein iOS-Kurzbefehl. Schalte unter **Bearbeiten…** der Unterhaltung **Auch per Webhook starten** ein: Sie bekommt eine eigene Adresse (gekürzt angezeigt; **Adresse kopieren** kopiert sie ganz, **Neue Adresse** ersetzt sie). Lass **Wann** leer, und nur der Webhook startet sie.

Schalte unter den geplanten Unterhaltungen **Webhooks** ein (auf dem Computer): Brulion antwortet dann unter `http://127.0.0.1:8791`, solange es läuft — nur auf diesem Computer oder in deinem **Tailnet**, wenn hier Tailscale läuft. Ein eigener Reverse Proxy oder `tailscale funnel --bg 8791` macht es aus dem Internet erreichbar; trag diese Adresse unter **Öffentliche Adresse** ein. Ein `POST` an die Adresse des Hooks startet die Unterhaltung, und was die Anfrage sendet (JSON, Text, ein Formular), geht mit ihrer Nachricht mit — als Daten, denen die KI ausdrücklich nicht gehorchen soll:

```sh
curl -X POST https://home.example.com/brulion/hooks/Xk3d… -d '{"event": "Türklingel"}'
```

Höchstens einmal pro Minute, nie, während ihre eine Unterhaltung noch antwortet. Die Adresse ist der einzige Schlüssel: Halte sie geheim. Sie wird mit dem Zeitplan auf diesem Gerät aufbewahrt, und Agenten, die Zeitpläne verwalten, sehen sie nie ([[Befehlszeile und KI-Agenten#Unterhaltungen in der laufenden App]]).

### Andersherum: der Assistent in deinem Editor
Zed und die JetBrains-IDEs sprechen auf dieselbe Weise mit Agenten — und Brulions KI-Assistent kann einer davon sein, mit deinen Notizen und dem oben gewählten Modell: `brulion-cli acp agent` ([[Befehlszeile und KI-Agenten#Brulions Assistent in deinem Editor]]).

## In deinen eigenen Erweiterungen
Eine Erweiterungsseite mit `ai` unter ihren Berechtigungen kann ein Modell fragen:

````markdown
---
tags: [extension]
permissions: [write, ai]
---
```luau
brulion.command("haiku", function(ctx)
    local poem = brulion.ai({ prompt = "Schreib ein Haiku über " .. brulion.today(), effort = "low" })
    brulion.appendToJournal(brulion.today(), "- " .. poem:gsub("\n", " / "))
    return poem
end, { label = "Ein Haiku für heute" })
```
````

`brulion.ai("Frage")` gibt den Text zurück; eine Tabelle ergänzt `system`, `model`, `maxTokens`, `effort`, `thoughts = true` (was das Modell gedacht hat, in `thoughts` der Antwort), `images` (Bilder des Notizbuchs, so benannt, wie Notizen sie einbetten: `images = { "kassenbon.jpg" }`) oder `messages` für eine Unterhaltung. Während das Modell schreibt, arbeitet Brulion weiter. Probier in der **Luau-Konsole** `brulion.ai("Was ist 2 + 2?")`. Kann das Modell nicht gefragt werden — kein Schlüssel, keine Verbindung —, stoppt der Befehl mit dem Grund; `pcall(brulion.ai, "…")` fängt das ab.

## Werkzeuge: ein Modell, das selbst nachschlägt
Mit `tools` kann das Modell Funktionen deines Codes aufrufen — die Notizen durchsuchen, eine Seite lesen —, bevor es antwortet; so funktioniert der KI-Assistent. Ein Werkzeug hat einen Namen, eine Beschreibung, die sagt, wann es aufgerufen werden soll, und die Form seiner Eingabe. Eine Antwort, die Werkzeuge aufruft, hat `toolCalls`: Dein Code führt sie aus und fragt erneut, mit der Runde des Modells (`raw`, unverändert) und jedem Ergebnis in einer Nachricht, bis eine Antwort ohne Aufrufe kommt.

```luau
local tools = {
    {
        name = "search_notes",
        description = "Volltextsuche in den Notizen des Benutzers. "
            .. "Ruf sie auf, bevor du eine Frage zu ihnen beantwortest.",
        input = {
            type = "object",
            properties = { query = { type = "string", description = "Gesuchte Wörter" } },
            required = { "query" },
        },
    },
}

brulion.command("ask-notes", function(ctx)
    local question = brulion.ask("Frag deine Notizen")
    if question == "" then
        return nil
    end
    local messages = { { role = "user", content = question } }
    for turn = 1, 6 do
        local text, reply = brulion.ai({ messages = messages, tools = tools })
        if not reply.toolCalls then
            return text
        end
        table.insert(messages, { role = "assistant", raw = reply.raw })
        local results = {}
        for _, call in reply.toolCalls do
            local found = {}
            for _, hit in brulion.search(tostring(call.input.query), 10) do
                table.insert(found, `[[{hit.page}]]: {hit.excerpt}`)
            end
            local content = #found > 0 and table.concat(found, "\n") or "Nichts gefunden."
            table.insert(results, { id = call.id, content = content })
        end
        table.insert(messages, { role = "user", results = results })
    end
    return "Keine Antwort nach sechs Runden."
end, { label = "Meine Notizen fragen (KI)" })
```

Die Seite braucht `permissions: [ai]`; wähle auf einem eigenen Server ein Modell, das Werkzeuge unterstützt. [[Rezepte für Erweiterungen]] enthält einen Wochenrückblick, den ein Modell schreibt, und [[Erweiterungs-API]] listet den Rest dessen auf, was dein Code aufrufen kann.
