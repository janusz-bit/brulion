//! The table of languages the lexer serves (`codefiles/highlight_languages.cpp`), word for word.

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// Which lexer a language uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Lexer {
    #[default]
    Code,
    Markup,
    Json,
    Yaml,
    Ini,
    Markdown,
    Diff,
    Blood,
    Gitignore,
    Css,
}

/// What a language has.
#[derive(Debug, Clone)]
pub(crate) struct LanguageSpec {
    pub lexer: Lexer,
    pub names: Vec<&'static str>,
    pub line_comments: Vec<&'static str>,
    pub block_open: &'static str,
    pub block_close: &'static str,
    pub nested_blocks: bool,
    pub quotes: &'static str,
    pub doubled_quote_escapes: bool,
    pub triple_quotes: bool,
    pub backtick_strings: bool,
    pub backtick_escapes: bool,
    pub cpp_raw_strings: bool,
    pub rust_raw_strings: bool,
    pub nix_strings: bool,
    pub lifetimes: bool,
    pub hash_preprocessor: bool,
    pub decorators: bool,
    pub rust_attributes: bool,
    pub variables: bool,
    pub sigils: bool,
    pub case_insensitive: bool,
    pub capital_types: bool,
    pub upper_constants: bool,
    pub dash_in_names: bool,
    pub backslash_commands: bool,
    pub colon_properties: bool,
    pub hash_comment_at_word_start: bool,
    pub keywords: HashSet<String>,
    pub types: HashSet<String>,
    pub constants: HashSet<String>,
    pub builtins: HashSet<String>,
    pub function_definers: HashSet<String>,
    pub type_definers: HashSet<String>,
}

impl Default for LanguageSpec {
    fn default() -> Self {
        LanguageSpec {
            lexer: Lexer::Code,
            names: Vec::new(),
            line_comments: Vec::new(),
            block_open: "",
            block_close: "",
            nested_blocks: false,
            quotes: "\"'",
            doubled_quote_escapes: false,
            triple_quotes: false,
            backtick_strings: false,
            backtick_escapes: true,
            cpp_raw_strings: false,
            rust_raw_strings: false,
            nix_strings: false,
            lifetimes: false,
            hash_preprocessor: false,
            decorators: false,
            rust_attributes: false,
            variables: false,
            sigils: false,
            case_insensitive: false,
            capital_types: false,
            upper_constants: false,
            dash_in_names: false,
            backslash_commands: false,
            colon_properties: false,
            hash_comment_at_word_start: false,
            keywords: HashSet::new(),
            types: HashSet::new(),
            constants: HashSet::new(),
            builtins: HashSet::new(),
            function_definers: HashSet::new(),
            type_definers: HashSet::new(),
        }
    }
}

fn words(list: &str) -> HashSet<String> {
    list.split(' ')
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

fn c_family(names: Vec<&'static str>) -> LanguageSpec {
    LanguageSpec {
        names,
        line_comments: vec!["//"],
        block_open: "/*",
        block_close: "*/",
        upper_constants: true,
        ..LanguageSpec::default()
    }
}

const CKEYWORDS: &str = "auto break case const continue default do else enum extern for goto if inline register restrict return sizeof static struct switch typedef union volatile while _Alignas _Alignof _Atomic _Generic _Noreturn _Static_assert _Thread_local";
const CTYPES: &str = "char double float int long short signed unsigned void bool _Bool size_t ssize_t ptrdiff_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t intptr_t uintptr_t wchar_t FILE";
const CPP_KEYWORDS: &str = "alignas alignof and asm break case catch class co_await co_return co_yield concept const consteval constexpr constinit const_cast continue decltype default delete do dynamic_cast else enum explicit export extern final for friend goto if inline mutable namespace new noexcept not operator or override private protected public reinterpret_cast requires return sizeof static static_assert static_cast struct switch template this thread_local throw try typedef typeid typename union using virtual volatile while import module Q_OBJECT Q_GADGET Q_PROPERTY Q_INVOKABLE Q_SIGNALS Q_SLOTS Q_EMIT signals slots emit";
const CPP_TYPES: &str = "auto bool char char8_t char16_t char32_t double float int long short signed unsigned void wchar_t size_t ssize_t ptrdiff_t int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t intptr_t uintptr_t qint8 qint16 qint32 qint64 quint8 quint16 quint32 quint64 qsizetype qreal uchar ushort uint ulong";
const CCONSTANTS: &str = "true false nullptr NULL TRUE FALSE";
const CPP_BUILTINS: &str = "std printf scanf malloc free memcpy memset strlen qDebug qWarning qInfo qCritical qFatal Q_ASSERT Q_UNUSED qPrintable";
const JS_KEYWORDS: &str = "async await break case catch class const continue debugger default delete do else export extends finally for from function get if import in instanceof let new of return set static super switch this throw try typeof var void while with yield as satisfies";
const TS_EXTRA: &str = "abstract declare enum implements interface keyof namespace private protected public readonly type infer is asserts override accessor";
const JS_CONSTANTS: &str = "true false null undefined NaN Infinity";
const JS_BUILTINS: &str = "console window document globalThis Math JSON Object Array String Number Boolean Promise Map Set WeakMap Symbol Date RegExp Error require module exports process";
const TS_TYPES: &str = "any boolean never number object string symbol unknown void bigint";
const PY_KEYWORDS: &str = "and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case";
const PY_CONSTANTS: &str = "True False None NotImplemented Ellipsis __name__ __file__";
const PY_BUILTINS: &str = "print len range enumerate zip map filter sorted reversed open isinstance issubclass super self cls int str float bool list dict set tuple bytes object type min max sum abs any all iter next repr getattr setattr hasattr vars dir id hash input";

#[allow(clippy::field_reassign_with_default)]
fn table_languages(out: &mut Vec<LanguageSpec>) {
    let mut s = c_family(vec!["c"]);
    s.hash_preprocessor = true;
    s.keywords = words(CKEYWORDS);
    s.types = words(CTYPES);
    s.constants = words(CCONSTANTS);
    s.builtins = words(CPP_BUILTINS);
    s.type_definers = words("struct enum union");
    out.push(s);
    let mut s = c_family(vec!["cpp", "objectivec", "glsl"]);
    s.hash_preprocessor = true;
    s.cpp_raw_strings = true;
    s.keywords = words(CPP_KEYWORDS);
    s.keywords.extend(words("@interface @implementation @end @property in out inout uniform varying attribute layout precision highp mediump lowp discard"));
    s.types = words(CPP_TYPES);
    s.types.extend(words(
        "vec2 vec3 vec4 mat2 mat3 mat4 ivec2 ivec3 ivec4 sampler2D id BOOL NSString",
    ));
    s.constants = words(CCONSTANTS);
    s.constants.extend(words("YES NO nil"));
    s.builtins = words(CPP_BUILTINS);
    s.type_definers = words("class struct enum union namespace concept");
    out.push(s);
    let mut s = c_family(vec!["cs"]);
    s.hash_preprocessor = true;
    s.capital_types = true;
    s.upper_constants = false;
    s.keywords = words(
        "abstract as base break case catch checked class const continue default delegate do else enum event explicit extern finally fixed for foreach goto if implicit in interface internal is lock namespace new operator out override params private protected public readonly record ref return sealed sizeof stackalloc static struct switch this throw try typeof unchecked unsafe using virtual volatile while async await var get set init where yield when",
    );
    s.types = words(
        "bool byte char decimal double float int long object sbyte short string uint ulong ushort void dynamic nint nuint",
    );
    s.constants = words("true false null");
    s.type_definers = words("class struct enum interface record");
    out.push(s);
    let mut s = c_family(vec!["java", "kotlin", "scala", "groovy", "dart"]);
    s.decorators = true;
    s.capital_types = true;
    s.triple_quotes = true;
    s.keywords = words(
        "abstract assert break case catch class continue default do else enum extends final finally for if implements import instanceof interface native new package private protected public return static strictfp super switch synchronized this throw throws transient try volatile while var val fun object companion data sealed open override internal lateinit inline when is in out by init constructor typealias suspend def trait with yield match lazy implicit async await late required factory extension mixin library part show hide covariant operator get set",
    );
    s.types = words(
        "boolean byte char double float int long short void Int Long Double Float Boolean String Char Unit Any Nothing dynamic num",
    );
    s.constants = words("true false null");
    s.function_definers = words("fun def");
    s.type_definers = words("class interface enum object trait typealias mixin");
    out.push(s);
    let mut s = c_family(vec!["swift"]);
    s.nested_blocks = true;
    s.decorators = true;
    s.capital_types = true;
    s.triple_quotes = true;
    s.quotes = "\"";
    s.keywords = words(
        "actor any as associatedtype async await break case catch class continue default defer deinit do else enum extension fallthrough fileprivate final for func guard if import in indirect init inout internal is lazy let mutating nonisolated open operator override private protocol public repeat rethrows return self Self some static struct subscript super switch throw throws try typealias var weak where while",
    );
    s.constants = words("true false nil");
    s.function_definers = words("func");
    s.type_definers = words("class struct enum protocol extension actor typealias");
    out.push(s);
    let mut s = c_family(vec!["go"]);
    s.backtick_strings = true;
    s.backtick_escapes = false;
    s.upper_constants = false;
    s.keywords = words(
        "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var",
    );
    s.types = words(
        "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr any comparable",
    );
    s.constants = words("true false nil iota");
    s.builtins = words(
        "append cap close complex copy delete imag len make new panic print println real recover min max clear fmt",
    );
    s.function_definers = words("func");
    s.type_definers = words("type");
    out.push(s);
    let mut s = c_family(vec!["rust"]);
    s.nested_blocks = true;
    s.rust_raw_strings = true;
    s.rust_attributes = true;
    s.lifetimes = true;
    s.capital_types = true;
    s.keywords = words(
        "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type union unsafe use where while macro_rules",
    );
    s.types = words("bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize");
    s.constants = words("true false None Some Ok Err");
    s.builtins = words(
        "println print eprintln format vec panic assert assert_eq assert_ne todo unimplemented unreachable write writeln dbg matches",
    );
    s.function_definers = words("fn");
    s.type_definers = words("struct enum trait type union impl");
    out.push(s);
    let mut s = c_family(vec!["zig", "wgsl", "protobuf", "hcl"]);
    s.line_comments = vec!["//", "#"];
    s.keywords = words(
        "const var fn pub return if else while for switch break continue defer errdefer try catch struct enum union comptime inline test usingnamespace message service rpc returns option repeated optional required oneof map syntax package import resource variable output module provider data locals terraform let override",
    );
    s.types = words(
        "bool f16 f32 f64 i8 i16 i32 i64 u8 u16 u32 u64 usize isize void string bytes int32 int64 uint32 uint64 double float vec2 vec3 vec4 mat4x4",
    );
    s.constants = words("true false null undefined");
    s.function_definers = words("fn");
    s.type_definers = words("struct enum union message service");
    out.push(s);
    let mut s = c_family(vec!["js", "jsx", "javascript"]);
    s.quotes = "\"'";
    s.backtick_strings = true;
    s.capital_types = true;
    s.keywords = words(JS_KEYWORDS);
    s.constants = words(JS_CONSTANTS);
    s.builtins = words(JS_BUILTINS);
    s.function_definers = words("function");
    s.type_definers = words("class");
    out.push(s);
    let mut s = c_family(vec!["ts", "tsx", "typescript"]);
    s.backtick_strings = true;
    s.decorators = true;
    s.capital_types = true;
    s.keywords = words(JS_KEYWORDS);
    s.keywords.extend(words(TS_EXTRA));
    s.types = words(TS_TYPES);
    s.constants = words(JS_CONSTANTS);
    s.builtins = words(JS_BUILTINS);
    s.function_definers = words("function");
    s.type_definers = words("class interface type enum namespace");
    out.push(s);
    let mut s = c_family(vec!["qml"]);
    s.backtick_strings = true;
    s.capital_types = true;
    s.keywords = words(JS_KEYWORDS);
    s.keywords.extend(words(
        "property signal readonly required default alias pragma on component final",
    ));
    s.colon_properties = true;
    s.types = words("bool int real double string url var list color point rect size date font");
    s.constants = words(JS_CONSTANTS);
    s.builtins = words("Qt console Math parent qsTr qsTranslate JSON");
    s.function_definers = words("function signal");
    s.type_definers = words("component");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["python"];
    s.line_comments = vec!["#"];
    s.triple_quotes = true;
    s.decorators = true;
    s.capital_types = true;
    s.upper_constants = true;
    s.keywords = words(PY_KEYWORDS);
    s.constants = words(PY_CONSTANTS);
    s.builtins = words(PY_BUILTINS);
    s.function_definers = words("def");
    s.type_definers = words("class");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["ruby"];
    s.line_comments = vec!["#"];
    s.capital_types = true;
    s.keywords = words(
        "BEGIN END alias and begin break case class def defined? do else elsif end ensure for if in module next not or redo rescue retry return self super then undef unless until when while yield require require_relative attr_accessor attr_reader private public protected lambda proc",
    );
    s.constants = words("true false nil");
    s.builtins = words("puts print p raise");
    s.function_definers = words("def");
    s.type_definers = words("class module");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["php", "perl"];
    s.line_comments = vec!["//", "#"];
    s.block_open = "/*";
    s.block_close = "*/";
    s.sigils = true;
    s.keywords = words(
        "abstract and array as break callable case catch class clone const continue declare default do echo else elseif empty enddeclare endfor endforeach endif endswitch endwhile extends final finally fn for foreach function global goto if implements include include_once instanceof insteadof interface isset list match namespace new or print private protected public readonly require require_once return static switch throw trait try unset use var while xor yield my our sub local package unless until last next redo elsif",
    );
    s.constants = words("true false null TRUE FALSE NULL undef");
    s.function_definers = words("function sub fn");
    s.type_definers = words("class interface trait package");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["elixir", "julia", "r"];
    s.line_comments = vec!["#"];
    s.triple_quotes = true;
    s.capital_types = true;
    s.keywords = words(
        "def defp defmodule defstruct defmacro defimpl defprotocol do end fn case cond if else unless when with for receive try catch rescue after raise import alias require use quote unquote function return while repeat break next in begin let local global module struct mutable abstract macro using export const elseif",
    );
    s.constants = words("true false nil nothing missing TRUE FALSE NULL NA Inf NaN");
    s.function_definers = words("def defp defmacro function");
    s.type_definers = words("defmodule struct");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["sh", "bash", "zsh", "fish", "shell"];
    s.line_comments = vec!["#"];
    s.hash_comment_at_word_start = true;
    s.variables = true;
    s.dash_in_names = true;
    s.keywords = words(
        "if then else elif fi case esac for select while until do done in function time coproc return break continue exit local export readonly declare typeset unset set shift source alias trap eval exec end switch begin and or not",
    );
    s.builtins = words(
        "echo printf read cd pwd test mkdir rm cp mv ls cat grep sed awk find xargs git nix sudo chmod chown touch tar curl wget",
    );
    s.constants = words("true false");
    s.function_definers = words("function");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["powershell"];
    s.line_comments = vec!["#"];
    s.block_open = "<#";
    s.block_close = "#>";
    s.variables = true;
    s.dash_in_names = true;
    s.case_insensitive = true;
    s.keywords = words(
        "begin break catch class continue data do dynamicparam else elseif end exit filter finally for foreach from function if in param process return switch throw trap try until using while",
    );
    s.constants = words("$true $false $null");
    s.function_definers = words("function");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["bat"];
    s.line_comments = vec!["rem ", "::", "REM ", "Rem "];
    s.quotes = "\"";
    s.case_insensitive = true;
    s.keywords = words(
        "echo set if else goto call exit for in do not exist defined errorlevel setlocal endlocal pushd popd shift",
    );
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["cmake"];
    s.line_comments = vec!["#"];
    s.quotes = "\"";
    s.variables = true;
    s.case_insensitive = true;
    s.upper_constants = true;
    s.keywords = words(
        "if elseif else endif foreach endforeach while endwhile function endfunction macro endmacro return break continue set unset option include project cmake_minimum_required cmake_parse_arguments add_library add_executable add_subdirectory add_test add_custom_command add_custom_target add_dependencies target_link_libraries target_include_directories target_compile_definitions target_compile_options target_sources set_property set_target_properties set_tests_properties find_package list string file message install configure_file get_filename_component get_target_property execute_process include_directories",
    );
    s.constants = words("ON OFF TRUE FALSE YES NO");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["nix"];
    s.line_comments = vec!["#"];
    s.block_open = "/*";
    s.block_close = "*/";
    s.quotes = "\"";
    s.nix_strings = true;
    s.dash_in_names = true;
    s.keywords = words("let in with rec inherit if then else assert or import");
    s.constants = words("true false null");
    s.builtins = words(
        "builtins lib pkgs derivation fetchurl fetchFromGitHub mkDerivation toString map throw abort",
    );
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["makefile"];
    s.line_comments = vec!["#"];
    s.variables = true;
    s.keywords =
        words("ifeq ifneq ifdef ifndef else endif include define endef export override .PHONY");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["dockerfile"];
    s.line_comments = vec!["#"];
    s.variables = true;
    s.case_insensitive = true;
    s.keywords = words(
        "from run cmd label maintainer expose env add copy entrypoint volume user workdir arg onbuild stopsignal healthcheck shell as",
    );
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["sql"];
    s.line_comments = vec!["--"];
    s.block_open = "/*";
    s.block_close = "*/";
    s.quotes = "'\"";
    s.doubled_quote_escapes = true;
    s.case_insensitive = true;
    s.keywords = words(
        "select from where insert into values update set delete create table index view drop alter add column primary key foreign references constraint unique not null default and or in is like between join inner left right outer full cross on as group by order having limit offset union all distinct case when then else end exists returning with recursive begin commit rollback transaction trigger if asc desc",
    );
    s.types = words(
        "int integer bigint smallint text varchar char boolean real double float numeric decimal date time timestamp blob json jsonb uuid serial",
    );
    s.constants = words("true false null");
    s.builtins = words("count sum avg min max coalesce cast lower upper length substr now");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["haskell"];
    s.line_comments = vec!["--"];
    s.block_open = "{-";
    s.block_close = "-}";
    s.nested_blocks = true;
    s.quotes = "\"";
    s.capital_types = true;
    s.keywords = words(
        "case class data default deriving do else foreign if import in infix infixl infixr instance let module newtype of then type where qualified as hiding",
    );
    s.constants = words("True False Nothing Just");
    s.type_definers = words("data newtype type class");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["ocaml"];
    s.block_open = "(*";
    s.block_close = "*)";
    s.nested_blocks = true;
    s.quotes = "\"";
    s.capital_types = true;
    s.keywords = words(
        "and as assert begin class constraint do done downto else end exception external for fun function functor if in include inherit initializer lazy let match method module mutable new object of open or private rec sig struct then to try type val virtual when while with",
    );
    s.constants = words("true false None Some");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["erlang"];
    s.line_comments = vec!["%"];
    s.quotes = "\"";
    s.keywords = words(
        "after and andalso band begin bnot bor bsl bsr bxor case catch cond div end fun if let not of or orelse receive rem try when xor module export import record define",
    );
    s.constants = words("true false undefined ok error");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["latex"];
    s.line_comments = vec!["%"];
    s.quotes = "";
    s.backslash_commands = true;
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["clojure"];
    s.line_comments = vec![";"];
    s.quotes = "\"";
    s.dash_in_names = true;
    s.keywords = words(
        "def defn defn- defmacro defprotocol defrecord deftype fn let if when cond do loop recur ns require import try catch finally throw case and or not",
    );
    s.constants = words("true false nil");
    s.function_definers = words("defn defn- defmacro");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["vim"];
    s.line_comments = vec!["\""];
    s.quotes = "'";
    s.keywords = words(
        "if else elseif endif for endfor while endwhile function endfunction return let set call execute map nnoremap inoremap vnoremap autocmd augroup command",
    );
    out.push(s);
    let mut s = LanguageSpec::default();
    s.names = vec!["graphql"];
    s.line_comments = vec!["#"];
    s.quotes = "\"";
    s.triple_quotes = true;
    s.capital_types = true;
    s.keywords = words(
        "query mutation subscription fragment on type interface union enum input scalar schema extend implements directive",
    );
    s.constants = words("true false null");
    s.type_definers = words("type interface union enum input scalar");
    out.push(s);
    let mut s = LanguageSpec::default();
    s.lexer = Lexer::Blood;
    s.names = vec!["blood", "bl"];
    out.push(s);
    let mut s = LanguageSpec::default();
    s.lexer = Lexer::Css;
    s.names = vec!["css", "scss", "less"];
    s.block_open = "/*";
    s.block_close = "*/";
    s.dash_in_names = true;
    s.constants = words("inherit initial unset none auto transparent currentColor revert");
    out.push(s);
}

fn make_languages() -> Vec<LanguageSpec> {
    let mut out = Vec::new();
    table_languages(&mut out);
    let tail: [(Lexer, Vec<&'static str>); 7] = [
        (Lexer::Markup, vec!["html", "xml", "vue", "svelte"]),
        (Lexer::Json, vec!["json", "jsonc"]),
        (Lexer::Yaml, vec!["yaml"]),
        (Lexer::Ini, vec!["ini", "toml", "meson"]),
        (Lexer::Markdown, vec!["markdown"]),
        (Lexer::Diff, vec!["diff"]),
        (Lexer::Gitignore, vec!["gitignore"]),
    ];
    for (lexer, names) in tail {
        let mut s = LanguageSpec {
            lexer,
            names,
            ..LanguageSpec::default()
        };
        match lexer {
            Lexer::Markup => {
                s.block_open = "<!--";
                s.block_close = "-->";
            }
            Lexer::Json => {
                s.line_comments = vec!["//"];
                s.block_open = "/*";
                s.block_close = "*/";
                s.constants = words("true false null");
            }
            Lexer::Yaml => {
                s.line_comments = vec!["#"];
                s.constants = words(
                    "true false null yes no on off True False Null Yes No On Off TRUE FALSE NULL ~",
                );
            }
            Lexer::Ini => {
                s.line_comments = vec!["#", ";"];
                s.triple_quotes = true;
                s.constants = words("true false yes no on off");
            }
            _ => {}
        }
        out.push(s);
    }
    out
}

/// The language named `name` (any letter case), `None` when the lexer does not know it.
pub(crate) fn language_spec(name: &str) -> Option<&'static LanguageSpec> {
    static LANGUAGES: OnceLock<(Vec<LanguageSpec>, HashMap<&'static str, usize>)> = OnceLock::new();
    let (languages, by_name) = LANGUAGES.get_or_init(|| {
        let languages = make_languages();
        let mut by_name = HashMap::new();
        for (i, l) in languages.iter().enumerate() {
            for n in &l.names {
                by_name.insert(*n, i);
            }
        }
        (languages, by_name)
    });
    let lower: String = name.chars().flat_map(char::to_lowercase).collect();
    by_name.get(lower.as_str()).map(|&i| &languages[i])
}
