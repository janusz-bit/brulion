---
tags: [dokumentation]
brulion: document
---
# Mathematische Formeln

Formeln schreibst du in einer Notiz wie in LaTeX, und Brulion zeigt sie sofort als lesbare Formel an — ohne Internet und ohne irgendeinen Code auszuführen. Die Datei enthält nur den LaTeX-Quelltext, die Notiz bleibt also reines Markdown.

## Im Text
Umgib eine Formel mit `$`-Zeichen: `$E = mc^2$` sieht so aus: $E = mc^2$.

Eine Formel kann mitten im Satz stehen: Die Fläche eines Kreises ist $\pi r^2$, und die Quadratwurzel aus zwei ist $\sqrt{2}$.

Damit Beträge und Variablen nicht zu Formeln werden, muss direkt auf das öffnende `$` ein Zeichen folgen (kein Leerzeichen), und es darf nicht direkt hinter einem Buchstaben oder einer Ziffer stehen. Direkt vor dem schließenden `$` darf kein Leerzeichen stehen und direkt danach kein Buchstabe und keine Ziffer. Deshalb bleiben `Kosten $5 und $10`, `Netflix 15$, Spotify 10$`, `10$/h` oder `$PATH:$HOME` gewöhnlicher Text. Eine Formel darf in der nächsten Zeile weitergehen, aber nicht über eine Leerzeile hinweg. Wenn du ein einzelnes Dollarzeichen schreiben willst, setze einen Backslash davor: `\$100`.

Was innerhalb einer Formel beginnt, gehört zur Formel — wie bei Code: Ein `#tag`, ein `[[link]]`, das Fälligkeitsdatum einer Aufgabe oder eine Erinnerung zwischen Dollarzeichen landet nicht bei den Tags, den Rückverweisen oder im Kalender.

Ein Backslash vor einer Klammer steht für eine gewöhnliche Klammer, wie in Obsidian: `\(…\)` und `\[…\]` sind keine Formeln (so schreiben Importe aus anderen Apps Klammern). Schreib Formeln zwischen `$…$` oder `$$…$$`.

## In einer eigenen Zeile
Eine längere Formel kann zwischen doppelten Dollarzeichen stehen:

$$
\frac{a + b}{2} = \frac{a}{2} + \frac{b}{2}
$$

oder in einem `math`-Block:

```math
\sum_{i=1}^{n} i = \frac{n(n+1)}{2}
```

Ein `math`-Block (auch `latex` und `tex`) wird direkt an Ort und Stelle bearbeitet: Klick darauf, um den LaTeX-Quelltext zu sehen und zu korrigieren; Enter fügt eine weitere Zeile der Formel hinzu (praktisch für Matrizen und Gleichungssysteme). Du fügst ihn mit dem Befehl `/Math formula` ein.

Wenn jedes `$$` in einer eigenen Zeile steht, gehören alle Zeilen dazwischen zur Formel, auch solche, die mit `+`, `-`, `>` oder `1.` beginnen — sie werden weder zu einer Liste noch zu einem Zitat, auch nicht in einem Punkt einer Gliederung. Eine Leerzeile beendet eine solche Formel (LaTeX erlaubt auch keine).

## Was Brulion versteht
- griechische Buchstaben und Symbole: `\alpha`, `\pi`, `\infty`, `\leq`, `\to`, `\in`;
- Indizes und Exponenten: `x_i`, `x^{n+1}`, `a_1^2`;
- Brüche, Wurzeln und Funktionen: `\frac{a}{b}`, `\sqrt{x}`, `\sqrt[3]{x}`, `\sin`, `\log`;
- große Operatoren: `\sum_{i=1}^{n}`, `\int_0^1`, `\bigcup_i` (auch mit `\limits`);
- Klammern, die sich der Formel anpassen: `\left( … \right)`, `\left\{ … \right\}`, `\big[ … \big]`;
- Text in einer Formel: `\text{wenn } x > 0`;
- Matrizen, Gleichungssysteme und Ausrichtung: `pmatrix`, `cases`, `aligned`.

Ein unbekannter Befehl geht nicht verloren — er erscheint so, wie du ihn geschrieben hast. Formeln sind nur zum Lesen: Die Datei behält immer das LaTeX, und der HTML-Export zeigt die fertige Formel — auch einen `math`-Block in einem Punkt einer Gliederung oder eines Journals.

Siehe auch [[Berechnungen|Berechnungen]] — dort rechnet Brulion mit Zahlen, statt Formeln zu setzen.
