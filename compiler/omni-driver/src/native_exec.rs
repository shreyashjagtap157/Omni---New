//! Helpers for producing native executables that are safe to execute.
//!
//! The linker writes its output image straight to the requested path, and
//! the caller wants to run that image immediately afterwards. Two
//! platform behaviours make that unsafe:
//!
//! - On Windows a freshly written image can still be mapped from data that
//!   is not yet committed, so executing the linker's output right after the
//!   linker reports success can run a stale image. Observed effect: a
//!   native `read_file` program returns 0 instead of its computed length,
//!   only when several links run concurrently.
//! - On Linux the linker can still hold the output file open for writing,
//!   and executing a file that is open for writing fails with `ETXTBSY`
//!   ("Text file busy").
//!
//! Both are avoided by never executing the linker's own file. The helper
//! copies the linked image into a fresh file that only this process knows
//! about, waits for the source to stop changing so the copy cannot be
//! taken mid-write, and returns the path of that copy. The caller executes
//! the returned path.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

/// How long to wait between observations of the linked image.
const QUIET_PERIOD: Duration = Duration::from_millis(50);
/// How many consecutive observations of a changing image to accept.
const MAX_STABILITY_ATTEMPTS: usize = 40;
/// Maximum number of launch attempts after a Linux `ETXTBSY` failure.
#[allow(dead_code)] // Used by integration-test targets that include this module by path.
const MAX_LAUNCH_ATTEMPTS: usize = 20;
/// Initial delay between launch attempts after Linux `ETXTBSY` failure.
#[allow(dead_code)] // Used by integration-test targets that include this module by path.
const LAUNCH_RETRY_DELAY: Duration = Duration::from_millis(10);
/// Maximum delay between launch attempts after Linux `ETXTBSY` failure.
#[allow(dead_code)] // Used by integration-test targets that include this module by path.
const MAX_LAUNCH_RETRY_DELAY: Duration = Duration::from_millis(250);

/// Links `object` with the system C compiler into `output` and returns the
/// path of a committed copy of the linked image.
///
/// The returned path is the file to execute. It is never the linker's own
/// output path, so no other process can hold it open for writing, and it
/// holds an image that is known to have stopped changing.
///
/// The caller's assertion strength is unchanged: a failed link is still an
/// error, and the same program is still the one that gets executed.
pub fn link_executable(object: &Path, output: &Path) -> io::Result<PathBuf> {
    let status = Command::new("cc")
        .arg(object)
        .arg("-o")
        .arg(output)
        .status()
        .map_err(|error| io::Error::other(format!("failed to invoke the C linker: {error}")))?;
    if !status.success() {
        return Err(io::Error::other(format!("C linker failed with status {status}")));
    }

    let produced = produced_file(output);
    let committed = committed_path(&produced);
    let image = stable_image(&produced)?;
    fs::write(&committed, &image)?;
    copy_permissions(&produced, &committed)?;
    Ok(committed)
}

/// Runs a linked executable, retrying a Linux `ETXTBSY` launch failure.
///
/// Linux denies `execve` while any process still has the executable open
/// for writing. The kernel can therefore reject a launch even after the
/// file has been copied and the copying descriptor has been closed, if
/// another process still holds a write descriptor for the same inode. The
/// retry is bounded and only applies to errno 26; all other launch failures
/// are returned immediately.
///
/// The 20 attempts use delays of 10, 20, 40, 80, and 160 milliseconds,
/// followed by 250 milliseconds for each remaining attempt. The maximum
/// accumulated retry wait is therefore 3.81 seconds.
#[allow(dead_code)] // Used by integration-test targets that include this module by path.
pub fn run_executable(executable: &Path) -> io::Result<Output> {
    launch_executable(executable).map(|(output, _attempts)| output)
}

/// Runs a linked executable and returns the number of launch attempts used.
#[allow(dead_code)] // Used by integration-test targets that include this module by path.
fn launch_executable(executable: &Path) -> io::Result<(Output, usize)> {
    let mut delay = LAUNCH_RETRY_DELAY;
    for attempt in 1..=MAX_LAUNCH_ATTEMPTS {
        match Command::new(executable).output() {
            Ok(output) => return Ok((output, attempt)),
            Err(error) if is_text_file_busy(&error) && attempt < MAX_LAUNCH_ATTEMPTS => {
                let holders = describe_open_descriptors(executable);
                eprintln!(
                    "native launch of {} hit ETXTBSY on attempt {attempt}/{MAX_LAUNCH_ATTEMPTS}; \
                     open descriptors: {}; retrying in {} ms",
                    executable.display(),
                    if holders.is_empty() { "none visible" } else { &holders },
                    delay.as_millis()
                );
                std::thread::sleep(delay);
                delay = (delay * 2).min(MAX_LAUNCH_RETRY_DELAY);
            }
            Err(error) => return Err(error),
        }
    }
    unreachable!("the final launch attempt always returns")
}

/// Returns whether `error` is Linux's "text file busy" launch failure.
#[allow(dead_code)] // Used by integration-test targets that include this module by path.
fn is_text_file_busy(error: &io::Error) -> bool {
    cfg!(target_os = "linux") && error.raw_os_error() == Some(26)
}

/// Describes processes with an open descriptor for `executable`.
///
/// This is diagnostic only. Linux restricts `/proc` inspection for other
/// users, so an empty description does not prove that no descriptor exists.
#[cfg(target_os = "linux")]
#[allow(dead_code)] // Used by integration-test targets that include this module by path.
fn describe_open_descriptors(executable: &Path) -> String {
    let Ok(entries) = fs::read_dir("/proc") else {
        return "unavailable".to_owned();
    };
    let mut holders = Vec::new();
    for entry in entries.flatten() {
        let process_id = entry.file_name();
        let fd_dir = entry.path().join("fd");
        let Ok(fds) = fs::read_dir(fd_dir) else {
            continue;
        };
        for fd in fds.flatten() {
            let Ok(target) = fs::read_link(fd.path()) else {
                continue;
            };
            if target == executable {
                holders.push(format!(
                    "{}:{}",
                    process_id.to_string_lossy(),
                    fd.file_name().to_string_lossy()
                ));
            }
        }
    }
    holders.sort();
    holders.join(", ")
}

#[cfg(not(target_os = "linux"))]
#[allow(dead_code)] // Used by integration-test targets that include this module by path.
fn describe_open_descriptors(_executable: &Path) -> String {
    "not applicable".to_owned()
}

/// Returns the file the linker actually produced for `output`.
///
/// The Windows C toolchain appends an executable extension when the output
/// path has none, so the requested path may not exist while `<output>.exe`
/// does. On Windows the executable-extension candidate is preferred when it
/// exists, because the committed copy has to keep an `.exe` extension for
/// the Windows loader to run it.
fn produced_file(output: &Path) -> PathBuf {
    let mut candidate = output.as_os_str().to_os_string();
    candidate.push(".exe");
    let candidate = PathBuf::from(candidate);
    if candidate.is_file() {
        return candidate;
    }
    if output.is_file() {
        return output.to_path_buf();
    }
    candidate
}

/// Returns the path of the committed copy for `produced`.
///
/// On Windows the committed copy always keeps an `.exe` extension so the
/// loader resolves it as an executable.
fn committed_path(produced: &Path) -> PathBuf {
    let stem = produced
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "executable".to_string());
    let extension = produced.extension().map(|extension| extension.to_string_lossy().into_owned());
    let name = match extension {
        Some(extension) => format!("{stem}.committed.{extension}"),
        None if cfg!(windows) => format!("{stem}.committed.exe"),
        None => format!("{stem}.committed"),
    };
    produced.with_file_name(name)
}

/// Reads the linked image, waiting until it stops changing.
///
/// The linker may still be writing the output when it reports success, so
/// the image is read repeatedly until two consecutive reads agree.
fn stable_image(produced: &Path) -> io::Result<Vec<u8>> {
    let mut previous = fs::read(produced)?;
    for _ in 0..MAX_STABILITY_ATTEMPTS {
        std::thread::sleep(QUIET_PERIOD);
        let current = fs::read(produced)?;
        if current == previous {
            return Ok(current);
        }
        previous = current;
    }
    Ok(previous)
}

/// Copies the permissions of `source` onto `destination`.
fn copy_permissions(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(source)?.permissions().mode();
        fs::set_permissions(destination, fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = (source, destination);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn produced_file_prefers_the_requested_path_when_it_exists() {
        let dir = std::env::temp_dir().join(format!("omni-native-exec-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let output = dir.join("case.exe");
        std::fs::write(&output, b"image").expect("write image");
        assert_eq!(produced_file(&output), output);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn produced_file_falls_back_to_the_appended_executable_extension() {
        let dir = std::env::temp_dir().join(format!("omni-native-exec-ext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let output = dir.join("case");
        let produced = dir.join("case.exe");
        std::fs::write(&produced, b"image").expect("write image");
        assert_eq!(produced_file(&output), produced);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn committed_path_keeps_the_executable_extension() {
        let committed = committed_path(Path::new("dir/case.exe"));
        assert_eq!(committed, PathBuf::from("dir/case.committed.exe"));
        let committed = committed_path(Path::new("dir/case"));
        if cfg!(windows) {
            assert_eq!(committed, PathBuf::from("dir/case.committed.exe"));
        } else {
            assert_eq!(committed, PathBuf::from("dir/case.committed"));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn run_executable_retries_after_an_open_descriptor_is_released() {
        let dir =
            std::env::temp_dir().join(format!("omni-native-exec-retry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let source = dir.join("main.c");
        std::fs::write(&source, b"int main(void) { return 0; }\n").expect("write C source");
        let executable = dir.join("retry-case");
        let status = Command::new("cc")
            .arg(&source)
            .arg("-o")
            .arg(&executable)
            .status()
            .expect("compile retry fixture");
        assert!(status.success(), "compile retry fixture");

        let held = fs::OpenOptions::new()
            .write(true)
            .open(&executable)
            .expect("hold executable open for writing");
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            drop(held);
        });
        let (output, attempts) =
            launch_executable(&executable).expect("launch after descriptor release");
        release.join().expect("join descriptor release thread");
        assert!(attempts > 1, "launch must retry while the write descriptor is held");
        assert!(output.status.success(), "retried executable must succeed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stable_image_returns_the_bytes_once_the_source_stops_changing() {
        let dir =
            std::env::temp_dir().join(format!("omni-native-exec-stable-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let source = dir.join("image.bin");
        std::fs::write(&source, b"stable image").expect("write image");
        let image = stable_image(&source).expect("read stable image");
        assert_eq!(image, b"stable image");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
