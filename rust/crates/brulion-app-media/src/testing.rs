//! In-memory test doubles for `brulion-app-media` host traits.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use brulion_ai::localfiles::{FileTransport, TransferId};

use crate::engine::{EngineEvent, MediaEngine, MediaInfo, MediaProber, SurfaceId};
use crate::host::{FileStat, MediaFs};
use crate::recorder::WavEncoder;

#[derive(Debug, Clone)]
struct MemoryFile {
    bytes: Vec<u8>,
    modified_ms: i64,
}

/// In-memory [`MediaFs`] for tests: stores files with modification timestamps and supports
/// simulating locked files (Windows open-file behavior) and write failures.
#[derive(Debug, Default)]
pub struct MemoryMediaFs {
    files: RefCell<HashMap<String, MemoryFile>>,
    dirs: RefCell<HashSet<String>>,
    locked: RefCell<HashSet<String>>,
    fail_writes: Cell<bool>,
}

impl MemoryMediaFs {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn add_file(&self, path: &str, bytes: &[u8], modified_ms: i64) {
        self.files.borrow_mut().insert(
            path.to_owned(),
            MemoryFile {
                bytes: bytes.to_vec(),
                modified_ms,
            },
        );
    }

    pub fn file_bytes(&self, path: &str) -> Option<Vec<u8>> {
        self.files.borrow().get(path).map(|f| f.bytes.clone())
    }

    pub fn lock_file(&self, path: &str) {
        self.locked.borrow_mut().insert(path.to_owned());
    }

    pub fn unlock_file(&self, path: &str) {
        self.locked.borrow_mut().remove(path);
    }

    pub fn set_fail_writes(&self, fail: bool) {
        self.fail_writes.set(fail);
    }

    pub fn file_count_in(&self, dir: &str) -> usize {
        self.list_files(dir).len()
    }
}

impl MediaFs for MemoryMediaFs {
    fn exists(&self, path: &str) -> bool {
        !path.is_empty()
            && (self.files.borrow().contains_key(path) || self.dirs.borrow().contains(path))
    }

    fn is_file(&self, path: &str) -> bool {
        !path.is_empty() && self.files.borrow().contains_key(path)
    }

    fn file_stat(&self, path: &str) -> Option<FileStat> {
        self.files.borrow().get(path).map(|f| FileStat {
            size: f.bytes.len() as u64,
            modified_ms: f.modified_ms,
        })
    }

    fn read_file(&self, path: &str) -> Result<Vec<u8>, String> {
        self.files
            .borrow()
            .get(path)
            .map(|f| f.bytes.clone())
            .ok_or_else(|| format!("no such file: {path}"))
    }

    fn create_dir_all(&self, path: &str) -> Result<(), String> {
        if self.fail_writes.get() {
            return Err("read-only filesystem".to_owned());
        }
        if !path.is_empty() {
            self.dirs.borrow_mut().insert(path.to_owned());
        }
        Ok(())
    }

    fn write_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        if self.fail_writes.get() {
            return Err("disk full".to_owned());
        }
        self.files.borrow_mut().insert(
            path.to_owned(),
            MemoryFile {
                bytes: bytes.to_vec(),
                modified_ms: 1_700_000_000_000,
            },
        );
        Ok(())
    }

    fn remove_file(&self, path: &str) -> Result<(), String> {
        if self.locked.borrow().contains(path) {
            return Err("file is in use".to_owned());
        }
        if self.files.borrow_mut().remove(path).is_some() {
            Ok(())
        } else {
            Err(format!("no such file: {path}"))
        }
    }

    fn list_files(&self, dir: &str) -> Vec<String> {
        let prefix = if dir.ends_with('/') {
            dir.to_owned()
        } else {
            format!("{dir}/")
        };
        let mut out: Vec<String> = self
            .files
            .borrow()
            .keys()
            .filter(|k| {
                k.strip_prefix(&prefix)
                    .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
            })
            .cloned()
            .collect();
        out.sort();
        out
    }
}

/// Shared observable state of [`FakeEngine`].
#[derive(Debug)]
pub struct FakeEngineState {
    pub available: bool,
    pub source: String,
    pub pos: i64,
    pub dur: i64,
    pub is_playing: bool,
    pub is_loading: bool,
    pub video: bool,
    pub rate_set: f64,
    pub volume_set: f64,
    pub muted_set: bool,
    pub output: Option<SurfaceId>,
    pub set_output_calls: usize,
    pub error: String,
    pub events: VecDeque<EngineEvent>,
}

impl Default for FakeEngineState {
    fn default() -> Self {
        Self {
            available: true,
            source: String::new(),
            pos: 0,
            dur: 60_000,
            is_playing: false,
            is_loading: false,
            video: false,
            rate_set: 1.0,
            volume_set: 1.0,
            muted_set: false,
            output: None,
            set_output_calls: 0,
            error: String::new(),
            events: VecDeque::new(),
        }
    }
}

impl FakeEngineState {
    pub fn advance(&mut self, ms: i64) {
        self.pos = ms;
        self.events.push_back(EngineEvent::PositionChanged);
    }

    pub fn finish(&mut self) {
        self.pos = self.dur;
        self.is_playing = false;
        self.events.push_back(EngineEvent::StateChanged);
        self.events.push_back(EngineEvent::Ended);
    }
}

/// Controllable fake [`MediaEngine`] (port of `tst_media_playback.cpp`'s `FakeEngine`).
#[derive(Debug, Clone)]
pub struct FakeEngine {
    state: Rc<RefCell<FakeEngineState>>,
}

impl FakeEngine {
    pub fn new() -> (Self, Rc<RefCell<FakeEngineState>>) {
        let state = Rc::new(RefCell::new(FakeEngineState::default()));
        (
            Self {
                state: Rc::clone(&state),
            },
            state,
        )
    }

    pub fn state(&self) -> Rc<RefCell<FakeEngineState>> {
        Rc::clone(&self.state)
    }
}

impl MediaEngine for FakeEngine {
    fn available(&self) -> bool {
        self.state.borrow().available
    }

    fn set_source(&mut self, url: &str) {
        let mut s = self.state.borrow_mut();
        s.source = url.to_owned();
        s.pos = 0;
        s.is_playing = false;
        s.events.push_back(EngineEvent::StateChanged);
    }

    fn play(&mut self) {
        let mut s = self.state.borrow_mut();
        s.is_playing = true;
        s.events.push_back(EngineEvent::StateChanged);
    }

    fn pause(&mut self) {
        let mut s = self.state.borrow_mut();
        s.is_playing = false;
        s.events.push_back(EngineEvent::StateChanged);
    }

    fn stop(&mut self) {
        let mut s = self.state.borrow_mut();
        s.is_playing = false;
        s.pos = 0;
        s.events.push_back(EngineEvent::StateChanged);
    }

    fn set_position(&mut self, ms: i64) {
        let mut s = self.state.borrow_mut();
        s.pos = ms;
        s.events.push_back(EngineEvent::PositionChanged);
    }

    fn position(&self) -> i64 {
        self.state.borrow().pos
    }

    fn duration(&self) -> i64 {
        let s = self.state.borrow();
        if s.source.is_empty() { -1 } else { s.dur }
    }

    fn playing(&self) -> bool {
        self.state.borrow().is_playing
    }

    fn loading(&self) -> bool {
        self.state.borrow().is_loading
    }

    fn has_video(&self) -> bool {
        self.state.borrow().video
    }

    fn set_rate(&mut self, rate: f64) {
        self.state.borrow_mut().rate_set = rate;
    }

    fn set_volume(&mut self, volume: f64) {
        self.state.borrow_mut().volume_set = volume;
    }

    fn set_muted(&mut self, muted: bool) {
        self.state.borrow_mut().muted_set = muted;
    }

    fn set_video_output(&mut self, output: Option<SurfaceId>) {
        let mut s = self.state.borrow_mut();
        s.output = output;
        s.set_output_calls += 1;
    }

    fn error(&self) -> String {
        self.state.borrow().error.clone()
    }

    fn take_events(&mut self) -> Vec<EngineEvent> {
        self.state.borrow_mut().events.drain(..).collect()
    }
}

/// Shared observable state of [`FakeProber`].
#[derive(Debug, Default)]
pub struct FakeProberState {
    pub asked: Vec<String>,
    pub answers: VecDeque<(String, MediaInfo)>,
}

impl FakeProberState {
    pub fn answer(&mut self, url: impl Into<String>, info: MediaInfo) {
        self.answers.push_back((url.into(), info));
    }
}

/// Controllable fake [`MediaProber`] (port of `tst_media_playback.cpp`'s `FakeProber`).
#[derive(Debug, Clone)]
pub struct FakeProber {
    state: Rc<RefCell<FakeProberState>>,
}

impl FakeProber {
    pub fn new() -> (Self, Rc<RefCell<FakeProberState>>) {
        let state = Rc::new(RefCell::new(FakeProberState::default()));
        (
            Self {
                state: Rc::clone(&state),
            },
            state,
        )
    }

    pub fn state(&self) -> Rc<RefCell<FakeProberState>> {
        Rc::clone(&self.state)
    }
}

impl MediaProber for FakeProber {
    fn probe(&mut self, url: &str) {
        self.state.borrow_mut().asked.push(url.to_owned());
    }

    fn take_probed(&mut self) -> Vec<(String, MediaInfo)> {
        self.state.borrow_mut().answers.drain(..).collect()
    }
}

/// Recording [`FileTransport`] double for [`crate::transcriber::Transcriber`] tests.
#[derive(Debug, Default)]
pub struct FakeFileTransport {
    next_id: Cell<u64>,
    requests: RefCell<Vec<(TransferId, String, u64)>>,
    aborted: RefCell<Vec<TransferId>>,
}

impl FakeFileTransport {
    pub fn new() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub fn requests(&self) -> Vec<(TransferId, String, u64)> {
        self.requests.borrow().clone()
    }

    pub fn aborted(&self) -> Vec<TransferId> {
        self.aborted.borrow().clone()
    }
}

impl FileTransport for FakeFileTransport {
    fn get(&self, url: &str, range_from: u64) -> TransferId {
        let id = TransferId(self.next_id.get() + 1);
        self.next_id.set(id.0);
        self.requests
            .borrow_mut()
            .push((id, url.to_owned(), range_from));
        id
    }

    fn abort(&self, id: TransferId) {
        self.aborted.borrow_mut().push(id);
    }
}

/// Recorded invocation of [`ScriptedWavEncoder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeRequest {
    pub wav: String,
    pub m4a: String,
}

/// Shared state for [`ScriptedWavEncoder`].
#[derive(Debug, Default)]
pub struct ScriptedWavEncoderState {
    pub requests: Vec<EncodeRequest>,
    pub write_bytes: Option<Vec<u8>>,
}

/// Test [`WavEncoder`] that records requested `(wav, m4a)` pairs and optionally writes fake M4A
/// bytes through [`MediaFs`].
pub struct ScriptedWavEncoder {
    fs: Rc<dyn MediaFs>,
    state: Rc<RefCell<ScriptedWavEncoderState>>,
}

impl std::fmt::Debug for ScriptedWavEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriptedWavEncoder")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

impl ScriptedWavEncoder {
    pub fn new(
        fs: Rc<dyn MediaFs>,
        write_bytes: Option<Vec<u8>>,
    ) -> (Self, Rc<RefCell<ScriptedWavEncoderState>>) {
        let state = Rc::new(RefCell::new(ScriptedWavEncoderState {
            requests: Vec::new(),
            write_bytes,
        }));
        (
            Self {
                fs,
                state: Rc::clone(&state),
            },
            state,
        )
    }
}

impl WavEncoder for ScriptedWavEncoder {
    fn start_encode(&mut self, wav_path: &str, m4a_path: &str) {
        let mut s = self.state.borrow_mut();
        s.requests.push(EncodeRequest {
            wav: wav_path.to_owned(),
            m4a: m4a_path.to_owned(),
        });
        if let Some(bytes) = &s.write_bytes {
            let _ = self.fs.write_file(m4a_path, bytes);
        }
    }
}
