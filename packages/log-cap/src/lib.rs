// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! Zero-dependency log file size cap and `.1` rotation for LaunchAgents and daemons.

use std::path::Path;

/// Default maximum size per log file before rotating to `<path>.1` (`2 MiB`).
pub const DEFAULT_MAX_BYTES: u64 = 2 * 1024 * 1024;

#[cfg(unix)]
mod unix {
    use std::fs::File;
    use std::mem::ManuallyDrop;
    use std::os::raw::c_int;
    use std::os::unix::fs::MetadataExt;
    use std::os::unix::io::FromRawFd;
    use std::path::Path;

    const F_GETFL: c_int = 3;

    #[cfg(target_os = "macos")]
    const O_APPEND: c_int = 0x0008;
    #[cfg(not(target_os = "macos"))]
    const O_APPEND: c_int = 0o2000;

    extern "C" {
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    }

    pub(super) fn cap_fd(fd: i32, path: &Path, max_bytes: u64) -> Result<bool, String> {
        if fd < 0 {
            return Ok(false);
        }

        // SAFETY: `ManuallyDrop` ensures we never close `fd` (which may belong to
        // stdio or a caller-owned `File`), while still letting us inspect metadata
        // and truncate through `std::fs::File`.
        let file = unsafe { ManuallyDrop::new(File::from_raw_fd(fd)) };
        let Ok(fd_meta) = file.metadata() else {
            return Ok(false);
        };
        // SAFETY: `fcntl(fd, F_GETFL)` reads descriptor flags without mutating state.
        let flags = unsafe { fcntl(fd as c_int, F_GETFL) };
        let Ok(path_meta) = std::fs::metadata(path) else {
            return Ok(false);
        };

        let same_file = fd_meta.dev() == path_meta.dev() && fd_meta.ino() == path_meta.ino();
        if !same_file || flags < 0 || (flags & O_APPEND) == 0 || fd_meta.len() <= max_bytes {
            return Ok(false);
        }

        let backup = path.with_file_name(format!(
            "{}.1",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
        std::fs::copy(path, &backup).map_err(|e| format!("keep {}: {e}", backup.display()))?;
        file.set_len(0)
            .map_err(|e| format!("empty {}: {e}", path.display()))?;
        Ok(true)
    }
}

/// Keeps the log behind open file descriptor `fd` under `max_bytes`.
///
/// Once `fd` exceeds `max_bytes`, its contents are copied to `<path>.1`
/// (replacing any older `.1` backup) and `fd` is truncated to `0` so further
/// appends continue cleanly from offset `0`. Only rotates when `fd` points to
/// the exact device/inode of `path` and carries `O_APPEND` (as opened by
/// `launchd` for `StandardOutPath`/`StandardErrorPath`); truncating without
/// `O_APPEND` would leave NUL sparse holes on the next write.
///
/// Returns `Ok(true)` if the file was rotated and truncated, `Ok(false)`
/// otherwise.
pub fn cap_fd(fd: i32, path: &Path, max_bytes: u64) -> Result<bool, String> {
    #[cfg(unix)]
    {
        unix::cap_fd(fd, path, max_bytes)
    }
    #[cfg(not(unix))]
    {
        let _ = (fd, path, max_bytes);
        Ok(false)
    }
}

/// Caps standard output (`fd 1`) and standard error (`fd 2`) log files.
///
/// Safe to pass identical paths when `launchd` directs both streams to the
/// same file: after `fd 1` rotates and truncates the file, `fd 2` observes size
/// `0 <= max_bytes` and leaves the fresh `.1` backup untouched.
pub fn cap_stdio_logs(
    stdout_path: &Path,
    stderr_path: &Path,
    max_bytes: u64,
) -> Result<(), String> {
    cap_fd(1, stdout_path, max_bytes)?;
    cap_fd(2, stderr_path, max_bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::io::AsRawFd;
    use std::path::PathBuf;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "vitruvian-log-cap-{}-{}-{:?}",
                tag,
                std::process::id(),
                std::thread::current().id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn cap_fd_rotates_past_limit_and_appends_without_hole() {
        let dir = TempDir::new("rotate");
        let path = dir.0.join("daemon.log");
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .unwrap();

        f.write_all(&[b'a'; 100]).unwrap();
        assert!(
            !cap_fd(f.as_raw_fd(), &path, 100).unwrap(),
            "exact limit stays unrotated"
        );
        assert!(!dir.0.join("daemon.log.1").exists());

        f.write_all(b"b").unwrap();
        assert!(
            cap_fd(f.as_raw_fd(), &path, 100).unwrap(),
            "over limit rotates"
        );
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
        assert_eq!(
            std::fs::read(dir.0.join("daemon.log.1")).unwrap().len(),
            101
        );

        f.write_all(b"next").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"next");
    }

    #[test]
    fn cap_fd_skips_wrong_inode_and_non_append_descriptors() {
        let dir = TempDir::new("guards");
        let log = dir.0.join("a.log");
        let other = dir.0.join("other.log");
        std::fs::write(&other, [b'x'; 200]).unwrap();

        let f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .unwrap();
        assert!(!cap_fd(f.as_raw_fd(), &other, 100).unwrap());

        let non_append = std::fs::OpenOptions::new()
            .write(true)
            .open(&other)
            .unwrap();
        assert!(!cap_fd(non_append.as_raw_fd(), &other, 100).unwrap());
        assert_eq!(std::fs::metadata(&other).unwrap().len(), 200);
        assert!(!cap_fd(-1, &other, 100).unwrap());
    }

    #[test]
    fn cap_fd_shared_fds_only_rotate_once() {
        let dir = TempDir::new("shared");
        let path = dir.0.join("shared.log");
        let mut fd1 = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .unwrap();
        let fd2 = fd1.try_clone().unwrap();

        fd1.write_all(&[b'z'; 150]).unwrap();
        assert!(cap_fd(fd1.as_raw_fd(), &path, 100).unwrap());
        assert!(!cap_fd(fd2.as_raw_fd(), &path, 100).unwrap());
        assert_eq!(
            std::fs::read(dir.0.join("shared.log.1")).unwrap().len(),
            150
        );
    }

    #[test]
    fn cap_fd_keeps_5_mib_write_stream_bounded() {
        let dir = TempDir::new("stress");
        let path = dir.0.join("stress.log");
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .unwrap();

        let chunk = vec![b'k'; 256 * 1024];
        let mut rotations = 0usize;
        for _ in 0..24 {
            f.write_all(&chunk).unwrap();
            if cap_fd(f.as_raw_fd(), &path, DEFAULT_MAX_BYTES).unwrap() {
                rotations += 1;
            }
        }
        assert!(
            rotations >= 2,
            "expected multiple rotations over 6 MiB total writes"
        );
        assert!(std::fs::metadata(&path).unwrap().len() <= DEFAULT_MAX_BYTES);
        assert!(
            std::fs::metadata(dir.0.join("stress.log.1")).unwrap().len()
                <= DEFAULT_MAX_BYTES + chunk.len() as u64
        );
    }
}
