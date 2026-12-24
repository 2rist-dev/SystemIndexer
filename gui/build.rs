use cxx_qt_build::{CxxQtBuilder,QmlModule};
fn main(){
 println!("cargo:rerun-if-changed=src/qt_logger.cpp");
 println!("cargo:rerun-if-env-changed=QMAKE");
 let qmake=std::env::var_os("QMAKE").unwrap_or_else(|| "qmake".into());
 let out=std::process::Command::new(qmake).args(["-query","QT_INSTALL_HEADERS"]).output().expect("qmake headers");
 assert!(out.status.success(), "qmake headers query failed");
 let headers=std::path::PathBuf::from(String::from_utf8(out.stdout).unwrap().trim());
 cc::Build::new().cpp(true).std("c++17").flag_if_supported("/Zc:__cplusplus").flag_if_supported("/permissive-").flag_if_supported("/utf-8").flag_if_supported("/EHsc").include(&headers).include(headers.join("QtCore")).file("src/qt_logger.cpp").compile("si_qt_logger");
 CxxQtBuilder::new().qml_module(QmlModule { uri: "SystemIndexer", rust_files: &["src/backend.rs"], qml_files: &["qml/Main.qml"], ..Default::default() }).build();
}
