use crate::R;
use std::{
    env,
    path::{Path, PathBuf},
};

/// A canonical, component-boundary comparison for exclusions. Never open a file to
/// canonicalize it in the hot loop. In particular C:\foo must not match C:\foobar.
pub fn key(s: &str) -> String {
    #[cfg(windows)]
    {
        let v = s.replace('/', "\\");
        let v = if let Some(unc) = v.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else if v.as_bytes().get(5) == Some(&b':') {
            v.strip_prefix(r"\\?\").unwrap_or(&v).to_owned()
        } else {
            v
        };
        v.trim_end_matches('\\').to_lowercase()
    }
    #[cfg(not(windows))]
    {
        s.trim_end_matches('/').to_owned()
    }
}

pub fn inside(path: &str, root: &str) -> bool {
    path == root
        || path
            .strip_prefix(root)
            .is_some_and(|s| s.starts_with(std::path::MAIN_SEPARATOR))
}

pub fn absolute(p: &Path) -> R<PathBuf> {
    if p.components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Ok(std::fs::canonicalize(p)?);
    }
    Ok(std::path::absolute(p)?)
}

#[derive(Debug, Default, Clone)]
pub struct Exclusions {
    // Most directories have no matching excluded child. Test the parent once.
    by_parent: std::collections::HashMap<String, Vec<String>>,
    excluded: Vec<String>,
}
impl Exclusions {
    pub fn new(db: &Path, rules: &str, other: Option<&Path>) -> R<Self> {
        let mut this = Self::default();
        for r in rules.lines().map(str::trim).filter(|s| !s.is_empty()) {
            let path = Path::new(r);
            if !path.is_absolute() {
                return Err(format!("Исключение должно быть абсолютным путём: {r}").into());
            }
            this.add(path)?;
        }
        if let Some(control) = env::var_os("SI_CONTROL") {
            this.add(Path::new(&control))?;
        }
        if let Some(root) = crate::cleaner::vault_root() {
            this.add(&root)?;
        }
        if let Some(local) = env::var_os("LOCALAPPDATA").filter(|s| Path::new(s).is_absolute()) {
            this.add(&PathBuf::from(local).join("SystemIndexer/Registry"))?;
        }
        for file in [Some(db), other].into_iter().flatten() {
            let file = absolute(file)?;
            if let Some(parent) = file.parent() {
                if parent
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("data"))
                    && file
                        .file_name()
                        .is_some_and(|s| s.eq_ignore_ascii_case("index.sqlite"))
                {
                    this.add(parent)?;
                }
            }
            for path in [
                file.clone(),
                file.with_extension("checkpoint.sqlite"),
                file.with_extension("incremental.sqlite"),
                file.with_extension("previous.tmp"),
                file.with_extension("previous.sqlite"),
                file.with_extension("backup.sqlite"),
                file.with_extension("upgrade.sqlite"),
            ] {
                for suffix in [
                    "",
                    "-wal",
                    "-shm",
                    "-journal",
                    ".writer.lock",
                    ".rebuild.lock",
                    ".watch.lock",
                    ".backups",
                    ".volumes",
                    ".updates",
                ] {
                    let mut name = path.as_os_str().to_owned();
                    name.push(suffix);
                    this.add(Path::new(&name))?;
                }
            }
        }
        Ok(this)
    }

    fn add(&mut self, p: &Path) -> R<()> {
        let p = absolute(p)?;
        self.excluded.push(key(&p.to_string_lossy()));
        if let (Some(parent), Some(name)) = (p.parent(), p.file_name()) {
            self.by_parent
                .entry(key(&parent.to_string_lossy()))
                .or_default()
                .push(key(&name.to_string_lossy()));
        }
        Ok(())
    }
    pub fn contains(&self, p: &Path) -> bool {
        let k = key(&p.to_string_lossy());
        self.excluded.iter().any(|x| inside(&k, x))
    }
    pub fn names(&self, p: &Path) -> &[String] {
        self.by_parent
            .get(&key(&p.to_string_lossy()))
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}
pub fn normalized_roots(roots: &[String], excluded: &Exclusions) -> R<Vec<String>> {
    let mut out: Vec<String> = vec![];
    for s in roots.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        #[cfg(windows)]
        let fixed = if s.len() == 2 && s.as_bytes()[1] == b':' {
            format!("{s}\\")
        } else {
            s.to_owned()
        };
        #[cfg(windows)]
        let s = &fixed;
        let path = absolute(Path::new(s))?;
        if excluded.contains(&path) {
            return Err(format!("Путь исключён из индекса: {s}").into());
        }
        let display = path.to_string_lossy().into_owned();
        let normalized = key(&display);
        if out.iter().any(|p| inside(&normalized, &key(p))) {
            continue;
        }
        out.retain(|p| !inside(&key(p), &normalized));
        out.push(display);
    }
    if out.is_empty() {
        return Err("Выберите хотя бы один диск или папку".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn boundaries() {
        assert!(inside(&key("C:/Dir/file"), &key("C:/Dir")));
        assert!(!inside(&key("C:/Directory"), &key("C:/Dir")));
        #[cfg(windows)]
        assert_eq!(key(r"\\?\C:\Users\Ёж\"), key("c:/users/ёж"));
    }
}
