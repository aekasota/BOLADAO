use super::*;
use axum::{
    body::Body,
    http::{header::*, HeaderMap, Method},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use std::{fs, path::Path, time::SystemTime};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    sync::OwnedSemaphorePermit,
};
use tokio_util::io::ReaderStream;

#[derive(Clone)]
pub(super) struct Grant {
    pub id: Uuid,
    pub(super) path: PathBuf,
    pub(super) size: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(unix)]
    inode: (u64, u64),
}
pub fn is_media(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    "mp4 m4v mov mkv webm avi mpg mpeg ts m2ts flv ogg oga ogv mka m4a mp3 flac opus wav aif aiff aac alac wma weba gif png jpg jpeg webp srt vtt ass lrc".split_whitespace().any(|e|e==ext)
}
impl Grant {
    pub fn new(path: &Path) -> Option<Self> {
        if !is_media(path) {
            return None;
        }
        Self::transport(path)
    }
    pub(super) fn transport(path: &Path) -> Option<Self> {
        if path
            .components()
            .any(|c| c.as_os_str() == crate::paths::TEMP_SUBDIR_NAME)
        {
            return None;
        }
        if !fs::symlink_metadata(path).ok()?.is_file() {
            return None;
        }
        let path = fs::canonicalize(path).ok()?;
        let m = fs::metadata(&path).ok()?;
        if !m.is_file() || m.len() == 0 {
            return None;
        }
        Some(Self {
            id: Uuid::new_v4(),
            path,
            size: m.len(),
            modified: m.modified().ok()?,
            created: m.created().ok(),
            #[cfg(unix)]
            inode: {
                use std::os::unix::fs::MetadataExt;
                (m.dev(), m.ino())
            },
        })
    }
    pub(super) fn valid(&self, m: &fs::Metadata) -> bool {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if self.inode != (m.dev(), m.ino()) {
                return false;
            }
        }
        m.is_file()
            && m.len() == self.size
            && m.modified().ok() == Some(self.modified)
            && m.created().ok() == self.created
    }
    pub fn same(&self, other: &Self) -> bool {
        self.path == other.path && self.modified == other.modified && self.size == other.size
    }
    pub(super) fn name(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    pub fn info(&self) -> Value {
        json!({"id":self.id,"name":self.name(),"size":self.size})
    }
}
pub(super) struct Activity {
    pub device: Uuid,
    id: Uuid,
    /// The shared file being sent, so the conversation can match it (its `ref`).
    file: Uuid,
    path: PathBuf,
    start: Instant,
    sent: u64,
    total: u64,
    pub cancel: CancellationToken,
}
impl Activity {
    /// `device` is the session that receives: the desktop matches each transfer to its
    /// phone, and a session only counts its own transfers.
    pub fn info(&self) -> Value {
        json!({"id":self.id,"device":self.device,"file":self.file,"sent":self.sent,"total":self.total,"speed":(self.sent as f64/self.start.elapsed().as_secs_f64().max(0.1)) as u64})
    }
}
struct Lease(Arc<Server>, Uuid);
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.active.lock().remove(&self.1);
        self.0.update()
    }
}
/// The slots of one transfer to a phone, given back together on drop.
pub(super) struct Slots {
    _own: OwnedSemaphorePermit,
    _all: OwnedSemaphorePermit,
}
/// Three transfers per phone and twelve in all: the shares of every phone fit in the
/// total, so no phone ever goes without a slot because of the others (invariant 9), and
/// no answer depends on how many others are connected (M2). One in all in Game Mode. The
/// phone's slot is taken first, then the shared one, without waiting, and a refusal gives
/// back what it took. In Game Mode the check comes after taking: two requests at the same
/// moment can never both count as the only one. The page retries `game_mode` by itself
/// every few seconds, so a waiting file continues when the game closes.
pub(super) fn admit(
    game_mode: bool,
    own: &Arc<Semaphore>,
    all: &Arc<Semaphore>,
) -> Result<Slots, ApiError> {
    let refused = if game_mode {
        ApiError::GameMode
    } else {
        ApiError::Busy
    };
    let mine = own.clone().try_acquire_owned().map_err(|_| refused)?;
    let shared = all.clone().try_acquire_owned().map_err(|_| refused)?;
    if game_mode && all.available_permits() + 1 < TRANSFERS {
        return Err(ApiError::GameMode);
    }
    Ok(Slots {
        _own: mine,
        _all: shared,
    })
}
/// A file this phone may download: one shared with it, or its preview of the last ten
/// minutes (`true`), as of `now`. An id of another phone answers exactly as a random one.
fn granted(session: &Session, id: Uuid, now: Instant) -> Option<(&Grant, bool)> {
    if let Some(g) = session.files.iter().find(|g| g.id == id) {
        return Some((g, false));
    }
    session
        .sample
        .as_ref()
        .filter(|(t, g)| now.saturating_duration_since(*t).as_secs() < 600 && g.id == id)
        .map(|(_, g)| (g, true))
}
/// The type of a cached image, read from its first bytes: thumbnails arrive as JPEG,
/// PNG, WebP, GIF or AVIF whatever their name. Anything else is not served.
pub fn image_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => Some("image/png"),
        [0xff, 0xd8, 0xff, ..] => Some("image/jpeg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => Some("image/gif"),
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f' | b's', ..] => {
            Some("image/avif")
        }
        _ => None,
    }
}
pub(crate) fn range(value: &str, n: u64) -> Option<(u64, u64)> {
    let (a, b) = value.strip_prefix("bytes=")?.split_once('-')?;
    let end = n.checked_sub(1)?;
    if a.is_empty() {
        let len = b.parse::<u64>().ok()?;
        return (len > 0).then_some((n.saturating_sub(len), end));
    }
    let start = a.parse::<u64>().ok()?;
    let stop = if b.is_empty() {
        end
    } else {
        b.parse::<u64>().ok()?.min(end)
    };
    (start <= stop).then_some((start, stop))
}
pub(super) async fn send(
    s: Arc<Server>,
    device: Uuid,
    id: Uuid,
    h: HeaderMap,
    method: Method,
) -> Result<Response, ApiError> {
    let (g, cancel, sample, own) = {
        let a = s.access.lock();
        let session = a.session(device).ok_or(ApiError::SessionExpired)?;
        let (g, sample) = granted(session, id, Instant::now()).ok_or(ApiError::Invalid)?;
        (
            g.clone(),
            session.cancel.child_token(),
            sample,
            session.transfers.clone(),
        )
    };
    let game_mode = s.app.state::<AppState>().gamemode.status().active;
    let slots = admit(game_mode, &own, &s.transfers)?;
    // The shared file changed or left the disk on the PC.
    let gone = ApiError::Invalid;
    let mut file = tokio::fs::File::open(&g.path).await.map_err(|_| gone)?;
    if !g.valid(&file.metadata().await.map_err(|_| gone)?)
        || tokio::fs::canonicalize(&g.path).await.map_err(|_| gone)? != g.path
    {
        return Err(gone);
    }
    let tag = format!("\"{id}\"");
    let partial = h
        .get(RANGE)
        .filter(|_| method == Method::GET && h.get(IF_RANGE).is_none_or(|v| v == tag.as_str()));
    let mut response = Response::builder()
        .header(ACCEPT_RANGES, "bytes")
        .header(ETAG, tag);
    let mut length = g.size;
    if let Some(value) = partial {
        let Some((a, b)) = range(value.to_str().unwrap_or(""), g.size) else {
            return Ok((
                StatusCode::RANGE_NOT_SATISFIABLE,
                [(CONTENT_RANGE, format!("bytes */{}", g.size))],
            )
                .into_response());
        };
        file.seek(std::io::SeekFrom::Start(a))
            .await
            .map_err(|_| gone)?;
        length = b - a + 1;
        response = response
            .status(206)
            .header(CONTENT_RANGE, format!("bytes {a}-{b}/{}", g.size));
    }
    let name = g.name();
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._- ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded = url::form_urlencoded::byte_serialize(name.as_bytes())
        .collect::<String>()
        .replace('+', "%20");
    response = response
        .header(CONTENT_LENGTH, length)
        .header(
            CONTENT_TYPE,
            if !sample {
                "application/octet-stream"
            } else if name.ends_with(".m4a") {
                "audio/mp4"
            } else {
                "video/mp4"
            },
        )
        .header(
            CONTENT_DISPOSITION,
            if sample {
                "inline".into()
            } else {
                format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")
            },
        );
    if method == Method::HEAD {
        return response.body(Body::empty()).map_err(|_| gone);
    }
    let key = Uuid::new_v4();
    s.active.lock().insert(
        key,
        Activity {
            device,
            id: key,
            file: g.id,
            path: g.path,
            start: Instant::now(),
            sent: 0,
            total: length,
            cancel: cancel.clone(),
        },
    );
    s.update();
    let lease = Lease(s.clone(), key);
    let mut reader = ReaderStream::with_capacity(file.take(length), 128 * 1024);
    let stream = async_stream::stream! {
        // The slots go back first, so the update of the lease already finds them free.
        let _guard=(slots,lease);
        loop{
            let next=tokio::select!{biased; _=cancel.cancelled()=>break, next=reader.next()=>next};
            let Some(chunk)=next else{break};
            if let Ok(ref data)=chunk{
                if let Some(t)=s.active.lock().get_mut(&key){t.sent+=data.len() as u64}
            }
            yield chunk;
        }
    };
    response.body(Body::from_stream(stream)).map_err(|_| gone)
}

pub(super) fn save(j: Job, folder: PathBuf) -> Result<(), String> {
    if !folder.is_dir() || j.state != JobState::Done || j.outputs.is_empty() {
        return Err("missing".into());
    }
    for p in j.outputs {
        let mut input = fs::File::open(&p).map_err(|_| "missing")?;
        let path = folder.join(p.file_name().ok_or("missing")?);
        let mut out = fs::File::create_new(&path).map_err(|_| "exists")?;
        if std::io::copy(&mut input, &mut out)
            .and_then(|_| out.sync_all())
            .is_err()
        {
            drop(out);
            let _ = fs::remove_file(path);
            return Err("missing".into());
        }
    }
    Ok(())
}

// Only completed, dedicated UUID directories get a retention marker. Never recurse
// through an output root taken from a job or delete resumable partials.
#[derive(Serialize, Deserialize)]
struct Retained {
    relative: PathBuf,
    size: u64,
    modified: SystemTime,
}

pub fn mark_completed(job: &Job) {
    let root = temp_dir(job.id);
    if root != job.spec.output_root {
        return;
    }
    let files: Vec<_> = job
        .outputs
        .iter()
        .filter_map(|p| {
            let grant = Grant::new(p)?;
            Some(Retained {
                relative: p.strip_prefix(&root).ok()?.to_owned(),
                size: grant.size,
                modified: grant.modified,
            })
        })
        .collect();
    if let Ok(f) = fs::File::create_new(root.join(".completed")) {
        let _ = serde_json::to_writer(f, &files);
    }
}

fn expire(dir: &Path) {
    // Delete just the original, unchanged outputs. Never recursively erase the directory.
    let marker = dir.join(".completed");
    let Some(files) = fs::File::open(&marker)
        .ok()
        .and_then(|f| serde_json::from_reader::<_, Vec<Retained>>(f).ok())
    else {
        return;
    };
    let Ok(base) = dir.canonicalize() else { return };
    for f in files {
        if !f
            .relative
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            continue;
        }
        let path = base.join(&f.relative);
        if let Some(g) = Grant::new(&path) {
            if g.path != path || g.size != f.size || g.modified != f.modified {
                continue;
            }
            if fs::remove_file(&path).is_err() {
                return;
            }
            let mut parent = path.parent();
            while let Some(p) = parent {
                if p == base || fs::remove_dir(p).is_err() {
                    break;
                }
                parent = p.parent();
            }
        }
    }
    let _ = fs::remove_file(marker);
    let _ = fs::remove_dir(dir);
}

pub fn cleanup(app: &AppHandle) {
    cleanup_incoming(app);
    let root = temp_dir(Uuid::nil()).parent().unwrap().to_owned();
    let Ok(entries) = fs::read_dir(&root) else {
        return;
    };
    let state = app.state::<AppState>();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(id) = entry
            .file_name()
            .to_str()
            .and_then(|n| Uuid::parse_str(n).ok())
        else {
            continue;
        };
        if path != temp_dir(id) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if state
            .queue
            .get_job(id)
            .is_some_and(|j| j.state.keeps_partial_files())
        {
            continue;
        }
        let expired = fs::symlink_metadata(path.join(".completed"))
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| m.modified().ok()?.elapsed().ok())
            .is_some_and(|d| d.as_secs() >= 86400);
        if !expired {
            continue;
        }
        if let Some(s) = state.mobile.0.lock().clone() {
            let Ok(dir) = fs::canonicalize(&path) else {
                continue;
            };
            if s.active.lock().values().any(|v| v.path.starts_with(&dir)) {
                continue;
            }
            for a in &mut s.access.lock().sessions {
                a.files.retain(|g| !g.path.starts_with(&dir))
            }
        }
        expire(&path);
    }
}
// Only delete internally named, expired files that have no pending work.
fn cleanup_incoming(app: &AppHandle) {
    let base = crate::paths::app_local_dir().join("mobile");
    let state = app.state::<AppState>();
    let queue = state.queue.snapshot();
    let live = state
        .mobile
        .0
        .lock()
        .clone()
        .map(|s| live_roots(&s.access.lock()))
        .unwrap_or_default();
    let in_use = |root: &Path| {
        live.iter().any(|r| r == root)
            || queue.iter().any(|j| {
                j.state.keeps_partial_files()
                    && (j
                        .local
                        .as_ref()
                        .is_some_and(|p| p.parts.iter().any(|v| v.asset.path.starts_with(root)))
                        || j.spec
                            .edits
                            .as_ref()
                            .and_then(|e| e.cover.as_ref())
                            .is_some_and(|p| p.starts_with(root)))
            })
    };
    sweep(
        &base,
        &in_use,
        !state.mobile.running(),
        Duration::from_secs(86400),
    );
}
/// Folders the live requests of every connected phone write to. An approval creates its
/// folder before the first chunk arrives, and an empty folder must not vanish in between;
/// the folders of one phone are never left out because another one ended (invariant 3).
pub(super) fn live_roots(access: &Access) -> Vec<PathBuf> {
    access
        .sessions
        .iter()
        .flat_map(|x| x.exchange.roots())
        .collect()
}
pub(super) fn sweep(base: &Path, in_use: &dyn Fn(&Path) -> bool, idle: bool, age: Duration) {
    let old = |m: std::io::Result<fs::Metadata>| {
        m.and_then(|m| m.modified())
            .ok()
            .is_some_and(|m| m.elapsed().unwrap_or_default() >= age)
    };
    for kind in ["incoming", "archives", "artwork"] {
        let Ok(dirs) = fs::read_dir(base.join(kind)) else {
            continue;
        };
        for entry in dirs.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir())
                || Uuid::parse_str(&entry.file_name().to_string_lossy()).is_err()
            {
                continue;
            }
            let root = entry.path();
            // Read before deleting anything inside, which renews the folder's time.
            if in_use(&root) || !old(entry.metadata()) {
                continue;
            }
            if let Ok(files) = fs::read_dir(&root) {
                for f in files.flatten() {
                    let p = f.path();
                    if !f.file_type().is_ok_and(|t| t.is_file()) || !old(f.metadata()) {
                        continue;
                    }
                    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
                    if kind == "incoming" && Uuid::parse_str(stem.trim_start_matches('.')).is_ok()
                        || kind == "artwork"
                            && p.extension().is_some_and(|ext| ext == "jpg")
                            && Uuid::parse_str(&stem).is_ok()
                        || kind == "archives" && f.file_name() == "Boladao.zip" && idle
                    {
                        let _ = fs::remove_file(p);
                    }
                }
                let _ = fs::remove_dir(root);
            }
        }
    }
}
#[test]
fn the_sweep_never_takes_a_folder_in_use() {
    let base = tempfile::tempdir().unwrap();
    let incoming = base.path().join("incoming");
    let used = incoming.join(Uuid::new_v4().to_string());
    let idle = incoming.join(Uuid::new_v4().to_string());
    for d in [&used, &idle] {
        fs::create_dir_all(d).unwrap();
    }
    fs::write(used.join(format!(".{}.part", Uuid::new_v4())), b"x").unwrap();
    sweep(base.path(), &|_| false, true, Duration::from_secs(86400));
    assert!(
        used.is_dir() && idle.is_dir(),
        "a folder created a moment ago (just approved) stays"
    );
    // Everything counts as old now; only use protects a folder.
    sweep(base.path(), &|p| p == used, true, Duration::ZERO);
    assert_eq!(fs::read_dir(&used).unwrap().count(), 1);
    assert!(!idle.exists());
}

#[test]
fn expiry_preserves_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("own.mp3");
    let keep = dir.path().join("keep.mp3");
    fs::write(&file, b"123").unwrap();
    fs::write(&keep, b"123").unwrap();
    let meta = file.metadata().unwrap();
    fs::write(
        dir.path().join(".completed"),
        serde_json::to_vec(&vec![Retained {
            relative: "own.mp3".into(),
            size: meta.len(),
            modified: meta.modified().unwrap(),
        }])
        .unwrap(),
    )
    .unwrap();
    expire(dir.path());
    assert!(!file.exists());
    assert!(keep.exists());
}

#[test]
fn ranges_and_identity() {
    assert_eq!(range("bytes=2-5", 10), Some((2, 5)));
    assert_eq!(range("bytes=-4", 10), Some((6, 9)));
    assert_eq!(
        range("bytes=4294967296-", 5000000000),
        Some((4294967296, 4999999999))
    );
    for v in [
        "bytes=-0",
        "bytes=1-0",
        "bytes=0-1,3-4",
        "bytes=10-",
        "bytes=-",
    ] {
        assert!(range(v, 10).is_none())
    }
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("música 01.mp3");
    fs::write(&p, "old").unwrap();
    let g = Grant::new(&p).unwrap();
    fs::write(&p, "new file").unwrap();
    assert!(!g.valid(&p.metadata().unwrap()));
    assert!(Grant::new(&p.with_extension("part")).is_none());
}

#[cfg(test)]
fn shares(phones: usize) -> (Arc<Semaphore>, Vec<Arc<Semaphore>>) {
    (
        Arc::new(Semaphore::new(TRANSFERS)),
        (0..phones)
            .map(|_| Arc::new(Semaphore::new(PHONE_TRANSFERS)))
            .collect(),
    )
}
/// Every slot one phone gets when it tries to take them all, as a page that fills the
/// queue would.
#[cfg(test)]
fn saturate(own: &Arc<Semaphore>, all: &Arc<Semaphore>) -> Vec<Slots> {
    std::iter::from_fn(|| admit(false, own, all).ok())
        .take(TRANSFERS + 1)
        .collect()
}
/// How many requests, one per owner of slots, arriving at the same moment, are admitted
/// while all of them hold what they got. Every slot goes back afterwards.
#[cfg(test)]
fn at_once(game_mode: bool, owners: Vec<Arc<Semaphore>>, all: &Arc<Semaphore>) -> usize {
    let start = Arc::new(std::sync::Barrier::new(owners.len()));
    let tried = Arc::new(std::sync::Barrier::new(owners.len()));
    let threads = owners
        .into_iter()
        .map(|own| {
            let (all, start, tried) = (all.clone(), start.clone(), tried.clone());
            std::thread::spawn(move || {
                start.wait();
                let slots = admit(game_mode, &own, &all);
                // Keep the slots until everyone has tried.
                tried.wait();
                slots.is_ok()
            })
        })
        .collect::<Vec<_>>();
    let admitted = threads
        .into_iter()
        .map(|t| t.join().unwrap())
        .filter(|ok| *ok)
        .count();
    assert_eq!(all.available_permits(), TRANSFERS);
    admitted
}

#[test]
fn every_phone_has_three_transfers_and_all_together_have_twelve() {
    assert_eq!(
        (PHONE_TRANSFERS, TRANSFERS, MAX_PHONES),
        (3, 12, 4),
        "the numbers of the contract"
    );
    let (all, phones) = shares(MAX_PHONES);
    // Each phone tries to take everything, the first ones first: the shares fit in the
    // total, so every one gets its three (invariant 9).
    let held = phones
        .iter()
        .map(|own| saturate(own, &all))
        .collect::<Vec<_>>();
    assert!(held.iter().all(|h| h.len() == PHONE_TRANSFERS));
    assert_eq!(all.available_permits(), 0);
    assert!(phones
        .iter()
        .all(|own| admit(false, own, &all).err() == Some(ApiError::Busy)));
    assert_eq!(all.available_permits(), 0, "a refusal keeps nothing");
    drop(held);
    assert_eq!(
        all.available_permits(),
        TRANSFERS,
        "everything goes back on drop"
    );
    assert!(phones
        .iter()
        .all(|own| own.available_permits() == PHONE_TRANSFERS));
}

#[test]
fn a_phone_gets_the_same_answer_however_many_others_are_connected() {
    // The review's proof (M2), adapted: the other phones are idle and only their number
    // changes. Each session's own slots and the server's total, as `send` takes them.
    let seen = (0..MAX_PHONES)
        .map(|others| {
            let mut access = Access::default();
            for _ in 0..=others {
                access.sessions.push(Session::new(
                    Uuid::new_v4(),
                    Uuid::new_v4().to_string(),
                    "Celular".into(),
                    Uuid::new_v4().to_string(),
                    CancellationToken::new(),
                ));
            }
            let all = Arc::new(Semaphore::new(TRANSFERS));
            saturate(&access.sessions[0].transfers, &all).len()
        })
        .collect::<Vec<_>>();
    assert_eq!(seen, vec![PHONE_TRANSFERS; MAX_PHONES]);
}

#[test]
fn a_share_holds_when_requests_of_one_phone_arrive_at_once() {
    for _ in 0..100 {
        let (all, phones) = shares(1);
        let owners = vec![phones[0].clone(); PHONE_TRANSFERS + 2];
        let admitted = at_once(false, owners, &all);
        assert!(admitted <= PHONE_TRANSFERS, "{admitted} at once");
    }
}

#[test]
fn game_mode_leaves_one_transfer_in_all_and_says_why() {
    let (all, phones) = shares(2);
    let (a, b) = (&phones[0], &phones[1]);
    let only = admit(true, a, &all).unwrap();
    assert_eq!(admit(true, a, &all).err(), Some(ApiError::GameMode));
    assert_eq!(
        admit(true, b, &all).err(),
        Some(ApiError::GameMode),
        "one in all, not one per phone"
    );
    assert_eq!(
        (
            all.available_permits(),
            a.available_permits(),
            b.available_permits()
        ),
        (TRANSFERS - 1, PHONE_TRANSFERS - 1, PHONE_TRANSFERS),
        "a refusal gives back what it took"
    );
    drop(only);
    // A transfer that started before the game keeps going; the next one waits.
    let before = admit(false, a, &all).unwrap();
    assert_eq!(admit(true, b, &all).err(), Some(ApiError::GameMode));
    drop(before);
    assert!(admit(true, b, &all).is_ok());
    // A full phone in Game Mode still says why it waits.
    let full = saturate(a, &all);
    assert_eq!(full.len(), 3);
    assert_eq!(admit(true, a, &all).err(), Some(ApiError::GameMode));
}

#[test]
fn game_mode_never_lets_two_requests_in_at_the_same_moment() {
    for _ in 0..200 {
        let (all, phones) = shares(3);
        let admitted = at_once(true, phones, &all);
        assert!(admitted <= 1, "{admitted} transfers in Game Mode");
    }
}

#[test]
fn a_transfer_names_the_phone_that_receives_it() {
    let device = Uuid::new_v4();
    let t = Activity {
        device,
        id: Uuid::new_v4(),
        file: Uuid::new_v4(),
        path: PathBuf::new(),
        start: Instant::now(),
        sent: 5,
        total: 10,
        cancel: CancellationToken::new(),
    };
    let info = t.info();
    assert_eq!(info["device"], json!(device));
    assert_eq!(info["id"], json!(t.id));
    assert_eq!(info["file"], json!(t.file));
    assert_eq!(
        (info["sent"].as_u64(), info["total"].as_u64()),
        (Some(5), Some(10))
    );
}

#[test]
fn a_file_of_another_phone_answers_as_a_random_id() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str| {
        let p = dir.path().join(name);
        fs::write(&p, name).unwrap();
        Grant::new(&p).unwrap()
    };
    let session = || {
        Session::new(
            Uuid::new_v4(),
            Uuid::new_v4().to_string(),
            "Celular".into(),
            Uuid::new_v4().to_string(),
            CancellationToken::new(),
        )
    };
    let (mut a, mut b) = (session(), session());
    a.files.push(file("a.mp3"));
    a.sample = Some((Instant::now(), file("a.mp4")));
    b.files.push(file("b.mp3"));
    b.sample = Some((Instant::now(), file("b.mp4")));
    for id in [
        b.files[0].id,
        b.sample.as_ref().unwrap().1.id,
        Uuid::new_v4(),
    ] {
        assert!(granted(&a, id, Instant::now()).is_none());
    }
    let (made, preview) = a.sample.as_ref().map(|(t, g)| (*t, g.id)).unwrap();
    assert!(granted(&a, a.files[0].id, made).is_some_and(|(_, sample)| !sample));
    assert!(granted(&a, preview, made).is_some_and(|(_, sample)| sample));
    // A preview past its ten minutes is gone like any other id.
    assert!(granted(&a, preview, made + Duration::from_secs(601)).is_none());
}

#[test]
fn cached_images_are_served_by_what_they_contain() {
    let mut webp = b"RIFF\x10\0\0\0WEBPVP8 ".to_vec();
    webp.extend([0u8; 8]);
    let mut avif = b"\0\0\0\x1cftypavif".to_vec();
    avif.extend([0u8; 8]);
    for (bytes, mime) in [
        (&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], Some("image/png")),
        (&b"\xff\xd8\xff\xe0\0\x10JFIF"[..], Some("image/jpeg")),
        (&webp[..], Some("image/webp")),
        (&b"GIF89a\x01\0\x01\0"[..], Some("image/gif")),
        (&avif[..], Some("image/avif")),
        (&b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..], None),
        (&b"<html><script>alert(1)</script>"[..], None),
        (&b""[..], None),
    ] {
        assert_eq!(image_type(bytes), mime);
    }
}
