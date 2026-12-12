//! Files that frames are handed to the terminal in, when it reads them: a folder of this
//! command's own in the temporary directory, readable by this user only, with every file in it
//! readable by this user only, and removed with everything in it when the view ends.
//!
//! The terminal reads a file when it gets to the frame that names it, which may be after the next
//! frame is written, so a file is kept until a few more have followed it. A terminal that takes
//! temporary files (`t=t`) deletes each one once it has read it; otherwise they go when they fall
//! out of that window, or with the folder.

use std::collections::VecDeque;
use std::ffi::{CString, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};

/// How many frame files are kept after they are written.
pub const KEPT: usize = 8;

/// Part of every name, so that a terminal deletes a temporary file it has read: the protocol asks
/// terminals to delete only files whose path says this, in a temporary directory.
const MARK: &str = "tty-graphics-protocol";

/// The folders of the spools that are open, for [`remove_on_panic`].
static OPEN: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// A private folder of frame files.
pub struct Spool {
    folder: PathBuf,
    written: VecDeque<PathBuf>,
    count: u64,
}

impl Spool {
    /// A new folder in the temporary directory.
    pub fn create() -> io::Result<Self> {
        Self::create_in(&std::env::temp_dir())
    }

    /// A new folder in `parent`, made with `mkdtemp`: a name nobody had, mode 0700.
    pub fn create_in(parent: &Path) -> io::Result<Self> {
        let template = parent.join("tether-watch.XXXXXX");
        let template = CString::new(template.into_os_string().into_vec())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let mut bytes = template.into_bytes_with_nul();
        // SAFETY: a writable, NUL-terminated template that mkdtemp fills in place.
        if unsafe { libc::mkdtemp(bytes.as_mut_ptr().cast()) }.is_null() {
            return Err(io::Error::last_os_error());
        }
        bytes.pop();
        let folder = PathBuf::from(OsString::from_vec(bytes));
        lock().push(folder.clone());
        Ok(Self {
            folder,
            written: VecDeque::new(),
            count: 0,
        })
    }

    #[cfg(test)]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Writes `bytes` to a new file called `name` (marked for deletion by the terminal), readable
    /// by this user only.
    pub fn write_named(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let path = self.folder.join(format!("{MARK}-{name}"));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        file.write_all(bytes)?;
        Ok(path)
    }

    /// Writes one frame to a file of its own, and deletes the file [`KEPT`] frames before it if
    /// the terminal has not.
    pub fn write(&mut self, png: &[u8]) -> io::Result<PathBuf> {
        self.count += 1;
        let path = self.write_named(&format!("{}.png", self.count), png)?;
        self.written.push_back(path.clone());
        while self.written.len() > KEPT {
            if let Some(old) = self.written.pop_front() {
                // Already gone when the terminal deleted it.
                let _ = fs::remove_file(old);
            }
        }
        Ok(path)
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
        lock().retain(|folder| *folder != self.folder);
    }
}

/// The path as the bytes the system keeps it as, for the protocol.
pub fn bytes(path: &Path) -> &[u8] {
    path.as_os_str().as_bytes()
}

fn lock() -> std::sync::MutexGuard<'static, Vec<PathBuf>> {
    OPEN.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Removes the folders of open spools when the command panics. A release build aborts on a panic,
/// so no destructor would run; the hook runs before that. A signal that ends the view (Control-C,
/// a hang-up) is caught and ends it the usual way, so only `SIGKILL` can leave a folder behind.
pub fn remove_on_panic() {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            // `try_lock`: the panic may have happened while the list was held.
            if let Ok(folders) = OPEN.try_lock() {
                for folder in folders.iter() {
                    let _ = fs::remove_dir_all(folder);
                }
            }
            previous(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn the_folder_and_its_files_are_this_users_only() {
        let mut spool = Spool::create().unwrap();
        assert_eq!(mode(spool.folder()), 0o700);
        assert!(spool.folder().starts_with(std::env::temp_dir()));
        let path = spool.write(b"png").unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(fs::read(&path).unwrap(), b"png");
        assert!(path.to_str().unwrap().contains(MARK));
        // Two spools never share a folder.
        let other = Spool::create().unwrap();
        assert_ne!(other.folder(), spool.folder());
    }

    #[test]
    fn old_frames_are_deleted_and_the_folder_goes_with_the_spool() {
        let mut spool = Spool::create().unwrap();
        let folder = spool.folder().to_path_buf();
        let paths: Vec<PathBuf> = (0..KEPT + 3)
            .map(|_| spool.write(b"png").unwrap())
            .collect();
        for path in &paths[..3] {
            assert!(!path.exists(), "{path:?}");
        }
        for path in &paths[3..] {
            assert!(path.exists(), "{path:?}");
        }
        // One the terminal already deleted is no trouble.
        fs::remove_file(&paths[3]).unwrap();
        spool.write(b"png").unwrap();
        assert!(lock().contains(&folder));
        drop(spool);
        assert!(!folder.exists());
        assert!(!lock().contains(&folder));
    }

    #[test]
    fn a_name_is_never_written_twice() {
        let spool = Spool::create().unwrap();
        spool.write_named("probe", b"x").unwrap();
        assert_eq!(
            spool.write_named("probe", b"y").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_an_error() {
        assert!(Spool::create_in(Path::new("/nonexistent/folder")).is_err());
    }
}
