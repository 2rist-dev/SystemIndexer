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
    let usage="system-indexer scan|checkpoint DB [--database-layout single|per-volume] [--profile auto|ssd|hdd|network|manual] [--engine auto|directory|mft] ROOT... | resume DB | refresh DB [--full] | watch DB | mcp DB [--full-access] [--watch] | summary|check|unique DB | search DB QUERY | migrate|incremental SOURCE DEST | catalog|catalog-check DB | backup-set DB NEW_DB | restore-volume DB ID NEW_DB | compare ROOT... | stage-mft ROOT... [--exclude PATH] | journal|mft|probe ROOT | changes ROOT ID USN";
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
        "compare" => println!("{}", compare(&local_drives(&a[2..])?)?),
        #[cfg(windows)]
        "stage-mft" => println!("{}", stage_mft(&a[2..])?),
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
        "mft" => {
            use std::io::Write;
            let mut output = std::io::BufWriter::new(std::io::stdout().lock());
            ntfs::win::enumerate(&a[2], |r| {
                writeln!(output, "{}\t{}\t{}", r.id, r.parent, r.name)?;
                Ok(())
            })?;
            output.flush()?;
        }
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
        "catalog" => println!(
            "{}",
            system_indexer::volumes::DatabaseCatalog::open(p)?.describe()?
        ),
        "catalog-check" => println!(
            "{}",
            system_indexer::volumes::DatabaseCatalog::open(p)?.check(&control)?
        ),
        "backup-set" => println!(
            "{}",
            system_indexer::volumes::DatabaseCatalog::open(p)?
                .backup_set(Path::new(arg(3)?), &control)?
        ),
        "restore-volume" => println!(
            "{}",
            system_indexer::volumes::DatabaseCatalog::open(p)?.restore(
                arg(3)?,
                Path::new(arg(4)?),
                &control
            )?
        ),
        "migrate" => storage::migrate(p, Path::new(arg(3)?))?,
        "scan" | "checkpoint" | "resume" => {
            let mut settings = scan::Settings::from_env();
            let mut roots = Vec::new();
            let mut it = a[3..].iter();
            while let Some(item) = it.next() {
                match item.as_str() {
                    "--database-layout" => {
                        settings.layout = it.next().ok_or("Укажите схему хранения")?.clone()
                    }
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

#[cfg(windows)]
fn local_drives(args: &[String]) -> R<Vec<String>> {
    if args.is_empty() {
        return Err("Укажите хотя бы один том NTFS".into());
    }
    let mut roots = Vec::new();
    for arg in args {
        let drive = arg.trim_end_matches(['\\', '/']);
        if drive.len() != 2 || !drive.as_bytes()[0].is_ascii_alphabetic() || !drive.ends_with(':') {
            return Err("Укажите буквы целых локальных дисков, например D:".into());
        }
        let root = format!("{}\\", drive.to_ascii_uppercase());
        if ntfs::profile(&root) == "network" {
            return Err("Сетевые диски не поддерживают чтение MFT".into());
        }
        if !roots.contains(&root) {
            roots.push(root)
        }
    }
    Ok(roots)
}

#[cfg(windows)]
fn compare(roots: &[String]) -> R<serde_json::Value> {
    use serde_json::json;
    use std::time::Instant;
    let dir = tempfile::Builder::new()
        .prefix("SystemIndexer-compare-")
        .tempdir()?;
    let mut config = scan::Settings::default();
    config.rules = dir.path().to_string_lossy().into_owned();
    let mut runs = Vec::new();
    for mode in ["directory", "mft"] {
        let db = dir.path().join(format!("{mode}.sqlite"));
        config.engine = mode.into();
        let start = Instant::now();
        let stats = scan::build(&db, roots, false, &config, &scan::Control::default())?;
        let ms = start.elapsed().as_millis() as u64;
        let c = storage::read(&db)?;
        storage::check(&c, false)?;
        let mut result = stats.value();
        result["requested"] = json!(mode);
        result["wall_ms"] = json!(ms);
        result["database_bytes"] = json!(std::fs::metadata(&db)?.len());
        runs.push(result);
    }
    let same = ["files", "dirs", "bytes", "errors"]
        .iter()
        .all(|k| runs[0][*k] == runs[1][*k]);
    let measured = runs[1]["engine"] == "mft";
    let ratio = if same && measured {
        Some(
            runs[0]["wall_ms"].as_f64().unwrap_or(0.)
                / runs[1]["wall_ms"].as_f64().unwrap_or(1.).max(1.),
        )
    } else {
        None
    };
    Ok(
        json!({"roots":roots,"elevated":ntfs::win::elevated(),"mft_used":measured,
        "counts_and_sizes_equal":same,"speedup_if_comparable":ratio,"runs":runs,
        "note":"Сравнение двух проходов на живом томе. На время влияет кэш Windows. Рабочая база не заменена."}),
    )
}

#[cfg(windows)]
fn stage_mft(args: &[String]) -> R<serde_json::Value> {
    use serde_json::json;
    if !ntfs::win::elevated() {
        return Err("Команда stage-mft предназначена для отдельного терминала администратора. Обычная индексация доступна без повышения прав.".into());
    }
    let mut it = args.iter();
    let mut roots = Vec::new();
    let mut ignore = Vec::new();
    while let Some(arg) = it.next() {
        if arg == "--exclude" {
            ignore.push(it.next().ok_or("Укажите исключение")?.clone());
        } else {
            roots.push(arg.clone());
        }
    }
    let roots = local_drives(&roots)?;
    let dir = storage::data_dir()?;
    std::fs::create_dir_all(&dir)?;
    let db = dir.join("index.sqlite");
    let _guard = storage::Lease::reserve(&db)?;
    let stage = system_indexer::monitor::checkpoint(&db);
    if stage.exists() {
        return Err("Уже есть незавершённая индексация. Откройте её в приложении.".into());
    }
    let config = scan::Settings {
        target: Some(db),
        engine: "mft".into(),
        rules: ignore.join("\n"),
        ..Default::default()
    };
    let stats = scan::build(&stage, &roots, false, &config, &scan::Control::default())?;
    storage::check(&storage::read(&stage)?, false)?;
    Ok(
        json!({"checkpoint":stage,"stats":stats.value(),"next":"Откройте SystemIndexer без повышения прав и выберите «Индексация → Продолжить». Перед заменой рабочего индекса программа создаст резервную копию."}),
    )
}
