use rusqlite::{params, Connection};
use serde_json::json;
use system_indexer::{
    search::{self, Filter},
    R, SCHEMA,
};

fn index() -> R<Connection> {
    let db = Connection::open_in_memory()?;
    db.execute_batch(SCHEMA)?;
    db.execute_batch(
        "CREATE INDEX name_idx ON entries(name COLLATE NOCASE);
        CREATE INDEX si_children ON entries(parent,(kind=1) DESC,name COLLATE NOCASE);
        INSERT INTO entries VALUES(1,1,NULL,'C:\',1,0,NULL,NULL,NULL,NULL);
        INSERT INTO entries VALUES(2,2,NULL,'D:\',1,0,NULL,NULL,NULL,NULL);",
    )?;
    for (i, name) in [
        "a", "a.b", "a-z", "a1", "б", "ё", "Е", "В", "Яд", "яД", "ЯД", "яд", "aя", "ё%", "λ",
    ]
    .into_iter()
    .enumerate()
    {
        let id = i as i64 + 3;
        db.execute(
            "INSERT INTO entries VALUES(?,1,1,?,1,0,11,NULL,NULL,NULL)",
            params![id, name],
        )?;
        for j in 0..51 {
            db.execute(
                "INSERT INTO entries VALUES(?,1,?,?,0,?,12,NULL,NULL,NULL)",
                params![100 + id * 100 + j, id, format!("data-{j}.log"), j + 1],
            )?;
        }
    }
    db.execute_batch(
        "INSERT INTO entries VALUES(90,2,2,'x.log',0,1,1,NULL,NULL,NULL);
        INSERT INTO entries VALUES(91,1,1,'a.log',0,1,1,NULL,NULL,NULL);
        INSERT INTO entries VALUES(92,1,1,'A.LOG',0,1,1,NULL,NULL,NULL);
        INSERT INTO entries VALUES(93,1,1,'a].log',0,1,1,NULL,NULL,NULL);
        INSERT INTO entries VALUES(94,1,3,'more',1,0,1,NULL,NULL,NULL);
        INSERT INTO entries VALUES(95,1,94,'test.log',0,8,1,NULL,NULL,NULL);",
    )?;
    Ok(db)
}
#[test]
fn short_exact_and_escaped_prefix() -> R<()> {
    let db = index()?;
    for (name, mode, count) in [
        ("яД", "exact", 4),
        ("Я", "prefix", 4),
        ("AЯ", "exact", 1),
        ("ё%", "prefix", 1),
        ("Ё", "exact", 1),
        ("е", "exact", 1),
        ("Λ", "exact", 1),
    ] {
        let f = Filter::parse(&db, &json!({"name":name,"mode":mode}))?;
        let result = search::find(&db, &f, 0, 100)?;
        assert_eq!(result["rows"].as_array().unwrap().len(), count, "{name}");
        if name != "Λ" {
            assert_eq!(result["method"], "name_idx");
        }
    }
    Ok(())
}
#[test]
fn bounded_traversal_matches_full_sort_at_every_page_boundary() -> R<()> {
    let db = index()?;
    for order in ["asc", "desc"] {
        for mut args in [
            json!({}),
            json!({"volume":1,"max":18}),
            json!({"under":"C:\\a"}),
            json!({"min":10,"modified_after":10}),
            json!({"roots":["C:\\a","D:\\"]}),
            json!({"path":"data-2"}),
        ] {
            args["ext"] = json!("log");
            args["sort"] = json!("path");
            args["order"] = json!(order);
            let fast = Filter::parse(&db, &args)?;
            args["name"] = json!("*.log");
            args["mode"] = json!("glob");
            let reference = Filter::parse(&db, &args)?;
            let expected = search::find(&db, &reference, 0, 5000)?;
            let mut combined = vec![];
            let mut cursor: Option<String> = None;
            loop {
                let got = search::find_page(&db, &fast, 0, 31, cursor.as_deref(), false)?;
                assert_eq!(got["method"], "path_tree");
                combined.extend_from_slice(got["rows"].as_array().unwrap());
                cursor = got["next_cursor"].as_str().map(str::to_owned);
                if cursor.is_none() {
                    break;
                }
                assert!(combined.len() <= expected["rows"].as_array().unwrap().len());
            }
            assert_eq!(combined, *expected["rows"].as_array().unwrap(), "{args}");
            assert_eq!(
                search::find(&db, &fast, 11, 20)?["rows"],
                search::find(&db, &reference, 11, 20)?["rows"]
            );
        }
    }
    Ok(())
}
