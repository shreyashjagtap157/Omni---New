//! Integration tests for the `omni-ls` language server binary.
//!
//! These tests invoke the built `omni-ls` binary against temporary Omni
//! source files and assert on the `symbols` and `navigate` command output,
//! verifying that go-to-definition and symbol listing agree with the
//! compiler's frontend and name resolution.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const LS_BIN: &str = env!("CARGO_BIN_EXE_omni-ls");

struct TempFile {
    path: PathBuf,
}

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl TempFile {
    fn new(contents: &str) -> Self {
        let id = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        // Include the process id so concurrent test binaries (or concurrent
        // runs of the same binary) never share a temp directory: a colliding
        // `Drop` would otherwise delete another run's source file mid-test.
        let dir = env::temp_dir().join(format!("omni-ls-test-{}-{id}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("sample.omni");
        fs::write(&path, contents).expect("write temp omni source");
        Self { path }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.path.parent().unwrap());
    }
}

fn run_ls(args: &[&str]) -> (i32, String, String) {
    let output = Command::new(LS_BIN).args(args).output().expect("omni-ls binary must run");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn symbols_lists_all_definitions_with_locations() {
    let source = "fn add(x: i64, y: i64) -> i64 {\n    return x + y;\n}\n\nfn main() -> i64 {\n    let result = add(1, 2);\n    return result;\n}\n";
    let file = TempFile::new(source);

    let (code, stdout, stderr) = run_ls(&["symbols", file.path().to_str().unwrap()]);
    assert_eq!(code, 0, "symbols must succeed: stderr={stderr}");

    // Definitions are reported as "line:col name", sorted by byte offset.
    assert!(stdout.contains("1:4 add"), "symbols must list `add` at 1:4, got: {stdout}");
    assert!(stdout.contains("1:8 x"), "symbols must list param `x` at 1:8, got: {stdout}");
    assert!(stdout.contains("1:16 y"), "symbols must list param `y` at 1:16, got: {stdout}");
    assert!(stdout.contains("5:4 main"), "symbols must list `main` at 5:4, got: {stdout}");
    assert!(stdout.contains("6:9 result"), "symbols must list `result` at 6:9, got: {stdout}");
}

#[test]
fn navigate_resolves_definition_to_its_location() {
    let source = "fn add(x: i64, y: i64) -> i64 {\n    return x + y;\n}\n";
    let file = TempFile::new(source);

    // Byte 3 is the start of the `add` name ("fn " is 3 bytes).
    let (code, stdout, stderr) = run_ls(&["navigate", file.path().to_str().unwrap(), "3"]);
    assert_eq!(code, 0, "navigate must succeed: stderr={stderr}");
    assert!(
        stdout.contains("add defined at"),
        "navigate must report `add` definition, got: {stdout}"
    );
    assert!(stdout.contains("1:4"), "navigate must report `add` at line 1 col 4, got: {stdout}");
}

#[test]
fn navigate_resolves_reference_to_definition() {
    let source = "fn add(x: i64, y: i64) -> i64 {\n    return x + y;\n}\n\nfn main() -> i64 {\n    let result = add(1, 2);\n    return result;\n}\n";
    let file = TempFile::new(source);

    // Find the byte offset of the `add(` call site inside `main` (the second
    // `add(` occurrence; the first is the `fn add` definition).
    let source_bytes = fs::read(file.path()).expect("read source bytes");
    let add_call_byte = source_bytes
        .windows(4)
        .enumerate()
        .filter_map(|(i, w)| if w == b"add(" { Some(i) } else { None })
        .nth(1)
        .expect("must find `add(` call site in `main`"); // index of 'a' in `add(`

    let (code, stdout, stderr) =
        run_ls(&["navigate", file.path().to_str().unwrap(), &add_call_byte.to_string()]);
    assert_eq!(code, 0, "navigate must succeed at call site: stderr={stderr}");
    assert!(
        stdout.contains("references definition at"),
        "navigate must report reference to definition, got: {stdout}"
    );
    assert!(stdout.contains("1:4"), "reference must point to `add` def at 1:4, got: {stdout}");
}

#[test]
fn navigate_reports_no_symbol_at_plain_byte() {
    let source = "fn main() -> i64 {\n    return 0;\n}\n";
    let file = TempFile::new(source);

    // Byte 2 is the space after "fn", not part of any symbol.
    let (code, stdout, stderr) = run_ls(&["navigate", file.path().to_str().unwrap(), "2"]);
    assert_ne!(code, 0, "navigate on a non-symbol byte must fail");
    assert!(
        stderr.contains("no symbol at byte offset"),
        "stderr must report no symbol, got: {stderr}"
    );
    assert!(stdout.is_empty(), "stdout must be empty on error");
}

#[test]
fn ls_reports_usage_on_no_args() {
    let (code, stdout, stderr) = run_ls(&[]);
    assert_ne!(code, 0, "omni-ls with no args must fail");
    let combined = format!("{stdout}{stderr}");
    assert!(
        combined.contains("usage:") || combined.contains("omni-ls error"),
        "must report usage/error, got: {combined}"
    );
}

#[test]
fn symbols_rejects_unparseable_source() {
    let source = "this is not valid omni source !!!\n";
    let file = TempFile::new(source);

    let (code, stdout, stderr) = run_ls(&["symbols", file.path().to_str().unwrap()]);
    assert_ne!(code, 0, "symbols on unparseable source must fail");
    let combined = format!("{stdout}{stderr}");
    assert!(combined.contains("parse errors"), "must report parse errors, got: {combined}");
}
