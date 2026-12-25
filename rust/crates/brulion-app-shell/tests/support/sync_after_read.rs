//! A sync that writes while the notebook does.

use std::io::Read;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_vault::{CreateError, FsWriter, MemFs, Meta, Replaced, VaultFs};

/// What the other program does.
type Act = Box<dyn FnMut(&MemFs) + Send>;

/// [`MemFs`] where another program (a sync) comes in right after the notebook has read a file:
/// between the read of a note and its write.
pub struct SyncAfterRead {
    fs: MemFs,
    /// The file, how many reads of it are followed by the act, and the act.
    pending: Mutex<Option<(String, usize, Act)>>,
    questions: AtomicUsize,
}

impl SyncAfterRead {
    pub fn new(fs: MemFs) -> Self {
        let pending = Mutex::new(None);
        let questions = AtomicUsize::new(0);
        Self {
            fs,
            pending,
            questions,
        }
    }

    /// How often the notebook asked the disk what is at a path, or in a folder, since the last time
    /// this was asked.
    #[allow(dead_code)] // (Not every file of tests that includes this one asks.)
    pub fn questions(&self) -> usize {
        self.questions.swap(0, Ordering::Relaxed)
    }

    /// `act` comes after each of the next `times` reads of `path`.
    pub fn after_reads(&self, path: &str, times: usize, act: impl FnMut(&MemFs) + Send + 'static) {
        *self.pending.lock().unwrap() = Some((path.to_owned(), times, Box::new(act)));
    }

    /// The other program was there as often as it was asked to.
    pub fn is_done(&self) -> bool {
        self.pending.lock().unwrap().is_none()
    }
}

impl VaultFs for SyncAfterRead {
    fn metadata(&self, path: &str) -> Option<Meta> {
        self.questions.fetch_add(1, Ordering::Relaxed);
        self.fs.metadata(path)
    }
    fn canonical_path(&self, path: &str) -> Option<String> {
        self.fs.canonical_path(path)
    }
    fn read_dir(&self, path: &str) -> Result<Vec<String>, String> {
        self.questions.fetch_add(1, Ordering::Relaxed);
        self.fs.read_dir(path)
    }
    fn read(&self, path: &str, limit: u64) -> Result<Option<Vec<u8>>, String> {
        let read = self.fs.read(path, limit);
        let mut pending = self.pending.lock().unwrap();
        if let Some((file, times, act)) = pending.as_mut()
            && file == path
        {
            act(&self.fs);
            *times -= 1;
            if *times == 0 {
                *pending = None;
            }
        }
        read
    }
    fn open_read(&self, path: &str) -> Result<Box<dyn Read + Send>, String> {
        self.fs.open_read(path)
    }
    fn create_new(&self, path: &str) -> Result<Box<dyn FsWriter>, CreateError> {
        self.fs.create_new(path)
    }
    fn create_truncate(&self, path: &str) -> Result<Box<dyn FsWriter>, String> {
        self.fs.create_truncate(path)
    }
    fn sync_file(&self, path: &str) -> Result<(), String> {
        self.fs.sync_file(path)
    }
    fn copy_permissions(&self, from: &str, to: &str) {
        self.fs.copy_permissions(from, to);
    }
    fn rename(&self, from: &str, to: &str) -> bool {
        self.fs.rename(from, to)
    }
    fn replace(&self, from: &str, to: &str) -> Replaced {
        self.fs.replace(from, to)
    }
    fn remove_file(&self, path: &str) -> bool {
        self.fs.remove_file(path)
    }
    fn remove_dir(&self, path: &str) -> bool {
        self.fs.remove_dir(path)
    }
    fn remove_dir_all(&self, path: &str) -> bool {
        self.fs.remove_dir_all(path)
    }
    fn create_dir(&self, path: &str) -> bool {
        self.fs.create_dir(path)
    }
    fn create_dir_all(&self, path: &str) -> bool {
        self.fs.create_dir_all(path)
    }
    fn storage_id(&self, path: &str) -> String {
        self.fs.storage_id(path)
    }
    fn syncs(&self) -> bool {
        self.fs.syncs()
    }
    fn monotonic_ns(&self) -> u64 {
        self.fs.monotonic_ns()
    }
    fn sleep_ms(&self, ms: u64) {
        self.fs.sleep_ms(ms);
    }
}
