//! Integration tests for `omni-ls` navigation (go-to-definition + symbols).
//!
//! These shell out to the built `omni-ls` binary so they exercise the real CLI.

use std::path::Path;
use std::process::Command;

const LS: &str = env!("CARGO_BIN_EXE_omni-ls");

fn write_source(temp: &Path, name: &str, contents: &str) -> std::path::PathBuf {
    let path = temp.join(name);
    std::fs::write(&path, contents).expect("write test source");
    path
}

fn run_ls(args: &[&str]) -> String {
    let output = Command::new(LS).args(args).output().expect("run omni-ls");
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn byte_offset(source: &str, needle: &str) -> usize {
    source.find(needle).expect("needle present in source")
}

#[test]
fn symbols_lists_all_definitions() {
    let temp = std::env::temp_dir().join(format!("omni-ls-symbols-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("mkdir");
    let source =
        "fn helper() -> i64 { return 1; }\n\nfn main() -> i64 { let x = helper(); return x; }\n";
    write_source(&temp, "pkg.omni", source);

    let out = run_ls(&["symbols", temp.join("pkg.omni").to_str().unwrap()]);
    // Symbols are listed in definition order, each as "line:col name".
    assert!(out.lines().any(|l| l.contains("helper")), "symbols must list helper: {out}");
    assert!(out.lines().any(|l| l.contains("main")), "symbols must list main: {out}");
    assert!(out.lines().any(|l| l.contains(" x")), "symbols must list x: {out}");
}

#[test]
fn navigate_definition_reports_itself() {
    let temp = std::env::temp_dir().join(format!("omni-ls-def-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("mkdir");
    let source = "fn helper() -> i64 { return 1; }\n";
    let path = write_source(&temp, "pkg.omni", source);
    let off = byte_offset(source, "helper");

    let out = run_ls(&["navigate", path.to_str().unwrap(), &off.to_string()]);
    assert!(out.contains("defined at"), "navigating a definition must report its location: {out}");
    assert!(out.contains("helper"), "navigate must name the symbol: {out}");
}

#[test]
fn navigate_reference_reports_definition() {
    let temp = std::env::temp_dir().join(format!("omni-ls-ref-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("mkdir");
    let source = "fn helper() -> i64 { return 1; }\n\nfn main() -> i64 { return helper(); }\n";
    let path = write_source(&temp, "pkg.omni", source);
    // The `helper` call inside `main` is a reference; resolve it to the def.
    let main_start = byte_offset(source, "fn main");
    let helper_ref = byte_offset(&source[main_start..], "helper") + main_start;

    let out = run_ls(&["navigate", path.to_str().unwrap(), &helper_ref.to_string()]);
    assert!(
        out.contains("references definition"),
        "navigating a reference must report its definition: {out}"
    );
}

#[test]
fn navigate_unknown_offset_errors() {
    let temp = std::env::temp_dir().join(format!("omni-ls-err-{}", std::process::id()));
    std::fs::create_dir_all(&temp).expect("mkdir");
    let source = "fn main() -> i64 { return 1; }\n";
    let path = write_source(&temp, "pkg.omni", source);

    let output = Command::new(LS)
        .args(["navigate", path.to_str().unwrap(), "99999"])
        .output()
        .expect("run omni-ls");
    assert!(!output.status.success(), "unknown offset must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("no symbol"), "unknown offset must report no symbol: {stderr}");
}

#[test]
fn unknown_command_errors() {
    let output = Command::new(LS).args(["frobnicate"]).output().expect("run omni-ls");
    assert!(!output.status.success(), "unknown command must fail");
}
