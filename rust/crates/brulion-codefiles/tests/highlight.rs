//! The rows of `tests/core/codefiles/tst_codefiles_highlight.cpp`: every lexer, the states
//! carried over lines, garbage. A text's spans are written "kind:text" each, " " between spans,
//! " / " between lines.

use brulion_codefiles::*;

fn render(language: &str, text: &str) -> String {
    let mut state = CodeState::default();
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let mut parts = Vec::new();
        let mut last = 0;
        for s in lex_code_line(language, line, &mut state) {
            // (Spans in order, never overlapping, inside the line.)
            if s.from < last || s.length == 0 || s.from + s.length > line.len() {
                return "BAD SPAN".into();
            }
            last = s.from + s.length;
            parts.push(format!(
                "{}:{}",
                code_token_name(s.kind),
                &line[s.from..s.from + s.length]
            ));
        }
        lines.push(parts.join(" "));
    }
    lines.join(" / ")
}

#[test]
fn lexes() {
    let rows: &[(&str, &str, &str, &str)] = &[
        (
            "cpp include",
            "cpp",
            "#include <QString>",
            "preprocessor:#include string:<QString>",
        ),
        (
            "cpp function",
            "cpp",
            "static int main(void) { return 0x1F; }",
            "keyword:static type:int function:main type:void keyword:return number:0x1F",
        ),
        (
            "cpp strings",
            "cpp",
            "auto s = u\"żółw \\\" x\"; char c = 'a';",
            "type:auto string:u\"żółw \\\" x\" type:char string:'a'",
        ),
        (
            "cpp comments",
            "cpp",
            "a /* b */ c // d",
            "comment:/* b */ comment:// d",
        ),
        (
            "cpp block over lines",
            "cpp",
            "x /* a\nb\nc */ y",
            "comment:/* a / comment:b / comment:c */",
        ),
        (
            "cpp raw string",
            "cpp",
            "R\"x(a)\"\n)x\" int",
            "string:R\"x(a)\" / string:)x\" type:int",
        ),
        (
            "cpp class and constants",
            "cpp",
            "class Widget; MAX_SIZE nullptr",
            "keyword:class type:Widget constant:MAX_SIZE constant:nullptr",
        ),
        (
            "cpp numbers",
            "cpp",
            "1'000 2.5e-3f .5 1..2",
            "number:1'000 number:2.5e-3f number:.5 number:1 number:.2",
        ),
        (
            "rust",
            "rust",
            "#[derive(Debug)] fn main<'a>(x: &'a str) { r#\"q\"# }",
            "preprocessor:#[derive(Debug)] keyword:fn function:main variable:'a variable:'a type:str string:r#\"q\"#",
        ),
        (
            "rust char",
            "rust",
            "let c = '\\n'; let d = 'x';",
            "keyword:let string:'\\n' keyword:let string:'x'",
        ),
        (
            "rust nested comment",
            "rust",
            "/* a /* b */ c */ d",
            "comment:/* a /* b */ c */",
        ),
        (
            "go raw string over lines",
            "go",
            "s := `a\\\nb` + x",
            "string:`a\\ / string:b`",
        ),
        (
            "go func",
            "go",
            "func Run() error { return nil }",
            "keyword:func function:Run type:error keyword:return constant:nil",
        ),
        (
            "java",
            "java",
            "@Override public String toString()",
            "preprocessor:@Override keyword:public type:String function:toString",
        ),
        (
            "kotlin triple",
            "kotlin",
            "val s = \"\"\"a\nb\"\"\" + 1",
            "keyword:val string:\"\"\"a / string:b\"\"\" number:1",
        ),
        (
            "js template over lines",
            "js",
            "const t = `a ${b}\nc`; let x",
            "keyword:const string:`a ${b} / string:c` keyword:let",
        ),
        (
            "ts",
            "ts",
            "interface Props { name: string }",
            "keyword:interface type:Props type:string",
        ),
        (
            "qml",
            "qml",
            "property int count: 0 // licznik",
            "keyword:property type:int property:count number:0 comment:// licznik",
        ),
        (
            "qml types",
            "qml",
            "Rectangle { color: \"red\" }",
            "type:Rectangle property:color string:\"red\"",
        ),
        (
            "python",
            "python",
            "@dataclass\ndef f(x=None): return f\"{x}\" # ż",
            "preprocessor:@dataclass / keyword:def function:f constant:None keyword:return string:f\"{x}\" comment:# ż",
        ),
        (
            "python docstring",
            "python",
            "'''a\n# no comment\n''' True",
            "string:'''a / string:# no comment / string:''' constant:True",
        ),
        (
            "sh",
            "sh",
            "echo \"$HOME\" ${A:-b} $1 a#b # c",
            "builtin:echo string:\"$HOME\" variable:${A:-b} variable:$1 comment:# c",
        ),
        (
            "sh keywords",
            "sh",
            "if [ -f x ]; then exit 1; fi",
            "keyword:if keyword:then keyword:exit number:1 keyword:fi",
        ),
        (
            "cmake",
            "cmake",
            "SET(FOO ${BAR} \"x\") # c",
            "keyword:SET constant:FOO variable:${BAR} string:\"x\" comment:# c",
        ),
        (
            "nix",
            "nix",
            "let a = ''\n  x ''${y}\n''; in a",
            "keyword:let string:'' / string:  x ''${y} / string:'' keyword:in",
        ),
        (
            "sql",
            "sql",
            "SELECT name FROM t WHERE a = 'it''s' -- c",
            "keyword:SELECT keyword:FROM keyword:WHERE string:'it''s' comment:-- c",
        ),
        (
            "dockerfile",
            "dockerfile",
            "FROM node:20 AS build",
            "keyword:FROM number:20 keyword:AS",
        ),
        (
            "makefile",
            "makefile",
            "all: $(CC) # x",
            "variable:$(CC) comment:# x",
        ),
        (
            "html",
            "html",
            "<a href=\"x\" disabled>Ż&amp;</a>",
            "tag:<a attribute:href string:\"x\" attribute:disabled tag:> constant:&amp; tag:</a>",
        ),
        (
            "html tag over lines",
            "html",
            "<div\n  class='x'>\n<!-- a\nb -->",
            "tag:<div / attribute:class string:'x' tag:> / comment:<!-- a / comment:b -->",
        ),
        (
            "xml declaration",
            "xml",
            "<?xml version=\"1.0\"?><r/>",
            "preprocessor:<?xml version=\"1.0\"?> tag:<r/>",
        ),
        (
            "json",
            "json",
            "{\"name\": \"Żółw\", \"n\": -1.5e3, \"ok\": true}",
            "property:\"name\" string:\"Żółw\" property:\"n\" number:-1.5e3 property:\"ok\" constant:true",
        ),
        (
            "yaml",
            "yaml",
            "name: test # c\n- run: echo \"x\"\nenabled: true\n---",
            "property:name comment:# c / keyword:- property:run string:\"x\" / property:enabled constant:true / keyword:---",
        ),
        (
            "yaml anchors",
            "yaml",
            "base: &b 12\nother: *b",
            "property:base variable:&b number:12 / property:other variable:*b",
        ),
        (
            "toml",
            "toml",
            "[package]\nname = \"x\" # c\nv = 1",
            "tag:[package] / property:name string:\"x\" comment:# c / property:v number:1",
        ),
        (
            "toml multi-line",
            "toml",
            "s = \"\"\"a\nb\"\"\"",
            "property:s string:\"\"\"a / string:b\"\"\"",
        ),
        (
            "ini",
            "ini",
            "; c\n[core]\neditor = vim",
            "comment:; c / tag:[core] / property:editor",
        ),
        (
            "markdown",
            "markdown",
            "# Tytuł\n- `kod` [x](a.md)\n```cpp\nint a;\n```\npo",
            "tag:# Tytuł / keyword:- string:`kod` attribute:a.md / comment:```cpp / string:int a; / comment:``` / ",
        ),
        (
            "diff",
            "diff",
            "--- a/x\n+++ b/x\n@@ -1 +1 @@ f\n-a\n+b\n c",
            "keyword:--- a/x / keyword:+++ b/x / function:@@ -1 +1 @@ / deleted:-a / inserted:+b / ",
        ),
        (
            "css",
            "css",
            ".btn:hover { color: #fff; margin: -2px !important; --x: 1 }",
            "type:.btn property:color number:#fff property:margin number:-2px keyword:!important variable:--x number:1",
        ),
        (
            "css at rule",
            "css",
            "@media (max-width: 600px) { a { width: calc(1px) } }",
            "keyword:@media property:max-width number:600px property:width function:calc number:1px",
        ),
        (
            "gitignore",
            "gitignore",
            "# c\n!keep\nbuild/",
            "comment:# c / keyword:! / ",
        ),
        (
            "luau",
            "luau",
            "local x = brulion.command(\"a\") -- c",
            "keyword:local builtin:brulion function:command string:\"a\" comment:-- c",
        ),
        (
            "luau long string",
            "lua",
            "local s = [[a\nb]] .. 1",
            "keyword:local string:[[a / string:b]] number:1",
        ),
        // A shell session: the prompt faint, the command a shell's, its output plain, "# " a comment,
        // a line with no prompt (a ">" continuation too) output.
        (
            "console",
            "console",
            "$ echo \"żółw\"\nżółw\n# komentarz\nuser@host:~/x$ ls $HOME",
            "comment:$  builtin:echo string:\"żółw\" /  / comment:# komentarz / comment:user@host:~/x$  builtin:ls variable:$HOME",
        ),
        (
            "console unclosed quote",
            "console",
            "% echo 'a\nb' 3\n> x",
            "comment:%  builtin:echo string:'a /  / ",
        ),
        (
            "console output with signs",
            "console",
            "Ran 4 tests in 0.001s\ncost $5 total\nOK",
            " /  / ",
        ),
        ("unknown", "xyz", "int main", ""),
        ("text", "text", "if x", ""),
        ("none", "", "if x", ""),
    ];
    for (name, language, text, spans) in rows {
        assert_eq!(render(language, text), *spans, "{name}");
    }
}

#[test]
fn garbage() {
    let all = [
        "cpp",
        "c",
        "rust",
        "go",
        "js",
        "ts",
        "qml",
        "python",
        "sh",
        "cmake",
        "nix",
        "sql",
        "html",
        "json",
        "yaml",
        "toml",
        "markdown",
        "diff",
        "css",
        "scss",
        "luau",
        "java",
        "kotlin",
        "swift",
        "haskell",
        "ocaml",
        "latex",
        "powershell",
        "bat",
        "php",
        "clojure",
        "gitignore",
        "dockerfile",
        "console",
    ];
    let long = "a".repeat(12_000);
    let lines = [
        "\"unclosed",
        "/* open",
        "'''",
        "`",
        "R\"x(",
        "r##\"",
        "''",
        "<!--",
        "<a b='",
        "```",
        "\\",
        "$",
        "${",
        "#[",
        "@",
        "0x",
        "1e",
        "--[[",
        "&;",
        "]]>",
        "żółw 🐢 \u{301}",
        &long,
        "",
    ];
    for language in all {
        assert!(has_syntax(language), "{language}");
        let mut state = CodeState::default();
        for _round in 0..2 {
            for line in lines {
                for s in lex_code_line(language, line, &mut state) {
                    assert!(s.length > 0);
                    assert!(s.from + s.length <= line.len());
                    assert!(
                        line.is_char_boundary(s.from) && line.is_char_boundary(s.from + s.length)
                    );
                    assert!(s.from + s.length <= 10_000);
                }
            }
        }
    }
}

// A Markdown fence's info string → the lexer's language (a chat answer's code blocks).
#[test]
fn language_for_fence_rows() {
    let rows: &[(&str, &str)] = &[
        ("py", "python"),
        ("Python", "python"),
        ("python3", "python"),
        ("ts", "ts"),
        ("TypeScript", "ts"),
        ("tsx", "tsx"),
        ("js", "js"),
        ("javascript", "js"),
        ("mjs", "js"),
        ("sh", "sh"),
        ("bash", "sh"),
        ("shell", "sh"),
        ("zsh", "sh"),
        ("console", "console"),
        ("shell-session", "console"),
        ("diff", "diff"),
        ("patch", "diff"),
        ("c++", "cpp"),
        ("cpp", "cpp"),
        ("h", "cpp"),
        ("rs", "rust"),
        ("rust", "rust"),
        ("go", "go"),
        ("golang", "go"),
        ("yml", "yaml"),
        ("json", "json"),
        ("jsonc", "jsonc"),
        ("Dockerfile", "dockerfile"),
        ("make", "makefile"),
        ("luau", "luau"),
        ("lua", "lua"),
        ("html", "html"),
        ("css", "css"),
        ("sql", "sql"),
        ("nix", "nix"),
        ("qml", "qml"),
        ("toml", "toml"),
        ("md", "markdown"),
        ("cs", "cs"),
        ("C#", "cs"),
        ("kotlin", "kotlin"),
        ("rb", "ruby"),
        ("ps1", "powershell"),
        ("python title=\"units.py\"", "python"),
        ("{.bash}", "sh"),
        ("  py  ", "python"),
        ("py,linenos", "python"),
        ("text", ""),
        ("plain", ""),
        ("", ""),
        ("chart", ""),
        ("mermaid", ""),
        ("żółw", ""),
        ("{", ""),
    ];
    for (info, language) in rows {
        assert_eq!(language_for_fence(info), *language, "{info:?}");
        if !language.is_empty() {
            assert!(has_syntax(language), "{language}");
        }
    }
}

#[test]
fn every_language_for_path_is_known() {
    for name in [
        "a.c",
        "a.cpp",
        "a.cs",
        "a.java",
        "a.kt",
        "a.swift",
        "a.go",
        "a.rs",
        "a.js",
        "a.tsx",
        "a.qml",
        "a.py",
        "a.rb",
        "a.php",
        "a.lua",
        "a.luau",
        "a.sh",
        "a.ps1",
        "a.bat",
        "a.json",
        "a.yaml",
        "a.toml",
        "a.ini",
        "CMakeLists.txt",
        "a.nix",
        "Makefile",
        "Dockerfile",
        "a.md",
        "a.html",
        "a.xml",
        "a.css",
        "a.scss",
        "a.sql",
        "a.diff",
        "a.hs",
        "a.ml",
        "a.ex",
        "a.erl",
        "a.clj",
        "a.r",
        "a.jl",
        "a.tf",
        "a.proto",
        "a.graphql",
        "a.vim",
        "a.tex",
        "a.glsl",
        "a.wgsl",
        ".gitignore",
        "a.dart",
        "a.zig",
        "a.scala",
        "a.groovy",
        "a.vue",
        "a.svelte",
        "a.m",
        "a.pl",
        "a.fish",
        "a.zsh",
    ] {
        assert!(has_syntax(language_for_path(name)), "{name}");
    }
    assert!(!has_syntax("text"));
    assert!(!has_syntax(""));
}
