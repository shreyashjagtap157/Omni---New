//! Parity between the driver's command-line interface and the shipped shell
//! completion scripts.
//!
//! `tools/omni-driver/completion.cmd` and `completion.ps1` are user-facing
//! tooling. When they advertise an option the driver does not accept, omit an
//! option it does, or describe an option's behaviour incorrectly, they
//! misinform the user about what the compiler can do.
//!
//! This test derives the option set and the option descriptions from the
//! driver's own `--help` output, so the completion scripts cannot drift from
//! the CLI without the suite failing. It also rejects a class of defect in
//! the batch script: a line that is neither a comment nor a known command is
//! executed by CMD at run time and reports a spurious error.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

const DRIVER: &str = env!("CARGO_BIN_EXE_omni-driver");

/// One option as advertised by the driver's `--help` output.
struct DriverOption {
    /// Every spelling of the option, for example `-o` and `--output`.
    flags: Vec<String>,
    /// The description text that follows the option and its placeholder.
    description: String,
}

fn driver_help() -> String {
    let output = Command::new(DRIVER)
        .arg("--help")
        .output()
        .expect("omni-driver --help must be launchable");
    assert!(
        output.status.success(),
        "omni-driver --help must exit 0: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

/// Parse the `Options:` block of the driver's help output into one entry per
/// advertised option line.
fn parse_driver_options(help: &str) -> Vec<DriverOption> {
    let mut options: Vec<DriverOption> = Vec::new();
    let mut in_options = false;
    for line in help.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "Options:" {
            in_options = true;
            continue;
        }
        if !in_options {
            continue;
        }
        if !trimmed.starts_with('-') {
            // The options block ends at the first line that is not an option.
            break;
        }
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        let mut flags: Vec<String> = Vec::new();
        let mut index = 0;
        while index < tokens.len() && tokens[index].starts_with('-') {
            flags.push(tokens[index].trim_end_matches(',').to_string());
            index += 1;
        }
        if index < tokens.len() && tokens[index].starts_with('<') {
            // Skip a `<PLACEHOLDER>` argument so the description starts cleanly.
            index += 1;
        }
        options.push(DriverOption {
            flags,
            description: tokens[index..].join(" "),
        });
    }
    assert!(
        !options.is_empty(),
        "omni-driver --help must advertise at least one option"
    );
    options
}

/// Every option spelling the driver advertises, sorted.
fn driver_option_set(help: &str) -> Vec<String> {
    let mut flags: Vec<String> = parse_driver_options(help)
        .iter()
        .flat_map(|option| option.flags.clone())
        .collect();
    flags.sort();
    flags
}

fn completion_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("tools")
        .join("omni-driver")
        .join(name)
}

fn read_completion(name: &str) -> String {
    let path = completion_path(name);
    fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("completion script {} must be readable: {e}", path.display()))
}

/// The option list the batch script assigns to `OMNI_COMMANDS`.
fn cmd_option_list(script: &str) -> Vec<String> {
    let line = script
        .lines()
        .find(|line| {
            line.trim_start()
                .to_ascii_lowercase()
                .starts_with("set omni_commands=")
        })
        .expect("completion.cmd must define OMNI_COMMANDS");
    let value = line
        .split_once('=')
        .expect("OMNI_COMMANDS assignment must have a value")
        .1;
    let options: Vec<String> = value.split_whitespace().map(|s| s.to_string()).collect();
    assert!(
        !options.is_empty(),
        "completion.cmd must advertise a non-empty option list"
    );
    options
}

/// The option list the PowerShell script offers to the argument completer.
fn ps1_option_list(script: &str) -> Vec<String> {
    let start = script
        .find("$mainOptions = @(")
        .expect("completion.ps1 must define $mainOptions");
    let body_start = start + "$mainOptions = @(".len();
    let remainder = &script[body_start..];
    let end = remainder
        .find(')')
        .expect("the $mainOptions array must be closed");
    let body = &remainder[..end];
    let options: Vec<String> = body
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|token| token.starts_with('-'))
        .map(|token| token.to_string())
        .collect();
    assert!(
        !options.is_empty(),
        "completion.ps1 must advertise a non-empty option list"
    );
    options
}

#[test]
fn cmd_completion_advertises_exactly_the_driver_options() {
    let expected = driver_option_set(&driver_help());
    let mut actual = cmd_option_list(&read_completion("completion.cmd"));
    actual.sort();
    assert_eq!(
        actual, expected,
        "completion.cmd must advertise exactly the driver's options: no duplicates, none missing, none invented"
    );
}

#[test]
fn ps1_completion_advertises_exactly_the_driver_options() {
    let expected = driver_option_set(&driver_help());
    let mut actual = ps1_option_list(&read_completion("completion.ps1"));
    actual.sort();
    assert_eq!(
        actual, expected,
        "completion.ps1 must advertise exactly the driver's options: no duplicates, none missing, none invented"
    );
}

#[test]
fn cmd_completion_describes_options_as_the_driver_does() {
    let options = parse_driver_options(&driver_help());
    let script = read_completion("completion.cmd");
    for option in &options {
        assert!(
            script.contains(&option.description),
            "completion.cmd must describe {:?} as {:?}, matching the driver's own help text",
            option.flags,
            option.description
        );
    }
}

#[test]
fn cmd_completion_does_not_claim_run_implies_native() {
    // `--run` and `--native` are mutually exclusive in the driver: `--run`
    // executes the reference machine and `--native` emits an object file.
    // A completion script that says one implies the other sends the user
    // down a path the driver will reject.
    let script = read_completion("completion.cmd");
    assert!(
        !script.contains("implies --native"),
        "completion.cmd must not claim that --run implies --native; the driver rejects the two together"
    );
}

#[test]
fn cmd_completion_has_no_stray_executable_lines() {
    // CMD executes every line that is not a comment. A line that is neither a
    // comment, a label, a directive, nor a known command is a stray command
    // that reports a spurious error to the user on every invocation.
    let script = read_completion("completion.cmd");
    for (index, line) in script.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let recognised = trimmed.starts_with("::")
            || trimmed.starts_with('@')
            || trimmed.starts_with("set ")
            || trimmed == "setlocal"
            || trimmed.starts_with("if ")
            || trimmed.starts_with("goto ")
            || trimmed.starts_with("shift")
            || trimmed.starts_with("echo ")
            || trimmed == "endlocal"
            || trimmed.starts_with(':');
        assert!(
            recognised,
            "completion.cmd line {} is neither a comment, a label, nor a known command, so CMD would execute it: {:?}",
            index + 1,
            line
        );
    }
}
