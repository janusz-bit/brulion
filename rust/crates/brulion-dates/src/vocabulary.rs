//! Folded word tables shared by the natural-language, recurrence and query-expression parsers,
//! by language (`dates/vocabulary_p.h`). Keys are folded (lower case, no diacritics —
//! `brulion_text::fold_key`), so "środę", "Srode" and "ŚRODĘ" all hit "srode" ("März" "marz"; ß
//! stays ß).

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::names::UiLocale;

/// The languages of the word tables, a bit each.
pub type Langs = u32;
pub const LANG_POLISH: Langs = 1;
pub const LANG_ENGLISH: Langs = 2;
pub const LANG_GERMAN: Langs = 4;
pub const ALL_LANGS: Langs = LANG_POLISH | LANG_ENGLISH | LANG_GERMAN;

/// The languages the natural-language parser reads for a UI language: Polish and English for
/// those two, German and English for German (German's "do", "am", "um" would collide with Polish
/// "do 18" and English "6 am" in the others).
pub fn parser_langs(locale: UiLocale) -> Langs {
    match locale {
        UiLocale::German => LANG_GERMAN | LANG_ENGLISH,
        UiLocale::Polish | UiLocale::English => LANG_POLISH | LANG_ENGLISH,
    }
}

/// A weekday word recognised by the parsers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WeekdayWord {
    /// 1 = Monday … 7 = Sunday.
    pub day: i32,
    /// "pt", "fri": ambiguous in prose, only accepted in a clear context.
    pub abbr: bool,
    /// "poniedziałki", "mondays": recurrence only, not single dates.
    pub plural: bool,
}

/// A month word recognised by the parsers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MonthWord {
    /// 1–12.
    pub month: i32,
    /// English words may precede the day ("Oct 15").
    pub english: bool,
    pub abbr: bool,
}

struct WeekdayForms {
    lang: Langs,
    day: i32,
    singular: &'static [&'static str],
    plural: &'static [&'static str],
    abbreviations: &'static [&'static str],
}

// (German "so" for Sunday: the natural-language parser takes it only as "So." with its dot —
// "so um 18 Uhr" is "around 6 pm".)
const WEEKDAY_FORMS: &[WeekdayForms] = &[
    WeekdayForms {
        lang: LANG_POLISH,
        day: 1,
        singular: &["poniedzialek", "poniedzialku"],
        plural: &["poniedzialki", "poniedzialkow"],
        abbreviations: &["pon", "pn"],
    },
    WeekdayForms {
        lang: LANG_POLISH,
        day: 2,
        singular: &["wtorek", "wtorku"],
        plural: &["wtorki", "wtorkow"],
        abbreviations: &["wt"],
    },
    WeekdayForms {
        lang: LANG_POLISH,
        day: 3,
        singular: &["sroda", "srode", "srody"],
        plural: &["srod"],
        abbreviations: &["sr"],
    },
    WeekdayForms {
        lang: LANG_POLISH,
        day: 4,
        singular: &["czwartek", "czwartku"],
        plural: &["czwartki", "czwartkow"],
        abbreviations: &["czw"],
    },
    WeekdayForms {
        lang: LANG_POLISH,
        day: 5,
        singular: &["piatek", "piatku"],
        plural: &["piatki", "piatkow"],
        abbreviations: &["pt"],
    },
    WeekdayForms {
        lang: LANG_POLISH,
        day: 6,
        singular: &["sobota", "sobote", "soboty"],
        plural: &["sobot"],
        abbreviations: &["sob"],
    },
    WeekdayForms {
        lang: LANG_POLISH,
        day: 7,
        singular: &["niedziela", "niedziele", "niedzieli"],
        plural: &["niedziel"],
        abbreviations: &["ndz", "nd", "niedz"],
    },
    WeekdayForms {
        lang: LANG_ENGLISH,
        day: 1,
        singular: &["monday"],
        plural: &["mondays"],
        abbreviations: &["mon"],
    },
    WeekdayForms {
        lang: LANG_ENGLISH,
        day: 2,
        singular: &["tuesday"],
        plural: &["tuesdays"],
        abbreviations: &["tue", "tues"],
    },
    WeekdayForms {
        lang: LANG_ENGLISH,
        day: 3,
        singular: &["wednesday"],
        plural: &["wednesdays"],
        abbreviations: &["wed"],
    },
    WeekdayForms {
        lang: LANG_ENGLISH,
        day: 4,
        singular: &["thursday"],
        plural: &["thursdays"],
        abbreviations: &["thu", "thur", "thurs"],
    },
    WeekdayForms {
        lang: LANG_ENGLISH,
        day: 5,
        singular: &["friday"],
        plural: &["fridays"],
        abbreviations: &["fri"],
    },
    WeekdayForms {
        lang: LANG_ENGLISH,
        day: 6,
        singular: &["saturday"],
        plural: &["saturdays"],
        abbreviations: &["sat"],
    },
    WeekdayForms {
        lang: LANG_ENGLISH,
        day: 7,
        singular: &["sunday"],
        plural: &["sundays"],
        abbreviations: &["sun"],
    },
    WeekdayForms {
        lang: LANG_GERMAN,
        day: 1,
        singular: &["montag"],
        plural: &["montags"],
        abbreviations: &["mo"],
    },
    WeekdayForms {
        lang: LANG_GERMAN,
        day: 2,
        singular: &["dienstag"],
        plural: &["dienstags"],
        abbreviations: &["di"],
    },
    WeekdayForms {
        lang: LANG_GERMAN,
        day: 3,
        singular: &["mittwoch"],
        plural: &["mittwochs"],
        abbreviations: &["mi"],
    },
    WeekdayForms {
        lang: LANG_GERMAN,
        day: 4,
        singular: &["donnerstag"],
        plural: &["donnerstags"],
        abbreviations: &["do"],
    },
    WeekdayForms {
        lang: LANG_GERMAN,
        day: 5,
        singular: &["freitag"],
        plural: &["freitags"],
        abbreviations: &["fr"],
    },
    WeekdayForms {
        lang: LANG_GERMAN,
        day: 6,
        singular: &["samstag", "sonnabend"],
        plural: &["samstags", "sonnabends"],
        abbreviations: &["sa"],
    },
    WeekdayForms {
        lang: LANG_GERMAN,
        day: 7,
        singular: &["sonntag"],
        plural: &["sonntags"],
        abbreviations: &["so"],
    },
];

struct MonthForms {
    lang: Langs,
    month: i32,
    words: &'static [&'static str],
    abbreviations: &'static [&'static str],
}

const MONTH_FORMS: &[MonthForms] = &[
    MonthForms {
        lang: LANG_POLISH,
        month: 1,
        words: &["styczen", "stycznia", "styczniu"],
        abbreviations: &["sty"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 2,
        words: &["luty", "lutego", "lutym"],
        abbreviations: &["lut"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 3,
        words: &["marzec", "marca", "marcu"],
        abbreviations: &["mar"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 4,
        words: &["kwiecien", "kwietnia", "kwietniu"],
        abbreviations: &["kwi"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 5,
        words: &["maj", "maja", "maju"],
        abbreviations: &[],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 6,
        words: &["czerwiec", "czerwca", "czerwcu"],
        abbreviations: &["cze"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 7,
        words: &["lipiec", "lipca", "lipcu"],
        abbreviations: &["lip"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 8,
        words: &["sierpien", "sierpnia", "sierpniu"],
        abbreviations: &["sie"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 9,
        words: &["wrzesien", "wrzesnia", "wrzesniu"],
        abbreviations: &["wrz"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 10,
        words: &["pazdziernik", "pazdziernika", "pazdzierniku"],
        abbreviations: &["paz"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 11,
        words: &["listopad", "listopada", "listopadzie"],
        abbreviations: &["lis"],
    },
    MonthForms {
        lang: LANG_POLISH,
        month: 12,
        words: &["grudzien", "grudnia", "grudniu"],
        abbreviations: &["gru"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 1,
        words: &["january"],
        abbreviations: &["jan"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 2,
        words: &["february"],
        abbreviations: &["feb"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 3,
        words: &["march"],
        abbreviations: &["mar"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 4,
        words: &["april"],
        abbreviations: &["apr"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 5,
        words: &["may"],
        abbreviations: &[],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 6,
        words: &["june"],
        abbreviations: &["jun"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 7,
        words: &["july"],
        abbreviations: &["jul"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 8,
        words: &["august"],
        abbreviations: &["aug"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 9,
        words: &["september"],
        abbreviations: &["sept", "sep"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 10,
        words: &["october"],
        abbreviations: &["oct"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 11,
        words: &["november"],
        abbreviations: &["nov"],
    },
    MonthForms {
        lang: LANG_ENGLISH,
        month: 12,
        words: &["december"],
        abbreviations: &["dec"],
    },
    // German: only what English does not write the same.
    MonthForms {
        lang: LANG_GERMAN,
        month: 1,
        words: &["januar", "janner"],
        abbreviations: &[],
    },
    MonthForms {
        lang: LANG_GERMAN,
        month: 2,
        words: &["februar"],
        abbreviations: &[],
    },
    MonthForms {
        lang: LANG_GERMAN,
        month: 3,
        words: &["marz", "maerz"],
        abbreviations: &[],
    },
    MonthForms {
        lang: LANG_GERMAN,
        month: 5,
        words: &["mai"],
        abbreviations: &[],
    },
    MonthForms {
        lang: LANG_GERMAN,
        month: 6,
        words: &["juni"],
        abbreviations: &[],
    },
    MonthForms {
        lang: LANG_GERMAN,
        month: 7,
        words: &["juli"],
        abbreviations: &[],
    },
    MonthForms {
        lang: LANG_GERMAN,
        month: 10,
        words: &["oktober"],
        abbreviations: &["okt"],
    },
    MonthForms {
        lang: LANG_GERMAN,
        month: 12,
        words: &["dezember"],
        abbreviations: &["dez"],
    },
];

fn build_weekday_words(langs: Langs) -> HashMap<String, WeekdayWord> {
    let mut map = HashMap::new();
    for f in WEEKDAY_FORMS.iter().filter(|f| f.lang & langs != 0) {
        for w in f.singular {
            map.insert(
                w.to_string(),
                WeekdayWord {
                    day: f.day,
                    abbr: false,
                    plural: false,
                },
            );
        }
        for w in f.plural {
            map.insert(
                w.to_string(),
                WeekdayWord {
                    day: f.day,
                    abbr: false,
                    plural: true,
                },
            );
        }
        for w in f.abbreviations {
            map.insert(
                w.to_string(),
                WeekdayWord {
                    day: f.day,
                    abbr: true,
                    plural: false,
                },
            );
        }
    }
    map
}

fn build_month_words(langs: Langs) -> HashMap<String, MonthWord> {
    let mut map = HashMap::new();
    // (English first: a word English shares with another language — "april", "jan" — keeps its
    // English reading, so it may precede the day: "April 15".)
    for lang in [LANG_ENGLISH, LANG_POLISH, LANG_GERMAN] {
        for f in MONTH_FORMS
            .iter()
            .filter(|f| f.lang == lang && lang & langs != 0)
        {
            let english = lang == LANG_ENGLISH;
            for w in f.words {
                map.entry(w.to_string()).or_insert(MonthWord {
                    month: f.month,
                    english,
                    abbr: false,
                });
            }
            for w in f.abbreviations {
                map.entry(w.to_string()).or_insert(MonthWord {
                    month: f.month,
                    english,
                    abbr: true,
                });
            }
        }
    }
    map
}

fn build_number_words(langs: Langs) -> HashMap<String, i32> {
    let mut words = HashMap::new();
    let mut add = |list: &[(&str, i32)]| {
        for (w, n) in list {
            words.insert(w.to_string(), *n);
        }
    };
    if langs & LANG_POLISH != 0 {
        add(&[
            ("jeden", 1),
            ("jedna", 1),
            ("jedno", 1),
            ("jednego", 1),
            ("jednej", 1),
            ("dwa", 2),
            ("dwie", 2),
            ("dwoch", 2),
            ("trzy", 3),
            ("cztery", 4),
            ("piec", 5),
            ("szesc", 6),
            ("siedem", 7),
            ("osiem", 8),
            ("dziewiec", 9),
            ("dziesiec", 10),
            ("jedenascie", 11),
            ("dwanascie", 12),
            ("pietnascie", 15),
            ("dwadziescia", 20),
            ("trzydziesci", 30),
            ("czterdziesci", 40),
        ]);
    }
    if langs & LANG_ENGLISH != 0 {
        add(&[
            ("one", 1),
            ("two", 2),
            ("three", 3),
            ("four", 4),
            ("five", 5),
            ("six", 6),
            ("seven", 7),
            ("eight", 8),
            ("nine", 9),
            ("ten", 10),
            ("eleven", 11),
            ("twelve", 12),
            ("fifteen", 15),
            ("twenty", 20),
            ("thirty", 30),
            ("forty", 40),
        ]);
    }
    if langs & LANG_GERMAN != 0 {
        add(&[
            ("eins", 1),
            ("ein", 1),
            ("eine", 1),
            ("einer", 1),
            ("einem", 1),
            ("einen", 1),
            ("zwei", 2),
            ("drei", 3),
            ("vier", 4),
            ("funf", 5),
            ("fuenf", 5),
            ("sechs", 6),
            ("sieben", 7),
            ("acht", 8),
            ("neun", 9),
            ("zehn", 10),
            ("elf", 11),
            ("zwolf", 12),
            ("zwoelf", 12),
            ("funfzehn", 15),
            ("fuenfzehn", 15),
            ("zwanzig", 20),
            ("dreißig", 30),
            ("dreissig", 30),
            ("vierzig", 40),
        ]);
    }
    words
}

fn build_ordinal_words(langs: Langs) -> HashMap<String, i32> {
    let mut words = HashMap::new();
    if langs & LANG_POLISH != 0 {
        for (w, n) in [
            ("drugi", 2),
            ("druga", 2),
            ("drugie", 2),
            ("drugiego", 2),
            ("trzeci", 3),
            ("trzecia", 3),
            ("trzecie", 3),
            ("trzeciego", 3),
            ("czwarty", 4),
            ("czwarta", 4),
            ("czwarte", 4),
            ("czwartego", 4),
            ("piaty", 5),
            ("piata", 5),
            ("piate", 5),
            ("piatego", 5),
            ("szosty", 6),
            ("szosta", 6),
            ("szoste", 6),
            ("szostego", 6),
        ] {
            words.insert(w.to_string(), n);
        }
    }
    if langs & LANG_ENGLISH != 0 {
        for (w, n) in [
            ("other", 2),
            ("second", 2),
            ("third", 3),
            ("fourth", 4),
            ("fifth", 5),
            ("sixth", 6),
        ] {
            words.insert(w.to_string(), n);
        }
    }
    if langs & LANG_GERMAN != 0 {
        for (stem, n) in [
            ("zweit", 2),
            ("dritt", 3),
            ("viert", 4),
            ("funft", 5),
            ("fuenft", 5),
            ("sechst", 6),
        ] {
            for ending in ["e", "en", "er", "es"] {
                words.insert(format!("{stem}{ending}"), n);
            }
        }
    }
    words
}

/// The table `build` makes for `langs`, built once for each set the parsers use (the recurrence
/// parser: all; the natural-language parser: Polish and English, or German and English).
fn per_languages<T>(
    cells: &'static [OnceLock<T>; 3],
    langs: Langs,
    build: fn(Langs) -> T,
) -> &'static T {
    let (i, set) = match langs {
        x if x == LANG_POLISH | LANG_ENGLISH => (0, x),
        x if x == LANG_GERMAN | LANG_ENGLISH => (1, x),
        _ => (2, ALL_LANGS),
    };
    cells[i].get_or_init(|| build(set))
}

/// The folded weekday forms (all cases, plurals, abbreviations) of `langs`.
pub fn weekday_words(langs: Langs) -> &'static HashMap<String, WeekdayWord> {
    static CELLS: [OnceLock<HashMap<String, WeekdayWord>>; 3] =
        [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    per_languages(&CELLS, langs, build_weekday_words)
}

/// The folded month forms of `langs`.
pub fn month_words(langs: Langs) -> &'static HashMap<String, MonthWord> {
    static CELLS: [OnceLock<HashMap<String, MonthWord>>; 3] =
        [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    per_languages(&CELLS, langs, build_month_words)
}

/// The folded cardinal number words: "dwa", "dwie", "trzy", "two", "zwei", … → value.
pub fn number_words(langs: Langs) -> &'static HashMap<String, i32> {
    static CELLS: [OnceLock<HashMap<String, i32>>; 3] =
        [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    per_languages(&CELLS, langs, build_number_words)
}

/// The folded ordinal words used for intervals: "drugi", "other", "second", "zweite", … → value.
pub fn ordinal_words(langs: Langs) -> &'static HashMap<String, i32> {
    static CELLS: [OnceLock<HashMap<String, i32>>; 3] =
        [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    per_languages(&CELLS, langs, build_ordinal_words)
}

pub fn lookup_weekday(folded: &str, langs: Langs) -> Option<WeekdayWord> {
    weekday_words(langs).get(folded).copied()
}

pub fn lookup_month(folded: &str, langs: Langs) -> Option<MonthWord> {
    month_words(langs).get(folded).copied()
}

/// Length in UTF-16 units, as the C++ sorts alternations.
fn utf16_len(s: &str) -> usize {
    s.chars().map(char::len_utf16).sum()
}

/// A regex alternation of folded phrases, longest first; a space inside a phrase matches any run
/// of whitespace (`\s+`).
pub fn phrase_alternation<S: AsRef<str>>(phrases: &[S]) -> String {
    let mut unique: Vec<&str> = phrases.iter().map(AsRef::as_ref).collect();
    unique.sort_by(|a, b| {
        utf16_len(b)
            .cmp(&utf16_len(a))
            .then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
    });
    unique.dedup();
    unique
        .iter()
        .map(|phrase| {
            phrase
                .split(' ')
                .filter(|w| !w.is_empty())
                .map(fancy_regex::escape)
                .collect::<Vec<_>>()
                .join(r"\s+")
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// Every run of whitespace collapsed into one space (no trimming): a matched phrase as a table
/// key ("w  ciagu" → "w ciagu").
pub fn collapse_spaces(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            if !in_space {
                out.push(' ');
            }
            in_space = true;
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

/// A word table of one kind of word per language (the C++'s `Vocab`): the value of every word,
/// and the languages that have it. A word added again takes the later value.
pub(crate) struct Vocab<T> {
    pub values: HashMap<&'static str, T>,
    langs: HashMap<&'static str, Langs>,
}

impl<T: Copy> Vocab<T> {
    pub fn new() -> Self {
        Vocab {
            values: HashMap::new(),
            langs: HashMap::new(),
        }
    }

    pub fn add(&mut self, lang: Langs, value: T, keys: &[&'static str]) {
        for k in keys {
            self.values.insert(k, value);
            *self.langs.entry(k).or_insert(0) |= lang;
        }
    }

    /// The words of `set` (for a pattern).
    pub fn keys(&self, set: Langs) -> Vec<&'static str> {
        self.langs
            .iter()
            .filter(|(_, l)| **l & set != 0)
            .map(|(k, _)| *k)
            .collect()
    }

    pub fn get(&self, key: &str) -> Option<T> {
        self.values.get(key).copied()
    }
}
