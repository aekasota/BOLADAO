use crate::bins::BinManager;
use crate::classify::MediaMode;
use crate::paths::{app_config_dir, app_local_dir};
use crate::spec::DownloadSpec;
use crate::winproc::{run_hidden_output, ProcessPriority};
use chrono::{DateTime, Utc};
use parking_lot::Mutex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MediaProbeDetails {
    pub container_format: Option<String>,
    pub file_size_bytes: u64,
    #[serde(default)]
    pub sample_hash: Option<String>,
    pub duration_s: Option<f64>,
    pub video_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps: Option<f32>,
    pub audio_codec: Option<String>,
    pub sample_rate_hz: Option<u32>,
    pub bits_per_sample: Option<u32>,
    pub channels: Option<u8>,
    pub overall_bitrate_kbps: Option<u32>,
    pub cover_dimensions: Option<(u32, u32)>,
    pub integrated_lufs: Option<f32>,
    pub lossy_cutoff_note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryEntry {
    pub id: Uuid,
    pub url: String,
    pub dedup_key: String,
    pub platform_id: String,
    pub platform_name: String,
    pub title: String,
    pub channel_or_artist: String,
    pub thumb_url: Option<String>,
    pub is_playlist_origin: bool,
    pub playlist_url: Option<String>,
    pub mode: MediaMode,
    pub format_badge: String,
    pub primary_path: PathBuf,
    pub extra_paths: Vec<PathBuf>,
    #[serde(default)]
    pub extra_hashes: Vec<Option<String>>,
    pub file_exists: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_issue: Option<String>,
    pub waveform_url: Option<String>,
    pub spectrogram_url: Option<String>,
    pub details: MediaProbeDetails,
    pub equivalent_cmd: String,
    pub spec: DownloadSpec,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LibraryQuery {
    pub search: Option<String>,
    pub mode: Option<MediaMode>,
    pub platform_id: Option<String>,
    pub days_back: Option<u32>,
    #[serde(default)]
    pub cursor: Option<(i64, Uuid)>,
}

pub fn waveforms_cache_dir() -> PathBuf {
    let d = app_local_dir().join("cache").join("waveforms");
    let _ = fs::create_dir_all(&d);
    d
}

pub fn spectrograms_cache_dir() -> PathBuf {
    let d = app_local_dir().join("cache").join("spectrograms");
    let _ = fs::create_dir_all(&d);
    d
}

pub struct LibraryStore {
    conn: Mutex<Connection>,
}

impl LibraryStore {
    /// The profile's Library. It opens even over a read-only or damaged database; only an
    /// error building an empty in-memory one fails.
    pub fn open_default() -> Result<Self, String> {
        crate::ipc::startup::prepare_profile();
        let (store, health) = Self::open_degradable(&app_config_dir().join("boladao.db"))?;
        crate::ipc::startup::record_health(crate::ipc::startup::Store::Library, health);
        Ok(store)
    }

    /// Opens even when the file is read-only or damaged: the session then runs on a copy.
    pub fn open_degradable(
        db_path: &Path,
    ) -> Result<(Self, crate::ipc::startup::StoreHealth), String> {
        let (conn, (), health) = crate::ipc::startup::open_store(db_path, Self::init)?;
        Ok((
            Self {
                conn: Mutex::new(conn),
            },
            health,
        ))
    }

    pub fn open_at(db_path: &Path) -> Result<Self, String> {
        let mut conn =
            Connection::open(db_path).map_err(|e| format!("Erro abrindo SQLite: {e}"))?;
        Self::init(&mut conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn init(conn: &mut Connection) -> Result<(), String> {
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             CREATE TABLE IF NOT EXISTS library_items (
                id TEXT PRIMARY KEY,
                created_at_ts INTEGER NOT NULL,
                dedup_key TEXT NOT NULL,
                platform_id TEXT NOT NULL,
                mode TEXT NOT NULL,
                search_blob TEXT NOT NULL,
                payload_json TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_lib_page ON library_items(created_at_ts DESC,id DESC);
             CREATE INDEX IF NOT EXISTS idx_lib_created ON library_items(created_at_ts DESC);
             CREATE INDEX IF NOT EXISTS idx_lib_dedup ON library_items(dedup_key);",
        )
        .map_err(|e| format!("Erro criando tabela library_items: {e}"))?;

        // Keep the original table layout readable by previous versions. The
        // index is derived, transactional and rebuilt only on first use.
        let migration=conn.execute_batch("BEGIN IMMEDIATE;
            CREATE TABLE IF NOT EXISTS app_migrations(name TEXT PRIMARY KEY);
            CREATE VIRTUAL TABLE IF NOT EXISTS library_search USING fts5(content, tokenize='trigram remove_diacritics 1');
            CREATE TRIGGER IF NOT EXISTS library_search_before BEFORE INSERT ON library_items BEGIN
                DELETE FROM library_search WHERE rowid=(SELECT rowid FROM library_items WHERE id=new.id);
            END;
            CREATE TRIGGER IF NOT EXISTS library_search_insert AFTER INSERT ON library_items BEGIN
                INSERT INTO library_search(rowid,content) VALUES(new.rowid,new.search_blob || ' ' ||
                    CASE WHEN json_valid(new.payload_json) THEN coalesce(json_extract(new.payload_json,'$.primary_path'),'') ELSE '' END);
            END;
            CREATE TRIGGER IF NOT EXISTS library_search_update AFTER UPDATE OF search_blob,payload_json ON library_items BEGIN
                DELETE FROM library_search WHERE rowid=old.rowid;
                INSERT INTO library_search(rowid,content) VALUES(new.rowid,new.search_blob || ' ' ||
                    CASE WHEN json_valid(new.payload_json) THEN coalesce(json_extract(new.payload_json,'$.primary_path'),'') ELSE '' END);
            END;
            CREATE TRIGGER IF NOT EXISTS library_search_delete AFTER DELETE ON library_items BEGIN
                DELETE FROM library_search WHERE rowid=old.rowid;
            END;
            INSERT INTO library_search(rowid,content)
                SELECT rowid, search_blob || ' ' || CASE WHEN json_valid(payload_json) THEN coalesce(json_extract(payload_json,'$.primary_path'),'') ELSE '' END
                FROM library_items WHERE NOT EXISTS(SELECT 1 FROM app_migrations WHERE name='library_search_v1');
            INSERT OR IGNORE INTO app_migrations VALUES ('library_search_v1');
            COMMIT;");
        if migration.is_err() {
            let _ = conn.execute_batch("ROLLBACK;");
        }
        Ok(())
    }

    pub fn insert_or_update(&self, entry: &LibraryEntry) -> Result<(), String> {
        Self::write_entry(&self.conn.lock(), entry)
    }

    // Completion uses the queue's transaction on the same database.
    pub(crate) fn write_entry(conn: &Connection, entry: &LibraryEntry) -> Result<(), String> {
        let json = serde_json::to_string(entry).map_err(|e| e.to_string())?;
        let mode_str = match entry.mode {
            MediaMode::Audio => "audio",
            MediaMode::Video => "video",
        };
        let search_blob = format!(
            "{} {} {} {}",
            entry.title.to_lowercase(),
            entry.channel_or_artist.to_lowercase(),
            entry.platform_name.to_lowercase(),
            entry.format_badge.to_lowercase()
        );
        conn.execute(
            "INSERT OR REPLACE INTO library_items
             (id, created_at_ts, dedup_key, platform_id, mode, search_blob, payload_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.id.to_string(),
                entry.created_at.timestamp(),
                entry.dedup_key,
                entry.platform_id,
                mode_str,
                search_blob,
                json
            ],
        )
        .map_err(|e| {
            tr!(
                "Erro ao salvar na Biblioteca: {e}",
                "Error saving to the Library: {e}",
                "Error al guardar en la Biblioteca: {e}"
            )
        })?;
        Ok(())
    }

    // Analysis is optional. A concurrent deletion or relink always wins.
    pub(crate) fn finish_analysis(
        &self,
        mut entry: LibraryEntry,
        details: MediaProbeDetails,
        waveform_url: Option<String>,
    ) -> Result<(), String> {
        let original = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
        // An optional probe racing a move must not erase the identity we published.
        if details.file_size_bytes != entry.details.file_size_bytes
            || details.sample_hash != entry.details.sample_hash
        {
            return Ok(());
        }
        entry.details = details;
        entry.waveform_url = waveform_url;
        let updated = serde_json::to_string(&entry).map_err(|e| e.to_string())?;
        self.conn
            .lock()
            .execute(
                "UPDATE library_items SET payload_json = ?1 WHERE id = ?2 AND payload_json = ?3",
                params![updated, entry.id.to_string(), original],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn has_downloaded_before(&self, key: &str) -> Option<LibraryEntry> {
        self.find_download(key, |_| true)
    }

    pub fn find_download(
        &self,
        key: &str,
        accept: impl Fn(&LibraryEntry) -> bool,
    ) -> Option<LibraryEntry> {
        let conn = self.conn.lock();
        let mut stmt = conn
            .prepare_cached(
                "SELECT payload_json FROM library_items WHERE dedup_key=?1 ORDER BY created_at_ts DESC",
            )
            .ok()?;
        let mut rows = stmt.query([key]).ok()?;
        while let Some(row) = rows.next().ok()? {
            let Ok(mut entry) =
                serde_json::from_str::<LibraryEntry>(&row.get::<_, String>(0).ok()?)
            else {
                continue;
            };
            if accept(&entry) && entry.primary_path.is_file() {
                entry.file_exists = true;
                return Some(entry);
            }
        }
        None
    }

    /// Names of the cached thumbnails, waveforms and spectrograms the Library shows.
    pub(crate) fn media_in_use(&self) -> Vec<String> {
        let conn = self.conn.lock();
        let Ok(mut stmt) = conn.prepare(
            "SELECT json_extract(payload_json,'$.thumb_url'),json_extract(payload_json,'$.waveform_url'),
             json_extract(payload_json,'$.spectrogram_url') FROM library_items WHERE json_valid(payload_json)",
        ) else {
            return Vec::new();
        };
        let rows = stmt.query_map([], |r| {
            Ok([
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ])
        });
        rows.map(|rows| rows.flatten().flatten().flatten().collect())
            .unwrap_or_default()
    }

    pub fn owns_path(&self, path: &Path) -> bool {
        self.conn.lock().query_row("SELECT EXISTS(SELECT 1 FROM library_items WHERE CASE WHEN json_valid(payload_json) THEN json_extract(payload_json,'$.primary_path')=?1 OR EXISTS(SELECT 1 FROM json_each(payload_json,'$.extra_paths') WHERE value=?1) ELSE 0 END)",[path.to_string_lossy().as_ref()],|r|r.get::<_,bool>(0)).unwrap_or(false)
    }
    pub fn get_by_id(&self, id: Uuid) -> Option<LibraryEntry> {
        let conn = self.conn.lock();
        let raw: String = conn
            .query_row(
                "SELECT payload_json FROM library_items WHERE id = ?1",
                params![id.to_string()],
                |r| r.get(0),
            )
            .ok()?;
        let mut entry: LibraryEntry = serde_json::from_str(&raw).ok()?;
        entry.file_exists = entry.primary_path.is_file();
        Some(entry)
    }

    pub fn query(&self, q: &LibraryQuery) -> Result<Vec<LibraryEntry>, String> {
        let needle = q.search.as_deref().unwrap_or("").trim().to_lowercase();
        let mode = q.mode.map(|m| {
            if m == MediaMode::Audio {
                "audio"
            } else {
                "video"
            }
        });
        let platform = q
            .platform_id
            .as_deref()
            .filter(|p| !p.is_empty() && *p != "all");
        let since = q
            .days_back
            .map(|d| Utc::now().timestamp() - i64::from(d) * 86400)
            .unwrap_or(i64::MIN);
        let (ts, id) = q.cursor.unwrap_or((i64::MAX, Uuid::nil()));
        let json = {
            let conn = self.conn.lock();
            let indexed = needle.chars().count() >= 3
                && conn
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name='library_search')",
                        [],
                        |r| r.get::<_, bool>(0),
                    )
                    .unwrap_or(false);
            // Without the index (short terms or a database without it) the text is compared
            // here, folded like the index: no case, no accents, in any alphabet.
            let condition = if indexed {
                "rowid IN (SELECT rowid FROM library_search WHERE library_search MATCH ?6)"
            } else {
                "?6=?6"
            };
            let folded = crate::i18n::fold(&needle);
            let needle = if indexed {
                format!("\"{}\"", needle.replace('"', "\"\""))
            } else {
                needle
            };
            // A broad trigram match otherwise sorts and validates every payload
            // before returning page one. Keep rowid lookups for sparse matches.
            let broad = indexed && conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM library_search WHERE library_search MATCH ?1 LIMIT 1 OFFSET 256)",
                [&needle], |row|row.get::<_,bool>(0)
            ).map_err(|e|e.to_string())?;
            let page_index = if broad { "INDEXED BY idx_lib_page" } else { "" };
            let compare_here = !indexed && !folded.is_empty();
            let limit = if compare_here { "" } else { "LIMIT 100" };
            let mut stmt = conn
                .prepare(&format!(
                    "SELECT payload_json, search_blob, coalesce(json_extract(payload_json,'$.primary_path'),'')
              FROM library_items {page_index} WHERE
              (created_at_ts,id)<(?1,?2) AND created_at_ts>=?3 AND (?4 IS NULL OR mode=?4)
              AND (?5 IS NULL OR platform_id=?5) AND json_valid(payload_json) AND {condition}
              ORDER BY created_at_ts DESC,id DESC {limit}"
                ))
                .map_err(|e| e.to_string())?;
            let mut rows = stmt
                .query(params![ts, id.to_string(), since, mode, platform, needle])
                .map_err(|e| e.to_string())?;
            let mut found = Vec::new();
            while found.len() < 100 {
                let Some(row) = rows.next().map_err(|e| e.to_string())? else {
                    break;
                };
                if compare_here {
                    let blob: String = row.get(1).map_err(|e| e.to_string())?;
                    let path: String = row.get(2).map_err(|e| e.to_string())?;
                    if !crate::i18n::fold(&format!("{blob} {path}")).contains(&folded) {
                        continue;
                    }
                }
                found.push(row.get::<_, String>(0).map_err(|e| e.to_string())?);
            }
            found
        };
        let mut out = Vec::new();
        for r in json {
            let Ok(mut item) = serde_json::from_str::<LibraryEntry>(&r) else {
                continue;
            };
            item.file_issue = match std::fs::metadata(&item.primary_path) {
                Ok(m) if m.is_file() => None,
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Some("denied".into()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let root = item.primary_path.ancestors().last();
                    Some(
                        if root.is_some_and(|r| r.is_absolute() && !r.exists()) {
                            "volume"
                        } else {
                            "missing"
                        }
                        .into(),
                    )
                }
                _ => Some("offline".into()),
            };
            item.file_exists = item.file_issue.is_none();
            out.push(item);
        }
        Ok(out)
    }

    pub fn recover_folder(
        &self,
        id: Uuid,
        folder: PathBuf,
        selection: Option<Vec<Uuid>>,
    ) -> Result<Vec<(Uuid, String)>, String> {
        let first = self.get_by_id(id).ok_or("entry")?;
        if first.file_exists || !folder.is_absolute() || !folder.is_dir() {
            return Err("folder".into());
        }
        let parent = first.primary_path.parent().ok_or("folder")?;
        let candidates: Vec<(String, LibraryEntry)> = {
            let conn = self.conn.lock();
            let mut stmt=conn.prepare("SELECT payload_json FROM library_items WHERE instr(json_extract(payload_json,'$.primary_path'),?1)=1").map_err(|_|"query")?;
            let rows = stmt
                .query_map([parent.to_string_lossy().as_ref()], |row| {
                    row.get::<_, String>(0)
                })
                .map_err(|_| "query")?;
            rows.flatten()
                .filter_map(|raw| {
                    let entry = serde_json::from_str::<LibraryEntry>(&raw).ok()?;
                    if entry.primary_path.parent() != Some(parent)
                        || selection.as_ref().is_some_and(|s| !s.contains(&entry.id))
                    {
                        return None;
                    }
                    Some((raw, entry))
                })
                .take(500)
                .collect()
        };
        let mut matches = Vec::new();
        let mut updates = Vec::new();
        for (raw, mut item) in candidates {
            if item.primary_path.exists() {
                continue;
            }
            let Some(name) = item.primary_path.file_name() else {
                continue;
            };
            let path = folder.join(name);
            if !fs::symlink_metadata(&path)
                .is_ok_and(|m| m.is_file() && m.len() == item.details.file_size_bytes)
            {
                continue;
            }
            // An entry from 1.3.0 (no hash) or a preview (sampled) gets its full SHA-256 here.
            let Some(identity) = verified_identity(
                &path,
                item.details.file_size_bytes,
                item.details.sample_hash.as_deref(),
            ) else {
                continue;
            };
            matches.push((item.id, name.to_string_lossy().into_owned()));
            item.details.sample_hash = Some(identity);
            item.primary_path = path;
            item.file_exists = true;
            relocate_sidecars(&mut item, &folder);
            item.waveform_url = None;
            item.spectrogram_url = None;
            updates.push((raw, item));
        }
        if let Some(ids) = selection {
            if ids.is_empty() || ids.len() != matches.len() {
                return Err("changed".into());
            }
            let mut conn = self.conn.lock();
            let tx = conn.transaction().map_err(|_| "transaction")?;
            for (raw, item) in updates {
                let next = serde_json::to_string(&item).map_err(|_| "entry")?;
                let n = tx
                    .execute(
                        "UPDATE library_items SET payload_json=?1 WHERE id=?2 AND payload_json=?3",
                        params![next, item.id.to_string(), raw],
                    )
                    .map_err(|_| "update")?;
                if n != 1 {
                    return Err("changed".into());
                }
            }
            tx.commit().map_err(|_| "commit")?;
        }
        Ok(matches)
    }
    pub fn delete_entry(&self, id: Uuid, delete_disk_file: bool) -> Result<(), String> {
        if let Some(entry) = self.get_by_id(id) {
            if delete_disk_file {
                let mut verified = Vec::new();
                let changed = || {
                    tr!(
                        "Arquivo alterado ou sem identificação completa. Remova só da Biblioteca.",
                        "File changed or unverified. Remove from Library only.",
                        "Archivo modificado o sin verificar. Quita solo de la Biblioteca."
                    )
                };
                for (i, path) in entry.extra_paths.iter().enumerate() {
                    match (
                        fs::symlink_metadata(path),
                        entry.extra_hashes.get(i).and_then(|h| h.as_deref()),
                    ) {
                        (Err(e), _) if e.kind() == std::io::ErrorKind::NotFound => continue,
                        // 1.3.0 kept no identity for side files: they stay on disk.
                        (Ok(m), None) if m.is_file() => continue,
                        (Ok(m), Some(expected))
                            if m.is_file() && matches_hash(path, Some(expected)) =>
                        {
                            verified.push(path)
                        }
                        _ => return Err(changed()),
                    }
                }
                let primary = &entry.primary_path;
                match fs::symlink_metadata(primary) {
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Ok(m)
                        if m.is_file()
                            && verified_identity(
                                primary,
                                entry.details.file_size_bytes,
                                entry.details.sample_hash.as_deref(),
                            )
                            .is_some() =>
                    {
                        verified.push(primary)
                    }
                    _ => return Err(changed()),
                }
                for path in verified {
                    fs::remove_file(path).map_err(|e| {
                        tr!(
                            "Não foi possível apagar o arquivo. {e}",
                            "Couldn't delete the file. {e}",
                            "No se pudo borrar el archivo. {e}"
                        )
                    })?;
                }
            }
            let _ = fs::remove_file(waveforms_cache_dir().join(format!("{id}.png")));
            let _ = fs::remove_file(spectrograms_cache_dir().join(format!("{id}.png")));
        }
        let conn = self.conn.lock();
        conn.execute(
            "DELETE FROM library_items WHERE id = ?1",
            params![id.to_string()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// Full content identity for publication, relinking and deletion. A file whose size and date
/// did not change since it was read keeps its digest; one written in the last seconds is
/// always read again, since a date that coarse cannot tell two writes apart.
pub fn sample_hash(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::time::{Duration, SystemTime};
    type Seen = std::collections::HashMap<PathBuf, (u64, SystemTime, String)>;
    static SEEN: std::sync::LazyLock<Mutex<Seen>> = std::sync::LazyLock::new(Default::default);
    let file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    let stamp = meta.modified().ok();
    let settled = stamp.filter(|t| {
        SystemTime::now()
            .duration_since(*t)
            .is_ok_and(|age| age > Duration::from_secs(3))
    });
    if let Some(t) = settled {
        if let Some((len, when, digest)) = SEEN.lock().get(path) {
            if *len == meta.len() && *when == t {
                return Some(digest.clone());
            }
        }
    }
    let mut hash = Sha256::new();
    // 1 MiB per read: io::copy alone reads 8 KiB at a time, half the speed on a 2 GiB file.
    let n = std::io::copy(
        &mut std::io::BufReader::with_capacity(1 << 20, file),
        &mut hash,
    )
    .ok()?;
    if n == 0 || n != meta.len() {
        return None;
    }
    let digest = format!("sha256:{}", hex::encode(hash.finalize()));
    if let Some(t) = settled {
        let mut seen = SEEN.lock();
        if seen.len() >= 512 {
            seen.clear();
        }
        seen.insert(path.to_owned(), (n, t, digest.clone()));
    }
    Some(digest)
}

/// The full SHA-256 of `path` once it is proven to be the file the Library recorded.
/// A preview's sampled fingerprint or, from 1.3.0, the recorded size is checked first; only
/// then is the full SHA-256 taken as the file's identity.
pub(crate) fn verified_identity(path: &Path, size: u64, recorded: Option<&str>) -> Option<String> {
    let proven = match recorded {
        Some(key) if key.starts_with("sha256:") => {
            return matches_hash(path, Some(key)).then(|| key.to_owned())
        }
        Some(key) => legacy_sample(path).as_deref() == Some(key),
        None => size > 0 && fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == size),
    };
    proven.then(|| sample_hash(path)).flatten()
}

pub fn matches_hash(path: &Path, expected: Option<&str>) -> bool {
    let Some(key) = expected else { return false };
    let hash = if key.starts_with("sha256:") {
        sample_hash(path)
    } else {
        legacy_sample(path)
    };
    hash.as_deref() == Some(key)
}

pub fn relocate_sidecars(entry: &mut LibraryEntry, folder: &Path) {
    for (path, hash) in entry.extra_paths.iter_mut().zip(&entry.extra_hashes) {
        if path.exists() {
            continue;
        }
        if let Some(name) = path.file_name() {
            let new = folder.join(name);
            if fs::symlink_metadata(&new).is_ok_and(|m| m.is_file())
                && matches_hash(&new, hash.as_deref())
            {
                *path = new;
            }
        }
    }
}

#[cfg(test)]
fn entry_at(path: &Path, title: &str, size: u64, hash: Option<&str>) -> LibraryEntry {
    let mut entry: LibraryEntry = serde_json::from_value(serde_json::json!({
        "id": Uuid::new_v4(), "url": "https://www.youtube.com/watch?v=qa130000001",
        "dedup_key": "youtube:qa130000001", "platform_id": "youtube", "platform_name": "YouTube",
        "title": title, "channel_or_artist": "Canal", "thumb_url": null,
        "is_playlist_origin": false, "playlist_url": null, "mode": MediaMode::Audio,
        "format_badge": "MP3", "primary_path": path, "extra_paths": [], "file_exists": true,
        "waveform_url": null, "spectrogram_url": null, "details": {"file_size_bytes": size},
        "equivalent_cmd": "", "spec": DownloadSpec::default(), "created_at": Utc::now(),
    }))
    .unwrap();
    entry.details.sample_hash = hash.map(str::to_owned);
    entry
}

#[test]
fn an_entry_from_1_3_0_is_deleted_with_its_file_once_verified() {
    let tmp = tempfile::tempdir().unwrap();
    let store = LibraryStore::open_at(&tmp.path().join("boladao.db")).unwrap();
    // 1.3.0 recorded the size, never a hash.
    let file = tmp.path().join("Canção do Exílio.mp3");
    fs::write(&file, vec![7u8; 4096]).unwrap();
    let entry = entry_at(&file, "Canção do Exílio", 4096, None);
    store.insert_or_update(&entry).unwrap();
    store.delete_entry(entry.id, true).unwrap();
    assert!(!file.exists());

    // A file that no longer has the recorded size is not the one the app saved.
    let changed = tmp.path().join("Outra.mp3");
    fs::write(&changed, vec![7u8; 5000]).unwrap();
    let entry = entry_at(&changed, "Outra", 4096, None);
    store.insert_or_update(&entry).unwrap();
    assert!(store.delete_entry(entry.id, true).is_err());
    assert!(changed.exists());
}

#[test]
fn an_entry_from_1_3_0_is_relinked_and_gets_its_full_hash() {
    let tmp = tempfile::tempdir().unwrap();
    let store = LibraryStore::open_at(&tmp.path().join("boladao.db")).unwrap();
    let (old, new) = (tmp.path().join("antes"), tmp.path().join("depois"));
    fs::create_dir_all(&old).unwrap();
    fs::create_dir_all(&new).unwrap();
    fs::write(new.join("Faixa.mp3"), vec![3u8; 2048]).unwrap();
    let entry = entry_at(&old.join("Faixa.mp3"), "Faixa", 2048, None);
    store.insert_or_update(&entry).unwrap();

    let found = store.recover_folder(entry.id, new.clone(), None).unwrap();
    assert_eq!(found.len(), 1);
    store
        .recover_folder(entry.id, new.clone(), Some(vec![entry.id]))
        .unwrap();
    let moved = store.get_by_id(entry.id).unwrap();
    assert_eq!(moved.primary_path, new.join("Faixa.mp3"));
    assert_eq!(
        moved.details.sample_hash,
        sample_hash(&new.join("Faixa.mp3"))
    );
}

#[test]
fn the_full_hash_is_reused_while_size_and_date_hold() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("grande.mkv");
    let yesterday = std::time::SystemTime::now() - std::time::Duration::from_secs(86400);
    let write = |byte: u8, when: std::time::SystemTime| {
        fs::write(&file, vec![byte; 300_000]).unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(when)
            .unwrap();
    };
    write(1, yesterday);
    let first = sample_hash(&file);
    // Same size and date: the earlier result stands.
    write(2, yesterday);
    assert_eq!(sample_hash(&file), first);
    // Another date: read again.
    write(2, yesterday + std::time::Duration::from_secs(5));
    assert_ne!(sample_hash(&file), first);
    // A file written just now is always read in full.
    write(3, std::time::SystemTime::now());
    let fresh = sample_hash(&file);
    write(4, std::time::SystemTime::now());
    assert_ne!(sample_hash(&file), fresh);
}

#[test]
fn search_without_the_index_ignores_accents_and_case() {
    let tmp = tempfile::tempdir().unwrap();
    let store = LibraryStore::open_at(&tmp.path().join("boladao.db")).unwrap();
    // The search also reads the path: synthetic ones keep the temporary folder out of it.
    let accented = entry_at(Path::new(r"C:\Musica\a.mp3"), "Pão Quente", 1, None);
    let folder = entry_at(Path::new(r"C:\ÁUDIO\b.mp3"), "Outro", 1, None);
    for e in [&accented, &folder] {
        store.insert_or_update(e).unwrap();
    }
    let titles = |needle: &str| {
        store
            .query(&LibraryQuery {
                search: Some(needle.into()),
                ..Default::default()
            })
            .unwrap()
            .into_iter()
            .map(|e| e.title)
            .collect::<Vec<_>>()
    };
    // One or two letters skip the trigram index.
    assert_eq!(titles("ao"), ["Pão Quente"]);
    assert_eq!(titles("áu"), ["Outro"]);
    assert_eq!(titles("AU"), ["Outro"]);
}

#[test]
fn edits_between_old_samples_block_removal() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("a");
    let mut data = vec![1u8; 500000];
    fs::write(&file, &data).unwrap();
    let old = legacy_sample(&file);
    let strong = sample_hash(&file);
    data[110000] = 2;
    fs::write(&file, &data).unwrap();
    assert!(matches_hash(&file, old.as_deref()));
    assert!(!matches_hash(&file, strong.as_deref()));
}

// Legacy fingerprints are for read-only matching and never authorize deletion.
fn legacy_sample(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    let mut hash = Sha256::new();
    hash.update(len.to_le_bytes());
    let mut block = vec![0; len.min(65536) as usize];
    let end = len - block.len() as u64;
    for offset in [0, end / 2, end] {
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut block).ok()?;
        hash.update(&block);
        if end == 0 {
            break;
        }
    }
    Some(hex::encode(hash.finalize()))
}

pub async fn analyze_completed_file(
    id: Uuid,
    path: &Path,
    mode: MediaMode,
    bins: &BinManager,
    fingerprint: Option<String>,
) -> (MediaProbeDetails, Option<String>) {
    let mut details = MediaProbeDetails::default();
    if let Ok(meta) = fs::metadata(path) {
        details.file_size_bytes = meta.len();
        details.sample_hash = fingerprint;
    }

    let ffprobe_args = vec![
        OsString::from("-v"),
        OsString::from("quiet"),
        OsString::from("-print_format"),
        OsString::from("json"),
        OsString::from("-show_format"),
        OsString::from("-show_streams"),
        path.as_os_str().to_os_string(),
    ];

    if let Ok((0, stdout, _)) = run_hidden_output(
        &bins.ffprobe_exe(),
        &ffprobe_args,
        ProcessPriority::BelowNormal,
    )
    .await
    {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&stdout) {
            if let Some(fmt) = v.get("format") {
                details.container_format = fmt
                    .get("format_name")
                    .and_then(|s| s.as_str())
                    .map(|s| s.split(',').next().unwrap_or(s).to_string());
                details.duration_s = fmt
                    .get("duration")
                    .and_then(|s| s.as_str())
                    .and_then(|s| s.parse::<f64>().ok());
                details.overall_bitrate_kbps = fmt
                    .get("bit_rate")
                    .and_then(|s| s.as_str())
                    .and_then(|s| s.parse::<u64>().ok())
                    .map(|b| (b / 1000) as u32);
            }
            if let Some(streams) = v.get("streams").and_then(|s| s.as_array()) {
                for st in streams {
                    let ctype = st.get("codec_type").and_then(|s| s.as_str()).unwrap_or("");
                    let cname = st.get("codec_name").and_then(|s| s.as_str()).unwrap_or("");
                    let attached_pic = st
                        .get("disposition")
                        .and_then(|d| d.get("attached_pic"))
                        .and_then(|n| n.as_i64())
                        .unwrap_or(0)
                        == 1;

                    if ctype == "video" && attached_pic {
                        if let (Some(w), Some(h)) = (
                            st.get("width").and_then(|n| n.as_u64()),
                            st.get("height").and_then(|n| n.as_u64()),
                        ) {
                            details.cover_dimensions = Some((w as u32, h as u32));
                        }
                    } else if ctype == "video" && details.video_codec.is_none() {
                        details.video_codec = Some(cname.to_string());
                        details.width = st.get("width").and_then(|n| n.as_u64()).map(|n| n as u32);
                        details.height =
                            st.get("height").and_then(|n| n.as_u64()).map(|n| n as u32);
                        if let Some(fr) = st.get("avg_frame_rate").and_then(|s| s.as_str()) {
                            if let Some((num, den)) = fr.split_once('/') {
                                if let (Ok(n), Ok(d)) = (num.parse::<f32>(), den.parse::<f32>()) {
                                    if d > 0.0 {
                                        details.fps = Some((n / d * 100.0).round() / 100.0);
                                    }
                                }
                            }
                        }
                    } else if ctype == "audio" && details.audio_codec.is_none() {
                        details.audio_codec = Some(cname.to_string());
                        details.sample_rate_hz = st
                            .get("sample_rate")
                            .and_then(|s| s.as_str())
                            .and_then(|s| s.parse::<u32>().ok());
                        details.bits_per_sample = st
                            .get("bits_per_raw_sample")
                            .and_then(|s| s.as_str())
                            .and_then(|s| s.parse::<u32>().ok())
                            .or_else(|| {
                                st.get("bits_per_sample")
                                    .and_then(|n| n.as_u64())
                                    .filter(|&n| n > 0)
                                    .map(|n| n as u32)
                            });
                        details.channels =
                            st.get("channels").and_then(|n| n.as_u64()).map(|n| n as u8);
                    }
                }
            }
        }
    }

    // Measure integrated loudness (LUFS) on up to the first 180s so large files stay responsive
    if details.audio_codec.is_some() {
        let lufs_args = vec![
            OsString::from("-hide_banner"),
            OsString::from("-nostats"),
            OsString::from("-t"),
            OsString::from("180"),
            OsString::from("-i"),
            path.as_os_str().to_os_string(),
            OsString::from("-vn"),
            OsString::from("-af"),
            OsString::from("loudnorm=print_format=json"),
            OsString::from("-f"),
            OsString::from("null"),
            OsString::from("-"),
        ];
        if let Ok((_, _, stderr)) =
            run_hidden_output(&bins.ffmpeg_exe(), &lufs_args, ProcessPriority::Idle).await
        {
            details.integrated_lufs = integrated_lufs(&stderr);
        }
    }

    // Generate transparent 1200x96 waveform PNG for audio entries (`showwavespic`)
    let mut waveform_url = None;
    if mode == MediaMode::Audio && bins.status().capabilities.has_showwavespic {
        let fname = format!("{id}.png");
        let wave_out = waveforms_cache_dir().join(&fname);
        let wave_args = vec![
            OsString::from("-hide_banner"),
            OsString::from("-y"),
            OsString::from("-i"),
            path.as_os_str().to_os_string(),
            OsString::from("-vn"),
            OsString::from("-lavfi"),
            OsString::from("aformat=channel_layouts=mono,showwavespic=s=1200x96:colors=#FA023E"),
            OsString::from("-frames:v"),
            OsString::from("1"),
            wave_out.as_os_str().to_os_string(),
        ];
        if let Ok((0, _, _)) =
            run_hidden_output(&bins.ffmpeg_exe(), &wave_args, ProcessPriority::Idle).await
        {
            if wave_out.is_file() {
                waveform_url = Some(crate::paths::local_media_url("wave", &fname));
            }
        }
    }

    (details, waveform_url)
}

/// Generates an on-demand spectrogram PNG (`showspectrumpic`) AND checks high-frequency energy (>16.5 kHz vs midband)
/// to detect lossy source shelf cuts ("Agudos cortam em ~16 kHz: a fonte tinha perdas").
pub async fn generate_spectrogram_and_cutoff(
    id: Uuid,
    path: &Path,
    bins: &BinManager,
) -> Result<(String, Option<String>), String> {
    if !path.is_file() {
        return Err(tr!(
            "Arquivo não encontrado no disco.",
            "File not found on disk.",
            "Archivo no encontrado en el disco."
        ));
    }
    let fname = format!("{id}.png");
    let spec_out = spectrograms_cache_dir().join(&fname);

    if !spec_out.is_file() {
        let args = vec![
            OsString::from("-hide_banner"),
            OsString::from("-y"),
            OsString::from("-t"),
            OsString::from("180"),
            OsString::from("-i"),
            path.as_os_str().to_os_string(),
            OsString::from("-vn"),
            OsString::from("-lavfi"),
            OsString::from("showspectrumpic=s=1024x360:mode=combined:color=fire:legend=1"),
            OsString::from("-frames:v"),
            OsString::from("1"),
            spec_out.as_os_str().to_os_string(),
        ];
        let (code, _, stderr) =
            run_hidden_output(&bins.ffmpeg_exe(), &args, ProcessPriority::BelowNormal)
                .await
                .map_err(|e| {
                    tr!(
                        "Falha ao gerar o espectrograma: {e}",
                        "Couldn't generate the spectrogram: {e}",
                        "No se pudo generar el espectrograma: {e}"
                    )
                })?;
        if code != 0 || !spec_out.is_file() {
            return Err(tr!(
                "O FFmpeg não conseguiu gerar o espectrograma: {stderr}",
                "FFmpeg couldn't generate the spectrogram: {stderr}",
                "FFmpeg no pudo generar el espectrograma: {stderr}"
            ));
        }
    }

    // Measure RMS dB in midband (2k-10k Hz) vs ultra-high band (>16.5k Hz) via `astats`
    let cutoff_note = detect_16khz_shelf_cutoff(path, bins).await;
    Ok((crate::paths::local_media_url("spec", &fname), cutoff_note))
}

async fn detect_16khz_shelf_cutoff(path: &Path, bins: &BinManager) -> Option<String> {
    let measure_band_rms = |filter: &str| {
        let ff = bins.ffmpeg_exe();
        let p = path.to_path_buf();
        let flt = format!("{filter},astats=metadata=1:reset=0");
        async move {
            let args = vec![
                OsString::from("-hide_banner"),
                OsString::from("-t"),
                OsString::from("45"),
                OsString::from("-i"),
                p.as_os_str().to_os_string(),
                OsString::from("-vn"),
                OsString::from("-af"),
                OsString::from(flt),
                OsString::from("-f"),
                OsString::from("null"),
                OsString::from("-"),
            ];
            let (_, _, stderr) = run_hidden_output(&ff, &args, ProcessPriority::Idle)
                .await
                .ok()?;
            stderr.lines().rev().find_map(|l| {
                if l.contains("RMS level dB:") {
                    let v = l.split("RMS level dB:").nth(1)?.trim();
                    if v == "-inf" {
                        Some(-120.0_f32)
                    } else {
                        v.parse::<f32>().ok()
                    }
                } else {
                    None
                }
            })
        }
    };

    let (mid_rms, high_rms) = tokio::join!(
        measure_band_rms("highpass=f=2000,lowpass=f=10000"),
        measure_band_rms("highpass=f=16800")
    );

    if let (Some(mid), Some(hi)) = (mid_rms, high_rms) {
        // If midband has normal musical energy (> -45 dBFS) and >16.8 kHz drops by > 36 dB (or below -78 dB),
        // there is a clear brickwall lowpass around ~16 kHz typical of 128-160 kbps lossy codecs!
        if mid > -45.0 && (mid - hi > 36.0 || hi < -78.0) {
            return Some(tr!(
                "Agudos cortam em ~16 kHz: a fonte tinha perdas.",
                "Highs cut off at ~16 kHz: the source was lossy.",
                "Los agudos se cortan en ~16 kHz: la fuente tenía pérdidas."
            ));
        }
    }
    None
}

/// Integrated loudness from the JSON block `loudnorm` prints at the end of FFmpeg's stderr.
fn integrated_lufs(stderr: &str) -> Option<f32> {
    let (a, b) = (stderr.rfind('{')?, stderr.rfind('}')?);
    // A `}` after the last `{` is not guaranteed: never slice backwards.
    serde_json::from_str::<serde_json::Value>(stderr.get(a..=b)?)
        .ok()?
        .get("input_i")?
        .as_str()?
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

#[test]
fn loudness_survives_braces_out_of_order() {
    let report = "[Parsed_loudnorm_0 @ 0x1]\n{\n\t\"input_i\" : \"-14.20\",\n\t\"input_tp\" : \"-1.00\"\n}\n";
    assert_eq!(integrated_lufs(report), Some(-14.2));
    // A file name or an FFmpeg message can put a `}` before the last `{`.
    for stderr in [
        "Input #0, from 'faixa}.mp3' {",
        "}{",
        "{\"input_i\":\"inf\"}",
        "",
    ] {
        assert_eq!(integrated_lufs(stderr), None, "{stderr:?}");
    }
}

pub fn clear_previews(id: Uuid) {
    for dir in [waveforms_cache_dir(), spectrograms_cache_dir()] {
        let _ = fs::remove_file(dir.join(format!("{id}.png")));
    }
}

#[test]
fn search_migration_is_repeatable_and_tracks_replacements() {
    let tmp = tempfile::tempdir().unwrap();
    let db = tmp.path().join("library.db");
    let run = |s: &LibraryStore, term: &str| {
        s.conn
            .lock()
            .query_row(
                "SELECT count(*) FROM library_search WHERE library_search MATCH ?1",
                [term],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
    };
    let store = LibraryStore::open_at(&db).unwrap();
    store
        .conn
        .lock()
        .execute_batch(
            "INSERT INTO library_items VALUES ('a',1,'x','local','audio','canção','{}');",
        )
        .unwrap();
    assert_eq!(run(&store, "cancao"), 1);
    drop(store);
    let store = LibraryStore::open_at(&db).unwrap();
    assert_eq!(run(&store, "canç"), 1);
    store
        .conn
        .lock()
        .execute_batch(
            "INSERT OR REPLACE INTO library_items VALUES ('a',2,'x','local','audio','outra','{}');",
        )
        .unwrap();
    assert_eq!(run(&store, "cancao"), 0);
    assert_eq!(run(&store, "outra"), 1);
    store
        .conn
        .lock()
        .execute_batch("DELETE FROM library_items")
        .unwrap();
    assert_eq!(run(&store, "outra"), 0);
}
