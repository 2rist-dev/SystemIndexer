//! Bounded, read-only content comparison. Hashes are only a prefilter.
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Read},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::Instant,
};
#[derive(Clone, Debug)]
pub struct Candidate {
    pub id: i64,
    pub path: String,
    pub name: String,
    pub bytes: u64,
}
fn check(cancel: &AtomicBool, deadline: Instant) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) || Instant::now() >= deadline {
        Err(io::Error::new(
            io::ErrorKind::Interrupted,
            "comparison cancelled or timed out",
        ))
    } else {
        Ok(())
    }
}
fn open(c: &Candidate) -> io::Result<File> {
    let m = fs::symlink_metadata(&c.path)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("reparse point"));
        }
    }
    if !m.is_file() || m.len() != c.bytes {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file changed"));
    }
    File::open(&c.path)
}
fn fingerprint_raw(c: &Candidate, cancel: &AtomicBool, deadline: Instant) -> io::Result<u64> {
    let mut f = open(c)?;
    let before = f.metadata()?.modified()?;
    let mut h = 0xcbf29ce484222325u64;
    let mut buf = vec![0; 256 * 1024];
    let mut left = c.bytes;
    while left > 0 {
        check(cancel, deadline)?;
        let n = left.min(buf.len() as u64) as usize;
        f.read_exact(&mut buf[..n])?;
        for b in &buf[..n] {
            h = (h ^ u64::from(*b)).wrapping_mul(0x100000001b3);
        }
        left -= n as u64;
    }
    if f.metadata()?.len() != c.bytes || f.metadata()?.modified()? != before {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "file changed"));
    }
    Ok(h)
}
fn equal(a: &Candidate, b: &Candidate, cancel: &AtomicBool, deadline: Instant) -> io::Result<bool> {
    let (mut x, mut y) = (open(a)?, open(b)?);
    let (mx, my) = (x.metadata()?.modified()?, y.metadata()?.modified()?);
    let (mut p, mut q) = (vec![0; 256 * 1024], vec![0; 256 * 1024]);
    let mut left = a.bytes;
    while left > 0 {
        check(cancel, deadline)?;
        let n = left.min(p.len() as u64) as usize;
        x.read_exact(&mut p[..n])?;
        y.read_exact(&mut q[..n])?;
        if p[..n] != q[..n] {
            return Ok(false);
        }
        left -= n as u64;
    }
    Ok(x.metadata()?.len() == a.bytes
        && y.metadata()?.len() == b.bytes
        && x.metadata()?.modified()? == mx
        && y.metadata()?.modified()? == my)
}
pub fn find(
    items: &[Candidate],
    cancel: &AtomicBool,
    deadline: Instant,
) -> (Vec<Vec<usize>>, usize) {
    let next = AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .min(4);
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| loop {
                if check(cancel, deadline).is_err() {
                    break;
                }
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= items.len() {
                    break;
                }
                let r = fingerprint_raw(&items[i], cancel, deadline);
                results.lock().unwrap().push((i, r.ok()));
            });
        }
    });
    let results = results.into_inner().unwrap();
    let mut skipped = items.len() - results.len();
    let mut buckets = BTreeMap::new();
    for (i, h) in results {
        if let Some(h) = h {
            buckets
                .entry((items[i].bytes, h))
                .or_insert_with(Vec::new)
                .push(i)
        } else {
            skipped += 1
        }
    }
    let mut out = Vec::new();
    for (_, mut bucket) in buckets {
        bucket.sort_unstable();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for i in bucket {
            if check(cancel, deadline).is_err() {
                skipped += 1;
                continue;
            }
            let mut found = false;
            for g in &mut groups {
                match equal(&items[g[0]], &items[i], cancel, deadline) {
                    Ok(true) => {
                        g.push(i);
                        found = true;
                        break;
                    }
                    Ok(false) => {}
                    Err(_) => {}
                }
            }
            if !found {
                groups.push(vec![i]);
            }
        }
        out.extend(groups.into_iter().filter(|g| g.len() > 1));
    }
    (out, skipped)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_size_not_same_content() {
        let d = std::env::temp_dir().join(format!("si-r5-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let items: Vec<_> = [b"abc", b"abc", b"xyz"]
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let p = d.join(i.to_string());
                fs::write(&p, &b[..]).unwrap();
                Candidate {
                    id: i as i64,
                    path: p.to_string_lossy().into_owned(),
                    name: i.to_string(),
                    bytes: 3,
                }
            })
            .collect();
        let c = AtomicBool::new(false);
        let (g, s) = find(
            &items,
            &c,
            Instant::now() + std::time::Duration::from_secs(5),
        );
        assert_eq!(g, vec![vec![0, 1]]);
        assert_eq!(s, 0);
        c.store(true, Ordering::Relaxed);
        assert!(find(
            &items,
            &c,
            Instant::now() + std::time::Duration::from_secs(5)
        )
        .0
        .is_empty());
        fs::remove_dir_all(d).unwrap();
    }
}
