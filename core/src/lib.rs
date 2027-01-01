//! Common engine for the desktop application, local MCP server and CLI.
mod catalog;
pub mod cleaner;
mod events;
pub mod feed;
mod jobs;
mod journal;
mod listing;
pub mod mcp;
#[cfg(windows)]
mod mft;
pub mod monitor;
pub mod ntfs;
pub mod roots;
mod paths;
pub mod scan;
pub mod search;
mod sql;
pub mod storage;
pub mod sync;
pub mod volumes;
use std::{error::Error, fs, path::Path};
pub type R<T> = Result<T, Box<dyn Error>>;
pub const SCHEMA:&str="CREATE TABLE volumes(id INTEGER PRIMARY KEY,root TEXT); CREATE TABLE entries(id INTEGER PRIMARY KEY,volume INTEGER,parent INTEGER,name TEXT,kind INTEGER,bytes INTEGER,mtime INTEGER,attrs INTEGER,file_id TEXT,allocated INTEGER); CREATE TABLE errors(volume INTEGER,path TEXT,message TEXT); CREATE TABLE mounts(volume INTEGER,path TEXT); CREATE TABLE scan_state(status TEXT); INSERT INTO scan_state VALUES('running'); PRAGMA user_version=1;";
#[cfg(windows)]
pub mod win {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path};
    #[link(name = "kernel32")]
    extern "system" {
        fn FindFirstVolumeW(b: *mut u16, n: u32) -> *mut c_void;
        fn FindNextVolumeW(h: *mut c_void, b: *mut u16, n: u32) -> i32;
        fn FindVolumeClose(h: *mut c_void) -> i32;
        fn GetVolumePathNamesForVolumeNameW(v: *const u16, b: *mut u16, n: u32, r: *mut u32)
            -> i32;
        fn GetCompressedFileSizeW(p: *const u16, h: *mut u32) -> u32;
        fn SetLastError(e: u32);
        fn GetLastError() -> u32;
    }
    pub fn roots() -> std::io::Result<Vec<String>> {
        unsafe {
            let mut b = vec![0u16; 1024];
            let h = FindFirstVolumeW(b.as_mut_ptr(), 1024);
            if h as isize == -1 {
                return Err(std::io::Error::last_os_error());
            }
            let mut out = Vec::new();
            loop {
                out.push(String::from_utf16_lossy(
                    &b[..b.iter().position(|x| *x == 0).unwrap_or(b.len())],
                ));
                if FindNextVolumeW(h, b.as_mut_ptr(), 1024) == 0 {
                    let e = GetLastError();
                    FindVolumeClose(h);
                    if e != 18 {
                        return Err(std::io::Error::from_raw_os_error(e as i32));
                    }
                    break;
                }
            }
            Ok(out)
        }
    }
    pub fn mounts(s: &str) -> Vec<String> {
        unsafe {
            let v: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
            let mut b = vec![0u16; 32768];
            let mut n = 0;
            if GetVolumePathNamesForVolumeNameW(v.as_ptr(), b.as_mut_ptr(), b.len() as u32, &mut n)
                == 0
            {
                return vec![];
            }
            b.split(|x| *x == 0)
                .take_while(|x| !x.is_empty())
                .map(String::from_utf16_lossy)
                .collect()
        }
    }
    pub fn allocated(p: &Path) -> Option<i64> {
        unsafe {
            let v: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
            let mut h = 0;
            SetLastError(0);
            let l = GetCompressedFileSizeW(v.as_ptr(), &mut h);
            if l == u32::MAX && GetLastError() != 0 {
                None
            } else {
                i64::try_from(((h as u64) << 32) | l as u64).ok()
            }
        }
    }
}
pub(crate) fn metadata(p: &Path, m: &fs::Metadata) -> (i64, bool, Option<String>, Option<i64>) {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        let a = m.file_attributes();
        let r = a & 1024 != 0;
        (
            a as i64,
            r,
            ntfs::win::file_id(p),
            if m.is_file() && !r {
                win::allocated(p)
            } else {
                None
            },
        )
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let _ = p;
        (
            0,
            m.file_type().is_symlink(),
            Some(format!("{}:{}", m.dev(), m.ino())),
            Some((m.blocks() * 512) as i64),
        )
    }
}
