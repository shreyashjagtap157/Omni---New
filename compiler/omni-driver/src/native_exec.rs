//! Helpers for producing native executables that are safe to execute.
//!
//! The linker writes its output image straight to the requested path. On
//! Windows a freshly written image can still be mapped from data that is
//! not yet committed, so executing the linker's output immediately after
//! the linker reports success can run a stale image. Observed effect: a
//! native `read_file` program returns 0 instead of its computed length,
//! and only when several links run concurrently. The emitted object files
//! were verified correct in every case, so the defect is in the link and
//! launch path, not in the compiler.
//!
//! Copying the image through the filesystem's normal read/write path
//! produces a committed copy. Renaming that copy over the requested path
//! leaves the caller with an executable that behaves deterministically.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Links `object` with the system C compiler into `output` and ensures the
/// file at `output` holds a fully committed executable image.
///
/// The caller's assertion strength is unchanged: a failed link is still an
/// error, and the same executable is still the one that gets executed.
pub fn link_executable(object: &Path, output: &Path) -> io::Result<()> {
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
    let staging = staging_path(&produced);
    fs::copy(&produced, &staging)?;
    fs::rename(&staging, &produced)?;
    Ok(())
}

/// Returns the file the linker actually produced for `output`.
///
/// The Windows C toolchain appends an executable extension when the output
/// path has none, so the requested path may not exist while `<output>.exe`
/// does. Callers launch the requested path, which the Windows loader
/// resolves to that same `<output>.exe` file, so the committed copy has to
/// replace the file that was really produced.
fn produced_file(output: &Path) -> PathBuf {
    if output.is_file() {
        return output.to_path_buf();
    }
    let mut candidate = output.as_os_str().to_os_string();
    candidate.push(".exe");
    let candidate = PathBuf::from(candidate);
    if candidate.is_file() {
        candidate
    } else {
        output.to_path_buf()
    }
}

/// Returns the staging path used to materialise a committed copy of
/// `output`.
fn staging_path(output: &Path) -> PathBuf {
    let stem = output
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "executable".to_string());
    let name = match output.extension() {
        Some(extension) => format!("{stem}.committed.{}", extension.to_string_lossy()),
        None => format!("{stem}.committed"),
    };
    output.with_file_name(name)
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
    fn staging_path_keeps_the_executable_extension() {
        let staging = staging_path(Path::new("dir/case.exe"));
        assert_eq!(staging, PathBuf::from("dir/case.committed.exe"));
        let staging = staging_path(Path::new("dir/case"));
        assert_eq!(staging, PathBuf::from("dir/case.committed"));
    }
}
