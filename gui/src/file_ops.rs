use serde_json::{json, Value};
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};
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
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        || path.to_string_lossy().contains(['\0', '*', '?'])
            && !path.to_string_lossy().starts_with(r"\\?\")
    {
        return Err("Нужен абсолютный путь без масок и переходов вверх".into());
    }
    if !path.exists() {
        return Err(format!("Объект не найден: {}", path.display()).into());
    }
    Ok(())
}

fn leaf(raw: &Value) -> R<&str> {
    let name = raw["name"].as_str().unwrap_or_default();
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if name.trim().is_empty()
        || name.ends_with(['.', ' '])
        || name.contains(['\\', '/', ':', '?', '*', '<', '>', '|', '"'])
        || name.chars().any(char::is_control)
        || matches!(
            base.as_str(),
            "AUX" | "CON" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
        )
        || (base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.as_bytes()[3].is_ascii_digit())
    {
        return Err("Введите допустимое имя Windows без пути".into());
    }
    Ok(name)
}

fn reparse(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 1024 != 0
    }
    #[cfg(not(windows))]
    m.file_type().is_symlink()
}

fn child_of(path: &Path, parent: &Path) -> bool {
    #[cfg(windows)]
    {
        let key = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
        Path::new(&key(path)).starts_with(key(parent))
    }
    #[cfg(not(windows))]
    path.starts_with(parent)
}

fn move_new(source: &Path, target: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Storage::FileSystem::MoveFileW;
        let wide = |p: &Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        // MoveFileW refuses an existing destination even if it appeared
        // between the name check and the move.
        if unsafe { MoveFileW(wide(source).as_ptr(), wide(target).as_ptr()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    fs::rename(source, target)
}

fn copy_tree(source: &Path, destination: &Path) -> io::Result<u64> {
    let metadata = fs::symlink_metadata(source)?;
    if reparse(&metadata) {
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
        #[cfg(windows)]
        {
            use windows_sys::Win32::Storage::FileSystem::CopyFileW;
            let wide = |p: &Path| {
                p.as_os_str()
                    .encode_wide()
                    .chain(Some(0))
                    .collect::<Vec<_>>()
            };
            // FailIfExists must stay true for concurrent name conflicts.
            if unsafe { CopyFileW(wide(source).as_ptr(), wide(destination).as_ptr(), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        #[cfg(not(windows))]
        io::copy(
            &mut fs::File::open(source)?,
            &mut fs::File::create_new(destination)?,
        )?;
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

pub fn run(db: &Path, value: &Value) -> R<Value> {
    let mut folders = HashSet::new();
    let mut result =
        perform(db, value, &mut folders).unwrap_or_else(|e| json!({"error":e.to_string()}));
    // Include partial copies / aborted group operations. Never re-run the
    // filesystem action itself while waiting for a writer.
    system_indexer::sync::after_files(db, folders, &mut result);
    Ok(result)
}

fn protect(db: &Path, path: &Path) -> R<()> {
    let src = fs::canonicalize(path)?;
    let database = fs::canonicalize(db)?;
    if path.parent().is_none() || child_of(&database, &src) {
        return Err("Нельзя изменить корень диска, рабочую базу или её родительскую папку".into());
    }
    let c = system_indexer::storage::read(db)?;
    system_indexer::roots::check_path(&c, path)?;
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM volumes WHERE root=? COLLATE NOCASE)",
        [path.to_string_lossy()],
        |r| r.get::<_, bool>(0),
    )? {
        return Err("Сначала измените список корней индексации".into());
    }
    Ok(())
}
fn perform(db: &Path, value: &Value, folders: &mut HashSet<PathBuf>) -> R<Value> {
    let op = value["op"].as_str().unwrap_or_default();
    match op {
        "paste" => {
            let destination = absolute(value, "destination")?;
            system_indexer::roots::check_path(&system_indexer::storage::read(db)?, &destination)?;
            ensure_existing(&destination)?;
            let cut = value["cut"].as_bool().unwrap_or(false);
            let sources = value["sources"]
                .as_array()
                .ok_or("Не выбран объект для вставки")?;
            if sources.is_empty() {
                return Err("Не выбран объект для вставки".into());
            }
            let mut targets = Vec::new();
            let actual_destination = fs::canonicalize(&destination)?;
            let mut names = HashSet::new();
            for source in sources {
                let source = PathBuf::from(source.as_str().unwrap_or_default());
                if !source.is_absolute() {
                    return Err("Источник должен быть абсолютным путём".into());
                }
                ensure_existing(&source)?;
                let target = destination_for(&source, &destination)?;
                protect(db, &source)?;
                if !names.insert(target.to_string_lossy().to_lowercase()) {
                    return Err(
                        "У выбранных объектов совпадают имена. Вставьте их отдельно.".into(),
                    );
                }
                if source.is_dir() && child_of(&actual_destination, &fs::canonicalize(&source)?) {
                    return Err("Нельзя вставить папку внутрь самой себя".into());
                }
                targets.push((source, target));
            }
            folders.insert(destination.clone());
            let mut count = 0u64;
            for (source, target) in &targets {
                if cut {
                    if let Some(parent) = source.parent() {
                        folders.insert(parent.to_owned());
                    }
                    move_new(source, target)?;
                    count += 1;
                } else {
                    copy_tree(source, target)?;
                    count += 1;
                }
            }
            Ok(json!({"ok":true,"op":op,"count":count,"cut":cut,"destination":destination}))
        }
        "rename" => {
            let source = absolute(value, "path")?;
            ensure_existing(&source)?;
            protect(db, &source)?;
            let name = leaf(value)?;
            let target = source
                .parent()
                .ok_or("Не удалось определить папку")?
                .join(name);
            if target.exists() {
                return Err(
                    format!("В папке уже есть объект с именем «{}»", target.display()).into(),
                );
            }
            move_new(&source, &target)?;
            folders.insert(source.parent().unwrap().to_owned());
            Ok(json!({"ok":true,"op":op,"path":source,"new_path":target}))
        }
        "mkdir" => {
            let destination = absolute(value, "destination")?;
            system_indexer::roots::check_path(&system_indexer::storage::read(db)?, &destination)?;
            ensure_existing(&destination)?;
            if !destination.is_dir() {
                return Err("Назначение должно быть папкой".into());
            }
            let name = leaf(value)?;
            let target = destination.join(name);
            if target.exists() {
                return Err(format!("Папка уже существует: {}", target.display()).into());
            }
            fs::create_dir(&target)?;
            folders.insert(destination);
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
                protect(db, path)?;
                let str_path = path.to_string_lossy();
                if str_path.contains(['\0', '?', '*']) || str_path.starts_with(r"\\") {
                    return Err("Корзина доступна для обычных локальных путей".into());
                }
                if let Some(parent) = path.parent() {
                    folders.insert(parent.to_owned());
                }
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
    use system_indexer::{scan, search, storage};

    #[test]
    fn copy_rename_and_folder_are_safe() -> R<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("tree");
        let db = temp.path().join("index.sqlite");
        fs::create_dir_all(root.join("src/sub"))?;
        fs::write(root.join("src/a.txt"), b"a")?;
        fs::write(root.join("src/sub/b.txt"), b"b")?;
        fs::create_dir(root.join("dst"))?;
        scan::build(
            &db,
            &[root.display().to_string()],
            false,
            &scan::Settings::default(),
            &scan::Control::default(),
        )?;
        let reader = storage::read(&db)?;
        let exists =
            |p: &str| search::resolve(&reader, &root.join(p).display().to_string()).is_ok();
        let check = |payload: Value| -> R<()> {
            let value = run(&db, &payload)?;
            assert_eq!(value["index_updated"], true, "{value}");
            assert_eq!(value["ok"], true);
            eprintln!("{value}");
            Ok(())
        };
        let copy =
            json!({"op":"paste","sources":[root.join("src")],"destination":root.join("dst")});
        check(copy.clone())?;
        assert_eq!(fs::read(root.join("dst/src/sub/b.txt"))?, b"b");
        assert!(exists("dst/src/sub/b.txt"));
        assert!(run(&db, &copy)?["error"].is_string());
        check(json!({"op":"rename","path":root.join("dst/src"),"name":"renamed"}))?;
        assert!(!exists("dst/src") && exists("dst/renamed/sub/b.txt"));
        check(json!({"op":"mkdir","destination":root,"name":"new"}))?;
        assert!(exists("new"));
        check(
            json!({"op":"paste","cut":true,"sources":[root.join("src/a.txt")],"destination":root.join("new")}),
        )?;
        assert!(exists("new/a.txt") && !exists("src/a.txt"));
        for bad in ["..", "d:alias", "CON.txt", "a\\b", "new.", "*"] {
            assert!(
                run(&db, &json!({"op":"mkdir","destination":root,"name":bad}))?["error"]
                    .is_string()
            );
        }
        assert!(run(&db, &json!({"op":"rename","path":root,"name":"bad"}))?["error"].is_string());
        assert!(run(
            &db,
            &json!({"op":"paste","sources":[root.join("src")],"destination":root.join("src/sub")})
        )?["error"]
            .is_string());
        storage::check(&reader, true)
    }
}
