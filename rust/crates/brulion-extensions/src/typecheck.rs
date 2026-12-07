//! Luau's type checker (`typecheck.h`): what its Analysis finds in an extension's code against
//! `brulion.d.luau`. Analysis is C++ with no Rust binding, so this crate only names the seam: a
//! host that has a checker (a C++ shim behind cxx, a later phase) implements [`TypeChecker`]; the
//! default finds nothing and says it did not check.

/// One finding of the type checker: the page's line and column (1-based), the message, and
/// "error" or "warning".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeProblem {
    pub line: i64,
    pub column: i64,
    pub message: String,
    pub kind: String,
}

/// The type checker of the build.
pub trait TypeChecker {
    /// Whether this build can check types.
    fn available(&self) -> bool;
    /// What the checker finds in `source` (within `timeout_ms`).
    fn check(&self, source: &str, timeout_ms: i64) -> Vec<TypeProblem>;
}

/// The build without Analysis: nothing is found, nothing is checked.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoTypeChecker;

impl TypeChecker for NoTypeChecker {
    fn available(&self) -> bool {
        false
    }

    fn check(&self, _source: &str, _timeout_ms: i64) -> Vec<TypeProblem> {
        Vec::new()
    }
}
