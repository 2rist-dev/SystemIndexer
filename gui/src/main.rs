#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod backend;
mod duplicates;
mod logger;
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
fn main(){
 std::env::set_var("QT_QUICK_CONTROLS_STYLE","Basic");
 let _=backend::data_dir();
 logger::install();
 let mut app=QGuiApplication::new();
 let mut engine=QQmlApplicationEngine::new();
 if let Some(e)=engine.as_mut(){e.load(&QUrl::from("qrc:/qt/qml/SystemIndexer/qml/Main.qml"));}
 if let Some(a)=app.as_mut(){a.exec();}
 logger::event("INFO", "SystemIndexer GUI stopped");
}
