use cxx_qt_build::{CxxQtBuilder, QmlModule};
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=src/qt_logger.cpp");
    println!("cargo:rerun-if-changed=src/qa.cpp");
    println!("cargo:rerun-if-changed=src/tray.cpp");
    println!("cargo:rerun-if-env-changed=QMAKE");
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-changed=qml");
    let qmake = env::var_os("QMAKE").unwrap_or_else(|| "qmake".into());
    let out = Command::new(qmake)
        .args(["-query", "QT_INSTALL_HEADERS"])
        .output()
        .expect("qmake headers");
    assert!(out.status.success(), "qmake headers query failed");
    let headers = PathBuf::from(String::from_utf8(out.stdout).unwrap().trim());
    let qa = env::var_os("CARGO_FEATURE_QA").is_some();
    let mut cpp = cc::Build::new();
    cpp.cpp(true)
        .std("c++17")
        .flag_if_supported("/Zc:__cplusplus")
        .flag_if_supported("/permissive-")
        .flag_if_supported("/utf-8")
        .flag_if_supported("/EHsc")
        .include(&headers)
        .file("src/qt_logger.cpp")
        .file("src/tray.cpp");
    for m in ["QtCore", "QtGui", "QtQml", "QtQuick", "QtTest"] {
        cpp.include(headers.join(m));
    }
    if qa {
        cpp.define("SI_QA", None);
        cpp.file("src/qa.cpp");
    }
    cpp.compile("si_qt_logger");
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-lib=shell32");
        println!("cargo:rustc-link-lib=user32");
        let dir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        let resource = dir.join("app.res");
        let rc = dir.join("app.rc");
        let version = env!("CARGO_PKG_VERSION");
        let numbers = version.split('-').next().unwrap().replace('.', ",");
        std::fs::write(
            &rc,
            format!(
                r#"1 ICON "assets/app.ico"
1 VERSIONINFO
 FILEVERSION {numbers},0
 PRODUCTVERSION {numbers},0
 FILEOS 0x40004
 FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904b0"
  BEGIN
   VALUE "FileDescription", "SystemIndexer"
   VALUE "FileVersion", "{version}"
   VALUE "ProductName", "SystemIndexer"
   VALUE "ProductVersion", "{version}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x0409, 1200
 END
END
"#
            ),
        )
        .unwrap();
        assert!(Command::new("rc.exe")
            .arg("/nologo")
            .arg("/fo")
            .arg(&resource)
            .arg(rc)
            .status()
            .expect("Windows SDK rc.exe")
            .success());
        println!("cargo:rustc-link-arg={}", resource.display());
    }
    let mut files: Vec<_> = std::fs::read_dir("qml")
        .unwrap()
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| p.extension().is_some_and(|s| s == "qml"))
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect();
    files.sort();
    let mut builder = CxxQtBuilder::new().qt_module("Quick");
    if qa {
        builder = builder.qt_module("Test");
    }
    builder
        .qml_module(QmlModule {
            uri: "SystemIndexer",
            rust_files: &["src/backend.rs"],
            qml_files: &files,
            ..Default::default()
        })
        .build();
}
