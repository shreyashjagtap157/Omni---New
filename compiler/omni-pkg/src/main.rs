//! omni-pkg: Package management tool for Omni.
//!
//! Provides package creation, manifest handling, and build orchestration
//! delegation to `omni-build`. This is the package half of inventory item
//! COMP-019 (package/build tools); `omni-build` covers the build half.
//!
//! The manifest format is a small key/value format so that `omni-pkg`
//! itself has no runtime dependencies beyond the standard library and can
//! be built by the Rust trust seed. Packages may declare dependencies via
//! the optional `deps` key; resolution validates each declared dependency
//! name without requiring network access.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const MANIFEST_NAME: &str = "omni-pkg.toml";

/// A parsed package manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Manifest {
    name: String,
    version: String,
    sources: Vec<PathBuf>,
    deps: Vec<String>,
}

/// A validation error encountered while loading or checking a manifest.
#[derive(Debug)]
enum PkgError {
    Io(String),
    Manifest(String),
    Command(String),
}

impl std::fmt::Display for PkgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PkgError::Io(e) => write!(f, "I/O error: {e}"),
            PkgError::Manifest(e) => write!(f, "manifest error: {e}"),
            PkgError::Command(e) => write!(f, "command error: {e}"),
        }
    }
}

impl std::error::Error for PkgError {}

fn read_to_string(path: &Path) -> Result<String, PkgError> {
    fs::read_to_string(path).map_err(|e| PkgError::Io(format!("{path:?}: {e}")))
}

fn parse_manifest(text: &str, path: &Path) -> Result<Manifest, PkgError> {
    let mut name: Option<String> = None;
    let mut version: Option<String> = None;
    let mut sources: Vec<PathBuf> = Vec::new();
    let mut deps: Vec<String> = Vec::new();

    for (lineno, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some(eq) = line.find('=') else {
            return Err(PkgError::Manifest(format!(
                "{path:?}:{}: expected `key = value`",
                lineno + 1
            )));
        };
        let key = line[..eq].trim();
        let value = line[eq + 1..].trim();
        let value = value.trim_matches('"');
        match key {
            "name" => name = Some(value.to_string()),
            "version" => version = Some(value.to_string()),
            "sources" => {
                // `sources = ["a.omni", "b.omni"]`
                let inner =
                    value.strip_prefix('[').and_then(|v| v.strip_suffix(']')).ok_or_else(|| {
                        PkgError::Manifest(format!(
                            "{path:?}:{}: `sources` must be a list",
                            lineno + 1
                        ))
                    })?;
                for item in inner.split(',') {
                    let item = item.trim().trim_matches('"');
                    if !item.is_empty() {
                        sources.push(PathBuf::from(item));
                    }
                }
            }
            "deps" => {
                // `deps = ["dep-a", "dep-b"]`
                let inner =
                    value.strip_prefix('[').and_then(|v| v.strip_suffix(']')).ok_or_else(|| {
                        PkgError::Manifest(format!(
                            "{path:?}:{}: `deps` must be a list",
                            lineno + 1
                        ))
                    })?;
                for item in inner.split(',') {
                    let item = item.trim().trim_matches('"');
                    if !item.is_empty() {
                        deps.push(item.to_string());
                    }
                }
            }
            other => {
                return Err(PkgError::Manifest(format!(
                    "{path:?}:{}: unknown key `{other}`",
                    lineno + 1
                )))
            }
        }
    }

    let name = name.ok_or_else(|| PkgError::Manifest(format!("{path:?}: missing `name`")))?;
    let version =
        version.ok_or_else(|| PkgError::Manifest(format!("{path:?}: missing `version`")))?;
    if sources.is_empty() {
        return Err(PkgError::Manifest(format!(
            "{path:?}: `sources` must list at least one source file"
        )));
    }

    Ok(Manifest { name, version, sources, deps })
}

/// Locate the package manifest for `dir`, defaulting to `dir/omni-pkg.toml`.
fn manifest_path_for(dir: &Path) -> PathBuf {
    dir.join(MANIFEST_NAME)
}

/// Load and parse the manifest for `dir`.
fn load_manifest(dir: &Path) -> Result<Manifest, PkgError> {
    let path = manifest_path_for(dir);
    let text = read_to_string(&path)?;
    parse_manifest(&text, &path)
}

/// Resolve each manifest source relative to the package directory and confirm
/// every source file exists.
fn resolve_sources(dir: &Path, manifest: &Manifest) -> Result<Vec<PathBuf>, PkgError> {
    let mut resolved = Vec::new();
    for src in &manifest.sources {
        let full = dir.join(src);
        if !full.is_file() {
            return Err(PkgError::Manifest(format!("source file not found: {}", full.display())));
        }
        resolved.push(full);
    }
    Ok(resolved)
}

/// Resolve each declared dependency name. Without a package registry this is a
/// name-validation step: every dependency must be a non-empty package name. A
/// future registry integration would fetch/verify each dependency here.
fn resolve_dependencies(manifest: &Manifest) -> Result<(), PkgError> {
    for dep in &manifest.deps {
        if dep.is_empty() || dep.contains('/') || dep.contains('\\') {
            return Err(PkgError::Manifest(format!("invalid dependency name: `{dep}`")));
        }
    }
    Ok(())
}

/// Create a sample manifest in `dir`.
fn init_package(dir: &Path) -> Result<(), PkgError> {
    if !dir.is_dir() {
        fs::create_dir_all(dir).map_err(|e| PkgError::Io(format!("{dir:?}: {e}")))?;
    }
    let manifest_path = manifest_path_for(dir);
    if manifest_path.exists() {
        return Err(PkgError::Manifest(format!(
            "manifest already exists: {}",
            manifest_path.display()
        )));
    }
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("package").to_string();
    let contents = format!(
        r#"# Omni package manifest
name = "{name}"
version = "0.1.0"
sources = ["src/main.omni"]
"#
    );
    fs::write(&manifest_path, contents)
        .map_err(|e| PkgError::Io(format!("{manifest_path:?}: {e}")))?;
    println!("created {}", manifest_path.display());
    Ok(())
}

/// Validate a package manifest without building.
fn check_package(dir: &Path) -> Result<(), PkgError> {
    let manifest = load_manifest(dir)?;
    resolve_sources(dir, &manifest)?;
    resolve_dependencies(&manifest)?;
    println!(
        "package {} v{} OK ({} source(s), {} dependency(ies))",
        manifest.name,
        manifest.version,
        manifest.sources.len(),
        manifest.deps.len()
    );
    Ok(())
}

/// Locate the `omni-build` binary (sibling of this exe, or PATH).
fn discover_build() -> Result<PathBuf, PkgError> {
    if let Ok(bin) = env::var("OMNI_BUILD_BIN") {
        if !bin.is_empty() {
            return Ok(PathBuf::from(bin));
        }
    }
    if let Ok(current_exe) = env::current_exe() {
        let exe_dir = current_exe.parent().ok_or_else(|| {
            PkgError::Command("omni-pkg executable has no parent directory".to_string())
        })?;
        let build_name = if cfg!(target_os = "windows") { "omni-build.exe" } else { "omni-build" };
        let sibling = exe_dir.join(build_name);
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    Ok(PathBuf::from("omni-build"))
}

/// Build a package by delegating to `omni-build` for each source.
fn build_package(dir: &Path) -> Result<(), PkgError> {
    let manifest = load_manifest(dir)?;
    let sources = resolve_sources(dir, &manifest)?;
    resolve_dependencies(&manifest)?;
    let build = discover_build()?;
    let out_dir = dir.join("target");
    for src in &sources {
        let status = Command::new(&build)
            .arg(src)
            .arg("--output-dir")
            .arg(&out_dir)
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .status()
            .map_err(|e| PkgError::Command(format!("failed to invoke {}: {e}", build.display())))?;
        if !status.success() {
            return Err(PkgError::Command(format!(
                "{} build of {} failed with status {status}",
                build.display(),
                src.display()
            )));
        }
    }
    println!("package {} built OK", manifest.name);
    Ok(())
}

/// Build and run the package's first source via `omni-build --run`.
fn run_package(dir: &Path) -> Result<(), PkgError> {
    let manifest = load_manifest(dir)?;
    let sources = resolve_sources(dir, &manifest)?;
    resolve_dependencies(&manifest)?;
    let build = discover_build()?;
    let out_dir = dir.join("target");
    let src = &sources[0];
    let status = Command::new(&build)
        .arg(src)
        .arg("--output-dir")
        .arg(&out_dir)
        .arg("--run")
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|e| PkgError::Command(format!("failed to invoke {}: {e}", build.display())))?;
    if !status.success() {
        return Err(PkgError::Command(format!(
            "{} run of {} failed with status {status}",
            build.display(),
            src.display()
        )));
    }
    Ok(())
}

#[derive(Debug)]
struct Args {
    subcommand: String,
    arg: Option<PathBuf>,
}

fn parse_args(args: &[String]) -> Result<Args, PkgError> {
    let mut iter = args.iter();
    let subcommand = iter.next().ok_or_else(|| {
        PkgError::Command("usage: omni-pkg <init|check|build|run> [DIR]".to_string())
    })?;
    let arg = iter.next().map(PathBuf::from);
    if iter.next().is_some() {
        return Err(PkgError::Command("too many arguments".to_string()));
    }
    Ok(Args { subcommand: subcommand.clone(), arg })
}

fn run(args: Args) -> Result<(), PkgError> {
    let dir = args.arg.as_deref().unwrap_or(Path::new("."));
    match args.subcommand.as_str() {
        "init" => init_package(dir),
        "check" => check_package(dir),
        "build" => build_package(dir),
        "run" => run_package(dir),
        other => Err(PkgError::Command(format!(
            "unknown subcommand `{other}`; expected init|check|build|run"
        ))),
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    match parse_args(&args).and_then(run) {
        Ok(()) => std::process::exit(0),
        Err(e) => {
            eprintln!("omni-pkg error: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn write_manifest(dir: &Path, contents: &str) {
        let path = manifest_path_for(dir);
        fs::write(&path, contents).expect("write manifest");
    }

    fn write_source(dir: &Path, name: &str, contents: &str) -> PathBuf {
        let src_dir = dir.join("src");
        fs::create_dir_all(&src_dir).expect("mkdir src");
        let path = src_dir.join(name);
        fs::write(&path, contents).expect("write source");
        path
    }

    fn temp_dir(label: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("omni-pkg-test-{label}-{}", std::process::id()));
        fs::create_dir_all(&path).expect("mkdir");
        path
    }

    /// Locate (building if necessary) the `omni-build` binary used by the
    /// build/run integration tests. Returns `None` if it cannot be resolved.
    fn locate_omni_build() -> Option<PathBuf> {
        // 1. Explicit override.
        if let Ok(bin) = env::var("OMNI_BUILD_BIN") {
            if !bin.is_empty() {
                return Some(PathBuf::from(bin));
            }
        }
        // 2. Sibling of this test executable's target dir (`target/debug/`).
        if let Ok(current_exe) = env::current_exe() {
            let target_dir = current_exe.parent()?.parent()?; // <TARGET>/debug
            let build_name =
                if cfg!(target_os = "windows") { "omni-build.exe" } else { "omni-build" };
            let candidate = target_dir.join(build_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        None
    }

    /// Ensure `omni-build` is built and announce its location via
    /// `OMNI_BUILD_BIN` so `build_package`/`run_package` find it.
    fn ensure_omni_build() -> Option<PathBuf> {
        if let Some(bin) = locate_omni_build() {
            return Some(bin);
        }
        // Build omni-build into the shared target dir (offline, path deps only).
        let status =
            Command::new("cargo").args(["build", "-p", "omni-build", "--quiet"]).status().ok()?;
        if !status.success() {
            return None;
        }
        locate_omni_build()
    }

    #[test]
    fn parse_manifest_accepts_valid_manifest() {
        let dir = temp_dir("valid");
        write_manifest(
            &dir,
            r#"name = "demo"\nversion = "1.2.3"\nsources = ["src/main.omni", "src/lib.omni"]"#,
        );
        let manifest = parse_manifest(
            r#"name = "demo"
version = "1.2.3"
sources = ["src/main.omni", "src/lib.omni"]
"#,
            Path::new("omni-pkg.toml"),
        )
        .expect("valid manifest must parse");
        assert_eq!(manifest.name, "demo");
        assert_eq!(manifest.version, "1.2.3");
        assert_eq!(
            manifest.sources,
            vec![PathBuf::from("src/main.omni"), PathBuf::from("src/lib.omni")]
        );
    }

    #[test]
    fn parse_manifest_rejects_missing_name() {
        let err = parse_manifest("version = \"1.0\"\nsources = [\"a.omni\"]", Path::new("x.toml"))
            .unwrap_err();
        assert!(err.to_string().contains("name"), "missing name must error: {err}");
    }

    #[test]
    fn parse_manifest_rejects_empty_sources() {
        let err =
            parse_manifest("name = \"x\"\nversion = \"1.0\"\nsources = []", Path::new("x.toml"))
                .unwrap_err();
        assert!(err.to_string().contains("sources"), "empty sources must error: {err}");
    }

    #[test]
    fn init_package_creates_manifest() {
        let dir = temp_dir("init");
        let target = dir.join("newpkg");
        init_package(&target).expect("init must succeed");
        assert!(manifest_path_for(&target).is_file(), "manifest must be created");
        // Re-init must fail.
        let err = init_package(&target).unwrap_err();
        assert!(err.to_string().contains("already exists"), "re-init must error: {err}");
    }

    #[test]
    fn check_package_validates_manifest_and_sources() {
        let dir = temp_dir("check");
        write_manifest(&dir, "name = \"demo\"\nversion = \"0.1.0\"\nsources = [\"src/main.omni\"]");
        write_source(&dir, "main.omni", "fn main() -> i64 { return 7; }");
        check_package(&dir).expect("valid package must check OK");
    }

    #[test]
    fn check_package_rejects_missing_source() {
        let dir = temp_dir("checkmissing");
        write_manifest(&dir, "name = \"demo\"\nversion = \"0.1.0\"\nsources = [\"src/nope.omni\"]");
        let err = check_package(&dir).unwrap_err();
        assert!(err.to_string().contains("not found"), "missing source must error: {err}");
    }

    #[test]
    fn build_package_delegates_to_omni_build() {
        let Some(build_bin) = ensure_omni_build() else {
            eprintln!("skip: omni-build binary not available");
            return;
        };
        env::set_var("OMNI_BUILD_BIN", build_bin.to_string_lossy().into_owned());
        let dir = temp_dir("build");
        write_manifest(&dir, "name = \"demo\"\nversion = \"0.1.0\"\nsources = [\"src/main.omni\"]");
        write_source(&dir, "main.omni", "fn main() -> i64 { return 40 + 2; }");
        build_package(&dir).expect("build must succeed");
        assert!(dir.join("target").join("main.obj").is_file(), "object must be emitted");
    }

    #[test]
    fn run_package_builds_and_executes() {
        let Some(build_bin) = ensure_omni_build() else {
            eprintln!("skip: omni-build binary not available");
            return;
        };
        env::set_var("OMNI_BUILD_BIN", build_bin.to_string_lossy().into_owned());
        let dir = temp_dir("run");
        write_manifest(&dir, "name = \"demo\"\nversion = \"0.1.0\"\nsources = [\"src/main.omni\"]");
        write_source(&dir, "main.omni", "fn main() -> i64 { return 5 * 6; }");
        run_package(&dir).expect("run must succeed");
        let exe_ext = if cfg!(target_os = "windows") { ".exe" } else { "" };
        let out = dir.join("target").join(format!("main{exe_ext}"));
        assert!(out.is_file(), "executable must exist: {}", out.display());
    }

    #[test]
    fn parse_args_rejects_empty_input() {
        let err = parse_args(&[]).unwrap_err();
        assert!(err.to_string().contains("usage"), "empty args must show usage: {err}");
    }

    #[test]
    fn parse_args_rejects_unknown_subcommand() {
        let args =
            parse_args(&["frobnicate".to_string()]).expect("frobnicate parses as subcommand");
        let err = run(args).unwrap_err();
        assert!(
            err.to_string().contains("unknown subcommand"),
            "unknown subcommand must error: {err}"
        );
    }

    #[test]
    fn parse_manifest_parses_deps() {
        let manifest = parse_manifest(
            r#"name = "demo"
version = "1.0.0"
sources = ["src/main.omni"]
deps = ["dep-a", "dep-b"]
"#,
            Path::new("omni-pkg.toml"),
        )
        .expect("manifest with deps must parse");
        assert_eq!(manifest.deps, vec!["dep-a".to_string(), "dep-b".to_string()]);
    }

    #[test]
    fn resolve_dependencies_rejects_empty_dep_name() {
        let manifest = Manifest {
            name: "x".into(),
            version: "1.0".into(),
            sources: vec![PathBuf::from("a.omni")],
            deps: vec!["".into()],
        };
        let err = resolve_dependencies(&manifest).unwrap_err();
        assert!(
            err.to_string().contains("invalid dependency name"),
            "empty dep name must error: {err}"
        );
    }

    #[test]
    fn resolve_dependencies_rejects_path_like_dep_name() {
        let manifest = Manifest {
            name: "x".into(),
            version: "1.0".into(),
            sources: vec![PathBuf::from("a.omni")],
            deps: vec!["bad/name".into()],
        };
        let err = resolve_dependencies(&manifest).unwrap_err();
        assert!(
            err.to_string().contains("invalid dependency name"),
            "path-like dep name must error: {err}"
        );
    }

    #[test]
    fn check_package_reports_dependencies() {
        let dir = temp_dir("checkdeps");
        write_manifest(
            &dir,
            "name = \"demo\"\nversion = \"0.1.0\"\nsources = [\"src/main.omni\"]\ndeps = [\"lib-a\"]",
        );
        write_source(&dir, "main.omni", "fn main() -> i64 { return 1; }");
        check_package(&dir).expect("valid package with deps must check OK");
    }

    #[test]
    fn check_package_rejects_invalid_dependency() {
        let dir = temp_dir("checkbaddep");
        write_manifest(
            &dir,
            "name = \"demo\"\nversion = \"0.1.0\"\nsources = [\"src/main.omni\"]\ndeps = [\"bad/name\"]",
        );
        write_source(&dir, "main.omni", "fn main() -> i64 { return 1; }");
        let err = check_package(&dir).unwrap_err();
        assert!(
            err.to_string().contains("invalid dependency name"),
            "invalid dep name must error: {err}"
        );
    }
}
