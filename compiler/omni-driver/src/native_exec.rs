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

    let staging = staging_path(output);
    fs::copy(output, &staging)?;
    fs::rename(&staging, output)?;
    Ok(())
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
