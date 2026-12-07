//! In-memory test doubles for `brulion-app-ai-devices` controllers and integration tests.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use brulion_acp::HostProject;
use brulion_ai::localfiles::{FileTransport, TransferId};
use brulion_ai::localfmt::{Piece, Prompt};
use brulion_ai::localrunner::{
    LocalRunner, Options as LocalRunnerOptions, Params, RunResult, Status,
};
use brulion_host::{
    Http, HttpCallback, HttpError, HttpRequest, HttpResponse, HttpResult, RequestId,
};
use brulion_qt::HostAddress;
use brulion_qtjson::{JsonFormat, Object, Value, to_json};
use brulion_semantic::calibration::Vector;
use brulion_semantic::runner::SemanticRunner;
use brulion_tailscale::Status as TailscaleStatus;

use crate::agentshare::{AgentShareHost, ServerLaunch, ServerState, TailscaleCallback};
use crate::types::{AgentConfig, AgentsSource};

/// Pending HTTP request held by [`ManualHttp`] until a test answers it.
pub struct PendingHttp {
    pub id: RequestId,
    pub request: HttpRequest,
    done: HttpCallback,
}

impl std::fmt::Debug for PendingHttp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingHttp")
            .field("id", &self.id)
            .field("method", &self.request.method)
            .field("url", &self.request.url)
            .finish()
    }
}

impl PendingHttp {
    pub fn reply(self, result: HttpResult) {
        (self.done)(result);
    }

    pub fn reply_json(self, status: u16, body: &Object) {
        let json = to_json(&Value::Object(body.clone()), JsonFormat::Compact);
        self.reply(Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body: json.into_bytes(),
        }));
    }

    pub fn reply_error(self, status: u16, code: &str, message: &str) {
        let mut err = Object::new();
        err.insert("code", code);
        err.insert("message", message);
        let mut body = Object::new();
        body.insert("error", err);
        self.reply_json(status, &body);
    }

    pub fn reply_network_error(self, why: &str) {
        self.reply(Err(HttpError::Network(why.to_owned())));
    }
}

/// Queue-based [`Http`] double letting tests inspect and answer individual requests in any order
/// (matching C++ `FakeHost`).
#[derive(Debug, Default)]
pub struct ManualHttp {
    pending: RefCell<VecDeque<PendingHttp>>,
    sent: RefCell<Vec<HttpRequest>>,
    next: AtomicU64,
}

impl ManualHttp {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.borrow().len()
    }

    pub fn sent(&self) -> Vec<HttpRequest> {
        self.sent.borrow().clone()
    }

    pub fn take_first(&self) -> Option<PendingHttp> {
        self.pending.borrow_mut().pop_front()
    }

    /// Takes the first pending request whose URL contains `needle`.
    pub fn take_matching(&self, needle: &str) -> Option<PendingHttp> {
        let mut q = self.pending.borrow_mut();
        let pos = q.iter().position(|p| p.request.url.contains(needle))?;
        q.remove(pos)
    }

    /// Takes the first pending request matching HTTP `method` and URL substring `needle`.
    pub fn take_method_matching(&self, method: &str, needle: &str) -> Option<PendingHttp> {
        let mut q = self.pending.borrow_mut();
        let pos = q
            .iter()
            .position(|p| p.request.method == method && p.request.url.contains(needle))?;
        q.remove(pos)
    }
}

impl Http for ManualHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = RequestId(self.next.fetch_add(1, Ordering::SeqCst) + 1);
        self.sent.borrow_mut().push(request.clone());
        self.pending
            .borrow_mut()
            .push_back(PendingHttp { id, request, done });
        id
    }

    fn cancel(&self, id: RequestId) {
        let found = {
            let mut q = self.pending.borrow_mut();
            q.iter()
                .position(|p| p.id == id)
                .and_then(|pos| q.remove(pos))
        };
        if let Some(item) = found {
            item.reply(Err(HttpError::Cancelled));
        }
    }
}

/// In-memory [`AgentsSource`] test double.
#[derive(Debug, Default)]
pub struct FakeAgentsSource {
    agents: RefCell<Vec<AgentConfig>>,
    programs: RefCell<HashMap<String, String>>,
    available: RefCell<bool>,
}

impl FakeAgentsSource {
    pub fn new(agents: Vec<AgentConfig>) -> Self {
        Self {
            agents: RefCell::new(agents),
            programs: RefCell::new(HashMap::new()),
            available: RefCell::new(true),
        }
    }

    pub fn set_agents(&self, agents: Vec<AgentConfig>) {
        *self.agents.borrow_mut() = agents;
    }

    pub fn set_program_name(&self, id: &str, name: &str) {
        self.programs
            .borrow_mut()
            .insert(id.to_owned(), name.to_owned());
    }

    pub fn set_available(&self, available: bool) {
        *self.available.borrow_mut() = available;
    }
}

impl AgentsSource for FakeAgentsSource {
    fn agents(&self) -> Vec<AgentConfig> {
        self.agents.borrow().clone()
    }

    fn program_name(&self, id: &str) -> String {
        self.programs.borrow().get(id).cloned().unwrap_or_default()
    }

    fn available(&self) -> bool {
        *self.available.borrow()
    }
}

/// Recording [`FileTransport`] test double for [`crate::localai::LocalAi`] and
/// [`crate::semanticsearch::SemanticSearch`].
#[derive(Debug, Default)]
pub struct FakeFileTransport {
    requests: RefCell<Vec<(TransferId, String, u64)>>,
    aborted: RefCell<Vec<TransferId>>,
    next: AtomicU64,
}

impl FakeFileTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn requests(&self) -> Vec<(TransferId, String, u64)> {
        self.requests.borrow().clone()
    }

    pub fn last_id(&self) -> Option<TransferId> {
        self.requests.borrow().last().map(|(id, _, _)| *id)
    }

    pub fn aborted(&self) -> Vec<TransferId> {
        self.aborted.borrow().clone()
    }
}

impl FileTransport for FakeFileTransport {
    fn get(&self, url: &str, range_from: u64) -> TransferId {
        let id = TransferId(self.next.fetch_add(1, Ordering::SeqCst) + 1);
        self.requests
            .borrow_mut()
            .push((id, url.to_owned(), range_from));
        id
    }

    fn abort(&self, id: TransferId) {
        self.aborted.borrow_mut().push(id);
    }
}

/// In-memory [`LocalRunner`] test double returning canned pieces.
#[derive(Debug)]
pub struct FakeLocalRunner {
    pub context_tokens: i32,
    pub sees: bool,
    pub reply_text: String,
    pub stream_chunks: Vec<String>,
    pub generated_prompts: Arc<Mutex<Vec<Prompt>>>,
    pub dropped: Option<Arc<AtomicBool>>,
}

impl FakeLocalRunner {
    pub fn new(reply_text: impl Into<String>, sees: bool) -> Self {
        Self {
            context_tokens: 4096,
            sees,
            reply_text: reply_text.into(),
            stream_chunks: Vec::new(),
            generated_prompts: Arc::new(Mutex::new(Vec::new())),
            dropped: None,
        }
    }
}

impl Drop for FakeLocalRunner {
    fn drop(&mut self) {
        if let Some(flag) = &self.dropped {
            flag.store(true, Ordering::SeqCst);
        }
    }
}

impl LocalRunner for FakeLocalRunner {
    fn context_tokens(&self) -> i32 {
        self.context_tokens
    }

    fn sees(&self) -> bool {
        self.sees
    }

    fn device(&self) -> String {
        "fake-cpu".to_owned()
    }

    fn generate(&mut self, prompt: &Prompt, mut params: Params) -> RunResult {
        self.generated_prompts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(prompt.clone());
        if params
            .cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::SeqCst))
        {
            return RunResult {
                status: Status::Cancelled,
                ..RunResult::default()
            };
        }
        let mut pieces = Vec::new();
        if self.stream_chunks.is_empty() {
            pieces.push(Piece {
                text: self.reply_text.clone(),
                special: false,
                image: Vec::new(),
                loose: false,
            });
            if let Some(cb) = params.written.as_mut() {
                cb(&pieces, 1, 1);
            }
        } else {
            for (i, chunk) in self.stream_chunks.iter().enumerate() {
                if params
                    .cancel
                    .as_ref()
                    .is_some_and(|c| c.load(Ordering::SeqCst))
                {
                    return RunResult {
                        status: Status::Cancelled,
                        ..RunResult::default()
                    };
                }
                pieces.push(Piece {
                    text: chunk.clone(),
                    special: false,
                    image: Vec::new(),
                    loose: false,
                });
                if let Some(cb) = params.written.as_mut() {
                    cb(&pieces, (i + 1) as i32, 1);
                }
            }
        }
        RunResult {
            status: Status::Ok,
            pieces,
            complete: true,
            prompt_tokens: 10,
            prompt_limit: self.context_tokens,
            output_tokens: 5,
            ..RunResult::default()
        }
    }
}

/// Deterministic in-memory [`SemanticRunner`] test double (produces unit vectors hashed from text).
#[derive(Debug)]
pub struct FakeSemanticRunner {
    pub dim: usize,
    pub fail_passages: bool,
    pub fail_queries: bool,
    pub passage_calls: Arc<AtomicUsize>,
    pub query_calls: Arc<AtomicUsize>,
}

impl FakeSemanticRunner {
    pub fn new(dim: usize) -> Self {
        Self {
            dim,
            fail_passages: false,
            fail_queries: false,
            passage_calls: Arc::new(AtomicUsize::new(0)),
            query_calls: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn unit_vector(&self, text: &str) -> Vector {
        let mut v = vec![0.0f32; self.dim];
        for (i, b) in text.bytes().enumerate() {
            v[i % self.dim] += (b as f32) + 1.0;
        }
        let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if norm > 0.0 {
            for x in &mut v {
                *x /= norm;
            }
        } else if !v.is_empty() {
            v[0] = 1.0;
        }
        v
    }
}

impl SemanticRunner for FakeSemanticRunner {
    fn dimension(&self) -> usize {
        self.dim
    }

    fn device(&self) -> String {
        "fake-semantic".to_owned()
    }

    fn embed_passages(&self, passages: &[String]) -> Vec<Vector> {
        self.passage_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_passages {
            return Vec::new();
        }
        passages.iter().map(|p| self.unit_vector(p)).collect()
    }

    fn embed_query(&self, query: &str) -> Vector {
        self.query_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_queries {
            return Vec::new();
        }
        self.unit_vector(query)
    }
}

/// In-memory [`AgentShareHost`] test double.
pub struct FakeShareHost {
    pub server_state: RefCell<ServerState>,
    pub server_error: RefCell<String>,
    pub launches: RefCell<Vec<ServerLaunch>>,
    pub stops: RefCell<usize>,
    pub tailscale_answer: RefCell<Option<(Option<TailscaleStatus>, String)>>,
    pub pending_tailscale: RefCell<VecDeque<TailscaleCallback>>,
    pub lan_addresses: RefCell<Vec<HostAddress>>,
    pub device_name: RefCell<String>,
    pub app_data_dir: RefCell<String>,
    pub code_projects: RefCell<Vec<HostProject>>,
    pub vault_root: RefCell<Option<String>>,
    pub vault_config: RefCell<Option<String>>,
}

impl std::fmt::Debug for FakeShareHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeShareHost")
            .field("server_state", &self.server_state.borrow())
            .field("launches", &self.launches.borrow().len())
            .finish_non_exhaustive()
    }
}

impl FakeShareHost {
    pub fn new(app_data_dir: impl Into<String>) -> Self {
        Self {
            server_state: RefCell::new(ServerState::Stopped),
            server_error: RefCell::new(String::new()),
            launches: RefCell::new(Vec::new()),
            stops: RefCell::new(0),
            tailscale_answer: RefCell::new(Some((None, "not running".to_owned()))),
            pending_tailscale: RefCell::new(VecDeque::new()),
            lan_addresses: RefCell::new(Vec::new()),
            device_name: RefCell::new("laptop".to_owned()),
            app_data_dir: RefCell::new(app_data_dir.into()),
            code_projects: RefCell::new(Vec::new()),
            vault_root: RefCell::new(None),
            vault_config: RefCell::new(None),
        }
    }

    pub fn flush_tailscale(&self) {
        while let Some(cb) = self.pending_tailscale.borrow_mut().pop_front() {
            let (st, why) = self
                .tailscale_answer
                .borrow()
                .clone()
                .unwrap_or((None, String::new()));
            cb(st, why);
        }
    }
}

impl AgentShareHost for FakeShareHost {
    fn start_server(&self, launch: ServerLaunch) {
        self.launches.borrow_mut().push(launch);
        *self.server_state.borrow_mut() = ServerState::Starting;
    }

    fn stop_server(&self) {
        *self.stops.borrow_mut() += 1;
        *self.server_state.borrow_mut() = ServerState::Stopped;
    }

    fn server_state(&self) -> ServerState {
        *self.server_state.borrow()
    }

    fn server_error(&self) -> String {
        self.server_error.borrow().clone()
    }

    fn tailscale_status(&self, done: TailscaleCallback) {
        self.pending_tailscale.borrow_mut().push_back(done);
    }

    fn lan_addresses(&self) -> Vec<HostAddress> {
        self.lan_addresses.borrow().clone()
    }

    fn device_name(&self) -> String {
        self.device_name.borrow().clone()
    }

    fn app_data_dir(&self) -> String {
        self.app_data_dir.borrow().clone()
    }

    fn code_projects(&self) -> Vec<HostProject> {
        self.code_projects.borrow().clone()
    }

    fn vault_root(&self) -> Option<String> {
        self.vault_root.borrow().clone()
    }

    fn read_vault_config(&self) -> Option<String> {
        self.vault_config.borrow().clone()
    }

    fn write_vault_config(&self, text: &str) -> Result<(), String> {
        *self.vault_config.borrow_mut() = Some(text.to_owned());
        Ok(())
    }
}

/// Minimal GGUF v3 binary builder for testing own-model and projector ingestion.
pub fn build_test_gguf(
    strings: &[(&str, &str)],
    u32s: &[(&str, u32)],
    tensors: &[(&str, &[u64], u32)],
    extra_bytes: usize,
) -> Vec<u8> {
    let mut out = Vec::new();
    let put_str = |buf: &mut Vec<u8>, s: &str| {
        buf.extend_from_slice(&(s.len() as u64).to_le_bytes());
        buf.extend_from_slice(s.as_bytes());
    };
    out.extend_from_slice(b"GGUF");
    out.extend_from_slice(&3u32.to_le_bytes());
    out.extend_from_slice(&(tensors.len() as u64).to_le_bytes());
    out.extend_from_slice(&((strings.len() + u32s.len()) as u64).to_le_bytes());
    for &(k, v) in strings {
        put_str(&mut out, k);
        out.extend_from_slice(&8u32.to_le_bytes()); // GGUF_TYPE_STRING
        put_str(&mut out, v);
    }
    for &(k, v) in u32s {
        put_str(&mut out, k);
        out.extend_from_slice(&4u32.to_le_bytes()); // GGUF_TYPE_UINT32
        out.extend_from_slice(&v.to_le_bytes());
    }
    for &(name, dims, ty) in tensors {
        put_str(&mut out, name);
        out.extend_from_slice(&(dims.len() as u32).to_le_bytes());
        for &d in dims {
            out.extend_from_slice(&d.to_le_bytes());
        }
        out.extend_from_slice(&ty.to_le_bytes());
        out.extend_from_slice(&0u64.to_le_bytes());
    }
    out.resize(out.len() + extra_bytes, 0);
    out
}

/// Helper for building a minimal valid chat GGUF file on disk.
pub fn write_test_chat_gguf(path: &Path, name: &str, arch: &str, context: u32, extra: usize) {
    let ctx_key = format!("{arch}.context_length");
    let emb_key = format!("{arch}.embedding_length");
    let blk_key = format!("{arch}.block_count");
    let head_key = format!("{arch}.attention.head_count");
    let kv_key = format!("{arch}.attention.head_count_kv");
    let bytes = build_test_gguf(
        &[
            ("general.architecture", arch),
            ("general.name", name),
            (
                "tokenizer.chat_template",
                "<|im_start|>{{message}}<|im_end|>",
            ),
        ],
        &[
            (&ctx_key, context),
            (&emb_key, 2048),
            (&blk_key, 24),
            (&head_key, 16),
            (&kv_key, 4),
        ],
        &[("blk.0.attn_q.weight", &[2048, 2048], 12)], // Q4_K
        extra,
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, bytes).expect("write test chat gguf");
}

/// Helper for building a minimal valid vision projector (`clip`) GGUF file on disk.
pub fn write_test_projector_gguf(path: &Path, extra: usize) {
    let bytes = build_test_gguf(
        &[("general.architecture", "clip"), ("general.type", "mmproj")],
        &[("clip.has_vision_encoder", 1)],
        &[("v.blk.0.attn_q.weight", &[512, 512], 1)],
        extra,
    );
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, bytes).expect("write test projector gguf");
}

/// Helper that builds a [`brulion_ai::localrunner::Options`] check-recording opener.
pub fn recording_opener(
    opened: Arc<Mutex<Vec<LocalRunnerOptions>>>,
    reply_text: impl Into<String>,
) -> crate::localai::Opener {
    let reply = reply_text.into();
    Arc::new(move |opts: &LocalRunnerOptions| {
        opened
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(opts.clone());
        Ok(Box::new(FakeLocalRunner::new(
            reply.clone(),
            !opts.projector_path.is_empty(),
        )))
    })
}

/// Creates a unique temporary directory for a test (under `std::env::temp_dir()`).
pub fn temp_test_dir(prefix: &str) -> std::path::PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "brulion-app-ai-devices-{prefix}-{}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

/// Convenience helper for wrapping a [`Rc<FakeAgentsSource>`] as `Rc<dyn AgentsSource>`.
pub fn as_agents_source(src: &Rc<FakeAgentsSource>) -> Rc<dyn AgentsSource> {
    Rc::clone(src) as Rc<dyn AgentsSource>
}
