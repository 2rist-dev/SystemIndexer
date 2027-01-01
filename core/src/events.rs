//! Windows notifications provide low latency. They are hints only: resolve
//! the actual parent in SQLite, re-list it, and retain USN as the catch-up log.
use crate::{paths::Exclusions, storage, R};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub(crate) struct Changes {
    pub folders: HashSet<PathBuf>,
    pub overflow: bool,
}

#[derive(Default)]
pub(crate) struct Events {
    generation: String,
    #[cfg(windows)]
    readers: Vec<windows::Reader>,
    exclusions: Exclusions,
    pub roots: usize,
}

impl Events {
    pub fn matches(&self, generation: &str) -> bool {
        !generation.is_empty() && self.generation == generation
    }

    /// Check root identity again even when all handles are open. Windows keeps
    /// a handle valid when a directory is renamed out from under its old path.
    /// A newly attached root needs reconciliation to cover the blind interval.
    pub fn ensure(&mut self, db: &Path, generation: &str) -> R<bool> {
        #[cfg(windows)]
        let mut attached = false;
        #[cfg(not(windows))]
        let attached = false;
        let c = storage::read(db)?;
        let rules: String = c.query_row("SELECT rules FROM scan_config", [], |r| r.get(0))?;
        self.exclusions = Exclusions::new(db, &rules, None)?;
        #[cfg(windows)]
        {
            if self.generation != generation {
                self.readers.clear();
            }
            // Bound the kernel buffers. Other roots retain USN / timed reconciliation.
            let mut q = c.prepare("SELECT name,file_id FROM entries WHERE parent IS NULL AND kind=1 ORDER BY volume LIMIT 128")?;
            let mut live = HashSet::new();
            for row in q.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
            })? {
                let (path, identity) = row?;
                let root = PathBuf::from(path);
                if let Some(id) = identity {
                    if crate::ntfs::win::file_id(&root).as_ref() != Some(&id) {
                        continue;
                    }
                } else if !root.is_dir() {
                    continue;
                }
                live.insert(root.clone());
                if self.readers.iter().any(|r| r.root == root) {
                    continue;
                }
                if let Ok(reader) = windows::Reader::new(root) {
                    self.readers.push(reader);
                    attached = true;
                }
            }
            self.readers.retain(|reader| live.contains(&reader.root));
            self.roots = self.readers.len();
        }
        self.generation = generation.to_owned();
        Ok(attached)
    }

    pub fn collect(&mut self, changes: &mut Changes) {
        #[cfg(windows)]
        {
            self.readers.retain_mut(|reader| {
                if reader.collect(&self.exclusions, changes).is_err() {
                    changes.overflow = true;
                    return false;
                }
                true
            });
            self.roots = self.readers.len();
        }
        #[cfg(not(windows))]
        let _ = changes;
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        fs::{File, OpenOptions},
        io,
        os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle},
        path::Component,
        ptr,
    };
    use windows_sys::Win32::{
        Foundation::{ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, ERROR_NOTIFY_ENUM_DIR},
        Storage::FileSystem::*,
        System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
    };

    const SIZE: usize = 64 * 1024;
    const MASK: u32 = FILE_NOTIFY_CHANGE_FILE_NAME
        | FILE_NOTIFY_CHANGE_DIR_NAME
        | FILE_NOTIFY_CHANGE_SIZE
        | FILE_NOTIFY_CHANGE_LAST_WRITE
        | FILE_NOTIFY_CHANGE_ATTRIBUTES;
    pub(super) struct Reader {
        pub(super) root: PathBuf,
        handle: File,
        // The kernel borrows these allocations until completion, including
        // cancellation. Moving the Reader must never move the allocations.
        op: Box<OVERLAPPED>,
        buffer: Vec<u32>,
        active: bool,
    }
    impl Reader {
        pub fn new(root: PathBuf) -> io::Result<Self> {
            let handle = OpenOptions::new()
                .access_mode(FILE_LIST_DIRECTORY)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
                .custom_flags(
                    FILE_FLAG_BACKUP_SEMANTICS
                        | FILE_FLAG_OPEN_REPARSE_POINT
                        | FILE_FLAG_OVERLAPPED,
                )
                .open(&root)?;
            let mut this = Self {
                root,
                handle,
                op: Box::default(),
                buffer: vec![0; SIZE / 4],
                active: false,
            };
            this.arm()?;
            Ok(this)
        }
        fn arm(&mut self) -> io::Result<()> {
            *self.op = OVERLAPPED::default();
            // SAFETY: one outstanding read per handle. The aligned buffer
            // and OVERLAPPED stay alive and untouched until the result is read.
            let ok = unsafe {
                ReadDirectoryChangesW(
                    self.handle.as_raw_handle(),
                    self.buffer.as_mut_ptr().cast(),
                    SIZE as u32,
                    1,
                    MASK,
                    ptr::null_mut(),
                    &mut *self.op,
                    None,
                )
            };
            if ok == 0 {
                let e = io::Error::last_os_error();
                if e.raw_os_error() != Some(ERROR_IO_PENDING as i32) {
                    return Err(e);
                }
            }
            self.active = true;
            Ok(())
        }
        pub fn collect(
            &mut self,
            exclusions: &Exclusions,
            changes: &mut Changes,
        ) -> io::Result<()> {
            let mut n = 0;
            // SAFETY: one read is pending, no completion routine or second reader.
            let ok =
                unsafe { GetOverlappedResult(self.handle.as_raw_handle(), &*self.op, &mut n, 0) };
            if ok == 0 {
                let e = io::Error::last_os_error();
                if e.raw_os_error() == Some(ERROR_IO_INCOMPLETE as i32) {
                    return Ok(());
                }
                self.active = false;
                if e.raw_os_error() != Some(ERROR_NOTIFY_ENUM_DIR as i32) {
                    return Err(e);
                }
                n = 0;
            }
            self.active = false;
            if n == 0 || n as usize > SIZE {
                changes.overflow = true;
            } else {
                // SAFETY: I/O has completed and n is bounded by this buffer.
                let bytes = unsafe {
                    std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), n as usize)
                };
                if !decode(bytes, &self.root, exclusions, changes) {
                    changes.overflow = true;
                }
            }
            self.arm()
        }
    }
    impl Drop for Reader {
        fn drop(&mut self) {
            if self.active {
                let raw = self.handle.as_raw_handle();
                let mut n = 0;
                // SAFETY: cancel is asynchronous. Wait even when the read
                // completed concurrently before freeing the kernel buffers.
                unsafe {
                    CancelIoEx(raw, &*self.op);
                    GetOverlappedResult(raw, &*self.op, &mut n, 1);
                }
            }
        }
    }

    fn decode(
        mut bytes: &[u8],
        root: &Path,
        exclusions: &Exclusions,
        changes: &mut Changes,
    ) -> bool {
        loop {
            if bytes.len() < 12 {
                return false;
            }
            let next = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
            let len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
            if len == 0
                || len % 2 != 0
                || len > bytes.len() - 12
                || (next != 0 && (next < 12 + len || next > bytes.len() || next % 4 != 0))
            {
                return false;
            }
            let units = bytes[12..12 + len]
                .chunks_exact(2)
                .map(|s| u16::from_le_bytes([s[0], s[1]]))
                .collect::<Vec<_>>();
            if units.contains(&0) {
                return false;
            }
            let name = PathBuf::from(std::ffi::OsString::from_wide(&units));
            if name
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
            {
                return false;
            }
            let path = root.join(name);
            if !exclusions.contains(&path) {
                if let Some(parent) = path.parent() {
                    changes.folders.insert(parent.into());
                    if changes.folders.len() > 1024 {
                        return false;
                    }
                }
            }
            if next == 0 {
                return true;
            }
            bytes = &bytes[next..];
        }
    }

    #[test]
    fn malformed_notifications_request_catch_up() {
        let mut c = Changes::default();
        let e = Exclusions::default();
        let test = |buf: &[u8], c: &mut Changes| decode(buf, Path::new(r"C:\test"), &e, c);
        for bad in [vec![], vec![0; 12], vec![255; 30]] {
            assert!(!test(&bad, &mut c))
        }
        let mut b = vec![0; 16];
        b[8] = 2;
        b[12] = b'x';
        assert!(test(&b, &mut c));
        assert_eq!(c.folders.len(), 1);
        b[0] = 4;
        assert!(!test(&b, &mut c));
        b[0] = 0;
        b[8] = 4;
        b[12] = b'.';
        b[14] = b'.';
        assert!(!test(&b, &mut c));
    }
}
