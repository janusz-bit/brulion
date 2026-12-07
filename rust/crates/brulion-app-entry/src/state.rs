//! Saved journal view state serialization, parsing, and deferred restoration
//! (`src/app/entry/appentry.cpp`: `stateText`, `placeOf`, `restoreWhenListed`).

use brulion_qtjson::{JsonFormat, Object, Value, parse, qt_double, to_json};

/// The journal's scroll position persisted across process restarts (e.g. Android's
/// `onSaveInstanceState`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JournalViewState {
    /// ISO date (`"yyyy-MM-dd"`) at the top of the viewport, or empty at the stream's start.
    pub date: String,
    /// Vertical pixel offset into the day.
    pub offset: f32,
    /// Top visible block index within the day, or `None` (C++ `-1`) when unknown / pre-block state.
    pub block: Option<i32>,
    /// Vertical pixel offset into `block`.
    pub into_block: f32,
}

/// Serializes `place` to compact Qt JSON byte-for-byte as `stateText` in `appentry.cpp`:
/// `{"date":"...","offset":...,"view":"journal"}` (with `"block"` and `"into"` included when
/// `place.block` is `Some(b)` with `b >= 0`).
pub fn encode_saved_state(place: &JournalViewState) -> String {
    let mut o = Object::new();
    o.insert("view", "journal");
    o.insert("date", place.date.clone());
    o.insert("offset", qt_double(f64::from(place.offset)));
    if let Some(block) = place.block
        && block >= 0
    {
        o.insert("block", block);
        o.insert("into", qt_double(f64::from(place.into_block)));
    }
    to_json(&Value::Object(o), JsonFormat::Compact)
}

/// Parses a saved-state JSON string (`appentry.cpp:placeOf`).
/// Returns `None` for malformed JSON, non-object JSON, another view (not `"journal"`), or an
/// empty/missing `"date"`.
pub fn decode_saved_state(saved: &str) -> Option<JournalViewState> {
    let val = parse(saved.as_bytes()).ok()?;
    let o = val.as_object()?;
    if o.value("view").as_str() != Some("journal") {
        return None;
    }
    let date = o.value("date").as_str().filter(|d| !d.is_empty())?;
    let offset = o.value("offset").to_double() as f32;
    let block = if o.contains_key("block") {
        let b = o.value("block").to_int();
        (b >= 0).then_some(b)
    } else {
        None
    };
    let into_block = o.value("into").to_double() as f32;
    Some(JournalViewState {
        date: date.to_owned(),
        offset,
        block,
        into_block,
    })
}

/// Deferred journal scroll-position restorer (`appentry.cpp:restoreWhenListed`):
/// restores the saved place once its day appears in the days model — unless the user already
/// scrolled away from the stream's start (`!current_view_date.is_empty()`), in which case the
/// user's position wins and restoration is cancelled permanently.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PendingRestore {
    target: Option<JournalViewState>,
}

impl PendingRestore {
    /// Creates a [`PendingRestore`] from raw saved-state JSON (empty or unusable JSON leaves
    /// nothing pending).
    pub fn from_saved_json(saved: &str) -> Self {
        Self {
            target: decode_saved_state(saved),
        }
    }

    /// Creates a [`PendingRestore`] directly from an optional [`JournalViewState`].
    pub fn new(target: Option<JournalViewState>) -> Self {
        Self { target }
    }

    /// True while a saved place is still waiting to be restored.
    pub fn is_pending(&self) -> bool {
        self.target.is_some()
    }

    /// Attempts to settle the pending restore given the journal's current top date (empty when
    /// still at the stream's start) and a predicate checking whether a date is currently listed.
    ///
    /// Returns `Some(state)` once when the target date is listed and the user has not moved yet;
    /// returns `None` otherwise. Once settled (either restored or superseded by user scroll),
    /// [`Self::is_pending`] becomes `false` and later calls always return `None`.
    pub fn try_restore(
        &mut self,
        current_view_date: &str,
        has_date: impl FnOnce(&str) -> bool,
    ) -> Option<JournalViewState> {
        let target = self.target.as_ref()?;
        if !current_view_date.is_empty() {
            self.target = None;
            return None;
        }
        if has_date(&target.date) {
            return self.target.take();
        }
        None
    }
}
