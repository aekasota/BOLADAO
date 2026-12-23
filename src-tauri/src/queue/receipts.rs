//! A receipt is a deduplication record, never an authorization grant.
//! Device permissions stay in the live Session. No URL or directory is retained.
use rusqlite::{params, Connection};
use uuid::Uuid;

pub(super) fn init(db: &Connection) -> Result<(), String> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS mobile_outputs (
          request TEXT NOT NULL, ordinal INTEGER NOT NULL, job TEXT NOT NULL UNIQUE,
          state TEXT NOT NULL, updated INTEGER NOT NULL,
          PRIMARY KEY(request,ordinal)
        );
        CREATE TRIGGER IF NOT EXISTS receipt_after_save AFTER INSERT ON queue_jobs BEGIN
          UPDATE mobile_outputs SET state=new.state,updated=unixepoch() WHERE job=new.id AND state<>new.state;
        END;
        UPDATE mobile_outputs SET state=(SELECT q.state FROM queue_jobs q WHERE q.id=job)
          WHERE EXISTS(SELECT 1 FROM queue_jobs q WHERE q.id=job AND state<>mobile_outputs.state);
        DELETE FROM mobile_outputs WHERE updated<unixepoch()-2592000
          AND NOT EXISTS(SELECT 1 FROM queue_jobs q WHERE q.id=job);"
    ).map_err(|e|e.to_string())
}

pub(super) fn exists(db: &Connection, key: Uuid) -> Result<bool, String> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM mobile_outputs WHERE request=?)",
        [key.to_string()],
        |row| row.get(0),
    )
    .map_err(|e| e.to_string())
}

pub(super) fn record(
    db: &Connection,
    key: Uuid,
    ids: impl Iterator<Item = Uuid>,
) -> Result<(), String> {
    let mut stmt=db.prepare_cached("INSERT INTO mobile_outputs(request,ordinal,job,state,updated) VALUES (?,?,?,'queued',unixepoch())").map_err(|e|e.to_string())?;
    for (i, id) in ids.enumerate() {
        stmt.execute(params![key.to_string(), i, id.to_string()])
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[test]
fn rollback_replay_and_restart_keep_each_result_without_restoring_access() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE queue_jobs(id TEXT PRIMARY KEY,state TEXT);")
        .unwrap();
    init(&db).unwrap();
    let key = Uuid::new_v4();
    let ids = [Uuid::new_v4(), Uuid::new_v4()];
    {
        let tx = db.transaction().unwrap();
        record(&tx, key, ids.into_iter()).unwrap();
        assert!(exists(&tx, key).unwrap());
    }
    assert!(!exists(&db, key).unwrap());
    record(&db, key, ids.into_iter()).unwrap();
    for (id, state) in ids.iter().zip(["done", "failed"]) {
        db.execute(
            "INSERT OR REPLACE INTO queue_jobs VALUES(?,?)",
            params![id.to_string(), state],
        )
        .unwrap();
    }
    db.execute("DELETE FROM queue_jobs WHERE state='done'", [])
        .unwrap();
    init(&db).unwrap();
    assert!(exists(&db, key).unwrap());
    assert!(record(&db, key, std::iter::once(Uuid::new_v4())).is_err());
    let status = || {
        db.query_row("SELECT group_concat(state,',') FROM (SELECT state FROM mobile_outputs ORDER BY ordinal)",[],|r|r.get::<_,String>(0)).unwrap()
    };
    assert_eq!(status(), "done,failed");
    db.execute(
        "INSERT OR REPLACE INTO queue_jobs VALUES(?,'queued')",
        [ids[1].to_string()],
    )
    .unwrap();
    assert_eq!(status(), "done,queued");
}
