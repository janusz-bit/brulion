//! HTML → Markdown conversion and Markdown escaping (`tst_io_html.cpp`; its clipboard functions
//! need the HTML renderer and come with it).
//!
//! Not ported (they read the result with `QTextDocument` and the editor's / the export's
//! renderers): `escapedTextShowsAsWritten` and the dollar count of `randomTextShowsItsDollars`.
//! `generatedDocumentsConvert` draws its documents from an own generator (the C++'s
//! `QRandomGenerator` stream is not reproduced); the rows of every other function are the C++'s.

mod common;

use std::time::Instant;

use brulion_io::htmlmarkdown::{
    HtmlImage, HtmlToMarkdownOptions, escape_markdown_text, html_to_markdown, html_to_plain_text,
};
use brulion_io::htmlmath::{MATH_SLOT_OPEN, mathml_to_tex};
use brulion_io::htmlutil::{FORMULA_OPEN, escape_text_formulas};
use brulion_markdown::lines::mask_inline_code;
use brulion_markdown::math::find_math_spans;
use std::rc::Rc;

fn md(html: &str) -> String {
    html_to_markdown(html, &HtmlToMarkdownOptions::default()).markdown
}

fn with_math(html: &str) -> String {
    let options = HtmlToMarkdownOptions {
        math_formulas: true,
        ..HtmlToMarkdownOptions::default()
    };
    html_to_markdown(html, &options).markdown
}

/// KaTeX's output of a formula: the MathML with the TeX source, then its HTML copy.
fn katex(tex: &str, mathml: &str, display: bool) -> String {
    let span = format!(
        "<span class=\"katex\"><span class=\"katex-mathml\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\"{}>\
         <semantics><mrow>{mathml}</mrow><annotation encoding=\"application/x-tex\">{tex}</annotation></semantics>\
         </math></span><span class=\"katex-html\" aria-hidden=\"true\"><span class=\"base\">\
         <span class=\"mord mathnormal\">ZDUBLOWANE</span></span></span></span>",
        if display { " display=\"block\"" } else { "" }
    );
    if display {
        format!("<span class=\"katex-display\">{span}</span>")
    } else {
        span
    }
}

fn numbered_items(from: usize, count: usize, indent: &str) -> String {
    (0..count)
        .map(|i| format!("{indent}{}. pozycja {i}\n", from + i))
        .collect()
}

#[test]
fn convert() {
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "paragraphs",
            "<p>Akapit pierwszy</p><p>Zażółć gęślą jaźń</p>",
            "Akapit pierwszy\n\nZażółć gęślą jaźń\n",
        ),
        (
            "div lines and blank div",
            "<div>Linia 1</div><div>Linia 2</div><div><br></div><div>Po przerwie</div>",
            "Linia 1\nLinia 2\n\nPo przerwie\n",
        ),
        ("line breaks", "<p>a<br>b<br/>c</p>", "a\nb\nc\n"),
        (
            "bullet list nested",
            "<ul><li>a</li><li>b<ul><li>c</li></ul></li></ul><p>po</p>",
            "- a\n- b\n\t- c\n\npo\n",
        ),
        (
            "ordered list",
            "<ol><li>jeden</li><li>dwa</li></ol>",
            "1. jeden\n2. dwa\n",
        ),
        (
            "ordered list with start",
            "<ol start=\"5\"><li>piąty</li><li>szósty</li></ol>",
            "5. piąty\n6. szósty\n",
        ),
        (
            "checkbox list",
            "<ul><li><input type=checkbox checked> zrobione</li><li><input type='checkbox'> otwarte</li></ul>",
            "- [x] zrobione\n- [ ] otwarte\n",
        ),
        (
            "checkbox div",
            "<div><input type=\"checkbox\"/> Kup mleko</div><div>zwykły</div>",
            "- [ ] Kup mleko\n\nzwykły\n",
        ),
        (
            "other inputs dropped",
            "<p>a <input type=text value=x> b</p>",
            "a b\n",
        ),
        (
            "inline styles",
            "<p><b>bold</b> <i>it</i> <s>strike</s> <code>x*y</code> <mark>hl</mark> <u>pod</u></p>",
            "**bold** *it* ~~strike~~ `x*y` ==hl== pod\n",
        ),
        (
            "css styles",
            "<p><span style=\"font-weight:bold\">mocno</span> <span style=\"font-family:Menlo, monospace\">kod</span> \
             <span style=\"background-color: rgb(255, 250, 165)\">żółte</span></p>",
            "**mocno** `kod` ==żółte==\n",
        ),
        (
            "spaces outside markers",
            "<p><b> spaced </b>x</p>",
            "**spaced** x\n",
        ),
        (
            "code with backtick",
            "<p><code>a`b</code></p>",
            "`` a`b ``\n",
        ),
        (
            "links",
            "<p><a href=\"https://example.com/a b\">Przykład</a> i <a href=\"https://x.org\">https://x.org</a></p>",
            "[Przykład](https://example.com/a%20b) i <https://x.org>\n",
        ),
        (
            "mailto",
            "<p><a href=\"mailto:jan@x.pl\">jan@x.pl</a></p>",
            "<mailto:jan@x.pl>\n",
        ),
        (
            "unsafe links keep text",
            "<p><a href=\"javascript:alert(1)\">kliknij</a> <a href=\"#sekcja\">kotwica</a></p>",
            "kliknij kotwica\n",
        ),
        (
            "bold inside link",
            "<p><a href=\"https://x.org\"><b>B</b> t</a></p>",
            "[**B** t](https://x.org)\n",
        ),
        // Brackets in a link label or an image alt would end the label (or make a wiki link).
        (
            "brackets in labels",
            "<p><a href=\"https://x.org\">a]b</a> <a href=\"https://x.org/(x)\">[x]</a> \
             <img src=\"https://x.org/i.png\" alt=\"[[alt]]\"></p>",
            "[a\\]b](https://x.org) [\\[x\\]](https://x.org/%28x%29) ![\\[\\[alt\\]\\]](https://x.org/i.png)\n",
        ),
        // Attributes are read in order: a name inside another attribute's quoted value is text.
        (
            "attribute inside a value",
            "<p><img alt=\"x src=evil.png\" src=\"https://x.org/good.png\"> \
             <input value='type=checkbox checked' type=text>t</p>",
            "![x src=evil.png](https://x.org/good.png) t\n",
        ),
        (
            "quoted > in attributes",
            "<p><img alt=\"a > b\" src=\"https://x.org/c.png\"><input title='x>y' type=checkbox checked> z</p>",
            "![a > b](https://x.org/c.png)[x] z\n",
        ),
        (
            "task-like text in list",
            "<ul><li>[ ] nie zadanie</li><li>[x] też nie</li></ul>",
            "- \\[ ] nie zadanie\n- \\[x] też nie\n",
        ),
        (
            "images",
            "<p><img src=\"https://x.org/a.png\" alt=\"Obraz\"> <img src=\"data:image/png;base64,AAAA\"> \
             <img src=\"local dir/b.png\"></p>",
            "![Obraz](https://x.org/a.png) ![](local%20dir/b.png)\n",
        ),
        (
            "table",
            "<table><tr><th>Nazwa</th><th>Cena</th></tr>\
             <tr><td>a|b</td><td>5 <b>zł</b></td></tr><tr><td></td><td>x<br>y</td></tr></table>",
            "| Nazwa | Cena |\n| --- | --- |\n| a\\|b | 5 **zł** |\n|  | x y |\n",
        ),
        (
            "pre with language",
            "<pre><code class=\"language-cpp\">int x = 1;\nreturn x;</code></pre><p>po</p>",
            "```cpp\nint x = 1;\nreturn x;\n```\n\npo\n",
        ),
        (
            "pre with fence inside",
            "<pre>```\nx\n```</pre>",
            "````\n```\nx\n```\n````\n",
        ),
        (
            "two pre blocks",
            "<pre>a</pre><pre>b</pre>",
            "```\na\n```\n\n```\nb\n```\n",
        ),
        // Code is content: blank-line runs and indentation inside <pre> are kept as written.
        (
            "pre keeps blank line runs",
            "<pre><code class=\"language-py\">def a():\n    pass\n\n\ndef b():\n    pass</code></pre>",
            "```py\ndef a():\n    pass\n\n\ndef b():\n    pass\n```\n",
        ),
        // Private-use characters of the input (icon fonts) never turn into checkboxes or fences.
        (
            "private use input",
            "<p>\u{E000} ikona \u{E001} \u{E002}js\u{E003}</p><pre>\u{E002}x\u{E003}kod</pre>",
            "ikona js\n\n```\nxkod\n```\n",
        ),
        (
            "quote",
            "<blockquote><p>Cytat</p><p>dalej</p></blockquote><p>po</p>",
            "> Cytat\n>\n> dalej\n\npo\n",
        ),
        (
            "nested quote with list",
            "<blockquote><p>A</p><blockquote><p>B</p></blockquote><ul><li>c</li></ul></blockquote>\
             <p style=\"margin-left:40px\">wcięty, nie cytat</p>",
            "> A\n>\n>> B\n>\n> - c\n\nwcięty, nie cytat\n",
        ),
        ("rule", "<p>a</p><hr><p>b</p>", "a\n\n---\n\nb\n"),
        (
            "headings",
            "<h1>Tytuł</h1><h2>Sekcja <b>x</b></h2><h6>mały</h6>",
            "# Tytuł\n\n## Sekcja x\n\n###### mały\n",
        ),
        (
            "escaping",
            "<p>* nie lista</p><p># nie nagłówek</p><p>1. nie numer</p>\
             <p>a *b* [[x]] `c` ==d== %%e%% ((f)) &lt;tag&gt; ^id</p>",
            "\\* nie lista\n\n\\# nie nagłówek\n\n1\\. nie numer\n\n\
             a \\*b\\* \\[\\[x\\]\\] \\`c\\` \\==d\\== \\%%e\\%% \\((f)) \\<tag> \\^id\n",
        ),
        (
            "entities and nbsp",
            "<p>a&nbsp;b &amp; c &lt; d</p>",
            "a b & c < d\n",
        ),
        (
            "scripts and styles dropped",
            "<html><head><style>p{color:red}</style><script>alert('x')</script></head>\
             <body><p>Treść</p><script>evil()</script><noscript>ns</noscript></body></html>",
            "Treść\n",
        ),
        ("empty", "", ""),
        ("whitespace only", "<p>  </p><div><br></div>", ""),
        // Removed elements take only themselves: a void <embed>, a self-closing <svg/>, an unclosed
        // <video> (its start tag); an unclosed <script> runs to the end as in browsers.
        (
            "embed is void",
            "<p>a</p><embed src=\"x.swf\"><p>b</p>",
            "a\n\nb\n",
        ),
        (
            "self-closing svg",
            "<p>a</p><svg viewBox=\"0 0 1 1\"/><p>b</p>",
            "a\n\nb\n",
        ),
        (
            "unclosed video",
            "<p>a</p><video src=\"v.mp4\"><p>b</p>",
            "a\n\nb\n",
        ),
        (
            "embed in object",
            "<p>a</p><object><embed src=x></object><p>b</p>",
            "a\n\nb\n",
        ),
        ("unclosed script", "<p>a</p><script>evil()<p>b</p>", "a\n"),
        (
            "code span with backticks",
            "<p><code>a``b</code></p>",
            "``` a``b ```\n",
        ),
        // Articles of the web (the Web Clipper, HTML imports).
        (
            "html5 sections",
            "<article><header>Nagłówek</header><section>Treść</section><footer>Stopka</footer></article><nav>Menu</nav>",
            "Nagłówek\nTreść\nStopka\nMenu\n",
        ),
        (
            "figure and caption",
            "<figure><img src=\"https://x.org/a.png\" alt=\"Wykres\"><figcaption>Rys. 1</figcaption></figure>",
            "![Wykres](https://x.org/a.png)\n\n*Rys. 1*\n",
        ),
        (
            "summary",
            "<details><summary>Więcej</summary><p>Ukryte</p></details>",
            "**Więcej**\n\nUkryte\n",
        ),
        (
            "lazy picture",
            "<img src=\"data:image/gif;base64,R0lGOD\" data-src=\"https://x.org/żółw.jpg\" alt=\"Żółw\">",
            "![Żółw](https://x.org/żółw.jpg)\n",
        ),
        (
            "srcset picture",
            "<img srcset=\"https://x.org/a.jpg 1x, https://x.org/b.jpg 2x\">",
            "![](https://x.org/b.jpg)\n",
        ),
        (
            "src wins over srcset",
            "<img src=\"https://x.org/a.jpg\" srcset=\"https://x.org/b.jpg 2x\">",
            "![](https://x.org/a.jpg)\n",
        ),
        (
            "github code",
            "<div class=\"highlight highlight-source-js\"><pre>let a = 1;\n</pre></div>",
            "```js\nlet a = 1;\n```\n",
        ),
        (
            "language on pre",
            "<pre class=\"language-rust\"><code>fn x() {}</code></pre>",
            "```rust\nfn x() {}\n```\n",
        ),
        (
            "data-lang",
            "<pre data-lang=\"sql\">SELECT 1;</pre>",
            "```sql\nSELECT 1;\n```\n",
        ),
        (
            "human lang is no code language",
            "<pre lang=\"pl\">tekst</pre>",
            "```\ntekst\n```\n",
        ),
        (
            "line break before the end tag",
            "<pre><code>a\n\nb\n</code></pre>",
            "```\na\n\nb\n```\n",
        ),
        (
            "player dropped",
            "<p>a</p><iframe src=\"https://www.youtube.com/embed/AbCdEf12345\"></iframe>",
            "a\n",
        ),
        // Dollars of the text never make a formula (SYNTAX §11), also across styles, lines and the
        // pieces of a paragraph.
        (
            "dollars across styles",
            "<p>Cena $10, <b>Netflix</b> 15$</p>",
            "Cena \\$10, **Netflix** 15$\n",
        ),
        (
            "dollars across lines",
            "<p>Bilet $10<br>parking 5$</p>",
            "Bilet \\$10\nparking 5$\n",
        ),
        (
            "dollars in two paragraphs",
            "<p>Bilet $10</p><p>parking 5$</p>",
            "Bilet $10\n\nparking 5$\n",
        ),
        (
            "dollars of two list items",
            "<ul><li>$10 bilet</li><li>parking 5$</li></ul>",
            "- $10 bilet\n- parking 5$\n",
        ),
        (
            "dollars of table cells",
            "<table><tr><td>$15</td><td>10$</td><td>$x$</td></tr></table>",
            "| $15 | 10$ | \\$x$ |\n| --- | --- | --- |\n",
        ),
        (
            "dollars of code and links",
            "<p><code>$x$</code> i <a href=\"https://x.org/?a=$5\">cena $5</a> 10$</p><pre>$y$ i $z$</pre>",
            "`$x$` i [cena \\$5](https://x.org/?a=$5) 10\\$\n\n```\n$y$ i $z$\n```\n",
        ),
        (
            "display formula lines",
            "<div>$$</div><div>a + b</div><div>$$</div>",
            "\\$\\$\na + b\n$$\n",
        ),
        (
            "prices pairing with nothing",
            "<p>$5 i $10</p><p>15$, stawka 10$/h, $PATH:$HOME</p>",
            "$5 i $10\n\n15$, stawka 10$/h, $PATH:$HOME\n",
        ),
    ];
    for (name, html, expected) in rows {
        assert_eq!(md(html), expected, "{name}");
    }
}

#[test]
fn math_formulas() {
    let fraction = "<mi>x</mi><mo>=</mo><mfrac><mrow><mo>−</mo><mi>b</mi></mrow><mrow><mn>2</mn><mi>a</mi></mrow></mfrac>";
    let rows: Vec<(&str, String, String)> = vec![
        // KaTeX: the annotation's TeX; the rendered copy is dropped.
        (
            "katex inline",
            format!("<p>Niech {} będzie pierwiastkiem równania.</p>", katex("x = \\frac{-b}{2a}", fraction, false)),
            "Niech $x = \\frac{-b}{2a}$ będzie pierwiastkiem równania.\n".to_owned(),
        ),
        (
            "katex display",
            format!("<p>Wzór Einsteina:</p><p>{}</p><p>wiąże masę z energią.</p>", katex("E = mc^{2}", "<mi>E</mi>", true)),
            "Wzór Einsteina:\n\n$$E = mc^{2}$$\n\nwiąże masę z energią.\n".to_owned(),
        ),
        (
            "katex display in a paragraph",
            format!("<p>Wynik: {} — tyle.</p>", katex("\\sum_{i=1}^{n} i", "<mi>i</mi>", true)),
            "Wynik:\n\n$$\\sum_{i=1}^{n} i$$\n\n— tyle.\n".to_owned(),
        ),
        (
            "katex escaped TeX",
            format!("<p>{}</p>", katex("a &lt; b \\land c &amp;&amp; d", "<mi>a</mi>", false)),
            "$a < b \\land c && d$\n".to_owned(),
        ),
        (
            "katex in a list and a heading",
            format!(
                "<h2>Pole {}</h2><ul><li>obwód {}</li></ul>",
                katex("\\pi r^2", "<mi>π</mi>", false),
                katex("2\\pi r", "<mn>2</mn>", false)
            ),
            "## Pole $\\pi r^2$\n\n- obwód $2\\pi r$\n".to_owned(),
        ),
        (
            "katex bold and a link around",
            format!(
                "<p><b>{}</b> i <a href=\"https://matma.example/\">{}</a></p>",
                katex("x", "<mi>x</mi>", false),
                katex("y", "<mi>y</mi>", false)
            ),
            "**$x$** i [$y$](https://matma.example/)\n".to_owned(),
        ),
        // MathJax 3: the assistive MathML (no TeX in it), converted; display="true" is a block.
        (
            "mathjax 3 inline",
            "<p>Kwadrat <mjx-container class=\"MathJax\" jax=\"CHTML\"><mjx-math class=\"MJX-TEX\"><mjx-msup><mjx-mi class=\"mjx-i\"><mjx-c class=\"mjx-c1D465\"></mjx-c></mjx-mi></mjx-msup></mjx-math><mjx-assistive-mml unselectable=\"on\" display=\"inline\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\"><msup><mi>x</mi><mn>2</mn></msup></math></mjx-assistive-mml></mjx-container> rośnie.</p>".to_owned(),
            "Kwadrat $x^2$ rośnie.\n".to_owned(),
        ),
        (
            "mathjax 3 display",
            "<mjx-container class=\"MathJax\" jax=\"SVG\" display=\"true\"><svg width=\"10\"><title>x</title><g><text>ZDUBLOWANE</text></g></svg><mjx-assistive-mml unselectable=\"on\" display=\"block\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\" display=\"block\"><munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover><msub><mi>a</mi><mi>i</mi></msub></math></mjx-assistive-mml></mjx-container>".to_owned(),
            "$$\\sum_{i=1}^{n}a_i$$\n".to_owned(),
        ),
        (
            "mathjax 3 data attribute",
            "<p>Dla <mjx-container data-tex=\"\\beta^2\"><mjx-math>ZDUBLOWANE</mjx-math></mjx-container> mamy</p>".to_owned(),
            "Dla $\\beta^2$ mamy\n".to_owned(),
        ),
        (
            "mathjax 3 without a source stays as text",
            "<p>Dla <mjx-container><mjx-math>β2</mjx-math></mjx-container> mamy</p>".to_owned(),
            "Dla β2 mamy\n".to_owned(),
        ),
        // MathJax 2: the script's TeX; the rendered spans are dropped, the display one a block.
        (
            "mathjax 2 inline",
            "<p>Suma <span class=\"MathJax_Preview\" style=\"color: inherit;\"></span><span class=\"MathJax\" id=\"MathJax-Element-1-Frame\" tabindex=\"0\"><nobr><span>ZDUBLOWANE</span></nobr><span class=\"MJX_Assistive_MathML\"><math><mi>α</mi></math></span></span><script type=\"math/tex\" id=\"MathJax-Element-1\">\\alpha + \\beta</script> jest.</p>".to_owned(),
            "Suma $\\alpha + \\beta$ jest.\n".to_owned(),
        ),
        (
            "mathjax 2 display",
            "<p>Całka:</p><div class=\"MathJax_Display\"><span class=\"MathJax\" id=\"f\">ZDUBLOWANE</span></div><script type=\"math/tex; mode=display\" id=\"MathJax-Element-2\">\\int_0^1 x\\,dx = \\tfrac{1}{2}</script>".to_owned(),
            "Całka:\n\n$$\\int_0^1 x\\,dx = \\tfrac{1}{2}$$\n".to_owned(),
        ),
        (
            "mathjax 2 mathml script",
            "<span class=\"MathJax\">ZDUBLOWANE</span><script type=\"math/mml\"><math><mfrac><mn>1</mn><mn>3</mn></mfrac></math></script>".to_owned(),
            "$\\frac{1}{3}$\n".to_owned(),
        ),
        (
            "mathjax 2 script escapes nothing",
            "<p><script type=\"math/tex\">a < b &amp; c</script></p>".to_owned(),
            "$a < b &amp; c$\n".to_owned(),
        ),
        (
            "a script of another type is dropped",
            "<p>x<script type=\"text/javascript\">var math = 1;</script>y</p>".to_owned(),
            "xy\n".to_owned(),
        ),
        // The extension's copy of a page's math scripts (Readability removes scripts).
        (
            "math source element after MathJax 2's rendering",
            "<p>Suma <span class=\"MathJax_Preview\"></span><span class=\"MathJax\" id=\"f\"><span>ZDUBLOWANE</span></span><brulion-math-source type=\"math/tex\" id=\"f2\">\\alpha</brulion-math-source> jest.</p>".to_owned(),
            "Suma $\\alpha$ jest.\n".to_owned(),
        ),
        (
            "math source element",
            "<p>Wzór <brulion-math-source type=\"math/tex\">a &lt; b</brulion-math-source> i <brulion-math-source type=\"math/tex; mode=display\">c^2</brulion-math-source></p>".to_owned(),
            "Wzór $a < b$ i\n\n$$c^2$$\n".to_owned(),
        ),
        // Wikipedia: the MathML with its annotation, or only the fallback picture's alt.
        (
            "wikipedia mathml",
            "<p>Pole koła wynosi <span class=\"mwe-math-element mwe-math-element-inline\"><span class=\"mwe-math-mathml-inline mwe-math-mathml-a11y\" style=\"display: none;\"><math xmlns=\"http://www.w3.org/1998/Math/MathML\" alttext=\"{\\displaystyle \\pi r^{2}}\"><semantics><mrow class=\"MJX-TeXAtom-ORD\"><mstyle displaystyle=\"true\" scriptlevel=\"0\"><mi>π</mi><msup><mi>r</mi><mrow><mn>2</mn></mrow></msup></mstyle></mrow><annotation encoding=\"application/x-tex\">{\\displaystyle \\pi r^{2}}</annotation></semantics></math></span><img src=\"https://wikimedia.example/svg/abc\" class=\"mwe-math-fallback-image-inline\" aria-hidden=\"true\" alt=\"{\\displaystyle \\pi r^{2}}\"></span>.</p>".to_owned(),
            "Pole koła wynosi $\\pi r^{2}$.\n".to_owned(),
        ),
        (
            "wikipedia fallback picture only",
            "<p>Twierdzenie <span class=\"mwe-math-element\"><img src=\"https://wikimedia.example/svg/d\" class=\"mwe-math-fallback-image-inline\" alt=\"{\\displaystyle a^{2}+b^{2}=c^{2}}\"></span>.</p>".to_owned(),
            "Twierdzenie $a^{2}+b^{2}=c^{2}$.\n".to_owned(),
        ),
        (
            "wikipedia block",
            "<dl><dd><span class=\"mwe-math-element mwe-math-element-block\"><img src=\"x.svg\" class=\"mwe-math-fallback-image-display\" alt=\"{\\displaystyle \\lambda =2}\"></span></dd></dl>".to_owned(),
            "$$\\lambda =2$$\n".to_owned(),
        ),
        (
            "math with an alttext only",
            "<p>x <math alttext=\"{\\displaystyle \\lambda }\"></math> y</p>".to_owned(),
            "x $\\lambda$ y\n".to_owned(),
        ),
        // Plain MathML (no TeX anywhere): converted.
        (
            "mathml quadratic",
            "<p>Pierwiastki: <math display=\"block\"><mi>x</mi><mo>=</mo><mfrac><mrow><mo>−</mo><mi>b</mi><mo>±</mo><msqrt><msup><mi>b</mi><mn>2</mn></msup><mo>−</mo><mn>4</mn><mi>a</mi><mi>c</mi></msqrt></mrow><mrow><mn>2</mn><mi>a</mi></mrow></mfrac></math></p>".to_owned(),
            "Pierwiastki:\n\n$$x=\\frac{-b\\pm\\sqrt{b^2-4ac}}{2a}$$\n".to_owned(),
        ),
        (
            "mathml pi and Polish text",
            "<p>Dla <math><mi>n</mi><mo>∈</mo><mi>ℕ</mi><mtext> oraz </mtext><mi>x</mi><mo>≥</mo><mn>3,14</mn></math> działa.</p>".to_owned(),
            "Dla $n\\in\\mathbb{N}\\text{ oraz }x\\ge3{,}14$ działa.\n".to_owned(),
        ),
        // MathML with namespace prefixes and self-closing elements.
        (
            "mathml with prefixes",
            "<p><m:math xmlns:m=\"http://www.w3.org/1998/Math/MathML\"><m:mi>a</m:mi><m:mo>+</m:mo><m:mi>b</m:mi></m:math></p>".to_owned(),
            "$a+b$\n".to_owned(),
        ),
        // Pandoc / Sphinx.
        (
            "pandoc inline and display",
            "<p>Znamy <span class=\"math inline\">\\(e^{i\\pi} + 1 = 0\\)</span>.</p><p><span class=\"math display\">\\[\\int_0^\\infty e^{-x}dx = 1\\]</span></p>".to_owned(),
            "Znamy $e^{i\\pi} + 1 = 0$.\n\n$$\\int_0^\\infty e^{-x}dx = 1$$\n".to_owned(),
        ),
        (
            "a math class without delimiters is no formula",
            "<div class=\"math\">Matematyka dla dzieci</div>".to_owned(),
            "Matematyka dla dzieci\n".to_owned(),
        ),
        // The text around: touching letters get a space, dollars of the text never join a formula.
        (
            "a letter touches a formula",
            format!(
                "<p>wektor{}, {}ów i {}{}</p>",
                katex("v", "<mi>v</mi>", false),
                katex("x", "<mi>x</mi>", false),
                katex("a", "<mi>a</mi>", false),
                katex("b", "<mi>b</mi>", false)
            ),
            "wektor $v$, $x$ ów i $a$ $b$\n".to_owned(),
        ),
        (
            "prices beside a formula",
            format!("<p>Cena $10 i {}, razem 15$</p>", katex("x", "<mi>x</mi>", false)),
            "Cena \\$10 i $x$, razem 15$\n".to_owned(),
        ),
        (
            "a stray dollar before a formula",
            format!("<p>zapłać 5${}</p>", katex("x", "<mi>x</mi>", false)),
            "zapłać 5$ $x$\n".to_owned(),
        ),
        // What the editor would not read as one formula is a code span.
        (
            "tex with a backtick",
            format!("<p>{}</p>", katex("a`b", "<mi>a</mi>", false)),
            "`` a`b ``\n".to_owned(),
        ),
        (
            "tex ending in a backslash",
            format!("<p>{}</p>", katex("a\\", "<mi>a</mi>", false)),
            "`a\\`\n".to_owned(),
        ),
        // A table cell: no bars.
        (
            "formula in a table cell",
            format!(
                "<table><tr><th>wartość</th><th>wzór</th></tr><tr><td>moduł</td><td>{}</td></tr></table>",
                katex("|x| + \\|v\\|", "<mi>x</mi>", false)
            ),
            "| wartość | wzór |\n| --- | --- |\n| moduł | $\\vert x\\vert + \\Vert v\\Vert$ |\n".to_owned(),
        ),
        // Code is code.
        (
            "dollars in a code block stay",
            "<article><pre><code>cena = $5 + $x$</code></pre></article>".to_owned(),
            "```\ncena = $5 + $x$\n```\n".to_owned(),
        ),
        // Hostile input: our own marks and slots in a page, unclosed containers, a formula source
        // that is not TeX.
        ("slots in the page", "<p>a\u{E0F4}0\u{E0F5}b\u{E0F2}c\u{E0F3}d</p>".to_owned(), "a0bcd\n".to_owned()),
        (
            "an unclosed container still converts the math in it",
            "<p>x<span class=\"katex\"><span class=\"katex-mathml\"><math><annotation encoding=\"application/x-tex\">y</annotation></math></p><p>z</p>".to_owned(),
            "x $y$\n\nz\n".to_owned(),
        ),
        (
            "an annotation of another encoding",
            "<p><math><semantics><mi>x</mi><annotation encoding=\"application/xhtml+xml\">&lt;b&gt;</annotation></semantics></math></p>".to_owned(),
            "$x$\n".to_owned(),
        ),
        ("math in a comment", "<p>a<!-- <math><mi>x</mi></math> -->b</p>".to_owned(), "ab\n".to_owned()),
    ];
    for (name, html, expected) in rows {
        let out = with_math(&html);
        assert_eq!(out, expected, "{name}");
        assert!(!out.contains("ZDUBLOWANE"), "{name}");
    }
    // The formula of a code block is its text: no slot, no mark, no "$".
    let out = with_math(&format!(
        "<pre><code>{}</code></pre>",
        katex("x", "<mi>x</mi>", false)
    ));
    assert!(
        !out.contains(MATH_SLOT_OPEN) && !out.contains(FORMULA_OPEN),
        "{out}"
    );
    assert!(out.starts_with("```\n"), "{out}");
}

#[test]
fn math_formulas_are_off_by_default() {
    let html = katex("x^2", "<mi>x</mi>", false);
    assert!(!md(&format!("<p>{html}</p>")).contains("$x^2$"));
    assert_eq!(md("<p>a<math><mi>x</mi></math>b</p>"), "ab\n");
}

#[test]
fn mathml_to_tex_rows() {
    let row = |body: &str| format!("<math>{body}</math>");
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "identifiers and numbers",
            row("<mi>x</mi><mo>+</mo><mn>12</mn>"),
            "x+12",
        ),
        (
            "a fraction",
            row("<mfrac><mn>1</mn><mn>2</mn></mfrac>"),
            "\\frac{1}{2}",
        ),
        (
            "a binomial",
            row("<mfrac linethickness=\"0\"><mi>n</mi><mi>k</mi></mfrac>"),
            "\\binom{n}{k}",
        ),
        (
            "a root with an index",
            row("<mroot><mi>x</mi><mn>3</mn></mroot>"),
            "\\sqrt[3]{x}",
        ),
        (
            "a power of a sum",
            row(
                "<msup><mrow><mo>(</mo><mi>a</mi><mo>+</mo><mi>b</mi><mo>)</mo></mrow><mn>2</mn></msup>",
            ),
            "(a+b)^2",
        ),
        (
            "a power of a sum without brackets",
            row("<msup><mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow><mn>2</mn></msup>"),
            "{a+b}^2",
        ),
        (
            "a power of a number",
            row("<msup><mn>12</mn><mn>2</mn></msup>"),
            "{12}^2",
        ),
        (
            "an index and an exponent",
            row("<msubsup><mi>x</mi><mi>i</mi><mn>10</mn></msubsup>"),
            "x_i^{10}",
        ),
        (
            "a script of a script",
            row("<msup><msub><mi>x</mi><mi>i</mi></msub><mn>2</mn></msup>"),
            "{x_i}^2",
        ),
        (
            "a sum",
            row(
                "<munderover><mo>∑</mo><mrow><mi>k</mi><mo>=</mo><mn>0</mn></mrow><mi>n</mi></munderover><msup><mi>q</mi><mi>k</mi></msup>",
            ),
            "\\sum_{k=0}^{n}q^k",
        ),
        (
            "an integral",
            row(
                "<msubsup><mo>∫</mo><mn>0</mn><mn>1</mn></msubsup><mi>f</mi><mo>(</mo><mi>x</mi><mo>)</mo><mi>d</mi><mi>x</mi>",
            ),
            "\\int_{0}^{1}f(x)dx",
        ),
        (
            "a limit",
            row(
                "<munder><mi>lim</mi><mrow><mi>x</mi><mo>→</mo><mn>0</mn></mrow></munder><mfrac><mrow><mi>sin</mi><mo>⁡</mo><mi>x</mi></mrow><mi>x</mi></mfrac>",
            ),
            "\\lim_{x\\to0}\\frac{\\sin x}{x}",
        ),
        (
            "accents",
            row(
                "<mover><mi>x</mi><mo>¯</mo></mover><mover><mi>v</mi><mo>→</mo></mover><mover accent=\"true\"><mi>a</mi><mo>^</mo></mover>",
            ),
            "\\overline{x}\\vec{v}\\hat{a}",
        ),
        (
            "an underline and an overset",
            row("<munder><mi>x</mi><mo>_</mo></munder><mover><mo>=</mo><mi>def</mi></mover>"),
            "\\underline{x}\\overset{\\mathrm{def}}{=}",
        ),
        (
            "Greek letters",
            row("<mi>α</mi><mi>β</mi><mi>Ω</mi><mi>φ</mi><mi>ϕ</mi><mi>ε</mi>"),
            "\\alpha\\beta\\Omega\\varphi\\phi\\varepsilon",
        ),
        (
            "a word as an identifier",
            row("<mi>abc</mi><mi mathvariant=\"normal\">d</mi><mi mathvariant=\"bold\">v</mi>"),
            "\\mathrm{abc}\\mathrm{d}\\mathbf{v}",
        ),
        (
            "mathematical alphanumerics",
            row("<mi>𝑥</mi><mi>𝔸</mi><mi>ℝ</mi>"),
            "x\\mathbb{A}\\mathbb{R}",
        ),
        (
            "text with Polish letters and specials",
            row("<mtext>dla każdego_x &amp; 50%</mtext>"),
            "\\text{dla każdego\\_x \\& 50\\%}",
        ),
        (
            "spaces",
            row("<mi>a</mi><mspace width=\"1em\"></mspace><mi>b</mi><mtext> </mtext><mi>c</mi>"),
            "a\\quad b\\ c",
        ),
        (
            "a decimal comma",
            row("<mn>0,5</mn><mo>+</mo><mn>1.5</mn>"),
            "0{,}5+1.5",
        ),
        (
            "a matrix",
            row(
                "<mrow><mo>(</mo><mtable><mtr><mtd><mn>1</mn></mtd><mtd><mn>0</mn></mtd></mtr><mtr><mtd><mn>0</mn></mtd><mtd><mn>1</mn></mtd></mtr></mtable><mo>)</mo></mrow>",
            ),
            "\\begin{pmatrix} 1 & 0 \\\\ 0 & 1 \\end{pmatrix}",
        ),
        (
            "cases",
            row(
                "<mrow><mo>{</mo><mtable><mtr><mtd><mi>x</mi></mtd><mtd><mtext>dla </mtext><mi>x</mi><mo>&gt;</mo><mn>0</mn></mtd></mtr><mtr><mtd><mn>0</mn></mtd><mtd><mtext>w p.p.</mtext></mtd></mtr></mtable></mrow>",
            ),
            "\\begin{cases} x & \\text{dla }x>0 \\\\ 0 & \\text{w p.p.} \\end{cases}",
        ),
        (
            "fences",
            row("<mfenced open=\"[\" close=\"]\"><mi>a</mi><mi>b</mi></mfenced>"),
            "[a,b]",
        ),
        (
            "a braced set",
            row("<mo>{</mo><mn>1</mn><mo>,</mo><mn>2</mn><mo>}</mo>"),
            "\\{1,2\\}",
        ),
        (
            "semantics without TeX",
            row(
                "<semantics><mrow><mi>y</mi></mrow><annotation encoding=\"MathML-Content\">ignored</annotation></semantics>",
            ),
            "y",
        ),
        (
            "an old square root",
            row("<mo>√</mo><mn>2</mn>"),
            "\\sqrt{2}",
        ),
        (
            "a control word before a letter",
            row("<mi>π</mi><mi>r</mi><mo>≤</mo><mi>x</mi>"),
            "\\pi r\\le x",
        ),
        (
            "an unknown element's text",
            row("<mglyph>ż</mglyph>"),
            "\\text{ż}",
        ),
        ("empty", row("<mrow></mrow>"), ""),
        ("no math element", "<p>x</p>".to_owned(), ""),
    ];
    for (name, mathml, tex) in rows {
        assert_eq!(mathml_to_tex(&mathml), tex, "{name}");
    }
}

#[test]
fn math_formulas_are_bounded() {
    // Deep MathML, a page of thousands of formulas and of unclosed containers: quick, bounded.
    let start = Instant::now();
    let deep = format!(
        "<p><math>{}<mi>x</mi>{}</math></p>",
        "<mrow>".repeat(5000),
        "</mrow>".repeat(5000)
    );
    assert!(with_math(&deep).starts_with('$'));
    let mut many = String::from("<p>");
    for i in 0..20000 {
        many.push_str(&format!(
            "<span class=\"katex\"><math><mi>x</mi><annotation encoding=\"application/x-tex\">x_{i}</annotation></math></span> "
        ));
    }
    many.push_str("</p>");
    let out = with_math(&many);
    assert!(out.contains("$x_9999$"));
    assert!(!out.contains(MATH_SLOT_OPEN));
    let unclosed = "<span class=\"katex\"><math><mi>x</mi>".repeat(50000);
    assert!(!with_math(&unclosed).contains(MATH_SLOT_OPEN));
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

#[test]
fn title() {
    let r = html_to_markdown(
        "<html><head><title>  Mój\n tytuł </title></head><body>x</body></html>",
        &HtmlToMarkdownOptions::default(),
    );
    assert_eq!(r.title, "Mój tytuł");
    assert_eq!(r.markdown, "x\n");
    assert_eq!(
        html_to_markdown("<p>no title</p>", &HtmlToMarkdownOptions::default()).title,
        ""
    );
}

#[test]
fn callbacks() {
    use std::cell::RefCell;
    let seen: Rc<RefCell<Vec<HtmlImage>>> = Rc::new(RefCell::new(Vec::new()));
    let recorded = Rc::clone(&seen);
    let options = HtmlToMarkdownOptions {
        image: Some(Rc::new(move |img: &HtmlImage| {
            recorded.borrow_mut().push(img.clone());
            if img.src.starts_with("data:") {
                "![[assets/x.png]]".to_owned()
            } else {
                String::new()
            }
        })),
        link: Some(Rc::new(|href: &str, label: &str| {
            if href == "inna.html" {
                Some(format!("[[{label}]]"))
            } else {
                None
            }
        })),
        ..HtmlToMarkdownOptions::default()
    };
    let r = html_to_markdown(
        "<p><img src=\"/etc/passwd\"><img src=\"file:///dev/zero\" alt=\"zero\">\
         <img src='data:image/png;base64,iVBO' alt=\"Wykres &amp; dane\"></p>\
         <p><a href=\"inna.html\">Inna</a> <a href=\"https://x.org\">x</a></p>",
        &options,
    );
    let seen = seen.borrow();
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[0].src, "/etc/passwd");
    assert_eq!(seen[1].src, "file:///dev/zero");
    assert_eq!(seen[1].alt, "zero");
    assert_eq!(seen[2].alt, "Wykres & dane");
    assert_eq!(
        r.markdown,
        "![[assets/x.png]]\n\n[[Inna]] [x](https://x.org)\n"
    );
}

#[test]
fn embeds_as_links() {
    let options = HtmlToMarkdownOptions {
        embeds_as_links: true,
        ..HtmlToMarkdownOptions::default()
    };
    let html = "<iframe src=\"https://www.youtube.com/embed/AbCdEf12345?rel=0\" title=\"Żółw je\"></iframe>\
                <iframe src=\"//player.vimeo.com/video/123456\"></iframe>\
                <video controls><source src=\"https://x.org/film.mp4\"></video>\
                <audio src=\"https://x.org/podkast.mp3\" title=\"Odcinek 1\"></audio>\
                <iframe src=\"javascript:alert(1)\"><p>ukryte</p></iframe><p>koniec</p>";
    assert_eq!(
        html_to_markdown(html, &options).markdown,
        "[Żółw je](https://www.youtube.com/watch?v=AbCdEf12345)\n\n<https://vimeo.com/123456>\n\n\
         [film.mp4](https://x.org/film.mp4)\n\n[Odcinek 1](https://x.org/podkast.mp3)\n\nkoniec\n"
    );
    assert_eq!(md(html), "koniec\n");
    // A code block's language is no text of it.
    assert_eq!(
        html_to_plain_text("<pre><code class=\"language-js\">let a;</code></pre>").trim(),
        "let a;"
    );
}

#[test]
fn never_loads_resources() {
    // A stylesheet link, an import and background images must not be read (no hang on /dev/zero,
    // no file access).
    let r = md(
        "<link rel=\"stylesheet\" href=\"file:///dev/zero\"><style>@import url(/dev/zero);</style>\
         <table background=\"/dev/zero\"><tr><td style=\"background-image:url(/dev/zero)\">x</td></tr></table>",
    );
    assert!(r.contains('x'));
}

#[test]
fn malformed() {
    // Unclosed tags, stray closers, deep nesting: no crash, text survives.
    let deep = format!("{}głęboko", "<div><ul><li>".repeat(300));
    assert!(md(&deep).contains("głęboko"));
    assert!(md("<p><b>a<i>b</p></b>c</i><table><tr><td>d").contains('d'));
    assert!(md("</div></p><<<>>>&#xFFFFFF;&#0;").chars().count() < 40);
}

#[test]
fn deep_nesting() {
    // About 1 MB each: nesting deeper than 64 elements is flattened (text and shallow structure
    // stay).
    let rows: Vec<(&str, String)> = vec![
        ("spans", format!("{}głęboko", "<span>".repeat(150_000))),
        ("divs", format!("{}głęboko", "<div>".repeat(150_000))),
        (
            "closed divs",
            format!(
                "{}głęboko{}",
                "<div>".repeat(80_000),
                "</div>".repeat(80_000)
            ),
        ),
        ("lists", format!("{}głęboko", "<ol><li>".repeat(60_000))),
        (
            "unclosed paragraphs",
            format!("{}<p>głęboko", "<p>akapit".repeat(5_000)),
        ),
    ];
    for (name, html) in rows {
        let start = Instant::now();
        let out = md(&html);
        assert!(
            start.elapsed().as_secs() < 60,
            "{name}: {:?}",
            start.elapsed()
        );
        assert!(out.contains("głęboko"), "{name}");
    }
}

#[test]
fn unclosed_paragraphs_stay_separate() {
    // Elements HTML closes implicitly do not count as nesting.
    let out = md(&"<p>akapit".repeat(200));
    assert_eq!(out.matches("akapit").count(), 200);
    assert_eq!(out.matches("\n\n").count(), 199);
}

#[test]
fn long_lists() {
    let mut rows: Vec<(&str, String, String)> = Vec::new();
    let mut html = String::from("<ul>");
    let mut expected = String::new();
    for i in 1..=250 {
        html.push_str(&format!("<li>punkt {i} żółw</li>"));
        expected.push_str(&format!("- punkt {i} żółw\n"));
    }
    rows.push((
        "bullets",
        format!("{html}</ul><p>po liście</p>"),
        format!("{expected}\npo liście\n"),
    ));

    // Items without end tags, an <ol start>: the numbering runs on over the parts.
    let mut html = String::from("<p>przed</p><ol start=\"5\" type=\"1\">");
    for i in 0..450 {
        html.push_str(&format!("\n<li>pozycja {i}"));
    }
    rows.push((
        "ordered from 5",
        format!("{html}</ol>"),
        format!("przed\n\n{}", numbered_items(5, 450, "")),
    ));

    let mut html = String::from("<ol>");
    let mut expected = String::new();
    for i in 0..330 {
        html.push_str(&format!("<li>pozycja {i}"));
        expected.push_str(&format!("{}. pozycja {i}\n", i + 1));
        if i % 10 == 0 {
            html.push_str("<ul><li>a</li><li><b>b</b></li></ul>");
            expected.push_str("\t- a\n\t- **b**\n");
        }
        html.push_str("</li>");
    }
    rows.push(("nested", format!("{html}</ol>"), expected));

    // A long nested list is split too; the outer numbering is unaffected.
    let mut html = String::from("<ol><li>pierwszy<ol>");
    for i in 0..120 {
        html.push_str(&format!("<li>pozycja {i}</li>"));
    }
    html.push_str("</ol></li><li>drugi</li></ol>");
    rows.push((
        "long nested list",
        html,
        format!("1. pierwszy\n{}2. drugi\n", numbered_items(1, 120, "\t")),
    ));

    let mut html = String::from("<blockquote><ul>");
    let mut expected = String::new();
    for i in 0..220 {
        html.push_str(&format!(
            "<li><input type=checkbox{}> zadanie {i}</li>",
            if i % 3 != 0 { "" } else { " checked" }
        ));
        expected.push_str(&format!(
            "> - [{}] zadanie {i}\n",
            if i % 3 != 0 { " " } else { "x" }
        ));
    }
    rows.push((
        "tasks in a quote",
        format!("{html}</ul></blockquote>"),
        expected,
    ));

    // Empty items are not counted; the numbering follows.
    let mut html = String::from("<ol>");
    let mut expected = String::new();
    let mut number = 0;
    for i in 0..300 {
        if i % 7 == 3 {
            html.push_str("<li></li>");
            continue;
        }
        html.push_str(&format!("<li>pozycja {i}</li>"));
        number += 1;
        expected.push_str(&format!("{number}. pozycja {i}\n"));
    }
    rows.push(("empty items", format!("{html}</ol>"), expected));

    // Two long lists, one after the other: still two lists.
    let mut html = String::from("<ol>");
    for i in 0..150 {
        html.push_str(&format!("<li>pozycja {i}</li>"));
    }
    html.push_str("</ol><ol start=\"1000\">");
    for i in 0..150 {
        html.push_str(&format!("<li>pozycja {i}</li>"));
    }
    rows.push((
        "two lists",
        format!("{html}</ol>"),
        format!(
            "{}{}",
            numbered_items(1, 150, ""),
            numbered_items(1000, 150, "")
        ),
    ));

    for (name, html, expected) in rows {
        assert_eq!(md(&html), expected, "{name}");
    }
}

/// A small generator of hostile list documents (the C++'s `HtmlListGenerator` over an own
/// pseudo-random stream).
struct Generator(u64);

impl Generator {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn pick<'a>(&mut self, options: &[&'a str]) -> &'a str {
        options[self.below(options.len())]
    }

    fn word(&mut self) -> &'static str {
        const WORDS: [&str; 16] = [
            "żółw",
            "Zażółć gęślą jaźń",
            "Łódź",
            "kot",
            "a &amp; b",
            "1.",
            "**",
            "[ ]",
            "  ",
            "#tag",
            "&nbsp;",
            "ćma",
            "- nie lista",
            "x &lt; y",
            "x < y",
            "a <3",
        ];
        WORDS[self.below(WORDS.len())]
    }

    fn inline(&mut self) -> String {
        let mut s = String::new();
        for _ in 0..self.below(4) {
            let word = self.word();
            match self.below(11) {
                0 => s.push_str(&format!("<b>{word}")),
                1 => s.push_str(&format!("<i>{word}</i>")),
                2 => s.push_str(&format!("<a href=\"https://x.org/a\">{word}</a>")),
                3 => s.push_str("<br>"),
                4 => s.push_str("<img src=\"https://x.org/i.png\" alt=\"obraz\">"),
                5 => s.push_str("<input type=checkbox checked> "),
                6 => s.push_str("<code>k`d</code>"),
                7 => s.push_str("<!-- komentarz <li> -->"),
                8 => s.push_str(&format!("<p>{word}")),
                _ => {
                    s.push_str(word);
                    s.push(' ');
                }
            }
        }
        s
    }

    fn list(&mut self, depth: usize) -> String {
        let tag = if self.below(2) == 0 { "ol" } else { "ul" };
        let attrs = self.pick(&[
            "",
            " start=\"3\"",
            " start=x",
            " class='todo-list'",
            " style=\"margin:0\"",
            " / ",
        ]);
        let mut s = format!("<{tag}{attrs}>");
        for _ in 0..self.below(if depth == 0 { 8 } else { 4 }) {
            let li = self.pick(&[
                "<li>",
                "<li class=\"checked\">",
                "<li class=unchecked>",
                "<li/>",
                "<li value=7>",
            ]);
            let word = self.word();
            s.push_str(li);
            match self.below(8) {
                0 => {}
                1 if depth < 3 => {
                    s.push_str(&self.inline());
                    s.push_str(&self.list(depth + 1));
                }
                2 => s.push_str(&format!("<p>{word}</p><p>{word}</p>")),
                3 => s.push_str(&format!("<div>{word}</div>{word}")),
                4 => s.push_str(&format!("{word}</b>")),
                5 => s.push_str("<pre>a  b</pre>"),
                _ => s.push_str(&self.inline()),
            }
            if self.below(100) < 60 {
                s.push_str("</li>");
            }
        }
        if self.below(100) < 85 {
            s.push_str(&format!("</{tag}>"));
        }
        s
    }

    fn document(&mut self) -> String {
        let mut s = String::new();
        if self.below(5) == 0 {
            s.push_str("<html><head><title>Tytuł</title></head><body>");
        }
        for _ in 0..1 + self.below(4) {
            match self.below(8) {
                0 => s.push_str(&format!("<p>{}</p>", self.inline())),
                1 => s.push_str(&format!("<blockquote>{}</blockquote>", self.list(0))),
                2 => s.push_str(&format!(
                    "<table><tr><td>{}</td><td>x</td></tr></table>",
                    self.list(0)
                )),
                3 => s.push_str("<pre>kod\n  wcięty</pre>"),
                4 => s.push_str(&format!("<div>{}{}</div>", self.inline(), self.list(1))),
                _ => s.push_str(&self.list(0)),
            }
            if self.below(5) == 0 {
                s.push_str(self.pick(&["\n", "<hr>", "tekst luzem", "<p>", "</div>"]));
            }
        }
        s
    }
}

#[test]
fn generated_documents_convert() {
    // Property: hostile documents convert, and nothing of the conversion's own markers leaks into
    // the Markdown or the plain text.
    let mut generator = Generator(20_261_017);
    for _ in 0..1500 {
        let html = generator.document();
        for out in [md(&html), html_to_plain_text(&html)] {
            assert!(!out.contains("brulion-img:"), "{html}");
            assert!(
                !out.chars().any(|c| ('\u{E000}'..='\u{E003}').contains(&c)),
                "{html}"
            );
        }
    }
}

#[test]
fn list_part_prefix_cannot_be_forged() {
    // A document's own -qt-list-number-prefix never makes a list continue the numbering of
    // another; the marker character in text stays text.
    let mut html = format!("<ol>{}</ol>", "<li>a</li>".repeat(60));
    for prefix in ["\\E004 0", "\\E004 0:0", "\\E004 "] {
        html.push_str(&format!(
            "<p>p</p><ol style=\"-qt-list-number-prefix:'{prefix}'\"><li>b</li><li>c</li></ol>"
        ));
    }
    let out = md(&html);
    let split: String = (1..=60).map(|i| format!("{i}. a\n")).collect();
    assert!(out.starts_with(&split));
    assert_eq!(out.matches("1. b\n2. c\n").count(), 3);
    assert_eq!(md("<p>x\u{E004}y</p>"), "x\u{E004}y\n");
}

#[test]
fn long_list_is_linear() {
    const ITEMS: usize = 20000;
    let mut flat = String::from("<ul>");
    let mut ordered = String::from("<ol start=\"7\">");
    let mut nested = String::from("<ul>");
    for i in 0..ITEMS {
        flat.push_str(&format!("<li>punkt zażółć {i}</li>"));
        ordered.push_str(&format!("<li>pozycja {i}"));
        nested.push_str(&format!(
            "<li>punkt {i}{}</li>",
            if i % 10 == 0 {
                "<ul><li>a</li><li>b</li></ul>"
            } else {
                ""
            }
        ));
    }
    let rows = [
        ("flat", format!("{flat}</ul>"), ITEMS),
        ("ordered", format!("{ordered}</ol>"), ITEMS),
        ("nested", format!("{nested}</ul>"), ITEMS + ITEMS / 10 * 2),
    ];
    for (name, html, lines) in rows {
        let start = Instant::now();
        let out = md(&html);
        assert!(
            start.elapsed().as_secs() < 40,
            "{name}: {:?}",
            start.elapsed()
        );
        assert_eq!(out.matches('\n').count(), lines, "{name}");
        assert!(out.ends_with("19999\n"), "{name}");
    }
}

#[test]
fn escape() {
    let rows: Vec<(&str, &str, bool, &str)> = vec![
        (
            "plain polish",
            "Zażółć gęślą jaźń",
            true,
            "Zażółć gęślą jaźń",
        ),
        ("lone star", "5 * 3", true, "5 * 3"),
        ("emphasis star", "a*b*", true, "a\\*b\\*"),
        (
            "intraword underscore",
            "snake_case_name",
            true,
            "snake_case_name",
        ),
        ("underscore emphasis", "_x_", true, "\\_x\\_"),
        ("dash list", "- x", true, "\\- x"),
        ("dash list mid line", "- x", false, "- x"),
        ("plus list", "+ x", true, "\\+ x"),
        ("number paren", "12) x", true, "12\\) x"),
        ("quote", "> x", true, "\\> x"),
        ("heading", "## x", true, "\\## x"),
        ("tag kept", "#praca", true, "#praca"),
        ("rule", "---", true, "\\---"),
        ("tilde fence", "~~~", true, "\\~~~"),
        ("strike", "~~x~~", false, "\\~~x\\~~"),
        ("backslash", "a\\b \\* c\\", false, "a\\b \\\\\\* c\\\\"),
        ("markdown link", "[a](b)", false, "[a\\](b)"),
        ("embed", "![x]", false, "!\\[x]"),
        ("footnote", "[^1]", false, "\\[^1]"),
        ("html", "<b>x</b> a < b", false, "\\<b>x\\</b> a < b"),
        ("block id", "tekst ^abc", false, "tekst \\^abc"),
        ("checkbox at line start", "[ ] x", true, "\\[ ] x"),
        ("checkbox mid line", "[ ] x", false, "[ ] x"),
        // Any one character in brackets is a task state for Brulion (`[?]`, `[…]`).
        (
            "custom checkbox at line start",
            "[…] dalej",
            true,
            "\\[…] dalej",
        ),
        ("checkbox alone", "[?]", true, "\\[?]"),
        ("brackets with a word", "[ab] x", true, "[ab] x"),
        // Dollars that would pair into a formula (SYNTAX §11): the opening one is escaped.
        (
            "prices pairing",
            "Cena $10, Netflix 15$",
            false,
            "Cena \\$10, Netflix 15$",
        ),
        ("formula look-alikes", "$x$ i $y$", true, "\\$x$ i \\$y$"),
        ("display look-alike", "$$E=mc^2$$", false, "\\$\\$E=mc^2$$"),
        (
            "dollars pairing in turn",
            "$a $b$ c$",
            false,
            "\\$a \\$b$ c$",
        ),
        ("dollar after a backslash", "a\\$x$", false, "a\\\\\\$x$"),
        (
            "prices pairing with nothing",
            "$5 i $10 za żółwia",
            false,
            "$5 i $10 za żółwia",
        ),
        (
            "suffix prices pairing with nothing",
            "15$, 10$/h i $PATH:$HOME",
            false,
            "15$, 10$/h i $PATH:$HOME",
        ),
        // A bare URL keeps its dollars (its link would change): the text's dollar is escaped.
        (
            "bare URL with a dollar",
            "Zobacz https://x.org/?p=$5 – kosztuje 10$",
            false,
            "Zobacz https://x.org/?p=$5 – kosztuje 10\\$",
        ),
    ];
    for (name, text, line_start, expected) in rows {
        assert_eq!(
            escape_markdown_text(text, line_start, false),
            expected,
            "{name}"
        );
    }
}

#[test]
fn text_formulas() {
    let rows: Vec<(&str, &str, &str)> = vec![
        ("no dollars", "Zażółć gęślą jaźń\n", "Zażółć gęślą jaźń\n"),
        (
            "paragraph lines",
            "Cena $10\nrazem 15$\n",
            "Cena \\$10\nrazem 15$\n",
        ),
        (
            "separate blocks",
            "# Cena $10\n\n- razem 15$\n- $5\n\nkoniec 3$\n",
            "# Cena $10\n\n- razem 15$\n- $5\n\nkoniec 3$\n",
        ),
        (
            "list item with lines",
            "- [ ] Bilet $10\n  parking 5$\n",
            "- [ ] Bilet \\$10\n  parking 5$\n",
        ),
        (
            "code lines end a formula",
            "- Bilet $10\n  ```\n  $x$\n  ```\n  parking 5$\n",
            "- Bilet $10\n  ```\n  $x$\n  ```\n  parking 5$\n",
        ),
        // A property's value is shown with the text but stays as written: the dollar of the text
        // is escaped instead.
        (
            "property values stay",
            "- Spotkanie $10\n  location:: Sala $5\n  koszt 5$\n",
            "- Spotkanie $10\n  location:: Sala $5\n  koszt 5\\$\n",
        ),
        (
            "callout title apart",
            "> [!note] Cena $10\n> razem 15$\n",
            "> [!note] Cena $10\n> razem 15$\n",
        ),
        (
            "callout text",
            "> [!note] Ceny\n> Cena $10\n> razem 15$\n",
            "> [!note] Ceny\n> Cena \\$10\n> razem 15$\n",
        ),
        (
            "blank quote line ends a formula",
            "> Cena $10\n>\n> razem 15$\n",
            "> Cena $10\n>\n> razem 15$\n",
        ),
        (
            "quote lines",
            "> Cena $10\n> razem 15$\n",
            "> Cena \\$10\n> razem 15$\n",
        ),
        // A line with only a bullet is no blank line: the editor shows the bullet.
        (
            "bullet line in a quote",
            "> Cena $10\n> -\n> razem 15$\n",
            "> Cena \\$10\n> -\n> razem 15$\n",
        ),
        (
            "fenced and inline code",
            "`$x$` i $5\n\n```\n$y$\n```\n",
            "`$x$` i $5\n\n```\n$y$\n```\n",
        ),
        (
            "frontmatter",
            "---\ntytuł: $x$\n---\nCena $x$\n",
            "---\ntytuł: $x$\n---\nCena \\$x$\n",
        ),
        (
            "table cells",
            "| $15 | 10$ |\n| --- | --- |\n| $x$ | =$a$ |\n",
            "| $15 | 10$ |\n| --- | --- |\n| \\$x$ | =$a$ |\n",
        ),
        // Rows split at every pipe, also inside code; a header cell is never a table formula.
        (
            "table code split by pipes",
            "| `a | $x$ | b` |\n| --- | --- | --- |\n",
            "| `a | \\$x$ | b` |\n| --- | --- | --- |\n",
        ),
        (
            "table header with =",
            "| =$a$ |\n| --- |\n| =$b$ |\n",
            "| =\\$a$ |\n| --- |\n| =$b$ |\n",
        ),
        (
            "wiki link and text",
            "Kurs $1 [[Plik$a]] i 15$\n",
            "Kurs \\$1 [[Plik$a]] i 15$\n",
        ),
        (
            "link targets stay",
            "[[Plik $a|etykieta]] ((abc$)) <https://x.org/$1> https://x.org/b$ ![o](a$b.png)\n",
            "[[Plik $a|etykieta]] ((abc$)) <https://x.org/$1> https://x.org/b$ ![o](a$b.png)\n",
        ),
        (
            "formula opened in a link",
            "[a](https://x.org/$a) b$\n",
            "[a](https://x.org/$a) b\\$\n",
        ),
        // What the editor does not link is text.
        (
            "no links but text",
            "www.x.org/$a$ i ftp://x/$b$ i zobaczhttps://x.org/$c$\n",
            "www.x.org/\\$a$ i ftp://x/\\$b$ i zobaczhttps://x.org/\\$c$\n",
        ),
        (
            "URL ends at a quote",
            "\"https://x.org/a\"$b$ i <https://x.org/$c$>\n",
            "\"https://x.org/a\"\\$b$ i <https://x.org/$c$>\n",
        ),
        (
            "raw tag is text",
            "Tekst <span title=\"$x$\">a</span>\n",
            "Tekst <span title=\"\\$x$\">a</span>\n",
        ),
        (
            "display formula lines",
            "Tekst\n\n$$\n- a\n$$\n",
            "Tekst\n\n\\$\\$\n- a\n$$\n",
        ),
        // The importer's own formulas (between the formula marks) stay; text dollars that would
        // pair with them are escaped.
        (
            "importer formulas",
            "Cena $5,\u{E0F2}$x$\u{E0F3} i \u{E0F2}$y$\u{E0F3} 15$\n",
            "Cena \\$5,\u{E0F2}$x$\u{E0F3} i \u{E0F2}$y$\u{E0F3} 15$\n",
        ),
        (
            "escaped dollars",
            "\\$x$ i \\$5 15$\n",
            "\\$x$ i \\$5 15$\n",
        ),
    ];
    for (name, markdown, expected) in rows {
        let out = escape_text_formulas(markdown);
        assert_eq!(out, expected, "{name}");
        assert_eq!(escape_text_formulas(&out), out, "{name}");
    }
}

// A hostile chain of dollars pairing in turn ("$a $b $c … z$ y$ …") ends after a few rounds with
// every dollar escaped that may change: no formula is left, in linear time per round.
#[test]
fn text_formulas_chain() {
    let chain = format!("{}{}", "$a ".repeat(2000), "b$ ".repeat(2000));
    let start = Instant::now();
    let out = escape_text_formulas(&chain);
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    assert!(find_math_spans(&mask_inline_code(&out)).is_empty());
    assert_eq!(out.replace('\\', ""), chain);
    let escaped = escape_markdown_text(&chain, false, false);
    assert!(find_math_spans(&escaped).is_empty());

    // Link syntax without its end ("<a", "[[", "((") is looked for once per line, not once per
    // opening, and a bare URL by the start of each word only: still linear.
    let open = "<a[[((".repeat(30000);
    let start = Instant::now();
    let links = escape_text_formulas(&format!("$x$ {open} 5$\n"));
    assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    assert_eq!(links, format!("\\$x$ {open} 5$\n"));
}
