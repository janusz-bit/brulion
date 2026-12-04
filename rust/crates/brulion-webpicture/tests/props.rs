//! Property tests: any text parses without a panic; an encoded URL reads back to itself; names
//! and formats never panic.

use brulion_webpicture::*;
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn anything_parses(text in "\\PC{0,80}", bytes in prop::collection::vec(any::<u8>(), 0..64)) {
        for mode in [ParsingMode::Strict, ParsingMode::Tolerant] {
            let u = Url::parse(&text, mode);
            let _ = (u.is_valid(), u.host(), u.path_decoded(), u.to_encoded(), u.to_display_string());
        }
        let _ = (is_web_url(&text), is_private_host(&text), sniff_format(&bytes));
    }

    #[test]
    fn encoded_urls_read_back(
        scheme in prop::sample::select(vec!["http", "https", "HTTP"]),
        host in prop::sample::select(vec!["example.com", "przykład.pl", "żółw.xyz", "127.1", "[::1]", "nas"]),
        path in "(/[a-zA-Z0-9ąćęłńóśźż %.~_-]{0,8}){0,3}",
        query in proptest::option::of("[a-z=&ż ]{0,8}"),
    ) {
        let text = format!("{scheme}://{host}{path}{}", query.map(|q| format!("?{q}")).unwrap_or_default());
        let u = Url::new(&text);
        prop_assume!(u.is_valid());
        let encoded = u.to_encoded();
        prop_assert!(encoded.is_ascii());
        let again = Url::parse(&encoded, ParsingMode::Strict);
        prop_assert!(again.is_valid(), "{}", encoded);
        prop_assert_eq!(again.to_encoded(), encoded);
        prop_assert_eq!(key_of(&again), key_of(&u));
        let name = attachment_name(&u, "png");
        prop_assert!(name.ends_with(".png") && !name.contains('/'));
    }
}
