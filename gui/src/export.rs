use serde_json::Value;
pub fn export_data(payload: &str, path: &str) -> Result<(), Box<dyn std::error::Error>> {
    use std::io::Write;
    let rows: Vec<Value> = serde_json::from_str(payload)?;
    let csv = path.to_ascii_lowercase().ends_with(".csv");
    let mut f = std::io::BufWriter::new(
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?,
    );
    if csv {
        f.write_all(b"\xef\xbb\xbf")?;
        writeln!(f, "name,path,bytes,kind,mtime")?;
        for row in rows {
            let fields = ["name", "path", "bytes", "kind", "mtime"].map(|k| {
                let v = &row[k];
                let mut text = if let Some(s) = v.as_str() {
                    s.to_owned()
                } else if v.is_null() {
                    String::new()
                } else {
                    v.to_string()
                };
                if text
                    .chars()
                    .next()
                    .map_or(false, |c| matches!(c, '=' | '+' | '-' | '@' | '\t' | '\r'))
                    && v.is_string()
                {
                    text.insert(0, '\'');
                }
                format!("\"{}\"", text.replace('\"', "\"\""))
            });
            writeln!(f, "{}", fields.join(","))?;
        }
    } else {
        serde_json::to_writer_pretty(&mut f, &rows)?;
    }
    f.flush()?;
    Ok(())
}
