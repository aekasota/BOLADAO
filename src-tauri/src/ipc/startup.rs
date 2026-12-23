//! What the app learns while it opens: the version that ran before, whether the profile
//! databases opened normally and the copy of the profile taken before a new version
//! migrates it.

use parking_lot::Mutex;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

/// Version of this build.
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Last version that opened the app. Empty while only the installer has run.
const MARKER: &str = "last-version";
/// Profiles from before the marker existed.
const LEGACY: &str = "1.3.0";
const DB: &str = "boladao.db";
const SETTINGS: &str = "settings.json";
const BACKUPS: &str = "backups";
const KEEP_BACKUPS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppVersions {
    pub current: String,
    /// Version that ran before this one; the same as `current` after a plain restart.
    pub previous: Option<String>,
    pub first_run: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StoreHealth {
    /// Read and saved normally.
    Ok,
    /// Read, but nothing changed in this session is saved.
    ReadOnly,
    /// Could not be read: the session starts empty and nothing is saved.
    Unavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StartupStatus {
    pub queue: StoreHealth,
    pub library: StoreHealth,
    /// Newest copy of the profile in `backups/`, if any.
    pub backup: Option<String>,
}

#[derive(Debug, Clone, Copy)]
pub enum Store {
    Queue,
    Library,
}

static HEALTH: Mutex<[StoreHealth; 2]> = Mutex::new([StoreHealth::Ok; 2]);
static VERSIONS: OnceLock<AppVersions> = OnceLock::new();
static PREPARED: OnceLock<()> = OnceLock::new();

/// Versions of this session.
#[tauri::command]
pub fn app_versions() -> AppVersions {
    versions().clone()
}

/// Whether the queue and the Library opened normally.
#[tauri::command]
pub fn startup_status() -> StartupStatus {
    status()
}

/// Versions of this session, read once, before anything writes the profile.
pub fn versions() -> &'static AppVersions {
    VERSIONS.get_or_init(|| detect_versions(&crate::paths::app_config_dir(), CURRENT))
}

/// Which version ran before in the profile `dir`. Without a marker, a profile that already has
/// data comes from 1.3.0, the last version without one.
pub fn detect_versions(dir: &Path, current: &str) -> AppVersions {
    let previous = match fs::read_to_string(dir.join(MARKER)) {
        Ok(raw) if raw.trim().is_empty() => None,
        Ok(raw) if is_version(raw.trim()) => Some(raw.trim().to_owned()),
        _ => (dir.join(DB).exists() || dir.join(SETTINGS).exists()).then(|| LEGACY.to_owned()),
    };
    AppVersions {
        current: current.to_owned(),
        first_run: previous.is_none(),
        previous,
    }
}

fn is_version(raw: &str) -> bool {
    raw.len() <= 32
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+'))
}

/// The installer creates the profile before the app first runs; an empty marker keeps that
/// first run a first run. A profile that already has a database is never marked.
pub fn mark_fresh_profile(dir: &Path) {
    if !dir.join(MARKER).exists() && !dir.join(DB).exists() {
        let _ = crate::paths::replace_file(&dir.join(MARKER), b"");
    }
}

/// Records `version` as the last one that opened the profile `dir`.
pub fn record_version(dir: &Path, version: &str) -> io::Result<()> {
    crate::paths::replace_file(&dir.join(MARKER), version.as_bytes())
}

/// Runs once per process, before the first database opens: a new version copies the profile
/// before its migrations touch it. A failed copy is logged and the app goes on.
pub fn prepare_profile() {
    PREPARED.get_or_init(|| {
        let v = versions();
        if v.previous.as_deref().is_some_and(|p| p != v.current) {
            let stamp = chrono::Local::now().format("%Y%m%dT%H%M%S").to_string();
            if let Err(e) = backup_profile(&crate::paths::app_config_dir(), &v.current, &stamp) {
                eprintln!("[boladao] Cópia do perfil antes de atualizar: {e}");
            }
        }
    });
}

/// Copies `boladao.db` and `settings.json` of the profile `dir` to
/// `backups/pre-<version>-<stamp>/` and keeps the three newest copies. The database goes through
/// `VACUUM INTO`, a consistent snapshot that includes what is still in the WAL; one SQLite cannot
/// read is copied byte for byte, for repair.
pub fn backup_profile(dir: &Path, version: &str, stamp: &str) -> Result<PathBuf, String> {
    let root = dir.join(BACKUPS);
    // The first complete copy of this version is the one from before its migrations (F10-6):
    // interrupted or degraded openings never push it out with copies of a migrated profile.
    let prefix = format!("pre-{version}-");
    // Oldest first (W3-m6): the first complete copy is the one from before the migration.
    if let Some((_, done)) = backups_newest_first(&root)
        .into_iter()
        .rev()
        .find(|(_, p)| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
                && (p.join(DB).is_file() || !dir.join(DB).exists())
        })
    {
        return Ok(done);
    }
    // Written aside and renamed when complete (F10-7): a failed copy never looks like one.
    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with(".tmp-pre-") {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    let name = format!("pre-{version}-{stamp}");
    let dest = root.join(&name);
    let work = root.join(format!(".tmp-{name}"));
    let copied = copy_profile(dir, &work);
    let finished = copied.and_then(|_| fs::rename(&work, &dest).map_err(|e| e.to_string()));
    if let Err(e) = finished {
        let _ = fs::remove_dir_all(&work);
        return Err(e);
    }
    for (_, old) in backups_newest_first(&root).into_iter().skip(KEEP_BACKUPS) {
        let _ = fs::remove_dir_all(old);
    }
    Ok(dest)
}

/// The database goes as its file plus its WAL: this runs before any connection of this process
/// opens it, and the single instance keeps another Boladão out, so the pair is consistent and
/// SQLite replays the WAL when the copy opens. That takes ~45 ms for 88.5 MB where `VACUUM INTO`
/// took about a second before the window. The index file
/// (`-shm`) is rebuilt from the WAL and is not copied; a damaged database goes byte for byte too.
fn copy_profile(dir: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for suffix in ["", "-wal"] {
        let name = format!("{DB}{suffix}");
        if dir.join(&name).exists() {
            fs::copy(dir.join(&name), dest.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    if dir.join(SETTINGS).exists() {
        fs::copy(dir.join(SETTINGS), dest.join(SETTINGS)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Newest copy of the profile `dir`.
pub fn latest_backup(dir: &Path) -> Option<PathBuf> {
    backups_newest_first(&dir.join(BACKUPS))
        .into_iter()
        .next()
        .map(|(_, path)| path)
}

/// Folders this module created (`pre-<version>-<YYYYMMDDTHHMMSS>`), newest first. Anything else
/// in `backups/` is left alone.
fn backups_newest_first(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (_, stamp) = name.strip_prefix("pre-")?.rsplit_once('-')?;
            let valid = stamp.len() == 15
                && stamp.bytes().enumerate().all(|(i, b)| {
                    if i == 8 {
                        b == b'T'
                    } else {
                        b.is_ascii_digit()
                    }
                });
            valid.then(|| (stamp.to_owned(), e.path()))
        })
        .collect();
    found.sort_by(|a, b| b.cmp(a));
    found
}

fn read_only() -> OpenFlags {
    OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX
}

/// The address of a database on a disk that takes nothing new (mounted read-only, or full to
/// the last byte), after `error`: SQLite has nowhere to put the journal's index there and
/// refuses even to read, unless told that the file cannot change. Only without a pending
/// journal, when the file alone is whole. A file another program holds gives other errors.
fn frozen(path: &Path, error: &rusqlite::Error) -> Option<String> {
    use rusqlite::ErrorCode::{CannotOpen, ReadOnly, SystemIoFailure};
    let mut journal = path.as_os_str().to_owned();
    journal.push("-wal");
    let refused = matches!(
        error.sqlite_error_code(),
        Some(CannotOpen | ReadOnly | SystemIoFailure)
    );
    if !refused || fs::metadata(journal).is_ok_and(|m| m.len() > 0) {
        return None;
    }
    let mut uri = url::Url::from_file_path(path).ok()?;
    uri.set_query(Some("immutable=1"));
    Some(uri.into())
}

/// The in-memory copy of a profile database for a degraded session. Stores that open the same
/// file share it, so what the queue records in the Library stays visible to the Library.
struct SessionCopy {
    path: PathBuf,
    uri: String,
    health: StoreHealth,
    /// An in-memory database lives while a connection holds it.
    _keep: Connection,
}

static COPIES: Mutex<Vec<SessionCopy>> = Mutex::new(Vec::new());
static NEXT_COPY: AtomicUsize = AtomicUsize::new(0);

/// Opens the profile database at `path` and runs `init` (schema, migrations, first reads) on it.
/// A file SQLite cannot write (read-only, disk full) is copied into memory and the session runs
/// on the copy; one it cannot read gives an empty session database. The app always opens, says
/// what happened and never changes the file in those cases.
pub fn open_store<T>(
    path: &Path,
    mut init: impl FnMut(&mut Connection) -> Result<T, String>,
) -> Result<(Connection, T, StoreHealth), String> {
    let normal = Connection::open(path)
        .map_err(|e| e.to_string())
        .and_then(|mut conn| {
            // A file another program holds is known in two seconds instead of after every
            // statement of the schema times out; a lock shorter than that is still waited for.
            conn.busy_timeout(Duration::from_secs(2))
                .and_then(|_| conn.query_row("PRAGMA schema_version", [], |r| r.get::<_, i64>(0)))
                .map_err(|e| e.to_string())?;
            let value = init(&mut conn)?;
            probe_write(&conn).map_err(|e| e.to_string())?;
            Ok((conn, value))
        });
    let reason = match normal {
        Ok((conn, value)) => return Ok((conn, value, StoreHealth::Ok)),
        Err(reason) => reason,
    };
    eprintln!("[boladao] Banco do perfil sem gravação ({reason}); esta sessão usa uma cópia.");
    if let Some((uri, health)) = session_copy(path) {
        if let Ok(mut conn) = Connection::open_with_flags(&uri, OpenFlags::default()) {
            if let Ok(value) = init(&mut conn) {
                return Ok((conn, value, health));
            }
        }
    }
    let mut conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
    let value = init(&mut conn)?;
    Ok((conn, value, StoreHealth::Unavailable))
}

/// Rewrites the header's user version with its own value: a real write, refused on a read-only
/// file and on a full disk, that changes nothing.
fn probe_write(conn: &Connection) -> rusqlite::Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    conn.execute_batch(&format!("PRAGMA user_version = {version}"))
}

fn session_copy(path: &Path) -> Option<(String, StoreHealth)> {
    let mut copies = COPIES.lock();
    if let Some(copy) = copies.iter().find(|c| c.path == path) {
        return Some((copy.uri.clone(), copy.health));
    }
    let empty = || {
        let n = NEXT_COPY.fetch_add(1, Ordering::Relaxed);
        let uri = format!("file:/boladao-sessao-{n}?vfs=memdb");
        Connection::open_with_flags(&uri, OpenFlags::default())
            .ok()
            .map(|keep| (uri, keep))
    };
    let copied = empty().filter(|(uri, _)| {
        let copy = |src: Connection| {
            // A best-effort copy: a lock held now is not gone in a few seconds.
            src.busy_timeout(Duration::from_millis(500))?;
            src.execute("VACUUM INTO ?1", [uri.as_str()])
        };
        match Connection::open_with_flags(path, read_only()).and_then(copy) {
            Ok(_) => true,
            Err(e) => frozen(path, &e).is_some_and(|file| {
                Connection::open_with_flags(file, read_only())
                    .and_then(copy)
                    .is_ok()
            }),
        }
    });
    let (uri, keep, health) = match copied {
        Some((uri, keep)) => (uri, keep, StoreHealth::ReadOnly),
        None => {
            let (uri, keep) = empty()?;
            (uri, keep, StoreHealth::Unavailable)
        }
    };
    copies.push(SessionCopy {
        path: path.to_owned(),
        uri: uri.clone(),
        health,
        _keep: keep,
    });
    Some((uri, health))
}

/// Remembers how `store` opened, for the interface's warning.
pub fn record_health(store: Store, health: StoreHealth) {
    HEALTH.lock()[store as usize] = health;
}

pub fn status() -> StartupStatus {
    let [queue, library] = *HEALTH.lock();
    StartupStatus {
        queue,
        library,
        backup: latest_backup(&crate::paths::app_config_dir())
            .map(|p| p.to_string_lossy().into_owned()),
    }
}

/// Startup status for the diagnostic report: no paths.
pub fn diagnostic() -> serde_json::Value {
    let [queue, library] = *HEALTH.lock();
    serde_json::json!({
        "queue": queue,
        "library": library,
        "backup": latest_backup(&crate::paths::app_config_dir()).is_some(),
        "previous": versions().previous,
    })
}

/// Records this version once both databases opened normally. After a degraded start the marker
/// stays, so the next start copies the profile again before migrating it.
pub fn finish() {
    let healthy = HEALTH.lock().iter().all(|h| *h == StoreHealth::Ok);
    if healthy && versions().previous.as_deref() != Some(CURRENT) {
        if let Err(e) = record_version(&crate::paths::app_config_dir(), CURRENT) {
            eprintln!("[boladao] Versão não registrada: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn table_rows(conn: &Connection) -> i64 {
        conn.query_row("SELECT count(*) FROM t", [], |r| r.get(0))
            .unwrap()
    }

    fn init_table(conn: &mut Connection) -> Result<i64, String> {
        conn.execute_batch("CREATE TABLE IF NOT EXISTS t(x); CREATE TABLE IF NOT EXISTS u(y);")
            .map_err(|e| e.to_string())?;
        Ok(table_rows(conn))
    }

    fn saved_db(dir: &Path, rows: i64) -> PathBuf {
        let path = dir.join("boladao.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t(x); CREATE TABLE u(y);")
            .unwrap();
        for i in 0..rows {
            conn.execute("INSERT INTO t VALUES(?1)", [i]).unwrap();
        }
        path
    }

    fn set_read_only(path: &Path, on: bool) {
        let mut perm = fs::metadata(path).unwrap().permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(on);
        fs::set_permissions(path, perm).unwrap();
    }

    #[test]
    fn a_new_profile_is_a_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let v = detect_versions(dir.path(), "2.0.0");
        assert_eq!(
            v,
            AppVersions {
                current: "2.0.0".into(),
                previous: None,
                first_run: true
            }
        );
    }

    #[test]
    fn a_profile_without_the_marker_comes_from_1_3_0() {
        for file in ["settings.json", "boladao.db"] {
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join(file), b"{}").unwrap();
            let v = detect_versions(dir.path(), "2.0.0");
            assert_eq!(v.previous.as_deref(), Some("1.3.0"), "{file}");
            assert!(!v.first_run);
        }
    }

    #[test]
    fn the_marker_tells_the_previous_version() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), b"{}").unwrap();
        record_version(dir.path(), "2.0.0").unwrap();
        let v = detect_versions(dir.path(), "2.0.1");
        assert_eq!(v.previous.as_deref(), Some("2.0.0"));
        assert!(!v.first_run);
        // Junk in the marker is ignored, never shown as a version.
        fs::write(dir.path().join("last-version"), "<script>\n").unwrap();
        assert_eq!(
            detect_versions(dir.path(), "2.0.1").previous.as_deref(),
            Some("1.3.0")
        );
    }

    #[test]
    fn a_profile_the_installer_created_is_still_a_first_run() {
        let dir = tempfile::tempdir().unwrap();
        mark_fresh_profile(dir.path());
        fs::write(dir.path().join("settings.json"), b"{}").unwrap();
        fs::write(dir.path().join("boladao.db"), b"").unwrap();
        let v = detect_versions(dir.path(), "2.0.0");
        assert_eq!(v.previous, None);
        assert!(v.first_run);

        // An existing database is never taken for a new profile.
        let old = tempfile::tempdir().unwrap();
        fs::write(old.path().join("boladao.db"), b"").unwrap();
        mark_fresh_profile(old.path());
        assert_eq!(
            detect_versions(old.path(), "2.0.0").previous.as_deref(),
            Some("1.3.0")
        );
    }

    #[test]
    fn backup_copies_the_database_and_settings_before_a_migration() {
        let dir = tempfile::tempdir().unwrap();
        let db = saved_db(dir.path(), 3);
        // Open while the copy is taken, as the WAL keeps rows outside the main file.
        let live = Connection::open(&db).unwrap();
        live.execute("INSERT INTO t VALUES(99)", []).unwrap();
        fs::write(dir.path().join("settings.json"), b"{\"theme\":\"papel\"}").unwrap();

        let dest = backup_profile(dir.path(), "2.0.0", "20261221T120000").unwrap();
        assert_eq!(
            dest,
            dir.path().join("backups").join("pre-2.0.0-20261221T120000")
        );
        let copy = Connection::open(dest.join("boladao.db")).unwrap();
        assert_eq!(table_rows(&copy), 4);
        assert_eq!(
            fs::read(dest.join("settings.json")).unwrap(),
            b"{\"theme\":\"papel\"}"
        );
        assert_eq!(latest_backup(dir.path()), Some(dest));
    }

    #[test]
    fn backup_keeps_the_three_most_recent_copies() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("settings.json"), b"{}").unwrap();
        let backups = dir.path().join("backups");
        fs::create_dir_all(backups.join("notas")).unwrap();
        for (version, stamp) in [
            ("1.9.0", "20251101T080000"),
            ("2.0.0", "20261221T120000"),
            ("2.0.1", "20261224T090000"),
            ("2.10.0", "20270301T100000"),
        ] {
            backup_profile(dir.path(), version, stamp).unwrap();
        }
        let mut left: Vec<String> = fs::read_dir(&backups)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "notas",
                "pre-2.0.0-20261221T120000",
                "pre-2.0.1-20261224T090000",
                "pre-2.10.0-20270301T100000"
            ]
        );
        assert_eq!(
            latest_backup(dir.path()),
            Some(backups.join("pre-2.10.0-20270301T100000"))
        );
    }

    /// As on a disk the system remounted read-only: not only the file, the folder too.
    #[cfg(unix)]
    #[test]
    fn a_profile_in_a_read_only_folder_is_read_instead_of_opening_empty() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("perfil 100% #1");
        fs::create_dir(&dir).unwrap();
        let path = saved_db(&dir, 5);
        set_read_only(&dir, true);
        let writable = fs::File::create(dir.join("x")).is_ok();
        let opened = open_store(&path, init_table);
        set_read_only(&dir, false);
        // Root writes anywhere, whatever the permissions: nothing to see then.
        if !writable {
            let (_, rows, health) = opened.unwrap();
            assert_eq!((rows, health), (5, StoreHealth::ReadOnly));
        }
    }

    /// Run by hand: `BOLADAO_SMALL_DISK=<folder of an empty disk of a few MB> cargo test --lib
    /// -- --ignored full_disk`. The test fills the disk and empties it again.
    #[test]
    #[ignore = "needs a small disk mounted at BOLADAO_SMALL_DISK"]
    fn a_profile_on_a_full_disk_is_read_instead_of_opening_empty() {
        use std::io::Write;
        let disk = std::env::var_os("BOLADAO_SMALL_DISK").expect("BOLADAO_SMALL_DISK");
        let dir = tempfile::tempdir_in(disk).unwrap();
        let path = saved_db(dir.path(), 5);
        let before = fs::read(&path).unwrap();
        let fill = dir.path().join("fill");
        let mut file = fs::File::create(&fill).unwrap();
        for size in [65536, 4096, 1] {
            while file.write_all(&vec![0u8; size]).is_ok() {}
        }
        drop(file);
        let opened = open_store(&path, init_table);
        assert_eq!(fs::read(&path).unwrap(), before);
        fs::remove_file(fill).unwrap();
        let (_, rows, health) = opened.unwrap();
        assert_eq!((rows, health), (5, StoreHealth::ReadOnly));
    }

    #[cfg(windows)]
    #[test]
    fn a_copy_that_fails_leaves_no_folder_behind() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let db = saved_db(dir.path(), 1);
        fs::write(dir.path().join("settings.json"), b"{}").unwrap();
        let good = backup_profile(dir.path(), "2.0.0", "20261222T090000").unwrap();
        // The next version cannot read the database at all (held without sharing).
        let lock = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&db)
            .unwrap();
        for stamp in ["20261223T091000", "20261223T092000", "20261223T093000"] {
            assert!(backup_profile(dir.path(), "2.0.1", stamp).is_err());
        }
        drop(lock);
        assert_eq!(latest_backup(dir.path()), Some(good.clone()));
        let names: Vec<String> = fs::read_dir(dir.path().join("backups"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["pre-2.0.0-20261222T090000"], "{names:?}");
    }

    #[test]
    fn the_copy_reused_is_the_oldest_of_the_version() {
        let dir = tempfile::tempdir().unwrap();
        saved_db(dir.path(), 1);
        // Two complete copies of 2.0.0, as an older build could leave.
        let root = dir.path().join("backups");
        for stamp in ["20261222T090000", "20261222T100000"] {
            let copy = root.join(format!("pre-2.0.0-{stamp}"));
            fs::create_dir_all(&copy).unwrap();
            fs::copy(dir.path().join("boladao.db"), copy.join("boladao.db")).unwrap();
        }
        assert_eq!(
            backup_profile(dir.path(), "2.0.0", "20261222T110000").unwrap(),
            root.join("pre-2.0.0-20261222T090000"),
            "the copy from before the migration"
        );
    }

    #[test]
    fn the_first_complete_copy_of_a_version_is_kept_through_later_openings() {
        let dir = tempfile::tempdir().unwrap();
        saved_db(dir.path(), 2);
        let first = backup_profile(dir.path(), "2.0.0", "20261222T090000").unwrap();
        for stamp in ["20261222T100000", "20261222T110000", "20261222T120000"] {
            assert_eq!(backup_profile(dir.path(), "2.0.0", stamp).unwrap(), first);
        }
        assert!(first.join("boladao.db").is_file());
    }

    #[test]
    fn backup_of_a_database_sqlite_cannot_read_keeps_its_bytes() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("boladao.db"), b"not a database").unwrap();
        let dest = backup_profile(dir.path(), "2.0.0", "20261221T120000").unwrap();
        assert_eq!(
            fs::read(dest.join("boladao.db")).unwrap(),
            b"not a database"
        );
    }

    #[test]
    fn a_healthy_database_opens_normally() {
        let dir = tempfile::tempdir().unwrap();
        let db = saved_db(dir.path(), 2);
        let (conn, rows, health) = open_store(&db, init_table).unwrap();
        assert_eq!((rows, health), (2, StoreHealth::Ok));
        conn.execute("INSERT INTO t VALUES(5)", []).unwrap();
        drop(conn);
        assert_eq!(table_rows(&Connection::open(&db).unwrap()), 3);
    }

    #[test]
    fn a_read_only_database_opens_from_a_private_copy() {
        let dir = tempfile::tempdir().unwrap();
        let db = saved_db(dir.path(), 2);
        let before = fs::read(&db).unwrap();
        set_read_only(&db, true);

        let (conn, rows, health) = open_store(&db, init_table).unwrap();
        assert_eq!((rows, health), (2, StoreHealth::ReadOnly));
        // The session keeps working; a second store on the same file shares the copy.
        conn.execute("INSERT INTO t VALUES(7)", []).unwrap();
        let (other, rows, health) = open_store(&db, init_table).unwrap();
        assert_eq!((rows, health), (3, StoreHealth::ReadOnly));
        drop((conn, other));

        set_read_only(&db, false);
        assert_eq!(fs::read(&db).unwrap(), before);
    }

    #[test]
    fn a_corrupt_database_opens_empty_and_stays_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("boladao.db");
        let garbage =
            b"SQLite? no: just garbage bytes, a truncated copy or a sync conflict".repeat(20);
        fs::write(&db, &garbage).unwrap();

        let (conn, rows, health) = open_store(&db, init_table).unwrap();
        assert_eq!((rows, health), (0, StoreHealth::Unavailable));
        conn.execute("INSERT INTO t VALUES(1)", []).unwrap();
        drop(conn);
        assert_eq!(fs::read(&db).unwrap(), garbage);
    }

    #[test]
    fn the_status_speaks_the_contract() {
        let status = StartupStatus {
            queue: StoreHealth::ReadOnly,
            library: StoreHealth::Unavailable,
            backup: None,
        };
        assert_eq!(
            serde_json::to_value(status).unwrap(),
            serde_json::json!({"queue":"read_only","library":"unavailable","backup":null})
        );
        assert_eq!(
            serde_json::to_value(StoreHealth::Ok).unwrap(),
            serde_json::json!("ok")
        );
    }
}
