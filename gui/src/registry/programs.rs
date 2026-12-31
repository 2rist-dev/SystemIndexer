//! Read-only Windows inventories. Never evaluate command strings from registry values.
use super::*;
use std::path::PathBuf;

fn string(key: &Key, name: &str) -> String {
    key.read(name)
        .ok()
        .flatten()
        .and_then(|v| v.text())
        .unwrap_or_default()
}
fn detail(v: &str) -> String {
    v.chars().take(2048).collect()
}
fn approved(root: &str, group: &str, name: &str) -> &'static str {
    let path = format!(
        r"{root}\SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\{group}"
    );
    let state = Key::open(&path, KEY_QUERY_VALUE)
        .ok()
        .and_then(|k| k.read(name).ok().flatten());
    match state.as_ref().and_then(|x| x.data.first()) {
        Some(2 | 6) => "Включено",
        Some(3 | 7) => "Отключено",
        _ => "Нет данных",
    }
}

pub(super) fn list(startup: bool, stop: &AtomicBool) -> R<Value> {
    let mut rows = vec![];
    let mut skipped = 0usize;
    let mut truncated = false;
    let mut seen = std::collections::HashSet::new();
    for (root, scope) in [
        ("HKEY_CURRENT_USER", "Пользователь"),
        ("HKEY_LOCAL_MACHINE", "Все пользователи"),
    ] {
        for (prefix, is32) in [(r"SOFTWARE", false), (r"SOFTWARE\WOW6432Node", true)] {
            let branches: &[&str] = if startup {
                &["Run", "RunOnce"]
            } else {
                &["Uninstall"]
            };
            for branch in branches {
                cancelled(stop)?;
                let path = format!(r"{root}\{prefix}\Microsoft\Windows\CurrentVersion\{branch}");
                let key = match Key::open(&path, KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE) {
                    Ok(k) => k,
                    Err(e) => {
                        if e.downcast_ref::<std::io::Error>()
                            .and_then(|x| x.raw_os_error())
                            != Some(2)
                        {
                            skipped += 1
                        }
                        continue;
                    }
                };
                if startup {
                    let (names, more) = key.names(stop, 4096)?;
                    truncated |= more;
                    for (name, kind, _) in names {
                        cancelled(stop)?;
                        if !matches!(kind, REG_SZ | REG_EXPAND_SZ) {
                            continue;
                        }
                        let group = if is32 { "Run32" } else { "Run" };
                        let state = if *branch == "RunOnce" {
                            "Однократно"
                        } else {
                            approved(root, group, &name)
                        };
                        rows.push(json!({"name":name,"details":detail(&string(&key,&name)),"scope":scope,
                            "source":if is32{format!("{branch} · 32")}else{branch.to_string()},"path":path,"state":state}));
                    }
                } else {
                    let (children, more) = key.children(stop, 8192)?;
                    truncated |= more;
                    for child in children {
                        cancelled(stop)?;
                        let target = format!("{path}\\{child}");
                        let Ok(item) = Key::open(&target, KEY_QUERY_VALUE) else {
                            skipped += 1;
                            continue;
                        };
                        let name = string(&item, "DisplayName");
                        if name.trim().is_empty() || string(&item, "SystemComponent") == "1" {
                            continue;
                        }
                        let version = string(&item, "DisplayVersion");
                        let publisher = string(&item, "Publisher");
                        let location = string(&item, "InstallLocation");
                        if !seen.insert((
                            name.clone(),
                            version.clone(),
                            publisher.clone(),
                            location.clone(),
                            scope,
                            is32,
                        )) {
                            continue;
                        }
                        let size = string(&item, "EstimatedSize")
                            .parse::<u64>()
                            .unwrap_or(0)
                            .saturating_mul(1024);
                        rows.push(json!({"name":detail(&name),"details":detail(&publisher),"version":detail(&version),
                            "location":detail(&location),"path":target,"scope":scope,"bytes":size,
                            "date":detail(&string(&item,"InstallDate")),"source":if is32{"32 бита"}else{"Основная"}}));
                    }
                }
            }
        }
        if startup {
            let var = if root == "HKEY_CURRENT_USER" {
                "APPDATA"
            } else {
                "PROGRAMDATA"
            };
            let Some(base) = std::env::var_os(var) else {
                continue;
            };
            let folder = PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
            if let Ok(files) = std::fs::read_dir(folder) {
                for file in files.flatten() {
                    cancelled(stop)?;
                    let name = file.file_name().to_string_lossy().to_string();
                    if name.eq_ignore_ascii_case("desktop.ini")
                        || !file.file_type().is_ok_and(|t| t.is_file())
                    {
                        continue;
                    }
                    rows.push(json!({"name":name,"details":file.path(),"scope":scope,"source":"Папка","path":"",
                        "state":approved(root,"StartupFolder",&name)}));
                }
            }
        }
    }
    rows.sort_by_cached_key(|r| r["name"].as_str().unwrap_or_default().to_lowercase());
    Ok(json!({"rows":rows,"skipped":skipped,"truncated":truncated}))
}
