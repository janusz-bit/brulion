//! A page's HTML as Markdown (`tst_clipper`: articleFixture, mathFixture, convert,
//! deepNestingIsQuick, pictureTokens, resolve).

use brulion_clipper::{
    ConvertedHtml, MAX_PICTURES, PictureList, convert_html, picture_token, replace_picture_tokens,
    resolve_web_url,
};
use brulion_qurl::Url;
use proptest::prelude::*;

fn fixture(name: &str) -> String {
    let path = format!(
        "{}/../../../tests/data/clipper/fixtures/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    brulion_qt::from_utf8(&bytes)
}

/// Markdown with the picture tokens as Markdown pictures from the internet (or the data: kept).
fn with_remote_pictures(markdown: &str, pictures: &PictureList) -> String {
    replace_picture_tokens(markdown, &|index, in_link| {
        if in_link || index >= pictures.pictures().len() {
            return String::new();
        }
        let p = &pictures.pictures()[index];
        format!("![{}]({})", p.alt, p.source)
    })
}

const BASE: &str = "https://przyroda.example/artykuly/zolw.html";

fn to_markdown(html: &str) -> String {
    let mut pictures = PictureList::new();
    let c = convert_html(html, &Url::new(BASE), &mut pictures, false);
    with_remote_pictures(&c.markdown, &pictures)
}

#[test]
fn article_fixture() {
    let mut pictures = PictureList::new();
    let c: ConvertedHtml = convert_html(
        &fixture("artykul.html"),
        &Url::new("https://przyroda.example/artykuly/zolw-stepowy.html"),
        &mut pictures,
        true,
    );
    let markdown = with_remote_pictures(&c.markdown, &pictures);
    assert_eq!(markdown, fixture("artykul.md"));
    assert_eq!(pictures.pictures().len(), 2);
    assert!(
        c.plain_text
            .contains("Żółw stepowy (Testudo horsfieldii) to gad")
    );
    assert!(!c.plain_text.contains("tracker"));
}

/// Formulas of every source (KaTeX, MathJax 3 and 2, Wikipedia, MathML) among Polish text.
#[test]
fn math_fixture() {
    let mut pictures = PictureList::new();
    let c = convert_html(
        &fixture("wzory.html"),
        &Url::new("https://matematyka.example/artykuly/wzory.html"),
        &mut pictures,
        true,
    );
    let markdown = with_remote_pictures(&c.markdown, &pictures);
    assert_eq!(markdown, fixture("wzory.md"));
    assert!(pictures.pictures().is_empty()); // Wikipedia's rendering as a picture is not saved
    assert!(!markdown.contains("2a−b")); // no rendered copy
}

#[test]
fn convert() {
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "figure with a caption",
            "<figure><img src=\"/img/a.png\" alt=\"Wykres\"><figcaption>Rys. 1: <b>wzrost</b></figcaption></figure><p>Dalej</p>",
            "![Wykres](https://przyroda.example/img/a.png)\n\n*Rys. 1:* ***wzrost***\n\nDalej\n",
        ),
        (
            "sections do not run together",
            "<header>Nagłówek strony</header><section>Pierwsza</section><aside>Na marginesie</aside><footer>Stopka</footer>",
            "Nagłówek strony\nPierwsza\nNa marginesie\nStopka\n",
        ),
        (
            "details and summary",
            "<details><summary>Więcej</summary><p>Ukryte</p></details>",
            "**Więcej**\n\nUkryte\n",
        ),
        (
            "lazy picture",
            "<img src=\"data:image/gif;base64,R0lGODlhAQABAAAAACw=\" data-src=\"zdj/zolw.jpg\">",
            "![](https://przyroda.example/artykuly/zdj/zolw.jpg)\n",
        ),
        (
            "srcset only",
            "<img srcset=\"a.jpg 320w, b.jpg 1024w\" alt=\"Żółw\">",
            "![Żółw](https://przyroda.example/artykuly/b.jpg)\n",
        ),
        (
            "protocol-relative picture",
            "<img src=\"//cdn.example/x.png\">",
            "![](https://cdn.example/x.png)\n",
        ),
        (
            "picture of another scheme dropped",
            "<p>a<img src=\"file:///etc/passwd\">b</p>",
            "ab\n",
        ),
        (
            "relative links",
            "<p><a href=\"../inne/strona.html\">inna</a> <a href=\"/\">start</a></p>",
            "[inna](https://przyroda.example/inne/strona.html) [start](https://przyroda.example/)\n",
        ),
        (
            "fragment",
            "<p>Przypis<a href=\"#p1\">1</a></p>",
            "Przypis[1](https://przyroda.example/artykuly/zolw.html#p1)\n",
        ),
        (
            "mailto",
            "<p><a href=\"mailto:redakcja@przyroda.example\">napisz</a></p>",
            "[napisz](mailto:redakcja@przyroda.example)\n",
        ),
        (
            "javascript link",
            "<p><a href=\"java&#x09;script:alert(1)\">kliknij</a></p>",
            "kliknij\n",
        ),
        (
            "data link",
            "<p><a href=\"data:text/html,&lt;script&gt;\">tu</a></p>",
            "tu\n",
        ),
        (
            "picture linking to itself",
            "<a href=\"duze.jpg\"><img src=\"male.jpg\" alt=\"Żółw\"></a>",
            "![Żółw](https://przyroda.example/artykuly/male.jpg)\n",
        ),
        (
            "picture linking elsewhere",
            "<a href=\"/artykul\"><img src=\"m.jpg\" alt=\"Okładka\"></a>",
            "[![Okładka](https://przyroda.example/artykuly/m.jpg)](https://przyroda.example/artykul)\n",
        ),
        (
            "youtube player",
            "<iframe src=\"https://www.youtube-nocookie.com/embed/AbCdEf12345\" title=\"Film\"></iframe>",
            "[Film](https://www.youtube.com/watch?v=AbCdEf12345)\n",
        ),
        (
            "video with a source",
            "<video controls><source src=\"/media/zolw.mp4\" type=\"video/mp4\">Brak</video>",
            "[zolw.mp4](https://przyroda.example/media/zolw.mp4)\n",
        ),
        (
            "frame of javascript",
            "<iframe src=\"javascript:alert(1)\"></iframe><p>x</p>",
            "x\n",
        ),
        (
            "github code",
            "<div class=\"highlight highlight-source-rust notranslate\"><pre>fn main() {}\n</pre></div>",
            "```rust\nfn main() {}\n```\n",
        ),
        (
            "code language on pre",
            "<pre class=\"lang-sql\"><code>SELECT 1;</code></pre>",
            "```sql\nSELECT 1;\n```\n",
        ),
        (
            "data-lang",
            "<pre data-lang=\"python\">print('żółw')</pre>",
            "```python\nprint('żółw')\n```\n",
        ),
        (
            "scripts and handlers",
            "<p onclick=\"steal()\">Tekst<script>alert(1)</script><style>p{}</style></p><svg><script>alert(2)</script></svg><img src=x onerror=alert(3)>",
            "Tekst![](https://przyroda.example/artykuly/x)\n",
        ),
        ("tokens in the input", "<p>a\u{E0B0}0\u{E0B1}b</p>", "a0b\n"),
        (
            "formula dollars",
            "<p>Cena $10, a <b>karmy</b> 15$</p>",
            "Cena \\$10, a **karmy** 15$\n",
        ),
    ];
    for (name, html, expected) in rows {
        assert_eq!(to_markdown(html), expected, "{name}");
    }
}

#[test]
fn deep_nesting_is_quick() {
    let html = format!("{}głęboko{}", "<div>".repeat(20000), "</div>".repeat(20000));
    let started = std::time::Instant::now();
    assert_eq!(to_markdown(&html), "głęboko\n");
    assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
}

#[test]
fn picture_tokens() {
    let mut list = PictureList::new();
    let a = list.add("https://a.example/1.png", "Jeden\n  obraz");
    assert_eq!(list.add("https://a.example/1.png", "inny"), a);
    assert!(list.add("javascript:x", "").is_empty());
    assert!(list.add("ftp://a.example/x.png", "").is_empty());
    let b = list.add("data:image/png;base64,AAAA", "");
    assert_eq!(list.pictures().len(), 2);
    assert_eq!(list.pictures()[0].alt, "Jeden obraz");
    let md = format!(
        "x {a} [{b}](https://h.example/) {} \u{E0B0}",
        picture_token(99)
    );
    let out = replace_picture_tokens(&md, &|index, in_link| {
        if in_link {
            format!("LINK{index}")
        } else {
            format!("P{index}")
        }
    });
    assert_eq!(out, "x P0 LINK1 P99 ");
    for i in 0..MAX_PICTURES + 10 {
        list.add(&format!("https://a.example/{}.png", i + 2), "");
    }
    assert_eq!(list.pictures().len(), MAX_PICTURES);
}

#[test]
fn resolve() {
    let base = Url::new(BASE);
    let rows: Vec<(&str, &str, &str)> = vec![
        (
            "relative",
            "img/a.png",
            "https://przyroda.example/artykuly/img/a.png",
        ),
        ("root", "/a.png", "https://przyroda.example/a.png"),
        (
            "protocol-relative",
            "//cdn.example/a.png",
            "https://cdn.example/a.png",
        ),
        (
            "absolute",
            "http://inny.example/a.png",
            "http://inny.example/a.png",
        ),
        ("tab inside", "ht\ttps://a.example/x", "https://a.example/x"),
        ("javascript", "javascript:alert(1)", ""),
        ("file", "file:///etc/passwd", ""),
        ("empty", "", ""),
    ];
    for (name, url, expected) in rows {
        let shown = resolve_web_url(url, &base)
            .map(|u| u.to_string_removing(false, false, false))
            .unwrap_or_default();
        assert_eq!(shown, expected, "{name}");
    }
}

proptest! {
    /// Any HTML — also the pieces of tags, quotes and tokens — is converted without a panic, and
    /// no picture token survives once the pictures are placed.
    #[test]
    fn hostile_html_never_panics(html in "[<>/a-z=\"' &;#:.\\u{E0B0}\\u{E0B1}0-9\\n]{0,300}") {
        let mut pictures = PictureList::new();
        let c = convert_html(&html, &Url::new(BASE), &mut pictures, true);
        let shown = replace_picture_tokens(&c.markdown, &|_, _| String::new());
        let token_left = shown.contains(['\u{E0B0}', '\u{E0B1}']);
        prop_assert!(!token_left, "a picture token is left");
        prop_assert!(pictures.pictures().len() <= MAX_PICTURES);
    }

    #[test]
    fn resolving_never_gives_other_than_http(raw in ".{0,100}") {
        if let Some(url) = resolve_web_url(&raw, &Url::new(BASE)) {
            prop_assert!(url.scheme() == "http" || url.scheme() == "https");
            prop_assert!(!url.host().is_empty());
        }
    }
}
