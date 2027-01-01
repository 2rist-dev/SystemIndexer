//! Cursor-based incremental access to the file change journal. A cursor is
//! tied to an index epoch, not to the revision incremented on every write.
use crate::{storage, R};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

pub fn epoch(c: &Connection) -> R<String> {
    if storage::exists(c, "si_index_generation")? {
        return Ok(c.query_row("SELECT id FROM si_index_generation", [], |r| r.get(0))?);
    }
    if storage::exists(c, "index_meta")? {
        let at: i64 = c.query_row("SELECT prepared_at FROM index_meta", [], |r| r.get(0))?;
        return Ok(format!("legacy-{at}"));
    }
    Ok("untracked".into())
}

fn parse(cursor: &str) -> R<(&str, i64, i64)> {
    let mut parts = cursor.split('.');
    if parts.next() != Some("c1") {
        return Err("Неверный формат курсора журнала".into());
    }
    let generation = parts.next().ok_or("Укажите поколение")?;
    let after: i64 = parts.next().ok_or("Укажите номер события")?.parse()?;
    let until: i64 = parts.next().ok_or("Укажите границу")?.parse()?;
    if parts.next().is_some() || generation.is_empty() || after < 0 || until < after {
        return Err("Повреждён курсор журнала".into());
    }
    Ok((generation, after, until))
}

pub fn changes(c: &Connection, args: &Value) -> R<Value> {
    let current = epoch(c)?;
    let limit = args["limit"].as_u64().unwrap_or(30).clamp(1, 200) as usize;
    let has_log = storage::exists(c, "change_log")?;
    let (first, last) = if has_log {
        c.query_row("SELECT coalesce((SELECT min(seq) FROM change_log),0), coalesce((SELECT max(seq) FROM change_log),0)",[],
            |r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?)))?
    } else {
        (0, 0)
    };
    let (generation, after, until) = if let Some(cursor) = args["cursor"].as_str() {
        if ["generation", "after_seq", "until_seq"]
            .iter()
            .any(|k| args.get(k).is_some())
        {
            return Err("Передайте только cursor и limit".into());
        }
        parse(cursor)?
    } else {
        let after = args["after_seq"].as_i64().unwrap_or(0);
        let until = args["until_seq"].as_i64().unwrap_or(last);
        if (after != 0 || args.get("until_seq").is_some()) && !args["generation"].is_string() {
            return Err("Для продолжения передайте generation вместе с after_seq".into());
        }
        (
            args["generation"].as_str().unwrap_or(&current),
            after,
            until,
        )
    };
    let resync = |reason: &str| {
        json!({"rows":[],"generation":current,"first_seq":first,
        "high_water":last,"until_seq":last,"next_cursor":null,"next_seq":null,"has_more":false,
        "resync_required":true,"reason":reason,"checkpoint":{"generation":current,"after_seq":last}})
    };
    if !has_log || current == "untracked" {
        return Ok(resync("untracked_index"));
    }
    if generation != current {
        return Ok(resync("generation_changed"));
    }
    if after > last || until > last || until < after {
        return Ok(resync("invalid_boundary"));
    }
    if after < first.saturating_sub(1) {
        return Ok(resync("history_expired"));
    }
    let mut q=c.prepare_cached("SELECT seq,at,action,path,previous_path,kind,bytes FROM change_log WHERE seq>?1 AND seq<=?2 ORDER BY seq LIMIT ?3")?;
    let mut rows = q.query(params![after, until, limit])?;
    let mut values = vec![];
    let mut pos = after;
    let mut bytes = 0usize;
    while let Some(r) = rows.next()? {
        let seq: i64 = r.get(0)?;
        if pos.checked_add(1) != Some(seq) {
            return Ok(resync("journal_gap"));
        }
        let row = json!({"seq":seq,"at":r.get::<_,i64>(1)?,"action":r.get::<_,String>(2)?,
            "path":r.get::<_,String>(3)?,"previous_path":r.get::<_,Option<String>>(4)?,
            "kind":r.get::<_,i64>(5)?,"bytes":r.get::<_,i64>(6)?});
        bytes += row.to_string().len() + 1;
        if bytes > 440 * 1024 {
            if values.is_empty() {
                return Ok(resync("oversized_event"));
            }
            break;
        }
        values.push(row);
        pos = seq;
    }
    if pos < until && values.len() < limit && bytes <= 440 * 1024 {
        return Ok(resync("journal_gap"));
    }
    let more = pos < until;
    let cursor = more.then(|| format!("c1.{current}.{pos}.{until}"));
    Ok(
        json!({"rows":values,"generation":current,"first_seq":first,"high_water":last,
        "until_seq":until,"next_seq":pos,"next_cursor":cursor,"has_more":more,"resync_required":false,
        "checkpoint":{"generation":current,"after_seq":pos}}),
    )
}
