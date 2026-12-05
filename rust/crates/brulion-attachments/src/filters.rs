//! The whole-notebook search field's filters (`searchfilters.h`): words `in:value` (also `type:`,
//! the Polish `w:` / `typ:`; values in English or Polish, case and diacritics optional) narrow the
//! results to kinds of files; the other words are searched.

/// What the filters let through, as bits (`Scopes`).
pub type Scopes = u8;

pub const SCOPE_PAGES: Scopes = 1;
pub const SCOPE_JOURNALS: Scopes = 2;
pub const SCOPE_PDF: Scopes = 4;
pub const SCOPE_PICTURES: Scopes = 8;
pub const SCOPE_DOCUMENTS: Scopes = 16;
pub const ALL_SCOPES: Scopes = 31;
pub const NOTE_SCOPES: Scopes = SCOPE_PAGES | SCOPE_JOURNALS;
pub const ATTACHMENT_SCOPES: Scopes = SCOPE_PDF | SCOPE_PICTURES | SCOPE_DOCUMENTS;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchFilters {
    /// The query without its filters (the other words in their order, single spaces).
    pub text: String,
    pub scopes: Scopes,
    /// At least one filter was written.
    pub filtered: bool,
}

const VALUES: [(&str, Scopes); 36] = [
    ("notes", NOTE_SCOPES),
    ("note", NOTE_SCOPES),
    ("notatki", NOTE_SCOPES),
    ("notatka", NOTE_SCOPES),
    ("pages", SCOPE_PAGES),
    ("page", SCOPE_PAGES),
    ("strony", SCOPE_PAGES),
    ("strona", SCOPE_PAGES),
    ("journals", SCOPE_JOURNALS),
    ("journal", SCOPE_JOURNALS),
    ("dziennik", SCOPE_JOURNALS),
    ("dzienniki", SCOPE_JOURNALS),
    ("attachments", ATTACHMENT_SCOPES),
    ("attachment", ATTACHMENT_SCOPES),
    ("files", ATTACHMENT_SCOPES),
    ("file", ATTACHMENT_SCOPES),
    ("zalaczniki", ATTACHMENT_SCOPES),
    ("zalacznik", ATTACHMENT_SCOPES),
    ("pliki", ATTACHMENT_SCOPES),
    ("plik", ATTACHMENT_SCOPES),
    ("pdf", SCOPE_PDF),
    ("pdfs", SCOPE_PDF),
    ("pictures", SCOPE_PICTURES),
    ("picture", SCOPE_PICTURES),
    ("images", SCOPE_PICTURES),
    ("image", SCOPE_PICTURES),
    ("photos", SCOPE_PICTURES),
    ("obrazy", SCOPE_PICTURES),
    ("obraz", SCOPE_PICTURES),
    ("zdjecia", SCOPE_PICTURES),
    ("documents", SCOPE_DOCUMENTS),
    ("document", SCOPE_DOCUMENTS),
    ("docs", SCOPE_DOCUMENTS),
    ("doc", SCOPE_DOCUMENTS),
    ("dokumenty", SCOPE_DOCUMENTS),
    ("dokument", SCOPE_DOCUMENTS),
];

fn filter_of(word: &str) -> Option<Scopes> {
    let colon = word.find(':')?;
    if colon == 0 || colon == word.len() - 1 {
        return None;
    }
    let key = brulion_text::fold_key(&word[..colon]);
    if !matches!(key.as_str(), "in" | "type" | "w" | "typ") {
        return None;
    }
    let value = brulion_text::fold_key(&word[colon + 1..]);
    if value == "zdjecie" {
        return Some(SCOPE_PICTURES);
    }
    VALUES.iter().find(|(n, _)| *n == value).map(|(_, s)| *s)
}

pub fn parse_search_filters(query: &str) -> SearchFilters {
    let mut named = 0;
    let mut filtered = false;
    let mut words = Vec::new();
    for word in query.split(' ').filter(|w| !w.is_empty()) {
        let trimmed = word.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(scopes) = filter_of(trimmed) {
            named |= scopes;
            filtered = true;
            continue;
        }
        words.push(trimmed);
    }
    SearchFilters {
        text: words.join(" "),
        scopes: if filtered { named } else { ALL_SCOPES },
        filtered,
    }
}
