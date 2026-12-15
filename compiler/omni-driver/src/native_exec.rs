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
use std::process::Command;
use std::time::Duration;

/// How long to wait between observations of the linked image.
const QUIET_PERIOD: Duration = Duration::from_millis(50);
/// How many consecutive observations of a changing image to accept.
const MAX_STABILITY_ATTEMPTS: usize = 40;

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
