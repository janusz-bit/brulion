---
tags: [dokumentation]
brulion: document
---
# Sicherungen

Brulion kann dein Notizbuch von selbst sichern: ganz normale ZIP-Archive mit deinen Dateien. Der Versionsverlauf hilft, wenn du eine einzelne Notiz kaputt machst; eine Sicherung hilft, wenn mehr auf einmal kaputtgeht. Alles richtest du unter **Einstellungen → Sicherungen** ein (oder „Sicherungen“ in der Befehlspalette).

## Was eine Sicherung enthält
Alle Notizen und Anhänge Byte für Byte, die eigenen Datendateien des Notizbuchs in `.brulion/` — die Einstellungen des Notizbuchs (`.brulion/config.json`), das persönliche Wörterbuch (`.brulion/dictionary.txt`) und die Kommentare eines geteilten Notizbuchs (`.brulion/comments/*.md`) — sowie leere Ordner. Nicht enthalten sind der Papierkorb, `.git`, temporäre Dateien und andere Ordner, die Brulion überspringt (zum Beispiel `.obsidian` und `logseq`). Du kannst eine Sicherung mit jedem beliebigen Programm entpacken — Brulion brauchst du dafür nicht.

## Zeitplan
- **Automatische Sicherungen** sind standardmäßig eingeschaltet; im Browser sind sie standardmäßig ausgeschaltet (siehe unten).
- **Wie oft:** täglich oder wöchentlich. Brulion prüft das, wenn es das Notizbuch öffnet, und stündlich, solange es läuft. Hat sich seit der letzten Sicherung nichts geändert, erstellt es keine neue.
- **Wie viele behalten:** Die ältesten Sicherungen verschwinden erst, nachdem eine neue erfolgreich gespeichert wurde. Brulion löscht nur Sicherungen dieses Notizbuchs (jede Sicherung hält fest, aus welchem Notizbuch sie stammt); andere Dateien im Ordner lässt es in Ruhe.
- **Unvollständige Sicherung:** Lässt sich eine Datei nicht lesen, wird die Sicherung ohne sie erstellt, und die Liste und die Einstellungen sagen das. Eine solche Sicherung verdrängt keine vollständigen, und am nächsten Tag versucht es Brulion erneut. Verschwindet während einer Sicherung das ganze Laufwerk mit dem Notizbuch, gibt es gar keine Sicherung.
- **Jetzt Sicherung erstellen** erstellt sofort eine Sicherung, auch wenn sich nichts geändert hat.

## Wo Sicherungen aufbewahrt werden
Standardmäßig im privaten Ordner der App auf diesem Gerät, für jedes Notizbuch getrennt. Die Synchronisierung verbreitet sie nicht, daher **schützt dich eine Sicherung auf demselben Laufwerk nicht vor einem Ausfall des Laufwerks**. Auf einem Computer und auf Android kannst du einen anderen Ordner wählen, zum Beispiel auf einem USB-Stick. Ein Ordner innerhalb des Notizbuchs ist nicht erlaubt: Die Synchronisierung würde die Sicherungen verbreiten, und jede neue würde die vorherigen enthalten.

Bewahren zwei Notizbücher mit demselben Namen ihre Sicherungen in einem Ordner auf, sind die Sicherungen des zweiten in der Liste als „nicht aus diesem Notizbuch“ markiert: Brulion löscht sie nicht von selbst, und das Wiederherstellen oder Löschen einer solchen Sicherung braucht eine eigene Bestätigung. Sicherungen eines Notizbuchs aus der Zeit, bevor es in einen anderen Ordner verschoben wurde, sehen genauso aus.

Ist der Ordner nicht da (ein abgestecktes Laufwerk), zeigt Brulion das in den Einstellungen und im Ereignisprotokoll an und lässt ältere Sicherungen in Ruhe. Die Sicherung wird bei der nächsten Prüfung erstellt, nachdem das Laufwerk angeschlossen ist.

### Android
Im privaten Ordner der App siehst du die Sicherungen nur in Brulion; mit der Schaltfläche **Teilen** neben einer Sicherung kannst du sie weitergeben. Beim Deinstallieren der App wird dieser Ordner samt den Sicherungen gelöscht. Ein anderer Ordner braucht die Berechtigung „Zugriff auf alle Dateien“. Cloud-Laufwerke werden nicht unterstützt — Brulion sagt dir das, wenn du eines auswählst.

### Browser
**Die Sicherungen liegen im Speicher dieses Browsers: Wenn du seine Daten löschst, werden sie zusammen mit deinen Notizen gelöscht.** Um eine Sicherung an einem anderen Ort zu haben, verwende die Schaltfläche **Herunterladen**. Jede Sicherung belegt Platz, der der Website zugeteilt ist, und bei jedem Öffnen Arbeitsspeicher, deshalb sind automatische Sicherungen hier standardmäßig ausgeschaltet, und du kannst höchstens drei behalten. Eine Sicherung, die nicht passt, wird einfach nicht erstellt; die älteren bleiben.

## Wiederherstellen
Wähle neben einer Sicherung in der Liste **Wiederherstellen**. Brulion prüft zuerst die ganze Sicherung und zeigt, wie viele Dateien es ersetzen wird, wie viele zurückkommen und wie viele in den Papierkorb gehen, weil die Sicherung sie nicht enthält. Dateien mit demselben Inhalt überspringt es. Nachdem du bestätigt hast:

1. Speichert es die geöffneten Notizen und wartet, bis eine laufende Synchronisierung mit Nextcloud abgeschlossen ist; bis die Wiederherstellung fertig ist, beginnt keine neue.
2. Erstellt es eine **Sicherheitskopie** des aktuellen Stands. Schlägt das fehl oder erfasst sie eine Datei nicht, die die Wiederherstellung ändern würde, stellt es nichts wieder her.
3. Schreibt es die Dateien aus der Sicherung; ersetzte Notizen bleiben im Versionsverlauf, andere Dateien nur in der Sicherheitskopie. Eine Datei, die es nicht lesen kann, überschreibt es nicht.
4. Verschiebt es überzählige Dateien in den Papierkorb — nur wenn alle Schreibvorgänge geklappt haben. Bei einer unvollständigen Sicherung bleiben überzählige Dateien, wo sie sind. `.brulion/config.json`, `.brulion/dictionary.txt` und `.brulion/comments/*.md` werden wiederhergestellt, wenn sie in der Sicherung enthalten sind, gehen aber nie in den Papierkorb, wenn sie in einer älteren Sicherung fehlen (nach dem Wiederherstellen lädt das persönliche Wörterbuch automatisch neu).

Unterbricht das Schließen des Notizbuchs oder der App eine Wiederherstellung, ist das Notizbuch nur teilweise wiederhergestellt. Brulion sagt dir das beim nächsten Öffnen und verweist dich auf die Sicherheitskopie; bis du bestätigst, dass du dich darum gekümmert hast, erstellt es keine automatischen Sicherungen. Viele gelöschte Dateien verschwinden nicht sofort vom Server: Nextcloud bittet wie immer in der Synchronisierungszentrale um eine Bestätigung. Syncthing kann Brulion nicht pausieren. Wiederherstellen kannst du eine Sicherung aus der Liste im gewählten Ordner oder eine, die du als Datei auswählst (siehe unten); das Importieren einer beliebigen anderen ZIP-Datei ist eine eigene Funktion — siehe [[Import und Export|Import und Export]].

Eine Sicherung, die nur einen Ordner oder nur Datendateien in `.brulion/` (Einstellungen, Wörterbuch oder Kommentare) enthält, stellt Brulion nicht wieder her, weil sie das Notizbuch nur leeren würde. Auf einem Telefon (und auf anderen Laufwerken, die Groß- und Kleinschreibung nicht unterscheiden) lehnt es auch eine Sicherung mit Namen ab, die sich nur in der Groß-/Kleinschreibung unterscheiden, zum Beispiel `Plan.md` und `plan.md` — entpacke eine solche Sicherung von Hand.

Eine Datei jeder Größe wird gesichert und wiederhergestellt: Brulion liest und schreibt eine große Datei in Stücken, sodass selbst mehrere Gigabyte nicht in den Arbeitsspeicher passen müssen (es braucht nur Platz auf dem Datenträger).

## Eine Sicherung wiederherstellen, die nicht in der Liste steht
Unter der Liste öffnet **Aus einer Datei wiederherstellen…** jede beliebige Sicherung von Brulion: eine von einem anderen Gerät, eine, die du im Browser heruntergeladen hast, oder eine aus einem Ordner, den Brulion nicht beobachtet. Wähle die ZIP-Datei aus; Brulion prüft, ob es wirklich eine Sicherung von Brulion ist (sie trägt die Markierung, die Brulion auf seine eigenen setzt — jede andere ZIP-Datei wird abgelehnt, für die gibt es den Import) und ob sie nicht abgeschnitten ist, wie nach einem unterbrochenen Download oder Kopiervorgang. Dann zeigt es, was die Datei enthält und was die Wiederherstellung tun würde, und macht genau so weiter wie bei einer Sicherung aus der Liste, die Sicherheitskopie eingeschlossen. Die gewählte Datei wird nicht verändert. Stammt sie aus einem anderen Notizbuch, sagt das der Dialog — die Wiederherstellung ersetzt die Notizen dieses Notizbuchs durch die des anderen, also sei sicher, dass du das willst. Auf Android wird eine Datei von einem Cloud-Laufwerk zuerst in den Cache der App kopiert.
