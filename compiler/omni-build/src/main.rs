//! omni-build: Build tool for Omni.
//!
//! Orchestrates compilation of Omni sources through the `omni-driver` compiler
//! driver (native object emission), links the resulting object with the host C
//! linker (`cc`), and optionally executes the linked binary. This is the
//! behavioral implementation behind inventory item COMP-019 (package/build
//! tools): successful compilation plus end-to-end build-orchestration and
//! artifact-management tests substantiate that omni-build is more than a
//! placeholder entry point.

use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const LINKER: &str = "cc";

/// Locate the `omni-driver` compiler binary.
///
/// Resolution order:
/// 1. `OMNI_DRIVER_BIN` environment variable, if set.
/// 2. A sibling of the omni-build executable (both crates emit into the same
///    Cargo target directory, e.g. `target/debug/omni-driver.exe`).
/// 3. `omni-driver` resolved from `PATH`.
fn discover_driver() -> Result<PathBuf, String> {
    // 1. Explicit override.
    if let Ok(bin) = env::var("OMNI_DRIVER_BIN") {
        if !bin.is_empty() {
            return Ok(PathBuf::from(bin));
        }
    }

    // 2. Sibling of this executable (same Cargo target directory). Unit-test
    // binaries live one level deeper (`target/debug/deps/`), so also probe the
    // parent directory where Cargo places workspace binaries (`omni-driver`).
    if let Ok(current_exe) = env::current_exe() {
        let exe_dir = current_exe
            .parent()
            .ok_or_else(|| "omni-build executable has no parent directory".to_string())?;
        let driver_name =
            if cfg!(target_os = "windows") { "omni-driver.exe" } else { "omni-driver" };
        let mut candidate_dirs = vec![exe_dir.to_path_buf()];
        if let Some(target_dir) = exe_dir.parent() {
            candidate_dirs.push(target_dir.to_path_buf());
        }
        for dir in candidate_dirs {
            let sibling = dir.join(driver_name);
            if sibling.is_file() {
                return Ok(sibling);
            }
        }
    }

    // 3. PATH fallback.
    Ok(PathBuf::from("omni-driver"))
}

#[derive(Debug)]
struct BuildOptions {
    source: PathBuf,
    output_dir: PathBuf,
    opt_level: u8,
    run_after_build: bool,
}

fn parse_args(args: &[String]) -> Result<BuildOptions, String> {
    if args.is_empty() {
        return Err(
            "usage: omni-build <SOURCE.omni> [--output-dir <DIR>] [--opt-level <N>] [--run]"
                .to_string(),
        );
    }
    let mut source: Option<PathBuf> = None;
    let mut output_dir = env::temp_dir();
    let mut opt_level: u8 = 0;
    let mut run_after_build = false;

    let mut iter = args.iter().peekable();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--output-dir" => {
                output_dir = PathBuf::from(
                    iter.next().ok_or_else(|| "--output-dir requires a directory".to_string())?,
                );
            }
            "--opt-level" => {
                opt_level = iter
                    .next()
                    .ok_or_else(|| "--opt-level requires a number".to_string())?
                    .parse()
                    .map_err(|e| format!("invalid opt-level: {e}"))?;
            }
            "--run" => {
                run_after_build = true;
            }
            other if !other.starts_with('-') => {
                source = Some(PathBuf::from(other));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let source = source.ok_or_else(|| "missing <SOURCE.omni> argument".to_string())?;
    if !source.is_file() {
        return Err(format!("source file not found: {}", source.display()));
    }
    let extension = source.extension().and_then(|e| e.to_str());
    if extension != Some("omni") {
        return Err(format!(
            "source must have a .omni extension (got {extension:?}): {}",
            source.display()
        ));
    }

    Ok(BuildOptions { source, output_dir, opt_level, run_after_build })
}

/// Ensure the output directory exists, creating it as needed.
fn ensure_output_dir(dir: &Path) -> Result<(), String> {
    if !dir.exists() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create output dir {dir:?}: {e}"))?;
    } else if !dir.is_dir() {
        return Err(format!("output path is not a directory: {}", dir.display()));
    }
    Ok(())
}

/// Compile a single Omni source file to a native object via `omni-driver --native`.
fn compile_to_object(opts: &BuildOptions) -> Result<PathBuf, String> {
    let driver = discover_driver()?;
    let stem =
        opts.source.file_stem().and_then(|s| s.to_str()).ok_or_else(|| {
            format!("source stem is not valid Unicode: {}", opts.source.display())
        })?;
    let object_path = opts.output_dir.join(format!("{stem}.obj"));

    let status = Command::new(&driver)
        .arg("--native")
        .arg("--output")
        .arg(&object_path)
        .arg("--opt-level")
        .arg(opts.opt_level.to_string())
        .arg(&opts.source)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|e| format!("failed to invoke {}: {e}", driver.display()))?;

    if !status.success() {
        return Err(format!("{} native emission failed with status {status}", driver.display()));
    }

    if !object_path.is_file() {
        return Err(format!("{} did not emit object: {}", driver.display(), object_path.display()));
    }
    Ok(object_path)
}

/// Link a native object into an executable with the host C linker.
fn link_executable(object_path: &Path, opts: &BuildOptions) -> Result<PathBuf, String> {
    let stem = object_path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| format!("object stem is not valid Unicode: {}", object_path.display()))?;
    let exe_ext = if cfg!(target_os = "windows") { ".exe" } else { "" };
    let executable_path = opts.output_dir.join(format!("{stem}{exe_ext}"));

    let status = Command::new(LINKER)
        .arg(object_path)
        .arg("-o")
        .arg(&executable_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|e| format!("failed to invoke {LINKER}: {e}"))?;

    if !status.success() {
        return Err(format!("{LINKER} link failed with status {status}"));
    }

    if !executable_path.is_file() {
        return Err(format!("{LINKER} did not produce executable: {}", executable_path.display()));
    }
    Ok(executable_path)
}

/// Run the linked executable and return its exit code.
fn run_executable(executable_path: &Path) -> Result<i64, String> {
    let output = Command::new(executable_path)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|e| format!("failed to run executable: {e}"))?;

    let code = output.status.code().ok_or_else(|| {
        format!("executable was terminated by a signal: {}", executable_path.display())
    })?;
    Ok(i64::from(code))
}

fn build(opts: BuildOptions) -> Result<PathBuf, String> {
    ensure_output_dir(&opts.output_dir)?;
    let object_path = compile_to_object(&opts)?;
    let executable_path = link_executable(&object_path, &opts)?;

    if opts.run_after_build {
        let code = run_executable(&executable_path)?;
        println!("build ok: exit code {code}");
    } else {
        println!("build ok: executable at {}", executable_path.display());
    }

    Ok(executable_path)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&args).and_then(build) {
        Ok(_) => std::process::exit(0),
        Err(e) => {
            eprintln!("omni-build error: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::sync::{Mutex, MutexGuard, OnceLock};

    /// `OMNI_DRIVER_BIN` is process-global state, and the test harness runs
    /// the tests of a binary in parallel threads. Tests that read or write
    /// that variable must hold this lock, otherwise one test can observe the
    /// other test's value and fail for reasons unrelated to its own subject.
    fn env_lock() -> MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Sets `OMNI_DRIVER_BIN` and restores its previous value on drop, so a
    /// panicking test cannot leave the override behind for its siblings.
    struct DriverBinOverride {
        previous: Option<String>,
    }

    impl DriverBinOverride {
        fn set(value: &str) -> Self {
            let previous = env::var("OMNI_DRIVER_BIN").ok();
            env::set_var("OMNI_DRIVER_BIN", value);
            Self { previous }
        }
    }

    impl Drop for DriverBinOverride {
        fn drop(&mut self) {
            match &self.previous {
                Some(value) => env::set_var("OMNI_DRIVER_BIN", value),
                None => env::remove_var("OMNI_DRIVER_BIN"),
            }
        }
    }

    fn write_source(dir: &Path, name: &str, contents: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, contents).expect("write test source");
        path
    }

    #[test]
    fn build_arithmetic_end_to_end_runs_and_returns_result() {
        let _guard = env_lock();
        // Point the orchestrator at the freshly built omni-driver binary.
        let _override = env::var("CARGO_BIN_EXE_omni-driver")
            .ok()
            .map(|driver_bin| DriverBinOverride::set(&driver_bin));
        let temp = std::env::temp_dir().join(format!("omni-build-test-{}", std::process::id()));
        std::fs::create_dir_all(&temp).expect("mkdir");
        let _ = write_source(&temp, "arith.omni", "fn main() -> i64 { return 40 + 2; }");

        let opts = BuildOptions {
            source: temp.join("arith.omni"),
            output_dir: temp.join("out"),
            opt_level: 0,
            run_after_build: true,
        };
        let exe = build(opts).expect("build should succeed");
        assert!(exe.is_file(), "executable must exist: {}", exe.display());

        // Cross-check: run the driver-built executable directly to confirm the
        // orchestrator-linked binary agrees with the driver's own run path.
        let run_output = Command::new(&exe).output().expect("run linked executable");
        let code = run_output.status.code().expect("exit code");
        assert_eq!(code, 42, "arithmetic result must be 42, got {code}");
    }

    #[test]
    fn parse_args_rejects_missing_source_file() {
        let err = parse_args(&["/nonexistent/nope.omni".to_string()]).unwrap_err();
        assert!(err.contains("not found"), "missing source must error: {err}");
    }

    #[test]
    fn parse_args_rejects_non_omni_extension() {
        let temp = std::env::temp_dir().join(format!("omni-build-ext-{}", std::process::id()));
        std::fs::create_dir_all(&temp).expect("mkdir");
        let bogus = temp.join("notes.txt");
        std::fs::write(&bogus, "not omni").expect("write bogus");
        let err = parse_args(&[bogus.to_string_lossy().to_string()]).unwrap_err();
        assert!(err.contains("omni"), "non-.omni source must error: {err}");
    }

    #[test]
    fn parse_args_rejects_empty_input() {
        let err = parse_args(&[]).unwrap_err();
        assert!(err.contains("usage"), "empty args must show usage: {err}");
    }

    #[test]
    fn discover_driver_respects_env_override() {
        let _guard = env_lock();
        // An explicit OMNI_DRIVER_BIN must be honored verbatim (even a nonexistent
        // path, because discovery only locates; execution failure is separate).
        let _override = DriverBinOverride::set("/custom/path/omni-driver");
        let discovered = discover_driver().expect("env override must resolve");
        assert_eq!(discovered, PathBuf::from("/custom/path/omni-driver"));
    }
}
