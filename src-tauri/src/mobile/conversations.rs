//! One conversation per phone, kept only on the PC. The phone only ever sees the
//! messages of its current connection; an old conversation never gives it access to
//! old files. Each file, text, request and link becomes one `phone_events` row whose
//! `state` uses one vocabulary, shared by the desktop panel and the phone page.
//!
//! Errors of the commands, outside that vocabulary (the desktop translates them in
//! `historyError()`, `src/app/phone/text.ts`):
//! - `"unavailable"`: the profile database cannot be read (`phone_conversations`,
//!   `phone_conversation`, and any command when even an empty session copy fails);
//! - `"missing"`: the phone was forgotten meanwhile, or never existed
//!   (`phone_conversation`, `rename_phone`, `forget_phone`, `mark_phone_read`);
//! - `"invalid"`: a malformed cursor (`phone_conversation`) or a name that is empty,
//!   longer than 40 characters or has control characters (`rename_phone`).
//! `mark_phone_read` failures are ignored by the desktop.
use super::*;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const PAGE: usize = 50;
const NAME: usize = 40;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ConversationSummary {
    pub device_id: String,
    pub name: String,
    pub last_at: i64,
    pub preview: String,
    pub unread: u32,
    pub online: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PhoneEvent {
    pub id: String,
    pub device: String,
    pub at: i64,
    pub direction: String,
    pub kind: String,
    pub title: String,
    pub size: Option<u64>,
    pub path: Option<String>,
    pub state: String,
    pub r#ref: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ConversationPage {
    pub events: Vec<PhoneEvent>,
    pub next: Option<String>,
}
/// The conversation a session writes to.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Phone {
    pub(super) id: String,
    pub(super) key_hash: String,
    pub(super) name: String,
}
/// Something the conversation shows, as observed now.
pub(super) struct Draft {
    pub id: String,
    pub kind: &'static str,
    pub direction: &'static str,
    pub title: String,
    pub size: Option<u64>,
    pub path: Option<String>,
    pub state: &'static str,
    pub r#ref: Option<String>,
    /// Workshop jobs whose result decides the state of a converted file.
    pub jobs: Vec<Uuid>,
}

/// Live states that are written, per kind and direction. When the connection ends (or
/// the app stopped before recording it), an item still in one of them becomes `expired`.
/// Passing moments (checking the folder, preparing or sending a file) are shown from the
/// live status and never stored.
const OPEN: &[(&str, &str, &[&str])] = &[
    (
        "file",
        "in",
        &[
            "pending",
            "receiving",
            "waiting",
            "publishing",
            "converting",
        ],
    ),
    ("file", "out", &["available"]),
    ("download", "in", &["pending"]),
    (
        "download",
        "out",
        &["queued", "downloading", "processing", "available"],
    ),
    ("link", "in", &["pending"]),
];
/// Most events waiting for a database that does not answer; the oldest go first.
const OUTBOX: usize = 1000;
fn open_state(kind: &str, direction: &str, state: &str) -> bool {
    OPEN.iter()
        .any(|(k, d, states)| *k == kind && *d == direction && states.contains(&state))
}

/// The 128-bit key the page keeps (32 hex digits). Only its SHA-256 is stored.
pub(super) fn key_hash(key: &str) -> Result<String, ApiError> {
    if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(ApiError::Invalid);
    }
    Ok(hex::encode(Sha256::digest(
        key.to_ascii_lowercase().as_bytes(),
    )))
}
/// A page that sent no key gets a conversation of its own for this pairing.
pub(super) fn anonymous() -> String {
    hex::encode(Sha256::digest(pairing::secret().as_bytes()))
}
/// "iPhone · Safari", "Android · Chrome". The order matters: most browsers also
/// announce Chrome and Safari.
pub(super) fn device_name(ua: &str) -> String {
    let system = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("Macintosh", "Mac"),
        ("CrOS", "Chromebook"),
        ("Linux", "Linux"),
    ]
    .into_iter()
    .find(|(k, _)| ua.contains(k))
    .map(|(_, v)| v);
    let browser = [
        ("SamsungBrowser", "Samsung Internet"),
        ("EdgiOS", "Edge"),
        ("EdgA", "Edge"),
        ("Edg/", "Edge"),
        ("OPiOS", "Opera"),
        ("OPR/", "Opera"),
        ("FxiOS", "Firefox"),
        ("Firefox/", "Firefox"),
        ("CriOS", "Chrome"),
        ("Chrome/", "Chrome"),
        ("Safari/", "Safari"),
    ]
    .into_iter()
    .find(|(k, _)| ua.contains(k))
    .map(|(_, v)| v);
    match (system, browser) {
        (Some(s), Some(b)) => format!("{s} · {b}"),
        (Some(one), None) | (None, Some(one)) => one.into(),
        (None, None) => "Web".into(),
    }
}
fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    let count = name.chars().count();
    ((1..=NAME).contains(&count) && !name.chars().any(|c| {
        c.is_control()
            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}')
    }))
    .then(|| name.to_owned())
}
fn preview(title: &str) -> String {
    let line = title.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(120) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line,
    }
}
fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub(super) fn text_draft(direction: &'static str, text: &str) -> Draft {
    Draft {
        id: Uuid::new_v4().to_string(),
        kind: "text",
        direction,
        title: text.to_owned(),
        size: None,
        path: None,
        state: "sent",
        r#ref: None,
        jobs: vec![],
    }
}
pub(super) fn link_draft(id: Uuid, url: &str, state: &'static str) -> Draft {
    Draft {
        id: id.to_string(),
        kind: "link",
        direction: "in",
        title: url.to_owned(),
        size: None,
        path: None,
        state,
        r#ref: Some(id.to_string()),
        jobs: vec![],
    }
}
pub(super) fn shared_draft(g: &transfers::Grant) -> Draft {
    Draft {
        id: g.id.to_string(),
        kind: "file",
        direction: "out",
        title: g.name(),
        size: Some(g.size),
        path: Some(g.path.to_string_lossy().into_owned()),
        state: "available",
        r#ref: Some(g.id.to_string()),
        jobs: vec![],
    }
}
/// The event of a request. The page picks the request id, so the event id is derived
/// inside the conversation: two phones never name the same event (B3). Events written
/// before keep the request id itself and are still read as they are.
fn request_event(phone: &str, request: &str) -> String {
    let digest = Sha256::new()
        .chain_update(b"boladao.mobile.request-event\0")
        .chain_update(phone.as_bytes())
        .chain_update(b"\0")
        .chain_update(request.as_bytes())
        .finalize();
    let mut id = [0u8; 16];
    for (to, from) in id.iter_mut().zip(digest.iter()) {
        *to = *from;
    }
    Uuid::from_bytes(id).to_string()
}
/// Requests made on the phone (`download` in), in conversation `phone`. While waiting,
/// `ref` is the request id (the `reviews[].id` of the status); once queued, the queue job
/// ids joined by ",". A request nobody decided in ten minutes is `expired` (F6 marks
/// it), never `declined`.
pub(super) fn receipt_drafts(phone: &str, receipts: &[Value], approvals: &[Value]) -> Vec<Draft> {
    receipts
        .iter()
        .filter_map(|r| {
            let id = r["id"].as_str()?.to_owned();
            let jobs = r["jobs"].as_array().map(|list| {
                list.iter()
                    .filter_map(|j| j.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            });
            let state = if r["pending"].as_bool()? {
                "pending"
            } else if r["expired"].as_bool() == Some(true) {
                "expired"
            } else if r["declined"].as_bool()? {
                "declined"
            } else if jobs.is_some() {
                "queued"
            } else {
                return None;
            };
            let title = approvals
                .iter()
                .find(|a| a["id"].as_str() == Some(id.as_str()))
                .and_then(|a| a["title"].as_str())
                .unwrap_or_default()
                .to_owned();
            Some(Draft {
                id: request_event(phone, &id),
                r#ref: if state == "queued" {
                    jobs.filter(|j| !j.is_empty())
                } else {
                    Some(id)
                },
                kind: "download",
                direction: "in",
                title,
                size: None,
                path: None,
                state,
                jobs: vec![],
            })
        })
        .collect()
}
/// Downloads the PC sends to the phone (`download` out), one per queue job.
fn delivery_drafts(jobs: &[Value], skip: &HashSet<Uuid>) -> Vec<Draft> {
    jobs.iter()
        .filter(|j| j["remote"] == json!(false))
        .filter_map(|j| {
            let id = j["id"].as_str()?;
            if Uuid::parse_str(id).is_ok_and(|u| skip.contains(&u)) {
                return None;
            }
            let state = match j["state"].as_str()? {
                "downloading" => "downloading",
                "postprocessing" | "workshop" => "processing",
                "done" => "available",
                "failed" => "failed",
                "canceled" => "canceled",
                _ => "queued",
            };
            Some(Draft {
                id: id.to_owned(),
                kind: "download",
                direction: "out",
                title: j["title"].as_str().unwrap_or_default().to_owned(),
                size: None,
                path: None,
                state,
                r#ref: Some(id.to_owned()),
                jobs: vec![],
            })
        })
        .collect()
}
fn conversion_state(jobs: &[Uuid], states: &HashMap<Uuid, Option<JobState>>) -> &'static str {
    let all = jobs
        .iter()
        .map(|j| states.get(j).copied().flatten())
        .collect::<Vec<_>>();
    if all.iter().any(|s| s.is_some_and(|s| !s.is_terminal())) {
        "converting"
    } else if all.contains(&Some(JobState::Failed)) {
        "failed"
    } else if all.iter().all(|s| *s == Some(JobState::Done)) {
        "returned"
    } else {
        "canceled"
    }
}

/// The conversation tables, on a connection of their own to `boladao.db`, opened on
/// first use. Without them, pairing and transfers work the same; only the history
/// is missing.
#[derive(Default)]
pub(super) struct Store {
    path: Option<PathBuf>,
    conn: Mutex<Option<Connection>>,
    /// How the profile database opened (0 saved, 1 read-only copy, 2 unreadable). With a
    /// copy, nothing of this session is kept; unreadable, the lists say `unavailable`.
    health: std::sync::atomic::AtomicU8,
}
const SCHEMA: &str = "PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS phone_devices(id TEXT PRIMARY KEY, key_hash TEXT UNIQUE NOT NULL, name TEXT NOT NULL, first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL, read_at INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS phone_events(id TEXT PRIMARY KEY, device TEXT NOT NULL REFERENCES phone_devices(id), at INTEGER NOT NULL, direction TEXT NOT NULL CHECK(direction IN('in','out')), kind TEXT NOT NULL CHECK(kind IN('file','text','download','link')), title TEXT NOT NULL, size INTEGER, path TEXT, state TEXT NOT NULL, ref TEXT);
CREATE INDEX IF NOT EXISTS phone_events_by_device ON phone_events(device, at DESC, id DESC);";
/// Opens through `startup::open_store` (F5): a read-only or full profile runs this
/// session on the same in-memory copy the queue and the Library use, and the file is
/// never written.
fn open(path: &std::path::Path) -> Result<(Connection, u8), String> {
    let (conn, (), health) =
        crate::ipc::startup::open_store(path, |conn| init(conn).map_err(|e| e.to_string()))?;
    let state = match health {
        crate::ipc::startup::StoreHealth::Ok => 0,
        crate::ipc::startup::StoreHealth::ReadOnly => 1,
        crate::ipc::startup::StoreHealth::Unavailable => 2,
    };
    Ok((conn, state))
}
fn init(conn: &mut Connection) -> rusqlite::Result<()> {
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch(SCHEMA)?;
    // Nothing is in progress before this process records it: whatever stayed open
    // belonged to a connection that is gone.
    for (kind, direction, states) in OPEN {
        let list = states
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(",");
        conn.execute(
            &format!("UPDATE phone_events SET state='expired' WHERE kind=?1 AND direction=?2 AND state IN({list})"),
            params![kind, direction],
        )?;
    }
    Ok(())
}
/// The stored title, or the name of a request that has none, in the app's language.
fn shown_title(kind: &str, title: String) -> String {
    if kind == "download" && title.is_empty() {
        return tr!(
            "Pedido de download",
            "Download request",
            "Solicitud de descarga"
        );
    }
    title
}
fn row_event(r: &rusqlite::Row<'_>) -> rusqlite::Result<PhoneEvent> {
    let kind: String = r.get(4)?;
    Ok(PhoneEvent {
        id: r.get(0)?,
        device: r.get(1)?,
        at: r.get(2)?,
        direction: r.get(3)?,
        title: shown_title(&kind, r.get(5)?),
        kind,
        size: r
            .get::<_, Option<i64>>(6)?
            .and_then(|v| u64::try_from(v).ok()),
        path: r.get(7)?,
        state: r.get(8)?,
        r#ref: r.get(9)?,
    })
}
fn unique_name(name: &str, taken: &HashSet<String>) -> String {
    if !taken.contains(name) {
        return name.to_owned();
    }
    (2..=taken.len() + 2)
        .map(|n| format!("{name} {n}"))
        .find(|candidate| !taken.contains(candidate))
        .unwrap_or_else(|| name.to_owned())
}
impl Store {
    #[cfg(test)]
    pub(super) fn at(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            conn: Mutex::new(None),
            health: Default::default(),
        }
    }
    /// Runs on the shared connection. Errors: `missing` (no such phone) or `unavailable`.
    pub(super) fn with<T>(
        &self,
        f: impl FnOnce(&mut Connection) -> rusqlite::Result<T>,
    ) -> Result<T, String> {
        let mut slot = self.conn.lock();
        if slot.is_none() {
            let path = self
                .path
                .clone()
                .unwrap_or_else(|| crate::paths::app_config_dir().join("boladao.db"));
            let (conn, health) = open(&path).map_err(|_| "unavailable".to_string())?;
            self.health
                .store(health, std::sync::atomic::Ordering::Relaxed);
            *slot = Some(conn);
        }
        let conn = slot.as_mut().ok_or("unavailable")?;
        f(conn).map_err(|e| match e {
            rusqlite::Error::QueryReturnedNoRows => "missing".into(),
            _ => "unavailable".into(),
        })
    }
    /// The conversation of a key, created on first sight. A new phone whose default
    /// name is taken gets a number ("iPhone · Safari 2").
    pub(super) fn device_for(
        &self,
        key_hash: &str,
        name: &str,
        now: i64,
    ) -> Result<(String, String), String> {
        self.with(|c| {
            let tx = c.transaction()?;
            let found = tx
                .query_row(
                    "SELECT id, name FROM phone_devices WHERE key_hash = ?1",
                    [key_hash],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?;
            let row = if let Some((id, name)) = found {
                tx.execute(
                    "UPDATE phone_devices SET last_seen = ?2 WHERE id = ?1",
                    params![id, now],
                )?;
                (id, name)
            } else {
                let taken = {
                    let mut q = tx.prepare("SELECT name FROM phone_devices")?;
                    let names = q
                        .query_map([], |r| r.get::<_, String>(0))?
                        .collect::<rusqlite::Result<HashSet<_>>>()?;
                    names
                };
                let name = unique_name(name, &taken);
                let id = Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO phone_devices(id, key_hash, name, first_seen, last_seen) VALUES(?1, ?2, ?3, ?4, ?4)",
                    params![id, key_hash, name, now],
                )?;
                (id, name)
            };
            tx.commit()?;
            Ok(row)
        })
    }
    /// Writes events in order; a later version of the same event replaces the earlier
    /// one, only ever inside its own conversation: an id that names another phone's event
    /// changes nothing there (B3). A phone forgotten while still connected comes back with
    /// its new events.
    pub(super) fn write(&self, batch: &[(Phone, PhoneEvent)], now: i64) -> Result<(), String> {
        self.with(|c| {
            let tx = c.transaction()?;
            {
                let mut device = tx.prepare_cached(
                    "INSERT OR IGNORE INTO phone_devices(id, key_hash, name, first_seen, last_seen) VALUES(?1, ?2, ?3, ?4, ?4)",
                )?;
                let mut seen =
                    tx.prepare_cached("UPDATE phone_devices SET last_seen = ?2 WHERE id = ?1")?;
                let mut event = tx.prepare_cached(
                    "INSERT INTO phone_events(id, device, at, direction, kind, title, size, path, state, ref) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                     ON CONFLICT(id) DO UPDATE SET title = excluded.title, size = excluded.size, path = excluded.path, state = excluded.state, ref = excluded.ref
                     WHERE phone_events.device = excluded.device",
                )?;
                for (p, e) in batch {
                    device.execute(params![p.id, p.key_hash, p.name, now])?;
                    seen.execute(params![p.id, now])?;
                    event.execute(params![
                        e.id,
                        e.device,
                        e.at,
                        e.direction,
                        e.kind,
                        e.title,
                        e.size.and_then(|v| i64::try_from(v).ok()),
                        e.path,
                        e.state,
                        e.r#ref
                    ])?;
                }
            }
            tx.commit()
        })
    }
    /// The connected phones first (`online`, the conversations with a live session), then
    /// the others, each group by its last event.
    pub(super) fn conversations(
        &self,
        online: &[String],
    ) -> Result<Vec<ConversationSummary>, String> {
        self.readable()?;
        let mut list = self.with(|c| {
            let mut q = c.prepare(
                "SELECT d.id, d.name, d.last_seen,
                    (SELECT at FROM phone_events e WHERE e.device = d.id ORDER BY at DESC, id DESC LIMIT 1),
                    (SELECT title FROM phone_events e WHERE e.device = d.id ORDER BY at DESC, id DESC LIMIT 1),
                    (SELECT COUNT(*) FROM phone_events e WHERE e.device = d.id AND e.direction = 'in' AND e.at > d.read_at),
                    (SELECT kind FROM phone_events e WHERE e.device = d.id ORDER BY at DESC, id DESC LIMIT 1)
                 FROM phone_devices d",
            )?;
            let rows = q
                .query_map([], |r| {
                    let id: String = r.get(0)?;
                    let last: Option<i64> = r.get(3)?;
                    Ok(ConversationSummary {
                        online: online.contains(&id),
                        device_id: id,
                        name: r.get(1)?,
                        last_at: match last {
                            Some(at) => at,
                            None => r.get(2)?,
                        },
                        preview: preview(&shown_title(
                            &r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                            r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        )),
                        unread: u32::try_from(r.get::<_, i64>(5)?).unwrap_or(u32::MAX),
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })?;
        list.sort_by(|a, b| b.online.cmp(&a.online).then(b.last_at.cmp(&a.last_at)));
        Ok(list)
    }
    /// 50 events, newest first. `cursor` is the `next` of the previous page.
    pub(super) fn page(
        &self,
        device: &str,
        cursor: Option<String>,
    ) -> Result<ConversationPage, String> {
        self.readable()?;
        let after = match cursor.as_deref() {
            None => None,
            Some(c) => {
                let (at, id) = c.split_once(':').ok_or("invalid")?;
                Some((at.parse::<i64>().map_err(|_| "invalid")?, id.to_owned()))
            }
        };
        self.with(|c| {
            c.query_row("SELECT 1 FROM phone_devices WHERE id = ?1", [device], |_| Ok(()))?;
            let (at, id) = after.clone().unzip();
            let mut q = c.prepare(
                "SELECT id, device, at, direction, kind, title, size, path, state, ref FROM phone_events
                 WHERE device = ?1 AND (?2 IS NULL OR at < ?2 OR (at = ?2 AND id < ?3))
                 ORDER BY at DESC, id DESC LIMIT ?4",
            )?;
            let mut events = q
                .query_map(params![device, at, id, (PAGE + 1) as i64], row_event)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let more = events.len() > PAGE;
            events.truncate(PAGE);
            let next = more
                .then(|| events.last().map(|e| format!("{}:{}", e.at, e.id)))
                .flatten();
            Ok(ConversationPage { events, next })
        })
    }
    /// Opens the store if needed and refuses to list an unreadable profile.
    fn readable(&self) -> Result<(), String> {
        match self.health()? {
            "unavailable" => Err("unavailable".into()),
            _ => Ok(()),
        }
    }
    /// `ok`, `read_only` (this session runs on a copy and is not saved) or `unavailable`.
    pub(super) fn health(&self) -> Result<&'static str, String> {
        self.with(|_| Ok(()))?;
        Ok(
            match self.health.load(std::sync::atomic::Ordering::Relaxed) {
                0 => "ok",
                1 => "read_only",
                _ => "unavailable",
            },
        )
    }
    /// Returns the name as saved (trimmed, 1 to 40 characters).
    pub(super) fn rename(&self, device: &str, name: &str) -> Result<String, String> {
        let name = clean_name(name).ok_or("invalid")?;
        self.with(|c| {
            match c.execute(
                "UPDATE phone_devices SET name = ?2 WHERE id = ?1",
                params![device, name],
            )? {
                0 => Err(rusqlite::Error::QueryReturnedNoRows),
                _ => Ok(()),
            }
        })?;
        Ok(name)
    }
    /// Erases the history of a phone. Files on disk stay where they are.
    pub(super) fn forget(&self, device: &str) -> Result<(), String> {
        self.with(|c| {
            let tx = c.transaction()?;
            tx.execute("DELETE FROM phone_events WHERE device = ?1", [device])?;
            if tx.execute("DELETE FROM phone_devices WHERE id = ?1", [device])? == 0 {
                return Err(rusqlite::Error::QueryReturnedNoRows);
            }
            tx.commit()
        })
    }
    pub(super) fn mark_read(&self, device: &str, now: i64) -> Result<(), String> {
        self.with(|c| {
            match c.execute(
                "UPDATE phone_devices SET read_at = MAX(?2, COALESCE((SELECT MAX(at) FROM phone_events WHERE device = ?1), 0)) WHERE id = ?1",
                params![device, now],
            )? {
                0 => Err(rusqlite::Error::QueryReturnedNoRows),
                _ => Ok(()),
            }
        })
    }
}

/// What was recorded for each live session, to write only what changed. Each session has
/// a track of its own: its events go to its own conversation, and its end closes only
/// what it left open. A new session, even of the same phone, starts clean.
#[derive(Default)]
pub(super) struct Journal {
    tracks: HashMap<Uuid, Track>,
    outbox: Vec<(Phone, PhoneEvent)>,
    clock: i64,
}
/// One session's part of the journal.
struct Track {
    phone: Phone,
    seen: HashMap<String, PhoneEvent>,
}
impl Track {
    fn new(phone: &Phone) -> Self {
        Self {
            phone: phone.clone(),
            seen: HashMap::new(),
        }
    }
    /// Whatever is still open and not in `alive` has ended: it becomes `expired`, oldest
    /// first, whatever the map order.
    fn close(&mut self, alive: &HashSet<String>) -> Vec<(Phone, PhoneEvent)> {
        let mut ended = self
            .seen
            .values()
            .filter(|e| !alive.contains(&e.id) && open_state(&e.kind, &e.direction, &e.state))
            .map(|e| PhoneEvent {
                state: "expired".into(),
                ..e.clone()
            })
            .collect::<Vec<_>>();
        ended.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
        for e in &ended {
            self.seen.insert(e.id.clone(), e.clone());
        }
        ended.into_iter().map(|e| (self.phone.clone(), e)).collect()
    }
}
/// One look at a live session that has its conversation. `items` are its drafts now and
/// the ids of items recorded directly that still exist (shared files); `None` when its
/// queue was not read this time, and then it stays as it was.
pub(super) struct Look {
    pub session: Uuid,
    pub phone: Phone,
    pub items: Option<(Vec<Draft>, HashSet<String>)>,
}
impl Journal {
    /// Strictly increasing times keep the order of what happened in the same instant,
    /// across every session.
    fn tick(clock: &mut i64, now: i64) -> i64 {
        *clock = clock.saturating_add(1).max(now);
        *clock
    }
    /// Notes an item of a session, in that session's conversation.
    pub(super) fn put(&mut self, session: Uuid, phone: &Phone, d: Draft, now: i64) {
        let track = self
            .tracks
            .entry(session)
            .or_insert_with(|| Track::new(phone));
        let old = track.seen.get(&d.id).cloned();
        let at = match &old {
            Some(e) => e.at,
            None => Self::tick(&mut self.clock, now),
        };
        let title = match (&old, d.title.is_empty()) {
            (Some(e), true) => e.title.clone(),
            _ => d.title,
        };
        let event = PhoneEvent {
            id: d.id,
            device: phone.id.clone(),
            at,
            direction: d.direction.into(),
            kind: d.kind.into(),
            title,
            size: d.size,
            path: d.path,
            state: d.state.into(),
            r#ref: d.r#ref,
        };
        if old.as_ref() == Some(&event) {
            return;
        }
        // A text never changes: written once, not remembered (F11-8).
        if event.kind != "text" {
            track.seen.insert(event.id.clone(), event.clone());
        }
        self.outbox.push((phone.clone(), event));
    }
    /// One look at every live session, in pairing order. A session missing from `looks`
    /// has ended (or lost its conversation) and closes what it left open; each one
    /// present writes what changed and closes, among its own items, what is gone.
    pub(super) fn observe(&mut self, looks: Vec<Look>, now: i64) {
        let gone = self
            .tracks
            .iter()
            .filter(|(id, t)| {
                !looks
                    .iter()
                    .any(|l| l.session == **id && l.phone.id == t.phone.id)
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        let mut ended = gone
            .iter()
            .filter_map(|id| self.tracks.remove(id))
            .flat_map(|mut t| t.close(&HashSet::new()))
            .collect::<Vec<_>>();
        ended.sort_by(|(_, a), (_, b)| (a.at, &a.id).cmp(&(b.at, &b.id)));
        self.outbox.extend(ended);
        for look in looks {
            let track = self
                .tracks
                .entry(look.session)
                .or_insert_with(|| Track::new(&look.phone));
            // A rename reaches what is written next.
            track.phone = look.phone.clone();
            let Some((drafts, kept)) = look.items else {
                continue;
            };
            let mut alive = kept;
            alive.extend(drafts.iter().map(|d| d.id.clone()));
            for d in drafts {
                self.put(look.session, &look.phone, d, now);
            }
            if let Some(t) = self.tracks.get_mut(&look.session) {
                let ended = t.close(&alive);
                self.outbox.extend(ended);
            }
        }
    }
    /// A conversation that was just erased: nothing of it waits to be written any more,
    /// and a session of it still live starts over. Other conversations keep theirs.
    pub(super) fn forget(&mut self, phone_id: &str) {
        self.outbox.retain(|(p, _)| p.id != phone_id);
        self.tracks.retain(|_, t| t.phone.id != phone_id);
    }
}
/// The items of a session, in the conversation vocabulary. `phone` is its conversation;
/// `jobs` the queue view of the device; `states` the jobs of converted files.
fn observe(
    s: &mut Session,
    phone: &str,
    jobs: &[Value],
    states: &HashMap<Uuid, Option<JobState>>,
) -> (Vec<Draft>, HashSet<String>) {
    let away = s.last.elapsed().as_secs() > 90;
    let mut out = s.exchange.journal(away);
    let mut conversions = HashSet::new();
    for d in &mut out {
        if d.state == "converting" && !d.jobs.is_empty() {
            conversions.extend(d.jobs.iter().copied());
            d.state = conversion_state(&d.jobs, states);
        }
    }
    let titles = jobs
        .iter()
        .filter_map(|j| Some((j["id"].as_str()?, j["title"].as_str()?)))
        .collect::<HashMap<_, _>>();
    let requests = receipt_drafts(phone, &downloads::receipts(s), &downloads::approvals(s));
    for mut d in requests {
        // Without a title yet, none is stored: reading names it in the app's language.
        if d.title.is_empty() {
            let first = d.r#ref.as_deref().and_then(|r| r.split(',').next());
            if let Some(title) = first.and_then(|id| titles.get(id)) {
                d.title = title.to_string();
            }
        }
        out.push(d);
    }
    out.extend(delivery_drafts(jobs, &conversions));
    if let Some((id, at, url)) = &s.link_review {
        if at.elapsed().as_secs() < 300 {
            out.push(link_draft(*id, url, "pending"));
        }
    }
    let kept = s.files.iter().map(|g| g.id.to_string()).collect();
    (out, kept)
}
/// Writes what waits in the journal. On failure the batch goes back, oldest first and
/// under `OUTBOX`, so nothing noted (texts, shared files, decisions) is lost.
fn deliver(store: &Store, journal: &Mutex<Journal>) -> Result<HashSet<String>, ()> {
    let batch = std::mem::take(&mut journal.lock().outbox);
    if batch.is_empty() {
        return Ok(HashSet::new());
    }
    if store.write(&batch, now()).is_ok() {
        return Ok(batch.iter().map(|(p, _)| p.id.clone()).collect());
    }
    let mut j = journal.lock();
    let mut back = batch;
    back.append(&mut j.outbox);
    let extra = back.len().saturating_sub(OUTBOX);
    back.drain(..extra);
    j.outbox = back;
    Err(())
}
/// Whether a session belongs to a conversation.
fn of(s: &Session, device_id: &str) -> bool {
    s.phone.as_ref().is_some_and(|p| p.id == device_id)
}
/// Renames the live session of a conversation (both, in the instant a new pairing of the
/// same browser replaces the old one). Whether it had one.
fn renamed(a: &mut Access, device_id: &str, name: &str) -> bool {
    let mut live = false;
    for s in a.sessions.iter_mut().filter(|s| of(s, device_id)) {
        s.device = name.to_owned();
        if let Some(p) = s.phone.as_mut() {
            p.name = name.to_owned();
        }
        live = true;
    }
    live
}
impl Server {
    /// Records every live session into its own conversation and writes what changed. The
    /// queue is read without the session lock, one session at a time; the comparison
    /// runs under it, so a direct note and this pass never cross. One pass at a time, so
    /// an older look never lands after a newer one.
    pub(super) fn sync(&self) {
        let _one = self.flushing.lock();
        let probes = {
            let a = self.access.lock();
            a.sessions
                .iter()
                .filter(|s| s.phone.is_some())
                .map(|s| (s.id, s.exchange.conversion_jobs()))
                .collect::<Vec<_>>()
        };
        let mut views = HashMap::new();
        if !probes.is_empty() {
            let state = self.app.state::<AppState>();
            for (id, conversions) in probes {
                let states = conversions
                    .iter()
                    .map(|j| (*j, state.queue.get_job(*j).map(|job| job.state)))
                    .collect::<HashMap<_, _>>();
                views.insert(id, (state.queue.for_device(id), states));
            }
        }
        // A session that got its conversation meanwhile waits for the next pass.
        let mut late = false;
        {
            let mut a = self.access.lock();
            let looks = a
                .sessions
                .iter_mut()
                .filter_map(|s| {
                    let phone = s.phone.clone()?;
                    let items = match views.get(&s.id) {
                        Some((jobs, states)) => Some(observe(s, &phone.id, jobs, states)),
                        None => {
                            late = true;
                            None
                        }
                    };
                    Some(Look {
                        session: s.id,
                        phone,
                        items,
                    })
                })
                .collect::<Vec<_>>();
            self.journal.lock().observe(looks, now());
        }
        match deliver(&self.store, &self.journal) {
            // One event per conversation that changed.
            Ok(devices) => {
                for device_id in devices {
                    let _ = self.app.emit_to(
                        "main",
                        "phone:conversation",
                        json!({"device_id":device_id}),
                    );
                }
            }
            // Kept for the next tick.
            Err(()) => late = true,
        }
        if late {
            self.dirty.store(true, std::sync::atomic::Ordering::Relaxed)
        }
    }
    /// Records something that happened now (a text, a shared file, a decision on a
    /// link) in the session's own conversation. Called with the session locked.
    pub(super) fn note(&self, session: &Session, d: Draft) {
        if let Some(phone) = &session.phone {
            self.journal.lock().put(session.id, phone, d, now());
        }
        self.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    /// Finds or creates the conversation of a phone that just paired. The pairing then
    /// ends any older session of the same conversation (`routes::superseded`).
    pub(super) async fn identify(&self, session: Uuid, key_hash: String, name: String) {
        let store = self.store.clone();
        let hash = key_hash.clone();
        let found =
            tokio::task::spawn_blocking(move || store.device_for(&hash, &name, now())).await;
        let Ok(Ok((id, name))) = found else {
            return;
        };
        let mut a = self.access.lock();
        if let Some(s) = a.session_mut(session) {
            s.device = name.clone();
            s.phone = Some(Phone { id, key_hash, name });
        }
        self.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    /// Erases a conversation. Its phone, if connected, is disconnected first and its last
    /// states are written; afterwards nothing of it waits to be written, so nothing
    /// brings it back. The other phones stay connected, with their conversations.
    fn forget(&self, device_id: &str) -> Result<(), String> {
        let sessions = self
            .access
            .lock()
            .sessions
            .iter()
            .filter(|s| of(s, device_id))
            .map(|s| s.id)
            .collect::<Vec<_>>();
        for id in sessions {
            self.disconnect(id);
        }
        self.sync();
        let _one = self.flushing.lock();
        self.store.forget(device_id)?;
        self.journal.lock().forget(device_id);
        Ok(())
    }
}

/// `Err("unavailable")` when the profile database cannot be read (M14).
#[tauri::command]
pub async fn phone_conversations(app: AppHandle) -> Result<Vec<ConversationSummary>, String> {
    let (store, online) = {
        let state = app.state::<AppState>();
        let online = state
            .mobile
            .online_phones()
            .into_iter()
            .map(|(_, id)| id)
            .collect::<Vec<_>>();
        (state.mobile.1.clone(), online)
    };
    tauri::async_runtime::spawn_blocking(move || store.conversations(&online))
        .await
        .map_err(|_| "unavailable")?
}
/// How the conversations are kept now: `ok`; `read_only` when the profile cannot be
/// written (the panel says this session's conversations will not be saved); or
/// `unavailable` when it cannot be read.
#[tauri::command]
pub async fn phone_history_state(app: AppHandle) -> Result<String, String> {
    let store = app.state::<AppState>().mobile.1.clone();
    tauri::async_runtime::spawn_blocking(move || store.health().map(str::to_owned))
        .await
        .map_err(|_| "unavailable")?
}
/// `Err("missing")` for an unknown phone, `Err("invalid")` for a bad cursor.
#[tauri::command]
pub async fn phone_conversation(
    app: AppHandle,
    device_id: String,
    cursor: Option<String>,
) -> Result<ConversationPage, String> {
    let store = app.state::<AppState>().mobile.1.clone();
    tauri::async_runtime::spawn_blocking(move || store.page(&device_id, cursor))
        .await
        .map_err(|_| "unavailable")?
}
#[tauri::command]
pub async fn rename_phone(app: AppHandle, device_id: String, name: String) -> Result<(), String> {
    let store = app.state::<AppState>().mobile.1.clone();
    let id = device_id.clone();
    let name = tauri::async_runtime::spawn_blocking(move || store.rename(&id, &name))
        .await
        .map_err(|_| "unavailable")??;
    let server = app.state::<AppState>().mobile.0.lock().clone();
    if let Some(server) = server {
        let live = renamed(&mut server.access.lock(), &device_id, &name);
        if live {
            server.update();
        }
    }
    Ok(())
}
/// Erases the conversation. Only its phone, if connected, is disconnected; its last
/// states are written before the history goes, and nothing brings it back.
#[tauri::command]
pub async fn forget_phone(app: AppHandle, device_id: String) -> Result<(), String> {
    let (store, server) = {
        let state = app.state::<AppState>();
        let server = state.mobile.0.lock().clone();
        (state.mobile.1.clone(), server)
    };
    tauri::async_runtime::spawn_blocking(move || match server {
        Some(server) => server.forget(&device_id),
        None => store.forget(&device_id),
    })
    .await
    .map_err(|_| "unavailable")?
}
#[tauri::command]
pub async fn mark_phone_read(app: AppHandle, device_id: String) -> Result<(), String> {
    let store = app.state::<AppState>().mobile.1.clone();
    tauri::async_runtime::spawn_blocking(move || store.mark_read(&device_id, now()))
        .await
        .map_err(|_| "unavailable")?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const KEY: &str = "0123456789abcdef0123456789abcdef";

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::at(dir.path().join("boladao.db"));
        (dir, store)
    }
    fn phone(store: &Store, key: &str, name: &str) -> Phone {
        let hash = key_hash(key).unwrap();
        let (id, name) = store.device_for(&hash, name, 1).unwrap();
        Phone {
            id,
            key_hash: hash,
            name,
        }
    }
    fn draft(id: &str, kind: &'static str, direction: &'static str, state: &'static str) -> Draft {
        Draft {
            id: id.into(),
            kind,
            direction,
            title: format!("{kind} {id}"),
            size: None,
            path: None,
            state,
            r#ref: None,
            jobs: vec![],
        }
    }
    fn event(p: &Phone, n: i64, direction: &str) -> (Phone, PhoneEvent) {
        (
            p.clone(),
            PhoneEvent {
                id: format!("e{n:03}"),
                device: p.id.clone(),
                at: n,
                direction: direction.into(),
                kind: "text".into(),
                title: format!("texto {n}"),
                size: None,
                path: None,
                state: "sent".into(),
                r#ref: None,
            },
        )
    }

    #[test]
    fn the_device_key_is_checked_and_only_its_hash_is_kept() {
        let hash = key_hash(KEY).unwrap();
        assert_eq!(hash.len(), 64);
        assert!(!hash.contains(KEY));
        assert_eq!(key_hash(&KEY.to_uppercase()), Ok(hash));
        for bad in [
            "",
            "0123",
            &format!("{KEY}0"),
            "0123456789abcdef0123456789abcdeg",
        ] {
            assert_eq!(key_hash(bad), Err(ApiError::Invalid), "{bad}");
        }
        assert_ne!(anonymous(), anonymous());
    }

    #[test]
    fn the_name_comes_from_the_user_agent() {
        for (ua, name) in [
            ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1", "iPhone · Safari"),
            ("Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0 Mobile/15E148 Safari/604.1", "iPhone · Chrome"),
            ("Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36", "Android · Chrome"),
            ("Mozilla/5.0 (Linux; Android 14; SM-S921B) AppleWebKit/537.36 (KHTML, like Gecko) SamsungBrowser/26.0 Chrome/122.0 Mobile Safari/537.36", "Android · Samsung Internet"),
            ("Mozilla/5.0 (Android 14; Mobile; rv:133.0) Gecko/133.0 Firefox/133.0", "Android · Firefox"),
            ("Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0 Mobile Safari/537.36 EdgA/131.0", "Android · Edge"),
            ("", "Web"),
        ] {
            assert_eq!(device_name(ua), name, "{ua}");
        }
    }

    #[test]
    fn the_same_phone_comes_back_to_its_conversation() {
        let (_dir, store) = store();
        assert_eq!(store.health(), Ok("ok"));
        let hash = key_hash(KEY).unwrap();
        let (id, name) = store.device_for(&hash, "iPhone · Safari", 1).unwrap();
        assert_eq!(name, "iPhone · Safari");
        store.rename(&id, "Celular da Ana").unwrap();
        assert_eq!(
            store.device_for(&hash, "iPhone · Safari", 2).unwrap(),
            (id.clone(), "Celular da Ana".into())
        );
        let other = key_hash("ffffffffffffffffffffffffffffffff").unwrap();
        assert_ne!(
            store.device_for(&other, "Android · Chrome", 3).unwrap().0,
            id
        );
        let stored: Vec<String> = store
            .with(|c| {
                let mut q = c.prepare("SELECT key_hash FROM phone_devices")?;
                let rows = q.query_map([], |r| r.get(0))?.collect();
                rows
            })
            .unwrap();
        assert!(stored.iter().all(|h| h.len() == 64 && !h.contains(KEY)));
    }

    #[test]
    fn pages_come_newest_first_with_a_cursor() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        // Two events per instant: the id breaks the tie.
        let batch = (0..120)
            .map(|n| {
                let (q, mut e) = event(&p, n / 2, "in");
                e.id = format!("e{n:03}");
                (q, e)
            })
            .collect::<Vec<_>>();
        store.write(&batch, 10).unwrap();
        let first = store.page(&p.id, None).unwrap();
        assert_eq!(first.events.len(), 50);
        assert_eq!(first.events[0].at, 59);
        let second = store.page(&p.id, first.next.clone()).unwrap();
        let third = store.page(&p.id, second.next.clone()).unwrap();
        assert_eq!((second.events.len(), third.events.len()), (50, 20));
        assert!(third.next.is_none());
        let all = [first.events, second.events, third.events].concat();
        let mut ids = all.iter().map(|e| e.id.clone()).collect::<Vec<_>>();
        ids.dedup();
        assert_eq!(ids.len(), 120);
        assert!(all
            .windows(2)
            .all(|w| (w[0].at, &w[0].id) > (w[1].at, &w[1].id)));
        assert!(store.page(&p.id, Some("nonsense".into())).is_err());
    }

    #[test]
    fn the_summary_counts_unread_incoming_until_read() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let q = phone(
            &store,
            "ffffffffffffffffffffffffffffffff",
            "Android · Chrome",
        );
        store
            .write(
                &[
                    event(&p, 5, "in"),
                    event(&p, 6, "in"),
                    event(&p, 7, "out"),
                    event(&q, 3, "in"),
                ],
                10,
            )
            .unwrap();
        let list = store.conversations(&[p.id.clone()]).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(
            list[0],
            ConversationSummary {
                device_id: p.id.clone(),
                name: "iPhone · Safari".into(),
                last_at: 7,
                preview: "texto 7".into(),
                unread: 2,
                online: true,
            }
        );
        assert!(!list[1].online && list[1].unread == 1);
        store.mark_read(&p.id, 8).unwrap();
        assert_eq!(store.conversations(&[]).unwrap()[0].unread, 0);
        assert!(store.mark_read("missing", 8).is_err());
    }

    #[test]
    fn renaming_is_checked_and_forgetting_keeps_the_files() {
        let (dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let file = dir.path().join("foto.jpg");
        fs::write(&file, b"jpg").unwrap();
        let (_, mut ev) = event(&p, 1, "in");
        ev.kind = "file".into();
        ev.state = "done".into();
        ev.path = Some(file.to_string_lossy().into_owned());
        store.write(&[(p.clone(), ev)], 2).unwrap();
        for bad in ["", "   ", "a\u{0007}b", "a\u{202e}b", &"x".repeat(41)] {
            assert!(store.rename(&p.id, bad).is_err(), "{bad:?}");
        }
        store.rename(&p.id, "  Celular da Ana ").unwrap();
        assert_eq!(store.conversations(&[]).unwrap()[0].name, "Celular da Ana");
        assert!(store.rename("missing", "x").is_err());
        store.forget(&p.id).unwrap();
        assert!(store.conversations(&[]).unwrap().is_empty());
        assert!(store.page(&p.id, None).is_err());
        assert!(file.exists());
        assert!(store.forget(&p.id).is_err());
    }

    #[test]
    fn unfinished_items_left_by_a_crash_are_closed_on_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("boladao.db");
        let store = Store::at(path.clone());
        let p = phone(&store, KEY, "iPhone · Safari");
        let rows = [
            ("a", "file", "in", "receiving"),
            ("b", "file", "in", "converting"),
            ("c", "download", "in", "pending"),
            ("d", "link", "in", "pending"),
            ("e", "text", "in", "sent"),
            ("f", "file", "in", "received"),
            ("g", "file", "out", "available"),
            ("h", "download", "out", "downloading"),
            ("i", "download", "in", "queued"),
        ]
        .map(|(id, kind, direction, state)| {
            let (_, mut ev) = event(&p, 1, direction);
            ev.id = id.into();
            ev.kind = kind.into();
            ev.state = state.into();
            (p.clone(), ev)
        });
        store.write(&rows, 2).unwrap();
        drop(store);
        let states = Store::at(path)
            .page(&p.id, None)
            .unwrap()
            .events
            .into_iter()
            .map(|e| (e.id, e.state))
            .collect::<HashMap<_, _>>();
        for id in ["a", "b", "c", "d", "g", "h"] {
            assert_eq!(states[id], "expired", "{id}");
        }
        assert_eq!(states["e"], "sent");
        assert_eq!(states["f"], "received");
        assert_eq!(states["i"], "queued");
    }

    #[test]
    fn a_read_only_profile_still_opens_its_conversations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("boladao.db");
        {
            let store = Store::at(path.clone());
            let p = phone(&store, KEY, "iPhone · Safari");
            store.write(&[event(&p, 1, "in")], 2).unwrap();
        }
        let before = fs::read(&path).unwrap();
        let mut perms = fs::metadata(&path).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&path, perms.clone()).unwrap();
        let store = Store::at(path.clone());
        let list = store.conversations(&[]);
        let state = store.health();
        let other = key_hash("ffffffffffffffffffffffffffffffff").unwrap();
        let added = store.device_for(&other, "Android · Chrome", 3);
        let after = store.conversations(&[]);
        drop(store);
        let unchanged = fs::read(&path).unwrap() == before;
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        fs::set_permissions(&path, perms).unwrap();
        assert_eq!(list.unwrap().len(), 1, "the session copy holds the history");
        assert_eq!(
            state,
            Ok("read_only"),
            "the panel says this session is not saved"
        );
        assert!(added.is_ok(), "this session keeps working on the copy");
        assert_eq!(after.unwrap().len(), 2);
        assert!(unchanged, "a read-only file is never written");
    }

    #[test]
    fn the_journal_writes_changes_only_and_closes_what_vanished() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let session = Uuid::new_v4();
        let mut j = Journal::default();
        let at = |drafts, kept: &[&str]| vec![look(session, &p, drafts, kept)];
        j.observe(at(vec![draft("u1", "file", "in", "pending")], &[]), 100);
        assert_eq!(j.outbox.len(), 1);
        let first = j.outbox[0].1.at;
        j.observe(at(vec![draft("u1", "file", "in", "pending")], &[]), 101);
        assert_eq!(j.outbox.len(), 1, "unchanged items are not written again");
        j.observe(at(vec![draft("u1", "file", "in", "receiving")], &[]), 102);
        assert_eq!(j.outbox.len(), 2);
        assert_eq!(j.outbox[1].1.state, "receiving");
        assert_eq!(
            j.outbox[1].1.at, first,
            "a new state keeps the original time"
        );
        j.put(session, &p, draft("t1", "text", "out", "sent"), 103);
        j.put(session, &p, draft("f1", "file", "out", "available"), 103);
        j.observe(at(vec![], &["f1"]), 104);
        let last = &j.outbox[j.outbox.len() - 1].1;
        assert_eq!((last.id.as_str(), last.state.as_str()), ("u1", "expired"));
        let before = j.outbox.len();
        j.observe(at(vec![draft("l1", "link", "in", "pending")], &["f1"]), 105);
        j.observe(vec![], 106);
        assert_eq!(
            j.outbox.len(),
            before + 3,
            "the link and the shared file close"
        );
        let last = &j.outbox[j.outbox.len() - 1].1;
        assert_eq!((last.id.as_str(), last.state.as_str()), ("l1", "expired"));
        let times = j.outbox.iter().map(|(_, e)| e.at).collect::<Vec<_>>();
        assert!(times.iter().all(|t| *t >= 100));
        store.write(&j.outbox, 107).unwrap();
        let page = store.page(&p.id, None).unwrap();
        let states = page
            .events
            .iter()
            .map(|e| (e.id.as_str(), e.state.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(
            states,
            [
                ("l1", "expired"),
                ("f1", "expired"),
                ("t1", "sent"),
                ("u1", "expired")
            ]
        );
    }

    #[test]
    fn texts_are_written_and_not_kept_in_memory() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let session = Uuid::new_v4();
        let mut j = Journal::default();
        for n in 0..50 {
            j.put(
                session,
                &p,
                draft(&format!("t{n}"), "text", "in", "sent"),
                n,
            );
        }
        assert_eq!(j.outbox.len(), 50);
        assert!(
            j.tracks.values().all(|t| t.seen.is_empty()),
            "a text never changes: nothing to remember"
        );
    }

    #[test]
    fn a_new_session_closes_the_previous_one() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let mut j = Journal::default();
        let first = vec![draft("u1", "file", "in", "receiving")];
        j.observe(vec![look(Uuid::new_v4(), &p, first, &[])], 1);
        j.observe(vec![look(Uuid::new_v4(), &p, vec![], &[])], 2);
        assert_eq!(j.outbox.last().unwrap().1.state, "expired");
    }

    const OTHER: &str = "ffffffffffffffffffffffffffffffff";

    fn look(session: Uuid, p: &Phone, drafts: Vec<Draft>, kept: &[&str]) -> Look {
        Look {
            session,
            phone: p.clone(),
            items: Some((drafts, kept.iter().map(|k| k.to_string()).collect())),
        }
    }
    /// (conversation, event, state) of what waits to be written, from `from` on. Every
    /// event goes to the conversation it travels with.
    fn written(j: &Journal, from: usize) -> Vec<(String, String, String)> {
        j.outbox[from..]
            .iter()
            .map(|(p, e)| {
                assert_eq!(p.id, e.device, "{}", e.id);
                (e.device.clone(), e.id.clone(), e.state.clone())
            })
            .collect()
    }
    fn row(p: &Phone, id: &str, state: &str) -> (String, String, String) {
        (p.id.clone(), id.into(), state.into())
    }
    fn live(phone: Option<&Phone>) -> Session {
        let mut s = Session::new(
            Uuid::new_v4(),
            pairing::secret(),
            "Web".into(),
            phone.map_or_else(String::new, |p| p.key_hash.clone()),
            CancellationToken::new(),
        );
        s.phone = phone.cloned();
        s
    }
    fn named(id: &str, name: &str) -> Phone {
        Phone {
            id: id.into(),
            key_hash: format!("hash {id}"),
            name: name.into(),
        }
    }

    #[test]
    fn two_phones_at_once_each_keep_their_own_events() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let q = phone(&store, OTHER, "Android · Chrome");
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut j = Journal::default();
        j.observe(
            vec![
                look(a, &p, vec![draft("pa", "file", "in", "pending")], &[]),
                look(b, &q, vec![draft("qb", "file", "in", "receiving")], &[]),
            ],
            1,
        );
        j.put(a, &p, draft("ta", "text", "in", "sent"), 2);
        j.put(b, &q, draft("tb", "text", "out", "sent"), 2);
        j.put(b, &q, draft("fb", "file", "out", "available"), 2);
        assert_eq!(
            written(&j, 0),
            [
                row(&p, "pa", "pending"),
                row(&q, "qb", "receiving"),
                row(&p, "ta", "sent"),
                row(&q, "tb", "sent"),
                row(&q, "fb", "available"),
            ]
        );
        // b's upload vanished unfinished; a's goes on unchanged and b's shared file stays.
        let before = j.outbox.len();
        j.observe(
            vec![
                look(a, &p, vec![draft("pa", "file", "in", "pending")], &[]),
                look(b, &q, vec![], &["fb"]),
            ],
            3,
        );
        assert_eq!(written(&j, before), [row(&q, "qb", "expired")]);
        store.write(&j.outbox, 4).unwrap();
        let ids = |phone: &Phone| {
            store
                .page(&phone.id, None)
                .unwrap()
                .events
                .into_iter()
                .map(|e| e.id)
                .collect::<HashSet<_>>()
        };
        assert_eq!(ids(&p), HashSet::from(["pa".into(), "ta".into()]));
        assert_eq!(
            ids(&q),
            HashSet::from(["qb".into(), "tb".into(), "fb".into()])
        );
    }

    #[test]
    fn ending_one_session_closes_only_what_it_left_open() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let q = phone(&store, OTHER, "Android · Chrome");
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut j = Journal::default();
        let receiving = || vec![draft("qb", "file", "in", "receiving")];
        j.observe(
            vec![
                look(
                    a,
                    &p,
                    vec![
                        draft("pa", "file", "in", "receiving"),
                        draft("la", "link", "in", "pending"),
                    ],
                    &[],
                ),
                look(b, &q, receiving(), &[]),
            ],
            1,
        );
        j.put(a, &p, draft("fa", "file", "out", "available"), 2);
        let before = j.outbox.len();
        // a disconnected: b is the only one live.
        j.observe(vec![look(b, &q, receiving(), &[])], 3);
        assert_eq!(
            written(&j, before),
            [
                row(&p, "pa", "expired"),
                row(&p, "la", "expired"),
                row(&p, "fa", "expired"),
            ],
            "oldest first, all of a and nothing of b"
        );
        assert_eq!(j.tracks.len(), 1, "the ended session is let go");
        let before = j.outbox.len();
        j.observe(vec![look(b, &q, receiving(), &[])], 4);
        assert_eq!(j.outbox.len(), before, "b goes on as it was");
        j.observe(vec![], 5);
        assert_eq!(written(&j, before), [row(&q, "qb", "expired")]);
        assert!(j.tracks.is_empty());
    }

    #[test]
    fn a_new_session_of_the_same_phone_goes_on_in_its_conversation() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let [old, new, third, fourth] = [(); 4].map(|_| Uuid::new_v4());
        let mut j = Journal::default();
        j.observe(
            vec![look(
                old,
                &p,
                vec![
                    draft("u1", "file", "in", "receiving"),
                    draft("l1", "link", "in", "pending"),
                ],
                &[],
            )],
            1,
        );
        j.put(old, &p, draft("t1", "text", "in", "sent"), 2);
        let before = j.outbox.len();
        // The same browser paired again: the old session ended and the new one is live,
        // both seen in the same look.
        let pending = || vec![draft("u2", "file", "in", "pending")];
        j.observe(vec![look(new, &p, pending(), &[])], 3);
        assert_eq!(
            written(&j, before),
            [
                row(&p, "u1", "expired"),
                row(&p, "l1", "expired"),
                row(&p, "u2", "pending"),
            ]
        );
        let before = j.outbox.len();
        j.observe(vec![look(new, &p, pending(), &[])], 4);
        assert_eq!(j.outbox.len(), before, "nothing is written twice");
        // Or the end in one look and the new session in the next.
        j.observe(vec![], 5);
        j.observe(
            vec![look(
                third,
                &p,
                vec![draft("u3", "file", "in", "pending")],
                &[],
            )],
            6,
        );
        assert_eq!(
            written(&j, before),
            [row(&p, "u2", "expired"), row(&p, "u3", "pending")]
        );
        // Or both live for an instant, between identifying the new session and ending the
        // old one: each keeps its own items until the old one is gone.
        let before = j.outbox.len();
        let u3 = || vec![draft("u3", "file", "in", "pending")];
        let u4 = || vec![draft("u4", "file", "in", "pending")];
        j.observe(
            vec![look(third, &p, u3(), &[]), look(fourth, &p, u4(), &[])],
            7,
        );
        j.observe(vec![look(fourth, &p, u4(), &[])], 8);
        assert_eq!(
            written(&j, before),
            [row(&p, "u4", "pending"), row(&p, "u3", "expired")]
        );
        store.write(&j.outbox, 9).unwrap();
        let states = store
            .page(&p.id, None)
            .unwrap()
            .events
            .into_iter()
            .map(|e| (e.id, e.state))
            .collect::<HashMap<_, _>>();
        let expected = [
            ("u1", "expired"),
            ("l1", "expired"),
            ("t1", "sent"),
            ("u2", "expired"),
            ("u3", "expired"),
            ("u4", "pending"),
        ]
        .map(|(id, state)| (id.to_string(), state.to_string()));
        assert_eq!(
            states,
            HashMap::from(expected),
            "each event once, none lost"
        );
        assert_eq!(store.conversations(&[]).unwrap().len(), 1);
    }

    #[test]
    fn a_session_not_read_this_time_stays_as_it_was() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let a = Uuid::new_v4();
        let mut j = Journal::default();
        j.observe(
            vec![look(
                a,
                &p,
                vec![draft("d1", "download", "out", "downloading")],
                &[],
            )],
            1,
        );
        let before = j.outbox.len();
        let unread = Look {
            session: a,
            phone: p.clone(),
            items: None,
        };
        j.observe(vec![unread], 2);
        assert_eq!(j.outbox.len(), before, "its download is still open");
        assert_eq!(j.tracks.len(), 1);
    }

    #[test]
    fn what_is_noted_before_the_first_look_stays_with_its_session() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let q = phone(&store, OTHER, "Android · Chrome");
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut j = Journal::default();
        j.put(a, &p, draft("fa", "file", "out", "available"), 1);
        j.observe(
            vec![look(a, &p, vec![], &["fa"]), look(b, &q, vec![], &[])],
            2,
        );
        assert_eq!(
            written(&j, 0),
            [row(&p, "fa", "available")],
            "a new session next to it never closes it"
        );
    }

    #[test]
    fn each_changed_conversation_is_announced_once() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let q = phone(&store, OTHER, "Android · Chrome");
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let journal = Mutex::new(Journal::default());
        {
            let mut j = journal.lock();
            for n in 0..3 {
                j.put(a, &p, draft(&format!("t{n}"), "text", "in", "sent"), n);
            }
            j.put(b, &q, draft("tq", "text", "in", "sent"), 4);
        }
        assert_eq!(
            deliver(&store, &journal),
            Ok(HashSet::from([p.id.clone(), q.id.clone()]))
        );
        assert_eq!(
            deliver(&store, &journal),
            Ok(HashSet::new()),
            "nothing new, nothing announced"
        );
    }

    #[test]
    fn every_connected_conversation_is_online() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let q = phone(&store, OTHER, "Android · Chrome");
        let r = phone(&store, &"12".repeat(16), "iPad · Safari");
        store
            .write(
                &[event(&p, 5, "in"), event(&q, 9, "in"), event(&r, 7, "in")],
                10,
            )
            .unwrap();
        let list = store
            .conversations(&[p.id.clone(), r.id.clone()])
            .unwrap()
            .into_iter()
            .map(|c| (c.device_id, c.online))
            .collect::<Vec<_>>();
        assert_eq!(
            list,
            [
                (r.id.clone(), true),
                (p.id.clone(), true),
                (q.id.clone(), false)
            ],
            "the connected ones first, each group by its last event"
        );
        assert!(store.conversations(&[]).unwrap().iter().all(|c| !c.online));
    }

    #[test]
    fn forgetting_one_phone_leaves_the_others_alone() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let q = phone(&store, OTHER, "Android · Chrome");
        store
            .write(&[event(&p, 1, "in"), event(&q, 2, "in")], 3)
            .unwrap();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut j = Journal::default();
        j.observe(
            vec![
                look(a, &p, vec![draft("pa", "file", "in", "receiving")], &[]),
                look(b, &q, vec![draft("qb", "file", "in", "receiving")], &[]),
            ],
            4,
        );
        store.forget(&p.id).unwrap();
        j.forget(&p.id);
        assert_eq!(
            written(&j, 0),
            [row(&q, "qb", "receiving")],
            "nothing of the forgotten phone waits to be written"
        );
        assert_eq!(j.tracks.len(), 1);
        store.write(&j.outbox, 5).unwrap();
        let list = store.conversations(&[q.id.clone()]).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(
            (list[0].device_id.as_str(), list[0].online),
            (q.id.as_str(), true)
        );
        assert_eq!(store.page(&q.id, None).unwrap().events.len(), 2);
        assert_eq!(store.page(&p.id, None), Err("missing".into()));
    }

    #[test]
    fn renaming_a_phone_touches_only_its_session() {
        let mut a = Access::default();
        let (p, q) = (
            named("p", "iPhone · Safari"),
            named("q", "Android · Chrome"),
        );
        // The third one is p paired again, in the instant before its old session ends.
        a.sessions
            .extend([live(Some(&p)), live(Some(&q)), live(Some(&p))]);
        assert!(renamed(&mut a, "p", "Celular da Ana"));
        for s in [&a.sessions[0], &a.sessions[2]] {
            assert_eq!(
                (s.device.as_str(), s.phone.as_ref().map(|x| x.name.as_str())),
                ("Celular da Ana", Some("Celular da Ana"))
            );
        }
        let s = &a.sessions[1];
        assert_eq!(
            (s.device.as_str(), s.phone.as_ref()),
            ("Web", Some(&q)),
            "the other phone keeps its name"
        );
        assert!(!renamed(&mut a, "offline", "x"));
    }

    #[test]
    fn requests_from_the_phone_become_download_events() {
        let key = Uuid::new_v4();
        let job = Uuid::new_v4();
        let waiting = Uuid::new_v4();
        let refused = Uuid::new_v4();
        let receipts = vec![
            json!({"id":key,"pending":false,"declined":false,"jobs":[job],"follow":false}),
            json!({"id":waiting,"pending":true,"declined":false,"jobs":null,"follow":false}),
            json!({"id":refused,"pending":false,"declined":true,"jobs":null,"follow":false}),
            json!({"id":Uuid::new_v4(),"pending":false,"declined":false,"jobs":null,"follow":false}),
        ];
        let approvals = vec![json!({"id":waiting,"title":"Show ao vivo","count":1})];
        let drafts = receipt_drafts("conversa", &receipts, &approvals);
        assert_eq!(drafts.len(), 3, "a request still being created is skipped");
        let by = |id: Uuid| {
            drafts
                .iter()
                .find(|d| d.id == request_event("conversa", &id.to_string()))
                .unwrap()
        };
        assert_eq!(
            (by(key).kind, by(key).direction, by(key).state),
            ("download", "in", "queued")
        );
        assert_eq!(by(key).r#ref.as_deref(), Some(job.to_string().as_str()));
        assert_eq!(by(key).title, "", "the title comes from the queue");
        assert_eq!(
            (by(waiting).state, by(waiting).title.as_str()),
            ("pending", "Show ao vivo")
        );
        assert_eq!(
            by(waiting).r#ref.as_deref(),
            Some(waiting.to_string().as_str())
        );
        assert_eq!(by(refused).state, "declined");
        // Ten minutes without a decision on the PC: it expired, nobody declined it.
        let lapsed = Uuid::new_v4();
        let late = vec![
            json!({"id":lapsed,"pending":false,"declined":false,"expired":true,"jobs":null,"follow":false}),
        ];
        assert_eq!(receipt_drafts("conversa", &late, &[])[0].state, "expired");
    }

    #[test]
    fn a_request_event_id_belongs_to_its_conversation() {
        // The page picks the request id: the event id is derived inside the conversation,
        // so the same request id from two phones never names the same event (B3).
        let request = Uuid::new_v4().to_string();
        let (mine, theirs) = (request_event("a", &request), request_event("b", &request));
        assert_ne!(mine, theirs);
        assert_ne!(mine, request);
        assert_eq!(mine, request_event("a", &request), "stable across passes");
        assert!(Uuid::parse_str(&mine).is_ok(), "shaped like the other ids");
        let receipts = vec![json!({"id":request,"pending":true,"declined":false,"jobs":null})];
        let d = &receipt_drafts("a", &receipts, &[])[0];
        assert_eq!(d.id, mine);
        assert_eq!(
            d.r#ref.as_deref(),
            Some(request.as_str()),
            "the panel still finds the review by the request id"
        );
    }

    /// Adapted from `c9/sec-poc/conversations-sec_poc.rs`
    /// (`poc_an_event_id_chosen_by_one_phone_rewrites_another_phones_history`): it now
    /// proves the opposite (B3).
    #[test]
    fn an_event_id_chosen_by_one_phone_never_rewrites_another_phones_history() {
        let (_dir, store) = store();
        let b = phone(&store, &"bb".repeat(16), "Celular da Bia");
        let a = phone(&store, &"aa".repeat(16), "Celular do Atacante");
        let x = Uuid::new_v4();
        let mut j = Journal::default();
        let mk =
            |kind: &'static str, title: &str, path: Option<String>, state: &'static str| Draft {
                id: x.to_string(),
                kind,
                direction: "in",
                title: title.into(),
                size: None,
                path,
                state,
                r#ref: None,
                jobs: vec![],
            };
        // B received a photo: the event keeps its path on the PC.
        let photo = Some("C:\\Users\\bia\\Downloads\\foto.jpg".to_string());
        j.put(
            Uuid::new_v4(),
            &b,
            mk("file", "foto.jpg", photo.clone(), "received"),
            1,
        );
        store.write(&j.outbox, 2).unwrap();
        // A sends a download request whose id is B's event id: it lands in A's conversation.
        let receipts = vec![json!({"id":x,"pending":true,"declined":false,"jobs":null})];
        let approvals = vec![json!({"id":x,"title":"titulo do atacante","count":1})];
        let a_session = Uuid::new_v4();
        for d in receipt_drafts(&a.id, &receipts, &approvals) {
            j.put(a_session, &a, d, 3);
        }
        // Even an event written with B's very id does not touch B's row.
        j.put(
            a_session,
            &a,
            mk("download", "titulo do atacante", None, "pending"),
            3,
        );
        store.write(&j.outbox, 4).unwrap();
        let page = store.page(&b.id, None).unwrap();
        assert_eq!(page.events.len(), 1);
        let e = &page.events[0];
        assert_eq!(
            (e.id.as_str(), e.device.as_str(), e.title.as_str()),
            (x.to_string().as_str(), b.id.as_str(), "foto.jpg")
        );
        assert_eq!((e.path.clone(), e.state.as_str()), (photo, "received"));
        let mine = store.page(&a.id, None).unwrap().events;
        assert_eq!(mine.len(), 1, "A's request is in A's conversation");
        assert_eq!(mine[0].id, request_event(&a.id, &x.to_string()));
        assert_eq!(mine[0].title, "titulo do atacante");
    }

    #[test]
    fn only_states_that_are_written_are_closed() {
        let open = OPEN
            .iter()
            .map(|(k, d, states)| (*k, *d, states.to_vec()))
            .collect::<Vec<_>>();
        assert_eq!(
            open,
            [
                (
                    "file",
                    "in",
                    vec![
                        "pending",
                        "receiving",
                        "waiting",
                        "publishing",
                        "converting"
                    ]
                ),
                ("file", "out", vec!["available"]),
                ("download", "in", vec!["pending"]),
                (
                    "download",
                    "out",
                    vec!["queued", "downloading", "processing", "available"]
                ),
                ("link", "in", vec!["pending"]),
            ]
        );
    }

    #[test]
    fn a_failed_write_keeps_the_batch_for_the_next_try() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let session = Uuid::new_v4();
        let journal = Mutex::new(Journal::default());
        // A row the table refuses stands for any failed write.
        journal
            .lock()
            .put(session, &p, draft("t1", "text", "sideways", "sent"), 1);
        assert!(deliver(&store, &journal).is_err());
        assert_eq!(journal.lock().outbox.len(), 1, "nothing noted is lost");
        for n in 0..1100 {
            journal.lock().put(
                session,
                &p,
                draft(&format!("x{n}"), "text", "sideways", "sent"),
                2,
            );
        }
        assert!(deliver(&store, &journal).is_err());
        let j = journal.lock();
        assert_eq!(j.outbox.len(), OUTBOX, "the oldest go past the cap");
        assert_eq!(j.outbox.last().unwrap().1.id, "x1099");
    }

    #[test]
    fn without_a_database_the_lists_say_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        // A folder where the database file should be: SQLite cannot open it.
        let store = Store::at(dir.path().to_path_buf());
        assert_eq!(store.health(), Ok("unavailable"));
        assert_eq!(store.conversations(&[]), Err("unavailable".into()));
        assert_eq!(store.page("x", None), Err("unavailable".into()));
    }

    #[test]
    fn a_request_without_a_title_is_named_when_read() {
        let (_dir, store) = store();
        let p = phone(&store, KEY, "iPhone · Safari");
        let (_, mut e) = event(&p, 1, "in");
        e.kind = "download".into();
        e.state = "queued".into();
        e.title = String::new();
        store.write(&[(p.clone(), e)], 2).unwrap();
        let named = tr!(
            "Pedido de download",
            "Download request",
            "Solicitud de descarga"
        );
        assert_eq!(store.page(&p.id, None).unwrap().events[0].title, named);
        assert_eq!(store.conversations(&[]).unwrap()[0].preview, named);
        let stored: String = store
            .with(|c| c.query_row("SELECT title FROM phone_events", [], |r| r.get(0)))
            .unwrap();
        assert_eq!(stored, "", "the language is chosen when reading");
    }

    #[test]
    fn downloads_sent_to_the_phone_follow_their_job() {
        let ids = [
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        ];
        let jobs = vec![
            json!({"id":ids[0],"title":"Clipe","state":"downloading","remote":false}),
            json!({"id":ids[1],"title":"Pedido do celular","state":"queued","remote":true}),
            json!({"id":ids[2],"title":"Conversão","state":"workshop","remote":false}),
            json!({"id":ids[3],"title":"Pronto","state":"done","remote":false}),
        ];
        let drafts = delivery_drafts(&jobs, &HashSet::from([ids[2]]));
        let states = drafts
            .iter()
            .map(|d| (d.id.clone(), d.kind, d.direction, d.state))
            .collect::<Vec<_>>();
        assert_eq!(
            states,
            [
                (ids[0].to_string(), "download", "out", "downloading"),
                (ids[3].to_string(), "download", "out", "available"),
            ]
        );
        assert_eq!(drafts[0].title, "Clipe");
        assert_eq!(
            drafts[0].r#ref.as_deref(),
            Some(ids[0].to_string().as_str())
        );
    }

    #[test]
    fn a_conversion_ends_with_its_jobs() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let states = |x, y| HashMap::from([(a, x), (b, y)]);
        let both = [a, b];
        use JobState::*;
        assert_eq!(
            conversion_state(&both, &states(Some(Done), Some(Workshop))),
            "converting"
        );
        assert_eq!(
            conversion_state(&both, &states(Some(Done), Some(Done))),
            "returned"
        );
        assert_eq!(
            conversion_state(&both, &states(Some(Done), Some(Failed))),
            "failed"
        );
        assert_eq!(
            conversion_state(&both, &states(Some(Canceled), None)),
            "canceled"
        );
    }

    #[test]
    fn a_new_phone_with_a_taken_name_gets_a_number() {
        let (_dir, store) = store();
        let names = ["11", "22", "33"].map(|n| {
            let hash = key_hash(&n.repeat(16)).unwrap();
            store.device_for(&hash, "iPhone · Safari", 1).unwrap().1
        });
        assert_eq!(
            names,
            ["iPhone · Safari", "iPhone · Safari 2", "iPhone · Safari 3"]
        );
    }

    #[test]
    fn texts_links_and_shared_files_become_events() {
        let t = text_draft("in", "Oi do celular");
        assert_eq!((t.kind, t.direction, t.state), ("text", "in", "sent"));
        assert_eq!(t.title, "Oi do celular");
        let id = Uuid::new_v4();
        let l = link_draft(id, "https://www.youtube.com/watch?v=x", "opened");
        assert_eq!((l.kind, l.direction, l.state), ("link", "in", "opened"));
        assert_eq!(l.id, id.to_string());
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("música.mp3");
        fs::write(&file, b"123").unwrap();
        let g = transfers::Grant::new(&file).unwrap();
        let s = shared_draft(&g);
        assert_eq!((s.kind, s.direction, s.state), ("file", "out", "available"));
        assert_eq!(s.r#ref.as_deref(), Some(g.id.to_string().as_str()));
        assert_eq!((s.title.as_str(), s.size), ("música.mp3", Some(3)));
        assert_eq!(s.id, g.id.to_string());
        assert!(s.path.is_some());
    }
}
