#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod backend;
mod duplicates;
mod export;
mod file_ops;
mod logger;
mod queries;
#[cfg(windows)]
mod registry;

use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
extern "C" {
    fn si_icon(data: *const u8, len: usize);
    fn si_ready() -> bool;
    #[cfg(feature = "qa")]
    fn si_qa_start();
}

fn main() {
    std::env::set_var("QT_QUICK_CONTROLS_STYLE", "Basic");
    let _ = backend::data_dir();
    logger::install();
    let mut app = QGuiApplication::new();
    let icon = include_bytes!("../assets/logo.png");
    unsafe {
        si_icon(icon.as_ptr(), icon.len());
    }
    let mut engine = QQmlApplicationEngine::new();
    let url = QUrl::from("qrc:/qt/qml/SystemIndexer/qml/Main.qml");
    #[cfg(feature = "qa")]
    let url = if std::env::var_os("SI_QA_SOURCE").is_some() {
        QUrl::from_local_file(&cxx_qt_lib::QString::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/qml/Main.qml"
        )))
    } else {
        url
    };
    if let Some(e) = engine.as_mut() {
        e.load(&url);
    }
    if !unsafe { si_ready() } {
        logger::event("ERROR", "Не удалось создать окно. Проверьте сообщения Qt.");
        std::process::exit(2);
    }
    #[cfg(feature = "qa")]
    unsafe {
        si_qa_start();
    }
    if let Some(a) = app.as_mut() {
        a.exec();
    }
    logger::event("INFO", "SystemIndexer GUI stopped");
}
