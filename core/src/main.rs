use std::{env, path::Path};
use system_indexer::{ntfs, scan, storage, R};

fn main() {
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1)
    }
}

fn run() -> R<()> {
    let a: Vec<_> = env::args().collect();
    let usage="system-indexer scan|checkpoint DB [--profile auto|ssd|hdd|network|manual] [--engine auto|directory|mft] ROOT... | resume DB | refresh DB [--full] | watch DB | mcp DB [--full-access] [--watch] | summary|check|unique DB | search DB QUERY | migrate|incremental SOURCE DEST | journal|mft|probe ROOT | changes ROOT ID USN";
    if a.get(1).is_some_and(|s| s == "--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if a.get(1).is_some_and(|s| s == "--help") {
        println!("{usage}");
        return Ok(());
    }
    if a.len() < 3 {
        return Err(usage.into());
    }
    let name = a[1].as_str();
    let p = Path::new(&a[2]);
    let arg = |i: usize| a.get(i).map(String::as_str).ok_or("Не хватает аргумента");
    let control = scan::Control::from_env();
    match name {
        #[cfg(windows)]
        "changes" => {
            let (next, records) = ntfs::win::changes(&a[2], arg(3)?.parse()?, arg(4)?.parse()?)?;
            println!("next={next}");
            for r in records {
                println!("{r:?}");
            }
        }
        #[cfg(windows)]
        "probe" => {
            println!(
                "{}",
                serde_json::json!({"profile":ntfs::profile(&a[2]),
                "elevated":ntfs::win::elevated(),"volume":ntfs::device(&a[2]),"journal":ntfs::win::journal(&a[2]).is_ok()})
            )
        }
        #[cfg(windows)]
        "journal" => println!("{:?}", ntfs::win::journal(&a[2])?),
        #[cfg(windows)]
        "mft" => ntfs::win::enumerate(&a[2], |r| {
            println!("{}\t{}\t{}", r.id, r.parent, r.name);
            Ok(())
        })?,
        "mcp" => {
            for arg in &a[3..] {
                if !matches!(arg.as_str(), "--watch" | "--full-access") {
                    return Err(format!("Unknown option: {arg}").into());
                }
            }
            system_indexer::mcp::serve(
                p,
                a[3..].iter().any(|s| s == "--full-access"),
                a[3..].iter().any(|s| s == "--watch"),
            )?
        }
        "watch" => {
            if !p.is_file() {
                return Err("Укажите существующий индекс".into());
            }
            let delay = a
                .get(3)
                .map(|s| s.parse::<u64>())
                .transpose()?
                .unwrap_or(2)
                .clamp(1, 300);
            let watcher = system_indexer::monitor::Watcher::new(
                p.to_owned(),
                scan::Settings::from_env(),
                true,
                delay,
            );
            let mut previous = 0;
            loop {
                if control.checkpoint().is_err() {
                    break;
                }
                let status = watcher.status();
                let serial = status["serial"].as_u64().unwrap_or_default();
                if serial != previous {
                    println!("{status}");
                    previous = serial;
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
        }
        "migrate" => storage::migrate(p, Path::new(arg(3)?))?,
        "scan" | "checkpoint" | "resume" => {
            let mut settings = scan::Settings::from_env();
            let mut roots = Vec::new();
            let mut it = a[3..].iter();
            while let Some(item) = it.next() {
                match item.as_str() {
                    "--profile" => settings.profile = it.next().ok_or("Укажите профиль")?.clone(),
                    "--engine" => {
                        settings.engine = it.next().ok_or("Укажите режим чтения")?.clone()
                    }
                    s if s.starts_with("--") => {
                        return Err(format!("Unknown option: {item}").into())
                    }
                    _ => roots.push(item.clone()),
                }
            }
            #[cfg(windows)]
            if roots.is_empty() && name != "resume" {
                roots = system_indexer::win::roots()?;
            }
            match scan::build(p, &roots, name == "resume", &settings, &control) {
                Ok(stats) => println!("{}", stats.value()),
                Err(_) if control.cancelled() => println!("cancelled"),
                Err(e) => return Err(e),
            }
        }
        "refresh" => println!(
            "{}",
            system_indexer::sync::refresh(
                p,
                &scan::Settings::from_env(),
                a[3..].iter().any(|x| x == "--full"),
                &control
            )?
            .value()
        ),
        "incremental" => println!(
            "{}",
            system_indexer::sync::incremental(
                p,
                Path::new(arg(3)?),
                &scan::Settings::from_env(),
                &control
            )?
            .value()
        ),
        "search" => {
            let c = storage::read(p)?;
            let f =
                system_indexer::search::Filter::parse(&c, &serde_json::json!({"name":arg(3)?}))?;
            let v = system_indexer::search::find(&c, &f, 0, 1000)?;
            for row in v["rows"].as_array().unwrap() {
                println!("{}\t{}", row["bytes"], row["path"].as_str().unwrap_or(""))
            }
        }
        "check" => {
            storage::check(&storage::read(p)?, true)?;
            println!("ok")
        }
        "summary" | "unique" => {
            let c = storage::read(p)?;
            if name == "summary" {
                let mut q=c.prepare("SELECT v.root,count(CASE WHEN e.kind=0 THEN 1 END),coalesce(sum(CASE WHEN e.kind=0 THEN e.bytes END),0),count(CASE WHEN e.kind=0 AND e.allocated IS NULL THEN 1 END) FROM volumes v LEFT JOIN entries e ON e.volume=v.id GROUP BY v.id")?;
                let mut rows = q.query([])?;
                while let Some(r) = rows.next()? {
                    println!(
                        "{} files={} logical_bytes={} unknown_allocated={}",
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?
                    )
                }
            } else {
                let mut q=c.prepare("SELECT volume,count(*),coalesce(sum(bytes),0),coalesce(sum(allocated),0),count(*)-count(allocated) FROM (SELECT volume,max(bytes) bytes,CASE WHEN count(allocated)=count(*) AND min(allocated)=max(allocated) THEN max(allocated) END allocated FROM entries WHERE kind=0 GROUP BY volume, CASE WHEN file_id IS NULL OR file_id='' THEN 'row:'||id ELSE 'fid:'||file_id END) GROUP BY volume")?;
                let mut rows = q.query([])?;
                while let Some(r) = rows.next()? {
                    println!(
                        "volume={} files={} logical={} allocated_known={} unknown={}",
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, i64>(3)?,
                        r.get::<_, i64>(4)?
                    )
                }
            }
        }
        _ => return Err(usage.into()),
    }
    Ok(())
}
