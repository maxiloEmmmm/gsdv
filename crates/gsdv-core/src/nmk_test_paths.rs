//! Which repository paths are product code and which only tests, docs or the spec: a
//! development change touching nothing but the latter is read by M before it merges.
use crate::workflow_docs::{SpecFile, spec_file};

/// Directory names whose files are tests, not product, at any depth, e.g. `crates/a/tests/x.rs`.
const TEST_DIRS: [&str; 5] = ["tests", "test", "e2e", "__tests__", "testdata"];
/// Top-level directories that hold no product code: the spec documents and the docs.
const NON_PRODUCT_ROOTS: [&str; 2] = ["gsdv-spec/", "docs/"];

/// Whether a repository path is product code: anything but tests, test data, the spec, the
/// docs and the root Makefile. A file of a spec's `docs/` folder is what a research step delivers,
/// so it counts as product.
/// Example: "src/a.rs" -> true; "tests/e2e/a.sh" -> false; "src/a_test.rs" -> false;
/// "web/app.spec.ts" -> false; "gsdv-spec/ps/p/t.md" -> false; "gsdv-spec/ps/p/docs/a.md" ->
/// true; "Makefile" -> false.
pub fn product(path: &str) -> bool {
    if spec_file(path) == Some(SpecFile::Docs) {
        return true;
    }
    if path == "Makefile" || NON_PRODUCT_ROOTS.iter().any(|root| path.starts_with(root)) {
        return false;
    }
    let mut parts: Vec<&str> = path.split('/').collect();
    let file = parts.pop().unwrap_or_default();
    if parts.iter().any(|dir| TEST_DIRS.contains(dir)) {
        return false;
    }
    let stem = file.split('.').next().unwrap_or_default();
    !(stem.ends_with("_test")
        || stem.starts_with("test_")
        || file.contains(".test.")
        || file.contains(".spec."))
}

/// Whether a change that touches `files` touches only tests (or other non-product paths): a
/// development change like that is read by M before it merges.
/// Example: ["tests/e2e/a.sh"] -> true; ["tests/a.rs", "src/a.rs"] -> false; [] -> false.
pub fn test_only(files: &[String]) -> bool {
    !files.is_empty() && files.iter().all(|path| !product(path))
}
