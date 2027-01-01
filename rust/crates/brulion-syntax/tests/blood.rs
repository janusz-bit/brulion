use brulion_syntax::{
    BloodState, BloodStateKind, BloodToken, is_blood_language, lex_blood, lex_blood_line,
};

#[test]
fn recognises_blood_language_tags() {
    assert!(is_blood_language("blood"));
    assert!(is_blood_language("BLOOD"));
    assert!(is_blood_language(" bl "));
    assert!(!is_blood_language("luau"));
    assert!(!is_blood_language("rust"));
}

#[test]
fn lexes_effects_handlers_calls_strings_and_polish_utf8() {
    let source = "effect Log { op write(msg: String) }\nfn run() / {Log} { perform write(\"żółć\"); let n = 42 } // koniec";
    let lines = lex_blood(source);
    assert_eq!(lines.len(), 2);

    let line0: Vec<(BloodToken, &str)> = lines[0]
        .iter()
        .map(|s| (s.kind, &source[s.from..s.from + s.length]))
        .collect();
    assert!(line0.contains(&(BloodToken::Keyword, "effect")));
    assert!(line0.contains(&(BloodToken::Keyword, "op")));
    assert!(line0.contains(&(BloodToken::Function, "write")));
    assert!(line0.contains(&(BloodToken::Builtin, "String")));

    let line1_src = source.split('\n').nth(1).unwrap();
    let line1: Vec<(BloodToken, &str)> = lines[1]
        .iter()
        .map(|s| (s.kind, &line1_src[s.from..s.from + s.length]))
        .collect();
    assert!(line1.contains(&(BloodToken::Keyword, "fn")));
    assert!(line1.contains(&(BloodToken::Keyword, "perform")));
    assert!(line1.contains(&(BloodToken::String, "\"żółć\"")));
    assert!(line1.contains(&(BloodToken::Number, "42")));
    assert!(line1.contains(&(BloodToken::Comment, "// koniec")));
}

#[test]
fn tracks_nested_block_comments_across_lines() {
    let mut state = BloodState::default();
    let _ = lex_blood_line("/* outer /* inner */ still comment", &mut state);
    assert_eq!(state.kind, BloodStateKind::BlockComment);
    assert_eq!(state.depth, 1);

    let packed = state.pack();
    let mut unpacked = BloodState::unpack(packed);
    assert_eq!(unpacked, state);

    let spans = lex_blood_line("end */ let x = 1", &mut unpacked);
    assert_eq!(unpacked.kind, BloodStateKind::Code);
    assert_eq!(spans[0].kind, BloodToken::Comment);
    assert_eq!(spans[1].kind, BloodToken::Keyword);
}
