use serde_json::{json, Value};
use std::{
    fs, io,
    path::{Path, PathBuf},
};
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
use system_indexer::R;

fn absolute(value: &Value, key: &str) -> R<PathBuf> {
    let raw = value[key].as_str().unwrap_or_default().trim();
    if raw.is_empty() {
        return Err(format!("Не указан путь: {key}").into());
    }
    let path = PathBuf::from(raw);
    if !path.is_absolute() {
        return Err("Операции доступны только для абсолютных путей Windows".into());
    }
    Ok(path)
}

fn ensure_existing(path: &Path) -> R<()> {
    if !path.exists() {
        return Err(format!("Объект не найден: {}", path.display()).into());
    }
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> io::Result<u64> {
    let metadata = fs::symlink_metadata(source)?;
    if metadata.file_type().is_symlink() {
        return Err(io::Error::other(
            "Символические ссылки не копируются автоматически",
        ));
    }
    if metadata.is_dir() {
        fs::create_dir(destination)?;
        let mut count = 0;
        for item in fs::read_dir(source)? {
            let item = item?;
            let target = destination.join(item.file_name());
            count += copy_tree(&item.path(), &target)?;
        }
        Ok(count)
    } else {
        fs::copy(source, destination)?;
        Ok(1)
    }
}

fn destination_for(source: &Path, destination: &Path) -> R<PathBuf> {
    if !destination.is_dir() {
        return Err(format!("Папка назначения не найдена: {}", destination.display()).into());
    }
    let name = source.file_name().ok_or("У объекта нет имени")?;
    let target = destination.join(name);
    if target.exists() {
        return Err(format!("В папке уже есть объект с именем «{}»", target.display()).into());
    }
    Ok(target)
}

#[cfg(windows)]
fn recycle(paths: &[PathBuf]) -> R<()> {
    use std::ffi::c_void;
    #[repr(C)]
    struct FileOp {
        hwnd: *mut c_void,
        function: u32,
        from: *const u16,
        to: *const u16,
        flags: u16,
        aborted: i32,
        mappings: *mut c_void,
        title: *const u16,
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHFileOperationW(op: *mut FileOp) -> i32;
    }
    let mut buffer: Vec<u16> = Vec::new();
    for path in paths {
        buffer.extend(path.as_os_str().encode_wide());
        buffer.push(0);
    }
    buffer.push(0);
    let mut op = FileOp {
        hwnd: std::ptr::null_mut(),
        function: 3,
        from: buffer.as_ptr(),
        to: std::ptr::null(),
        flags: 0x0040 | 0x0010 | 0x0004 | 0x0400,
        aborted: 0,
        mappings: std::ptr::null_mut(),
        title: std::ptr::null(),
    };
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        return Err(io::Error::from_raw_os_error(code).into());
    }
    if op.aborted != 0 {
        return Err("Операция отменена Windows".into());
    }
    Ok(())
}

#[cfg(not(windows))]
fn recycle(paths: &[PathBuf]) -> R<()> {
    let _ = paths;
    Err("Корзина Windows доступна только в Windows-сборке".into())
}

pub fn run(value: &Value) -> R<Value> {
    let op = value["op"].as_str().unwrap_or_default();
    match op {
        "paste" => {
            let destination = absolute(value, "destination")?;
            ensure_existing(&destination)?;
            let cut = value["cut"].as_bool().unwrap_or(false);
            let sources = value["sources"]
                .as_array()
                .ok_or("Не выбран объект для вставки")?;
            if sources.is_empty() {
                return Err("Не выбран объект для вставки".into());
            }
            let mut targets = Vec::new();
            for source in sources {
                let source = PathBuf::from(source.as_str().unwrap_or_default());
                if !source.is_absolute() {
                    return Err("Источник должен быть абсолютным путём".into());
                }
                ensure_existing(&source)?;
                let target = destination_for(&source, &destination)?;
                if source.is_dir() && destination.starts_with(&source) {
                    return Err("Нельзя вставить папку внутрь самой себя".into());
                }
                targets.push((source, target));
            }
            let mut count = 0u64;
            for (source, target) in &targets {
                if cut {
                    fs::rename(source, target)?;
                    count += 1;
                } else {
                    count += copy_tree(source, target)?;
                }
            }
            Ok(json!({"ok":true,"op":op,"count":count,"cut":cut,"destination":destination}))
        }
        "rename" => {
            let source = absolute(value, "path")?;
            ensure_existing(&source)?;
            let name = value["name"].as_str().unwrap_or_default().trim();
            if name.is_empty() || name == "." || name == ".." || name.contains(['\\', '/']) {
                return Err("Введите только новое имя без пути".into());
            }
            let target = source
                .parent()
                .ok_or("Не удалось определить папку")?
                .join(name);
            if target.exists() {
                return Err(
                    format!("В папке уже есть объект с именем «{}»", target.display()).into(),
                );
            }
            fs::rename(&source, &target)?;
            Ok(json!({"ok":true,"op":op,"path":source,"new_path":target}))
        }
        "mkdir" => {
            let destination = absolute(value, "destination")?;
            ensure_existing(&destination)?;
            if !destination.is_dir() {
                return Err("Назначение должно быть папкой".into());
            }
            let name = value["name"].as_str().unwrap_or_default().trim();
            if name.is_empty() || name == "." || name == ".." || name.contains(['\\', '/']) {
                return Err("Введите имя папки без пути".into());
            }
            let target = destination.join(name);
            if target.exists() {
                return Err(format!("Папка уже существует: {}", target.display()).into());
            }
            fs::create_dir(&target)?;
            Ok(json!({"ok":true,"op":op,"path":target}))
        }
        "trash" => {
            let items = value["paths"].as_array().ok_or("Не выбран объект")?;
            let paths: Vec<PathBuf> = items
                .iter()
                .filter_map(|v| v.as_str())
                .map(PathBuf::from)
                .collect();
            if paths.is_empty() {
                return Err("Не выбран объект".into());
            }
            for path in &paths {
                ensure_existing(path)?;
            }
            recycle(&paths)?;
            Ok(json!({"ok":true,"op":op,"count":paths.len()}))
        }
        _ => Err(format!("Неизвестная файловая операция: {op}").into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copy_rename_and_folder_are_safe() -> R<()> {
        let root = std::env::temp_dir().join(format!("si-file-ops-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("src/sub"))?;
        fs::write(root.join("src/a.txt"), b"a")?;
        fs::write(root.join("src/sub/b.txt"), b"b")?;
        fs::create_dir(root.join("dst"))?;
        run(
            &json!({"op":"paste","sources":[root.join("src").to_string_lossy()],"destination":root.join("dst").to_string_lossy()}),
        )?;
        assert_eq!(fs::read(root.join("dst/src/sub/b.txt"))?, b"b");
        run(
            &json!({"op":"rename","path":root.join("dst/src").to_string_lossy(),"name":"renamed"}),
        )?;
        run(&json!({"op":"mkdir","destination":root.to_string_lossy(),"name":"new"}))?;
        assert!(root.join("dst/renamed").is_dir() && root.join("new").is_dir());
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
