---
tags: [dokumentation]
aliases: [Verschlüsselung, Verschlüsselte Notizen, Passwort, App-Sperre, PIN, Meld Encrypt, Datenschutz, Privacy and encryption]
brulion: document
---
# Datenschutz und Verschlüsselung

Brulion hat zwei Arten von Schutz, für zwei verschiedene Sorgen:

- **Verschlüsselte Notizen** — eine Seite oder ein Teil einer Seite, nur mit einem Passwort lesbar. Die Datei auf der Festplatte, die Kopien auf deinen anderen Geräten, der Synchronisierungsserver und die Sicherungen enthalten nur unleserlichen Zeichensalat. Nutze sie für Passwörter, PINs, ein Tagebuch — alles, was niemand sonst lesen soll, selbst wenn er an den Ordner des Notizbuchs kommt.
- **App-Sperre** — eine PIN (oder Fingerabdruck, Gesicht oder Displaysperre des Telefons) vor der ganzen App auf diesem Gerät. Sie hält jemanden, der dein entsperrtes Telefon oder deinen Computer in der Hand hat, aus Brulion heraus; die Notizen selbst bleiben gewöhnliche Dateien.

## Verschlüsselter Text auf einer Seite
Markiere den Text und wähle dann **Auswahl verschlüsseln…** im Menü des Textes (Rechtsklick oder langes Drücken), oder tippe `/verschlüsseln` für neuen verschlüsselten Text an der Cursorposition. Wähle ein Passwort, gib es zweimal ein und, wenn du magst, einen **Hinweis** — der Hinweis wird nicht verschlüsselt, alle können ihn lesen.

Der Text wird zu einem gesperrten Chip: 🔒 mit dem Hinweis oder „Verschlüsselt“. Klick darauf und gib das Passwort ein, um ihn zu lesen. Im Fenster, das sich dann öffnet, kannst du:
- den Text ändern und **Speichern** — er wird mit demselben Passwort erneut verschlüsselt;
- ihn **Kopieren** (unter Android 13 und neuer und in Zwischenablage-Managern, die das beachten, wird die Kopie als vertraulich markiert — in der Zwischenablage ist sie trotzdem nicht verschlüsselt);
- unter **…**: **Passwort ändern…** oder **Dauerhaft entschlüsseln…** (der Klartext kommt zurück in die Seite).

In der Datei steht der Chip als `%%🔐γ 💡Hinweis💡…🔐%%` — in der Leseansicht von Obsidian ist er wie ein Kommentar verborgen. Schalte beim Verschlüsseln **In der Leseansicht von Obsidian ein Schloss anzeigen** ein, um stattdessen `🔐γ … 🔐` zu bekommen, das Obsidian als anklickbares 🔐 zeigt.

## Verschlüsselte Seiten
Auch eine ganze Seite lässt sich verschlüsseln: im Menü der Seite **…** → **Seite verschlüsseln…** (oder über die Befehlspalette). Die Seite wird zu `Name.mdenc`, und alle Links auf sie ziehen mit; ihr früherer unverschlüsselter Versionsverlauf auf diesem Gerät wird automatisch gelöscht, damit keine Klartextkopien auf der Festplatte zurückbleiben. Eine neue verschlüsselte Seite: **Neue verschlüsselte Seite…** in der Befehlspalette oder im Menü eines Ordners in der Seitenleiste.

Eine verschlüsselte Seite zeigt ein Schloss, bis du ihr Passwort eingibst; dann öffnet sie sich im Editor wie jede andere Seite, und alles, was du schreibst, wird verschlüsselt gespeichert. Das Menü der Seite hat **Passwort ändern…**, **Dauerhaft entschlüsseln…** und **Seite sperren**. Eine verschlüsselte Seite wird nicht exportiert, gedruckt oder als QR-Code gezeigt — entschlüssele sie zuerst dauerhaft, wenn du das brauchst.

Auch ein **Tag des Journals** lässt sich verschlüsseln. Schnellnotizen, neue Aufgaben, Trainings und was du teilst oder in einem Widget eingibst, kommen auf diese Seite, solange sie entsperrt ist, verschlüsselt wie der Rest. Ist sie gesperrt, sagt Brulion das, und dein Text bleibt dort, wo du ihn eingegeben hast: Entsperre die Seite und speichere noch einmal. Was du in einem Widget eingibst, wartet und kommt von selbst auf diese Seite, sobald du sie entsperrst, auch an einem späteren Tag. Was du dort hinzufügst, erscheint nicht in den Aufgaben, und eine Erinnerung dort klingelt nicht; Brulion sagt es dir, wenn du eine hinzufügst. Hat ein Tag sowohl eine normale als auch eine verschlüsselte Seite, zeigt das Journal die normale, und neuer Text kommt dorthin.

## Passwörter merken
Ein eingegebenes Passwort merkt sich Brulion eine Weile, sodass sich der nächste verschlüsselte Text oder die nächste Seite mit demselben Passwort ohne Nachfrage öffnet. Nach **5 Minuten** ohne Nutzung verschlüsselter Notizen (Einstellungen → Datenschutz: 1 Minute bis 1 Stunde oder nie; bei **Jedes Mal fragen** wird kein Passwort gemerkt, und eine geöffnete Seite sperrt sich nach 5 Minuten) werden alle Passwörter vergessen, und geöffnete verschlüsselte Seiten sperren sich wieder — ebenso, wenn die App-Sperre greift, wenn du das Notizbuch schließt, und mit dem Befehl **Verschlüsselte Notizen sperren**. Was du auf einer geöffneten Seite eingibst, wird gespeichert, bevor sie sich sperrt. Läuft die Zeit ab, wird ein noch nicht gespeicherter Kommentar oder eine Zeichnung ausgeblendet und ist nach dem Entsperren der Seite wieder da; beim Sperren von Hand wird beides verworfen. Passwörter werden nirgends gespeichert.

> [!warning] Ein vergessenes Passwort lässt sich nicht wiederherstellen
> Niemand — weder Brulion noch sein Autor — kann den Text ohne das Passwort öffnen. Bewahre es an einem sicheren Ort auf.

## Funktioniert mit Obsidian
Brulion liest und schreibt das Format des Obsidian-Plugins **Meld Encrypt**: Dieselben Notizen öffnen sich in beiden Apps mit demselben Passwort. Brulion liest jedes Format, das Meld Encrypt je geschrieben hat (auch die älteren Markierungen `α` und `β` und `.mdenc`-Dateien der Versionen 1.0 und 2.0), und schreibt das aktuelle (`γ`, Dateiversion 3.0: AES-256-GCM mit einem Schlüssel aus PBKDF2-SHA512, 220 000 Runden). Ein älterer Text wird beim Speichern auf das aktuelle Format gebracht.

## Was lesbar bleibt
- Der Name und der Ordner der Seite, der Hinweis und die Tatsache, dass etwas verschlüsselt ist. Die Suche findet keine Wörter in verschlüsseltem Text, Links und Tags darin erscheinen nicht als Rückverweise oder Tags, und Erinnerungen und Aufgaben darin klingeln nie und tauchen nicht in den Aufgaben auf.
- Kopien von **vor** der Verschlüsselung — Sicherungen, Versionen auf anderen Geräten, der Verlauf eines Synchronisierungsservers — bleiben, wie sie waren.
- Solange eine Seite entsperrt ist, steht ihr Text im Arbeitsspeicher der App (so liest du ihn ja).

## Synchronisierung
Verschlüsselter Text ist gewöhnlicher Text in der Datei, daher führt die Synchronisierung ihn wie jede Zeile zusammen: Änderungen an verschiedenen Stellen einer Seite werden zusammengeführt; haben zwei Geräte denselben verschlüsselten Text geändert, bleiben beide Versionen als Konflikt erhalten, wie bei jeder anderen Zeile. Eine ganze verschlüsselte Seite, die auf zwei Geräten gleichzeitig geändert wurde, bleibt in beiden Versionen erhalten (als Konfliktkopie), nie vermischt. Eine verschlüsselte Seite, die auf einem anderen Gerät mit einem **anderen** Passwort geändert wurde, sperrt sich hier und wird nie überschrieben — entsperre sie mit dem neuen Passwort.

Das ganze Notizbuch lässt sich auch auf dem Nextcloud-Server unlesbar halten: [[Synchronisierung#Ende-zu-Ende-Verschlüsselung|Ende-zu-Ende-Verschlüsselung]]. Jeder Name wird mit AES-256-SIV verschlüsselt und jede Datei mit AES-256-GCM in Stücken von 64 KiB unter einem eigenen Schlüssel; der Schlüssel des Notizbuchs ist zufällig und liegt auf dem Server, versiegelt mit deinem Passwort (PBKDF2-HMAC-SHA-512, 600 000 Runden) und mit dem Wiederherstellungsschlüssel, und auf jedem Gerät in einer Datei, die nur Brulion lesen darf.

## App-Sperre
Einstellungen → **Datenschutz** → **PIN festlegen…** (4 bis 16 Ziffern). Auf einem Telefon kannst du stattdessen die Sperre des Telefons nutzen: **Sperre des Telefons verwenden** — deinen Fingerabdruck, dein Gesicht oder die PIN, das Muster oder das Passwort des Telefons.

Du wählst, wann Brulion sich sperrt: beim Start, nachdem du es verlassen hast (sofort, nach 1, 5 oder 15 Minuten oder nach einer Stunde), und auf einem Computer auch nach einer Weile ohne Taste, Klick oder Berührung. **Jetzt sperren** (in den Einstellungen oder **Brulion sperren** in der Befehlspalette) sperrt sofort. Im gesperrten Zustand:
- ist nichts von deinen Notizen zu sehen, auch nicht in eigenen Fenstern; die verschlüsselten Notizen sperren sich ebenfalls;
- zeigen Erinnerungen nur „Erinnerung“ und die Uhrzeit (**Text der Notiz in Benachrichtigungen verbergen**);
- zeigen unter Android die Widgets auf dem Startbildschirm „Brulion ist gesperrt“ (schnelles Hinzufügen funktioniert weiterhin), und der Bildschirm von Brulion fehlt in der Vorschau der letzten Apps; **Bildschirm von Brulion verbergen** → **Immer** blockiert außerdem Screenshots und Bildschirmaufnahmen.

Nach fünf falschen PINs lässt Brulion dich warten — 30 Sekunden, dann länger, bis zu 15 Minuten. Eine vergessene PIN lässt sich nur entfernen, indem du die Einstellungen von Brulion auf diesem Gerät löschst; deine Notizen sind davon nicht betroffen. Ist die Datei der App-Sperre auf dem Gerät beschädigt, öffnet sich Brulion ohne PIN und bittet dich, sie neu festzulegen. Im Browser gibt es nur die PIN.

## Eingebettete X-Beiträge, YouTube-Videos, Medien, Linkvorschauen und Offline-Archivierung
Eingebettete X-Beiträge, YouTube-Videos, Einbettungen von Vimeo, Spotify, SoundCloud und Loom sowie Einbettungen von Bluesky, Reddit, CodePen und Figma erscheinen standardmäßig als Offline-Karten ohne Netzwerkanfragen. Unter **Einstellungen → Editor → Medien & Code** kannst du auf diesem Gerät **Eingebettete X-Beiträge automatisch laden**, **Eingebettete YouTube-Videos automatisch laden**, **Vimeo-, Spotify-, SoundCloud- und Loom-Einbettungen automatisch laden** oder **Bluesky-, Reddit-, CodePen- und Figma-Einbettungen automatisch laden** aktivieren (alle standardmäßig aus und nie synchronisiert). Beim Scrollen in den sichtbaren Bereich wird `platform.twitter.com` (`dnt=true`), `youtube-nocookie.com`, `player.vimeo.com` (`dnt=1`), `open.spotify.com`, `w.soundcloud.com` (`auto_play=false`), `loom.com` (ohne automatische Wiedergabe), `embed.bsky.app`, `embed.reddit.com`, `codepen.io` bzw. `embed.figma.com` kontaktiert und deine IP-Adresse an diesen Server übermittelt. Skripte aus eingefügtem HTML laufen nie. Jede Karte lässt sich jederzeit zurück auf **Offline-Karte** stellen; das Deaktivieren der Einstellung entfernt automatisch geladene Rahmen sofort. Optionale Linkvorschauen (OpenGraph) und ausdrückliche Aktionen zum **Offline-Archivieren** rufen nur öffentliche `http://`-/`https://`-URLs mit Blockierung privater/Loopback-IPs (SSRF-Schutz) ab und speichern Metadaten lokal. Bei aktiver App-Sperre, in gesperrten verschlüsselten Notizen und in statischen HTML-/PDF-Exporten wird nichts automatisch geladen.

Siehe auch: [[Synchronisierung|Synchronisierung]], [[Sicherungen|Sicherungen]], [[Dateiformat|Dateiformat]].
