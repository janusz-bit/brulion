---
tags: [dokumentation]
brulion: document
---
# Lernkarten

Eine Lernkarte ist eine Frage mit ihrer Antwort, die du dir merken willst: ein Wort einer Sprache, eine Hauptstadt, ein Datum, eine Formel. Brulion fragt jede Karte ab, kurz bevor du sie vergessen würdest — eine leichte Karte selten, eine schwere öfter —, sodass ein paar Minuten am Tag Hunderte Karten in deinem Gedächtnis halten. Geplant werden sie mit **FSRS**, dem Algorithmus, den Anki verwendet.

Die Karten sind gewöhnliche Zeilen deiner Notizen, so geschrieben, wie das Obsidian-Plugin **Spaced Repetition** und **Logseq** sie schreiben, sodass ein Notizbuch, das du mit diesen Apps teilst, in beiden weiter funktioniert: Jede Wiederholung wird neben ihrer Karte gespeichert, in deren eigenen Formaten. Lernkarten sind eine in Brulion eingebaute [[Erweiterungen|Erweiterung]] und von Anfang an eingeschaltet; **Einstellungen → Erweiterungen → Lernkarten** schaltet sie aus und ein und legt fest, wie viele neue Karten du pro Tag lernst und welche Tags eine Notiz zu einem Stapel machen.

## Karten schreiben
Eine Notiz wird zu einem **Stapel**, wenn sie den Tag `#flashcards` hat (oder `#fiszki` oder einen Tag darunter: `#flashcards/spanisch`) — an beliebiger Stelle: in ihren Eigenschaften oder in einer eigenen Zeile. In einer solchen Notiz:

| Du schreibst | Du bekommst |
|---|---|
| `Hauptstadt von Peru::Lima` | eine Karte: die Frage vor `::`, die Antwort danach |
| `Schildkröte:::tortuga` | zwei Karten, in beide Richtungen: Schildkröte → tortuga und tortuga → Schildkröte |
| eine Frage, eine Zeile `?`, die Antwort | eine Karte aus mehreren Zeilen; die Antwort endet an einer Leerzeile |
| eine Frage, eine Zeile `??`, die Antwort | dasselbe, in beide Richtungen |
| `Der höchste Berg ist die ==Zugspitze== in den ==Alpen==.` | ein Lückentext: eine Karte pro hervorgehobenem Teil, den die Frage als `[…]` verdeckt |
| `Geboren in ==2;;Toruń==, ==1;;Kopernikus;;Astronom== …` | nummerierte Lückentexte: eine Karte pro Nummer; der Text nach `;;` ist ein Hinweis, der statt `[…]` gezeigt wird |
| `Eine {{c1::Schildkröte::Tier}} ist langsam` | Ankis Lückentexte, genauso nummeriert |

Eine Zeile wie `Hauptstadt:: Berlin` — ein Wort, `::` und ein Leerzeichen, kein Listenpunkt — ist eine Eigenschaft, keine Karte; schreib `Hauptstadt :: Berlin` oder `- Hauptstadt:: Berlin`. Karten in Code — in Blöcken oder `inline` — zählen nicht.

In **Logseq** ist eine Karte ein Block mit dem Tag `#card`: Der Block ist die Frage, die Blöcke darunter sind die Antwort. `{{cloze Paris}}` darin ist verdeckt, während du abgefragt wirst, und `{{cloze Paris \\ Stadt}}` zeigt den Hinweis `(Stadt)`. Logseq-Karten funktionieren in Brulion so, wie sie sind.

## Bildkarten
Auch ein Bild kann eine Lernkarte sein: verdecke Teile davon und frage, was darunter ist — die Teile eines Herzens, die Städte einer Karte, die Knochen einer Hand. Setze das Bild in eine eigene Zeile einer Stapelnotiz (`![[Herz.png]]`), öffne **Lernkarten → Bilder**, wähle es und ziehe darüber, um auf jeden Teil eine Maske zu zeichnen. Gib jeder Maske eine **Beschriftung** — die Antwort — und, wenn du willst, einen **Hinweis**; Masken einer **Gruppe** werden zusammen abgefragt, und jede Gruppe ist eine eigene Lernkarte. **Masken speichern** schreibt sie unter das Bild in die Notiz:

```markdown
Herz — seine Teile
![[Herz.png]]
%%occlusion 1 10 10 20 10;;Aorta;;Schlagader%%
%%occlusion 2 50 50 10 10;;Linke Kammer%%
```

Jede Zeile `%%occlusion …%%` ist eine Maske: ihre Gruppe, dann wo sie liegt und wie groß sie ist, in Prozent des Bildes, dann Beschriftung und Hinweis. Es ist ein Obsidian-Kommentar, also zeigt Obsidian nur das Bild. In der Lernsitzung verdecken die Masken der Lernkarte das Bild — die der anderen Gruppen sind nur umrandet —, und **Antwort zeigen** deckt sie mit ihren Beschriftungen auf. **Bild vergrößern** vergrößert es; **Masken bearbeiten** öffnet es wieder im Editor.

## Einstellungen der Karten
Im Plugin Spaced Repetition kannst du ändern, wie Karten geschrieben werden, und in Brulion auch, mit denselben Einstellungen. Sie werden im Notizbuch gespeichert (in seiner `.brulion/config.json`), sodass jedes Gerät deine Notizen gleich liest — **Einstellungen → Erweiterungen → Lernkarten**:

- **Kartentrenner** — der Text zwischen einer Frage und ihrer Antwort (`::`, und `:::` für beide Richtungen) und die Zeile, die eine Karte aus mehreren Zeilen teilt (`?`, und `??` für beide Richtungen), können sein, was du willst, etwa `->` und `<->`. Ein leeres Feld schaltet einen Trenner aus.
- **Ende einer mehrzeiligen Karte** — setz es zum Beispiel auf `---`, dann reicht eine Karte bis zu einer Zeile, die nur das enthält, und kann so auch Leerzeilen enthalten.
- **Lückentexte** — außer Hervorhebungen wie in `a ==b==` können auch `**fetter Text**` oder `{{Text in geschweiften Klammern}}` Lückentexte sein; Ankis `{{c1::…}}` sind es immer. In einer Stapel-Notiz zeichnet der Editor jede Lücke so, wie die Karte nach ihr fragt — die Antwort über einer gestrichelten Korallenlinie, daneben ihre Nummer und ihr Hinweis —; fetter Text anderswo bleibt fett.
- **Ordner als Stapel** — jede Notiz in einem Ordner wird gelesen, mit Tag oder ohne, und ihre Karten liegen im Stapel des Ordners: `Sprachen/Spanisch` wird zu `#sprachen/spanisch`.
- **Tags von Notizen zum Wiederholen** — welcher Tag eine ganze Notiz zu etwas zum Wiederholen macht (standardmäßig `#review`; siehe „Notizen zum Wiederholen“ unten).

## Stapel
**Lernkarten** in der Seitenleiste (und in der unteren Leiste des Telefons, wenn du sie dafür auswählst) zeigt, wie viele Karten heute warten — dieselbe Zahl steht auf dem Symbol. Der Tab **Stapel** listet deine Stapel **nach Tags** — `#flashcards/spanisch` mit seinen Unterstapeln darunter —, **nach Seiten** oder **nach Ordnern**, jeden mit der Zahl der fälligen Karten und der neuen, die du heute lernen kannst. Ein Tippen auf einen Stapel startet seine Lernsitzung; sein Menü **⋯** bietet außerdem Lernen im Voraus und die Statistik des Stapels. **Alle lernen** (oder Enter) lernt alle Stapel auf einmal.

Um nur die Karten der Seite zu lernen, die du gerade liest, führe **Karten dieser Seite lernen** in der Befehlspalette (Ctrl+K) aus.

## Eine Lernsitzung
Die Karte zeigt groß ihre Frage, darüber die Seite und die Überschriften, aus denen sie stammt. Überleg dir die Antwort, dann:

- **Antwort zeigen** (Leertaste) — die Antwort erscheint unter einer Linie; ist **Antwort eintippen** eingeschaltet (*Einstellungen → Erweiterungen → Lernkarten*), tippst du sie zuerst ein, und **Prüfen** sagt dir, ob du richtig lagst;
- bewerte, wie gut du sie wusstest: **Nochmal** (1) — du hast sie vergessen, **Schwer** (2), **Gut** (3), **Einfach** (4). Jede Schaltfläche zeigt, wann du die Karte wiedersehen würdest: Eine neue Karte kommt nach 1 oder 10 Minuten wieder, bis du sie kannst, eine bekannte nach Tagen, Wochen, Monaten;
- **Rückgängig** (U) nimmt die letzte Bewertung zurück — die Karte kommt mit aufgedeckter Antwort zurück;
- **Bearbeiten** öffnet die Notiz an der Zeile der Karte; im Menü **⋯** kannst du eine Karte von vorn beginnen lassen.

Neue Karten kommen nach den Wiederholungen, höchstens 20 am Tag (die Zahl änderst du in den Einstellungen). Wenn alles erledigt ist, sagt Brulion, wann die nächste Wiederholung fällig ist; **Im Voraus lernen** holt die Wiederholungen von morgen, und du kannst zehn weitere neue Karten lernen. Der Tab **Statistiken** zeigt, wie viele Karten du an jedem Tag bewertet hast, an wie viele deiner Wiederholungen du dich erinnert hast (Ziel: etwa 90 %), wie viele Karten neu, in der Lernphase, jung und ausgereift sind und wie viele an jedem der nächsten Tage wiederkommen.

## Notizen zum Wiederholen
Nicht alles ist eine Frage. Um ab und zu eine ganze Notiz wieder vorzunehmen — einen Artikel, einen Plan, eine Seite deiner Aufzeichnungen —, versieh sie mit dem Tag **`#review`** (einen eigenen Tag kannst du in den Einstellungen festlegen). Im Tab **Stapel** erscheint ein Eintrag **Notizen zum Wiederholen** mit der Zahl der fälligen und der neuen Notizen; ein Tippen öffnet sie eine nach der anderen, die Notiz so dargestellt, wie sie sich liest, scrollbar, mit **Bearbeiten**, um sie im Editor zu öffnen.

Lies sie und bewerte dann, wie gut du sie kennst: **Schwer** (1), **Gut** (2) oder **Einfach** (3) — jede Schaltfläche zeigt, in wie vielen Tagen die Notiz wiederkommt. **Überspringen** (S) hebt eine Notiz für später am Tag auf, **Rückgängig** (U) nimmt die letzte Bewertung zurück. Eine Notiz, die du noch nie wiederholt hast, ist neu; fällige kommen zuerst, die am längsten wartende am frühesten.

Der Stand kommt in die Eigenschaften der Notiz, so wie das Plugin Spaced Repetition ihn schreibt, und sonst ändert sich nichts an der Notiz:

```markdown
---
tags: [review]
sr-due: 2026-11-23
sr-interval: 3
sr-ease: 250
---
```

`sr-due` ist der Tag, an dem die Notiz wiederkommt, `sr-interval` die Zahl der Tage zwischen den letzten beiden Wiederholungen, `sr-ease`, wie leicht dir die Notiz fällt (250 = 2,5×; „Einfach“ erhöht den Wert, „Schwer“ senkt ihn). Das Plugin verteilt die Notizen ein wenig über die Tage, sodass hundert an einem Tag wiederholte Notizen nicht alle am selben Tag wiederkommen. Diese Zahlen — die Basis-Leichtigkeit, der Bonus für „Einfach“, das Intervall nach „Schwer“, das längste Intervall und die Verteilung — sind Einstellungen des Notizbuchs: *Einstellungen → Erweiterungen → Lernkarten*, wie im Plugin.

Eine neue Notiz beginnt nicht einfach mit der Basis-Leichtigkeit: wie das Plugin schaut Brulion auf die Notizen, auf die sie verlinkt, und die, die auf sie verlinken, und lässt sie näher an deren Leichtigkeit beginnen — umso näher, je mehr Links es sind und je zentraler diese Notizen im Notizbuch sind (ihr PageRank) —, dann auf halbem Weg zur Leichtigkeit ihrer eigenen Karten, falls sie welche hat. Die Notizen eines Tages und die neuen Notizen kommen die zentralsten zuerst.

## Wo die Wiederholungen gespeichert werden
Nach einer Wiederholung bekommt die Zeile der Karte an ihrem Ende einen Kommentar — unsichtbar in Brulion, in der Leseansicht von Obsidian und in Logseq:

```markdown
Hauptstadt von Peru::Lima <!--SR:!fsrs,2026-11-23T08:00:00.000Z,3,3.17,5.28,2,2,0,0,2026-11-20T08:00:00.000Z-->
```

Das ist das eigene Format des Plugins Spaced Repetition, sodass das Plugin, auf FSRS eingestellt, dort weitermacht (bei Karten, die es mit SM-2 geplant hat — `<!--SR:!2026-11-25,10,250-->` —, macht auch Brulion weiter). Eine Logseq-Karte bekommt die Eigenschaften `card-…::` von Logseq, damit Logseq weiß, wann es sie abfragen soll. Der Text der Karte selbst ändert sich nie.

Jede Bewertung ist außerdem eine Zeile eines Wiederholungsprotokolls, eine Seite pro Monat: `Flashcards/Reviews 2026-11` (in einem polnischen Notizbuch `Fiszki/Powtórki 2026-11`). Die Statistik wird daraus gelesen; du kannst es jederzeit löschen, nur die Statistik beginnt dann von vorn.

Wenn du eine Weile wiederholt hast (mindestens 64 Wiederholungen im Abstand von einem Tag oder mehr), passt **Einstellungen → Erweiterungen → Lernkarten → An meine Wiederholungen anpassen** FSRS an dein eigenes Gedächtnis an: Es liest das Wiederholungsprotokoll und sucht die Parameter, die am besten vorhersagen, woran du dich erinnert und was du vergessen hast. Sie werden im Notizbuch gespeichert, sodass danach jedes Gerät mit ihnen plant; **Standardwerte verwenden** kehrt zu denen von FSRS zurück.

Weil eine Wiederholung eine einzige Zeile ändert, werden zwei Geräte, die verschiedene Karten einer Notiz wiederholen, über Nextcloud sauber zusammengeführt, und wenn du dieselbe Karte auf beiden wiederholst, bleibt die spätere Wiederholung. Mit Syncthing geschieht dasselbe, wenn du die Konfliktkopie in der Synchronisierungszentrale zusammenführst.

Wenn du die **recall**-Variante des Spaced-Repetition-Plugins benutzt und sie ihren Stand in `tracked_files.json` hält (in `.obsidian/plugins/obsidian-spaced-repetition-recall/` oder dort, wo ihre Einstellungen es sagen), liest Brulion auch diesen Stand und schreibt jede Wiederholung hinein, ohne sonst etwas an der Datei zu ändern — so kannst du in beiden Apps weiterlernen.

> [!tip] Über die Befehlszeile
> `brulion-cli card due` listet die Karten auf, die jetzt dran sind, und `brulion-cli card review <id> good` bewertet eine — so kann dich ein KI-Agent abfragen; für Notizen zum Wiederholen tun das `brulion-cli card notes --due` und `brulion-cli card review-note <page> good`; siehe [[Befehlszeile und KI-Agenten]].

## Ausprobieren
Diese Seite ist selbst ein Stapel: Die Karten unten warten unter **Lernkarten**.

#flashcards/brulion

Wo bewahrt Brulion die Wiederholung einer Karte auf?::neben der Karte, in einem Kommentar des Plugins Spaced Repetition
Welcher Algorithmus plant die Karten?::FSRS
Was nimmt Rückgängig in einer Lernsitzung zurück?
?
Die letzte Bewertung — die Karte kommt mit aufgedeckter Antwort zurück.

Brulion fragt eine Karte ab, kurz bevor du sie ==vergessen== würdest.
