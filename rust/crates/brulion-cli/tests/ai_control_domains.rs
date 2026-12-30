//! End-to-end integration tests for expanded AI-agent controllability across `brulion-cli`
//! and the MCP server:
//! - `page read --rich-blocks` (X post embeds, calc blocks, inline calcs, formula tables,
//!   transclusions, footnotes)
//! - `search --semantic` (real `brulion-semantic` `VectorIndex` + `hybrid_search`)
//! - `comment resolve` & `comment delete`
//! - `trash list`, `trash restore`, `trash empty`
//! - `conflict list`, `conflict resolve --choice local|remote|both|merged`
//! - `template list`, `template apply`
//! - `config get`, `config set`
//! - `extension toggle`, `wasm toggle`
//! - MCP `tools/list`, `tools/call`, `--read-only`, `--allow-destructive`, `--dry-run`, and
//!   Polish diacritics (`ąćęłńóśźż`).

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_cli::context::NoSettings;
use brulion_cli::mcp::{McpDispatcher, McpPolicy, handle_line};
use brulion_cli::{Context, Streams, run};
use brulion_qtjson::{JsonFormat, Object, Value, parse, to_json};

static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

struct Sandbox {
    dir: PathBuf,
    vault: PathBuf,
    state: PathBuf,
}

impl Sandbox {
    fn new(name: &str) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "brulion-cli-ai-control-{name}-{}-{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        let state = dir.join("state");
        fs::create_dir_all(&vault).expect("create vault dir");
        fs::create_dir_all(&state).expect("create state dir");
        Self { dir, vault, state }
    }

    fn write(&self, rel: &str, content: &str) {
        let abs = self.vault.join(rel);
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&abs, content).expect("write file");
    }

    fn write_bytes(&self, rel: &str, content: &[u8]) {
        let abs = self.vault.join(rel);
        if let Some(parent) = abs.parent() {
            fs::create_dir_all(parent).expect("create parent");
        }
        fs::write(&abs, content).expect("write bytes");
    }

    fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.vault.join(rel)).expect("read file")
    }

    fn exists(&self, rel: &str) -> bool {
        self.vault.join(rel).exists()
    }

    fn run_with(&self, args: &[&str], stdin_bytes: &[u8]) -> (i32, Object) {
        let mut argv = vec![
            "brulion-cli".to_owned(),
            "--vault".to_owned(),
            self.vault.to_string_lossy().into_owned(),
            "--state-dir".to_owned(),
            self.state.to_string_lossy().into_owned(),
            "--now".to_owned(),
            "2026-10-14 10:30".to_owned(),
        ];
        argv.extend(args.iter().map(|s| (*s).to_owned()));

        let stdin_owned = stdin_bytes.to_vec();
        let ctx = Context::new()
            .with_settings(Box::new(NoSettings))
            .with_environment(Box::new(|_| None))
            .with_stdin_source(Box::new(move || stdin_owned.clone()));
        let mut stdin = Cursor::new(stdin_bytes);
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut streams = Streams {
            stdin: &mut stdin,
            stdout: &mut stdout,
            stderr: &mut stderr,
            stdout_is_terminal: false,
            stderr_is_terminal: false,
        };
        let code = run(&argv, ctx, &mut streams);
        let raw = String::from_utf8_lossy(&stdout).into_owned();
        let doc = parse(raw.as_bytes())
            .unwrap_or_else(|e| panic!("invalid JSON output ({e:?}) for {args:?}: {raw}"))
            .to_object();
        (code, doc)
    }

    fn run(&self, args: &[&str]) -> (i32, Object) {
        self.run_with(args, b"")
    }

    fn mcp_ctx(&self) -> Context {
        let mut ctx = Context::new()
            .with_settings(Box::new(NoSettings))
            .with_environment(Box::new(|_| None));
        ctx.globals.vault = self.vault.to_string_lossy().into_owned();
        ctx.globals.state_dir = self.state.to_string_lossy().into_owned();
        ctx.globals.now = "2026-10-14 10:30".to_owned();
        ctx
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn mcp_call(
    dispatcher: &mut McpDispatcher<'_>,
    policy: &McpPolicy,
    tool: &str,
    arguments: Object,
) -> (bool, Object) {
    let mut params = Object::new();
    params.insert("name", tool);
    params.insert("arguments", arguments);
    let mut req = Object::new();
    req.insert("jsonrpc", "2.0");
    req.insert("id", 1);
    req.insert("method", "tools/call");
    req.insert("params", params);
    let line = to_json(&Value::Object(req), JsonFormat::Compact);
    let resp = handle_line(dispatcher, policy, line.as_bytes()).expect("MCP response");
    assert!(
        !resp.contains_key("error"),
        "unexpected JSON-RPC error for {tool}: {resp:?}"
    );
    let result = resp.value("result").to_object();
    let is_error = result.value("isError").to_bool();
    let envelope = result.value("structuredContent").to_object();
    (is_error, envelope)
}

fn mcp_tools(dispatcher: &mut McpDispatcher<'_>, policy: &McpPolicy) -> Vec<Object> {
    let line = r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#;
    let resp = handle_line(dispatcher, policy, line.as_bytes()).expect("tools/list response");
    resp.value("result")
        .get("tools")
        .to_array()
        .into_iter()
        .map(|v| v.to_object())
        .collect()
}

fn fixture_wasm_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../brulion-wasm-plugins/tests/fixtures/example_hello.wasm")
}

// ---- 1. page read --rich-blocks & X embeds ------------------------------------------------------

#[test]
fn page_read_rich_blocks_extracts_x_embeds_and_stays_backward_compatible() {
    let sb = Sandbox::new("rich-blocks");
    sb.write("Zrodlo.md", "Treść źródłowa żółwia ^b12345\n");
    sb.write(
        "Wpisy.md",
        concat!(
            "# Przegląd wpisów z X\n\n",
            "![Wpis o Brulionie](https://x.com/januszbit/status/1899999999999999999)\n\n",
            "<blockquote class=\"twitter-tweet\" data-lang=\"pl\" data-theme=\"dark\">\n",
            "<p lang=\"pl\" dir=\"ltr\">Zażółć gęślą jaźń — nowy <a href=\"https://x.com/brulion\">@brulion</a>!</p>&mdash; Janusz (@januszbit) ",
            "<a href=\"https://twitter.com/januszbit/status/1900000000000000001\">14 października 2026</a></blockquote>\n\n",
            "Suma: {= 20 + 22}\n\n",
            "```calc\n",
            "cena = 100\n",
            "cena * 1.23\n",
            "```\n\n",
            "| Pozycja | Kwota |\n",
            "| --- | ---: |\n",
            "| Jabłka | 10 |\n",
            "| Suma | =SUM(B1:B1) |\n\n",
            "Cytat: ((b12345)) oraz przypis[^1].\n\n",
            "[^1]: Zażółć przypis dolny.\n",
        ),
    );

    // Without --rich-blocks: 100% backward compatible (no richBlocks key).
    let (code, plain) = sb.run(&["page", "read", "Wpisy"]);
    assert_eq!(code, 0, "{plain:?}");
    let plain_res = plain.value("result").to_object();
    assert!(
        !plain_res.contains_key("richBlocks"),
        "richBlocks must be omitted without --rich-blocks"
    );

    // With --rich-blocks: X embeds + calc + inlineCalc + table + transclusion + footnote.
    let (code, rich) = sb.run(&["page", "read", "Wpisy", "--rich-blocks"]);
    assert_eq!(code, 0, "{rich:?}");
    let res = rich.value("result").to_object();
    let rb = res.value("richBlocks").to_object();

    let x_embeds = rb.value("xEmbeds").to_array();
    assert_eq!(x_embeds.len(), 2, "expected 2 X embeds: {x_embeds:?}");
    assert_eq!(x_embeds[0].get("sourceKind").to_qstring(), "markdownImage");
    assert_eq!(
        x_embeds[0].get("statusId").to_qstring(),
        "1899999999999999999"
    );
    assert_eq!(x_embeds[0].get("authorHandle").to_qstring(), "januszbit");
    assert_eq!(x_embeds[0].get("caption").to_qstring(), "Wpis o Brulionie");

    assert_eq!(x_embeds[1].get("sourceKind").to_qstring(), "html");
    assert_eq!(
        x_embeds[1].get("statusId").to_qstring(),
        "1900000000000000001"
    );
    assert_eq!(x_embeds[1].get("authorName").to_qstring(), "Janusz");
    assert_eq!(x_embeds[1].get("lang").to_qstring(), "pl");
    assert_eq!(x_embeds[1].get("themeHint").to_qstring(), "dark");
    assert!(!x_embeds[1].get("paragraphs").to_array().is_empty());

    let calc_blocks = rb.value("calcBlocks").to_array();
    assert_eq!(calc_blocks.len(), 1);
    let inline_calcs = rb.value("inlineCalcs").to_array();
    assert_eq!(inline_calcs.len(), 1);
    assert_eq!(inline_calcs[0].get("result").to_qstring(), "42");

    let tables = rb.value("tables").to_array();
    assert_eq!(tables.len(), 1);
    assert!(tables[0].get("hasFormulas").to_bool());

    let transclusions = rb.value("transclusions").to_array();
    assert_eq!(transclusions.len(), 1);
    assert!(transclusions[0].get("found").to_bool());
    assert!(
        transclusions[0]
            .get("snippet")
            .to_qstring()
            .contains("żółwia")
    );

    let footnotes = rb.value("footnotes").to_array();
    assert_eq!(footnotes.len(), 1);
    assert_eq!(
        footnotes[0].get("text").to_qstring(),
        "Zażółć przypis dolny."
    );

    // MCP brulion_page_read with richBlocks: true
    let mut ctx = sb.mcp_ctx();
    let mut disp = McpDispatcher::new(&mut ctx);
    let policy = McpPolicy::default();
    let mut args = Object::new();
    args.insert("ref", "Wpisy");
    args.insert("richBlocks", true);
    let (is_err, env) = mcp_call(&mut disp, &policy, "brulion_page_read", args);
    assert!(!is_err, "{env:?}");
    let mcp_x = env
        .value("result")
        .get("richBlocks")
        .get("xEmbeds")
        .to_array();
    assert_eq!(mcp_x.len(), 2);
}

#[test]
fn page_read_rich_blocks_extracts_youtube_embeds_via_cli_and_mcp() {
    let sb = Sandbox::new("rich-blocks-youtube");
    sb.write(
        "Filmy.md",
        concat!(
            "# Filmy do obejrzenia\n\n",
            "![Wykład o Rust](https://youtu.be/dQw4w9WgXcQ?t=1m23s)\n\n",
            "- ![[https://www.youtube.com/shorts/9bZkp7q19f0|Krótki pokaz żółwia]]\n\n",
            "{{video https://www.youtube.com/watch?v=AbCdEf_12-9&list=PL12345}}\n\n",
            "<iframe width=\"560\" height=\"315\" src=\"https://www.youtube-nocookie.com/embed/ZyXwVu_98-1?start=30\" title=\"Prezentacja\"></iframe>\n",
        ),
    );

    let (code, rich) = sb.run(&["page", "read", "Filmy", "--rich-blocks"]);
    assert_eq!(code, 0, "{rich:?}");
    let rb = rich
        .value("result")
        .to_object()
        .value("richBlocks")
        .to_object();

    // YouTube wiki embeds must NOT produce broken page transclusions.
    assert!(rb.value("transclusions").to_array().is_empty());

    let yt = rb.value("youtubeEmbeds").to_array();
    assert_eq!(yt.len(), 4, "expected 4 YouTube embeds: {yt:?}");
    assert_eq!(yt[0].get("sourceKind").to_qstring(), "markdownImage");
    assert_eq!(yt[0].get("videoId").to_qstring(), "dQw4w9WgXcQ");
    assert_eq!(yt[0].get("startSeconds").to_int(), 83);
    assert_eq!(yt[0].get("caption").to_qstring(), "Wykład o Rust");
    assert_eq!(
        yt[0].get("embedUrl").to_qstring(),
        "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?rel=0&start=83"
    );

    assert_eq!(yt[1].get("sourceKind").to_qstring(), "markdownImage");
    assert_eq!(yt[1].get("videoId").to_qstring(), "9bZkp7q19f0");
    assert!(yt[1].get("isShorts").to_bool());
    assert_eq!(yt[1].get("caption").to_qstring(), "Krótki pokaz żółwia");

    assert_eq!(yt[2].get("sourceKind").to_qstring(), "macro");
    assert_eq!(yt[2].get("videoId").to_qstring(), "AbCdEf_12-9");
    assert_eq!(yt[2].get("playlistId").to_qstring(), "PL12345");

    assert_eq!(yt[3].get("sourceKind").to_qstring(), "html");
    assert_eq!(yt[3].get("videoId").to_qstring(), "ZyXwVu_98-1");
    assert_eq!(yt[3].get("startSeconds").to_int(), 30);
    assert_eq!(yt[3].get("caption").to_qstring(), "Prezentacja");

    // MCP brulion_page_read with richBlocks: true
    let mut ctx = sb.mcp_ctx();
    let mut disp = McpDispatcher::new(&mut ctx);
    let policy = McpPolicy::default();
    let mut args = Object::new();
    args.insert("ref", "Filmy");
    args.insert("richBlocks", true);
    let (is_err, env) = mcp_call(&mut disp, &policy, "brulion_page_read", args);
    assert!(!is_err, "{env:?}");
    let mcp_yt = env
        .value("result")
        .get("richBlocks")
        .get("youtubeEmbeds")
        .to_array();
    assert_eq!(mcp_yt.len(), 4);
}

#[test]
fn page_read_rich_blocks_extracts_media_embeds_via_cli_and_mcp() {
    let sb = Sandbox::new("rich-blocks-media");
    sb.write(
        "Media.md",
        concat!(
            "# Media do sprawdzenia\n\n",
            "![Wykład z Vimeo](https://vimeo.com/76979871#t=1m30s)\n\n",
            "![[https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC|Ulubiony utwór — ąćęłńóśźż]]\n\n",
            "{{video https://www.loom.com/share/0123456789abcdef0123456789abcdef?t=45}}\n\n",
            "<iframe src=\"https://w.soundcloud.com/player/?url=https%3A%2F%2Fsoundcloud.com%2Fjanusz-bit%2Fodcinek-1\" title=\"Podcast Brulion\"></iframe>\n",
        ),
    );

    let (code, out) = sb.run(&["page", "read", "Media", "--rich-blocks"]);
    assert_eq!(code, 0, "{out:?}");
    let rb = out
        .value("result")
        .to_object()
        .value("richBlocks")
        .to_object();

    // Media wiki embeds must NOT produce broken page transclusions.
    assert!(rb.value("transclusions").to_array().is_empty());

    let media = rb.value("mediaEmbeds").to_array();
    assert_eq!(media.len(), 4, "expected 4 media embeds: {media:?}");

    assert_eq!(media[0].get("provider").to_qstring(), "vimeo");
    assert_eq!(media[0].get("sourceKind").to_qstring(), "markdownImage");
    assert_eq!(media[0].get("itemId").to_qstring(), "76979871");
    assert_eq!(media[0].get("startSeconds").to_int(), 90);
    assert_eq!(media[0].get("caption").to_qstring(), "Wykład z Vimeo");
    assert!(media[0].get("embedUrl").to_qstring().contains("dnt=1"));
    assert!(!media[0].get("embedUrl").to_qstring().contains("autoplay=1"));

    assert_eq!(media[1].get("provider").to_qstring(), "spotify");
    assert_eq!(media[1].get("sourceKind").to_qstring(), "markdownImage");
    assert_eq!(media[1].get("resourceKind").to_qstring(), "track");
    assert_eq!(
        media[1].get("caption").to_qstring(),
        "Ulubiony utwór — ąćęłńóśźż"
    );

    assert_eq!(media[2].get("provider").to_qstring(), "loom");
    assert_eq!(media[2].get("sourceKind").to_qstring(), "macro");
    assert_eq!(media[2].get("startSeconds").to_int(), 45);

    assert_eq!(media[3].get("provider").to_qstring(), "soundcloud");
    assert_eq!(media[3].get("sourceKind").to_qstring(), "html");
    assert_eq!(media[3].get("itemId").to_qstring(), "janusz-bit/odcinek-1");
    assert_eq!(media[3].get("caption").to_qstring(), "Podcast Brulion");
    assert!(
        media[3]
            .get("embedUrl")
            .to_qstring()
            .contains("auto_play=false")
    );

    // MCP `brulion_page_read` with `richBlocks: true` matches CLI JSON.
    let mut ctx = sb.mcp_ctx();
    let mut disp = McpDispatcher::new(&mut ctx);
    let policy = McpPolicy::default();
    let mut args = Object::new();
    args.insert("ref", "Media");
    args.insert("richBlocks", true);
    let (is_err, env) = mcp_call(&mut disp, &policy, "brulion_page_read", args);
    assert!(!is_err, "{env:?}");
    let mcp_media = env
        .value("result")
        .get("richBlocks")
        .get("mediaEmbeds")
        .to_array();
    assert_eq!(mcp_media.len(), 4);
}

#[test]
fn page_read_rich_blocks_extracts_social_embeds_via_cli_and_mcp() {
    let sb = Sandbox::new("rich-blocks-social");
    sb.write(
        "Social.md",
        concat!(
            "# Społeczności i narzędzia — ąćęłńóśźż\n\n",
            "<blockquote class=\"bluesky-embed\" data-bluesky-uri=\"at://did:plc:z72i7hdynmk6r22z27h6tvur/app.bsky.feed.post/3l6oveex3ii2l\"><p lang=\"pl\">Cześć z Bluesky — ąćęłńóśźż</p>&mdash; Bluesky (@bsky.app) <a href=\"https://bsky.app/profile/did:plc:z72i7hdynmk6r22z27h6tvur/post/3l6oveex3ii2l\">October 17, 2024</a></blockquote>\n",
            "<script async src=\"https://embed.bsky.app/static/embed.js\"></script>\n\n",
            "![[https://www.reddit.com/r/rust/comments/1abc2de/rust_2024_edition/|Dyskusja Rust 2024]]\n\n",
            "![Demo CSS](https://codepen.io/janusz/pen/AbCdEf12)\n\n",
            "<iframe src=\"https://www.figma.com/embed?embed_host=share&url=https%3A%2F%2Fwww.figma.com%2Fdesign%2FLKQ4FJ4bTnCSjedbRpk931%2FBrulion%3Fnode-id%3D1-2\" title=\"Makieta UI\"></iframe>\n",
        ),
    );

    let (code, out) = sb.run(&["page", "read", "Social", "--rich-blocks"]);
    assert_eq!(code, 0, "{out:?}");
    let rb = out
        .value("result")
        .to_object()
        .value("richBlocks")
        .to_object();

    // Social wiki embeds must NOT produce broken page transclusions.
    assert!(rb.value("transclusions").to_array().is_empty());

    let social = rb.value("socialEmbeds").to_array();
    assert_eq!(social.len(), 4, "expected 4 social embeds: {social:?}");

    assert_eq!(social[0].get("provider").to_qstring(), "bluesky");
    assert_eq!(social[0].get("sourceKind").to_qstring(), "html");
    assert_eq!(social[0].get("authorName").to_qstring(), "Bluesky");
    assert!(!social[0].get("paragraphs").to_array().is_empty());

    assert_eq!(social[1].get("provider").to_qstring(), "reddit");
    assert_eq!(social[1].get("sourceKind").to_qstring(), "markdownImage");
    assert_eq!(social[1].get("community").to_qstring(), "r/rust");
    assert_eq!(social[1].get("caption").to_qstring(), "Dyskusja Rust 2024");

    assert_eq!(social[2].get("provider").to_qstring(), "codepen");
    assert_eq!(social[2].get("sourceKind").to_qstring(), "markdownImage");
    assert_eq!(social[2].get("caption").to_qstring(), "Demo CSS");

    assert_eq!(social[3].get("provider").to_qstring(), "figma");
    assert_eq!(social[3].get("sourceKind").to_qstring(), "html");
    assert_eq!(social[3].get("resourceKind").to_qstring(), "design");
    assert_eq!(social[3].get("caption").to_qstring(), "Makieta UI");
    assert_eq!(
        social[3].get("embedUrl").to_qstring(),
        "https://embed.figma.com/design/LKQ4FJ4bTnCSjedbRpk931?embed-host=share&node-id=1-2"
    );

    // MCP `brulion_page_read` with `richBlocks: true` matches CLI JSON.
    let mut ctx = sb.mcp_ctx();
    let mut disp = McpDispatcher::new(&mut ctx);
    let policy = McpPolicy::default();
    let mut args = Object::new();
    args.insert("ref", "Social");
    args.insert("richBlocks", true);
    let (is_err, env) = mcp_call(&mut disp, &policy, "brulion_page_read", args);
    assert!(!is_err, "{env:?}");
    let mcp_social = env
        .value("result")
        .get("richBlocks")
        .get("socialEmbeds")
        .to_array();
    assert_eq!(mcp_social.len(), 4);
}

// ---- 2. search --semantic (real brulion-semantic hybrid search) ---------------------------------

#[test]
fn search_semantic_runs_real_hybrid_vector_search_and_persists_index() {
    let sb = Sandbox::new("search-semantic-real");
    sb.write(
        "Architektura.md",
        "# Architektura systemu\n\nProgramowanie asynchroniczne w Rust i projektowanie indeksów wektorowych dla wyszukiwania semantycznego.\n",
    );
    sb.write(
        "Przepisy.md",
        "# Szarlotka babci\n\nJabłka szara reneta, cynamon i kruche ciasto z masłem.\n",
    );
    sb.write(
        "Tajne.md",
        "# Tajemnica\n\n🔐 brulion-enc Sekretne hasło kryptograficzne żółw 🔐\n",
    );
    sb.write(
        "CalyTajny.mdenc",
        "Sekretne hasło kryptograficzne w zaszyfrowanym pliku\n",
    );
    sb.write(
        "journals/2026-10-14.md",
        "- Dzisiaj spotkanie o programowaniu aplikacji mobilnej.\n",
    );

    // Read-only mode must still execute real semantic search in-memory without writing .brulion/state.
    let (code, ro) = sb.run(&["--read-only", "search", "--semantic", "programowaniu"]);
    assert_eq!(code, 0, "{ro:?}");
    let ro_sem = ro.value("result").get("semantic").to_object();
    assert!(ro_sem.value("used").to_bool(), "expected used=true: {ro:?}");
    assert!(
        ro.value("warnings").to_array().is_empty(),
        "no semantic_unavailable warning expected: {ro:?}"
    );
    assert!(
        !sb.exists(".brulion/state/semantic-index.bin"),
        "--read-only must not write semantic-index.bin"
    );

    // Normal mode builds and persists .brulion/state/semantic-index.bin + semantic-meta.json.
    let (code, first) = sb.run(&["search", "--semantic", "programowaniu"]);
    assert_eq!(code, 0, "{first:?}");
    let sem1 = first.value("result").get("semantic").to_object();
    assert!(sem1.value("used").to_bool());
    assert_eq!(sem1.value("engine").to_qstring(), "local-ngram-tfidf-v1");
    assert!(sem1.value("indexedNotes").to_integer() >= 3);
    assert!(sem1.value("indexedChunks").to_integer() >= 3);
    assert!(sem1.value("builtOnDemand").to_bool());
    assert!(sb.exists(".brulion/state/semantic-index.bin"));
    assert!(sb.exists(".brulion/state/semantic-meta.json"));

    // Inflected query "programowaniu" fuses lexical and semantic scores for Architektura.md.
    let hits = first.value("result").get("hits").to_array();
    let paths: Vec<String> = hits.iter().map(|h| h.get("path").to_qstring()).collect();
    assert!(
        paths.iter().any(|p| p == "Architektura.md"),
        "expected semantic+lexical match for 'programowaniu' -> Architektura.md, got: {paths:?}"
    );
    let arch_hit = hits
        .iter()
        .find(|h| h.get("path").to_qstring() == "Architektura.md")
        .expect("Architektura.md hit");
    assert!(arch_hit.get("semanticScore").to_double() > 0.0);
    assert!(arch_hit.get("score").to_double() > 0.0);

    // Pure meaning-only query (words inflected so exact lexical AND search finds nothing):
    // local n-gram + stem vectors still surface Architektura.md with byMeaning=true.
    let (code, meaning_only) = sb.run(&["search", "--semantic", "wektorowego semantycznie"]);
    assert_eq!(code, 0, "{meaning_only:?}");
    let meaning_hits = meaning_only.value("result").get("hits").to_array();
    let arch_meaning = meaning_hits
        .iter()
        .find(|h| h.get("path").to_qstring() == "Architektura.md")
        .unwrap_or_else(|| {
            panic!(
                "expected Architektura.md by meaning for 'wektorowego semantycznie', got: {meaning_hits:?}"
            )
        });
    assert!(
        arch_meaning.get("byMeaning").to_bool(),
        "expected byMeaning=true for non-lexical semantic match: {arch_meaning:?}"
    );
    assert!(arch_meaning.get("semanticScore").to_double() > 0.0);

    // Second search reuses the persisted disk index (builtOnDemand == false).
    let (code, second) = sb.run(&["search", "--semantic", "in:pages", "programowaniu"]);
    assert_eq!(code, 0, "{second:?}");
    let sem2 = second.value("result").get("semantic").to_object();
    assert!(sem2.value("used").to_bool());
    assert!(
        !sem2.value("builtOnDemand").to_bool(),
        "second search should reuse persisted semantic-index.bin"
    );
    let page_paths: Vec<String> = second
        .value("result")
        .get("hits")
        .to_array()
        .iter()
        .map(|h| h.get("path").to_qstring())
        .collect();
    assert!(
        !page_paths.iter().any(|p| p.starts_with("journals/")),
        "in:pages must exclude journals: {page_paths:?}"
    );

    // Encrypted file (.mdenc) and Meld encrypted fragment must never leak into semantic hits or excerpts.
    let (code, enc) = sb.run(&["search", "--semantic", "kryptograficzne"]);
    assert_eq!(code, 0, "{enc:?}");
    let enc_hits = enc.value("result").get("hits").to_array();
    for hit in &enc_hits {
        let p = hit.get("path").to_qstring();
        assert_ne!(
            p, "CalyTajny.mdenc",
            "encrypted .mdenc file leaked: {hit:?}"
        );
        let excerpt = hit.get("excerpt").to_qstring().to_lowercase();
        assert!(
            !excerpt.contains("kryptograficzne") && !excerpt.contains("sekretne"),
            "encrypted fragment text leaked into excerpt: {hit:?}"
        );
    }
    assert!(
        !enc_hits
            .iter()
            .any(|h| h.get("path").to_qstring() == "Tajne.md" && !h.get("byMeaning").to_bool()),
        "encrypted fragment should not match lexically: {enc_hits:?}"
    );
}

// ---- 3. Comments: resolve, reopen, delete -------------------------------------------------------

#[test]
fn comment_resolve_reopen_and_delete_round_trip() {
    let sb = Sandbox::new("comments-crud");
    sb.write("Projekty/Żółw.md", "- Zaplanować remont ^blk1\n");

    let (code, added) = sb.run(&[
        "comment",
        "add",
        "Projekty/Żółw.md",
        "Czy ściana zostaje żółta?",
        "--author",
        "Ania Żółwińska",
        "--block",
        "blk1",
    ]);
    assert_eq!(code, 0, "{added:?}");
    let id = added.value("result").get("comment").get("id").to_qstring();
    assert!(!id.is_empty());

    // Dry-run resolve does not persist.
    let (code, dry) = sb.run(&["--dry-run", "comment", "resolve", &id]);
    assert_eq!(code, 0, "{dry:?}");
    assert!(dry.value("result").get("dryRun").to_bool());
    assert!(dry.value("result").get("comment").get("resolved").to_bool());
    assert!(!dry.value("result").get("diff").to_qstring().is_empty());

    // Read-only refused.
    let (code, ro) = sb.run(&["--read-only", "comment", "resolve", &id]);
    assert_eq!(code, 7, "{ro:?}");

    // Real resolve.
    let (code, res) = sb.run(&["comment", "resolve", &id]);
    assert_eq!(code, 0, "{res:?}");
    assert!(res.value("result").get("comment").get("resolved").to_bool());
    assert!(res.value("result").get("changed").to_bool());

    // Verify persisted via comment list.
    let (code, list) = sb.run(&["comment", "list", "Projekty/Żółw.md"]);
    assert_eq!(code, 0, "{list:?}");
    assert!(
        list.value("result").get("threads").to_array()[0]
            .get("resolved")
            .to_bool()
    );

    // Reopen.
    let (code, reopened) = sb.run(&["comment", "resolve", &id, "--reopen"]);
    assert_eq!(code, 0, "{reopened:?}");
    assert!(
        !reopened
            .value("result")
            .get("comment")
            .get("resolved")
            .to_bool()
    );

    // Traversal id refused.
    let (code, bad) = sb.run(&["comment", "resolve", "../evil"]);
    assert_eq!(code, 2, "{bad:?}");

    // Delete without --allow-destructive is refused (exit 7).
    let (code, refused) = sb.run(&["comment", "delete", &id]);
    assert_eq!(code, 7, "{refused:?}");

    // Dry-run delete with --allow-destructive keeps file.
    let (code, dry_del) = sb.run(&["--allow-destructive", "--dry-run", "comment", "delete", &id]);
    assert_eq!(code, 0, "{dry_del:?}");
    assert!(dry_del.value("result").get("dryRun").to_bool());
    assert!(sb.exists(&format!(".brulion/comments/{id}.md")));

    // Real delete moves to trash.
    let (code, del) = sb.run(&["--allow-destructive", "comment", "delete", &id]);
    assert_eq!(code, 0, "{del:?}");
    assert!(del.value("result").get("deleted").to_bool());
    assert!(!sb.exists(&format!(".brulion/comments/{id}.md")));
}

// ---- 4. Trash: list, restore, empty -------------------------------------------------------------

#[test]
fn trash_list_restore_and_empty_round_trip() {
    let sb = Sandbox::new("trash-crud");
    sb.write("Notatki/Zażółć.md", "# Zażółć gęślą jaźń\n");
    sb.write("DoUsuniecia.md", "Tymczasowa treść\n");

    let (code, del1) = sb.run(&["--allow-destructive", "page", "delete", "Notatki/Zażółć.md"]);
    assert_eq!(code, 0, "{del1:?}");
    let (code, del2) = sb.run(&["--allow-destructive", "page", "delete", "DoUsuniecia.md"]);
    assert_eq!(code, 0, "{del2:?}");

    // trash list (works under --read-only).
    let (code, listed) = sb.run(&["--read-only", "trash", "list"]);
    assert_eq!(code, 0, "{listed:?}");
    assert_eq!(listed.value("result").get("total").to_integer(), 2);
    let items = listed.value("result").get("items").to_array();
    let zazolc = items
        .iter()
        .find(|i| i.get("original").to_qstring() == "Notatki/Zażółć.md")
        .expect("Zażółć.md in trash");
    let trash_path = zazolc.get("path").to_qstring();

    // trash restore --dry-run does not restore yet.
    let (code, dry) = sb.run(&["--dry-run", "trash", "restore", &trash_path]);
    assert_eq!(code, 0, "{dry:?}");
    assert!(dry.value("result").get("dryRun").to_bool());
    assert!(!sb.exists("Notatki/Zażółć.md"));

    // Real trash restore brings file back with Polish content intact.
    let (code, restored) = sb.run(&["trash", "restore", &trash_path]);
    assert_eq!(code, 0, "{restored:?}");
    assert_eq!(
        restored.value("result").get("restoredPath").to_qstring(),
        "Notatki/Zażółć.md"
    );
    assert_eq!(sb.read("Notatki/Zażółć.md"), "# Zażółć gęślą jaźń\n");

    // trash empty requires --allow-destructive.
    let (code, refused) = sb.run(&["trash", "empty"]);
    assert_eq!(code, 7, "{refused:?}");

    // trash empty --dry-run previews without deleting.
    let (code, dry_empty) = sb.run(&["--allow-destructive", "--dry-run", "trash", "empty"]);
    assert_eq!(code, 0, "{dry_empty:?}");
    assert_eq!(dry_empty.value("result").get("count").to_integer(), 1);

    // Real trash empty clears remaining items.
    let (code, emptied) = sb.run(&["--allow-destructive", "trash", "empty"]);
    assert_eq!(code, 0, "{emptied:?}");
    assert!(emptied.value("result").get("emptied").to_bool());
    assert_eq!(emptied.value("result").get("count").to_integer(), 1);

    let (code, after) = sb.run(&["trash", "list"]);
    assert_eq!(code, 0, "{after:?}");
    assert_eq!(after.value("result").get("total").to_integer(), 0);
}

// ---- 5. Conflicts: list & resolve (local|remote|both|merged) ------------------------------------

#[test]
fn conflict_list_and_resolve_supports_all_choices_and_dry_run() {
    let sb = Sandbox::new("conflicts-crud");
    sb.write("Plan.md", "Wersja lokalna żółwia\n");
    sb.write(
        "Plan.sync-conflict-20261014-102000-ABCDEFG.md",
        "Wersja zdalna gęsi\n",
    );
    sb.write("Lista.md", "- lokalny punkt\n");
    sb.write(
        "Lista.conflict-Telefon-20261014-102100.md",
        "- zdalny punkt\n",
    );
    sb.write("Merged.md", "Stara treść\n");
    sb.write("Merged.conflict-Laptop-20261014-102200.md", "Inna treść\n");
    sb.write("LocalOnly.md", "Zostaje lokalna\n");
    sb.write(
        "LocalOnly.conflict-Tablet-20261014-102300.md",
        "Odrzucana zdalna\n",
    );

    // conflict list (read-only) finds all 4 conflicts.
    let (code, listed) = sb.run(&["--read-only", "conflict", "list", "--content"]);
    assert_eq!(code, 0, "{listed:?}");
    assert_eq!(listed.value("result").get("total").to_integer(), 4);

    // --dry-run resolve does not modify disk.
    let (code, dry) = sb.run(&[
        "--dry-run",
        "conflict",
        "resolve",
        "Plan.sync-conflict-20261014-102000-ABCDEFG.md",
        "--choice",
        "remote",
    ]);
    assert_eq!(code, 0, "{dry:?}");
    assert!(dry.value("result").get("dryRun").to_bool());
    assert!(sb.exists("Plan.sync-conflict-20261014-102000-ABCDEFG.md"));
    assert_eq!(sb.read("Plan.md"), "Wersja lokalna żółwia\n");

    // 1. choice=remote
    let (code, r1) = sb.run(&[
        "conflict",
        "resolve",
        "Plan.sync-conflict-20261014-102000-ABCDEFG.md",
        "--choice",
        "remote",
    ]);
    assert_eq!(code, 0, "{r1:?}");
    assert_eq!(sb.read("Plan.md"), "Wersja zdalna gęsi\n");
    assert!(!sb.exists("Plan.sync-conflict-20261014-102000-ABCDEFG.md"));

    // 2. choice=both
    let (code, r2) = sb.run(&[
        "conflict",
        "resolve",
        "Lista.conflict-Telefon-20261014-102100.md",
        "--choice",
        "both",
    ]);
    assert_eq!(code, 0, "{r2:?}");
    let combined = sb.read("Lista.md");
    assert!(combined.contains("lokalny punkt"));
    assert!(combined.contains("zdalny punkt"));
    assert!(!sb.exists("Lista.conflict-Telefon-20261014-102100.md"));

    // 3. choice=merged without --content/--stdin fails (exit 2).
    let (code, missing_content) = sb.run(&[
        "conflict",
        "resolve",
        "Merged.conflict-Laptop-20261014-102200.md",
        "--choice",
        "merged",
    ]);
    assert_eq!(code, 2, "{missing_content:?}");

    // 3b. choice=merged with --stdin succeeds.
    let (code, r3) = sb.run_with(
        &[
            "conflict",
            "resolve",
            "Merged.conflict-Laptop-20261014-102200.md",
            "--choice",
            "merged",
            "--stdin",
        ],
        "Scalona treść z polskimi znakami ąćęłńóśźż\n".as_bytes(),
    );
    assert_eq!(code, 0, "{r3:?}");
    assert_eq!(
        sb.read("Merged.md"),
        "Scalona treść z polskimi znakami ąćęłńóśźż\n"
    );

    // 4. choice=local keeps original and trashes conflict copy.
    let (code, r4) = sb.run(&[
        "conflict",
        "resolve",
        "LocalOnly.conflict-Tablet-20261014-102300.md",
        "--choice",
        "local",
    ]);
    assert_eq!(code, 0, "{r4:?}");
    assert_eq!(sb.read("LocalOnly.md"), "Zostaje lokalna\n");
    assert_eq!(r4.value("result").get("remaining").to_integer(), 0);
}

#[test]
fn conflict_resolve_both_keeps_one_frontmatter_and_refuses_what_cannot_be_joined() {
    let sb = Sandbox::new("conflicts-both");
    sb.write(
        "Remont.md",
        "---\ntags: [dom]\nstatus: otwarte\n---\nKupić farbę.\n",
    );
    let copy = "Remont.sync-conflict-20261014-102000-ABCDEFG.md";
    sb.write(
        copy,
        "---\ntags: [łazienka]\nstatus: w toku\ntermin: 2027-01-10\n---\nZadzwonić.\n",
    );
    let expected = concat!(
        "---\ntags: [dom, łazienka]\nstatus: otwarte\ntermin: 2027-01-10\n---\nKupić farbę.\n",
        "\n---\n\n```yaml\nstatus: w toku\n```\n\nZadzwonić.\n",
    );
    let (code, dry) = sb.run(&["--dry-run", "conflict", "resolve", copy, "--choice", "both"]);
    assert_eq!(code, 0, "{dry:?}");
    let diff = format!("{:?}", dry.value("result").get("diff"));
    assert!(diff.contains("+termin: 2027-01-10"), "{diff}");
    let (code, done) = sb.run(&["conflict", "resolve", copy, "--choice", "both"]);
    assert_eq!(code, 0, "{done:?}");
    assert_eq!(sb.read("Remont.md"), expected);

    // Two canvases, or a text that is not UTF-8, are no one file: nothing is written.
    let canvas = "{\"nodes\":[],\"edges\":[]}\n";
    let other = "{\"nodes\":[{\"id\":\"a\",\"type\":\"text\",\"text\":\"ż\",\"x\":0,\"y\":0,\"width\":9,\"height\":9}],\"edges\":[]}\n";
    let canvas_copy = "Tablica.sync-conflict-20261014-102000-ABCDEFG.canvas";
    sb.write("Tablica.canvas", canvas);
    sb.write(canvas_copy, other);
    let (code, refused) = sb.run(&["conflict", "resolve", canvas_copy, "--choice", "both"]);
    assert_eq!(code, 4, "{refused:?}");
    assert_eq!(sb.read("Tablica.canvas"), canvas);
    assert!(sb.exists(canvas_copy));

    let cp1250: &[u8] = b"\xaf\xf3\xb3w\r\n";
    let foreign = "Zoo.sync-conflict-20261014-102000-ABCDEFG.md";
    sb.write("Zoo.md", "Żółw\n");
    sb.write_bytes(foreign, cp1250);
    let (code, refused) = sb.run(&["conflict", "resolve", foreign, "--choice", "both"]);
    assert_eq!(code, 4, "{refused:?}");
    assert_eq!(sb.read("Zoo.md"), "Żółw\n");
    let (code, taken) = sb.run(&["conflict", "resolve", foreign, "--choice", "remote"]);
    assert_eq!(code, 0, "{taken:?}");
    assert_eq!(
        fs::read(sb.vault.join("Zoo.md")).expect("Zoo.md"),
        cp1250,
        "the copy's own bytes"
    );
}

/// Two versions that a 3-way merge puts together line by line without a clash, over a version in
/// the History: still no note, and no line of it may be written.
#[test]
fn conflict_resolve_both_never_merges_a_canvas_a_drawing_or_a_thread_by_lines() {
    let sb = Sandbox::new("conflicts-one-document");
    // (the original, the version both had, this device's, the other one's)
    let lines = |first: &str, last: &str| format!("{first}\nżółw\nłąka\nstaw\n{last}\n");
    let excalidraw = |first: &str, last: &str| {
        format!(
            "---\nexcalidraw-plugin: parsed\n---\n{}",
            lines(first, last)
        )
    };
    let files = [
        ("Tablica.canvas", lines("{", "}")),
        ("Szkic.svg", lines("<svg>", "</svg>")),
        ("Rysunek.excalidraw.md", excalidraw("{", "}")),
        ("Plan pokoju.md", excalidraw("{", "}")),
        (".brulion/chats/t1.json", lines("{", "}")),
        // The control: the same three versions of a note are merged.
        ("Notatka.md", lines("{", "}")),
    ];
    let mut wrong = Vec::new();
    for (path, base) in &files {
        let note = *path == "Notatka.md";
        let (stem, ext) = path.split_at(path.rfind('.').expect("an extension"));
        let copy_of = |stamp: &str| format!("{stem}.sync-conflict-20261014-{stamp}-ABCDEFG{ext}");
        let ours = base
            .replacen('{', "{ nasza", 1)
            .replacen("<svg>", "<svg nasz>", 1);
        let theirs = base
            .replacen('}', "} ich", 1)
            .replacen("</svg>", "</svg >", 1);
        assert!(ours != *base && theirs != *base && ours != theirs, "{path}");

        // The version both had goes into the History as this device's is written over it.
        sb.write(path, base);
        sb.write(&copy_of("101500"), &ours);
        let (code, taken) = sb.run(&[
            "conflict",
            "resolve",
            &copy_of("101500"),
            "--choice",
            "remote",
        ]);
        assert_eq!(code, 0, "{path}: {taken:?}");
        assert_eq!(sb.read(path), ours, "{path}");

        let copy = copy_of("102000");
        sb.write(&copy, &theirs);
        let (code, answer) = sb.run(&["conflict", "resolve", &copy, "--choice", "both"]);
        if note {
            assert_eq!(code, 0, "{answer:?}");
            assert_eq!(
                sb.read(path),
                "{ nasza\nżółw\nłąka\nstaw\n} ich\n",
                "there is a base, and the lines merge without a clash"
            );
            continue;
        }
        if code != 4 || !format!("{answer:?}").contains("cannot_merge_auto") {
            wrong.push(format!("{path}: exit {code}: {answer:?}"));
        }
        if sb.read(path) != ours {
            wrong.push(format!("{path}: rewritten: {:?}", sb.read(path)));
        }
        if !sb.exists(&copy) {
            wrong.push(format!("{path}: the copy is gone"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---- 6. Templates: list & apply -----------------------------------------------------------------

#[test]
fn template_list_and_apply_expands_variables_with_polish_locale() {
    let sb = Sandbox::new("templates-crud");
    sb.write(
        "templates/Spotkanie.md",
        "# {{title}}\n\nData: {{date:dd.MM.yyyy}} ({{weekday}}, {{month}}), godz. {{time}}, tydzień {{week}}\n\n## Notatki\n- {{cursor}}\n",
    );
    sb.write(
        "templates/praca/Klient.md",
        "# Klient: {{title}}\n- Data: {{date}}\n",
    );

    let (code, listed) = sb.run(&["--read-only", "template", "list"]);
    assert_eq!(code, 0, "{listed:?}");
    assert_eq!(listed.value("result").get("total").to_integer(), 2);

    // Dry-run apply previews expanded note without creating it.
    let (code, dry) = sb.run(&[
        "--lang",
        "pl",
        "--dry-run",
        "template",
        "apply",
        "Spotkanie",
        "--title",
        "Rozmowa z Żółwiem",
    ]);
    assert_eq!(code, 0, "{dry:?}");
    assert!(dry.value("result").get("dryRun").to_bool());
    assert!(
        dry.value("result")
            .get("diff")
            .to_qstring()
            .contains("# Rozmowa z Żółwiem")
    );
    assert!(!sb.exists("Rozmowa z Żółwiem.md"));

    // Real apply with Polish locale and subfolder.
    let (code, applied) = sb.run(&[
        "--lang",
        "pl",
        "template",
        "apply",
        "Spotkanie",
        "--title",
        "Rozmowa z Żółwiem",
        "--folder",
        "Spotkania",
    ]);
    assert_eq!(code, 0, "{applied:?}");
    let created_path = applied.value("result").get("path").to_qstring();
    assert_eq!(created_path, "Spotkania/Rozmowa z Żółwiem.md");
    let text = sb.read(&created_path);
    assert!(text.contains("# Rozmowa z Żółwiem"), "{text}");
    assert!(text.contains("14.10.2026"), "{text}");
    assert!(text.contains("środa"), "{text}");
    assert!(text.contains("październik"), "{text}");
    assert!(text.contains("10:30"), "{text}");
    assert!(text.contains("tydzień 42"), "{text}");
    assert!(!text.contains("{{cursor}}"), "{text}");

    // Missing template -> exit 3 template_not_found.
    let (code, missing) = sb.run(&["template", "apply", "NieIstnieje", "--title", "Test"]);
    assert_eq!(code, 3, "{missing:?}");
}

// ---- 7. Config: get & set -----------------------------------------------------------------------

#[test]
fn config_get_and_set_validates_and_preserves_vault_config() {
    let sb = Sandbox::new("config-crud");
    sb.write(
        ".brulion/config.json",
        "{\n    \"customFutureKey\": \"zachowaj-mnie\",\n    \"version\": 1\n}\n",
    );

    // config get all (read-only)
    let (code, all) = sb.run(&["--read-only", "config", "get"]);
    assert_eq!(code, 0, "{all:?}");
    let cfg = all.value("result").get("config").to_object();
    assert_eq!(cfg.value("journalsFolder").to_qstring(), "journals");
    assert_eq!(cfg.value("customFutureKey").to_qstring(), "zachowaj-mnie");

    // config set --dry-run does not modify file.
    let (code, dry) = sb.run(&["--dry-run", "config", "set", "journalsFolder", "Dziennik"]);
    assert_eq!(code, 0, "{dry:?}");
    assert!(dry.value("result").get("dryRun").to_bool());
    assert!(
        dry.value("result")
            .get("diff")
            .to_qstring()
            .contains("Dziennik")
    );

    // config set valid keys (Polish folder name, weekStartsOn, defaultReminderTime, flashcards.tags).
    let (code, s1) = sb.run(&["config", "set", "journalsFolder", "Dziennik żółwia"]);
    assert_eq!(code, 0, "{s1:?}");
    let (code, s2) = sb.run(&["config", "set", "weekStartsOn", "niedziela"]);
    assert_eq!(code, 0, "{s2:?}");
    let (code, s3) = sb.run(&["config", "set", "defaultReminderTime", "07:45"]);
    assert_eq!(code, 0, "{s3:?}");
    let (code, s4) = sb.run(&["config", "set", "flashcards.tags", "fiszki, nauka"]);
    assert_eq!(code, 0, "{s4:?}");

    // Read single keys back + confirm unknown key preserved.
    let (code, g1) = sb.run(&["config", "get", "journalsFolder"]);
    assert_eq!(code, 0, "{g1:?}");
    assert_eq!(
        g1.value("result").get("value").to_qstring(),
        "Dziennik żółwia"
    );
    let (code, g2) = sb.run(&["config", "get", "weekStartsOn"]);
    assert_eq!(code, 0, "{g2:?}");
    assert_eq!(g2.value("result").get("value").to_integer(), 0);
    let (code, g3) = sb.run(&["config", "get", "flashcards.tags"]);
    assert_eq!(code, 0, "{g3:?}");
    assert_eq!(g3.value("result").get("value").to_array().len(), 2);

    let raw_disk = sb.read(".brulion/config.json");
    assert!(
        raw_disk.contains("\"customFutureKey\": \"zachowaj-mnie\""),
        "unknown key lost from config.json: {raw_disk}"
    );

    // Invalid values rejected with exit 2.
    for bad in [
        &["config", "set", "journalsFolder", "../escape"][..],
        &["config", "set", "defaultReminderTime", "25:99"][..],
        &["config", "set", "journalMode", "invalid"][..],
        &["config", "set", "journalFileFormat", "yyyy"][..],
        &["config", "set", "noSuchKey", "x"][..],
    ] {
        let (code, err) = sb.run(bad);
        assert_eq!(code, 2, "expected exit 2 for {bad:?}, got {err:?}");
    }
}

// ---- 8. Extension & WASM toggle -----------------------------------------------------------------

#[test]
fn extension_and_wasm_toggle_updates_config_json_with_dry_run() {
    let sb = Sandbox::new("ext-wasm-toggle");
    sb.write(
        "Rozszerzenia/Licznik.md",
        "---\ntags: [extension]\n---\n```luau\nbrulion.command(\"ping\", \"Ping\", function() return \"ok\" end)\n```\n",
    );
    let wasm_bytes = fs::read(fixture_wasm_path()).expect("example_hello.wasm fixture");
    sb.write_bytes("Plugins/hello.wasm", &wasm_bytes);
    let (code, packed) = sb.run(&[
        "wasm",
        "pack",
        &fixture_wasm_path().to_string_lossy(),
        "--title",
        "Witaj",
    ]);
    assert_eq!(code, 0, "{packed:?}");

    // Must pass exactly one of --enable or --disable.
    let (code, neither) = sb.run(&["extension", "toggle", "fiszki"]);
    assert_eq!(code, 2, "{neither:?}");
    let (code, both) = sb.run(&["extension", "toggle", "fiszki", "--enable", "--disable"]);
    assert_eq!(code, 2, "{both:?}");

    // Dry-run disable does not modify .brulion/config.json.
    let (code, dry) = sb.run(&["--dry-run", "extension", "toggle", "fiszki", "--disable"]);
    assert_eq!(code, 0, "{dry:?}");
    assert!(dry.value("result").get("dryRun").to_bool());
    assert!(!dry.value("result").get("enabled").to_bool());
    assert!(!sb.exists(".brulion/config.json"));

    // Disable built-in via alias ("flashcards" -> "fiszki").
    let (code, dis) = sb.run(&["extension", "toggle", "flashcards", "--disable"]);
    assert_eq!(code, 0, "{dis:?}");
    assert_eq!(dis.value("result").get("id").to_qstring(), "fiszki");
    assert!(!dis.value("result").get("enabled").to_bool());
    let cfg_text = sb.read(".brulion/config.json");
    assert!(cfg_text.contains("\"disabledExtensions\""), "{cfg_text}");
    assert!(cfg_text.contains("\"fiszki\""), "{cfg_text}");

    // Reflected in wasm list and extension list.
    let (code, wlist) = sb.run(&["wasm", "list"]);
    assert_eq!(code, 0, "{wlist:?}");
    let fiszki_entry = wlist
        .value("result")
        .get("plugins")
        .to_array()
        .into_iter()
        .find(|p| p.get("id").to_qstring() == "fiszki")
        .expect("fiszki in wasm list");
    assert!(!fiszki_entry.get("enabled").to_bool());

    // Re-enable via wasm toggle + enable custom WASM plugin "Witaj".
    let (code, en1) = sb.run(&["wasm", "toggle", "fiszki", "--enable"]);
    assert_eq!(code, 0, "{en1:?}");
    assert!(en1.value("result").get("enabled").to_bool());

    let (code, en2) = sb.run(&["wasm", "toggle", "Witaj", "--enable"]);
    assert_eq!(code, 0, "{en2:?}");
    assert_eq!(en2.value("result").get("id").to_qstring(), "witaj");
    assert!(en2.value("result").get("enabled").to_bool());

    // Unknown extension -> exit 3.
    let (code, missing) = sb.run(&["extension", "toggle", "nieznane-rozszerzenie", "--disable"]);
    assert_eq!(code, 3, "{missing:?}");
}

// ---- 9. MCP tools/list & tools/call across all new domains --------------------------------------

#[test]
fn mcp_exposes_all_new_domain_tools_and_enforces_policies() {
    let sb = Sandbox::new("mcp-domains");
    sb.write("templates/Notatka.md", "# {{title}}\n- {{date}}\n");
    sb.write("Test.md", "Lokalna\n");
    sb.write("Test.conflict-Phone-20261014-101000.md", "Zdalna\n");

    let mut ctx = sb.mcp_ctx();
    let mut disp = McpDispatcher::new(&mut ctx);

    // Default policy (writes allowed, destructive disallowed).
    let default_policy = McpPolicy::default();
    let default_names: Vec<String> = mcp_tools(&mut disp, &default_policy)
        .iter()
        .map(|t| t.value("name").to_qstring())
        .collect();
    for expected in [
        "brulion_comment_resolve",
        "brulion_trash_list",
        "brulion_trash_restore",
        "brulion_conflict_list",
        "brulion_conflict_resolve",
        "brulion_template_list",
        "brulion_template_apply",
        "brulion_config_get",
        "brulion_config_set",
        "brulion_extension_toggle",
        "brulion_wasm_toggle",
    ] {
        assert!(
            default_names.iter().any(|n| n == expected),
            "missing MCP tool {expected} in default policy"
        );
    }
    // Destructive tools hidden without allow_destructive.
    for destructive in [
        "brulion_comment_delete",
        "brulion_trash_empty",
        "brulion_cleanup_trash",
    ] {
        assert!(
            !default_names.iter().any(|n| n == destructive),
            "destructive tool {destructive} must be hidden by default"
        );
    }

    // Destructive policy exposes comment_delete and trash_empty.
    let destructive_policy = McpPolicy {
        allow_destructive: true,
        ..McpPolicy::default()
    };
    let dest_names: Vec<String> = mcp_tools(&mut disp, &destructive_policy)
        .iter()
        .map(|t| t.value("name").to_qstring())
        .collect();
    assert!(dest_names.iter().any(|n| n == "brulion_comment_delete"));
    assert!(dest_names.iter().any(|n| n == "brulion_trash_empty"));
    assert!(dest_names.iter().any(|n| n == "brulion_cleanup_trash"));

    // Read-only policy exposes only read-only new tools.
    let ro_policy = McpPolicy {
        read_only: true,
        ..McpPolicy::default()
    };
    let ro_names: Vec<String> = mcp_tools(&mut disp, &ro_policy)
        .iter()
        .map(|t| t.value("name").to_qstring())
        .collect();
    assert!(!ro_names.iter().any(|n| n == "brulion_cleanup_trash"));
    for ro_tool in [
        "brulion_trash_list",
        "brulion_cleanup_list",
        "brulion_conflict_list",
        "brulion_template_list",
        "brulion_config_get",
    ] {
        assert!(ro_names.iter().any(|n| n == ro_tool), "missing {ro_tool}");
    }
    for write_tool in [
        "brulion_comment_resolve",
        "brulion_trash_restore",
        "brulion_conflict_resolve",
        "brulion_template_apply",
        "brulion_config_set",
        "brulion_extension_toggle",
        "brulion_wasm_toggle",
    ] {
        assert!(
            !ro_names.iter().any(|n| n == write_tool),
            "write tool {write_tool} must be hidden in read-only MCP"
        );
    }

    // Exercise MCP tools/call end-to-end.
    let mut tpl_args = Object::new();
    tpl_args.insert("template", "Notatka");
    tpl_args.insert("title", "Nowa z MCP ąćęłńóśźż");
    let (is_err, env) = mcp_call(
        &mut disp,
        &default_policy,
        "brulion_template_apply",
        tpl_args,
    );
    assert!(!is_err, "{env:?}");
    assert!(sb.exists("Nowa z MCP ąćęłńóśźż.md"));

    let (is_err, env) = mcp_call(
        &mut disp,
        &default_policy,
        "brulion_conflict_list",
        Object::new(),
    );
    assert!(!is_err, "{env:?}");
    assert_eq!(env.value("result").get("total").to_integer(), 1);
}
