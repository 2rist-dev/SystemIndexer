use std::{io::Write, path::PathBuf, sync::Mutex};
static LOG: Mutex<()> = Mutex::new(());
const MAX: u64 = 5 * 1024 * 1024;
fn directory() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let parent = exe.parent().unwrap_or(std::path::Path::new("."));
    let root = if parent.file_name().and_then(|x| x.to_str()) == Some("dist") { parent.parent().unwrap_or(parent) } else { parent };
    let dir = root.join("Data").join("logs");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
fn write(message: &str) -> std::io::Result<()> {
    let _guard = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let dir = directory()?;
    let path = dir.join("system-indexer.log");
    if std::fs::metadata(&path).map(|m| m.len() >= MAX).unwrap_or(false) {
        let old = dir.join("system-indexer.log.1");
        if old.exists() { std::fs::remove_file(&old)?; }
        std::fs::rename(&path, old)?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(f, "{}", message.replace('\r', "\\r").replace('\n', "\\n"))
}
pub fn event(level: &str, message: &str) {
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let _ = write(&format!("[unix {}.{:03}] [{}] {}", ts.as_secs(), ts.subsec_millis(), level, message));
}
#[no_mangle]
pub extern "C" fn si_log_bytes(ptr: *const u8, len: usize) {
    if ptr.is_null() || len == 0 { return; }
    let _ = std::panic::catch_unwind(|| {
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        let _ = write(&String::from_utf8_lossy(bytes));
    });
}
extern "C" { fn si_install_qt_logger(); }
pub fn install() {
    unsafe { si_install_qt_logger(); }
    std::panic::set_hook(Box::new(|info| event("PANIC", &info.to_string())));
    event("INFO", "SystemIndexer GUI started");
}
