//! Cross-platform CLI integration tests for the Omni driver.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const DRIVER: &str = env!("CARGO_BIN_EXE_omni-driver");

struct TempTestDir {
    path: PathBuf,
}

static TEMP_COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl TempTestDir {
    fn new(label: &str) -> Self {
        let id = TEMP_COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir()
            .join(format!("omni-driver-cli-smoke-{}-{id}-{label}", std::process::id()));
        if path.exists() {
            std::fs::remove_dir_all(&path)
                .expect("remove stale test directory owned by this process");
        }
        std::fs::create_dir(&path).expect("create isolated CLI test directory");
        Self { path }
    }

    fn source(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.path.join(name);
        std::fs::write(&path, contents).expect("write Omni source fixture");
        path
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempTestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn run_driver(args: &[&std::ffi::OsStr]) -> Output {
    Command::new(DRIVER)
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable")
}

#[test]
fn test_driver_help_flag() {
    let output = run_driver(&[std::ffi::OsStr::new("--help")]);
    assert!(
        output.status.success(),
        "driver --help failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let help = String::from_utf8_lossy(&output.stdout);
    for expected in ["Usage:", "--output", "--opt-level", "--run", "--native", "--help"] {
        assert!(help.contains(expected), "driver help is missing {expected:?}: {help}");
    }
}

#[test]
fn test_driver_native_flag() {
    let temp = TempTestDir::new("native");
    let source = temp.source("native.omni", "fn main() -> i64 { return 40 + 2; }");
    let object = temp.path().join("native.o");
    let output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "native object emission failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata = std::fs::metadata(&object).expect("native object must be created");
    assert!(metadata.len() > 0, "native object must not be empty");
}

#[test]
fn test_driver_run_flag() {
    let temp = TempTestDir::new("run");
    let source =
        temp.source("run.omni", "fn main() -> i64 { let answer = 40 + 2; return answer; }");
    let output = Command::new(DRIVER)
        .arg("--run")
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "reference execution failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Exit code: 42"),
        "driver did not report the computed result: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn test_basic_arithmetic() {
    let temp = TempTestDir::new("arithmetic");
    let source = temp.source("arithmetic.omni", "fn main() -> i64 { return 1 + 2; }");
    let output = Command::new(DRIVER)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "default reference execution failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Exit code: 3"),
        "driver did not compute 1 + 2: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn test_variable_declaration() {
    let temp = TempTestDir::new("variable");
    let source =
        temp.source("variable.omni", "fn main() -> i64 { let answer = 40 + 2; return answer; }");
    let output = Command::new(DRIVER)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "variable declaration execution failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Exit code: 42"),
        "driver did not preserve the variable's value: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

#[test]
fn test_use_after_move_is_rejected_with_precise_diagnostic() {
    // `let q = p;` moves the struct `p` into `q`; a later field read `p.x`
    // must fail as use of a moved place, with the MIR ownership verifier
    // naming the moved place in its diagnostic.
    let temp = TempTestDir::new("use_after_move");
    let source = temp.source(
        "use_after_move.omni",
        "struct Point { x: i64, y: i64, }\n\
         fn main() -> i64 {\n\
             let p = Point { x: 3, y: 4 };\n\
             let q = p;\n\
             return p.x;\n\
         }\n",
    );
    let output = Command::new(DRIVER)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        !output.status.success(),
        "use-after-move program must be rejected: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("use of moved place"),
        "diagnostic must name use of moved place, got: {stderr}"
    );
    assert!(stderr.contains("p"), "diagnostic must name the moved place `p`, got: {stderr}");
}

#[test]
fn test_read_file_builtins_read_real_files_from_disk() {
    // Self-host components can read arbitrary source files from disk via
    // read_file_len / read_file_byte, not just driver-passed bytes.
    let temp = TempTestDir::new("read_file");
    temp.source("fixture.omni", "fn main() -> i64 { return 7; }");

    // Build a small driver program that reads the fixture by path.
    let fixture_path = temp.path().join("fixture.omni").display().to_string().replace('\\', "/");
    let source = format!(
        "fn main() -> i64 {{\n\
         let n = read_file_len(\"{}\");\n\
         let b = read_file_byte(\"{}\", 0);\n\
         return n + b;\n\
         }}\n",
        fixture_path, fixture_path
    );
    let program = temp.source("readfile.omni", &source);
    let output = Command::new(DRIVER)
        .arg(&program)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "read_file program must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    // "fn main() -> i64 { return 7; }" is 30 bytes; first byte is 'f' = 102.
    assert!(stdout.contains("Exit code: 132"), "expected 30 + 102 = 132, got: {stdout}");
}

#[test]
fn test_read_file_len_native_agrees_with_interpreter() {
    // read_file_len("hello\n") must equal 110 under both interpreter and native backends.
    let temp = TempTestDir::new("readfile_len");
    temp.source("fixture.omni", "hello\n");

    let fixture_path = temp.path().join("fixture.omni").display().to_string().replace('\\', "/");
    let source = format!(
        "fn main() -> i64 {{\n\
         let n = read_file_len(\"{}\");\n\
         return n;\n\
         }}\n",
        fixture_path
    );
    let program = temp.source("readfile_len.omni", &source);
    let interp_output = Command::new(DRIVER)
        .arg(&program)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter read_file_len must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let interp_stdout = String::from_utf8_lossy(&interp_output.stdout);
    assert!(
        interp_stdout.contains("Exit code: 6"),
        "interpreter read_file_len('hello\\n') must be 6, got: {interp_stdout}"
    );

    let object = temp.path().join("readfile_len.o");
    let executable = temp.path().join("readfile_len");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg(&program)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        native_output.status.success(),
        "native read_file_len compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native read_file_len link failed");
    let native_run =
        Command::new(&executable).output().expect("linked native read_file_len must run");
    let native_code =
        native_run.status.code().expect("native read_file_len must produce an exit code");
    assert_eq!(
        native_code, 6,
        "native read_file_len('hello\\n') must return exit code 6, got {native_code} (stdout={} stderr={})",
        String::from_utf8_lossy(&native_run.stdout),
        String::from_utf8_lossy(&native_run.stderr)
    );
}

#[test]
fn test_read_file_len_single_byte_native_agrees_with_interpreter() {
    // read_file_len("A") must equal 1 under both backends.
    let temp = TempTestDir::new("readfile_single");
    temp.source("fixture.omni", "A");

    let fixture_path = temp.path().join("fixture.omni").display().to_string().replace('\\', "/");
    let source = format!(
        "fn main() -> i64 {{\n\
         let n = read_file_len(\"{}\");\n\
         return n;\n\
         }}\n",
        fixture_path
    );
    let program = temp.source("readfile_single.omni", &source);
    let interp_output = Command::new(DRIVER)
        .arg(&program)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter read_file_len single byte must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let interp_stdout = String::from_utf8_lossy(&interp_output.stdout);
    assert!(
        interp_stdout.contains("Exit code: 1"),
        "interpreter read_file_len('A') must be 1, got: {interp_stdout}"
    );

    let object = temp.path().join("readfile_single.o");
    let executable = temp.path().join("readfile_single");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg(&program)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        native_output.status.success(),
        "native read_file_len single byte compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native read_file_len single byte link failed");
    let native_run = Command::new(&executable)
        .output()
        .expect("linked native read_file_len single byte must run");
    let native_code = native_run
        .status
        .code()
        .expect("native read_file_len single byte must produce an exit code");
    assert_eq!(
        native_code, 1,
        "native read_file_len('A') must return exit code 1, got {native_code} (stdout={} stderr={})",
        String::from_utf8_lossy(&native_run.stdout),
        String::from_utf8_lossy(&native_run.stderr)
    );
}

#[test]
fn test_read_file_len_empty_file_native_agrees_with_interpreter() {
    // read_file_len("") must equal 0 under both backends.
    let temp = TempTestDir::new("readfile_empty");
    temp.source("fixture.omni", "");

    let fixture_path = temp.path().join("fixture.omni").display().to_string().replace('\\', "/");
    let source = format!(
        "fn main() -> i64 {{\n\
         let n = read_file_len(\"{}\");\n\
         return n;\n\
         }}\n",
        fixture_path
    );
    let program = temp.source("readfile_empty.omni", &source);
    let interp_output = Command::new(DRIVER)
        .arg(&program)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter read_file_len empty file must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let interp_stdout = String::from_utf8_lossy(&interp_output.stdout);
    assert!(
        interp_stdout.contains("Exit code: 0"),
        "interpreter read_file_len('') must be 0, got: {interp_stdout}"
    );

    let object = temp.path().join("readfile_empty.o");
    let executable = temp.path().join("readfile_empty");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg(&program)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        native_output.status.success(),
        "native read_file_len empty file compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native read_file_len empty file link failed");
    let native_run = Command::new(&executable)
        .output()
        .expect("linked native read_file_len empty file must run");
    let native_code = native_run
        .status
        .code()
        .expect("native read_file_len empty file must produce an exit code");
    assert_eq!(
        native_code,
        0,
        "native read_file_len('') must return exit code 0, got {native_code} (stdout={} stderr={})",
        String::from_utf8_lossy(&native_run.stdout),
        String::from_utf8_lossy(&native_run.stderr)
    );
}

#[test]
fn test_input_driven_lexer_reads_real_source_bytes() {
    // The self-hosted lexer reads real source bytes from the host driver via
    // input_len / input_byte instead of a fixed array. Feed it its own source
    // and confirm it produces a deterministic result with observable stdout.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");
    let output = Command::new(DRIVER)
        .arg(&lexer)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "input-driven lexer must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Exit code:"),
        "driver must report an exit code for the lexer: {stdout}"
    );
    // The lexer prints its computed token/hash result via print_int.
    assert!(
        stdout.lines().any(|line| line.parse::<i64>().is_ok()),
        "lexer must print its result to stdout: {stdout}"
    );
}

#[test]
fn test_input_driven_names_reads_real_source_bytes() {
    // The self-hosted name resolver reads real source bytes via input_len /
    // input_byte. Feed it its own source and confirm it produces a result.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let names = workspace_root.join("compiler").join("omni-selfhost").join("names.omni");
    let output = Command::new(DRIVER)
        .arg(&names)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "input-driven names resolver must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Exit code:"),
        "driver must report an exit code for the names resolver: {stdout}"
    );
}

#[test]
fn test_input_driven_types_reads_real_source_bytes() {
    // The self-hosted type analyzer reads real source bytes via input_len /
    // input_byte. Feed it its own source and confirm it produces a result.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let types = workspace_root.join("compiler").join("omni-selfhost").join("types.omni");
    let output = Command::new(DRIVER)
        .arg(&types)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "input-driven types analyzer must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Exit code:"),
        "driver must report an exit code for the types analyzer: {stdout}"
    );
}

#[test]
fn test_input_driven_mir_reads_real_source_bytes() {
    // The self-hosted MIR generator reads real source bytes via input_len /
    // input_byte. Feed it its own source and confirm it produces a result.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let mir = workspace_root.join("compiler").join("omni-selfhost").join("mir.omni");
    let output = Command::new(DRIVER)
        .arg(&mir)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "input-driven MIR generator must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Exit code:"),
        "driver must report an exit code for the MIR generator: {stdout}"
    );
}

#[test]
fn test_input_driven_parser_reads_real_source_bytes() {
    // The self-hosted parser reads real source bytes from the host driver via
    // input_len / input_byte instead of hardcoded values. Feed it its own source
    // and confirm it produces a deterministic result.
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let parser = workspace_root.join("compiler").join("omni-selfhost").join("parser.omni");
    let output = Command::new(DRIVER)
        .arg(&parser)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "input-driven parser must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Exit code:"),
        "driver must report an exit code for the parser: {stdout}"
    );
}

/// Run one self-hosted compiler component under both the reference machine
/// and the native (Cranelift) backend, comparing the integer each prints via
/// `print_int`.
///
/// The differential point is the `print_int` value, not raw stdout or the
/// process exit status: the interpreter driver echoes an `Exit code:` line on
/// stdout and exits 0, while the native binary passes `main()`'s return value
/// to the OS as a C exit status (truncated mod 256), so the native process
/// exits non-zero even though it printed the same value.
fn assert_self_host_component_agrees(component: &str, expected_interpreter_value: i64) {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let source =
        workspace_root.join("compiler").join("omni-selfhost").join(format!("{component}.omni"));

    // Interpreter (reference) output.
    let interp_output = Command::new(DRIVER)
        .arg(&source)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter {component} must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let interp_stdout = String::from_utf8_lossy(&interp_output.stdout);
    let interp_value = extract_printed_int(&interp_stdout);
    assert_eq!(
        interp_value, expected_interpreter_value,
        "interpreter {component} must print {expected_interpreter_value} via print_int, got stdout: {interp_stdout}"
    );

    let temp = TempTestDir::new(component);

    // Native output: compile, link with cc, run, capture stdout.
    let object = temp.path().join(format!("{component}.o"));
    let executable = temp.path().join(component);
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg(&source)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        native_output.status.success(),
        "native {component} compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );

    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native {component} link failed");

    let native_run =
        Command::new(&executable).output().expect("linked native {component} must run");
    assert!(
        native_run.status.code().is_some(),
        "native {component} execution must produce a result: stdout={} stderr={}",
        String::from_utf8_lossy(&native_run.stdout),
        String::from_utf8_lossy(&native_run.stderr)
    );
    let native_stdout = String::from_utf8_lossy(&native_run.stdout);
    let native_value = extract_printed_int(&native_stdout);

    // Both pipelines must print the same integer result via print_int.
    assert_eq!(
        native_value, interp_value,
        "interpreter and native {component} print_int output disagree:\ninterpreter: {interp_stdout}\nnative: {native_stdout}"
    );
    // Sanity: the printed value matches the hand-computed expected result.
    assert_eq!(
        native_value, expected_interpreter_value,
        "{component} result must be {expected_interpreter_value}, got native stdout: {native_stdout}"
    );
}

/// Extract the first i64 printed on stdout (the `print_int` result).
fn extract_printed_int(stdout: &str) -> i64 {
    stdout
        .split_whitespace()
        .filter_map(|token| token.parse::<i64>().ok())
        .next()
        .expect("stdout must contain a printed integer")
}

/// Extract every i64 printed on stdout, in order. Used to compare full token
/// streams emitted by the self-hosted lexer across the interpreter and native
/// backends.
fn extract_all_ints(stdout: &str) -> Vec<i64> {
    stdout.split_whitespace().filter_map(|token| token.parse::<i64>().ok()).collect()
}

/// Run the self-hosted lexer under both the reference machine and the native
/// backend and assert that the full token stream (kind, start, length triples
/// plus the EOF sentinel) is identical. The reference machine appends an
/// "Exit code: N" line, whose integer is the trailing element, so it is
/// dropped before comparison; the native binary writes only print_int output
/// to stdout.
fn assert_self_host_lexer_streams_agree() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");

    // Interpreter (reference) stream.
    let interp_output = Command::new(DRIVER)
        .arg(&lexer)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter lexer must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let mut interp_ints = extract_all_ints(&String::from_utf8_lossy(&interp_output.stdout));
    assert!(
        !interp_ints.is_empty(),
        "interpreter lexer must print a token stream: {}",
        String::from_utf8_lossy(&interp_output.stdout)
    );
    interp_ints.pop(); // drop the trailing "Exit code: N" integer

    // Native stream.
    let temp = TempTestDir::new("lexer-stream");
    let object = temp.path().join("lexer.o");
    let executable = temp.path().join("lexer");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg(&lexer)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        native_output.status.success(),
        "native lexer compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native lexer link failed");
    let native_run = Command::new(&executable).output().expect("linked native lexer must run");
    let native_ints = extract_all_ints(&String::from_utf8_lossy(&native_run.stdout));

    assert_eq!(
        interp_ints, native_ints,
        "interpreter and native lexer token streams disagree:\ninterpreter: {:?}\nnative: {:?}",
        interp_ints, native_ints
    );
}

#[test]
fn test_self_host_lexer_emits_identical_token_streams() {
    assert_self_host_lexer_streams_agree();
}

/// Block comments (/* ... */ with nesting) are trivia: they must produce no
/// tokens, so the lexer on a source with block comments must print the same
/// token-kind stream as the same source with the comments removed, under both
/// backends (interpreter and native must agree on each).
#[test]
fn test_self_host_lexer_skips_block_comments() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");
    let lexer_src = std::fs::read_to_string(&lexer).expect("read self-hosted lexer source");
    // Insert a nested block comment into a header comment — trivia, no token.
    let with_comment = lexer_src.replace(
        "// Comments and whitespace are trivia: scanned but not emitted as tokens.",
        "// Comments and whitespace are trivia: /* nested /* inner */ outer */ scanned but not emitted as tokens.",
    );
    assert_ne!(with_comment, lexer_src, "block comment must be inserted");

    fn run_lexer_source_on(workspace_root: &Path, source: &str, native: bool) -> Vec<i64> {
        let temp = TempTestDir::new("lexer_block_comment");
        let path = temp.source("lexer_variant.omni", source);
        if !native {
            let output = Command::new(DRIVER)
                .arg(&path)
                .current_dir(workspace_root)
                .output()
                .expect("driver must be launchable");
            assert!(
                output.status.success(),
                "lexer must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let mut ints = extract_all_ints(&String::from_utf8_lossy(&output.stdout));
            assert!(!ints.is_empty(), "lexer must print a token stream");
            ints.pop(); // drop trailing "Exit code: N" from interpreter
            return ints;
        }

        // Native: compile to object, link with cc, run the executable.
        let object = temp.path().join("lexer.o");
        let executable = temp.path().join("lexer");
        let native_output = Command::new(DRIVER)
            .arg("--native")
            .arg("--output")
            .arg(&object)
            .arg(&path)
            .current_dir(workspace_root)
            .output()
            .expect("driver must be launchable");
        assert!(
            native_output.status.success(),
            "native lexer compilation must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&native_output.stdout),
            String::from_utf8_lossy(&native_output.stderr)
        );
        let link_status = Command::new("cc")
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .status()
            .expect("system C linker is required for native differential execution");
        assert!(link_status.success(), "native lexer link failed");
        let run = Command::new(&executable).output().expect("native lexer must run");
        assert!(
            run.status.success(),
            "native lexer execution must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        let ints = extract_all_ints(&String::from_utf8_lossy(&run.stdout));
        assert!(!ints.is_empty(), "lexer must print a token stream");
        ints
    }

    // Extract token kinds only (every third int: kind, start, length triples).
    let kinds = |ints: &Vec<i64>| ints.iter().step_by(3).copied().collect::<Vec<i64>>();

    // Interpreter: source with block comments == source without (trivia).
    let clean_interp = run_lexer_source_on(&workspace_root, &lexer_src, false);
    let commented_interp = run_lexer_source_on(&workspace_root, &with_comment, false);
    assert_eq!(
        kinds(&commented_interp),
        kinds(&clean_interp),
        "block comments must be trivia under the interpreter"
    );

    // Native: source with block comments == source without (trivia).
    let clean_native = run_lexer_source_on(&workspace_root, &lexer_src, true);
    let commented_native = run_lexer_source_on(&workspace_root, &with_comment, true);
    assert_eq!(
        kinds(&commented_native),
        kinds(&clean_native),
        "block comments must be trivia under the native backend"
    );

    // Backend agreement on each variant.
    assert_eq!(
        kinds(&clean_native),
        kinds(&clean_interp),
        "interpreter/native must agree on clean lexer"
    );
    assert_eq!(
        kinds(&commented_native),
        kinds(&commented_interp),
        "interpreter/native must agree on commented lexer"
    );
}

/// String literals ("...") are scanned as kind-39 StringLiteral tokens under
/// both backends, and interpreter/native agree on the emitted token kinds.
#[test]
fn test_self_host_lexer_scans_string_literals() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");
    let lexer_src = std::fs::read_to_string(&lexer).expect("read self-hosted lexer source");
    // Insert a string literal expression statement into main() — the Rust
    // interpreter evaluates and discards it, while the self-hosted lexer
    // scans its own source bytes and must emit kind 39 for it.
    let with_string = lexer_src.replace(
        "    let mut cursor = 0;\n    let mut start = 0;\n",
        "    let mut cursor = 0;\n    let mut start = 0;\n    \"hello\";\n",
    );
    assert_ne!(with_string, lexer_src, "string literal must be inserted");

    fn run_lexer_source_on(workspace_root: &Path, source: &str, native: bool) -> Vec<i64> {
        let temp = TempTestDir::new("lexer_string_literal");
        let path = temp.source("lexer_string.omni", source);
        if !native {
            let output = Command::new(DRIVER)
                .arg(&path)
                .current_dir(workspace_root)
                .output()
                .expect("driver must be launchable");
            assert!(
                output.status.success(),
                "lexer must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let mut ints = extract_all_ints(&String::from_utf8_lossy(&output.stdout));
            assert!(!ints.is_empty(), "lexer must print a token stream");
            ints.pop(); // drop trailing "Exit code: N" from interpreter
            return ints;
        }

        let object = temp.path().join("lexer.o");
        let executable = temp.path().join("lexer");
        let native_output = Command::new(DRIVER)
            .arg("--native")
            .arg("--output")
            .arg(&object)
            .arg(&path)
            .current_dir(workspace_root)
            .output()
            .expect("driver must be launchable");
        assert!(
            native_output.status.success(),
            "native lexer compilation must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&native_output.stdout),
            String::from_utf8_lossy(&native_output.stderr)
        );
        let link_status = Command::new("cc")
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .status()
            .expect("system C linker is required for native differential execution");
        assert!(link_status.success(), "native lexer link failed");
        let run = Command::new(&executable).output().expect("native lexer must run");
        assert!(
            run.status.success(),
            "native lexer execution must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        let ints = extract_all_ints(&String::from_utf8_lossy(&run.stdout));
        assert!(!ints.is_empty(), "lexer must print a token stream");
        ints
    }

    // Extract token kinds only (every third int: kind, start, length triples).
    let kinds = |ints: &Vec<i64>| ints.iter().step_by(3).copied().collect::<Vec<i64>>();

    // Interpreter: kind 39 (StringLiteral) must appear for the inserted string.
    let clean_interp = run_lexer_source_on(&workspace_root, &lexer_src, false);
    let string_interp = run_lexer_source_on(&workspace_root, &with_string, false);
    assert!(
        !kinds(&clean_interp).contains(&39),
        "clean lexer source must not emit StringLiteral kind 39"
    );
    assert!(
        kinds(&string_interp).contains(&39),
        "interpreter must emit StringLiteral kind 39 for string literal, got {:?}",
        kinds(&string_interp)
    );

    // Native: kind 39 must also appear, and must agree with interpreter.
    let clean_native = run_lexer_source_on(&workspace_root, &lexer_src, true);
    let string_native = run_lexer_source_on(&workspace_root, &with_string, true);
    assert_eq!(
        kinds(&string_native),
        kinds(&string_interp),
        "interpreter/native must agree on string literal token kinds"
    );
    assert_eq!(
        kinds(&clean_native),
        kinds(&clean_interp),
        "interpreter/native must agree on clean lexer"
    );
}

/// Char literals ('...') are scanned as kind-40 CharLiteral tokens under both
/// backends, and interpreter/native agree on the emitted token kinds.
#[test]
fn test_self_host_lexer_scans_char_literals() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");
    let lexer_src = std::fs::read_to_string(&lexer).expect("read self-hosted lexer source");
    // Insert a char literal expression statement into main() — the Rust
    // interpreter evaluates and discards it, while the self-hosted lexer
    // scans its own source bytes and must emit kind 40 for it.
    let with_char = lexer_src.replace(
        "    let mut cursor = 0;\n    let mut start = 0;\n",
        "    let mut cursor = 0;\n    let mut start = 0;\n    'a';\n",
    );
    assert_ne!(with_char, lexer_src, "char literal must be inserted");

    fn run_lexer_source_on(workspace_root: &Path, source: &str, native: bool) -> Vec<i64> {
        let temp = TempTestDir::new("lexer_char_literal");
        let path = temp.source("lexer_char.omni", source);
        if !native {
            let output = Command::new(DRIVER)
                .arg(&path)
                .current_dir(workspace_root)
                .output()
                .expect("driver must be launchable");
            assert!(
                output.status.success(),
                "lexer must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let mut ints = extract_all_ints(&String::from_utf8_lossy(&output.stdout));
            assert!(!ints.is_empty(), "lexer must print a token stream");
            ints.pop(); // drop trailing "Exit code: N" from interpreter
            return ints;
        }

        let object = temp.path().join("lexer.o");
        let executable = temp.path().join("lexer");
        let native_output = Command::new(DRIVER)
            .arg("--native")
            .arg("--output")
            .arg(&object)
            .arg(&path)
            .current_dir(workspace_root)
            .output()
            .expect("driver must be launchable");
        assert!(
            native_output.status.success(),
            "native lexer compilation must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&native_output.stdout),
            String::from_utf8_lossy(&native_output.stderr)
        );
        let link_status = Command::new("cc")
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .status()
            .expect("system C linker is required for native differential execution");
        assert!(link_status.success(), "native lexer link failed");
        let run = Command::new(&executable).output().expect("native lexer must run");
        assert!(
            run.status.success(),
            "native lexer execution must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        let ints = extract_all_ints(&String::from_utf8_lossy(&run.stdout));
        assert!(!ints.is_empty(), "lexer must print a token stream");
        ints
    }

    // Extract token kinds only (every third int: kind, start, length triples).
    let kinds = |ints: &Vec<i64>| ints.iter().step_by(3).copied().collect::<Vec<i64>>();

    // Interpreter: kind 40 (CharLiteral) must appear for the inserted char.
    let clean_interp = run_lexer_source_on(&workspace_root, &lexer_src, false);
    let char_interp = run_lexer_source_on(&workspace_root, &with_char, false);
    assert!(
        !kinds(&clean_interp).contains(&40),
        "clean lexer source must not emit CharLiteral kind 40"
    );
    assert!(
        kinds(&char_interp).contains(&40),
        "interpreter must emit CharLiteral kind 40 for char literal, got {:?}",
        kinds(&char_interp)
    );

    // Native: kind 40 must also appear, and must agree with interpreter.
    let clean_native = run_lexer_source_on(&workspace_root, &lexer_src, true);
    let char_native = run_lexer_source_on(&workspace_root, &with_char, true);
    assert_eq!(
        kinds(&char_native),
        kinds(&char_interp),
        "interpreter/native must agree on char literal token kinds"
    );
    assert_eq!(
        kinds(&clean_native),
        kinds(&clean_interp),
        "interpreter/native must agree on clean lexer"
    );
}

/// Float literals ("3.14", "1e5", "2.5f64", etc.) are scanned as kind-41
/// FloatLiteral tokens under both backends, and interpreter/native agree on
/// the emitted token kinds.
#[test]
fn test_self_host_lexer_scans_float_literals() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");
    let lexer_src = std::fs::read_to_string(&lexer).expect("read self-hosted lexer source");
    // Insert a float literal expression statement into main() — the self-hosted
    // lexer scans its own source bytes and must emit kind 41 for it.
    let with_float = lexer_src.replace(
        "    let mut cursor = 0;\n    let mut start = 0;\n",
        "    let mut cursor = 0;\n    let mut start = 0;\n    3.14;\n",
    );
    assert_ne!(with_float, lexer_src, "float literal must be inserted");

    fn run_lexer_source_on(workspace_root: &Path, source: &str, native: bool) -> Vec<i64> {
        let temp = TempTestDir::new("lexer_float_literal");
        let path = temp.source("lexer_float.omni", source);
        if !native {
            let output = Command::new(DRIVER)
                .arg(&path)
                .current_dir(workspace_root)
                .output()
                .expect("driver must be launchable");
            assert!(
                output.status.success(),
                "lexer must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let mut ints = extract_all_ints(&String::from_utf8_lossy(&output.stdout));
            assert!(!ints.is_empty(), "lexer must print a token stream");
            ints.pop(); // drop trailing "Exit code: N" from interpreter
            return ints;
        }

        let object = temp.path().join("lexer.o");
        let executable = temp.path().join("lexer");
        let native_output = Command::new(DRIVER)
            .arg("--native")
            .arg("--output")
            .arg(&object)
            .arg(&path)
            .current_dir(workspace_root)
            .output()
            .expect("driver must be launchable");
        assert!(
            native_output.status.success(),
            "native lexer compilation must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&native_output.stdout),
            String::from_utf8_lossy(&native_output.stderr)
        );
        let link_status = Command::new("cc")
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .status()
            .expect("system C linker is required for native differential execution");
        assert!(link_status.success(), "native lexer link failed");
        let run = Command::new(&executable).output().expect("native lexer must run");
        assert!(
            run.status.success(),
            "native lexer execution must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        let ints = extract_all_ints(&String::from_utf8_lossy(&run.stdout));
        assert!(!ints.is_empty(), "lexer must print a token stream");
        ints
    }

    // Extract token kinds only (every third int: kind, start, length triples).
    let kinds = |ints: &Vec<i64>| ints.iter().step_by(3).copied().collect::<Vec<i64>>();

    // Interpreter: kind 41 (FloatLiteral) must appear for the inserted float.
    let clean_interp = run_lexer_source_on(&workspace_root, &lexer_src, false);
    let float_interp = run_lexer_source_on(&workspace_root, &with_float, false);
    assert!(
        !kinds(&clean_interp).contains(&41),
        "clean lexer source must not emit FloatLiteral kind 41"
    );
    assert!(
        kinds(&float_interp).contains(&41),
        "interpreter must emit FloatLiteral kind 41 for float literal, got {:?}",
        kinds(&float_interp)
    );

    // Native: kind 41 must also appear, and must agree with interpreter.
    let clean_native = run_lexer_source_on(&workspace_root, &lexer_src, true);
    let float_native = run_lexer_source_on(&workspace_root, &with_float, true);
    assert_eq!(
        kinds(&float_native),
        kinds(&float_interp),
        "interpreter/native must agree on float literal token kinds"
    );
    assert_eq!(
        kinds(&clean_native),
        kinds(&clean_interp),
        "interpreter/native must agree on clean lexer"
    );
}

/// Every Edition 1 keyword is classified by its keyword kind (not generic
/// ident kind 1) under both backends, and interpreter/native agree on the
/// emitted kind IDs. Feed a source containing every keyword via --source-bytes
/// and assert each expected kind appears in the token stream.
#[test]
fn test_self_host_lexer_classifies_all_keywords() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");
    let temp = TempTestDir::new("lexer_keywords");

    // Every Edition 1 keyword, separated by spaces so each is scanned as its
    // own token. Kind IDs are documented in lexer.omni's header comment.
    let keyword_source = b"fn let mut struct return if else while \
        as in is i8 u8 \
        cap dyn for f16 f32 f64 i16 i32 i64 not pub ref str try use u16 u32 u64 \
        bool byte char bf16 enum f128 i128 impl loop move pure self true type u128 \
        async await break catch const dec32 dec64 defer ensure false isize macro match panic super where yield \
        Never Sized \
        effect extern hosted isolate module opaque script static typeof unsafe Self \
        dec128 managed override package require \
        continue relation verified \
        addrspace distributed persistent \
        bare_metal \
        thread_local";

    let fixture = temp.path().join("keywords.bin");
    std::fs::write(&fixture, keyword_source).expect("write keyword fixture");

    // Expected (keyword spelling, kind ID) pairs, mirrored from lexer.omni.
    let expected_kinds: &[(&str, i64)] = &[
        ("fn", 3),
        ("let", 4),
        ("mut", 5),
        ("struct", 6),
        ("return", 7),
        ("if", 8),
        ("else", 9),
        ("while", 10),
        ("as", 42),
        ("in", 43),
        ("is", 44),
        ("i8", 45),
        ("u8", 46),
        ("cap", 47),
        ("dyn", 48),
        ("for", 49),
        ("f16", 50),
        ("f32", 51),
        ("f64", 52),
        ("i16", 53),
        ("i32", 54),
        ("i64", 55),
        ("not", 56),
        ("pub", 57),
        ("ref", 58),
        ("str", 59),
        ("try", 60),
        ("use", 61),
        ("u16", 62),
        ("u32", 63),
        ("u64", 64),
        ("bool", 65),
        ("byte", 66),
        ("char", 67),
        ("bf16", 68),
        ("enum", 69),
        ("f128", 70),
        ("i128", 71),
        ("impl", 72),
        ("loop", 73),
        ("move", 74),
        ("pure", 75),
        ("self", 76),
        ("true", 77),
        ("type", 78),
        ("u128", 79),
        ("async", 80),
        ("await", 81),
        ("break", 82),
        ("catch", 83),
        ("const", 84),
        ("dec32", 85),
        ("dec64", 86),
        ("defer", 87),
        ("ensure", 88),
        ("false", 89),
        ("isize", 90),
        ("macro", 91),
        ("match", 92),
        ("panic", 93),
        ("super", 94),
        ("where", 95),
        ("yield", 96),
        ("Never", 97),
        ("Sized", 98),
        ("effect", 99),
        ("extern", 100),
        ("hosted", 101),
        ("isolate", 102),
        ("module", 103),
        ("opaque", 104),
        ("script", 105),
        ("static", 106),
        ("typeof", 107),
        ("unsafe", 108),
        ("Self", 109),
        ("dec128", 110),
        ("managed", 111),
        ("override", 112),
        ("package", 113),
        ("require", 114),
        ("continue", 115),
        ("relation", 116),
        ("verified", 117),
        ("addrspace", 118),
        ("distributed", 119),
        ("persistent", 120),
        ("bare_metal", 121),
        ("thread_local", 122),
    ];

    fn run_lexer_on_fixture(
        workspace_root: &Path,
        lexer: &Path,
        fixture: &Path,
        temp_dir: &Path,
        native: bool,
    ) -> Vec<i64> {
        if !native {
            let output = Command::new(DRIVER)
                .arg("--source-bytes")
                .arg(fixture)
                .arg(lexer)
                .current_dir(workspace_root)
                .output()
                .expect("driver must be launchable");
            assert!(
                output.status.success(),
                "interpreter lexer must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let mut ints = extract_all_ints(&String::from_utf8_lossy(&output.stdout));
            assert!(!ints.is_empty(), "lexer must print a token stream");
            ints.pop(); // drop trailing "Exit code: N"
            return ints;
        }

        let object = temp_dir.join("lexer.o");
        let executable = temp_dir.join("lexer");
        let native_output = Command::new(DRIVER)
            .arg("--native")
            .arg("--output")
            .arg(&object)
            .arg("--source-bytes")
            .arg(fixture)
            .arg(lexer)
            .current_dir(workspace_root)
            .output()
            .expect("driver must be launchable");
        assert!(
            native_output.status.success(),
            "native lexer compilation must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&native_output.stdout),
            String::from_utf8_lossy(&native_output.stderr)
        );
        let link_status = Command::new("cc")
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .status()
            .expect("system C linker is required for native differential execution");
        assert!(link_status.success(), "native lexer link failed");
        let run = Command::new(&executable).output().expect("linked native lexer must run");
        assert!(
            run.status.success(),
            "native lexer execution must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        extract_all_ints(&String::from_utf8_lossy(&run.stdout))
    }

    let interp_ints = run_lexer_on_fixture(&workspace_root, &lexer, &fixture, temp.path(), false);
    let native_ints = run_lexer_on_fixture(&workspace_root, &lexer, &fixture, temp.path(), true);

    // Extract token kinds (every third int: kind, start, length triples).
    let interp_kinds: HashSet<i64> = interp_ints.iter().step_by(3).copied().collect();
    let native_kinds: HashSet<i64> = native_ints.iter().step_by(3).copied().collect();

    // Backend agreement on the full kind set.
    assert_eq!(
        interp_kinds, native_kinds,
        "interpreter and native lexer keyword kind sets disagree:\ninterpreter: {:?}\nnative: {:?}",
        interp_kinds, native_kinds
    );

    // Every expected keyword kind must appear under both backends.
    for &(keyword, kind) in expected_kinds {
        assert!(
            interp_kinds.contains(&kind),
            "interpreter must emit kind {kind} for keyword {keyword:?}, got {:?}",
            interp_kinds
        );
        assert!(
            native_kinds.contains(&kind),
            "native must emit kind {kind} for keyword {keyword:?}, got {:?}",
            native_kinds
        );
    }
}

#[test]
fn test_native_names_agrees_with_interpreter_on_real_source() {
    assert_self_host_component_agrees("names", 2550016);
}

#[test]
fn test_native_parser_agrees_with_interpreter_on_real_source() {
    assert_self_host_component_agrees("parser", 462602);
}

#[test]
fn test_native_types_agrees_with_interpreter_on_real_source() {
    assert_self_host_component_agrees("types", 55561);
}

#[test]
fn test_native_mir_agrees_with_interpreter_on_real_source() {
    assert_self_host_component_agrees("mir", 1072913);
}

/// Run the self-hosted lexer under both backends, capture its token stream
/// (kind per line), write it to a temp file, then run the parser with
/// `--source-bytes` pointing at that file under both backends and assert the
/// parser's printed value agrees. This exercises chaining one self-hosted
/// component's output into another's input through the driver's source-bytes
/// override.
#[test]
fn test_self_host_lexer_to_parser_chain_agrees() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");
    let parser = workspace_root.join("compiler").join("omni-selfhost").join("parser.omni");
    let temp = TempTestDir::new("lexer_parser_chain");

    // Interpreter: run lexer, capture token stream (drop trailing Exit code int).
    let interp_output = Command::new(DRIVER)
        .arg(&lexer)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter lexer must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let mut interp_ints = extract_all_ints(&String::from_utf8_lossy(&interp_output.stdout));
    assert!(
        !interp_ints.is_empty(),
        "interpreter lexer must print a token stream: {}",
        String::from_utf8_lossy(&interp_output.stdout)
    );
    interp_ints.pop(); // drop trailing "Exit code: N"

    // Write the lexer's token-kind stream as the parser's source bytes. The
    // lexer emits (kind, start, length) triples plus an EOF sentinel
    // (kind 0, start = src_len, length 0); token kinds are every third int
    // starting at index 0. Feeding only kinds exercises the parser's
    // token-stream mode (parser.omni `is_token_kind`) so the lexer's output
    // is genuinely consumed as tokens, not re-tokenized as source text.
    let stream_path = temp.path().join("token_stream.omni");
    let all_kinds: Vec<u8> = interp_ints.iter().step_by(3).map(|&n| n as u8).collect();
    assert!(
        all_kinds.iter().all(|&k| k <= 122),
        "every lexer token kind must be a valid lexer kind (0-122), got {:?}",
        all_kinds
    );
    // Only kinds 0-41 (idents, literals, operators, EOF) can be parsed as a
    // program fragment by the parser's source-bytes mode; keyword kinds 42-122
    // are structural and don't form valid programs in arbitrary sequences.
    let token_kinds: Vec<u8> = all_kinds.into_iter().filter(|&k| k <= 41).collect();
    assert!(!token_kinds.is_empty(), "lexer must emit at least one parser-safe token kind");
    std::fs::write(&stream_path, &token_kinds).expect("write token stream");

    // Parser under interpreter with source-bytes override.
    let interp_parse = Command::new(DRIVER)
        .arg("--source-bytes")
        .arg(&stream_path)
        .arg(&parser)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        interp_parse.status.success(),
        "interpreter parser (chained) must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_parse.stdout),
        String::from_utf8_lossy(&interp_parse.stderr)
    );
    let interp_value = extract_printed_int(&String::from_utf8_lossy(&interp_parse.stdout));

    // Native path: lexer stream must agree natively, then parser natively.
    let object = temp.path().join("parser.o");
    let executable = temp.path().join("parser");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg("--source-bytes")
        .arg(&stream_path)
        .arg(&parser)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        native_output.status.success(),
        "native parser compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native parser link failed");

    // Native lexer stream (used as sanity that stream is deterministic).
    let native_lexer = temp.path().join("lexer");
    let native_lexer_obj = temp.path().join("lexer.o");
    let native_lexer_out = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&native_lexer_obj)
        .arg(&lexer)
        .current_dir(&workspace_root)
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");
    assert!(
        native_lexer_out.status.success(),
        "native lexer compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_lexer_out.stdout),
        String::from_utf8_lossy(&native_lexer_out.stderr)
    );
    let native_lexer_link = Command::new("cc")
        .arg(&native_lexer_obj)
        .arg("-o")
        .arg(&native_lexer)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(native_lexer_link.success(), "native lexer link failed");
    let native_lexer_run =
        Command::new(&native_lexer).output().expect("linked native lexer must run");
    let native_ints = extract_all_ints(&String::from_utf8_lossy(&native_lexer_run.stdout));
    assert_eq!(
        interp_ints, native_ints,
        "interpreter and native lexer token streams disagree in chain test"
    );

    // Native parser run with source-bytes override.
    let native_parse_run =
        Command::new(&executable).output().expect("linked native parser must run");
    let native_value = extract_printed_int(&String::from_utf8_lossy(&native_parse_run.stdout));

    assert_eq!(
        native_value, interp_value,
        "interpreter and native chained parser disagree:\ninterpreter: {interp_value}\nnative: {native_value}"
    );
}

/// The lexer now emits kind 39 (StringLiteral), kind 40 (CharLiteral), and
/// kind 41 (FloatLiteral); the parser's token-stream mode must accept and
/// parse them as literals. Feed a lexer source modified to contain string,
/// char, and float literals through the lexer->parser chain under both
/// backends and assert agreement.
#[test]
fn test_self_host_lexer_to_parser_chain_with_string_char_and_float_literals_agrees() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let lexer = workspace_root.join("compiler").join("omni-selfhost").join("lexer.omni");
    let parser = workspace_root.join("compiler").join("omni-selfhost").join("parser.omni");
    let temp = TempTestDir::new("lexer_parser_chain_literals");
    let lexer_src = std::fs::read_to_string(&lexer).expect("read self-hosted lexer source");

    // Insert a string literal, a char literal, and a float literal into main()
    // so the lexer emits kinds 39, 40, and 41 when scanning its own source.
    let with_literals = lexer_src.replace(
        "    let mut cursor = 0;\n    let mut start = 0;\n",
        "    let mut cursor = 0;\n    let mut start = 0;\n    \"hello\";\n    'a';\n    3.14;\n",
    );
    assert_ne!(with_literals, lexer_src, "string, char, and float literals must be inserted");

    fn run_lexer_on(workspace_root: &Path, source: &str, native: bool) -> Vec<i64> {
        let temp = TempTestDir::new("lexer_chain_literal");
        let path = temp.source("lexer_variant.omni", source);
        if !native {
            let output = Command::new(DRIVER)
                .arg(&path)
                .current_dir(workspace_root)
                .output()
                .expect("driver must be launchable");
            assert!(
                output.status.success(),
                "lexer must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let mut ints = extract_all_ints(&String::from_utf8_lossy(&output.stdout));
            assert!(!ints.is_empty(), "lexer must print a token stream");
            ints.pop(); // drop trailing "Exit code: N" from interpreter
            return ints;
        }

        let object = temp.path().join("lexer.o");
        let executable = temp.path().join("lexer");
        let native_output = Command::new(DRIVER)
            .arg("--native")
            .arg("--output")
            .arg(&object)
            .arg(&path)
            .current_dir(workspace_root)
            .output()
            .expect("driver must be launchable");
        assert!(
            native_output.status.success(),
            "native lexer compilation must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&native_output.stdout),
            String::from_utf8_lossy(&native_output.stderr)
        );
        let link_status = Command::new("cc")
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .status()
            .expect("system C linker is required for native differential execution");
        assert!(link_status.success(), "native lexer link failed");
        let run = Command::new(&executable).output().expect("native lexer must run");
        assert!(
            run.status.success(),
            "native lexer execution must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        let ints = extract_all_ints(&String::from_utf8_lossy(&run.stdout));
        assert!(!ints.is_empty(), "lexer must print a token stream");
        ints
    }

    let kinds = |ints: &Vec<i64>| ints.iter().step_by(3).copied().collect::<Vec<i64>>();

    // Interpreter: modified lexer source must emit kinds 39, 40, and 41.
    let lit_interp = run_lexer_on(&workspace_root, &with_literals, false);
    assert!(
        kinds(&lit_interp).contains(&39),
        "interpreter must emit StringLiteral kind 39, got {:?}",
        kinds(&lit_interp)
    );
    assert!(
        kinds(&lit_interp).contains(&40),
        "interpreter must emit CharLiteral kind 40, got {:?}",
        kinds(&lit_interp)
    );
    assert!(
        kinds(&lit_interp).contains(&41),
        "interpreter must emit FloatLiteral kind 41, got {:?}",
        kinds(&lit_interp)
    );

    // Native: same kinds must appear and agree with interpreter.
    let lit_native = run_lexer_on(&workspace_root, &with_literals, true);
    assert_eq!(
        kinds(&lit_native),
        kinds(&lit_interp),
        "interpreter/native must agree on string/char/float literal token kinds"
    );

    // Build the token-kind stream from the lexer output and feed it to the
    // parser via --source-bytes under both backends.
    let all_kinds: Vec<u8> = lit_interp.iter().step_by(3).map(|&n| n as u8).collect();
    assert!(
        all_kinds.iter().all(|&k| k <= 122),
        "every lexer token kind must be a valid lexer kind (0-122), got {:?}",
        all_kinds
    );
    // Only kinds 0-41 (idents, literals, operators, EOF) can be parsed as a
    // program fragment by the parser's source-bytes mode; keyword kinds 42-122
    // are structural and don't form valid programs in arbitrary sequences.
    let token_kinds: Vec<u8> = all_kinds.into_iter().filter(|&k| k <= 41).collect();
    assert!(!token_kinds.is_empty(), "lexer must emit at least one parser-safe token kind");
    let stream_path = temp.path().join("token_stream.omni");
    std::fs::write(&stream_path, &token_kinds).expect("write token stream");

    let run_parser = |native: bool| -> i64 {
        let wr = workspace_root.clone();
        if !native {
            let output = Command::new(DRIVER)
                .arg("--source-bytes")
                .arg(&stream_path)
                .arg(&parser)
                .current_dir(&wr)
                .output()
                .expect("driver must be launchable");
            assert!(
                output.status.success(),
                "interpreter parser (chained with literals) must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            extract_printed_int(&String::from_utf8_lossy(&output.stdout))
        } else {
            let object = temp.path().join("parser.o");
            let executable = temp.path().join("parser");
            let native_output = Command::new(DRIVER)
                .arg("--native")
                .arg("--output")
                .arg(&object)
                .arg("--source-bytes")
                .arg(&stream_path)
                .arg(&parser)
                .current_dir(&wr)
                .output()
                .expect("driver must be launchable");
            assert!(
                native_output.status.success(),
                "native parser compilation (chained with literals) must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&native_output.stdout),
                String::from_utf8_lossy(&native_output.stderr)
            );
            let link_status = Command::new("cc")
                .arg(&object)
                .arg("-o")
                .arg(&executable)
                .status()
                .expect("system C linker is required for native differential execution");
            assert!(link_status.success(), "native parser link failed");
            let run = Command::new(&executable).output().expect("linked native parser must run");
            extract_printed_int(&String::from_utf8_lossy(&run.stdout))
        }
    };

    let interp_value = run_parser(false);
    let native_value = run_parser(true);
    assert_eq!(
        native_value, interp_value,
        "interpreter and native chained parser with string/char/float literals disagree:\ninterpreter: {interp_value}\nnative: {native_value}"
    );
}

#[test]
fn test_field_read_after_move_of_another_binding_succeeds() {
    // `let q = p;` moves `p` into `q`; reading `q.x` must succeed since `q`
    // owns the value.
    let temp = TempTestDir::new("field_read_after_move");
    let source = temp.source(
        "field_read_after_move.omni",
        "struct Point { x: i64, y: i64, }\n\
         fn main() -> i64 {\n\
             let p = Point { x: 3, y: 4 };\n\
             let q = p;\n\
             return q.x + q.y;\n\
         }\n",
    );
    let output = Command::new(DRIVER)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("Cargo-provided omni-driver executable must be launchable");

    assert!(
        output.status.success(),
        "field read after move must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("Exit code: 7"),
        "driver did not compute q.x + q.y: {}",
        String::from_utf8_lossy(&output.stdout)
    );
}

/// `input_i64(index)` reads 8 little-endian bytes at `index` from the source
/// bytes (overridden via `--source-bytes`) and returns them as an i64, or 0
/// when fewer than 8 bytes remain. Verify interpreter and native agree on the
/// value read at an in-bounds offset, a non-zero offset, and out of bounds.
#[test]
fn test_input_i64_reads_little_endian_word_from_source_bytes() {
    let bytes: Vec<u8> = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    let expected_at_0 = i64::from_le_bytes([1, 2, 3, 4, 5, 6, 7, 8]);
    let expected_at_2 = i64::from_le_bytes([3, 4, 5, 6, 7, 8, 9, 10]);

    let temp = TempTestDir::new("input_i64");
    let fixture = temp.path().join("fixture.bin");
    std::fs::write(&fixture, &bytes).expect("write fixture bytes");

    let program = "fn main() -> i64 {\n\
         let v0 = input_i64(0);\n\
         let v2 = input_i64(2);\n\
         let vob = input_i64(100);\n\
         print_int(v0);\n\
         print_int(v2);\n\
         print_int(vob);\n\
         return 0;\n\
         }\n"
    .to_string();
    let source = temp.source("input_i64.omni", &program);

    // Interpreter: --source-bytes overrides the input builtins' source bytes.
    let interp_output = Command::new(DRIVER)
        .arg("--source-bytes")
        .arg(&fixture)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("driver must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter input_i64 must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let mut interp_ints: Vec<i64> =
        extract_all_ints(&String::from_utf8_lossy(&interp_output.stdout));
    interp_ints.pop(); // drop trailing "Exit code: 0"
    assert_eq!(
        interp_ints,
        vec![expected_at_0, expected_at_2, 0],
        "interpreter input_i64 results mismatch: {:?}",
        interp_ints
    );

    // Native: compile with --source-bytes, link, run, compare stdout ints.
    let object = temp.path().join("input_i64.o");
    let executable = temp.path().join("input_i64");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg("--source-bytes")
        .arg(&fixture)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("driver must be launchable");
    assert!(
        native_output.status.success(),
        "native input_i64 compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native input_i64 link failed");
    let native_run = Command::new(&executable).output().expect("linked native input_i64 must run");
    let native_ints: Vec<i64> = extract_all_ints(&String::from_utf8_lossy(&native_run.stdout));
    assert_eq!(
        native_ints,
        vec![expected_at_0, expected_at_2, 0],
        "native input_i64 results mismatch: {:?}",
        native_ints
    );
    assert_eq!(native_ints, interp_ints, "interpreter and native input_i64 disagree");
}

/// Independent source-byte verification that does not invoke `print_int`.
/// Uses the ten-byte fixture [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], calls
/// `input_i64(0)` and `input_i64(2)`, compares against the expected little
/// endian values, and returns a distinctive exit code (17 on success, 31 on
/// failure). Compares interpreter and native process exit codes rather than
/// printed output, isolating the embedded-data access path from the printing
/// ABI.
#[test]
fn test_input_i64_source_bytes_exit_code() {
    let bytes: Vec<u8> = vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
    let expected_at_0 = i64::from_le_bytes([1, 2, 3, 4, 5, 6, 7, 8]); // 578437695752307201
    let expected_at_2 = i64::from_le_bytes([3, 4, 5, 6, 7, 8, 9, 10]); // 723118041428460547

    let temp = TempTestDir::new("input_i64_exit");
    let fixture = temp.path().join("fixture.bin");
    std::fs::write(&fixture, &bytes).expect("write fixture bytes");

    let program = format!(
        "fn main() -> i64 {{\n\
         let v0 = input_i64(0);\n\
         let v2 = input_i64(2);\n\
         if v0 == {} && v2 == {} {{\n\
             return 17;\n\
         }} else {{\n\
             return 31;\n\
         }}\n\
         }}\n",
        expected_at_0, expected_at_2
    );
    let source = temp.source("input_i64_exit.omni", &program);

    // Interpreter: --source-bytes overrides the input builtins' source bytes.
    // The interpreter driver prints "Exit code: N" to stdout and always
    // exits with process code 0; the return value is in the printed line.
    let interp_output = Command::new(DRIVER)
        .arg("--source-bytes")
        .arg(&fixture)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("driver must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter input_i64_exit must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let interp_stdout = String::from_utf8_lossy(&interp_output.stdout);
    let interp_exit = interp_stdout
        .lines()
        .find_map(|line| line.trim().strip_prefix("Exit code: "))
        .and_then(|s| s.parse::<i32>().ok())
        .expect("interpreter must print 'Exit code: N'");

    // Native: compile with --source-bytes, link, run, compare exit codes.
    let object = temp.path().join("input_i64_exit.o");
    let executable = temp.path().join("input_i64_exit");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg("--source-bytes")
        .arg(&fixture)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("driver must be launchable");
    assert!(
        native_output.status.success(),
        "native input_i64_exit compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native input_i64_exit link failed");
    let native_run =
        Command::new(&executable).output().expect("linked native input_i64_exit must run");
    let native_exit = native_run.status.code().expect("native exit code");

    assert_eq!(
        interp_exit, native_exit,
        "interpreter and native input_i64_exit exit codes disagree"
    );
    assert_eq!(interp_exit, 17, "input_i64_exit should return 17 on success, got {}", interp_exit);
}

/// `print_int` exact-output tests: verify each integer is printed as signed
/// decimal followed by a newline, under both interpreter and native backends.
/// Includes zero, positive, negative, i64::MAX and i64::MIN (the latter
/// exercises unsigned magnitude handling so negating i64::MIN cannot overflow).
#[test]
fn test_print_int_exact_output_zero() {
    test_print_int_exact("0", 0, "0");
}

#[test]
fn test_print_int_exact_output_positive() {
    test_print_int_exact("42", 42, "42");
}

#[test]
fn test_print_int_exact_output_negative() {
    test_print_int_exact("-7", -7, "-7");
}

#[test]
fn test_print_int_exact_output_i64_max() {
    test_print_int_exact("i64_MAX", i64::MAX, "9223372036854775807");
}

#[test]
fn test_print_int_exact_output_i64_min() {
    // Construct i64::MIN without overflow: `-9223372036854775807 - 1`.
    // The literal `-9223372036854775807` fits in i64, and subtracting 1
    // gives the minimum without intermediate overflow.
    let min_expr = "-9223372036854775807 - 1";
    test_print_int_expr("i64_MIN", min_expr, "-9223372036854775808");
}

/// Shared helper: print a single `i64` under both backends and assert exact
/// printed output. `label` names the case for diagnostics; `value` is the
/// Omni literal; `expected` is the exact decimal text `print_int` must emit
/// (without the trailing newline, which `print_int` appends).
fn test_print_int_exact(label: &str, value: i64, expected: &str) {
    let temp = TempTestDir::new(format!("print_int_{label}").as_str());
    let source = temp.source(
        "print_int_exact.omni",
        &format!("fn main() -> i64 {{\n    print_int({value});\n    return 0;\n}}\n"),
    );

    // Interpreter prints the value followed by a newline, then the driver
    // reports the program result. Assert the exact stdout bytes: a substring
    // check is vacuous for 0 (the driver's "Exit code: 0" line alone contains
    // "0") and would accept extra, missing, or mis-ordered output.
    let interp_output = Command::new(DRIVER)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("driver must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter print_int({label}) must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let interp_stdout = String::from_utf8_lossy(&interp_output.stdout);
    assert_eq!(
        interp_stdout,
        format!("{expected}\nExit code: 0\n"),
        "interpreter print_int({label}) must print exactly {expected:?} and a newline, \
         followed by the driver result line"
    );

    // Native: compile, link, run, capture stdout.
    let object = temp.path().join("print_int_exact.o");
    let executable = temp.path().join("print_int_exact");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("driver must be launchable");
    assert!(
        native_output.status.success(),
        "native print_int({label}) compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native print_int({label}) link failed");
    let native_run =
        Command::new(&executable).output().expect("linked native print_int({label}) must run");
    assert_eq!(
        native_run.status.code(),
        Some(0),
        "native print_int({label}) must exit with code 0"
    );
    // The native binary is a C program linked against the host CRT. On Windows
    // the CRT's stdout is a text-mode stream, so the '\n' written by
    // `print_int` is translated to "\r\n"; on Unix-like hosts it stays "\n".
    // The interpreter runs in-process and always writes "\n". Normalize the
    // host newline convention before comparing, so this assertion checks
    // Omni's output (the exact digits, exactly one trailing newline, and
    // nothing else) rather than the platform's line-ending policy.
    let native_stdout = String::from_utf8_lossy(&native_run.stdout).replace("\r\n", "\n");
    assert_eq!(
        native_stdout,
        format!("{expected}\n"),
        "native print_int({label}) must print exactly {expected:?} and a newline"
    );
}

/// Shared helper: print an expression under both backends and assert exact
/// printed output. Used for edge cases like i64::MIN that cannot be expressed
/// as a literal without overflow.
fn test_print_int_expr(label: &str, expr: &str, expected: &str) {
    let temp = TempTestDir::new(format!("print_int_{label}").as_str());
    let source = temp.source(
        "print_int_exact.omni",
        &format!("fn main() -> i64 {{\n    print_int({expr});\n    return 0;\n}}\n"),
    );

    // Interpreter prints "Exit code: 0" to stdout and exits 0.
    let interp_output = Command::new(DRIVER)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("driver must be launchable");
    assert!(
        interp_output.status.success(),
        "interpreter print_int({label}) must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_output.stdout),
        String::from_utf8_lossy(&interp_output.stderr)
    );
    let interp_stdout = String::from_utf8_lossy(&interp_output.stdout);
    assert_eq!(
        interp_stdout,
        format!("{expected}\nExit code: 0\n"),
        "interpreter print_int({label}) must print exactly {expected:?} and a newline, \
         followed by the driver result line"
    );

    // Native: compile, link, run, capture stdout.
    let object = temp.path().join("print_int_exact.o");
    let executable = temp.path().join("print_int_exact");
    let native_output = Command::new(DRIVER)
        .arg("--native")
        .arg("--output")
        .arg(&object)
        .arg(&source)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("driver must be launchable");
    assert!(
        native_output.status.success(),
        "native print_int({label}) compilation must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&native_output.stdout),
        String::from_utf8_lossy(&native_output.stderr)
    );
    let link_status = Command::new("cc")
        .arg(&object)
        .arg("-o")
        .arg(&executable)
        .status()
        .expect("system C linker is required for native differential execution");
    assert!(link_status.success(), "native print_int({label}) link failed");
    let native_run =
        Command::new(&executable).output().expect("linked native print_int({label}) must run");
    assert_eq!(
        native_run.status.code(),
        Some(0),
        "native print_int({label}) must exit with code 0"
    );
    // See `test_print_int_exact` for why the host newline convention is
    // normalized before the exact-output comparison.
    let native_stdout = String::from_utf8_lossy(&native_run.stdout).replace("\r\n", "\n");
    assert_eq!(
        native_stdout,
        format!("{expected}\n"),
        "native print_int({label}) must print exactly {expected:?} and a newline"
    );
}

/// End-to-end self-hosted component chaining: the names resolver's output
/// (2550016) is encoded as 8 little-endian bytes and fed as the input_i64
/// seed to chain_seed.omni via --source-bytes, under both backends. Verifies
/// that one self-hosted component's output can genuinely seed another
/// component's input, with interpreter/native agreement.
#[test]
fn test_self_host_names_to_chain_seed_chain_agrees() {
    let workspace_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let names = workspace_root.join("compiler").join("omni-selfhost").join("names.omni");
    let chain_seed = workspace_root.join("compiler").join("omni-selfhost").join("chain_seed.omni");
    let temp = TempTestDir::new("names_chain_seed");

    // Step 1: run names under the interpreter to get its output seed.
    let interp_names = Command::new(DRIVER)
        .arg(&names)
        .current_dir(&workspace_root)
        .output()
        .expect("driver must be launchable");
    assert!(
        interp_names.status.success(),
        "interpreter names must succeed: stdout={} stderr={}",
        String::from_utf8_lossy(&interp_names.stdout),
        String::from_utf8_lossy(&interp_names.stderr)
    );
    let names_ints: Vec<i64> = extract_all_ints(&String::from_utf8_lossy(&interp_names.stdout));
    assert!(
        !names_ints.is_empty(),
        "names must print a result: {}",
        String::from_utf8_lossy(&interp_names.stdout)
    );
    let names_seed = names_ints[0];
    assert_eq!(
        names_seed, 2550016,
        "names resolver must produce the expected seed 2550016, got {names_seed}"
    );

    // Encode the names seed as 8 little-endian bytes for chain_seed's input_i64(0).
    let seed_bytes: Vec<u8> = names_seed.to_le_bytes().to_vec();
    let seed_file = temp.path().join("seed.bin");
    std::fs::write(&seed_file, &seed_bytes).expect("write seed bytes");

    // Step 2: run chain_seed with the names seed as source-bytes, under both
    // backends, and assert agreement on both printed values (seed and seed+12345).
    let expected_second = names_seed + 12345;

    let run_chain_seed = |native: bool| -> Vec<i64> {
        if !native {
            let output = Command::new(DRIVER)
                .arg("--source-bytes")
                .arg(&seed_file)
                .arg(&chain_seed)
                .current_dir(&workspace_root)
                .output()
                .expect("driver must be launchable");
            assert!(
                output.status.success(),
                "interpreter chain_seed must succeed: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let mut ints = extract_all_ints(&String::from_utf8_lossy(&output.stdout));
            ints.pop(); // drop trailing "Exit code: 0"
            return ints;
        }

        let object = temp.path().join("chain_seed.o");
        let executable = temp.path().join("chain_seed");
        let native_output = Command::new(DRIVER)
            .arg("--native")
            .arg("--output")
            .arg(&object)
            .arg("--source-bytes")
            .arg(&seed_file)
            .arg(&chain_seed)
            .current_dir(&workspace_root)
            .output()
            .expect("driver must be launchable");
        assert!(
            native_output.status.success(),
            "native chain_seed compilation must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&native_output.stdout),
            String::from_utf8_lossy(&native_output.stderr)
        );
        let link_status = Command::new("cc")
            .arg(&object)
            .arg("-o")
            .arg(&executable)
            .status()
            .expect("system C linker is required for native differential execution");
        assert!(link_status.success(), "native chain_seed link failed");
        let run = Command::new(&executable).output().expect("linked native chain_seed must run");
        assert!(
            run.status.success(),
            "native chain_seed execution must succeed: stdout={} stderr={}",
            String::from_utf8_lossy(&run.stdout),
            String::from_utf8_lossy(&run.stderr)
        );
        extract_all_ints(&String::from_utf8_lossy(&run.stdout))
    };

    let interp_chain = run_chain_seed(false);
    let native_chain = run_chain_seed(true);

    assert_eq!(
        interp_chain,
        vec![names_seed, expected_second],
        "interpreter chain_seed must print [seed, seed+12345], got {:?}",
        interp_chain
    );
    assert_eq!(
        native_chain, interp_chain,
        "interpreter and native chain_seed disagree:\ninterpreter: {:?}\nnative: {:?}",
        interp_chain, native_chain
    );
}
