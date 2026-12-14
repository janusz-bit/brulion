---
tags: [dokumentation]
aliases: [brulion-Links, Tasker, Kurzbefehle, URI, Automation]
brulion: document
---
# Automatisierung

Brulion versteht **brulion://-Links**. Ein solcher Link öffnet eine Seite, das heutige Journal oder den Kalender oder fügt eine Notiz, eine Aufgabe mit Erinnerung oder eine neue Seite hinzu — aus einem Lesezeichen im Browser, einem Launcher, einem Tastenkürzel deines Desktops, einem Skript oder einer Automatisierungs-App auf dem Telefon (Tasker, Automate, MacroDroid). Auf dem Telefon gibt es außerdem **Kacheln in den Schnelleinstellungen** und **Verknüpfungen am App-Symbol**.

## Ausprobieren
Öffne **Einstellungen → Automatisierung**. Wähle unter „Link erstellen“, was der Link tun soll, füll die Felder aus und drück **Ausprobieren** — oder **Link kopieren** und füge ihn überall ein, wo ein Link stehen kann.

```text
brulion://daily                                  heutiges Journal
brulion://open?page=Einkaufen&heading=Heute      eine Seite, an ihrer Überschrift
brulion://capture?text=Geschenk%20f%C3%BCr%20Anna  eine Schnellnotiz ins heutige Journal
brulion://task?text=Mama%20anrufen&remind=morgen%20um%2018%20Uhr
brulion://append?page=Einkaufen&heading=Heute&text=Milch
brulion://new?title=Treffen%20mit%20Anna&template=Treffen
brulion://search?query=urlaub
brulion://view?name=calendar
```

Leerzeichen und Umlaute werden als `%20`, `%C3%BC` usw. geschrieben — jede App, die Links erstellt, erledigt das für dich. Ein Pluszeichen `+` in einem Link ist ebenfalls ein Leerzeichen; ein echtes Plus ist `%2B`.

## Was ein Link kann
- **open** — eine Seite (`page=`: ihr Name, Pfad, Alias oder ein Datum), an einer Überschrift (`heading=`), einem Block (`block=`) oder einer Zeile (`line=`). Auch `page=Einkaufen#Heute`, wie ein Link in einer Notiz.
- **daily** — das Journal eines Tages: `date=gestern`, `date=nächsten Freitag`, `date=2026-12-24`; ohne Angabe heute.
- **capture** — eine Schnellnotiz ins heutige Journal; ein Datum im Text macht daraus eine Aufgabe mit Erinnerung, wie bei der Schnellnotiz der App. Ohne `text=` öffnet der Link nur das Fenster der Schnellnotiz.
- **append**, **prepend** — Text am Ende oder am Anfang einer Seite (`page=`), eines Abschnitts (`heading=`), unter einem Block (`block=`) oder im Journal eines Tages (`date=`; ohne `page` und `date` im heutigen).
- **task** — eine Aufgabe: `text=` und dazu `due=`, `remind=`, `alarm=`, `every=` (z. B. `jede Woche`), `priority=` — in Worten, auf Englisch oder in deiner Sprache (Prioritäten auf Englisch, Deutsch oder Polnisch: `höchste`, `hoch`, `mittel`, `niedrig`, `niedrigste`, `keine`; Umlaute darfst du ausschreiben, `hoechste`). Ohne sie wird ein Datum im Text verwendet, wie bei der Schnellnotiz.
- **new** — eine neue Seite: `title=`, `folder=`, `template=` (eine Seite aus deinem Vorlagenordner), `text=`. Eine Seite mit diesem Namen wird nie überschrieben — sie öffnet sich einfach.
- **search**, **view** — nach etwas suchen oder eine Ansicht öffnen: `journals`, `calendar`, `tasks`, `habits`, `graph`, `pages`, `tags`, `settings`.
- **run** — ein Befehl einer Erweiterung, die du auf diesem Gerät freigegeben hast (`extension=` und `command=`).
- **chat** — eine neue Unterhaltung im KI-Chat mit einem Prompt in ihrem Feld (`prompt=`, höchstens 8.000 Zeichen), zu einer Seite (`page=`), beantwortet von einem Agenten oder einer Erweiterung, die auf diesem Gerät eingerichtet ist (`partner=acp:claude`). Sie wird **nie von selbst gesendet**: Du liest sie und drückst auf Senden. Zeichen, die niemand sehen kann (solche mit Nullbreite, Richtungsmarkierungen, Unicode-Tags), werden vorher entfernt, und die Unterhaltung warnt, dass sie Anweisungen versteckt haben könnten. **Prompt-Link kopieren** im Menü einer Nachricht (Rechtsklick oder langes Drücken) und **KI: Prompt-Link kopieren** in der Palette erstellen einen solchen Link.

Bei mehreren Notizbüchern wählt `vault=` eines nach seinem Namen oder Ordner. Die vollständige Liste der Parameter steht in der Dokumentation für Entwickler (docs/UI.md, „Automation“).

## Sicherheit: der Automatisierungsschlüssel
Ein Link kann von überall kommen — von einer Webseite, aus einer Nachricht, aus einer Notiz, die jemand mit dir synchronisiert hat. Deshalb:
- Ein Link, der etwas **öffnet**, funktioniert sofort: Er ändert nichts.
- Ein Link, der etwas **schreibt**, zeigt zuerst **„Über einen Link schreiben?“**: wo er schreiben würde und was genau. Nichts wird gespeichert, bevor du auf **Schreiben** drückst.
- Deine eigenen Automatisierungen überspringen diese Frage mit dem **Automatisierungsschlüssel** des Notizbuchs: **Einstellungen → Automatisierung → Schlüssel erstellen**, dann häng `&key=…` an den Link an (oder hake unter „Link erstellen“ „Mit dem Schlüssel“ an). Halte den Schlüssel geheim wie ein Passwort. Er bleibt auf diesem Gerät und wird nie synchronisiert; **Neuer Schlüssel** macht den alten ungültig.
- **Links ohne Schlüssel** in denselben Einstellungen: **Fragen** (Standard), **Nur öffnen** (Schreiben nur mit dem Schlüssel) oder **Aus**.
- Ein Link löscht nie etwas und überschreibt nie eine Seite: Er fügt nur einen Block hinzu oder erstellt eine Seite mit einem freien Namen. Der Befehl einer Erweiterung läuft nur, wenn du die Erweiterung freigegeben hast. Ein Prompt-Link füllt nur das Feld des Chats.

## Auf einem Computer
- **Linux**: Der Desktop-Eintrag von Brulion nimmt brulion://-Links an, daher funktioniert `xdg-open 'brulion://daily'`, ebenso ein Tastenkürzel von GNOME oder KDE mit diesem Befehl. Ein laufendes Brulion kommt in den Vordergrund und führt den Link aus.
- **Windows**: Das Installationsprogramm registriert brulion://-Links: `start brulion://daily`, der Ausführen-Dialog (Win+R), eine Desktop-Verknüpfung mit einer brulion://-Adresse als Ziel.
- **Befehlszeile**: `brulion-cli uri run 'brulion://append?…'` schreibt ganz ohne die App, `brulion-cli uri open '…'` übergibt einen Link an die laufende App, `brulion-cli uri build …` baut einen für dich — siehe [[Befehlszeile und KI-Agenten]].

## Auf dem Telefon (Android)
- **Kacheln in den Schnelleinstellungen**: Öffne die Schnelleinstellungen, bearbeite die Kacheln (der Stift) und zieh **Schnellnotiz** und **Neue Aufgabe** zu ihnen. Ein Tippen öffnet ein kleines Fenster über dem, was gerade auf dem Bildschirm ist; die Notiz oder Aufgabe kommt sofort ins heutige Journal, ohne dass Brulion geöffnet wird.
- **Verknüpfungen am Symbol**: Drück lange auf das Symbol von Brulion: **Schnellnotiz**, **Neue Aufgabe**, **Heutiges Journal**, **Suche** — zieh eine davon auf den Startbildschirm, um sie dort zu behalten.
- **Tasker, Automate, MacroDroid**: Sende den Intent mit der Aktion `io.github.januszbit.brulion.action.RUN` an das Paket `io.github.januszbit.brulion`. Setz den Link in das Feld *Data* des Intents und den Text und den Schlüssel in Extras:

```text
Aktion:   io.github.januszbit.brulion.action.RUN
Data:     brulion://append?page=Einkaufen&heading=Heute
Extra:    text:%CLIP
Extra:    key:%BRULION_KEY
Ziel:     Broadcast Receiver   (Klasse io.github.januszbit.brulion.android.AutomationReceiver)
```

Mit dem Schlüssel wird die Notiz im Hintergrund geschrieben, selbst wenn Brulion geschlossen ist, und eine Aufgabe mit Uhrzeit bekommt sofort ihre Erinnerung. Brulion antwortet mit dem Broadcast `io.github.januszbit.brulion.action.RESULT` (`ok`, `error` und mit dem Schlüssel auch `path` und `line`) — in Tasker das Ereignis „Intent Received“. Eine Anfrage, die etwas öffnet oder keinen Schlüssel hat, braucht stattdessen das Ziel *Activity* (`io.github.januszbit.brulion.android.AutomationActivity`): Brulion kommt in den Vordergrund und fragt zuerst nach.

## Im Browser
Drück unter **Einstellungen → Automatisierung → Links in diesem Browser** auf **Erlauben**: Links, die mit `web+brulion:` beginnen, öffnen dann dieses Brulion (`web+brulion://daily`). Der Rest funktioniert genauso.
