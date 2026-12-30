//! Mutate only the handle validated against the preview. No path-based remove,
//! replacement, directory recursion, shell commands or cross-volume copy.
use crate::{paths, scan::Control, R};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsStr,
    fs::{self, File},
    io::{self, Read},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
};
use windows_sys::Win32::Storage::FileSystem::*;

fn local(path: &Path) -> R<()> {
    let s = path.to_str().ok_or("Недопустимое имя")?;
    if !(s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        && s.get(1..3) == Some(":\\")
        && !s[3..].contains([':', '/', '\0'])
        && s[3..]
            .split('\\')
            .all(|x| !x.is_empty() && !x.ends_with(['.', ' '])))
    {
        return Err("Нужен абсолютный локальный путь без псевдонимов".into());
    }
    let drive: Vec<u16> = s[..3].encode_utf16().chain(Some(0)).collect();
    // SAFETY: The local drive is null-terminated and lives across this call.
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != 3 {
        return Err("Разрешён только локальный фиксированный диск".into());
    }
    Ok(())
}

pub struct Directory {
    _pins: Vec<File>,
}
impl Directory {
    // Keep ancestors open without FILE_SHARE_DELETE while using this path.
    // Every component is inspected without following its reparse target.
    pub fn open(path: &Path, create: bool) -> R<Self> {
        local(path)?;
        let mut pins = Vec::new();
        for dir in path
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .skip(1)
        {
            if create {
                if let Err(e) = fs::create_dir(dir) {
                    if e.kind() != io::ErrorKind::AlreadyExists {
                        return Err(e.into());
                    }
                }
            }
            let h = File::options()
                .access_mode(FILE_READ_ATTRIBUTES)
                .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
                .open(dir)?;
            let md = h.metadata()?;
            if !md.is_dir() || md.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                return Err("Ссылка или подмена каталога".into());
            }
            pins.push(h)
        }
        if paths::key(&fs::canonicalize(path)?.to_string_lossy())
            != paths::key(&path.to_string_lossy())
        {
            return Err("Изменился фактический путь к каталогу".into());
        }
        Ok(Self { _pins: pins })
    }
}

pub struct Checked {
    _parent: Directory,
    file: File,
    pub id: String,
    pub size: u64,
    pub mtime: u64,
    pub created: u64,
    pub ticks: u64,
}
impl Checked {
    pub fn open(path: &Path, mutate: bool) -> R<Self> {
        local(path)?;
        let parent = Directory::open(path.parent().ok_or("Нет родительского каталога")?, false)?;
        let file = File::options()
            .access_mode(FILE_GENERIC_READ | if mutate { DELETE } else { 0 })
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_SEQUENTIAL_SCAN)
            .open(path)?;
        let mut i = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: Both the owned handle and the size-correct output live across the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut i) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        if i.nNumberOfLinks != 1
            || i.dwFileAttributes
                & (FILE_ATTRIBUTE_REPARSE_POINT
                    | FILE_ATTRIBUTE_DIRECTORY
                    | FILE_ATTRIBUTE_OFFLINE
                    | FILE_ATTRIBUTE_SYSTEM
                    | FILE_ATTRIBUTE_HIDDEN
                    | FILE_ATTRIBUTE_READONLY
                    | FILE_ATTRIBUTE_ENCRYPTED)
                != 0
        {
            return Err("Защищённый файл, ссылка или несколько имён файла".into());
        }
        let md = file.metadata()?;
        if !md.is_file() {
            return Err("Нужен обычный файл".into());
        }
        let id = format!(
            "{:08x}:{:08x}{:08x}",
            i.dwVolumeSerialNumber, i.nFileIndexHigh, i.nFileIndexLow
        );
        Ok(Self {
            _parent: parent,
            file,
            id,
            size: md.len(),
            mtime: md.last_write_time().saturating_sub(116444736000000000) / 10_000_000,
            created: md.creation_time(),
            ticks: md.last_write_time(),
        })
    }

    pub fn hash(&mut self, ctl: &Control) -> R<String> {
        let mut buf = [0u8; 64 * 1024];
        let mut hash = Sha256::new();
        let mut size = 0;
        loop {
            ctl.checkpoint()?;
            let n = self.file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            hash.update(&buf[..n])
        }
        if size != self.size {
            return Err("Размер файла изменился".into());
        }
        Ok(format!("{:x}", hash.finalize()))
    }

    pub fn rename(self, to: &Path) -> R<()> {
        local(to)?;
        let _target = Directory::open(to.parent().ok_or("Нет конечного каталога")?, false)?;
        if to.try_exists()? {
            return Err("В месте назначения уже есть файл".into());
        }
        let wide: Vec<u16> = OsStr::new(to).encode_wide().collect();
        let bytes = std::mem::size_of_val(wide.as_slice());
        let offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
        // FileNameLength excludes the NUL. The Win32 path conversion still
        // consumes a NUL-terminated string. Never rely on alignment padding.
        let length = (offset + bytes + std::mem::size_of::<u16>())
            .max(std::mem::size_of::<FILE_RENAME_INFO>());
        let mut storage = vec![0u64; length.div_ceil(8)];
        let ptr = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        // SAFETY: Zeroed storage includes an extra UTF-16 NUL after the variable length
        // FileName. Zeroed flags mean ReplaceIfExists is false. Absolute name
        // and null RootDirectory select a same-volume Windows handle rename.
        let ok = unsafe {
            (*ptr).FileNameLength = u32::try_from(bytes)?;
            std::ptr::copy_nonoverlapping(
                wide.as_ptr(),
                storage.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>(),
                wide.len(),
            );
            SetFileInformationByHandle(
                self.file.as_raw_handle(),
                FileRenameInfo,
                ptr.cast(),
                u32::try_from(length)?,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error().into());
        }
        // Verify the final location through the same owned file handle.
        let mut buf = vec![0u16; 32768];
        // SAFETY: The length is in UTF-16 units. On insufficient capacity
        // Windows returns a required size, never a truncated path.
        let used = unsafe {
            GetFinalPathNameByHandleW(
                self.file.as_raw_handle(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                0,
            )
        } as usize;
        if used == 0
            || used >= buf.len()
            || paths::key(&String::from_utf16_lossy(&buf[..used]))
                != paths::key(&to.to_string_lossy())
        {
            return Err("Windows не подтвердила конечное имя. Проверьте журнал и карантин.".into());
        }
        Ok(())
    }

    // The caller can only supply a validated item from a quarantine operation.
    pub fn purge(self) -> R<()> {
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: The file is exclusively held for mutation. Windows takes a
        // read-only pointer to the complete FILE_DISPOSITION_INFO.
        if unsafe {
            SetFileInformationByHandle(
                self.file.as_raw_handle(),
                FileDispositionInfo,
                (&info as *const FILE_DISPOSITION_INFO).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
        Ok(())
    }
}
