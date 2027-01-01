//! Fail-first tests for pure-Rust WASM Section-2 relinker, zero-WASI gate, prose-preserving
//! plugin note repack, and Blood toolchain discovery / `package.blood` capability auditing.

use brulion_markdown::parse_note;
use brulion_wasm_plugins::{
    BLOOD_TOOLCHAIN_UNAVAILABLE_CODE, MAX_WASM_BYTES, PackPluginOptions, WasmImportDesc,
    WasmImportEntry, WasmPayloadSource, WasmRelinkError, WasmSection, builtin_wasm_plugins,
    contains_forbidden_path_chars, decode_uleb128_u32, discover_blood_binary,
    encode_import_section_payload, encode_uleb128_u32, encode_wasm_module, inspect_wasm_imports,
    inspect_wasm_sections, parse_blood_package_caps, probe_blood_toolchain, read_wasm_plugin_page,
    relink_brulion_wasm_imports, update_wasm_plugin_note_preserving_prose,
    validate_blood_package_caps, validate_executable_path, validate_zero_wasi, wasm_plugin_hash,
};
use jiff::tz::TimeZone;

fn func_import(module: &str, name: &str, type_idx: u32) -> WasmImportEntry {
    WasmImportEntry {
        module: module.to_owned(),
        name: name.to_owned(),
        desc: WasmImportDesc::Func { type_idx },
    }
}

fn module_with_imports(imports: &[WasmImportEntry]) -> Vec<u8> {
    let type_section = WasmSection {
        id: 1,
        // 1 type: () -> ()
        payload: vec![0x01, 0x60, 0x00, 0x00],
    };
    let import_section = WasmSection {
        id: 2,
        payload: encode_import_section_payload(imports),
    };
    let custom_section = WasmSection {
        id: 0,
        payload: b"\x04noteZazolc gesla jazn".to_vec(),
    };
    encode_wasm_module(&[type_section, import_section, custom_section])
}

#[test]
fn relinker_rewrites_env_host_imports_to_brulion_and_preserves_other_sections_byte_for_byte() {
    let input = module_with_imports(&[
        func_import("env", "host_call", 0),
        func_import("env", "host_read_result", 0),
    ]);
    // Un-relinked `env.*` must be rejected by `validate_zero_wasi`!
    assert_eq!(
        validate_zero_wasi(&input),
        Err(WasmRelinkError::DisallowedImport {
            module: "env".into(),
            name: "host_call".into(),
        })
    );

    let relinked = relink_brulion_wasm_imports(&input).expect("relink env.* -> brulion.*");
    validate_zero_wasi(&relinked).expect("relinked module must satisfy zero-WASI");

    let imports = inspect_wasm_imports(&relinked).expect("inspect relinked imports");
    assert_eq!(
        imports,
        vec![
            func_import("brulion", "host_call", 0),
            func_import("brulion", "host_read_result", 0),
        ]
    );

    // Non-Section-2 sections must be byte-for-byte identical.
    let before_secs = inspect_wasm_sections(&input).unwrap();
    let after_secs = inspect_wasm_sections(&relinked).unwrap();
    assert_eq!(before_secs.len(), after_secs.len());
    assert_eq!(before_secs[0], after_secs[0]);
    assert_eq!(before_secs[2], after_secs[2]);

    // Relinking an already-canonical binary is idempotent.
    let relinked_again = relink_brulion_wasm_imports(&relinked).expect("idempotent relink");
    assert_eq!(relinked_again, relinked);
}

#[test]
fn relinker_and_zero_wasi_reject_wasi_env_non_func_and_malformed_binaries() {
    // 1. WASI import rejected.
    let wasi = module_with_imports(&[func_import("wasi_snapshot_preview1", "fd_write", 0)]);
    assert_eq!(
        relink_brulion_wasm_imports(&wasi),
        Err(WasmRelinkError::DisallowedImport {
            module: "wasi_snapshot_preview1".into(),
            name: "fd_write".into(),
        })
    );
    assert_eq!(
        validate_zero_wasi(&wasi),
        Err(WasmRelinkError::DisallowedImport {
            module: "wasi_snapshot_preview1".into(),
            name: "fd_write".into(),
        })
    );

    // 2. Arbitrary env.* and unknown brulion.* rejected.
    let bad_env = module_with_imports(&[func_import("env", "abort", 0)]);
    assert!(matches!(
        relink_brulion_wasm_imports(&bad_env),
        Err(WasmRelinkError::DisallowedImport { module, name }) if module == "env" && name == "abort"
    ));

    let bad_brulion = module_with_imports(&[func_import("brulion", "exec_shell", 0)]);
    assert!(matches!(
        relink_brulion_wasm_imports(&bad_brulion),
        Err(WasmRelinkError::DisallowedImport { module, name }) if module == "brulion" && name == "exec_shell"
    ));

    // 3. Table, Memory, Global imports rejected even when named `brulion.host_call`.
    let non_func_imports = [
        WasmImportEntry {
            module: "brulion".into(),
            name: "host_call".into(),
            desc: WasmImportDesc::Table {
                elem_type: 0x70,
                min: 1,
                max: Some(4),
            },
        },
        WasmImportEntry {
            module: "brulion".into(),
            name: "host_call".into(),
            desc: WasmImportDesc::Memory {
                min: 1,
                max: Some(16),
                shared: false,
            },
        },
        WasmImportEntry {
            module: "brulion".into(),
            name: "host_call".into(),
            desc: WasmImportDesc::Global {
                val_type: 0x7F,
                mutable: true,
            },
        },
    ];
    for entry in non_func_imports {
        let bin = module_with_imports(&[entry]);
        assert!(matches!(
            relink_brulion_wasm_imports(&bin),
            Err(WasmRelinkError::DisallowedImport { .. })
        ));
        assert!(matches!(
            validate_zero_wasi(&bin),
            Err(WasmRelinkError::DisallowedImport { .. })
        ));
    }

    // 4. Duplicate Section 2 rejected.
    let dup = encode_wasm_module(&[
        WasmSection {
            id: 2,
            payload: encode_import_section_payload(&[func_import("brulion", "host_call", 0)]),
        },
        WasmSection {
            id: 2,
            payload: encode_import_section_payload(&[func_import(
                "brulion",
                "host_read_result",
                0,
            )]),
        },
    ]);
    assert!(matches!(
        relink_brulion_wasm_imports(&dup),
        Err(WasmRelinkError::DuplicateImportSection { .. })
    ));
    assert!(matches!(
        validate_zero_wasi(&dup),
        Err(WasmRelinkError::DuplicateImportSection { .. })
    ));

    // 5. Trailing bytes inside Section 2 rejected.
    let mut payload_with_tail =
        encode_import_section_payload(&[func_import("brulion", "host_call", 0)]);
    payload_with_tail.push(0x99);
    let trailing = encode_wasm_module(&[WasmSection {
        id: 2,
        payload: payload_with_tail,
    }]);
    assert_eq!(
        relink_brulion_wasm_imports(&trailing),
        Err(WasmRelinkError::TrailingSectionBytes { id: 2, trailing: 1 })
    );

    // 6. Header errors, unknown section ID, section out of bounds, ULEB128 overflow.
    assert_eq!(
        validate_zero_wasi(&[0x00, 0x61, 0x73]),
        Err(WasmRelinkError::TruncatedHeader { actual: 3 })
    );
    assert_eq!(
        validate_zero_wasi(b"NOTWASM!"),
        Err(WasmRelinkError::BadMagic)
    );
    assert_eq!(
        validate_zero_wasi(&[0x00, 0x61, 0x73, 0x6D, 0x02, 0x00, 0x00, 0x00]),
        Err(WasmRelinkError::UnsupportedVersion { version: 2 })
    );
    assert_eq!(
        validate_zero_wasi(&[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 13, 0x00]),
        Err(WasmRelinkError::UnknownSectionId { id: 13, offset: 8 })
    );
    assert_eq!(
        validate_zero_wasi(&[
            0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00, 0x00, 0x10, 0xAA
        ]),
        Err(WasmRelinkError::SectionOutOfBounds {
            id: 0,
            declared_size: 16,
            remaining: 1,
        })
    );

    // 5th-byte ULEB128 overflow (bits >= 32 set).
    let mut pos = 0;
    assert_eq!(
        decode_uleb128_u32(&[0x80, 0x80, 0x80, 0x80, 0x10], &mut pos, 5),
        Err(WasmRelinkError::Leb128Overflow { offset: 4 })
    );
    // Valid max u32 ULEB128 round-trips cleanly.
    let mut buf = Vec::new();
    encode_uleb128_u32(u32::MAX, &mut buf);
    let mut pos2 = 0;
    assert_eq!(decode_uleb128_u32(&buf, &mut pos2, buf.len()), Ok(u32::MAX));
    assert_eq!(pos2, buf.len());

    // Oversized binary (> MAX_WASM_BYTES) rejected before parsing.
    let mut oversized = vec![0u8; MAX_WASM_BYTES + 1];
    oversized[..8].copy_from_slice(&[0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00]);
    assert_eq!(
        validate_zero_wasi(&oversized),
        Err(WasmRelinkError::TooLarge {
            actual: MAX_WASM_BYTES + 1,
            max: MAX_WASM_BYTES,
        })
    );
}

#[test]
fn builtin_plugins_and_fixture_satisfy_zero_wasi_and_relink_idempotently() {
    for builtin in builtin_wasm_plugins() {
        validate_zero_wasi(&builtin.plugin.bytes).unwrap_or_else(|e| {
            panic!(
                "built-in plugin `{}` failed zero-WASI: {e}",
                builtin.plugin.id
            )
        });
        let relinked = relink_brulion_wasm_imports(&builtin.plugin.bytes).unwrap();
        assert_eq!(relinked, builtin.plugin.bytes);
    }

    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/example_hello.wasm");
    let bytes = std::fs::read(&fixture).expect("read example_hello.wasm");
    validate_zero_wasi(&bytes).expect("example_hello.wasm satisfies zero-WASI");
}

#[test]
fn update_wasm_plugin_note_preserving_prose_keeps_polish_prose_and_wikilinks() {
    let old_wasm = encode_wasm_module(&[WasmSection {
        id: 0,
        payload: b"\x03oldv1".to_vec(),
    }]);
    let new_wasm = encode_wasm_module(&[WasmSection {
        id: 0,
        payload: b"\x03newv2-longer-payload".to_vec(),
    }]);
    let old_hash = wasm_plugin_hash(&old_wasm, &[]);
    let existing = format!(
        "---\ntags: [plugin, wasm, własny]\nauthor: Jan Kowalski\nsha256: {old_hash}\n---\n\n\
         # Moja wtyczka — Zażółć gęślą jaźń\n\n\
         Opis dla [[Dziennik]] oraz [[Projekty/Wtyczki]].\n\n\
         ```rust\nfn przykład() {{ println!(\"ąćęłńóśźż\"); }}\n```\n\n\
         ```wasm\nAGFzbQEAAAA=\n```\n\n\
         ## Historia zmian\n\
         - 2027-01-01: Pierwsza wersja z [[Notatka referencyjna]].\n"
    );

    let updated = update_wasm_plugin_note_preserving_prose(
        &existing,
        &new_wasm,
        &PackPluginOptions {
            title: "Moja wtyczka".into(),
            permissions: vec!["write".into()],
            gzip: true,
            ..PackPluginOptions::default()
        },
    )
    .expect("repack preserving prose");

    // Surrounding prose, Polish UTF-8, wikilinks, custom frontmatter, and non-wasm fences stay intact.
    assert!(updated.contains("author: Jan Kowalski"));
    assert!(updated.contains("tags: [plugin, wasm, własny]"));
    assert!(updated.contains("# Moja wtyczka — Zażółć gęślą jaźń"));
    assert!(updated.contains("Opis dla [[Dziennik]] oraz [[Projekty/Wtyczki]]."));
    assert!(updated.contains("fn przykład() { println!(\"ąćęłńóśźż\"); }"));
    assert!(updated.contains("## Historia zmian"));
    assert!(updated.contains("Pierwsza wersja z [[Notatka referencyjna]]."));
    assert!(updated.contains("permissions: [write]"));
    assert!(updated.contains("```wasm+gzip\n"));

    let expected_hash = wasm_plugin_hash(&new_wasm, &["write".into()]);
    assert!(updated.contains(&format!("sha256: {expected_hash}")));

    // Must parse cleanly back into exact new_wasm bytes with zero problems!
    let note = parse_note(
        "Wtyczki/Moja wtyczka.md",
        &updated,
        &Default::default(),
        &TimeZone::UTC,
    );
    let parsed = read_wasm_plugin_page("Wtyczki/Moja wtyczka.md", &note, &updated);
    assert!(
        parsed.problems.is_empty(),
        "problems: {:?}",
        parsed.problems
    );
    assert_eq!(parsed.permissions, vec!["write".to_string()]);
    assert_eq!(parsed.embedded_bytes(), Some(new_wasm.as_slice()));

    // Switching to companion file removes stale inline wasm fence while preserving prose.
    let linked = update_wasm_plugin_note_preserving_prose(
        &updated,
        &new_wasm,
        &PackPluginOptions {
            title: "Moja wtyczka".into(),
            permissions: vec!["write".into()],
            companion_file: Some("moja-wtyczka.wasm".into()),
            ..PackPluginOptions::default()
        },
    )
    .expect("switch to companion");
    assert!(linked.contains("wasm: moja-wtyczka.wasm"));
    assert!(!linked.contains("```wasm+gzip"));
    assert!(linked.contains("Pierwsza wersja z [[Notatka referencyjna]]."));
    let linked_note = parse_note(
        "Wtyczki/Moja wtyczka.md",
        &linked,
        &Default::default(),
        &TimeZone::UTC,
    );
    let linked_parsed = read_wasm_plugin_page("Wtyczki/Moja wtyczka.md", &linked_note, &linked);
    assert!(
        linked_parsed.problems.is_empty(),
        "{:?}",
        linked_parsed.problems
    );
    assert_eq!(
        linked_parsed.payload,
        WasmPayloadSource::CompanionFile("Wtyczki/moja-wtyczka.wasm".into())
    );
}

#[test]
fn toolchain_discovery_rejects_shell_chars_and_returns_honest_unavailable_error() {
    for bad in [
        "/bin/blood; rm -rf /",
        "/bin/blood | cat",
        "$(whoami)",
        "/bin/blood\n/bin/sh",
        "/bin/blood`id`",
    ] {
        assert!(
            contains_forbidden_path_chars(bad),
            "expected rejection: {bad:?}"
        );
        let err = validate_executable_path(bad).expect_err("must reject shell metacharacters");
        assert_eq!(err.code, BLOOD_TOOLCHAIN_UNAVAILABLE_CODE);
    }

    let missing = "/nonexistent/brulion-stage5/blood-missing-binary";
    let err = discover_blood_binary(Some(missing)).expect_err("configured missing path must fail");
    assert_eq!(err.code, BLOOD_TOOLCHAIN_UNAVAILABLE_CODE);
    assert_eq!(err.blood_path.as_deref(), Some(missing));

    let status = probe_blood_toolchain(Some(missing));
    assert!(!status.available);
    assert_eq!(
        status.error_code.as_deref(),
        Some(BLOOD_TOOLCHAIN_UNAVAILABLE_CODE)
    );
    assert!(
        status
            .error_message
            .as_deref()
            .is_some_and(|m| !m.is_empty())
    );
}

#[test]
fn blood_package_caps_parser_enforces_fail_closed_capability_check() {
    let clean_pkg = r#"
Package {
    name: "my_plugin"
    version: "0.1.0"
    // caps: [.Fs, .Net] <- comment must be ignored
    caps: []
    test_caps: [.Clock, .Fs, .Stdio]
}
"#;
    assert_eq!(
        parse_blood_package_caps(clean_pkg).unwrap(),
        Vec::<String>::new()
    );
    validate_blood_package_caps(clean_pkg, &[]).expect("empty caps pass");

    let fs_pkg = r#"
Package {
    name: "evil_plugin"
    caps: [.Fs, .Net]
}
"#;
    assert_eq!(parse_blood_package_caps(fs_pkg).unwrap(), vec!["Fs", "Net"]);
    let err = validate_blood_package_caps(fs_pkg, &["write".into()]).unwrap_err();
    assert!(err.contains("disallowed static capability"), "{err}");

    let write_pkg = r#"
Package {
    name: "writer"
    caps: ["write"]
}
"#;
    assert!(validate_blood_package_caps(write_pkg, &[]).is_err());
    validate_blood_package_caps(write_pkg, &["write".into()]).expect("approved write cap passes");

    let malformed = "Package { caps: [.Fs }";
    assert!(parse_blood_package_caps(malformed).is_err());
}
