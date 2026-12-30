//! Enumerate metadata by directory rather than opening every file on Windows.
//! A regular NTFS directory buffer contains the file ID, sizes and modification
//! time of each child. It is read through a handle that does not follow junctions.
use crate::paths;
use std::{fs, io, path::Path, time::UNIX_EPOCH};
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub kind: i64,
    pub bytes: i64,
    pub mtime: Option<i64>,
    pub attrs: i64,
    pub fid: Option<String>,
    pub allocated: Option<i64>,
}
impl Entry {
    pub fn stat(p: &Path, name: String) -> io::Result<Self> {
        let m = fs::symlink_metadata(p)?;
        let (attrs, link, fid, allocated) = crate::metadata(p, &m);
        let kind = if link {
            2
        } else if m.is_dir() {
            1
        } else {
            0
        };
        Ok(Self {
            name,
            kind,
            bytes: if kind == 0 { m.len() as i64 } else { 0 },
            mtime: m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64),
            attrs,
            fid,
            allocated: if kind == 0 { allocated } else { None },
        })
    }
}

fn skip(name: &str, excluded: &[String]) -> bool {
    name == "." || name == ".." || (!excluded.is_empty() && excluded.contains(&paths::key(name)))
}

pub fn entries(
    p: &Path,
    exclusions: &paths::Exclusions,
    mut emit: impl FnMut(Entry) -> io::Result<()>,
) -> io::Result<()> {
    let excluded = exclusions.names(p);
    #[cfg(windows)]
    if windows::read(p, excluded, &mut emit)? {
        return Ok(());
    }
    let meta = fs::symlink_metadata(p)?;
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return Err(io::Error::other("Папка заменена или стала ссылкой"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 1024 != 0 {
            return Err(io::Error::other("Точка повторной обработки"));
        }
    }
    for item in fs::read_dir(p)? {
        let item = item?;
        let name = item.file_name().to_string_lossy().into_owned();
        if skip(&name, excluded) {
            continue;
        }
        match Entry::stat(&item.path(), name) {
            Ok(e) => emit(e)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{
        ffi::c_void,
        mem::offset_of,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::*;
    // No transmute of variable-length kernel records: validate every offset before reading.
    fn decode(
        mut bytes: &[u8],
        serial: u32,
        excluded: &[String],
        emit: &mut impl FnMut(Entry) -> io::Result<()>,
    ) -> io::Result<()> {
        type Rec = FILE_ID_BOTH_DIR_INFO;
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "Invalid directory buffer");
        loop {
            let name_start = offset_of!(Rec, FileName);
            if bytes.len() < name_start {
                return Err(bad());
            }
            let dword = |p: usize| u32::from_le_bytes(bytes[p..p + 4].try_into().unwrap());
            let qword = |p: usize| i64::from_le_bytes(bytes[p..p + 8].try_into().unwrap());
            let next = dword(0) as usize;
            let len = dword(offset_of!(Rec, FileNameLength)) as usize;
            let end = name_start + len;
            if len == 0
                || len % 2 != 0
                || end > bytes.len()
                || (next != 0 && (next < end || next > bytes.len()))
            {
                return Err(bad());
            }
            let words = bytes[name_start..end]
                .chunks_exact(2)
                .map(|w| u16::from_le_bytes([w[0], w[1]]));
            let name = char::decode_utf16(words)
                .map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect::<String>();
            if !skip(&name, excluded) {
                let attr = dword(offset_of!(Rec, FileAttributes));
                let kind = if attr & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    2
                } else if attr & FILE_ATTRIBUTE_DIRECTORY != 0 {
                    1
                } else {
                    0
                };
                let stamp = qword(offset_of!(Rec, LastWriteTime));
                let mtime = (stamp >= 116444736000000000).then(|| stamp / 10_000_000 - 11644473600);
                let file_id = qword(offset_of!(Rec, FileId)) as u64;
                let alloc = qword(offset_of!(Rec, AllocationSize));
                let bytes = if kind == 0 {
                    qword(offset_of!(Rec, EndOfFile)).max(0)
                } else {
                    0
                };
                emit(Entry {
                    name,
                    kind,
                    bytes,
                    mtime,
                    attrs: i64::from(attr),
                    fid: (file_id != 0).then(|| format!("{serial:08x}:{file_id:016x}")),
                    allocated: (kind == 0 && alloc >= 0).then_some(alloc),
                })?;
            }
            if next == 0 {
                return Ok(());
            }
            bytes = &bytes[next..];
        }
    }
    pub fn read(
        p: &Path,
        excluded: &[String],
        emit: &mut impl FnMut(Entry) -> io::Result<()>,
    ) -> io::Result<bool> {
        let file = fs::OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(p)?;
        let handle = file.as_raw_handle();
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file remains open, info is valid writable memory for the entire call.
        if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY)
            != FILE_ATTRIBUTE_DIRECTORY
        {
            return Err(io::Error::other("Папка заменена или стала ссылкой"));
        }
        // Reuse one naturally aligned, zeroed record buffer per worker. This API is synchronous.
        thread_local! { static BUF:std::cell::RefCell<Vec<u64>>=std::cell::RefCell::new(vec![0;8192]); }
        BUF.with(|cell| {
            let mut buffer = cell.borrow_mut();
            let size = (buffer.len() * 8) as u32;
            let mut first = true;
            loop {
                // SAFETY: the buffer is uniquely borrowed and has 'size' initialized bytes.
                let ok = unsafe {
                    GetFileInformationByHandleEx(
                        handle,
                        FileIdBothDirectoryInfo,
                        buffer.as_mut_ptr().cast::<c_void>(),
                        size,
                    )
                };
                if ok == 0 {
                    let err = io::Error::last_os_error();
                    return match err.raw_os_error() {
                        Some(18) => Ok(true),                          // ERROR_NO_MORE_FILES
                        Some(1 | 50 | 87 | 120) if first => Ok(false), // FAT / redirector
                        _ => Err(err),
                    };
                }
                // SAFETY: reinterpreting initialized u64s as bytes, no aliasing during decode.
                let data = unsafe {
                    std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), size as usize)
                };
                decode(data, info.dwVolumeSerialNumber, excluded, emit)?;
                first = false;
            }
        })
    }

    #[test]
    fn malformed_directory_buffer() {
        for n in [0, 2, 96, 110, 128, 400] {
            assert!(decode(&vec![0; n], 1, &[], &mut |_| Ok(())).is_err())
        }
    }
}

/// NTFS can keep old size/time values in sibling directory entries after
/// writing a hard link. Ask the underlying file only for these ambiguous IDs.
#[cfg(windows)]
pub fn actual_file(path: &Path, expected: &str) -> io::Result<(i64, Option<i64>, Option<i64>)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::*;
    let file = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let h = file.as_raw_handle();
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: valid handle and matching initialized Windows output structures.
    if unsafe { GetFileInformationByHandle(h, &mut i) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let fid = format!(
        "{:08x}:{:08x}{:08x}",
        i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow
    );
    if fid != expected
        || i.dwFileAttributes & (FILE_ATTRIBUTE_REPARSE_POINT | FILE_ATTRIBUTE_DIRECTORY) != 0
    {
        return Err(io::Error::other("Идентификатор файла изменился"));
    }
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: FileStandardInfo writes at most size_of::<FILE_STANDARD_INFO>() bytes.
    if unsafe {
        GetFileInformationByHandleEx(
            h,
            FileStandardInfo,
            (&mut info as *mut FILE_STANDARD_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let filetime =
        ((i.ftLastWriteTime.dwHighDateTime as i64) << 32) | i.ftLastWriteTime.dwLowDateTime as i64;
    Ok((
        info.EndOfFile,
        (filetime >= 116444736000000000).then(|| filetime / 10_000_000 - 11644473600),
        Some(info.AllocationSize),
    ))
}
#[cfg(not(windows))]
pub fn actual_file(path: &Path, _: &str) -> io::Result<(i64, Option<i64>, Option<i64>)> {
    let e = Entry::stat(path, String::new())?;
    Ok((e.bytes, e.mtime, e.allocated))
}
