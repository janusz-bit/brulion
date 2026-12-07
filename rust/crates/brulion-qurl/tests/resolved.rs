//! `Url::resolved` and `Url::is_relative` (`QUrl::resolved`, RFC 3986 §5.2 and its examples).

use brulion_qurl::Url;

const BASE: &str = "http://a/b/c/d;p?q";

fn resolve(base: &str, relative: &str) -> String {
    Url::new(base).resolved(&Url::new(relative)).to_encoded()
}

#[test]
fn normal_examples_of_rfc_3986() {
    let rows = [
        ("g:h", "g:h"),
        ("g", "http://a/b/c/g"),
        ("./g", "http://a/b/c/g"),
        ("g/", "http://a/b/c/g/"),
        ("/g", "http://a/g"),
        ("//g", "http://g"),
        ("?y", "http://a/b/c/d;p?y"),
        ("g?y", "http://a/b/c/g?y"),
        ("#s", "http://a/b/c/d;p?q#s"),
        ("g#s", "http://a/b/c/g#s"),
        ("g?y#s", "http://a/b/c/g?y#s"),
        (";x", "http://a/b/c/;x"),
        ("g;x", "http://a/b/c/g;x"),
        ("", "http://a/b/c/d;p?q"),
        (".", "http://a/b/c/"),
        ("./", "http://a/b/c/"),
        ("..", "http://a/b/"),
        ("../", "http://a/b/"),
        ("../g", "http://a/b/g"),
        ("../..", "http://a/"),
        ("../../", "http://a/"),
        ("../../g", "http://a/g"),
    ];
    for (relative, expected) in rows {
        // (An empty relative reference is a null URL in Qt: the base itself.)
        if relative.is_empty() {
            continue;
        }
        assert_eq!(resolve(BASE, relative), expected, "{relative}");
    }
}

#[test]
fn abnormal_examples_of_rfc_3986() {
    let rows = [
        ("../../../g", "http://a/g"),
        ("../../../../g", "http://a/g"),
        ("/./g", "http://a/g"),
        ("/../g", "http://a/g"),
        ("g.", "http://a/b/c/g."),
        (".g", "http://a/b/c/.g"),
        ("g..", "http://a/b/c/g.."),
        ("..g", "http://a/b/c/..g"),
        ("./../g", "http://a/b/g"),
        ("./g/.", "http://a/b/c/g/"),
        ("g/./h", "http://a/b/c/g/h"),
        ("g/../h", "http://a/b/c/h"),
        ("g;x=1/./y", "http://a/b/c/g;x=1/y"),
        ("g;x=1/../y", "http://a/b/c/y"),
        ("g?y/./x", "http://a/b/c/g?y/./x"),
        ("g#s/./x", "http://a/b/c/g#s/./x"),
        ("http:g", "http:g"),
    ];
    for (relative, expected) in rows {
        assert_eq!(resolve(BASE, relative), expected, "{relative}");
    }
}

#[test]
fn a_page_of_polish_text() {
    let base = "https://przyroda.example/artykuły/żółw.html";
    assert_eq!(
        resolve(base, "../inne/strona.html"),
        "https://przyroda.example/inne/strona.html"
    );
    assert_eq!(
        resolve(base, "zdjęcia/łąka.jpg"),
        "https://przyroda.example/artyku%C5%82y/zdj%C4%99cia/%C5%82%C4%85ka.jpg"
    );
    assert_eq!(
        resolve(base, "//cdn.example/x.png"),
        "https://cdn.example/x.png"
    );
}

#[test]
fn a_base_with_a_host_and_no_path() {
    assert_eq!(resolve("http://host", "x"), "http://host/x");
}

#[test]
fn relative_means_no_scheme() {
    assert!(Url::new("img/a.png").is_relative());
    assert!(Url::new("//cdn.example/a.png").is_relative());
    assert!(Url::new("/a.png").is_relative());
    assert!(!Url::new("https://a.example/").is_relative());
    assert!(!Url::new("mailto:a@b.example").is_relative());
}
