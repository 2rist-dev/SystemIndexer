//! Local Windows registry access. Only explicit editor actions open a key
//! with KEY_SET_VALUE. No key creation/deletion in production.
use super::*;
use std::{io, ptr};
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};

pub(super) const ROOTS: [&str; 5] = [
    "HKEY_CURRENT_USER",
    "HKEY_LOCAL_MACHINE",
    "HKEY_CLASSES_ROOT",
    "HKEY_USERS",
    "HKEY_CURRENT_CONFIG",
];
const ALIASES: [&str; 5] = ["HKCU", "HKLM", "HKCR", "HKU", "HKCC"];
const MAX_VALUE: usize = 1024 * 1024;

pub(super) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
pub(super) fn canonical(raw: &str) -> R<String> {
    let raw = raw.trim_end_matches('\\');
    if raw.contains('\0') || raw.contains("\\\\") || raw.encode_utf16().count() > 32767 {
        return Err("Недопустимый путь в реестре".into());
    }
    let (head, sub) = raw.split_once('\\').unwrap_or((raw, ""));
    let i = ROOTS
        .iter()
        .enumerate()
        .position(|(i, name)| {
            head.eq_ignore_ascii_case(name) || head.eq_ignore_ascii_case(ALIASES[i])
        })
        .ok_or("Начните путь с HKCU, HKLM, HKCR, HKU или HKCC".to_owned())?;
    Ok(if sub.is_empty() {
        ROOTS[i].to_owned()
    } else {
        format!("{}\\{sub}", ROOTS[i])
    })
}

pub(super) fn check(code: u32) -> R<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32).into())
    }
}
pub(super) struct Key {
    handle: HKEY,
    owned: bool,
}
impl Drop for Key {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: Only RegOpenKeyExW results are closed, never a predefined hive.
            unsafe {
                RegCloseKey(self.handle);
            }
        }
    }
}
impl Key {
    pub fn open(path: &str, rights: u32) -> R<Self> {
        let name = canonical(path)?;
        let (head, sub) = name.split_once('\\').unwrap_or((&name, ""));
        let root = match head {
            "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
            "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
            "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
            "HKEY_USERS" => HKEY_USERS,
            "HKEY_CURRENT_CONFIG" => HKEY_CURRENT_CONFIG,
            _ => return Err("Неизвестный куст".into()),
        };
        if sub.is_empty() {
            if rights & KEY_SET_VALUE != 0 {
                return Err("Для изменения выберите раздел внутри куста".into());
            }
            return Ok(Self {
                handle: root,
                owned: false,
            });
        }
        let mut handle = ptr::null_mut();
        // SAFETY: a known hive, terminated UTF-16 path and writable output.
        check(unsafe { RegOpenKeyExW(root, wide(sub).as_ptr(), 0, rights, &mut handle) })?;
        Ok(Self {
            handle,
            owned: true,
        })
    }

    pub fn children(&self, stop: &AtomicBool, cap: usize) -> R<(Vec<String>, bool)> {
        let mut keys = vec![];
        let mut buf = [0u16; 512];
        for index in 0..=cap {
            cancelled(stop)?;
            let mut chars = buf.len() as u32;
            // SAFETY: capacity in UTF-16 units; optional outputs are null.
            let rc = unsafe {
                RegEnumKeyExW(
                    self.handle,
                    index as u32,
                    buf.as_mut_ptr(),
                    &mut chars,
                    ptr::null(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            };
            if rc == ERROR_NO_MORE_ITEMS {
                break;
            }
            check(rc)?;
            keys.push(String::from_utf16(&buf[..chars as usize])?);
        }
        let more = keys.len() > cap;
        keys.truncate(cap);
        keys.sort_by_cached_key(|x| x.to_lowercase());
        Ok((keys, more))
    }
    pub fn names(&self, stop: &AtomicBool, cap: usize) -> R<(Vec<(String, u32, u32)>, bool)> {
        let mut out = vec![];
        let mut buf = vec![0u16; 16384];
        for i in 0..=cap {
            cancelled(stop)?;
            let mut len = buf.len() as u32;
            let mut kind = 0;
            let mut size = 0;
            // SAFETY: reserve maximum value name plus terminator. No data read.
            let rc = unsafe {
                RegEnumValueW(
                    self.handle,
                    i as u32,
                    buf.as_mut_ptr(),
                    &mut len,
                    ptr::null(),
                    &mut kind,
                    ptr::null_mut(),
                    &mut size,
                )
            };
            if rc == ERROR_NO_MORE_ITEMS {
                break;
            }
            check(rc)?;
            out.push((String::from_utf16(&buf[..len as usize])?, kind, size));
        }
        let more = out.len() > cap;
        out.truncate(cap);
        out.sort_by_cached_key(|row| row.0.to_lowercase());
        Ok((out, more))
    }
    pub fn read(&self, name: &str) -> R<Option<Raw>> {
        if name.contains('\0') || name.encode_utf16().count() > 16383 {
            return Err("Недопустимое имя параметра".into());
        }
        let name = wide(name);
        let mut kind = 0;
        let mut size = 0;
        // SAFETY: the first query obtains the size, including arbitrary binary types.
        let rc = unsafe {
            RegQueryValueExW(
                self.handle,
                name.as_ptr(),
                ptr::null(),
                &mut kind,
                ptr::null_mut(),
                &mut size,
            )
        };
        if rc == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(rc)?;
        for _ in 0..3 {
            if size as usize > MAX_VALUE {
                return Err("Параметр больше 1 МиБ".into());
            }
            let mut data = vec![0u8; (size as usize).max(1)];
            // SAFETY: the allocated buffer covers size. Retry on concurrent growth.
            let rc = unsafe {
                RegQueryValueExW(
                    self.handle,
                    name.as_ptr(),
                    ptr::null(),
                    &mut kind,
                    data.as_mut_ptr(),
                    &mut size,
                )
            };
            if rc == ERROR_MORE_DATA {
                continue;
            }
            check(rc)?;
            data.truncate(size as usize);
            return Ok(Some(Raw { kind, data }));
        }
        Err("Параметр изменяется другой программой".into())
    }
    pub fn write(&self, name: &str, value: Option<&Raw>) -> R<()> {
        if !self.owned || name.contains('\0') || name.encode_utf16().count() > 16383 {
            return Err("Проверьте раздел и имя".into());
        }
        let name = wide(name);
        // SAFETY: valid opened handle. Both buffers outlive these synchronous calls.
        let rc = match value {
            Some(v) if v.data.len() <= MAX_VALUE => unsafe {
                RegSetValueExW(
                    self.handle,
                    name.as_ptr(),
                    0,
                    v.kind,
                    v.data.as_ptr(),
                    v.data.len() as u32,
                )
            },
            Some(_) => return Err("Параметр больше 1 МиБ".into()),
            None => unsafe { RegDeleteValueW(self.handle, name.as_ptr()) },
        };
        check(rc)
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct Raw {
    pub kind: u32,
    pub data: Vec<u8>,
}
pub(super) fn label(kind: u32) -> String {
    match kind {
        REG_SZ => "REG_SZ",
        REG_EXPAND_SZ => "REG_EXPAND_SZ",
        REG_MULTI_SZ => "REG_MULTI_SZ",
        REG_DWORD => "REG_DWORD",
        REG_QWORD => "REG_QWORD",
        REG_BINARY => "REG_BINARY",
        REG_NONE => "REG_NONE",
        REG_LINK => "REG_LINK",
        REG_DWORD_BIG_ENDIAN => "REG_DWORD_BIG_ENDIAN",
        _ => return format!("Тип {kind}"),
    }
    .into()
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(bytes.len() * 3);
    for byte in bytes {
        if !s.is_empty() {
            s.push(' ')
        }
        let _ = write!(s, "{byte:02X}");
    }
    s
}
fn encoded(s: &str) -> Vec<u8> {
    s.encode_utf16().flat_map(u16::to_le_bytes).collect()
}
fn integer(s: &str) -> R<u64> {
    let s = s.trim();
    let parsed = if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16)
    } else {
        s.parse()
    };
    parsed.map_err(|_| "Введите целое неотрицательное число или число с префиксом 0x".into())
}
impl Raw {
    pub fn parse(kind: u32, value: &str) -> R<Self> {
        if value.contains('\0') {
            return Err("Встроенный нулевой символ недопустим".into());
        }
        let data = match kind {
            REG_SZ | REG_EXPAND_SZ => encoded(&format!("{value}\0")),
            REG_MULTI_SZ => {
                let mut strings = vec![];
                for row in value.lines() {
                    if row.is_empty() {
                        return Err("Уберите пустую строку внутри списка".into());
                    }
                    strings.push(row);
                }
                encoded(&format!("{}\0\0", strings.join("\0")))
            }
            REG_DWORD => u32::try_from(integer(value)?)
                .map_err(|_| "Диапазон DWORD от 0 до 4294967295")?
                .to_le_bytes()
                .to_vec(),
            REG_QWORD => integer(value)?.to_le_bytes().to_vec(),
            REG_BINARY => {
                let clean: String = value.chars().filter(|c| !c.is_whitespace()).collect();
                if !clean.bytes().all(|c| c.is_ascii_hexdigit()) || clean.len() % 2 != 0 {
                    return Err("Введите байты парами шестнадцатеричных цифр".into());
                }
                (0..clean.len())
                    .step_by(2)
                    .map(|i| u8::from_str_radix(&clean[i..i + 2], 16))
                    .collect::<Result<Vec<_>, _>>()?
            }
            _ => return Err("Этот тип поддерживает только просмотр".into()),
        };
        if data.len() > 65536 {
            return Err("Редактор поддерживает до 64 КиБ данных".into());
        }
        Ok(Self { kind, data })
    }
    pub fn text(&self) -> Option<String> {
        Some(match self.kind {
            REG_SZ | REG_EXPAND_SZ | REG_MULTI_SZ if self.data.len() % 2 == 0 => {
                let units = self
                    .data
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect::<Vec<_>>();
                let s = String::from_utf16(&units).ok()?;
                if self.kind == REG_MULTI_SZ {
                    s.trim_end_matches('\0').replace('\0', "\n")
                } else {
                    s.trim_end_matches('\0').to_owned()
                }
            }
            REG_DWORD if self.data.len() == 4 => {
                u32::from_le_bytes(self.data.as_slice().try_into().ok()?).to_string()
            }
            REG_QWORD if self.data.len() == 8 => {
                u64::from_le_bytes(self.data.as_slice().try_into().ok()?).to_string()
            }
            REG_BINARY => hex(&self.data),
            _ => return None,
        })
    }
    pub fn display(&self) -> String {
        if self.kind == REG_BINARY || self.data.len() > 65536 {
            let n = self.data.len().min(128);
            return hex(&self.data[..n]) + if self.data.len() > n { " …" } else { "" };
        }
        self.text()
            .unwrap_or_else(|| hex(&self.data[..self.data.len().min(128)]))
    }
    pub fn editable(&self) -> bool {
        self.data.len() <= 65536
            && self
                .text()
                .and_then(|text| Self::parse(self.kind, &text).ok())
                .as_ref()
                == Some(self)
    }
    pub fn pack(&self) -> Value {
        json!({"kind":self.kind,"data":self.data})
    }
    pub fn unpack(v: &Value) -> R<Option<Self>> {
        if v.is_null() {
            return Ok(None);
        }
        let kind = serde_json::from_value(v["kind"].clone())?;
        let data: Vec<u8> = serde_json::from_value(v["data"].clone())?;
        Ok(Some(Self { kind, data }))
    }
}
