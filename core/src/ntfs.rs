//! USN V2 record parser and Windows volume enumeration via FSCTL_ENUM_USN_DATA.
#[derive(Debug, PartialEq)]
pub struct Record {
    pub id: u64,
    pub parent: u64,
    pub usn: i64,
    pub attrs: u32,
    pub reason: u32,
    pub name: String,
}
fn u16at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes(b[i..i + 2].try_into().unwrap())
}
fn u32at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}
pub fn parse(mut b: &[u8]) -> Result<Vec<Record>, String> {
    let mut out = Vec::new();
    while !b.is_empty() {
        if b.len() < 8 {
            return Err("truncated header".into());
        }
        let n = u32at(b, 0) as usize;
        if n < 60 || n > b.len() || n % 8 != 0 {
            return Err("invalid record length".into());
        }
        if u16at(b, 4) != 2 {
            return Err("unsupported USN record version".into());
        }
        let l = u16at(b, 56) as usize;
        let o = u16at(b, 58) as usize;
        if (l != 0 && (o < 60 || o % 2 != 0)) || l % 2 != 0 || o + l > n {
            return Err("invalid name bounds".into());
        }
        let name = String::from_utf16_lossy(
            &b[o..o + l]
                .chunks_exact(2)
                .map(|x| u16::from_le_bytes([x[0], x[1]]))
                .collect::<Vec<_>>(),
        );
        out.push(Record {
            id: u64at(b, 8),
            parent: u64at(b, 16),
            usn: u64at(b, 24) as i64,
            attrs: u32at(b, 52),
            reason: u32at(b, 40),
            name,
        });
        b = &b[n..];
    }
    Ok(out)
}
/// Volumes must be opened by device name. A bare drive letter would open
/// the drive-relative working directory instead.
pub fn device(root: &str) -> Option<String> {
    let path = root.trim_end_matches(['\\', '/']);
    let drive = path
        .strip_prefix(r"\\.\")
        .or_else(|| path.strip_prefix(r"\\?\"))
        .unwrap_or(path);
    if drive.len() == 2 && drive.as_bytes()[0].is_ascii_alphabetic() && drive.ends_with(':') {
        Some(format!(r"\\.\{}", drive.to_ascii_uppercase()))
    } else if drive.starts_with("Volume{")
        && drive.ends_with('}')
        && path.starts_with(r"\\?\")
        && drive.len() == 44
        && drive[7..]
            .trim_end_matches('}')
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        Some(path.to_string())
    } else {
        None
    }
}

pub fn profile(root: &str) -> &'static str {
    if root.starts_with(r"\\") && !root.starts_with(r"\\?\") && !root.starts_with(r"\\.\")
        || root.starts_with(r"\\?\UNC\")
    {
        return "network";
    }
    #[cfg(windows)]
    if let Some(p) = win::media(root) {
        return p;
    }
    "local"
}

#[cfg(windows)]
pub mod win {
    use super::*;
    use std::{ffi::c_void, io, os::windows::ffi::OsStrExt, path::Path};
    type H = *mut c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(p: *const u16, a: u32, s: u32, sa: H, d: u32, f: u32, t: H) -> H;
        fn CloseHandle(h: H) -> i32;
        fn DeviceIoControl(h: H, c: u32, i: H, il: u32, o: H, ol: u32, r: *mut u32, ov: H) -> i32;
        fn GetFileInformationByHandle(h: H, b: *mut Info) -> i32;
    }
    #[repr(C)]
    struct Info {
        attrs: u32,
        creation: [u32; 2],
        access: [u32; 2],
        write: [u32; 2],
        serial: u32,
        high: u32,
        low: u32,
        links: u32,
        id_high: u32,
        id_low: u32,
    }
    struct Handle(H);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    fn open(p: &Path, access: u32, flags: u32) -> io::Result<Handle> {
        let w: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
        let h = unsafe {
            CreateFileW(
                w.as_ptr(),
                access,
                7,
                std::ptr::null_mut(),
                3,
                flags,
                std::ptr::null_mut(),
            )
        };
        if h as isize == -1 {
            Err(io::Error::last_os_error())
        } else {
            Ok(Handle(h))
        }
    }
    pub fn file_id(p: &Path) -> Option<String> {
        let h = open(p, 0, 0x02200000).ok()?;
        let mut i: Info = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(h.0, &mut i) } == 0 {
            return None;
        }
        Some(format!(
            "{:08x}:{:08x}{:08x}",
            i.serial, i.id_high, i.id_low
        ))
    }
    fn ioctl(h: &Handle, code: u32, input: &mut [u8], out: &mut [u8]) -> io::Result<usize> {
        let mut n = 0;
        let ok = unsafe {
            DeviceIoControl(
                h.0,
                code,
                input.as_mut_ptr().cast(),
                input.len() as u32,
                out.as_mut_ptr().cast(),
                out.len() as u32,
                &mut n,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(n as usize)
        }
    }
    // Avoid costly attempts to read protected volume metadata for every drive
    // in a non-elevated process. Never request additional privileges.
    pub fn elevated() -> bool {
        use windows_sys::Win32::{
            Foundation::CloseHandle,
            Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
            System::Threading::{GetCurrentProcess, OpenProcessToken},
        };
        let mut token = std::ptr::null_mut();
        let mut elevated = TOKEN_ELEVATION::default();
        let mut len = 0;
        // SAFETY: the process pseudo-handle is valid, all output buffers are
        // local and live. Only the current process token is queried.
        unsafe {
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return false;
            }
            let ok = GetTokenInformation(
                token,
                TokenElevation,
                (&mut elevated as *mut TOKEN_ELEVATION).cast(),
                std::mem::size_of_val(&elevated) as u32,
                &mut len,
            );
            CloseHandle(token);
            ok != 0 && elevated.TokenIsElevated != 0
        }
    }
    /// IOCTL_STORAGE_GET_DEVICE_NUMBER reports the same device for different
    /// partitions on one disk. It is only a scheduling hint for this run.
    pub(crate) fn disk_number(root: &str) -> Option<u32> {
        let drive = root.get(..2).filter(|s| s.ends_with(':'))?;
        let device = device(drive)?;
        let h = open(Path::new(&device), 0, 0).ok()?;
        let mut info = [0u8; 12];
        let n = ioctl(&h, 0x2d1080, &mut [], &mut info).ok()?;
        (n >= 12 && u32at(&info, 0) == 7).then(|| u32at(&info, 4))
    }

    pub fn media(root: &str) -> Option<&'static str> {
        let root = root
            .strip_prefix(r"\\?\")
            .filter(|p| p.as_bytes().get(1) == Some(&b':'))
            .unwrap_or(root);
        let drive = if root.as_bytes().get(1) == Some(&b':') {
            root.get(..2)?
        } else {
            root
        };
        let device = device(drive)?;
        let mount = format!("{drive}\\")
            .encode_utf16()
            .chain(Some(0))
            .collect::<Vec<_>>();
        // SAFETY: NUL-terminated root stays alive through this synchronous call.
        if unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(mount.as_ptr()) } == 4 {
            return Some("network");
        }
        let h = open(Path::new(&device), 0, 0).ok()?;
        let mut request = [0u8; 12];
        request[0] = 7; // StorageDeviceSeekPenaltyProperty, PropertyStandardQuery
        let mut info = [0u8; 32];
        let n = ioctl(&h, 0x2d1400, &mut request, &mut info).ok()?;
        (n >= 9 && u32at(&info, 4) >= 9).then_some(if info[8] != 0 { "hdd" } else { "ssd" })
    }

    /// Read only allocated file records using the filesystem API. Windows
    /// can skip holes, so always advance from the returned record number.
    pub(crate) fn records(
        root: &str,
        mut consume: impl FnMut(u64, &[u8]) -> crate::R<()>,
    ) -> crate::R<()> {
        let device = device(root).ok_or("Укажите корень тома NTFS")?;
        let h = open(Path::new(&device), 0x80000000, 0)?;
        let mut info = [0u8; 128];
        let n = ioctl(&h, 0x90064, &mut [], &mut info)?; // FSCTL_GET_NTFS_VOLUME_DATA
        if n < 96 {
            return Err("Incomplete NTFS geometry".into());
        }
        let size = u32at(&info, 48) as usize;
        let valid = u64at(&info, 56);
        if !(512..=65536).contains(&size)
            || !size.is_power_of_two()
            || valid % size as u64 != 0
            || valid / (size as u64) < 16
            || valid / (size as u64) > 0x0000_ffff_ffff_ffff
        {
            return Err("Invalid NTFS geometry".into());
        }
        let mut ordinal = valid / size as u64 - 1;
        let mut out = vec![0u8; size + 16];
        while ordinal >= 16 {
            let n = ioctl(&h, 0x90068, &mut ordinal.to_le_bytes(), &mut out)?; // FSCTL_GET_NTFS_FILE_RECORD
            if n < 12 + size || u32at(&out, 8) as usize != size {
                return Err("Incomplete file record".into());
            }
            let returned = u64at(&out, 0) & 0x0000_ffff_ffff_ffff;
            if returned > ordinal {
                return Err("NTFS cursor moved forward".into());
            }
            if returned < 16 {
                break;
            }
            consume(returned, &out[12..12 + size])?;
            ordinal = returned - 1;
        }
        Ok(())
    }

    pub fn enumerate(
        root: &str,
        mut emit: impl FnMut(Record) -> Result<(), Box<dyn std::error::Error>>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let h = open(
            Path::new(&device(root).ok_or("Укажите корень тома NTFS")?),
            0x80000000,
            0,
        )?;
        let mut input = [0u8; 24];
        input[16..24].copy_from_slice(&i64::MAX.to_le_bytes());
        let mut out = vec![0u8; 1024 * 1024];
        loop {
            let n = match ioctl(&h, 0x900b3, &mut input, &mut out) {
                Ok(n) => n,
                Err(e) if e.raw_os_error() == Some(38) => break,
                Err(e) => return Err(e.into()),
            };
            if n < 8 {
                return Err("short enumeration response".into());
            }
            if input[..8] == out[..8] {
                return Err("enumeration cursor stalled".into());
            }
            input[..8].copy_from_slice(&out[..8]);
            for r in parse(&out[8..n])? {
                emit(r)?;
            }
        }
        Ok(())
    }
    pub fn changes(
        root: &str,
        id: u64,
        start: i64,
    ) -> Result<(i64, Vec<Record>), Box<dyn std::error::Error>> {
        let (current, first, next) = journal(root)?;
        if current != id || start < first || start > next {
            return Err("USN checkpoint invalid; full reconciliation required".into());
        }
        let h = folder(root)?;
        let mut input = [0u8; 40];
        input[..8].copy_from_slice(&start.to_le_bytes());
        input[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        input[32..40].copy_from_slice(&id.to_le_bytes());
        let mut out = vec![0u8; 1024 * 1024]; // FSCTL_READ_UNPRIVILEGED_USN_JOURNAL returns FRNs but may omit names.
        let n = ioctl(&h, 0x903ab, &mut input, &mut out)?;
        if n < 8 {
            return Err("short USN response".into());
        }
        let cursor = u64at(&out, 0) as i64;
        if cursor < start {
            return Err("USN cursor regressed".into());
        }
        Ok((cursor, parse(&out[8..n])?))
    }

    fn folder(root: &str) -> io::Result<Handle> {
        let root = if root.starts_with(r"\\.\") && root.ends_with(':') {
            format!("{}\\", &root[4..])
        } else {
            root.to_owned()
        };
        open(Path::new(&root), 0, 0x02200000)
    }
    pub fn journal(root: &str) -> io::Result<(u64, i64, i64)> {
        let h = folder(root)?;
        let mut out = [0u8; 128];
        let n = ioctl(&h, 0x900f4, &mut [], &mut out)?;
        if n < 56 {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "short journal"));
        }
        Ok((
            u64at(&out, 0),
            (u64at(&out, 8) as i64).max(u64at(&out, 24) as i64),
            u64at(&out, 16) as i64,
        ))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn valid() {
        let mut b = [0u8; 64];
        b[..4].copy_from_slice(&64u32.to_le_bytes());
        b[4] = 2;
        b[8] = 42;
        b[56] = 2;
        b[58] = 60;
        b[60] = 65;
        let r = parse(&b).unwrap();
        assert_eq!(r[0].id, 42);
        assert_eq!(r[0].name, "A");
    }
    #[test]
    fn devices() {
        assert_eq!(device(r"C:\"), Some(r"\\.\C:".into()));
        assert_eq!(device(r"\\.\d:"), Some(r"\\.\D:".into()));
        assert_eq!(
            device(r"\\?\Volume{c38ce3e8-324f-11ee-8047-806e6f6e6963}\"),
            Some(r"\\?\Volume{c38ce3e8-324f-11ee-8047-806e6f6e6963}".into())
        );
        assert!(device(r"C:\Folder").is_none());
        assert!(device(r"\\server\share").is_none());
        assert_eq!(profile(r"\\server\share"), "network");
    }
    #[test]
    fn malformed() {
        assert!(parse(&[0; 8]).is_err());
        assert!(parse(&[0; 3]).is_err());
    }
}
