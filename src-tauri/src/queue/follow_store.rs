//! A source revision, its new identities and its review queue commit together.
//! Keep the old snapshot intact as a migration fallback for preview 08.
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
type Result<T> = std::result::Result<T, String>;
fn err(e: rusqlite::Error) -> String {
    e.to_string()
}
fn parse(raw: &str) -> Result<Value> {
    serde_json::from_str(raw).map_err(|_| "invalid".into())
}
pub fn init(db: &mut Connection) -> Result<()> {
    let tx = db.transaction().map_err(err)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS follow_store(id INTEGER PRIMARY KEY,payload TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS follow_sources(id TEXT PRIMARY KEY,meta TEXT NOT NULL,due INTEGER);
 CREATE TABLE IF NOT EXISTS follow_review_versions(source TEXT PRIMARY KEY,version TEXT NOT NULL);
 INSERT OR IGNORE INTO follow_review_versions SELECT id,lower(hex(randomblob(16))) FROM follow_sources;
 CREATE INDEX IF NOT EXISTS follow_due ON follow_sources(due);
 CREATE TABLE IF NOT EXISTS follow_items(source TEXT NOT NULL,item TEXT NOT NULL,seq INTEGER NOT NULL,review INTEGER,payload TEXT,PRIMARY KEY(source,item));
 CREATE INDEX IF NOT EXISTS follow_pending_order ON follow_items(source,review,seq) WHERE review IS NOT NULL;
 CREATE INDEX IF NOT EXISTS follow_order ON follow_items(source,seq);
 CREATE TABLE IF NOT EXISTS follow_events(source TEXT NOT NULL,item TEXT NOT NULL,title TEXT NOT NULL,status TEXT NOT NULL,job TEXT,at INTEGER NOT NULL);
 CREATE INDEX IF NOT EXISTS follow_by_job ON follow_events(job);
 DROP TRIGGER IF EXISTS follow_finalize;
 CREATE TRIGGER follow_finalize BEFORE DELETE ON queue_jobs
 WHEN json_valid(old.payload_json) BEGIN
 UPDATE follow_events SET status=CASE WHEN json_extract(old.payload_json,'$.state') IN ('done','failed','canceled')
 THEN json_extract(old.payload_json,'$.state') ELSE 'canceled' END WHERE job=old.id;
 END;
 UPDATE follow_events SET status='canceled' WHERE job IS NOT NULL
 AND status NOT IN ('done','failed','canceled','ignored')
 AND NOT EXISTS(SELECT 1 FROM queue_jobs q WHERE q.id=follow_events.job);
 CREATE INDEX IF NOT EXISTS follow_log ON follow_events(source,at DESC);
 CREATE TABLE IF NOT EXISTS app_migrations(name TEXT PRIMARY KEY);").map_err(err)?;
    if !db_has_marker(&tx)? {
        let raw: String = tx
            .query_row(
                "SELECT coalesce((SELECT payload FROM follow_store WHERE id=1),'[]')",
                [],
                |r| r.get(0),
            )
            .map_err(err)?;
        let rows = parse(&raw)?;
        for row in rows.as_array().ok_or("invalid")? {
            put(&tx, None, row.clone())?;
        }
        tx.execute(
            "INSERT INTO app_migrations(name) VALUES('follow_items_v2')",
            [],
        )
        .map_err(err)?;
    }
    tx.commit().map_err(err)
}
fn db_has_marker(db: &Connection) -> Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM app_migrations WHERE name='follow_items_v2')",
        [],
        |r| r.get(0),
    )
    .map_err(err)
}
pub(super) fn scan_row(db: &Connection, id: &str) -> Result<Option<Value>> {
    let raw: Option<String> = db
        .query_row("SELECT meta FROM follow_sources WHERE id=?", [id], |r| {
            r.get(0)
        })
        .optional()
        .map_err(err)?;
    let Some(raw) = raw else { return Ok(None) };
    let mut row = parse(&raw)?;
    row["seen"] = json!([]);
    row["pending"] = json!([]);
    Ok(Some(row))
}

// The provider returns at most one page at a time. Keep only that page in
// memory. The primary key is the authority on identities from older pages.
pub(super) fn append_page(
    db: &mut Connection,
    id: &str,
    before: &Value,
    row: &mut Value,
) -> Result<usize> {
    let tx = db.transaction().map_err(err)?;
    if row["id"] != id || scan_row(&tx, id)?.as_ref() != Some(before) {
        return Err("changed".into());
    }
    let mut added = 0;
    {
        let mut seq: i64 = tx
            .query_row(
                "SELECT coalesce(max(seq),-1)+1 FROM follow_items WHERE source=?",
                [id],
                |r| r.get(0),
            )
            .map_err(err)?;
        let mut rank:i64=tx.query_row("SELECT coalesce(max(review),-1)+1 FROM follow_items WHERE source=? AND review IS NOT NULL",[id],|r|r.get(0)).map_err(err)?;
        let pending = ordinal(row);
        let mut insert=tx.prepare_cached("INSERT INTO follow_items(source,item,seq,review,payload) VALUES (?,?,?,?,?) ON CONFLICT(source,item) DO NOTHING").map_err(err)?;
        for key in row["seen"].as_array().ok_or("seen")? {
            let key = key.as_str().ok_or("key")?;
            let value = pending.get(key).map(|(_, v)| v.to_string());
            let n = insert
                .execute(params![id, key, seq, value.as_ref().map(|_| rank), value])
                .map_err(err)?;
            if n == 1 {
                seq += 1;
                if value.is_some() {
                    added += 1;
                    rank += 1
                }
            }
        }
    }
    let mut meta = row.clone();
    meta["seen"] = json!([]);
    meta["pending"] = json!([]);
    put(&tx, Some(before), meta.clone())?;
    if added > 0 {
        invalidate_review(&tx, id)?
    }
    tx.commit().map_err(err)?;
    *row = meta;
    Ok(added)
}

pub fn get(db: &Connection, id: &str) -> Result<Option<Value>> {
    let raw: Option<String> = db
        .query_row("SELECT meta FROM follow_sources WHERE id=?", [id], |r| {
            r.get(0)
        })
        .optional()
        .map_err(err)?;
    let Some(raw) = raw else { return Ok(None) };
    let mut row = parse(&raw)?;
    let mut seen = Vec::new();
    let mut pending = Vec::new();
    let mut stmt = db
        .prepare("SELECT item,review,payload FROM follow_items WHERE source=? ORDER BY seq")
        .map_err(err)?;
    let mut data = stmt.query([id]).map_err(err)?;
    while let Some(r) = data.next().map_err(err)? {
        seen.push(Value::String(r.get(0).map_err(err)?));
        if let Some(n) = r.get::<_, Option<i64>>(1).map_err(err)? {
            pending.push((n, parse(&r.get::<_, String>(2).map_err(err)?)?));
        }
    }
    pending.sort_by_key(|v| v.0);
    row["seen"] = Value::Array(seen);
    row["pending"] = Value::Array(pending.into_iter().map(|(_, v)| v).collect());
    Ok(Some(row))
}
#[cfg(test)]
pub fn all(db: &Connection) -> Result<Value> {
    let mut stmt = db
        .prepare("SELECT id FROM follow_sources ORDER BY rowid")
        .map_err(err)?;
    let ids = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(err)?;
    let mut rows = vec![];
    for id in ids {
        if let Some(row) = get(db, &id.map_err(err)?)? {
            rows.push(row)
        }
    }
    Ok(Value::Array(rows))
}
pub fn remove(db: &Connection, id: &str) -> Result<()> {
    for table in [
        "follow_items",
        "follow_events",
        "follow_review_versions",
        "follow_sources",
    ] {
        let key = if table == "follow_sources" {
            "id"
        } else {
            "source"
        };
        db.execute(&format!("DELETE FROM {table} WHERE {key}=?"), [id])
            .map_err(err)?;
    }
    Ok(())
}
// An opaque version keeps the transport constant-size even for a long backlog.
// Write it inside the same transaction as the items, independent of scan cursors.
fn invalidate_review(db: &Connection, id: &str) -> Result<()> {
    db.execute(
        "INSERT INTO follow_review_versions(source,version) VALUES(?,lower(hex(randomblob(16))))
         ON CONFLICT(source) DO UPDATE SET version=excluded.version",
        [id],
    )
    .map_err(err)?;
    Ok(())
}

pub(super) fn confirmed_review(db: &Connection, id: &str, version: Option<&str>) -> Result<Value> {
    let matches: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM follow_review_versions WHERE source=? AND version=?)",
            params![id, version],
            |r| r.get(0),
        )
        .map_err(err)?;
    if !matches {
        return Err("review_changed".into());
    }
    get(db, id)?.ok_or_else(|| "removed".into())
}
fn ordinal(row: &Value) -> HashMap<&str, (usize, &Value)> {
    row["pending"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, v)| (crate::follow::identity(v), (i, v)))
        .collect()
}
pub fn put(db: &Connection, previous: Option<&Value>, mut row: Value) -> Result<()> {
    let id = row["id"].as_str().ok_or("invalid")?.to_owned();
    let prior = previous.unwrap_or(&Value::Null);
    let old = ordinal(prior);
    let new = ordinal(&row);
    let seen = row["seen"].as_array().ok_or("seen")?;
    let mut known = HashSet::new();
    let mut up=db.prepare_cached("INSERT INTO follow_items(source,item,seq,review,payload) VALUES(?,?,?,?,?) ON CONFLICT(source,item) DO UPDATE SET review=excluded.review,payload=excluded.payload,seq=excluded.seq").map_err(err)?;
    for (seq, k) in seen.iter().enumerate() {
        let key = k.as_str().ok_or("key")?;
        if !known.insert(key) {
            continue;
        }
        if prior["seen"][seq] == *k && old.get(key) == new.get(key) {
            continue;
        }
        let (rank, content) = new
            .get(key)
            .map(|(i, v)| (Some(*i as i64), Some(v.to_string())))
            .unwrap_or_default();
        up.execute(params![id, key, seq as i64, rank, content])
            .map_err(err)?;
    }
    if new.keys().any(|k| !known.contains(k)) {
        return Err("missing identity".into());
    }
    let event = &row["_resolved"];
    for (key, (_, v)) in &old {
        if !new.contains_key(key) {
            let linked = event["key"].as_str() == Some(*key);
            let job = if linked { event["job"].as_str() } else { None };
            let status = if linked {
                event["state"].as_str().unwrap_or("queued")
            } else {
                "ignored"
            };
            db.execute(
                "INSERT INTO follow_events VALUES(?,?,?,?,?,?)",
                params![
                    id,
                    key,
                    v["title"].as_str().unwrap_or(""),
                    status,
                    job,
                    chrono::Utc::now().timestamp_millis()
                ],
            )
            .map_err(err)?;
        }
    }
    for k in prior["seen"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if !known.contains(k) {
            return Err("stale".into());
        }
    }
    if row["days"].as_array().is_some_and(|days| !days.is_empty())
        && (prior["next"] != row["next"]
            || prior["days"] != row["days"]
            || prior["at"] != row["at"]
            || prior["zoneOffset"].is_null())
    {
        row["zoneOffset"] = json!(row["next"].as_i64().and_then(zone_offset));
    }
    let due = row["next"].as_i64().filter(|_| row["paused"] == false);
    let changed = previous.is_none()
        || ["pending", "spec", "presetId", "url", "paused", "automatic"]
            .iter()
            .any(|key| prior[*key] != row[*key]);
    for field in ["pending", "seen", "_resolved", "reviewVersion"] {
        row.as_object_mut().ok_or("invalid")?.remove(field);
    }
    db.execute("INSERT INTO follow_sources(id,meta,due) VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET meta=excluded.meta,due=excluded.due",params![id,row.to_string(),due]).map_err(err)?;
    if changed {
        invalidate_review(db, &id)?;
    }
    Ok(())
}
// Compare offsets at the scheduled instant, not today's offset. This avoids
// moving a valid appointment when a daylight-saving transition is imminent.
use crate::follow::zone_offset;
pub fn retime(db: &Connection, now: i64) -> Result<bool> {
    let mut stmt=db.prepare_cached("SELECT id,meta,due FROM follow_sources WHERE due IS NOT NULL AND json_array_length(meta,'$.days')>0 AND json_extract(meta,'$.cursor') IS NULL AND json_extract(meta,'$.retryAt') IS NULL").map_err(err)?;
    let mut changes = Vec::new();
    let mut rows = stmt.query([]).map_err(err)?;
    while let Some(row) = rows.next().map_err(err)? {
        let due: i64 = row.get(2).map_err(err)?;
        let mut meta = parse(&row.get::<_, String>(1).map_err(err)?)?;
        if meta["zoneOffset"] == json!(zone_offset(due)) || meta["baseline"] == true {
            continue;
        }
        let next = crate::follow::next(&meta, now);
        meta["next"] = json!(next);
        meta["zoneOffset"] = json!(zone_offset(next));
        changes.push((
            row.get::<_, String>(0).map_err(err)?,
            meta.to_string(),
            next,
        ));
    }
    drop(rows);
    for (id, meta, due) in &changes {
        db.execute(
            "UPDATE follow_sources SET meta=?,due=? WHERE id=?",
            params![meta, due, id],
        )
        .map_err(err)?;
    }
    Ok(!changes.is_empty())
}

/// Every source whose check is due, oldest first: one slow or broken source never keeps the
/// others waiting.
pub fn due(db: &Connection, now: i64) -> Result<Vec<String>> {
    let mut stmt = db
        .prepare_cached("SELECT id FROM follow_sources WHERE due<=? ORDER BY due LIMIT 100")
        .map_err(err)?;
    let ids = stmt.query_map([now], |r| r.get(0)).map_err(err)?;
    ids.collect::<std::result::Result<Vec<String>, _>>()
        .map_err(err)
}

#[test]
fn every_due_source_is_listed_oldest_first() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);")
        .unwrap();
    init(&mut db).unwrap();
    for (id, next, paused) in [
        ("b", 200, false),
        ("a", 100, false),
        ("c", 900, false),
        ("d", 50, true),
    ] {
        put(&db, None, json!({"id":id,"url":"https://example.org/x","seen":[],"pending":[],"next":next,"paused":paused})).unwrap();
    }
    assert_eq!(due(&db, 500).unwrap(), ["a", "b"]);
}

pub fn history(db: &Connection, id: &str, offset: u32) -> Result<Vec<Value>> {
    let mut stmt=db.prepare("SELECT e.title,coalesce(json_extract(CASE WHEN json_valid(q.payload_json) THEN q.payload_json END,'$.state'),e.status),e.at FROM follow_events e LEFT JOIN queue_jobs q ON e.job=q.id WHERE e.source=? ORDER BY e.at DESC,e.rowid DESC LIMIT 31 OFFSET ?").map_err(err)?;
    let data=stmt.query_map(params![id,offset],|r|Ok(json!({"title":r.get::<_,String>(0)?,"state":r.get::<_,String>(1)?,"at":r.get::<_,i64>(2)?}))).map_err(err)?;
    data.collect::<std::result::Result<Vec<_>, _>>()
        .map_err(err)
}
#[test]
fn migration_is_atomic_and_preserves_review_order() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE follow_store(id INTEGER PRIMARY KEY,payload TEXT);CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);").unwrap();
    let v = json!({"id":"a","seen":["a","b"],"pending":[{"id":"b","title":"B"},{"id":"a","title":"A"}]});
    db.execute(
        "INSERT INTO follow_store VALUES(1,?)",
        [json!([v]).to_string()],
    )
    .unwrap();
    init(&mut db).unwrap();
    init(&mut db).unwrap();
    assert_eq!(all(&db).unwrap(), json!([v]));
    let mut next = v.clone();
    next["pending"] = json!([{"id":"a","title":"A"}]);
    put(&db, Some(&v), next.clone()).unwrap();
    assert_eq!(get(&db, "a").unwrap(), Some(next));
    assert_eq!(history(&db, "a", 0).unwrap()[0]["state"], "ignored");
    remove(&db, "a").unwrap();
    init(&mut db).unwrap();
    assert_eq!(all(&db).unwrap(), json!([]));
}

#[test]
fn wall_clock_moves_only_when_the_zone_changes() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);")
        .unwrap();
    init(&mut db).unwrap();
    let now = chrono::Utc::now().timestamp_millis();
    let src = json!({"id":"a","paused":false,"seen":["keep"],"pending":[],"days":[0,1,2,3,4,5,6],"at":720,"next":now+60000});
    put(&db, None, src).unwrap();
    assert!(!retime(&db, now).unwrap());
    db.execute(
        "UPDATE follow_sources SET meta=json_set(meta,'$.zoneOffset',999999)",
        [],
    )
    .unwrap();
    assert!(retime(&db, now).unwrap());
    let meta = get(&db, "a").unwrap().unwrap();
    assert_eq!(meta["seen"], json!(["keep"]));
    assert_eq!(meta["next"], crate::follow::next(&meta, now));
    assert!(!retime(&db, now).unwrap());
}

/// Resolve by identity. Positions change while a collection is being refreshed.
pub(super) fn resolve(
    db: &Connection,
    id: &str,
    expected: &Value,
    key: &str,
    job: uuid::Uuid,
    state: &str,
) -> Result<()> {
    let text: String = db
        .query_row("SELECT meta FROM follow_sources WHERE id=?", [id], |r| {
            r.get(0)
        })
        .map_err(err)?;
    let meta = parse(&text)?;
    if ["spec", "presetId", "url", "paused", "automatic"]
        .iter()
        .any(|k| meta[*k] != expected[*k])
    {
        return Err("changed".into());
    }
    let count=db.execute("INSERT INTO follow_events SELECT source,item,coalesce(json_extract(payload,'$.title'),''),?,?,? FROM follow_items WHERE source=? AND item=? AND review IS NOT NULL",params![state,job.to_string(),chrono::Utc::now().timestamp_millis(),id,key]).map_err(err)?;
    if count != 1 {
        return Err("changed".into());
    }
    db.execute(
        "UPDATE follow_items SET review=NULL,payload=NULL WHERE source=? AND item=?",
        params![id, key],
    )
    .map_err(err)?;
    if meta["reservation"]["key"] == key {
        db.execute(
            "UPDATE follow_sources SET meta=json_remove(meta,'$.reservation') WHERE id=?",
            [id],
        )
        .map_err(err)?;
    }
    invalidate_review(db, id)?;
    Ok(())
}

#[test]
fn approval_survives_arrivals_rollback_and_queue_cleanup() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);")
        .unwrap();
    init(&mut db).unwrap();
    let old = json!({"id":"a","pending":[{"id":"A"},{"id":"B"}],"seen":["A","B"]});
    put(&db, None, old.clone()).unwrap();
    put(
        &db,
        Some(&old),
        json!({"id":"a","pending":[{"id":"A"},{"id":"B"},{"id":"C"}],"seen":["A","B","C"]}),
    )
    .unwrap();
    let job = uuid::Uuid::new_v4();
    {
        let tx = db.transaction().unwrap();
        resolve(&tx, "a", &old, "A", job, "queued").unwrap();
    }
    assert!(history(&db, "a", 0).unwrap().is_empty());
    resolve(&db, "a", &old, "A", job, "queued").unwrap();
    assert!(resolve(&db, "a", &old, "A", job, "queued").is_err());
    assert_eq!(
        get(&db, "a").unwrap().unwrap()["pending"],
        json!([{"id":"B"},{"id":"C"}])
    );
    db.execute(
        "INSERT INTO queue_jobs VALUES(?,?)",
        params![job.to_string(), json!({"state":"done"}).to_string()],
    )
    .unwrap();
    db.execute("DELETE FROM queue_jobs", []).unwrap();
    assert_eq!(history(&db, "a", 0).unwrap()[0]["state"], "done");
}

#[test]
fn a_removed_job_never_stays_downloading_in_the_history() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);")
        .unwrap();
    init(&mut db).unwrap();
    let row = json!({"id":"a","pending":[{"id":"A","title":"Um"},{"id":"B","title":"Dois"}],"seen":["A","B"]});
    put(&db, None, row.clone()).unwrap();
    let (running, stuck) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    resolve(&db, "a", &row, "A", running, "queued").unwrap();
    db.execute(
        "INSERT INTO queue_jobs VALUES(?,?)",
        params![
            running.to_string(),
            json!({"state":"downloading"}).to_string()
        ],
    )
    .unwrap();
    // Removed while it ran.
    db.execute("DELETE FROM queue_jobs", []).unwrap();
    assert_eq!(history(&db, "a", 0).unwrap()[0]["state"], "canceled");

    // A history written by an older version is repaired on the next start.
    db.execute(
        "INSERT INTO follow_events VALUES('a','B','Dois','downloading',?,1)",
        [stuck.to_string()],
    )
    .unwrap();
    init(&mut db).unwrap();
    let states: Vec<_> = history(&db, "a", 0)
        .unwrap()
        .into_iter()
        .map(|e| e["state"].clone())
        .collect();
    assert_eq!(states, [json!("canceled"), json!("canceled")]);
}

#[test]
fn a_failed_automatic_item_is_recorded_as_failed() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);")
        .unwrap();
    init(&mut db).unwrap();
    let row = json!({"id":"a","pending":[{"id":"A","title":"Um"},{"id":"B","title":"Dois"}],"seen":["A","B"]});
    put(&db, None, row.clone()).unwrap();
    let current = get(&db, "a").unwrap().unwrap();
    put(
        &db,
        Some(&current),
        crate::follow::without_item(&current, "A"),
    )
    .unwrap();
    assert_eq!(
        get(&db, "a").unwrap().unwrap()["pending"],
        json!([{"id":"B","title":"Dois"}])
    );
    assert_eq!(history(&db, "a", 0).unwrap()[0]["state"], "failed");
}

pub(super) fn summaries(db: &Connection) -> Result<Vec<Value>> {
    let mut stmt = db
        .prepare(
            "SELECT meta,
       (SELECT count(*) FROM follow_items i WHERE i.source=s.id),
       (SELECT count(*) FROM follow_items i WHERE i.source=s.id AND i.review IS NOT NULL),
       v.version FROM follow_sources s JOIN follow_review_versions v ON v.source=s.id
       ORDER BY s.rowid",
        )
        .map_err(err)?;
    let mut data = stmt.query([]).map_err(err)?;
    let mut rows = vec![];
    while let Some(r) = data.next().map_err(err)? {
        let mut meta = parse(&r.get::<_, String>(0).map_err(err)?)?;
        meta["seenCount"] = json!(r.get::<_, i64>(1).map_err(err)?);
        meta["pendingCount"] = json!(r.get::<_, i64>(2).map_err(err)?);
        meta["reviewVersion"] = json!(r.get::<_, String>(3).map_err(err)?);
        meta["pending"] = json!([]);
        meta["seen"] = json!([]);
        rows.push(meta)
    }
    Ok(rows)
}
pub(super) fn page(db: &Connection, id: &str, after: Option<(i64, i64)>) -> Result<Value> {
    let mut stmt=db.prepare("SELECT review,seq,payload FROM follow_items WHERE source=? AND review IS NOT NULL AND (review,seq)>(?,?) ORDER BY review,seq LIMIT 31").map_err(err)?;
    let (rank, seq) = after.unwrap_or((-1, -1));
    let mut data = stmt.query(params![id, rank, seq]).map_err(err)?;
    let mut rows = vec![];
    let mut cursor = None;
    while let Some(r) = data.next().map_err(err)? {
        if rows.len() == 30 {
            return Ok(json!({"items":rows,"next":cursor}));
        }
        cursor = Some((
            r.get::<_, i64>(0).map_err(err)?,
            r.get::<_, i64>(1).map_err(err)?,
        ));
        rows.push(parse(&r.get::<_, String>(2).map_err(err)?)?)
    }
    Ok(json!({"items":rows,"next":null}))
}

#[test]
fn incremental_scan_loads_only_the_page_and_preserves_decisions() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);")
        .unwrap();
    init(&mut db).unwrap();
    put(&db,None,json!({"id":"a","seen":(0..10000).map(|n|n.to_string()).collect::<Vec<_>>(),"pending":[{"id":"45"}]})).unwrap();
    let before = scan_row(&db, "a").unwrap().unwrap();
    assert!(before.to_string().len() < 100);
    let mut row = json!({"id":"a","seen":["42","45","new"],"pending":[{"id":"42"},{"id":"45"},{"id":"new"}],"cursor":{"start":101}});
    assert_eq!(append_page(&mut db, "a", &before, &mut row).unwrap(), 1);
    assert_eq!(row["pending"], json!([]));
    assert_eq!(summaries(&db).unwrap()[0]["seenCount"], 10001);
    assert_eq!(
        page(&db, "a", None).unwrap()["items"],
        json!([{"id":"45"},{"id":"new"}])
    );
    assert!(append_page(&mut db, "a", &before, &mut row).is_err());
    let mut baseline = json!({"id":"a","seen":["brand-new"],"pending":[]});
    assert_eq!(append_page(&mut db, "a", &row, &mut baseline).unwrap(), 0);
    assert_eq!(summaries(&db).unwrap()[0]["pendingCount"], 2);
}

#[test]
fn queue_all_requires_the_reviewed_snapshot_even_at_equal_counts() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);")
        .unwrap();
    init(&mut db).unwrap();
    let initial = json!({"id":"a","pending":[{"id":"A"},{"id":"B"}],"seen":["A","B"]});
    put(&db, None, initial.clone()).unwrap();
    let summary = summaries(&db).unwrap();
    let version = summary[0]["reviewVersion"].as_str();
    assert!(version.is_some());
    assert!(confirmed_review(&db, "a", None).is_err());
    init(&mut db).unwrap();
    let mut polled = initial.clone();
    polled["checkedAt"] = json!(22);
    put(&db, Some(&initial), polled.clone()).unwrap();
    let selected = confirmed_review(&db, "a", version).unwrap();
    let updated = json!({"id":"a","pending":[{"id":"B"},{"id":"C"}],"seen":["A","B","C"]});
    put(&db, Some(&polled), updated.clone()).unwrap();
    assert_eq!(
        confirmed_review(&db, "a", version).unwrap_err(),
        "review_changed"
    );
    assert_eq!(selected["pending"], initial["pending"]);
    let latest = summaries(&db).unwrap();
    let current = latest[0]["reviewVersion"].as_str();
    assert_eq!(confirmed_review(&db, "a", current).unwrap(), updated);
    remove(&db, "a").unwrap();
    put(&db, None, updated).unwrap();
    assert!(confirmed_review(&db, "a", current).is_err());
}

#[test]
fn summary_and_review_pages_do_not_transfer_seen_history() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,payload_json TEXT);")
        .unwrap();
    init(&mut db).unwrap();
    put(&db,None,json!({"id":"a","pending":(0..61).map(|i|json!({"id":i.to_string()})).collect::<Vec<_>>(),"seen":(0..10000).map(|i|i.to_string()).collect::<Vec<_>>()})).unwrap();
    let summary = summaries(&db).unwrap();
    assert_eq!(summary[0]["seenCount"], 10000);
    assert_eq!(summary[0]["pendingCount"], 61);
    assert!(summary[0].to_string().len() < 150);
    let first = page(&db, "a", None).unwrap();
    let second = page(
        &db,
        "a",
        Some(serde_json::from_value(first["next"].clone()).unwrap()),
    )
    .unwrap();
    assert_eq!(second["items"][0]["id"], "30");
    let last = page(&db, "a", Some((59, 59))).unwrap();
    assert_eq!(last["items"][0]["id"], "60");
    assert!(last["next"].is_null());
}
