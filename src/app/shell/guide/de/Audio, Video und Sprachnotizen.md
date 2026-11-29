---
tags: [dokumentation]
aliases: [Audio, Video, Sprachnotizen, Aufnahmen, Transkription, "Audio, video and voice notes"]
brulion: document
---
# Audio, Video und Sprachnotizen

Eine Aufnahme oder ein Video in einer Notiz spielt genau dort ab, wo es steht, und eine Sprachnotiz, die du in Brulion aufnimmst, kann zu Text werden — auf dem Gerät, ohne dass irgendein Ton irgendwohin gesendet wird.

## Player in Notizen
Bette einen Ton oder ein Video wie ein Bild ein — füge es ein, zieh es auf die Seite oder wähle es mit `/Bild…` / `/Datei…`: `![[Vorlesung.mp3]]`, `![[Ausflug.mp4]]`. Brulion spielt Aufnahmen in MP3, M4A, WAV, Ogg, Opus, FLAC und 3GP sowie Videos in MP4, WebM, OGV, MOV und MKV ab — die Formate, die Obsidian abspielt, sodass dieselben Notizen in beiden funktionieren.

Der Player hat:
- **Abspielen / Pause** und die Zeit — wo er gerade ist und wie lang die Aufnahme ist (bekannt, bevor du irgendetwas drückst);
- die **Leiste**, um an jede Stelle zu springen: zieh daran oder tippe dorthin, wo du hinwillst;
- die **Geschwindigkeit** — tippe auf **1×** für 1,25×, 1,5×… bis 2× und zurück zu 0,5×;
- den **Ton** — Stummschalten und auf einem Computer daneben die Lautstärke;
- bei einem Video sein erstes Bild, bis es abspielt, und **Vollbild** (`Esc` oder `F` verlässt es; `Space` pausiert, `←` / `→` springen um 5 Sekunden, `M` schaltet stumm);
- **Mehr**: *Im Player öffnen*, *Transkribieren*, *Link zu 1:23 kopieren* (zu dem Moment, an dem er gerade ist), *In anderer App öffnen*.

**Es spielt immer nur einer**: Startest du einen anderen, pausiert der erste — und merkt sich, wo er war, sodass das nächste **Abspielen** dort weitermacht. Eine Aufnahme **spielt weiter, wenn du wegscrollst**, eine andere Seite öffnest oder zum Kalender gehst: Eine kleine Leiste unten zeigt, was gerade spielt, mit Pause und **×** — tippe auf ihren Namen, um die Aufnahme zu öffnen. Ein Video spielt nur dort, wo du es siehst: Scrollst du weg, pausiert es.

Ein Klick auf die Datei im Baum, auf einen Link `[[Vorlesung.mp3]]` oder auf *Im Player öffnen* öffnet die **Player-Ansicht**: das Video groß, die Leiste mit ±10 Sekunden und darunter die Notizen, die die Aufnahme einbetten oder auf sie verlinken.

## Link zu einem Zeitpunkt
Häng `#t=` und die Zeit an den Namen: `![[Vorlesung.mp3#t=1:23]]` startet den Player bei 1:23, `[[Vorlesung.mp3#t=83]]` öffnet die Player-Ansicht bei 83 Sekunden, und `![[Vorlesung.mp3#t=10,20]]` spielt ab 0:10 und pausiert bei 0:20. Sekunden (`#t=83`), Minuten und Sekunden (`#t=1:23`), Stunden (`#t=1:02:03`) und `#t=1m23s` funktionieren alle — dieselbe Schreibweise wie in Webbrowsern und in den Medien-Plugins von Obsidian. *Mehr → Link zu 1:23 kopieren* kopiert einen solchen Link zu dem Moment, an dem die Aufnahme gerade ist, bereit zum Einfügen in deine Notizen.

## Eine Sprachnotiz aufnehmen
Tippe **/Sprachnotiz** (oder `/aufnahme`, `/diktieren`) in einen Block, tippe auf dem Telefon auf das **Mikrofon** in der Leiste über der Tastatur, verwende *Sprachnotiz aufnehmen* in der Befehlspalette (`Ctrl+K`) oder **Sprachnotiz** in der Schnellnotiz. Beim ersten Mal bittet Brulion um das Mikrofon (auf dem Telefon fragt das System). Die Aufnahme beginnt sofort:
- die aufgenommene Zeit und eine Anzeige, wie laut du sprichst (auf Android nimmt das System selbst auf, daher atmet statt der Anzeige ein Mikrofon, während es aufnimmt);
- mit einem heruntergeladenen Sprachmodell (siehe unten) **die Wörter, während du sie sprichst** — eine Vorschau, die alle paar Sekunden wächst;
- **Pausieren** und **Fortsetzen**;
- **Speichern** fügt die Aufnahme in die Notiz ein — dort, wo der Cursor war, oder am Ende der Seite — und aus der Schnellnotiz oder der Palette (außerhalb einer Notiz) ins **heutige Journal**;
- **Abbrechen** (oder `Esc`, die Zurück-Geste) verwirft sie.

Die Aufnahme ist eine gewöhnliche Datei im Anhangsordner, benannt nach ihrer Uhrzeit: `Aufnahme 2026-11-20 18.30.m4a`. Brulion nimmt AAC in M4A auf, wo das Gerät es kann — das spielt überall, auch in Obsidian auf einem iPhone —, sonst Opus in Ogg oder WAV. Eine Aufnahme stoppt nach drei Stunden von selbst.

## Sprache in Text umwandeln
Brulion kann aufschreiben, was gesagt wurde — auf Deutsch, Englisch, Polnisch und in vielen anderen Sprachen — **auf dem Gerät**: Kein Ton verlässt es, und sobald das Modell heruntergeladen ist, brauchst du weder ein Konto noch Internet. Dafür verwendet es Whisper von OpenAI (MIT-Lizenz).

1. Öffne *Einstellungen → Erweiterungen → Sprache* und wähle ein Modell:
   - **Small** (252 MB) — erkennt Polnisch gut genug zum Nachbearbeiten, eine Minute Sprache in Sekunden auf einem Computer; die Voreinstellung;
   - **Base** (78 MB) — schnell auf jedem Gerät, aber ungenau auf Polnisch;
   - **Large Turbo** (547 MB) — am genauesten, auch bei Namen und Zahlen; langsamer, auf einem Telefon dauert eine Minute Sprache eine Weile.
2. Tippe auf **Herunterladen** (am besten über WLAN; du kannst die Seite verlassen, und ein abgebrochener Download macht dort weiter, wo er war).
3. Wähle die **Sprache**: *Automatisch* erkennt sie aus der ersten halben Minute; *Polnisch*, *Englisch* oder *Deutsch* ist für kurze Notizen besser.

Ist **Sprachnotizen transkribieren** eingeschaltet (die Voreinstellung), wird eine Sprachnotiz, die du aufnimmst, von selbst aufgeschrieben. Jede Aufnahme in einer Notiz — auch eine, die du von woanders hast — schreibst du über ihr Menü auf: **Mehr → Transkribieren**. Während es läuft, zeigt der Player, wie weit es ist, mit **Stoppen**; wenn es fertig ist, erscheint der Text **direkt unter der Aufnahme**, als gewöhnliche Blöcke, die du bearbeiten, verschieben oder löschen kannst. Mehrere Aufnahmen werden nacheinander aufgeschrieben.

Eine kurze Notiz wird zu einem Absatz. Eine längere Aufnahme — eine Vorlesung, ein Meeting — wird zu Absätzen aus ganzen Sätzen, und jeder beginnt mit **dem Moment, in dem er gesagt wurde**: `[[Aufnahme 2026-11-20 18.30.m4a#t=83|1:23]]`. Klick auf die Zeit, und die Aufnahme darüber spielt ab dieser Stelle, sodass du den Teil, den du gerade liest, noch einmal hören kannst.

**Text während der Aufnahme** (standardmäßig an, in denselben Einstellungen) zeigt die Wörter unter dem Rekorder, während du sprichst, und im Feld des KI-Chats, während du diktierst. Es ist eine schnelle Vorschau: Sobald du speicherst, wird die ganze Aufnahme noch einmal angehört, sorgfältiger, und dieser Text kommt in die Notiz. Kommt das Gerät nicht mit — die Wörter kommen mehr als zehn Sekunden zu spät —, hört es für diese Aufnahme auf und bleibt mit diesem Modell aus, bis du in den Einstellungen auf **Erneut versuchen** tippst; ein kleineres Modell kommt vielleicht mit.

> [!tip] Wo es funktioniert
> Die Player funktionieren auf dem Computer (Linux, Windows), auf Android und im Browser — dort über den eigenen Player des Browsers, ein Video unter Brulions Menüs; Sprachnotizen werden dort auch aufgenommen (der Browser fragt nach dem Mikrofon), als MP4, WebM oder Ogg, je nachdem, was er aufnimmt. Sprache in Text umwandeln funktioniert dort, wo das Modell auf dem Gerät läuft: im NixOS-Paket, im AppImage, unter Windows und auf Android (nicht im Browser).

## In der Datei
```markdown
- Vorlesung ![[Vorlesung.mp3]]
- Ab dem wichtigen Teil: ![[Vorlesung.mp3#t=12:40]]
- ![[Aufnahme 2026-11-20 18.30.m4a]]
	- Morgen früh Milch und Brot kaufen, dann den Zahnarzt anrufen.
- ![[Vorlesung 2026-11-24 10.00.m4a]]
	- [[Vorlesung 2026-11-24 10.00.m4a#t=0|0:00]] Guten Morgen. Heute sprechen wir darüber, wie Sprache zu Text wird.
	- [[Vorlesung 2026-11-24 10.00.m4a#t=34|0:34]] Zuerst wird die Aufnahme in kurze Fenster zerlegt…
```
