//! The runner's plugin: `hasSemanticRunner`'s rows of `tst_semantic_plugin.cpp` over a fake plugin
//! file (the rest of that test loads the real plugin and llama.cpp), and the trait the host
//! implements.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use brulion_semantic::{
    NO_SEMANTIC_RUNNER, Options, SEMANTIC_RUNNER_OPEN, SEMANTIC_RUNNER_PLUGIN, SemanticRunner,
    SemanticRunnerPlugin, Vector, dot, has_semantic_runner, plugin_file_in,
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "brulion-semantic-{tag}-{}-{nanos:x}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> String {
        self.0.to_str().unwrap().to_string()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_plugin_is_found() {
    let empty = TempDir::new("empty");
    let with = TempDir::new("with");
    std::fs::write(
        format!("{}/lib{SEMANTIC_RUNNER_PLUGIN}.so", with.path()),
        b"\x7fELF",
    )
    .unwrap();
    let dir = with.path();
    assert!(has_semantic_runner(std::slice::from_ref(&dir)));
    assert!(!has_semantic_runner(&[empty.path()]));
    assert!(!has_semantic_runner(&[]));
    assert!(has_semantic_runner(&[empty.path(), dir.clone()]));
    // By its name alone (Android): nothing to look at, so it is taken to be there.
    assert!(has_semantic_runner(&[String::new()]));
    assert_eq!(
        plugin_file_in(&dir),
        format!("{dir}/libbrulion_semantic.so")
    );
    assert_eq!(plugin_file_in(&empty.path()), "");
}

#[test]
fn the_plugin_has_each_systems_name() {
    for file in ["brulion_semantic.dll", "libbrulion_semantic.dylib"] {
        let dir = TempDir::new("names");
        std::fs::write(format!("{}/{file}", dir.path()), b"x").unwrap();
        assert_eq!(
            plugin_file_in(&dir.path()),
            format!("{}/{file}", dir.path())
        );
    }
    // A folder of that name is no plugin.
    let dir = TempDir::new("folder");
    std::fs::create_dir(format!("{}/libbrulion_semantic.so", dir.path())).unwrap();
    assert!(!has_semantic_runner(&[dir.path()]));
    assert_eq!(SEMANTIC_RUNNER_OPEN, "brulion_semantic_open");
}

/// A runner of the host's: a fake that counts, as a plugin would hold two contexts.
struct Fake {
    passages: AtomicUsize,
    queries: AtomicUsize,
}

impl SemanticRunner for Fake {
    fn dimension(&self) -> usize {
        2
    }

    fn device(&self) -> String {
        "fake, 1 thread".into()
    }

    fn embed_passages(&self, passages: &[String]) -> Vec<Vector> {
        self.passages.fetch_add(passages.len(), Ordering::SeqCst);
        passages.iter().map(|_| vec![1.0, 0.0]).collect()
    }

    fn embed_query(&self, _query: &str) -> Vector {
        self.queries.fetch_add(1, Ordering::SeqCst);
        vec![0.0, 1.0]
    }
}

struct FakePlugin;

impl SemanticRunnerPlugin for FakePlugin {
    fn open(
        &self,
        plugin_dirs: &[String],
        options: Options,
    ) -> Result<Option<Box<dyn SemanticRunner>>, String> {
        if !has_semantic_runner(plugin_dirs) {
            return Err(NO_SEMANTIC_RUNNER.into());
        }
        if options.model_path.is_empty() {
            return Ok(None);
        }
        Ok(Some(Box::new(Fake {
            passages: AtomicUsize::new(0),
            queries: AtomicUsize::new(0),
        })))
    }
}

#[test]
fn a_host_implements_the_runner() {
    let plugin = FakePlugin;
    let empty = TempDir::new("none");
    let error = plugin
        .open(
            &[empty.path()],
            Options {
                model_path: "/nonexistent/e5.gguf".into(),
                ..Options::default()
            },
        )
        .err()
        .unwrap();
    assert!(error.contains("searches nothing by meaning"), "{error}");
    // No model: only the check that the plugin loads.
    assert!(
        plugin
            .open(&[String::new()], Options::default())
            .unwrap()
            .is_none()
    );
    let runner = plugin
        .open(
            &[String::new()],
            Options {
                model_path: "model.gguf".into(),
                ..Options::default()
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(runner.dimension(), 2);
    assert!(runner.device().contains("thread"));
    let passages = runner.embed_passages(&["a".into(), "b".into()]);
    assert_eq!(passages.len(), 2);
    assert!(dot(&runner.embed_query("q"), &passages[0]).abs() < 1e-6);
}

#[test]
fn the_runner_is_shared_between_threads() {
    // A query while passages are embedded: `&self` on two threads.
    let runner: Box<dyn SemanticRunner> = Box::new(Fake {
        passages: AtomicUsize::new(0),
        queries: AtomicUsize::new(0),
    });
    let many: Vec<String> = (0..64).map(|i| format!("Notatka {i}")).collect();
    std::thread::scope(|scope| {
        let passages = scope.spawn(|| runner.embed_passages(&many));
        for _ in 0..3 {
            assert_eq!(runner.embed_query("przepis na chleb"), [0.0, 1.0]);
        }
        assert_eq!(passages.join().unwrap().len(), 64);
    });
}
