---
tags: [dokumentation]
brulion: document
---
# Synchronisierung

Brulion hat keinen eigenen Server. Deine Notizen sind ein ganz normaler Ordner, also synchronisierst du ihn mit dem, was dir gefällt. Gespeichert wird immer lokal und sofort; die Synchronisierung läuft im Hintergrund und hält dich nie beim Schreiben auf.

## Syncthing (empfohlen für die Offline-Arbeit)
1. Gib den Ordner des Notizbuchs in Syncthing frei (auf Android: Syncthing-Fork).
2. Wähle auf jedem Gerät in Brulion denselben Ordner (auf Android z. B. `/storage/emulated/0/Brulion` und die Berechtigung „Zugriff auf alle Dateien“; die App aus Google Play: siehe unten).
3. Ändert sich dieselbe Notiz auf zwei Geräten, hinterlässt Syncthing eine Kopie `*.sync-conflict-*`. Brulion zeigt sie nicht als Seite, sondern in der Synchronisierungszentrale als **Konflikt zum Zusammenführen** — auch die Kopie einer Zeichnung, die du mit der Schaltfläche **Zeichnungen zusammenführen** zusammenführst, oder eines Canvas (**Canvas zusammenführen**).

Auf Wunsch zeigt Brulion den Status aus der API von Syncthing an.

### Ein auf dem Telefon gewählter Ordner (die App aus Google Play)
Brulion aus Google Play hat keinen „Zugriff auf alle Dateien“. Sein Notizbuch liegt im eigenen Speicher der App, und Brulion hält es mit einem Ordner synchron, den du im Ordnerdialog des Telefons auswählst — zum Beispiel mit dem, den Syncthing-Fork synchronisiert:

1. Tippe auf dem Startbildschirm auf **Ordner auswählen…** (oder, in einem Notizbuch, das schon im Speicher der App liegt: Synchronisierungszentrale → **Syncthing** → **Ein Ordner auf diesem Telefon** → **Ordner auswählen…**).
2. Wähle den Ordner aus und erlaube Brulion, ihn zu verwenden. Beim ersten Mal kopiert Brulion die Notizen des Ordners in sein Notizbuch und öffnet es.
3. Von da an gehen Änderungen in beide Richtungen: ein paar Sekunden nach deinen Bearbeitungen, alle paar Minuten, wenn du zur App zurückkehrst und — während sie geschlossen ist — mit der Prüfung der Erinnerungen im Hintergrund. Änderungen, die auf beiden Seiten gleichzeitig gemacht wurden, werden wie bei Nextcloud zusammengeführt; geht das nicht, bleiben beide Versionen als Konflikt zum Zusammenführen erhalten.

Das vollständige APK von GitHub oder F-Droid kann das auch (für ein Notizbuch im Speicher der App), neben dem direkten Öffnen eines Ordners auf dem Telefon. **Synchronisierung beenden** lässt die Notizen an beiden Orten.

## Nextcloud (WebDAV)
*Einstellungen → Synchronisierung* (oder die Synchronisierungszentrale): die Serveradresse, der Benutzername und ein in Nextcloud erzeugtes **App-Passwort**. Änderungen von mehreren Geräten werden dreiseitig zusammengeführt (Zeichnungen Element für Element und Canvas Karte für Karte, nie Zeile für Zeile), sodass in der Regel nichts verloren geht und du nichts tun musst. Ist ein Zusammenführen unmöglich, bleiben beide Versionen erhalten, und du bekommst die Ansicht zum Zusammenführen.

Server und Konto werden gemeinsam genutzt, aber **das Einschalten der Synchronisierung und der Ordner auf dem Server gehören zum Notizbuch**: Ein anderes Notizbuch (auch diese Dokumentation) startet ohne Synchronisierung. So landen Notizen aus einem Notizbuch nie in einem anderen.

- Brulion schlägt für jedes Notizbuch einzeln einen Ordner auf dem Server vor: für das erste Konto `Notatki`, für weitere Notizbücher ihren Namen (z. B. `Arbeit`, und wenn der schon vergeben ist — `Arbeit 2`). Gib auf einem zweiten Gerät denselben Ordner ein wie auf dem ersten.
- Ein Ordner auf dem Server gehört zu einem Notizbuch: Brulion speichert keinen Ordner, mit dem schon ein anderes Notizbuch auf diesem Gerät synchronisiert (auch keinen Ordner darin oder darüber), und sagt dir, welches Notizbuch das ist.
- Synchronisieren zwei Notizbücher bereits mit einem Ordner (die Versionen 0.3.1–0.3.5 konnten das so einrichten), synchronisiert keines von beiden — weder von selbst noch nach „Jetzt synchronisieren“ —, weil sich ihre Notizen sonst vermischen würden. Der Synchronisierungsstatus (unten in der Seitenleiste) sagt dir, mit welchem Notizbuch der Ordner geteilt wird; wähle in der Synchronisierungszentrale „Anderen Ordner auswählen“ und gib für eines der beiden einen neuen Ordner an (oder schalte darin die Synchronisierung aus).
- **Wer was geändert hat:** Nextcloud bewahrt die früheren Versionen einer Notiz in einem synchronisierten Ordner auf — auch in einem, den du mit anderen Menschen teilst. Der **Versionsverlauf** einer Seite zeigt sie zwischen den Versionen dieses Geräts („Auf dem Server, von ania“, wann); wähle eine aus, um zu sehen, was sich seitdem geändert hat, und **Diese Version wiederherstellen**, um ihren Text zurückzubekommen. Nicht in einem Ende-zu-Ende-verschlüsselten Ordner.
- **Abmelden** schaltet die Synchronisierung in allen Notizbüchern auf diesem Gerät aus, weil das App-Passwort gemeinsam genutzt wird; schalte sie nach dem erneuten Anmelden in jedem Notizbuch einzeln wieder ein. Ebenso schaltet das Speichern eines anderen Servers oder Benutzers sie in den anderen Notizbüchern aus — keines davon beginnt von selbst, Notizen an das neue Konto zu senden.

Betreffen Löschungen viele Dateien auf einmal, werden sie zurückgehalten, bis du entscheidest — ein Schutz vor Versehen.

Verschwinden plötzlich alle zuvor synchronisierten Notizen aus dem Ordner des Notizbuchs (eine verlorene Speicherkarte, ein von einem anderen Programm geleerter Ordner), pausiert Brulion die Synchronisierung, statt die Notizen auch auf dem Server zu löschen: „Synchronisierung pausiert: Der Ordner des Notizbuchs sieht leer aus“. Sind die Ordner die richtigen, holt **Notizen vom Server herunterladen** in der Synchronisierungszentrale sie zurück — diese Synchronisierung funktioniert wie die allererste: Was nur auf einer Seite ist, wird auf die andere kopiert, und nirgends wird etwas gelöscht.

### Ende-zu-Ende-Verschlüsselung
Unter dem Nextcloud-Konto sorgt die Karte **Ende-zu-Ende-Verschlüsselung** dafür, dass der Server das Notizbuch nicht lesen kann: Namen und Dateien werden auf diesem Gerät verschlüsselt, bevor sie gesendet werden, sodass auf dem Server nur verschlüsselte Namen und Inhalte liegen — nicht einmal der Betreiber des Servers kann sie lesen. Auf deinen Geräten bleiben die Notizen ganz normale Markdown-Dateien.

1. Speichere zuerst das Konto. Behalte in der Karte den vorgeschlagenen Ordner (z. B. `Notatki (verschlüsselt)`) oder gib einen anderen **neuen, leeren** Ordner an, tippe das **Passwort** des Notizbuchs ein (mindestens 12 Zeichen; am besten ein langer Satz) und wähle **Auf dem Server verschlüsseln**.
2. Brulion zeigt den **Wiederherstellungsschlüssel** einmal an — 52 Buchstaben und Ziffern. Schreib ihn auf oder drucke ihn aus: Er öffnet das Notizbuch, wenn das Passwort vergessen ist.
3. Richte auf einem anderen Gerät dasselbe Konto mit demselben Ordner ein, tippe das Passwort (oder den Wiederherstellungsschlüssel) in die Karte und wähle **Verschlüsseltes Notizbuch öffnen**. Ein Gerät ohne Passwort oder Schlüssel zeigt „Der Serverordner ist verschlüsselt“ und synchronisiert nichts.

- Alles funktioniert wie zuvor: Zusammenführen, Konflikte, Verschieben von Ordnern, große Anhänge.
- **Passwort ändern…** in der Karte versiegelt den Schlüssel des Notizbuchs mit einem neuen Passwort; nichts wird neu verschlüsselt, die Geräte, die den Schlüssel schon haben, synchronisieren weiter, und der Wiederherstellungsschlüssel bleibt derselbe.
- **Verschlüsselung ausschalten…** verschiebt das Notizbuch in einen neuen, unverschlüsselten Ordner; der verschlüsselte bleibt auf dem Server, und dieses Gerät vergisst seinen Schlüssel.
- Der alte, unverschlüsselte Ordner bleibt auf dem Server, wie er war, mit einer zusätzlichen Notiz — „Brulion — this notebook moved to an encrypted folder“ (auf Englisch und Polnisch) —, damit ein anderes Gerät, das noch mit ihm synchronisiert, zeigt, was zu tun ist; lösche ihn in Nextcloud, sobald alle deine Geräte den verschlüsselten verwenden. Jedes Gerät braucht Brulion 0.33 oder neuer.
- Der Server sieht weiterhin, wie viele Dateien es gibt, wie groß sie sind und wann sie sich ändern.
- Ohne Passwort und Wiederherstellungsschlüssel lässt sich die Kopie auf dem Server nicht öffnen — deine Notizen auf deinen Geräten betrifft das nicht.
- Wie es funktioniert: [[Datenschutz und Verschlüsselung#Synchronisierung|Datenschutz und Verschlüsselung]].

### Ordner
- Ein auf einem Gerät angelegter **leerer Ordner** erscheint auf dem Server und auf den anderen Geräten.
- Ein **gelöschter Ordner** verschwindet auch auf der anderen Seite, aber nur, wenn nichts mehr darin ist. Ein Ordner mit einer noch nicht synchronisierten Notiz oder einer Datei, die Brulion nicht synchronisiert (z. B. `.git`), bleibt, wo er ist.
- **Verschieben und Umbenennen** (eines Ordners oder einer Seite) ist für die Synchronisierung ein Verschieben, kein Löschen: Du bekommst nicht die Frage nach dem massenhaften Löschen, selbst wenn du einen Ordner mit Hunderten von Notizen verschiebst. Ein echtes Löschen vieler Notizen wartet weiterhin auf deine Bestätigung.
- Einen Ordner oder eine Seite, die du in Brulion umbenennst oder verschiebst, verschiebt Brulion auf dem Server mit einem einzigen Befehl — die Dateien werden nicht erneut hochgeladen. Das gilt auch für eine Seite, in der du direkt nach dem Umbenennen weiterschreibst: Sie wird zuerst verschoben, und dann wird nur die Änderung hochgeladen. Änderungen von einem anderen Gerät landen dann unter dem neuen Namen. Erlaubt der Server das nicht, werden die Dateien unter dem neuen Namen hochgeladen und die alten gelöscht — nichts geht verloren.
- Einen außerhalb von Brulion geänderten Namen (z. B. in einem Dateimanager) erkennt Brulion nur am unveränderten Inhalt. Eine Seite, die danach geändert wurde, wird unter dem neuen Namen hochgeladen, und die alte wird auf dem Server gelöscht — nichts geht verloren, aber auf anderen Geräten landet die alte im Papierkorb.
- Ein Ordner oder eine Seite, die auf einem anderen Gerät oder in Nextcloud im Browser (auch in der Desktop-App von Nextcloud) umbenannt oder verschoben wurde, bekommt hier denselben neuen Namen. Die Notizen werden nicht erneut heruntergeladen und landen nicht im Papierkorb: Ihr Versionsverlauf, ihre Favoriten und eingeklappten Blöcke gehen mit ihnen. Brulion erkennt sie an der ID der Datei auf dem Server (oder an ihrer Version, wenn der Server keine IDs liefert).
- Ist der Ordner mit dem neuen Namen hier schon belegt oder lässt sich der Ordner nicht umbenennen (z. B. weil unter Windows ein anderes Programm eine Datei aus diesem Ordner geöffnet hält), verschiebt Brulion die Notizen einzeln. Eine Notiz, die sich nicht verschieben lässt, wird unter dem neuen Namen heruntergeladen, und die alte landet im Papierkorb — nichts geht verloren.
- Hat jemand in der Zwischenzeit eine Notiz im verschobenen Ordner geändert, geht keine Version verloren: Die Änderungen werden zusammengeführt, und wenn das nicht möglich ist, bleiben beide erhalten.
- Syncthing verschiebt und löscht Ordner von selbst; da gibt es nichts einzurichten.

> [!note] Dokumentationsseiten in deinem Notizbuch
> In Version 0.3.0 wurde diese Dokumentation beim Öffnen mit eingeschaltetem Nextcloud mit deinem Ordner auf dem Server synchronisiert. Ihre Seiten (damals auf Polnisch, z. B. „Spis treści“, „Synchronizacja“) konnten daher auf allen Geräten in deinem Notizbuch landen, und Kopien deiner Notizen in der Dokumentation. Dokumentationsseiten in deinem Notizbuch findest du in der Ansicht **Tags** unter dem Tag `dokumentacja`, und dort kannst du sie löschen: Die Dokumentation hat ihre eigenen. Deine Notizen, die in der Dokumentation aufgetaucht sind, sind nur Kopien.

## GitHub
Notizen in einem **GitHub-Repository** — dem ganzen Repository oder einem seiner Ordner — können ebenfalls ein Notizbuch sein. Brulion lädt sie herunter, holt neue Versionen von selbst und schickt deine Änderungen zurück, wenn du darum bittest. Du brauchst dafür kein Git, und im Browser funktioniert es genauso.

- **Ein neues Notizbuch von GitHub:** Wähle auf dem Startbildschirm (*Notizbuch wechseln → Anderes Notizbuch öffnen…*) **Von GitHub öffnen…** und füge die Adresse ein: `Besitzer/Name` oder die Adresse der Seite des Repositorys oder eines seiner Ordner auf github.com (zum Beispiel `https://github.com/janusz-bit/brulion/tree/main/src/app/shell/guide/de`). Branch und Ordner werden aus der Adresse übernommen. Das Notizbuch öffnet sich im Tab **GitHub** der Synchronisierungszentrale, und seine Notizen kommen gleich darauf an.
- **Dieses Notizbuch auf GitHub:** *Synchronisierungszentrale → GitHub → Dieses Notizbuch in einem Git-Repository speichern*. Notizen, die es nur hier gibt, bleiben hier, bis du sie committest; Notizen, die sich unterscheiden, bekommen die Version von GitHub daneben, als Konflikt zum Zusammenführen.
- **Neue Versionen** kommen, wenn sich das Notizbuch öffnet, alle 15 Minuten, solange Brulion im Vordergrund ist, und mit **Neueste Version holen**. Eine Notiz, die hier und auf GitHub geändert wurde, wird Zeile für Zeile zusammengeführt (eine Zeichnung nach ihren Elementen, ein Canvas nach seinen Karten); geht das nicht, bleibt deine Version, und die von GitHub wird daneben als `Notiz.conflict-GitHub-….md` unter **Konflikte** aufbewahrt. Eine auf GitHub entfernte Notiz landet hier im Papierkorb; eine dort umbenannte oder verschobene wird auch hier umbenannt.
- **Deine Änderungen** warten in der Liste *Noch nicht im Repository*. **Committen…** schickt die angehakten Notizen als einen Commit an den Branch; **Änderungen vorschlagen…** schickt sie als **Pull Request** — aus deiner eigenen Kopie des Repositorys (einem Fork), wenn du nicht hineinschreiben darfst. Schlägst du erneut etwas vor, während der Pull Request offen ist, kommen die neuen Änderungen dazu. Notizen mit einem wartenden Konflikt werden erst gesendet, nachdem du sie zusammengeführt hast.
- **Das Token:** Ein öffentliches Repository öffnet sich ohne Konto, nur zum Lesen. Ein privates, Commits und Pull Requests brauchen ein *Personal access token* aus deinen GitHub-Einstellungen (*Settings → Developer settings → Personal access tokens*; ein klassisches mit dem Scope `repo`, `public_repo` für öffentliche Repositorys). Füge es in der Karte **Konto: GitHub** ein; es bleibt nur auf diesem Gerät und geht nur an GitHub.
- **Automatisch committen:** Mit einem Token, das schreiben darf, committet *Automatisch committen* jede Änderung 5 Minuten, 15 Minuten oder eine Stunde nach deiner letzten Bearbeitung (anfangs aus; pro Notizbuch einstellbar), mit der üblichen Nachricht — so wie GitJournal und Obsidian Git.
- **Der Verlauf einer Notiz auf GitHub:** Der **Versionsverlauf** der Seite listet zwischen den auf diesem Gerät aufbewahrten Versionen auch die Commits auf, die sie auf GitHub geändert haben („Im Repository: …“, wer und wann); wähle einen aus, um zu sehen, was sich seitdem geändert hat, und **Diese Version wiederherstellen**, um seinen Text zurückzubekommen.
- Versteckte Dateien des Repositorys (`.gitignore`, `.github/…`) werden nie angerührt; Dateien über 50 MB und in Git LFS gespeicherte Dateien bleiben auf GitHub.
- **Ein Notizbuch, das ein Git-Repository ist (Computer):** Ist der Ordner des Notizbuchs ein Klon eines deiner Repositorys (auf einem beliebigen Server: GitHub, Codeberg, GitLab, ein eigener), zeigt der Tab GitHub der Synchronisierungszentrale **Dieses Notizbuch ist ein Git-Repository** mit seinem Branch und seinen Änderungen. **Mit Git synchronisieren** committet die Änderungen, holt die Commits des Remotes (deine kommen obendrauf) und pusht, mit dem Programm git und der Anmeldung, die es schon hat. Hat sich eine Notiz auf beiden Seiten geändert, wird nichts zusammengeführt: Dein Commit bleibt, und du führst in einem Git-Programm zusammen.
- **Codeberg, GitLab, ein eigener Server:** Ein Repository auf einem Forgejo- oder Gitea-Server (Codeberg), auf GitLab (gitlab.com, auch Untergruppen) oder auf einem solchen eigenen Server wird genauso verknüpft und geöffnet — füge seine Adresse ein (zum Beispiel `https://codeberg.org/owner/name/src/branch/main/Notes` oder `https://gitlab.com/group/name/-/tree/main/Notes`); einen Server, den Brulion nicht kennt, fragt es, was er ist. Sein Token ist das eigene Token dieses Servers und wird neben dem von GitHub aufbewahrt (Forgejo: *Settings → Applications*; GitLab: *Access tokens* mit dem Scope `api`; **Token erstellen** öffnet die Seite). Commits und der Verlauf einer Notiz funktionieren dort; Änderungen als Pull Requests vorzuschlagen gibt es nur bei GitHub.

> [!tip] Korrekturen an dieser Dokumentation
> Diese Dokumentation liegt in Brulions Repository auf GitHub. Im Dokumentations-Notizbuch öffnet *Synchronisierungszentrale → GitHub → Dokumentation von GitHub öffnen…* sie als eigenes Notizbuch, in dem du eine Seite korrigierst und die Korrektur als Pull Request vorschlägst.

## Kalender (CalDAV und Abos)
Der Tab *Synchronisierungszentrale → Kalender* hält **andere Kalender** mit diesem Notizbuch synchron: Abos von Kalendern über eine Adresse (Termine nur zum Lesen) und CalDAV-Konten — Nextcloud, Fastmail, iCloud, Radicale, Baïkal —, deren Termine im Kalender erscheinen und deren Aufgaben zu Aufgabenzeilen der Notizen werden, in beide Richtungen synchronisiert. Siehe [[Journal, Kalender und Vorlagen#Andere Kalender: Abos und CalDAV|Andere Kalender]].

- Kalender werden synchronisiert, wenn sich das Notizbuch öffnet, alle paar Minuten (5, 15 oder 60 — die Einstellung des Kontos), etwa 20 Sekunden nachdem du eine synchronisierte Aufgabe geändert hast, wenn das Netz zurückkommt und wenn du zu Brulion zurückkehrst; Abos werden alle 1, 6 oder 24 Stunden abgerufen. **Alle aktualisieren** erledigt das sofort.
- Auf Android synchronisiert die Prüfung der Notizen im Hintergrund auch die Aufgaben der Kalender, während Brulion geschlossen ist, sodass eine in einer anderen App bei einer Aufgabe gesetzte Erinnerung auf dem Telefon klingelt.
- Würden viele synchronisierte Aufgaben auf einmal gelöscht (eine geleerte Seite, ein defekter Server), wird nichts gelöscht, bis du es mit **Löschen** bestätigst.
- **Was passiert ist** listet auf, was jeder Durchlauf getan hat: neue und geänderte Aufgaben und Termine, auf beiden Seiten geänderte Aufgaben und was davon behalten wurde, und Fehler in Worten (ein falsches Passwort, ein Server, der nicht antwortet…).
- Die Passwörter werden wie das App-Passwort von Nextcloud gespeichert, in einer Datei, die nur Brulion lesen darf. Verwende ein App-Passwort, nicht das Passwort deines Kontos.
- In der Browserversion muss ein Server der Website von Brulion erlauben, ihn zu lesen (CORS); viele Kalenderserver und Feeds tun das nicht. Die Apps für Linux, Windows und Android haben keine solche Einschränkung.

## Synchronisierungszentrale
Das Menü **Mehr** → **Notizbuch** → *Synchronisierungszentrale* oder ein Klick auf das Symbol des Synchronisierungsstatus unten in der Symbolleiste links (sein Tooltip nennt dir den Status). Tabs: Übersicht, Syncthing, Nextcloud, GitHub, Kalender, Konflikte.

- Du siehst live, was gerade passiert: die Phase, die Anzahl der Dateien, wie lange es schon läuft und die Dateien, die unterwegs sind.
- Antwortet der Server lange nicht, erscheint eine Warnung, und nach 180 s wird der Versuch abgebrochen und wiederholt — der Bereich „synchronisiert“ nicht ewig.
- Nach einem Fehler siehst du einen Countdown bis zum nächsten Versuch und eine Schaltfläche „Jetzt versuchen“.
- Der Verlauf der letzten Durchläufe zeigt das Ergebnis, den Grund und die Uhrzeit; ein Klick öffnet die Details.
- **Konflikte** von Zeichnungen zeigen beide Versionen und das zusammengeführte Ergebnis als Zeichnungen, nie als Text. **Zeichnungen zusammenführen** vereint die Linien und Formen beider Versionen (Linien, die nur auf einem Gerät radiert wurden, kommen zurück), speichert die vorherige Version im Verlauf und verschiebt die Kopie in den Papierkorb. Eine Kopie einer Obsidian-Zeichnung, die andere Notizen als deine Zeichnung hat, bleibt nach dem Zusammenführen erhalten, bis du ihre Notizen übernommen und sie gelöscht hast. Siehe [[Zeichnungen#Speichern und Synchronisierung|Zeichnungen speichern und synchronisieren]].
- **Konflikte** von Canvas zeigen beide Versionen als Bilder mit der Anzahl der Karten und Verbindungen in jeder. **Canvas zusammenführen** vereint die Karten und Verbindungen beider Versionen — was in einer von beiden hinzugefügt, verschoben oder bearbeitet wurde, bleibt (eine Karte, die in der einen verschoben und in der anderen bearbeitet wurde, behält beide Änderungen) —, speichert die vorherige Version im Verlauf und verschiebt die Kopie in den Papierkorb. Siehe [[Canvas#Speichern, Synchronisierung und Export|Canvas speichern und synchronisieren]].

## Ereignisprotokoll
Wenn etwas nicht funktioniert, schau ins **Ereignisprotokoll** (*Einstellungen → App* oder „Protokoll“ in der Befehlspalette). Du kannst es filtern und durchsuchen und es dann kopieren oder speichern, um es zu verschicken. Das Protokoll enthält keine Passwörter, Tokens oder Inhalte von Notizen; es bleibt auf dem Gerät, bis du es selbst teilst. Bei Problemen mit der Synchronisierung schalte zuerst „Ausführliches Protokoll“ ein, wiederhole die Synchronisierung und schicke erst dann das Protokoll.

## Versionsverlauf und Papierkorb
- Bevor eine Notiz überschrieben wird, kommt ihre vorherige Version in den Verlauf auf dem Gerät. Im Menü der Seite → **Verlauf** kannst du Versionen vergleichen und jede davon wiederherstellen.
- Gelöschte Seiten kommen in den **Papierkorb**, aus dem du sie zurückholen kannst. Eine Seite, einen Anhang oder einen Ordner löschst du über das Menü **Mehr**, im Seitenbaum (auch mit der Taste `Delete`), unter **Alle Seiten** und in der Befehlspalette („In den Papierkorb verschieben“), und **Rückgängig** in der Benachrichtigung holt sie sofort zurück. Endgültig verschwinden Dateien aus dem Papierkorb erst, wenn du darum bittest (**⋯** neben einer Datei → **Endgültig löschen…** oder **Papierkorb leeren**) — eine Löschung verbreitet sich über die Synchronisierung auf deine anderen Geräte, daher ist der Papierkorb ein Schutz.
- **Aufräumen** (im Menü **Mehr** und in der Befehlspalette) zeigt Notizen und Anhänge, zu denen kein Link, kein Tag und keine Abfrage führt. Du wählst, was in den Papierkorb kommt: Notizen, Anhänge oder einzelne Dateien. Journale, Vorlagen und Favoriten werden dort nicht aufgeführt.
- Die Arbeitsdaten der Synchronisierung (Verlauf, Spuren des Zusammenführens) liegen außerhalb des Notizbuchordners und werden daher nicht zwischen Geräten synchronisiert.

Siehe auch [[Dateiformat|Dateiformat]].
