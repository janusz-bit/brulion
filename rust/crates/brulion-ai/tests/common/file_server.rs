//! A model's file server in memory (`fileserver.h`): what [`brulion_ai::localfiles`] asks of the
//! network, answered in pieces the test says when to deliver — files by path, ranges, a connection
//! that breaks after so many bytes, an unknown address.

use brulion_ai::localfiles::{FileTransport, LocalModelFiles, TransferId};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};

/// The pieces the body comes in.
const CHUNK: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub path: String,
    /// The Range header as sent ("bytes=100000-"; "": none).
    pub range: String,
}

#[derive(Debug)]
struct Active {
    id: TransferId,
    status: u16,
    body: Vec<u8>,
    sent: usize,
}

#[derive(Debug, Default)]
pub struct FileServer {
    pub files: RefCell<HashMap<String, Vec<u8>>>,
    /// Does it answer a Range with 206 (false: with the whole file)?
    pub ranges: Cell<bool>,
    /// The connection breaks after so many bytes of an answer's body (-1: never).
    pub break_after: Cell<i64>,
    pub requests: RefCell<Vec<Request>>,
    next: Cell<u64>,
    queue: RefCell<VecDeque<(TransferId, String, u64)>>,
    active: RefCell<Option<Active>>,
}

impl FileServer {
    pub fn new() -> Self {
        Self {
            ranges: Cell::new(true),
            break_after: Cell::new(-1),
            next: Cell::new(1),
            ..Self::default()
        }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://fake.test{path}")
    }

    pub fn insert(&self, path: &str, bytes: &[u8]) {
        self.files.borrow_mut().insert(path.into(), bytes.to_vec());
    }

    pub fn remove(&self, path: &str) {
        self.files.borrow_mut().remove(path);
    }

    /// Delivers up to `max_chunks` pieces (answering a request on the way) to `files`; returns how
    /// many it delivered.
    pub fn pump(&self, files: &mut LocalModelFiles, max_chunks: usize) -> usize {
        let mut delivered = 0;
        while delivered < max_chunks {
            if self.active.borrow().is_none() {
                let Some((id, url, from)) = self.queue.borrow_mut().pop_front() else {
                    break;
                };
                let Some(path) = url.strip_prefix("http://fake.test") else {
                    files.on_finished(id, 0, Some("Connection refused"));
                    delivered += 1;
                    continue;
                };
                let found = self.files.borrow().get(path).cloned();
                let Some(data) = found else {
                    files.on_finished(id, 404, None);
                    delivered += 1;
                    continue;
                };
                let (status, body) = if from > 0 && self.ranges.get() {
                    (206, data[from as usize..].to_vec())
                } else {
                    (200, data)
                };
                *self.active.borrow_mut() = Some(Active {
                    id,
                    status,
                    body,
                    sent: 0,
                });
            }
            // One piece (or the end of the answer).
            let (id, status, piece, ended, broke) = {
                let mut active = self.active.borrow_mut();
                let Some(a) = active.as_mut() else {
                    continue;
                };
                let mut end = (a.sent + CHUNK).min(a.body.len());
                let mut broke = false;
                let limit = self.break_after.get();
                if limit >= 0 && end as i64 >= limit {
                    end = limit as usize;
                    broke = true;
                }
                let piece = a.body[a.sent..end.max(a.sent)].to_vec();
                a.sent = end.max(a.sent);
                (a.id, a.status, piece, a.sent >= a.body.len(), broke)
            };
            if !piece.is_empty() {
                files.on_data(id, status, &piece);
                delivered += 1;
            }
            // (The download may have stopped the transfer: `abort` cleared it.)
            let still = self.active.borrow().as_ref().is_some_and(|a| a.id == id);
            if !still {
                continue;
            }
            if broke {
                *self.active.borrow_mut() = None;
                files.on_finished(id, status, Some("the connection was closed"));
            } else if ended {
                *self.active.borrow_mut() = None;
                files.on_finished(id, status, None);
            }
        }
        delivered
    }
}

impl FileTransport for FileServer {
    fn get(&self, url: &str, range_from: u64) -> TransferId {
        let id = TransferId(self.next.get());
        self.next.set(self.next.get() + 1);
        let path = url.strip_prefix("http://fake.test").unwrap_or(url);
        self.requests.borrow_mut().push(Request {
            path: path.into(),
            range: if range_from > 0 {
                format!("bytes={range_from}-")
            } else {
                String::new()
            },
        });
        self.queue
            .borrow_mut()
            .push_back((id, url.into(), range_from));
        id
    }

    fn abort(&self, id: TransferId) {
        self.queue
            .borrow_mut()
            .retain(|(queued, _, _)| *queued != id);
        let mut active = self.active.borrow_mut();
        if active.as_ref().is_some_and(|a| a.id == id) {
            *active = None;
        }
    }
}
