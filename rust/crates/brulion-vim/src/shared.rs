//! What all engines share (Vim's registers and its last search, char search and change are
//! global): one per app.

use std::collections::HashMap;
use std::fmt;

use crate::Register;
use crate::keys::{Key, key, keys_from_notation, keys_to_notation};

/// The last change (the dot repeat): its keys and the text its insert typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Change {
    /// The command's keys (tokens), without the count ("dw", "ci(", "x", "o").
    pub keys: String,
    /// 0: none.
    pub count: usize,
    /// The register given.
    pub reg: Option<char>,
    /// What the insert mode typed ("" none).
    pub inserted: String,
    pub inserts_text: bool,
    // A visual operator: the size of the selection it worked on.
    pub visual: bool,
    pub visual_lines: bool,
    /// `visual_column_span`: the block's width - 1 (`None`: to the lines' end).
    pub visual_block: bool,
    /// Lines - 1.
    pub visual_line_span: usize,
    /// On one line: characters - 1; else the last line's end column (in UTF-16 units, as the
    /// wanted column is kept); a block: its width - 1, `None` to the lines' end.
    pub visual_column_span: Option<usize>,
}

/// Reads the system clipboard's text.
pub type ClipboardReader = Box<dyn Fn() -> String>;
/// Writes the system clipboard's text.
pub type ClipboardWriter = Box<dyn FnMut(&str)>;

/// Registers, the last search, the last change and the histories: app-wide.
pub struct Shared {
    /// The system clipboard ("+ and "*): returns its text; without these they are ordinary
    /// registers.
    pub read_clipboard: Option<ClipboardReader>,
    pub write_clipboard: Option<ClipboardWriter>,

    /// A pattern ([`crate::Pattern`]), the "/ register: `*`'s is `\<word\>`.
    pub last_search: String,
    pub last_search_forward: bool,
    /// :s's text and replacement (:s and & without them).
    pub last_substitute: String,
    pub last_replacement: String,
    /// The last :s's flags (:&& and :s/…/…/& keep them).
    pub last_substitute_flags: String,
    /// The ". register.
    pub last_inserted: String,
    /// @@: the register @ ran last.
    pub last_macro: Option<char>,
    /// The ": register.
    pub last_command: String,
    pub search_history: Vec<String>,
    pub command_history: Vec<String>,
    /// The last f F t T and its character (; ,).
    pub last_find: Option<char>,
    pub last_find_char: String,
    pub last_change: Change,

    registers: HashMap<char, Register>,
    macros: HashMap<char, Vec<Key>>,
}

impl fmt::Debug for Shared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shared")
            .field("last_search", &self.last_search)
            .field("last_change", &self.last_change)
            .field("registers", &self.registers)
            .finish_non_exhaustive()
    }
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            read_clipboard: None,
            write_clipboard: None,
            last_search: String::new(),
            last_search_forward: true,
            last_substitute: String::new(),
            last_replacement: String::new(),
            last_substitute_flags: String::new(),
            last_inserted: String::new(),
            last_macro: None,
            last_command: String::new(),
            search_history: Vec::new(),
            command_history: Vec::new(),
            last_find: None,
            last_find_char: String::new(),
            last_change: Change::default(),
            registers: HashMap::new(),
            macros: HashMap::new(),
        }
    }
}

impl Shared {
    pub fn new() -> Self {
        Self::default()
    }

    /// A register that can be read and written ('"', 0-9, a-z, A-Z, -, +, *, _), or read (. / :).
    pub fn is_register(name: char) -> bool {
        Self::is_writable(name) || name == '.' || name == '/' || name == ':'
    }

    pub fn is_writable(name: char) -> bool {
        name == '"'
            || name.is_ascii_alphanumeric()
            || name == '-'
            || name == '+'
            || name == '*'
            || name == '_'
    }

    /// Register `name` (`None` or '"': the unnamed one).
    pub fn get(&self, name: Option<char>) -> Register {
        let name = name.unwrap_or('"').to_ascii_lowercase();
        match name {
            '.' => {
                return Register {
                    text: self.last_inserted.clone(),
                    ..Register::default()
                };
            }
            '/' => {
                return Register {
                    text: self.last_search.clone(),
                    ..Register::default()
                };
            }
            ':' => {
                return Register {
                    text: self.last_command.clone(),
                    ..Register::default()
                };
            }
            '_' => return Register::default(),
            '+' | '*' => {
                if let Some(read) = &self.read_clipboard {
                    let mut text = read();
                    let mut r = Register::default();
                    if text.ends_with('\n') {
                        text.pop();
                        if text.ends_with('\r') {
                            text.pop();
                        }
                        r.linewise = true;
                        r.blocks = text.clone();
                    }
                    r.text = text.replace("\r\n", "\n");
                    r.blocks = r.blocks.replace("\r\n", "\n");
                    return r;
                }
            }
            _ => {}
        }
        self.registers.get(&name).cloned().unwrap_or_default()
    }

    fn store(&mut self, name: char, reg: &Register) {
        if name == '_' {
            return;
        }
        if name.is_ascii_uppercase() {
            let lower = name.to_ascii_lowercase();
            let mut r = self.registers.get(&lower).cloned().unwrap_or_default();
            if r.is_empty() {
                r = reg.clone();
            } else if r.linewise || reg.linewise {
                r.text = format!("{}\n{}", r.text, reg.text);
                // (As the C++: a register without blocks gives its text joined already — the
                // appended lines' text comes twice, before their blocks.)
                r.blocks = if r.blocks.is_empty() && reg.blocks.is_empty() {
                    String::new()
                } else {
                    format!(
                        "{}\n{}",
                        if r.blocks.is_empty() {
                            &r.text
                        } else {
                            &r.blocks
                        },
                        if reg.blocks.is_empty() {
                            &reg.text
                        } else {
                            &reg.blocks
                        }
                    )
                };
                r.linewise = true;
            } else {
                r.text.push_str(&reg.text);
            }
            self.registers.insert(lower, r);
            return;
        }
        if (name == '+' || name == '*')
            && let Some(write) = &mut self.write_clipboard
        {
            if reg.linewise {
                let body = if reg.blocks.is_empty() {
                    &reg.text
                } else {
                    &reg.blocks
                };
                write(&format!("{body}\n"));
            } else {
                write(&reg.text);
            }
        }
        self.registers.insert(name, reg.clone());
    }

    /// A yank into `name` (`None` / '"': none given) — "0 and the unnamed register.
    pub fn yanked(&mut self, name: Option<char>, reg: &Register) {
        match name {
            Some('_') => {}
            None | Some('"') => {
                self.registers.insert('0', reg.clone());
                self.registers.insert('"', reg.clone());
            }
            Some(name) => {
                self.store(name, reg);
                let unnamed = if name.is_ascii_uppercase() {
                    self.registers
                        .get(&name.to_ascii_lowercase())
                        .cloned()
                        .unwrap_or_default()
                } else {
                    reg.clone()
                };
                self.registers.insert('"', unnamed);
            }
        }
    }

    /// A delete or a change into `name` — the unnamed register and "1 (shifting "1-"8 to "2-"9)
    /// or, for less than a line, "-.
    pub fn deleted(&mut self, name: Option<char>, reg: &Register) {
        match name {
            Some('_') => {}
            None | Some('"') => {
                if reg.linewise || reg.text.contains('\n') {
                    for d in (b'2'..=b'9').rev() {
                        let previous = self
                            .registers
                            .get(&char::from(d - 1))
                            .cloned()
                            .unwrap_or_default();
                        self.registers.insert(char::from(d), previous);
                    }
                    self.registers.insert('1', reg.clone());
                } else {
                    self.registers.insert('-', reg.clone());
                }
                self.registers.insert('"', reg.clone());
            }
            Some(name) => {
                self.store(name, reg);
                let unnamed = if name.is_ascii_uppercase() {
                    self.registers
                        .get(&name.to_ascii_lowercase())
                        .cloned()
                        .unwrap_or_default()
                } else {
                    reg.clone()
                };
                self.registers.insert('"', unnamed);
            }
        }
    }

    /// A macro recorded with q into `name` (A-Z append): its keys, and their notation as the
    /// register's text (so "ap shows it and a yanked text can be run too).
    pub fn recorded(&mut self, name: char, keys: &[Key]) {
        if !name.is_ascii_alphanumeric() {
            return;
        }
        let target = name.to_ascii_lowercase();
        let mut all = if name.is_ascii_uppercase() {
            self.macro_keys(target)
        } else {
            Vec::new()
        };
        all.extend_from_slice(keys);
        let text = keys_to_notation(&all);
        self.macros.insert(target, all);
        self.registers.insert(
            target,
            Register {
                text,
                ..Register::default()
            },
        );
    }

    /// What @`name` runs: the recorded keys while the register still holds their notation, else
    /// the register's text as keys (a linewise one ends with Enter).
    pub fn macro_keys(&self, name: char) -> Vec<Key> {
        let name = name.to_ascii_lowercase();
        let r = self.get(Some(name));
        if r.is_empty() {
            return Vec::new();
        }
        if let Some(keys) = self.macros.get(&name)
            && keys_to_notation(keys) == r.text
        {
            return keys.clone();
        }
        let mut keys = Vec::new();
        let parts: Vec<&str> = r.text.split('\n').collect();
        for (i, part) in parts.iter().enumerate() {
            keys.extend(keys_from_notation(part));
            if i + 1 < parts.len() || r.linewise {
                keys.push(Key::special(key::RETURN, 0));
            }
        }
        keys
    }
}
