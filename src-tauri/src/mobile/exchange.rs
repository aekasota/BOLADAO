use super::*;
use crate::studio::{self, Plan, Segment};
use axum::{
    body::Bytes,
    extract::{Path, State},
    Extension, Json,
};
use parking_lot::{MappedMutexGuard, MutexGuard};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Seek, SeekFrom, Write},
    ops::DerefMut,
    path::Path as FsPath,
};
const CHUNK: u64 = 4194304;
/// Texts one connection may send (F11-8), and their pace.
const TEXTS: usize = 1000;
const BURST: f64 = 10.;
/// Archives one phone keeps at a time; every phone has its own.
const ARCHIVES: usize = 2;
#[derive(Deserialize, Serialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Item {
    name: String,
    size: u64,
}
#[derive(Deserialize, Serialize, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    id: Uuid,
    items: Vec<Item>,
    #[serde(default)]
    formats: Vec<String>,
    #[serde(default)]
    limit: Option<u64>,
    #[serde(default)]
    cuts: Vec<(f64, f64)>,
}
struct Upload {
    id: Uuid,
    offset: u64,
    last_hash: u32,
    digest: Sha256,
    stage: Option<PathBuf>,
    published: Option<PathBuf>,
    canceled: bool,
    done: bool,
    processing: bool,
    /// A chunk is being written or verified outside the lock.
    writing: bool,
    failed: bool,
    /// Workshop jobs made from a sent file, for the conversation.
    jobs: Vec<Uuid>,
}

// Use the mounted volume, not a drive letter or a path prefix. A mounted
// directory can point to another disk, and one disk can have several names.
#[cfg(windows)]
fn storage_volume(path: &FsPath) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
    };
    let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut mount = vec![0u16; 32768];
    let mut name = [0u16; 64];
    // Both output buffers are live, with capacities expressed in UTF-16 units.
    let ok = unsafe {
        GetVolumePathNameW(path.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) != 0
            && GetVolumeNameForVolumeMountPointW(
                mount.as_ptr(),
                name.as_mut_ptr(),
                name.len() as u32,
            ) != 0
    };
    if !ok {
        return None;
    }
    let end = name.iter().position(|n| *n == 0)?;
    String::from_utf16(&name[..end]).ok()
}
#[cfg(unix)]
fn storage_volume(path: &FsPath) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    Some(fs::metadata(path).ok()?.dev().to_string())
}

// Unknown volumes (e.g. some network shares) retain the conservative fallback.
fn reserved_bytes(reservations: &[(Option<String>, u64)], volume: Option<&str>) -> u64 {
    reservations
        .iter()
        .filter(|(other, _)| volume.is_none() || other.is_none() || other.as_deref() == volume)
        .fold(0u64, |sum, (_, bytes)| sum.saturating_add(*bytes))
}

fn ensure_room(
    dir: &FsPath,
    reservations: &[(Option<String>, u64)],
    margin: u64,
) -> Result<(), ApiError> {
    let need = reserved_bytes(reservations, storage_volume(dir).as_deref()).saturating_add(margin);
    if crate::paths::free_disk_bytes(dir).is_none_or(|n| n < need) {
        return Err(ApiError::StorageFull);
    }
    Ok(())
}

fn mp4_budget(request: &Request) -> u64 {
    if request.formats.iter().any(|f| f == "mp4") {
        request.limit.unwrap_or(0)
    } else {
        0
    }
}
/// What an approved, unfinished request still needs on disk: its folder and the bytes
/// left to arrive, then the folder of its copy and the size budget of an MP4 it makes.
type Reservation = (PathBuf, u64, Option<PathBuf>, u64);
/// The disk is one: the room every connected phone's approved requests still need is
/// counted together, so four phones never pass the room kept free between them,
/// whoever approved first. `device`'s own requests are left out (`Exchange::in_flight`).
fn elsewhere(access: &Access, device: Uuid) -> Vec<Reservation> {
    access
        .sessions
        .iter()
        .filter(|s| s.id != device)
        .flat_map(|s| s.exchange.in_flight())
        .collect()
}
/// The volume and size of each reservation, for `ensure_room`. Touches the disk.
fn by_volume(reserved: &[Reservation]) -> Vec<(Option<String>, u64)> {
    let mut out = vec![];
    for (dir, remaining, keep, mp4) in reserved {
        out.push((storage_volume(dir), *remaining));
        if *mp4 > 0 {
            out.push((storage_volume(keep.as_deref().unwrap_or(dir)), *mp4));
        }
    }
    out
}
impl Drop for Upload {
    fn drop(&mut self) {
        if let Some(p) = &self.stage {
            let _ = fs::remove_file(p);
        }
    }
}
struct Batch {
    manifest: Request,
    files: Vec<Upload>,
    keep: Option<PathBuf>,
    reserve: u64,
    root: Option<PathBuf>,
    last: Instant,
}
/// A text message of the current connection, both ways, for the phone page.
#[derive(Clone, Serialize)]
struct Message {
    id: Uuid,
    at: i64,
    direction: &'static str,
    text: String,
}
#[derive(Default)]
pub(super) struct Exchange {
    batches: Vec<Batch>,
    closed: std::collections::VecDeque<Uuid>,
    /// Files of closed requests, so a late chunk is answered as a change on the PC.
    closed_files: std::collections::VecDeque<Uuid>,
    text: Option<(Instant, String)>,
    messages: std::collections::VecDeque<Message>,
    automatic: Option<PathBuf>,
    received: u64,
    archives: Vec<PathBuf>,
    /// Final states of files whose request was removed, waiting for the conversation.
    ended: Vec<conversations::Draft>,
    /// Requests saved into a receive folder that had to be created again (desktop only).
    recreated: Vec<(Uuid, PathBuf)>,
    /// Requests saved where the internet mark cannot be written (exFAT, FAT32, some
    /// network shares): the desktop warns on the card (desktop only).
    unmarked: Vec<Uuid>,
    /// Texts the phone sent in this connection, and the bucket that paces them.
    texts: usize,
    bucket: (f64, Option<Instant>),
}
impl Drop for Exchange {
    fn drop(&mut self) {
        for p in &self.archives {
            let _ = fs::remove_file(p);
        }
    }
}
fn file_draft(batch: Uuid, f: &Upload, item: &Item, state: &'static str) -> conversations::Draft {
    conversations::Draft {
        id: f.id.to_string(),
        kind: "file",
        direction: "in",
        title: item.name.clone(),
        size: Some(item.size),
        path: f
            .published
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
        state,
        r#ref: Some(batch.to_string()),
        jobs: f.jobs.clone(),
    }
}
impl Exchange {
    /// Removes a request. Returns the partial files to delete once the lock is released,
    /// or `None` when there is no such request (nothing changed).
    fn dismiss(&mut self, id: Uuid, state: &'static str) -> Option<Vec<PathBuf>> {
        let i = self.batches.iter().position(|b| b.manifest.id == id)?;
        let mut b = self.batches.remove(i);
        self.closed.push_back(id);
        if self.closed.len() > 128 {
            self.closed.pop_front();
        }
        for f in &b.files {
            self.closed_files.push_back(f.id);
        }
        while self.closed_files.len() > 512 {
            self.closed_files.pop_front();
        }
        Some(self.end(&mut b, state))
    }
    /// Reports the unfinished files of a removed request and hands back their partials.
    fn end(&mut self, b: &mut Batch, state: &'static str) -> Vec<PathBuf> {
        // Its desktop notices go with it, so they never pile up during a session.
        let id = b.manifest.id;
        self.unmarked.retain(|u| *u != id);
        self.recreated.retain(|(r, _)| *r != id);
        let mut trash = vec![];
        for (f, item) in b.files.iter_mut().zip(&b.manifest.items) {
            trash.extend(f.stage.take());
            if !(f.done || f.canceled) && self.ended.len() < 512 {
                self.ended.push(file_draft(b.manifest.id, f, item, state));
            }
        }
        trash
    }
    fn reserved(&self) -> u64 {
        self.batches
            .iter()
            .filter(|b| b.root.is_some())
            .flat_map(|b| b.files.iter().zip(&b.manifest.items))
            .filter(|(f, _)| !f.done && !f.canceled)
            .map(|(f, item)| item.size.saturating_sub(f.offset))
            .sum()
    }
    pub(super) fn busy(&self) -> bool {
        self.batches
            .iter()
            .any(|b| b.root.is_some() && b.files.iter().any(|f| !f.done && !f.canceled))
    }
    /// Workshop jobs made from sent files, whose result the conversation shows.
    pub(super) fn conversion_jobs(&self) -> Vec<Uuid> {
        self.batches
            .iter()
            .flat_map(|b| &b.files)
            .flat_map(|f| f.jobs.iter().copied())
            .collect()
    }
    /// The room this connection's approved, unfinished requests still need on disk.
    fn in_flight(&self) -> Vec<Reservation> {
        self.batches
            .iter()
            .filter_map(|a| {
                let dir = a.root.clone()?;
                let mut pending = a
                    .files
                    .iter()
                    .zip(&a.manifest.items)
                    .filter(|(f, _)| !f.done && !f.canceled)
                    .peekable();
                pending.peek()?;
                let remaining = pending
                    .map(|(f, item)| item.size.saturating_sub(f.offset))
                    .sum();
                Some((dir, remaining, a.keep.clone(), mp4_budget(&a.manifest)))
            })
            .collect()
    }
    /// Folders the live requests write to. The cleanup never touches them.
    pub(super) fn roots(&self) -> Vec<PathBuf> {
        self.batches
            .iter()
            .flat_map(|b| b.root.iter().chain(b.keep.iter()))
            .cloned()
            .collect()
    }
    /// Drops the requests idle as of `now`. Their partial files go to `trash`, to be deleted
    /// unlocked.
    pub(super) fn expire(&mut self, now: Instant, trash: &mut Vec<PathBuf>) -> bool {
        let age = |t: Instant| now.saturating_duration_since(t).as_secs();
        let old = self.batches.len();
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.batches)
            .into_iter()
            .partition(|b| age(b.last) < 1800 || b.files.iter().any(|f| f.processing || f.writing));
        self.batches = keep;
        for mut b in gone {
            // A late chunk of an expired request is a change on the PC, not a loss.
            self.closed_files.extend(b.files.iter().map(|f| f.id));
            let files = self.end(&mut b, "expired");
            trash.extend(files);
        }
        while self.closed_files.len() > 512 {
            self.closed_files.pop_front();
        }
        let mut changed = old != self.batches.len();
        if self.text.as_ref().is_some_and(|t| age(t.0) > 300) {
            self.text = None;
            changed = true;
        }
        changed
    }
    /// Every file of the live requests in the conversation vocabulary, plus the final state of
    /// files whose request was removed since the last call.
    pub(super) fn journal(&mut self, away: bool) -> Vec<conversations::Draft> {
        let mut out = std::mem::take(&mut self.ended);
        for b in &self.batches {
            let plain = b.manifest.formats.is_empty();
            for (f, item) in b.files.iter().zip(&b.manifest.items) {
                let state = match () {
                    _ if f.canceled => "canceled",
                    _ if f.done && plain => "received",
                    _ if f.done => "converting",
                    _ if f.processing && plain => "publishing",
                    _ if f.processing => "converting",
                    _ if f.failed => "failed",
                    _ if b.root.is_none() => "pending",
                    _ if away => "waiting",
                    _ => "receiving",
                };
                out.push(file_draft(b.manifest.id, f, item, state));
            }
        }
        out
    }
    pub(super) fn desktop_snapshot(&self) -> Value {
        let mut status = self.snapshot();
        status["unmarked"] = json!(self
            .unmarked
            .iter()
            .filter(|id| self.batches.iter().any(|b| b.manifest.id == **id))
            .collect::<Vec<_>>());
        status["destination"] = json!(self.automatic);
        status["recreated"] = json!(self
            .recreated
            .iter()
            .filter(|(id, _)| self.batches.iter().any(|b| b.manifest.id == *id))
            .map(|(id, path)| json!({"batch":id,"path":path}))
            .collect::<Vec<_>>());
        status
    }
    pub(super) fn snapshot(&self) -> Value {
        json!({"automatic":self.automatic.is_some(),"received":self.received,"reserved":self.reserved(),"closed":self.closed,"text":self.text.as_ref().map(|t|&t.1),"messages":self.messages,"batches":self.batches.iter().map(Batch::view).collect::<Vec<_>>()})
    }
    /// Sets the shared note and keeps it as a message of this connection.
    /// The phone may send a text a second, ten in a burst, up to `TEXTS` per connection
    /// (F11-8): above the pace `busy` (the page repeats), above the cap `quota`.
    fn pace(&mut self) -> Result<(), ApiError> {
        if self.texts >= TEXTS {
            return Err(ApiError::Quota);
        }
        let now = Instant::now();
        let tokens = match self.bucket.1 {
            Some(last) => (self.bucket.0 + now.duration_since(last).as_secs_f64()).min(BURST),
            None => BURST,
        };
        if tokens < 1. {
            return Err(ApiError::Busy);
        }
        self.bucket = (tokens - 1., Some(now));
        self.texts += 1;
        Ok(())
    }
    /// Whether anything changed, and the id of the new message. Clearing a note that is not
    /// there changes nothing.
    fn set_text(
        &mut self,
        t: String,
        direction: &'static str,
    ) -> Result<(bool, Option<Uuid>), ApiError> {
        if t.len() > 4096 || t.contains('\0') {
            return Err(ApiError::Invalid);
        }
        if t.is_empty() {
            return Ok((self.text.take().is_some(), None));
        }
        if direction == "in" {
            self.pace()?;
        }
        let id = Uuid::new_v4();
        self.messages.push_back(Message {
            id,
            at: chrono::Utc::now().timestamp_millis(),
            direction,
            text: t.clone(),
        });
        while self.messages.len() > 50 {
            self.messages.pop_front();
        }
        self.text = Some((Instant::now(), t));
        Ok((true, Some(id)))
    }
}
impl Batch {
    fn view(&self) -> Value {
        json!({"request":self.manifest,"approved":self.root.is_some(),"files":self.files.iter().map(|f|json!({"id":f.id,"offset":f.offset,"done":f.done,"canceled":f.canceled,"processing":f.processing})).collect::<Vec<_>>()})
    }
}
/// Extensions that run code or mount something when opened. Received files can never
/// carry them, whatever the folder.
const BLOCKED: &[&str] = &[
    "lnk",
    "url",
    "hta",
    "scf",
    "desktop",
    "exe",
    "scr",
    "bat",
    "cmd",
    "vbs",
    "vbe",
    "js",
    "jse",
    "ws",
    "wsf",
    "wsh",
    "wsc",
    "ps1",
    "psm1",
    "psd1",
    "ps1xml",
    "msi",
    "msp",
    "mst",
    "msc",
    "com",
    "dll",
    "reg",
    "pif",
    "jar",
    "sh",
    "command",
    "cpl",
    "inf",
    "chm",
    "hlp",
    "iso",
    "img",
    "vhd",
    "vhdx",
    "xll",
    "appx",
    "appxbundle",
    "msix",
    "msixbundle",
    "appinstaller",
    "application",
    "appref-ms",
    "gadget",
    "library-ms",
    "search-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "diagcab",
    "diagcfg",
    "diagpkg",
    // Interpreters and Windows components that open without asking or ignore the
    // internet mark (F11-1).
    "py",
    "pyw",
    "pyz",
    "pyzw",
    "pyc",
    "pyo",
    "rdp",
    "msu",
    "website",
    "wsb",
    "ppkg",
    "mof",
    "sct",
    "ocx",
    "xbap",
    "jnlp",
    "vsto",
    "theme",
    "themepack",
    "deskthemepack",
    "msh",
    "msh1",
    "msh2",
    "mshxml",
    "msh1xml",
    "msh2xml",
    "ps2",
    "ps2xml",
    "psc1",
    "psc2",
    "pssc",
    "cdxml",
    "mht",
    "mhtml",
    "xla",
    "xlam",
    "ppa",
    "ppam",
    "iqy",
    "slk",
    "dqy",
    "rqy",
];
fn safe(name: &str) -> bool {
    !name.is_empty() && name.len() <= 200 && !name.starts_with('.') && !name.chars().any(|c| {
        c.is_control()
            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}'
                |'\u{2060}'..='\u{2064}'|'\u{feff}'|'\u{ad}'|'\u{180e}')
    }) && crate::paths::sanitize_windows_component(name) == name
        && !name.contains(['/', '\\', ':'])
        && !BLOCKED.contains(
            &name
                .rsplit('.')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
        )
}
#[derive(Clone, Copy, Serialize)]
pub(super) struct Limits {
    file: u64,
    batch: u64,
    session: u64,
    reserve: u64,
}
impl Limits {
    pub(super) fn read(cfg: &crate::settings::AppSettings) -> Self {
        Self {
            file: u64::from(cfg.upload_file_mib.unwrap_or(8192).clamp(1, 8192)) << 20,
            batch: u64::from(cfg.upload_batch_mib.unwrap_or(16384).clamp(1, 16384)) << 20,
            session: u64::from(cfg.upload_session_gib.unwrap_or(32).clamp(1, 256)) << 30,
            reserve: u64::from(cfg.upload_reserve_mib.unwrap_or(256).clamp(256, 65536)) << 20,
        }
    }
    fn accepts(self, req: &Request) -> bool {
        req.items.iter().all(|item| item.size <= self.file)
            && req.items.iter().map(|i| i.size).sum::<u64>() <= self.batch
    }
}
/// The shared state of one session, or `session_expired`.
fn exchange(s: &Server, id: Uuid) -> Result<MappedMutexGuard<'_, Exchange>, ApiError> {
    exchange_of(&s.access, id)
}
/// One phone's exchange, found by its session alone: every id it is then asked about is
/// looked up in this phone's requests only, so an id of another phone answers exactly as a
/// random one (invariant 2).
fn exchange_of(
    access: &Mutex<Access>,
    id: Uuid,
) -> Result<MappedMutexGuard<'_, Exchange>, ApiError> {
    MutexGuard::try_map(access.lock(), |a| {
        a.session_mut(id).map(|v| &mut v.exchange)
    })
    .map_err(|_| ApiError::SessionExpired)
}
/// What the other phones' approved requests still need on disk, read under their lock.
fn others(s: &Server, device: Uuid) -> Vec<Reservation> {
    elsewhere(&s.access.lock(), device)
}
fn access<T>(
    s: &Server,
    id: Uuid,
    f: impl FnOnce(&mut Exchange) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let mut guard = exchange(s, id)?;
    f(&mut guard)
}
fn slot(e: &mut Exchange, id: Uuid) -> Result<(&mut Batch, usize), ApiError> {
    let closed = e.closed_files.contains(&id);
    e.batches
        .iter_mut()
        .find_map(|b| {
            let i = b.files.iter().position(|f| f.id == id)?;
            Some((b, i))
        })
        .ok_or(if closed {
            ApiError::ReceiptConflict
        } else {
            ApiError::UploadLost
        })
}
/// Cancels one file. Returns whether it changed anything (a file canceled again does not)
/// and its partial file, to delete once the lock is released.
fn cancel_one(e: &mut Exchange, id: Uuid) -> Result<(bool, Option<PathBuf>), ApiError> {
    let (b, i) = slot(e, id)?;
    b.last = Instant::now();
    let f = b.files.get_mut(i).ok_or(ApiError::Invalid)?;
    if f.done || f.processing {
        return Err(ApiError::AlreadyReceived);
    }
    let changed = !f.canceled;
    f.canceled = true;
    // A write in progress removes its own partial file when it finishes.
    Ok((changed, if f.writing { None } else { f.stage.take() }))
}
async fn discard(trash: Vec<PathBuf>) {
    for p in trash {
        let _ = tokio::fs::remove_file(p).await;
    }
}
pub(super) async fn cancel_one_request(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let (changed, trash) = access(&s, device, |e| cancel_one(e, id))?;
    discard(trash.into_iter().collect()).await;
    if changed {
        s.update();
    }
    Ok(StatusCode::NO_CONTENT)
}

/// What an approval needs from the shared state, copied while locked.
struct Approval {
    plain: bool,
    bytes: u64,
    mp4: u64,
    /// The room every other approved request still needs, of this phone and the others.
    others: Vec<Reservation>,
}
fn budget(e: &Exchange, b: &Batch, limits: Limits) -> Result<u64, ApiError> {
    let bytes = b
        .files
        .iter()
        .zip(&b.manifest.items)
        .filter(|(f, _)| !f.canceled)
        .map(|(_, i)| i.size)
        .sum::<u64>();
    if !limits.accepts(&b.manifest)
        || bytes
            > limits
                .session
                .saturating_sub(e.received)
                .saturating_sub(e.reserved())
    {
        return Err(ApiError::Quota);
    }
    Ok(bytes)
}
fn approve_begin(
    e: &Exchange,
    id: Uuid,
    limits: Limits,
    remember: bool,
) -> Result<Approval, ApiError> {
    let b = e
        .batches
        .iter()
        .find(|b| b.manifest.id == id)
        .ok_or(ApiError::ReceiptConflict)?;
    if remember && !b.manifest.formats.is_empty() {
        return Err(ApiError::Invalid);
    }
    if b.root.is_some() || b.files.iter().all(|f| f.canceled) {
        return Err(ApiError::ReceiptConflict);
    }
    let bytes = budget(e, b, limits)?;
    Ok(Approval {
        plain: b.manifest.formats.is_empty(),
        bytes,
        mp4: mp4_budget(&b.manifest),
        others: e.in_flight(),
    })
}
/// Checks and prepares the folders. Touches the disk, so it runs without the lock.
fn approve_prepare(
    a: &Approval,
    folder: Option<&FsPath>,
    reserve: u64,
) -> Result<(PathBuf, Option<PathBuf>), ApiError> {
    let keep = if a.plain {
        None
    } else {
        folder.map(validate_folder).transpose()?
    };
    let root = if a.plain {
        validate_folder(folder.ok_or(ApiError::FolderMissing)?)?
    } else {
        let dir = crate::paths::app_local_dir()
            .join("mobile")
            .join("incoming")
            .join(Uuid::new_v4().to_string());
        fs::create_dir_all(&dir).map_err(|_| ApiError::StorageFull)?;
        dir
    };
    let checked = (|| {
        let mut allocations = vec![(storage_volume(&root), a.bytes)];
        allocations.extend(by_volume(&a.others));
        let output = keep.as_deref().unwrap_or(&root);
        allocations.push((storage_volume(output), a.mp4));
        ensure_room(&root, &allocations, reserve)?;
        if keep.is_some() {
            ensure_room(output, &allocations, reserve)?;
        }
        let probe = root.join(format!(".{}.tmp", Uuid::new_v4()));
        fs::File::create_new(&probe)
            .and_then(|f| {
                drop(f);
                fs::remove_file(&probe)
            })
            .map_err(|_| ApiError::FolderDenied)
    })();
    if checked.is_err() && !a.plain {
        let _ = fs::remove_dir(&root);
    }
    checked.map(|_| (root, keep))
}
fn approve_commit(
    e: &mut Exchange,
    id: Uuid,
    a: &Approval,
    (root, keep): (PathBuf, Option<PathBuf>),
    limits: Limits,
    remember: bool,
) -> Result<(), ApiError> {
    let b = e
        .batches
        .iter()
        .find(|b| b.manifest.id == id)
        .ok_or(ApiError::ReceiptConflict)?;
    if b.root.is_some() {
        return Err(ApiError::ReceiptConflict);
    }
    // Another approval may have used the session budget meanwhile.
    budget(e, b, limits)?;
    let target = if a.plain { Some(&root) } else { keep.as_ref() };
    if remember {
        e.automatic = Some(root.clone())
    } else if target.is_some_and(|t| e.automatic.as_ref().is_some_and(|current| current != t)) {
        e.automatic = None
    }
    let b = e
        .batches
        .iter_mut()
        .find(|b| b.manifest.id == id)
        .ok_or(ApiError::ReceiptConflict)?;
    b.keep = keep;
    b.reserve = limits.reserve;
    b.root = Some(root);
    Ok(())
}
/// Approves a request in three steps, so the disk checks never hold the shared state.
/// `others` reads what the other phones' approved requests still need on disk; it runs
/// after this phone's state is released.
fn approve<G: DerefMut<Target = Exchange>>(
    lock: impl Fn() -> Result<G, ApiError>,
    others: impl FnOnce() -> Vec<Reservation>,
    id: Uuid,
    folder: Option<&FsPath>,
    limits: Limits,
    remember: bool,
) -> Result<(), ApiError> {
    let mut a = {
        let guard = lock()?;
        approve_begin(&guard, id, limits, remember)?
    };
    a.others.extend(others());
    let (root, keep) = approve_prepare(&a, folder, limits.reserve)?;
    // Where files stay on the PC, check that the folder keeps the internet mark.
    let marked = match (a.plain, keep.as_deref()) {
        (true, _) => marks(&root),
        (false, Some(copy)) => marks(copy),
        (false, None) => true,
    };
    let result = lock().and_then(|mut e| {
        approve_commit(&mut e, id, &a, (root.clone(), keep), limits, remember)?;
        if !marked {
            e.unmarked.push(id);
        }
        Ok(())
    });
    if result.is_err() && !a.plain {
        let _ = fs::remove_dir(&root);
    }
    result
}
/// Formats the Workshop makes from a sent file, as the Workshop itself lists them. Until the
/// engines are examined nothing is held against them.
pub(super) fn workshop_formats(app: &AppState) -> Vec<&'static str> {
    let engines = app.bins.status();
    studio::phone_formats(!engines.ready || engines.capabilities.has_whisper)
}
fn allowed(req: &Request, formats: &[&str]) -> bool {
    !req.items.is_empty()
        && req.items.len() <= 100
        && req
            .items
            .iter()
            .all(|f| safe(&f.name) && (f.size > 0 || req.formats.is_empty()) && f.size <= 8 << 30)
        && req.items.iter().map(|f| f.size).sum::<u64>() <= 16 << 30
        && req.formats.len() <= 4
        && req
            .formats
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
            == req.formats.len()
        && req.formats.iter().all(|v| formats.contains(&v.as_str()))
        && req
            .limit
            .is_none_or(|n| (100000..=4_000_000_000).contains(&n))
        && (req.formats.is_empty()
            || req.items.len() == 1 && crate::mobile::is_media(FsPath::new(&req.items[0].name)))
        && req.cuts.len() <= 12
        && req
            .cuts
            .iter()
            .all(|(a, b)| *a >= 0. && b > a && *b <= 21600.)
}
/// Registers a request from the phone (no disk access), and says whether it is new. A
/// repeated manifest returns the same request and changes nothing; a closed one stays
/// closed.
fn add_batch(e: &mut Exchange, req: Request) -> Result<(Value, bool), ApiError> {
    if e.closed.contains(&req.id) {
        return Err(ApiError::ReceiptConflict);
    }
    if let Some(b) = e.batches.iter().find(|b| b.manifest.id == req.id) {
        return if b.manifest == req {
            Ok((b.view(), false))
        } else {
            Err(ApiError::Invalid)
        };
    }
    if e.batches.len() >= 12
        || e.batches
            .iter()
            .map(|b| b.manifest.items.len())
            .sum::<usize>()
            + req.items.len()
            > 200
    {
        return Err(ApiError::Quota);
    }
    let files = req
        .items
        .iter()
        .map(|_| Upload {
            id: Uuid::new_v4(),
            offset: 0,
            last_hash: 0,
            digest: Sha256::new(),
            published: None,
            stage: None,
            canceled: false,
            done: false,
            processing: false,
            writing: false,
            failed: false,
            jobs: vec![],
        })
        .collect();
    let b = Batch {
        files,
        manifest: req,
        keep: None,
        reserve: 256 << 20,
        root: None,
        last: Instant::now(),
    };
    let view = b.view();
    e.batches.push(b);
    Ok((view, true))
}
pub(super) async fn manifest(
    State(s): State<Arc<Server>>,
    Extension(d): Extension<Uuid>,
    Json(req): Json<Request>,
) -> Result<Json<Value>, ApiError> {
    if !allowed(&req, &workshop_formats(&s.app.state::<AppState>())) {
        return Err(ApiError::Invalid);
    }
    let limits = Limits::read(&s.app.state::<AppState>().settings.read());
    if !limits.accepts(&req) {
        return Err(ApiError::Quota);
    }
    let id = req.id;
    let plain = req.formats.is_empty();
    let (mut view, fresh, automatic) = access(&s, d, |e| {
        let (view, fresh) = add_batch(e, req)?;
        Ok((view, fresh, e.automatic.clone().filter(|_| plain && fresh)))
    })?;
    if let Some(root) = automatic {
        // The folder check touches the disk: it runs without holding the session.
        let server = s.clone();
        let approved = tokio::task::spawn_blocking(move || {
            approve(
                || exchange(&server, d),
                || others(&server, d),
                id,
                Some(&root),
                limits,
                false,
            )
        })
        .await
        .is_ok_and(|r| r.is_ok());
        view = access(&s, d, |e| {
            if !approved {
                e.automatic = None;
            }
            e.batches
                .iter()
                .find(|b| b.manifest.id == id)
                .map(Batch::view)
                .ok_or(ApiError::ReceiptConflict)
        })?;
    }
    // The same manifest again (a retry of the page) changes nothing.
    if fresh {
        s.update();
    }
    Ok(Json(view))
}
/// Withdraws a request. An unknown id answers the same, without an update: nothing changed.
pub(super) async fn cancel(
    State(s): State<Arc<Server>>,
    Extension(d): Extension<Uuid>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    if let Some(trash) = access(&s, d, |e| Ok(e.dismiss(id, "canceled")))? {
        discard(trash).await;
        s.update();
    }
    Ok(StatusCode::NO_CONTENT)
}
pub(super) async fn text(
    State(s): State<Arc<Server>>,
    Extension(d): Extension<Uuid>,
    Json(t): Json<String>,
) -> Result<StatusCode, ApiError> {
    if s.say(d, t, "in")? {
        s.update();
    }
    Ok(StatusCode::NO_CONTENT)
}
impl Server {
    /// A text from either side: the shared note, a message of the connection and an
    /// event of the conversation. Says whether anything changed.
    fn say(&self, device: Uuid, text: String, direction: &'static str) -> Result<bool, ApiError> {
        let mut a = self.access.lock();
        let session = a.session_mut(device).ok_or(ApiError::SessionExpired)?;
        let (changed, id) = session.exchange.set_text(text.clone(), direction)?;
        if let Some(id) = id {
            let mut draft = conversations::text_draft(direction, &text);
            draft.id = id.to_string();
            self.note(session, draft);
        }
        Ok(changed)
    }
}
fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(2166136261u32, |n, b| {
        (n ^ u32::from(*b)).wrapping_mul(16777619)
    })
}
/// A chunk's work, copied from the shared state while locked and done without it.
struct Pending {
    file: Uuid,
    start: u64,
    end: u64,
    path: PathBuf,
    root: PathBuf,
    reserve: u64,
    /// Re-selected file after a reload: compare with the received prefix.
    verify: bool,
    create: bool,
    created: bool,
    sync: bool,
    digest: Sha256,
}
fn reset(f: &mut Upload) -> Option<PathBuf> {
    f.offset = 0;
    f.last_hash = 0;
    f.digest = Sha256::new();
    f.stage.take()
}
fn chunk_begin(
    e: &mut Exchange,
    id: Uuid,
    start: u64,
    hash: u32,
    len: u64,
) -> Result<Pending, ApiError> {
    let (b, i) = slot(e, id)?;
    let root = b.root.clone().ok_or(ApiError::Invalid)?;
    let size = b.manifest.items.get(i).ok_or(ApiError::Invalid)?.size;
    let reserve = b.reserve;
    let f = b.files.get_mut(i).ok_or(ApiError::Invalid)?;
    if f.canceled {
        return Err(ApiError::ReceiptConflict);
    }
    if f.done || f.processing {
        return Err(ApiError::AlreadyReceived);
    }
    if f.writing {
        return Err(ApiError::Busy);
    }
    let end = start.checked_add(len).ok_or(ApiError::Invalid)?;
    let expected = CHUNK.min(size.saturating_sub(start));
    if len == 0 || len > CHUNK {
        return Err(ApiError::Invalid);
    }
    let verify = start < f.offset;
    if verify {
        // Re-selecting a file after a browser reload must prove the entire
        // received prefix. Neither its name nor a short checksum is sufficient.
        if end > f.offset
            || (end == f.offset && hash != f.last_hash)
            || start % CHUNK != 0
            || len != expected
        {
            return Err(ApiError::UploadMismatch);
        }
        if f.stage.is_none() {
            reset(f);
            return Err(ApiError::UploadLost);
        }
    } else if start > f.offset {
        return Err(ApiError::UploadLost);
    } else if len != expected {
        return Err(ApiError::Invalid);
    }
    f.writing = true;
    Ok(Pending {
        file: id,
        start,
        end,
        create: f.stage.is_none(),
        path: f
            .stage
            .clone()
            .unwrap_or_else(|| root.join(format!(".{}.part", f.id))),
        root,
        reserve,
        verify,
        created: false,
        sync: end == size,
        digest: f.digest.clone(),
    })
}
/// The disk part of a chunk. Never called with the lock held.
fn chunk_io(p: &mut Pending, data: &[u8]) -> Result<(), ApiError> {
    use std::io::{ErrorKind, Read};
    let room = |p: &Pending| {
        if crate::paths::free_disk_bytes(&p.root).is_none_or(|v| v < data.len() as u64 + p.reserve)
        {
            return Err(ApiError::StorageFull);
        }
        Ok(())
    };
    if p.verify {
        if !fs::symlink_metadata(&p.path).is_ok_and(|m| m.is_file() && m.len() >= p.end) {
            return Err(ApiError::UploadLost);
        }
        let mut src = fs::File::open(&p.path).map_err(|_| ApiError::UploadLost)?;
        let mut prior = vec![0u8; data.len()];
        src.seek(SeekFrom::Start(p.start))
            .and_then(|_| src.read_exact(&mut prior))
            .map_err(|_| ApiError::UploadLost)?;
        return if prior == data {
            Ok(())
        } else {
            Err(ApiError::UploadMismatch)
        };
    }
    let mut output = if p.create {
        // The folder may have been removed since the approval: create it again.
        fs::create_dir_all(&p.root).map_err(|_| ApiError::UploadLost)?;
        room(p)?;
        let file = match fs::File::create_new(&p.path) {
            Ok(f) => f,
            // The name carries this upload's random id: whatever is there is ours.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let _ = fs::remove_file(&p.path);
                fs::File::create_new(&p.path).map_err(|_| ApiError::UploadLost)?
            }
            Err(_) => return Err(ApiError::UploadLost),
        };
        p.created = true;
        file
    } else {
        room(p)?;
        if !fs::symlink_metadata(&p.path).is_ok_and(|m| m.is_file() && m.len() >= p.start) {
            return Err(ApiError::UploadLost);
        }
        fs::OpenOptions::new()
            .write(true)
            .open(&p.path)
            .map_err(|_| ApiError::UploadLost)?
    };
    output
        .seek(SeekFrom::Start(p.start))
        .and_then(|_| output.write_all(data))
        .map_err(|_| ApiError::StorageFull)?;
    if p.sync {
        output.sync_all().map_err(|_| ApiError::StorageFull)?;
    }
    p.digest.update(data);
    Ok(())
}
/// Applies a finished chunk. Returns the answer and a file to delete after unlocking.
fn chunk_commit(
    e: &mut Exchange,
    p: Pending,
    io: Result<(), ApiError>,
    hash: u32,
) -> (Result<u64, ApiError>, Option<PathBuf>) {
    let orphan = p.created.then(|| p.path.clone());
    let (b, i) = match slot(e, p.file) {
        Ok(found) => found,
        Err(err) => return (Err(err), orphan),
    };
    let Some(f) = b.files.get_mut(i) else {
        return (Err(ApiError::Invalid), orphan);
    };
    f.writing = false;
    if p.created {
        f.stage = Some(p.path.clone());
    }
    if f.canceled {
        return (Err(ApiError::ReceiptConflict), f.stage.take());
    }
    let added = match io {
        // The partial file is gone or unusable: the upload starts over from zero.
        Err(ApiError::UploadLost) => return (Err(ApiError::UploadLost), reset(f)),
        Err(err) => return (Err(err), None),
        Ok(()) if p.verify => 0,
        Ok(()) => {
            f.digest = p.digest;
            f.offset = p.end;
            f.last_hash = hash;
            p.end - p.start
        }
    };
    b.last = Instant::now();
    e.received = e.received.saturating_add(added);
    (Ok(p.end), None)
}
/// Writes one chunk in three steps, so the disk never holds the shared state. A
/// restart at zero after a loss recreates the partial file in the same request.
fn write_chunk<G: DerefMut<Target = Exchange>>(
    lock: impl Fn() -> Result<G, ApiError>,
    id: Uuid,
    start: u64,
    hash: u32,
    data: &[u8],
    io: impl Fn(&mut Pending, &[u8]) -> Result<(), ApiError>,
) -> Result<u64, ApiError> {
    let mut again = start == 0;
    loop {
        let mut p = {
            let mut guard = lock()?;
            chunk_begin(&mut guard, id, start, hash, data.len() as u64)?
        };
        let done = io(&mut p, data);
        let (result, trash) = match lock() {
            Ok(mut e) => chunk_commit(&mut e, p, done, hash),
            Err(err) => (Err(err), p.created.then_some(p.path)),
        };
        if let Some(path) = trash {
            let _ = fs::remove_file(path);
        }
        if again && result == Err(ApiError::UploadLost) {
            again = false;
            continue;
        }
        return result;
    }
}
pub(super) async fn chunk(
    State(s): State<Arc<Server>>,
    Extension(d): Extension<Uuid>,
    Path((id, start, hash)): Path<(Uuid, u64, u32)>,
    data: Bytes,
) -> Result<Json<u64>, ApiError> {
    let server = s.clone();
    let offset = tokio::task::spawn_blocking(move || {
        if data.len() as u64 > CHUNK {
            return Err(ApiError::Invalid);
        }
        // Damaged on the way: the page sends the same chunk again.
        if checksum(&data) != hash {
            return Err(ApiError::UploadLost);
        }
        write_chunk(|| exchange(&server, d), id, start, hash, &data, chunk_io)
    })
    .await
    .map_err(|_| ApiError::Busy)??;
    s.update();
    Ok(Json(offset))
}
pub(super) async fn complete(
    State(s): State<Arc<Server>>,
    Extension(d): Extension<Uuid>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    // Continue the verified commit if a client times out while hashing a large file.
    // Access is checked again before publishing or enqueuing any output.
    tokio::spawn(finish_upload(s, d, id))
        .await
        .map_err(|_| ApiError::Busy)?
}
/// A Workshop plan for a file sent by the phone. Video goes to the hardware encoder the
/// Workshop validated (F6 policy); the CPU only with a reason, such as the MP4 size limit.
fn phone_plan(format: String, limit: Option<u64>, name: String, parts: Vec<Segment>) -> Plan {
    Plan {
        limit: if format == "mp4" { limit } else { None },
        name,
        parts,
        format,
        prefer_gpu: true,
        ..Default::default()
    }
}
/// Why a file could not be moved into place: a full disk or a folder that refuses writes
/// say so; anything else means the partial file itself, and sending it again helps.
fn io_failure(e: &std::io::Error) -> ApiError {
    match e.kind() {
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => {
            ApiError::StorageFull
        }
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem => {
            ApiError::FolderDenied
        }
        _ => ApiError::UploadLost,
    }
}
/// The same, when only the outcome is known (the Workshop's publish reports text): the
/// folder is checked for room and for a test write.
fn publish_failure(root: &FsPath, size: u64) -> ApiError {
    if crate::paths::free_disk_bytes(root).is_some_and(|free| free < size) {
        return ApiError::StorageFull;
    }
    let probe = root.join(format!(".{}.tmp", Uuid::new_v4()));
    match fs::File::create_new(&probe) {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            ApiError::UploadLost
        }
        Err(e) if e.kind() == std::io::ErrorKind::StorageFull => ApiError::StorageFull,
        Err(_) => ApiError::FolderDenied,
    }
}
/// Marks a received file as coming from the internet, as browsers do, so Windows
/// warns before running anything inside it. Volumes without streams just skip it.
/// Returns whether the mark was written (exFAT, FAT32 and some shares have no streams).
pub(super) fn mark_downloaded(path: &FsPath) -> bool {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        fs::write(PathBuf::from(stream), "[ZoneTransfer]\r\nZoneId=3\r\n").is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        true
    }
}
/// Whether files saved in `dir` keep the internet mark: a test file is marked, read back
/// and removed. Outside Windows there is no such mark to lose.
fn marks(dir: &FsPath) -> bool {
    #[cfg(windows)]
    {
        let probe = dir.join(format!(".{}.tmp", Uuid::new_v4()));
        if fs::File::create_new(&probe).is_err() {
            return false;
        }
        let mut stream = probe.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let kept = mark_downloaded(&probe)
            && fs::read_to_string(PathBuf::from(stream)).is_ok_and(|z| z.contains("ZoneId=3"));
        let _ = fs::remove_file(&probe);
        kept
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
        true
    }
}
async fn finish_upload(s: Arc<Server>, d: Uuid, id: Uuid) -> Result<StatusCode, ApiError> {
    let pending = access(&s, d, |e| {
        let (b, i) = slot(e, id)?;
        let item = b.manifest.items.get(i).cloned().ok_or(ApiError::Invalid)?;
        let root = b.root.clone();
        let (req, keep) = (b.manifest.clone(), b.keep.clone());
        let f = b.files.get_mut(i).ok_or(ApiError::Invalid)?;
        if f.canceled {
            return Err(ApiError::ReceiptConflict);
        }
        if f.done {
            return Ok(None);
        }
        if f.processing || f.writing {
            return Err(ApiError::Busy);
        }
        if f.offset != item.size {
            return Err(ApiError::UploadLost);
        }
        let root = root.ok_or(ApiError::Invalid)?;
        f.processing = true;
        Ok(Some((
            req,
            item,
            f.stage.clone(),
            root,
            keep,
            f.digest.clone().finalize(),
        )))
    })?;
    let Some((req, item, stage, root, keep, expected)) = pending else {
        return Ok(StatusCode::NO_CONTENT);
    };
    let plain = req.formats.is_empty();
    let mut created = None;
    let mut bad_part = false;
    let mut unmarked = false;
    let result = async {
        let file = match stage {
            Some(p) => p,
            None if item.size == 0 && plain => {
                let empty = root.join(format!(".{id}.part"));
                let target = empty.clone();
                tokio::task::spawn_blocking(move || {
                    fs::create_dir_all(&root).and_then(|_| fs::File::create_new(&target))
                })
                .await
                .map_err(|_| ApiError::Busy)?
                .map_err(|_| ApiError::UploadLost)?;
                created = Some(empty.clone());
                empty
            }
            None => {
                bad_part = true;
                return Err(ApiError::UploadLost);
            }
        };
        let source = file.clone();
        let size = item.size;
        // What is on disk must be exactly what arrived; otherwise start over.
        let intact = tokio::task::spawn_blocking(move || {
            if !fs::metadata(&source).is_ok_and(|m| m.len() == size) {
                return false;
            }
            let Ok(file) = fs::File::open(&source) else {
                return false;
            };
            // 1 MiB reads: a large file is hashed in far fewer system calls.
            let mut stream = std::io::BufReader::with_capacity(1 << 20, file);
            let mut disk = Sha256::new();
            std::io::copy(&mut stream, &mut disk).is_ok() && disk.finalize() == expected
        })
        .await
        .map_err(|_| ApiError::Busy)?;
        if !intact {
            bad_part = true;
            return Err(ApiError::UploadLost);
        }
        let src = FsPath::new(&item.name);
        let ext = src
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_owned();
        let stem = src
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or(ApiError::Invalid)?
            .to_owned();
        if plain {
            let root = file
                .parent()
                .map(FsPath::to_owned)
                .ok_or(ApiError::Invalid)?;
            let published = tokio::task::spawn_blocking(move || {
                let path = studio::publish(&file, &root, &stem, &ext)
                    .map_err(|_| publish_failure(&root, size))?;
                let marked = mark_downloaded(&path);
                Ok::<_, ApiError>((path, marked))
            })
            .await
            .map_err(|_| ApiError::Busy)??;
            unmarked = !published.1;
            return Ok((Some(published.0), vec![]));
        }
        let root = file
            .parent()
            .map(FsPath::to_owned)
            .ok_or(ApiError::Invalid)?;
        let unique = root.join(format!("{id}.{ext}"));
        let target = unique.clone();
        tokio::task::spawn_blocking(move || crate::paths::publish_exclusive(&file, &target))
            .await
            .map_err(|_| ApiError::Busy)?
            .map_err(|e| io_failure(&e))?;
        let app = s.app.state::<AppState>();
        let result = async {
            // A file the busy PC could not check yet is not a bad file: the page asks again.
            let mut a = studio::probe_checked(&app.bins, unique.clone())
                .await
                .map_err(|e| match e.code {
                    studio::StudioCode::Unchecked => ApiError::Busy,
                    _ => ApiError::Invalid,
                })?;
            if a.duration > 21600. || a.width * a.height > 9000000 {
                return Err(ApiError::Invalid);
            }
            a.streams = Value::Null;
            let cuts = if req.cuts.is_empty() {
                vec![(0., a.duration)]
            } else {
                req.cuts
            };
            let parts = cuts
                .into_iter()
                .map(|(start, end)| Segment {
                    asset: a.clone(),
                    start,
                    end,
                })
                .collect::<Vec<_>>();
            let mut plans = vec![];
            for format in req.formats {
                let p = phone_plan(format, req.limit, stem.clone(), parts.clone());
                // One GIF rule for every origin: `Plan::validate` applies GIF_MAX_SECONDS.
                p.validate().map_err(|_| ApiError::Invalid)?;
                if p.duration() > 21600. {
                    return Err(ApiError::Invalid);
                }
                plans.push(p)
            }
            access(&s, d, |e| {
                slot(e, id)?;
                Ok(())
            })?;
            app.queue
                .add_local(
                    plans,
                    keep.clone().unwrap_or(root),
                    Some(Delivery {
                        device: d,
                        remote: true,
                        temporary: keep.is_none(),
                    }),
                    None,
                )
                .map_err(|_| ApiError::Busy)
        }
        .await;
        if result.is_err() {
            let _ = tokio::fs::remove_file(unique).await;
        }
        Ok((None, result?))
    }
    .await;
    let trash = access(&s, d, |e| {
        if unmarked {
            // The folder lost the internet mark after the approval: warn on the card.
            let batch = slot(e, id)?.0.manifest.id;
            if !e.unmarked.contains(&batch) {
                e.unmarked.push(batch);
            }
        }
        let (b, i) = slot(e, id)?;
        let f = b.files.get_mut(i).ok_or(ApiError::Invalid)?;
        f.processing = false;
        if created.is_some() {
            f.stage = created.clone();
        }
        Ok(match &result {
            Ok((published, jobs)) => {
                f.done = true;
                f.failed = false;
                f.published = published.clone();
                f.jobs = jobs.clone();
                f.stage.take()
            }
            Err(_) if bad_part => reset(f),
            // Not media, or outside the limits: sending it again cannot help.
            Err(ApiError::Invalid) => {
                f.failed = true;
                None
            }
            Err(_) => None,
        })
    });
    if let Ok(Some(p)) = trash {
        let _ = tokio::fs::remove_file(p).await;
    }
    s.update();
    result.map(|_| StatusCode::NO_CONTENT)
}
const RECEIVED: &str = "Boladao - Recebidos";
fn downloads(app: &tauri::AppHandle) -> Option<PathBuf> {
    #[cfg(feature = "local-preview")]
    if let Some(dir) = std::env::var_os("BOLADAO_TEST_DOWNLOADS") {
        return Some(dir.into());
    }
    app.path().download_dir().ok()
}

#[tauri::command]
pub fn receive_default(app: tauri::AppHandle) -> Option<PathBuf> {
    downloads(&app).map(|d| d.join(RECEIVED))
}

/// Path components in lower case, with the drive or share as the first one, so
/// `\\?\C:\x` and `C:\x` compare equal.
fn parts(path: &FsPath) -> Vec<String> {
    use std::path::{Component, Prefix};
    path.components()
        .filter_map(|c| match c {
            Component::Prefix(p) => Some(match p.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                    format!("{}:", char::from(d).to_ascii_lowercase())
                }
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => format!(
                    r"\\{}\{}",
                    server.to_string_lossy(),
                    share.to_string_lossy()
                )
                .to_lowercase(),
                _ => p.as_os_str().to_string_lossy().to_lowercase(),
            }),
            Component::Normal(n) => Some(n.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}
/// System and configuration folders, matched by whole components: "Startup Ideas"
/// or ".github" are fine, "C:\Windows" or "~/.ssh" are not.
fn forbidden(path: &FsPath) -> bool {
    #[cfg(windows)]
    const ROOTS: &[&str] = &[
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "$recycle.bin",
        "system volume information",
        "recovery",
        "boot",
    ];
    #[cfg(not(windows))]
    const ROOTS: &[&str] = &[
        "etc",
        "bin",
        "sbin",
        "usr",
        "lib",
        "lib32",
        "lib64",
        "libx32",
        "boot",
        "proc",
        "sys",
        "dev",
        "run",
        "root",
        "snap",
        "system",
        "library",
        "applications",
    ];
    const ANYWHERE: &[&str] = &[
        "appdata",
        "start menu",
        ".ssh",
        ".gnupg",
        ".git",
        ".config",
        ".local",
        "launchagents",
        "launchdaemons",
    ];
    let mut own = parts(path);
    // macOS keeps `/etc`, `/var` and `/tmp` in `/private`: the real path of a link to `/etc` starts
    // there.
    if cfg!(target_os = "macos") && own.first().is_some_and(|f| f == "private") {
        own.remove(0);
    }
    // Fedora, Arch and openSUSE mount removable disks in /run/media/<user>/<disk>: no folder at
    // the top of the system there.
    let removable = cfg!(target_os = "linux")
        && matches!(own.as_slice(), [run, media, _user, _disk, ..] if run == "run" && media == "media");
    let first = if cfg!(windows) {
        own.get(1)
    } else {
        own.first()
    };
    if !removable && first.is_some_and(|f| ROOTS.contains(&f.as_str()))
        || own.iter().any(|c| ANYWHERE.contains(&c.as_str()))
    {
        return true;
    }
    #[cfg(windows)]
    for var in [
        "SystemRoot",
        "windir",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "ProgramData",
        "APPDATA",
        "LOCALAPPDATA",
    ] {
        if let Some(dir) = std::env::var_os(var) {
            let dir = parts(FsPath::new(&dir));
            if !dir.is_empty() && own.starts_with(&dir) {
                return true;
            }
        }
    }
    false
}
fn validate_folder(root: &FsPath) -> Result<PathBuf, ApiError> {
    // On Linux and macOS the owner's own Downloads is often a link to another disk. The rules
    // below look at where it leads, and that real path is the one used.
    let refused = cfg!(windows) && fs::symlink_metadata(root).is_ok_and(|m| m.is_symlink());
    if !root.is_absolute() || refused {
        return Err(ApiError::FolderMissing);
    }
    let base = root.canonicalize().map_err(|_| ApiError::FolderMissing)?;
    if !base.is_dir() {
        return Err(ApiError::FolderMissing);
    }
    if forbidden(&base)
        || [
            crate::paths::app_config_dir(),
            crate::paths::app_local_dir(),
        ]
        .iter()
        .filter_map(|p| p.canonicalize().ok())
        .any(|p| base.starts_with(p))
    {
        return Err(ApiError::FolderDenied);
    }
    Ok(base)
}

// Compatibility for older desktop callers that supplied a parent directory.
fn destination(root: &FsPath) -> Result<PathBuf, ApiError> {
    let base = validate_folder(root)?;
    if base
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case(RECEIVED))
    {
        return Ok(base);
    }
    let dst = base.join(RECEIVED);
    fs::create_dir_all(&dst).map_err(|_| ApiError::FolderDenied)?;
    if dst.canonicalize().map_err(|_| ApiError::FolderMissing)? != dst {
        return Err(ApiError::FolderDenied);
    }
    Ok(dst)
}
/// The folder for a plain receive: the one in Settings, or the built-in one. A
/// configured folder that vanished is created again and reported (`true`); the app
/// never switches folders silently.
fn receive_target(
    configured: Option<&FsPath>,
    downloads: Option<&FsPath>,
) -> Result<(PathBuf, bool), ApiError> {
    let Some(wanted) = configured else {
        return Ok((
            destination(downloads.ok_or(ApiError::FolderMissing)?)?,
            false,
        ));
    };
    if wanted.is_dir() {
        return Ok((validate_folder(wanted)?, false));
    }
    if !wanted.is_absolute() {
        return Err(ApiError::FolderMissing);
    }
    // Check where the folder really lands before creating anything.
    let resolved = resolve_missing(wanted)?;
    if forbidden(&resolved) {
        return Err(ApiError::FolderDenied);
    }
    fs::create_dir_all(&resolved).map_err(|_| ApiError::FolderMissing)?;
    Ok((validate_folder(&resolved)?, true))
}
/// Where a folder that does not exist yet would be: the real path of its deepest existing
/// ancestor plus the missing names. A missing name that climbs (`..`), is empty or that
/// Windows would rename (trailing dot or space, reserved name) is refused.
fn resolve_missing(wanted: &FsPath) -> Result<PathBuf, ApiError> {
    let mut base = wanted;
    let mut missing = vec![];
    while !base.exists() {
        missing.push(base.file_name().ok_or(ApiError::FolderDenied)?);
        base = base.parent().ok_or(ApiError::FolderMissing)?;
    }
    let mut out = base.canonicalize().map_err(|_| ApiError::FolderMissing)?;
    for name in missing.into_iter().rev() {
        let text = name.to_str().ok_or(ApiError::FolderDenied)?;
        if text.is_empty()
            || text == "."
            || text == ".."
            || crate::paths::sanitize_windows_component(text) != text
        {
            return Err(ApiError::FolderDenied);
        }
        out.push(name);
    }
    Ok(out)
}
// Inspect the explicit selection without issuing a session grant.
#[tauri::command]
pub async fn share_sizes(paths: Vec<PathBuf>) -> Result<Vec<Option<u64>>, String> {
    if paths.is_empty() || paths.len() > 100 {
        return Err(ApiError::Invalid.to_string());
    }
    tauri::async_runtime::spawn_blocking(move || {
        paths
            .iter()
            .map(|p| transfers::Grant::transport(p).map(|g| g.size))
            .collect()
    })
    .await
    .map_err(|_| ApiError::Busy.to_string())
}

#[tauri::command]
pub async fn resolve_link(
    state: tauri::State<'_, AppState>,
    device: Uuid,
    id: Uuid,
    accept: bool,
) -> Result<Option<String>, String> {
    let code = |e: ApiError| e.to_string();
    let server = state
        .mobile
        .0
        .lock()
        .clone()
        .ok_or(code(ApiError::SessionExpired))?;
    let link = {
        let mut access = server.access.lock();
        let session = access
            .session_mut(device)
            .ok_or(code(ApiError::SessionExpired))?;
        // Gone, replaced or past its five minutes: the card shows the link expired.
        let (key, at, _) = session
            .link_review
            .as_ref()
            .ok_or(code(ApiError::ReceiptConflict))?;
        if *key != id || at.elapsed().as_secs() >= 300 {
            return Err(code(ApiError::ReceiptConflict));
        }
        let (key, _, url) = session
            .link_review
            .take()
            .ok_or(code(ApiError::ReceiptConflict))?;
        let state = if accept { "opened" } else { "declined" };
        server.note(session, conversations::link_draft(key, &url, state));
        accept.then_some(url)
    };
    server.update();
    Ok(link)
}
/// Desktop actions on the exchange. Errors are API error codes in plain text (`quota`,
/// `folder_denied`...), never HTTP statuses.
#[tauri::command]
pub async fn exchange_action(
    state: tauri::State<'_, AppState>,
    device: Uuid,
    action: String,
    id: Option<Uuid>,
    folder: Option<PathBuf>,
    destination_path: Option<PathBuf>,
    expected: Option<Vec<Uuid>>,
    keep_copy: Option<bool>,
    paths: Option<Vec<PathBuf>>,
    message: Option<String>,
) -> Result<(), String> {
    let code = |e: ApiError| e.to_string();
    let s = state
        .mobile
        .0
        .lock()
        .clone()
        .ok_or(code(ApiError::SessionExpired))?;
    // Every action names one phone: it must be connected, and only its state is touched
    // (each step below looks it up again by `device`, never another session).
    if s.access.lock().session(device).is_none() {
        return Err(code(ApiError::SessionExpired));
    }
    let limits = Limits::read(&state.settings.read());
    let id_of = |id: Option<Uuid>| id.ok_or(code(ApiError::Invalid));
    let changed = match action.as_str() {
        "download_accept" | "download_decline" => {
            let key = id_of(id)?;
            return super::downloads::decide(
                s,
                device,
                key,
                action == "download_accept",
                expected,
                destination_path,
            )
            .await;
        }
        "reveal" => {
            let path = access(&s, device, |e| {
                let (b, i) = slot(e, id.ok_or(ApiError::Invalid)?)?;
                b.files
                    .get(i)
                    .and_then(|f| f.published.clone())
                    .ok_or(ApiError::FolderMissing)
            })
            .map_err(code)?;
            return tokio::task::spawn_blocking(move || {
                if path.is_file() {
                    crate::paths::reveal_in_explorer(&path)
                } else {
                    Err(ApiError::FolderMissing.to_string())
                }
            })
            .await
            .map_err(|_| code(ApiError::Busy))?;
        }
        "share" => {
            let paths = paths.ok_or(code(ApiError::Invalid))?;
            if paths.is_empty() || paths.len() > 100 {
                return Err(code(ApiError::Invalid));
            }
            // A chosen file that left the disk or cannot be read.
            let grants = tokio::task::spawn_blocking(move || {
                paths
                    .iter()
                    .map(|p| transfers::Grant::transport(p).ok_or(code(ApiError::FolderMissing)))
                    .collect::<Result<Vec<_>, _>>()
            })
            .await
            .map_err(|_| code(ApiError::Busy))??;
            s.share(device, grants, true)
                .map_err(|_| code(ApiError::SessionExpired))?;
            return Ok(());
        }
        "text" => s
            .say(device, message.unwrap_or_default(), "out")
            .map_err(code)?,
        "reject" => {
            let id = id_of(id)?;
            let trash = access(&s, device, |e| Ok(e.dismiss(id, "declined"))).map_err(code)?;
            let known = trash.is_some();
            discard(trash.unwrap_or_default()).await;
            known
        }
        "revoke" => access(&s, device, |e| Ok(e.automatic.take().is_some())).map_err(code)?,
        "cancel_item" => {
            let id = id_of(id)?;
            let (changed, trash) = access(&s, device, |e| cancel_one(e, id)).map_err(code)?;
            discard(trash.into_iter().collect()).await;
            changed
        }
        "approve" | "approve_session" => {
            let id = id_of(id)?;
            let plain = access(&s, device, |e| {
                let b = e
                    .batches
                    .iter()
                    .find(|b| b.manifest.id == id)
                    .ok_or(ApiError::ReceiptConflict)?;
                if let Some(ids) = &expected {
                    if !ids
                        .iter()
                        .copied()
                        .eq(b.files.iter().filter(|f| !f.canceled).map(|f| f.id))
                    {
                        return Err(ApiError::ReceiptConflict);
                    }
                }
                Ok(b.manifest.formats.is_empty())
            })
            .map_err(code)?;
            let configured = state.settings.read().receive_folder.clone();
            let downloads = downloads(&s.app);
            let remember = action == "approve_session";
            let server = s.clone();
            // Folder checks touch the disk: none of them holds the session.
            let recreated = tokio::task::spawn_blocking(move || {
                let (target, recreated) = if let Some(parent) = folder {
                    (Some(destination(&parent)?), None)
                } else if plain || keep_copy == Some(true) {
                    if let Some(path) = destination_path {
                        (Some(validate_folder(&path)?), None)
                    } else {
                        let (path, again) =
                            receive_target(configured.as_deref(), downloads.as_deref())?;
                        (Some(path.clone()), again.then_some(path))
                    }
                } else {
                    (None, None)
                };
                approve(
                    || exchange(&server, device),
                    || others(&server, device),
                    id,
                    target.as_deref(),
                    limits,
                    remember,
                )?;
                Ok::<_, ApiError>(recreated)
            })
            .await
            .map_err(|_| code(ApiError::Busy))?
            .map_err(code)?;
            if let Some(path) = recreated {
                let _ = access(&s, device, |e| {
                    e.recreated.retain(|(b, _)| *b != id);
                    e.recreated.push((id, path));
                    e.recreated.truncate(32);
                    Ok(())
                });
            }
            true
        }
        _ => return Err(code(ApiError::Invalid)),
    };
    // Only a real change reaches the desktop and the phone: a request that was already
    // gone, or a permission that was not given, changes nothing.
    if changed {
        s.update();
    }
    Ok(())
}
pub(super) async fn archive(
    State(s): State<Arc<Server>>,
    Extension(d): Extension<Uuid>,
) -> Result<Json<Uuid>, ApiError> {
    let (files, cancel, own, reserved) = {
        let guard = s.access.lock();
        let session = guard.session(d).ok_or(ApiError::SessionExpired)?;
        if session.exchange.archives.len() >= ARCHIVES {
            return Err(ApiError::Quota);
        }
        (
            session
                .files
                .iter()
                .filter(|g| !session.exchange.archives.contains(&g.path))
                .cloned()
                .collect::<Vec<_>>(),
            session.cancel.clone(),
            session.transfers.clone(),
            // The room the approved uploads of every phone still need.
            guard
                .sessions
                .iter()
                .flat_map(|x| x.exchange.in_flight())
                .collect::<Vec<_>>(),
        )
    };
    // Building it is a transfer of this phone: its own slot, then the shared one, kept
    // until the file is written even if the request gives up first.
    let slots = transfers::admit(false, &own, &s.transfers)?;
    let total = files
        .iter()
        .try_fold(0u64, |n, g| n.checked_add(g.size))
        .ok_or(ApiError::Quota)?;
    if files.len() < 2 {
        return Err(ApiError::Invalid);
    }
    if files.len() > 200 || total > 4 << 30 {
        return Err(ApiError::Quota);
    }
    let dir = crate::paths::app_local_dir()
        .join("mobile")
        .join("archives")
        .join(Uuid::new_v4().to_string());
    let path = dir.join("Boladao.zip");
    tokio::task::spawn_blocking(move || {
        use std::io::Read;
        let _slots = slots;
        fs::create_dir_all(&dir).map_err(|_| ApiError::StorageFull)?;
        let mut need = vec![(storage_volume(&dir), total)];
        need.extend(by_volume(&reserved));
        if let Err(e) = ensure_room(&dir, &need, 256 << 20) {
            let _ = fs::remove_dir(&dir);
            return Err(e);
        }
        let result = (|| {
            let mut zip = zip::ZipWriter::new(
                fs::File::create_new(&path).map_err(|_| ApiError::StorageFull)?,
            );
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored)
                .large_file(true);
            let mut buf = vec![0; 262144];
            for (i, g) in files.into_iter().enumerate() {
                let mut f = fs::File::open(&g.path).map_err(|_| ApiError::Invalid)?;
                if !g.valid(&f.metadata().map_err(|_| ApiError::Invalid)?) {
                    return Err(ApiError::Invalid);
                }
                zip.start_file(
                    format!(
                        "{:03} - {}",
                        i + 1,
                        crate::paths::sanitize_windows_component(&g.name())
                    ),
                    opts,
                )
                .map_err(|_| ApiError::StorageFull)?;
                loop {
                    if cancel.is_cancelled() {
                        return Err(ApiError::SessionExpired);
                    }
                    let n = f.read(&mut buf).map_err(|_| ApiError::Invalid)?;
                    if n == 0 {
                        break;
                    }
                    zip.write_all(&buf[..n])
                        .map_err(|_| ApiError::StorageFull)?;
                }
                if !g.valid(&f.metadata().map_err(|_| ApiError::Invalid)?) {
                    return Err(ApiError::Invalid);
                }
            }
            drop(zip.finish().map_err(|_| ApiError::StorageFull)?);
            let grant = transfers::Grant::transport(&path).ok_or(ApiError::StorageFull)?;
            let id = grant.id;
            let mut guard = s.access.lock();
            let session = guard.session_mut(d).ok_or(ApiError::SessionExpired)?;
            // Another archive of this phone may have finished meanwhile.
            if session.exchange.archives.len() >= ARCHIVES {
                return Err(ApiError::Quota);
            }
            session.exchange.archives.push(path.clone());
            session.files.push(grant);
            Ok(Json(id))
        })();
        if result.is_err() {
            let _ = fs::remove_file(&path);
            let _ = fs::remove_dir(&dir);
        }
        result
    })
    .await
    .map_err(|_| ApiError::Busy)?
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;

    fn request(id: Uuid, items: &[(&str, u64)]) -> Request {
        Request {
            id,
            items: items
                .iter()
                .map(|(name, size)| Item {
                    name: (*name).into(),
                    size: *size,
                })
                .collect(),
            formats: vec![],
            limit: None,
            cuts: vec![],
        }
    }
    fn upload(id: Uuid) -> Upload {
        Upload {
            id,
            offset: 0,
            last_hash: 0,
            digest: Sha256::new(),
            published: None,
            stage: None,
            canceled: false,
            done: false,
            processing: false,
            writing: false,
            failed: false,
            jobs: vec![],
        }
    }
    fn batch(root: Option<&FsPath>, items: &[(&str, u64)]) -> (Batch, Vec<Uuid>) {
        let files = items.iter().map(|_| Uuid::new_v4()).collect::<Vec<_>>();
        (
            Batch {
                manifest: request(Uuid::new_v4(), items),
                files: files.iter().map(|id| upload(*id)).collect(),
                keep: None,
                reserve: 0,
                root: root.map(FsPath::to_owned),
                last: Instant::now(),
            },
            files,
        )
    }
    fn approved(root: &FsPath, items: &[(&str, u64)]) -> (Mutex<Exchange>, Vec<Uuid>) {
        let mut e = Exchange::default();
        let (b, ids) = batch(Some(root), items);
        e.batches.push(b);
        (Mutex::new(e), ids)
    }
    /// A temporary folder the folder rules accept, wherever the repository sits (it may
    /// be under AppData, which the rules refuse). Tried in order: the working folder,
    /// then the user's home (`USERPROFILE` on Windows, `HOME` elsewhere), then the
    /// system temp; the test panics only if all three are protected.
    fn allowed_tmp() -> tempfile::TempDir {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        let candidates = [
            std::env::current_dir().ok(),
            home.map(PathBuf::from),
            Some(std::env::temp_dir()),
        ];
        for base in candidates.into_iter().flatten() {
            if let Ok(dir) = tempfile::tempdir_in(&base) {
                if validate_folder(dir.path()).is_ok() {
                    return dir;
                }
            }
        }
        panic!("no temporary folder outside the protected ones")
    }
    #[test]
    fn a_failed_publication_says_why() {
        use std::io::{Error, ErrorKind};
        assert_eq!(
            io_failure(&Error::from(ErrorKind::StorageFull)),
            ApiError::StorageFull
        );
        assert_eq!(
            io_failure(&Error::from(ErrorKind::PermissionDenied)),
            ApiError::FolderDenied
        );
        assert_eq!(
            io_failure(&Error::from(ErrorKind::Other)),
            ApiError::UploadLost
        );
        let dir = allowed_tmp();
        assert_eq!(
            publish_failure(dir.path(), 1),
            ApiError::UploadLost,
            "with room and permission, the partial file is the problem"
        );
        assert_eq!(publish_failure(dir.path(), u64::MAX), ApiError::StorageFull);
        assert_eq!(
            publish_failure(&dir.path().join("sumiu"), 1),
            ApiError::FolderDenied,
            "a folder it cannot write to"
        );
    }
    fn write(m: &Mutex<Exchange>, id: Uuid, start: u64, data: &[u8]) -> Result<u64, ApiError> {
        write_chunk(|| Ok(m.lock()), id, start, checksum(data), data, chunk_io)
    }
    fn part(m: &Mutex<Exchange>) -> PathBuf {
        m.lock().batches[0].files[0].stage.clone().unwrap()
    }

    #[test]
    fn names() {
        for name in [
            "a/../../file",
            "D:ola",
            "teste.exe",
            "a\u{202e}f.jpg",
            "..",
            "a.lnk",
            "a\\b",
            "a:b",
            "a.txt:Zone.Identifier",
        ] {
            assert!(!safe(name), "{name}")
        }
        for ext in [
            "vbe",
            "jse",
            "wsh",
            "wsf",
            "msc",
            "psm1",
            "chm",
            "hlp",
            "iso",
            "img",
            "vhd",
            "vhdx",
            "xll",
            "scr",
            "cpl",
            "url",
            "appx",
            "msix",
            "library-ms",
            "search-ms",
            "settingcontent-ms",
            "diagcab",
            // F11-1: interpreters and Windows components that open without asking.
            "py",
            "pyw",
            "pyz",
            "pyzw",
            "pyc",
            "pyo",
            "rdp",
            "msu",
            "website",
            "wsb",
            "ppkg",
            "mof",
            "sct",
            "ocx",
            "xbap",
            "jnlp",
            "vsto",
            "theme",
            "themepack",
            "deskthemepack",
            "msh",
            "msh1",
            "msh2",
            "mshxml",
            "msh1xml",
            "msh2xml",
            "ps2",
            "ps2xml",
            "psc1",
            "psc2",
            "pssc",
            "cdxml",
            "mht",
            "mhtml",
            "xla",
            "xlam",
            "ppa",
            "ppam",
            "iqy",
            "slk",
            "dqy",
            "rqy",
        ] {
            assert!(!safe(&format!("arquivo.{ext}")), "{ext}");
            assert!(
                !safe(&format!("ARQUIVO.{}", ext.to_uppercase())),
                "{ext} in capitals"
            );
        }
        // Invisible characters that hide a real extension.
        for hidden in [
            "a.exe\u{feff}",
            "a\u{2060}.pdf",
            "a\u{2064}.pdf",
            "a\u{ad}.pdf",
            "a\u{180e}.pdf",
        ] {
            assert!(!safe(hidden), "{hidden:?}");
        }
        assert!(safe("Férias.zip"));
        assert!(safe("fotos.tar.gz"));
        assert!(safe("imagem.png"));
    }

    #[test]
    fn texts_from_the_phone_have_a_pace_and_a_cap() {
        let mut e = Exchange::default();
        for n in 0..10 {
            assert!(e.set_text(format!("oi {n}"), "in").is_ok(), "burst {n}");
        }
        assert_eq!(
            e.set_text("rápido demais".into(), "in"),
            Err(ApiError::Busy)
        );
        assert!(
            e.set_text("do PC".into(), "out").is_ok(),
            "the PC is not throttled"
        );
        e.texts = TEXTS;
        e.bucket.0 = 10.;
        assert_eq!(e.set_text("mais um".into(), "in"), Err(ApiError::Quota));
        assert_eq!(e.messages.len(), 11);
    }

    #[test]
    fn chunk_edges_have_their_codes() {
        let dir = tempfile::tempdir().unwrap();
        let (m, ids) = approved(dir.path(), &[("a.bin", CHUNK + 4)]);
        let id = ids[0];
        let first = vec![1u8; CHUNK as usize];
        let big = vec![1u8; CHUNK as usize + 1];
        assert_eq!(
            write(&m, id, 1, &first),
            Err(ApiError::UploadLost),
            "offset + 1"
        );
        assert_eq!(write(&m, id, 0, &big), Err(ApiError::Invalid), "CHUNK + 1");
        assert_eq!(write(&m, id, 0, &first), Ok(CHUNK));
        assert_eq!(
            write(&m, id, 0, &first[..10]),
            Err(ApiError::UploadMismatch)
        );
        assert_eq!(write(&m, id, CHUNK, b"tail"), Ok(CHUNK + 4));
        assert_eq!(
            write(&m, id, CHUNK + 4, b"x"),
            Err(ApiError::Invalid),
            "at the end"
        );
    }

    #[test]
    fn network_paths_to_system_folders_are_refused() {
        #[cfg(windows)]
        {
            assert!(forbidden(FsPath::new(r"\\?\UNC\localhost\C$\Windows\Temp")));
            assert!(forbidden(FsPath::new(
                r"\\localhost\c$\Users\a\AppData\Roaming"
            )));
        }
    }

    #[test]
    fn notices_leave_with_their_request() {
        let mut e = Exchange::default();
        let (b, _) = batch(None, &[("a.pdf", 4)]);
        let id = b.manifest.id;
        e.batches.push(b);
        e.unmarked.push(id);
        e.recreated.push((id, PathBuf::from("pasta")));
        assert_eq!(e.dismiss(id, "declined"), Some(vec![]));
        assert!(e.unmarked.is_empty() && e.recreated.is_empty());
        let (old, _) = batch(None, &[("b.pdf", 4)]);
        let later = old.last + Duration::from_secs(1900);
        let old_id = old.manifest.id;
        e.batches.push(old);
        e.unmarked.push(old_id);
        e.expire(later, &mut vec![]);
        assert!(
            e.unmarked.is_empty(),
            "an expired request takes its notice along"
        );
    }

    #[cfg(windows)]
    #[test]
    fn the_approval_knows_whether_the_folder_keeps_the_internet_mark() {
        let dir = allowed_tmp();
        let mut e = Exchange::default();
        let (b, _) = batch(None, &[("a.pdf", 4)]);
        let id = b.manifest.id;
        e.batches.push(b);
        let m = Mutex::new(e);
        let mut limits = Limits::read(&crate::settings::AppSettings::default());
        limits.reserve = 0;
        assert_eq!(
            approve(
                || Ok(m.lock()),
                Vec::new,
                id,
                Some(dir.path()),
                limits,
                false
            ),
            Ok(())
        );
        // An NTFS folder keeps it: no notice.
        assert_eq!(m.lock().desktop_snapshot()["unmarked"], json!([]));
        assert!(marks(dir.path()));
    }

    #[test]
    fn a_phone_conversion_prefers_the_gpu_encoder() {
        let mp4 = phone_plan("mp4".into(), Some(25_000_000), "clipe".into(), vec![]);
        assert!(
            mp4.prefer_gpu,
            "F6 policy: hardware first, CPU only with a reason"
        );
        assert_eq!(mp4.limit, Some(25_000_000));
        let mp3 = phone_plan("mp3".into(), Some(25_000_000), "clipe".into(), vec![]);
        assert!(mp3.prefer_gpu);
        assert_eq!(mp3.limit, None, "the size limit is an MP4 option");
        assert_eq!((mp3.name.as_str(), mp3.format.as_str()), ("clipe", "mp3"));
    }

    #[test]
    fn conversions_accept_exactly_the_workshop_formats() {
        let mut r = request(Uuid::new_v4(), &[("vídeo.mp4", 100)]);
        let workshop = ["mp3", "wav", "gif"];
        for (format, ok) in [("mp3", true), ("wav", true), ("srt", false), ("exe", false)] {
            r.formats = vec![format.into()];
            assert_eq!(allowed(&r, &workshop), ok, "{format}");
        }
    }

    #[test]
    fn automatic_permission_is_not_a_conversion_grant() {
        let tmp = tempfile::tempdir().unwrap();
        let id = Uuid::new_v4();
        let mut e = Exchange::default();
        let req: Request = serde_json::from_value(
            json!({"id":id,"items":[{"name":"vídeo.mp4","size":100}],"formats":["mp3"]}),
        )
        .unwrap();
        e.batches.push(Batch {
            manifest: req,
            files: vec![upload(Uuid::new_v4())],
            keep: None,
            root: None,
            reserve: 0,
            last: Instant::now(),
        });
        let m = Mutex::new(e);
        let limits = Limits::read(&crate::settings::AppSettings::default());
        assert_eq!(
            approve(
                || Ok(m.lock()),
                Vec::new,
                id,
                Some(tmp.path()),
                limits,
                true
            ),
            Err(ApiError::Invalid)
        );
        let e = m.lock();
        assert!(e.automatic.is_none());
        assert!(!e
            .snapshot()
            .to_string()
            .contains(&tmp.path().to_string_lossy().to_string()));
    }

    #[test]
    fn approval_sets_the_folder_within_the_session_budget() {
        let temp = allowed_tmp();
        let mut e = Exchange::default();
        let (b, _) = batch(None, &[("a.pdf", 4)]);
        let id = b.manifest.id;
        e.batches.push(b);
        let m = Mutex::new(e);
        let mut limits = Limits::read(&crate::settings::AppSettings::default());
        limits.reserve = 0;
        let full = Limits {
            session: 3,
            ..limits
        };
        assert_eq!(
            approve(
                || Ok(m.lock()),
                Vec::new,
                id,
                Some(temp.path()),
                full,
                false
            ),
            Err(ApiError::Quota)
        );
        assert_eq!(
            approve(
                || Ok(m.lock()),
                Vec::new,
                id,
                Some(temp.path()),
                limits,
                true
            ),
            Ok(())
        );
        let root = temp.path().canonicalize().unwrap();
        assert_eq!(m.lock().batches[0].root.as_deref(), Some(root.as_path()));
        assert_eq!(m.lock().automatic.as_deref(), Some(root.as_path()));
        assert_eq!(
            approve(
                || Ok(m.lock()),
                Vec::new,
                id,
                Some(temp.path()),
                limits,
                false
            ),
            Err(ApiError::ReceiptConflict),
            "approved meanwhile: the card updates itself"
        );
        assert!(m.lock().roots().contains(&root));
        assert_eq!(
            approve(
                || Ok(m.lock()),
                Vec::new,
                Uuid::new_v4(),
                Some(temp.path()),
                limits,
                false
            ),
            Err(ApiError::ReceiptConflict)
        );
        assert_eq!(
            approve(
                || Ok(m.lock()),
                Vec::new,
                id,
                Some(&temp.path().join("absent")),
                limits,
                false
            ),
            Err(ApiError::ReceiptConflict)
        );
    }

    #[test]
    fn manifest_errors_have_codes() {
        let mut e = Exchange::default();
        let req = request(Uuid::new_v4(), &[("a.pdf", 4)]);
        let (view, _) = add_batch(&mut e, req.clone()).unwrap();
        assert_eq!(view["request"]["id"], json!(req.id));
        assert_eq!(
            add_batch(&mut e, req.clone()).unwrap().0,
            view,
            "a repeated manifest is the same batch"
        );
        let mut other = req.clone();
        other.items[0].size = 5;
        assert_eq!(add_batch(&mut e, other), Err(ApiError::Invalid));
        let gone = e.dismiss(req.id, "canceled").unwrap();
        assert_eq!(gone.len(), 0, "nothing was written yet");
        assert_eq!(
            add_batch(&mut e, req),
            Err(ApiError::ReceiptConflict),
            "a closed request stays closed"
        );
        for _ in 0..12 {
            add_batch(&mut e, request(Uuid::new_v4(), &[("b.pdf", 1)])).unwrap();
        }
        assert_eq!(
            add_batch(&mut e, request(Uuid::new_v4(), &[("c.pdf", 1)])),
            Err(ApiError::Quota)
        );
    }

    #[test]
    fn resume() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Exchange::default();
        let (b, ids) = batch(None, &[("a.pdf", 4)]);
        let id = ids[0];
        e.batches.push(b);
        let m = Mutex::new(e);
        assert_eq!(
            write(&m, id, 0, b"test"),
            Err(ApiError::Invalid),
            "not approved yet"
        );
        assert_eq!(m.lock().reserved(), 0);
        m.lock().batches[0].root = Some(dir.path().to_owned());
        assert_eq!(m.lock().reserved(), 4);
        assert_eq!(
            write(&m, id, 1, b"test"),
            Err(ApiError::UploadLost),
            "ahead of the PC"
        );
        assert_eq!(write(&m, id, 0, b"test"), Ok(4));
        assert_eq!(
            write(&m, id, 0, b"test"),
            Ok(4),
            "the same prefix, proven again"
        );
        assert_eq!(m.lock().reserved(), 0);
        assert_eq!(m.lock().received, 4);
        assert_eq!(
            write_chunk(|| Ok(m.lock()), id, 0, 2, b"test", chunk_io),
            Err(ApiError::UploadMismatch)
        );
        assert_eq!(write(&m, id, 0, b"evil"), Err(ApiError::UploadMismatch));
        assert_eq!(fs::read(part(&m)).unwrap(), b"test");
        let (_, trash) = cancel_one(&mut m.lock(), id).unwrap();
        assert!(trash.is_some_and(|p| fs::remove_file(p).is_ok()));
        assert!(!m.lock().busy());
        assert_eq!(
            write(&m, id, 0, b"test"),
            Err(ApiError::ReceiptConflict),
            "canceled on the PC: the page refreshes the request"
        );
        assert!(m.lock().snapshot()["batches"][0]["files"][0]["canceled"]
            .as_bool()
            .unwrap());
    }

    #[test]
    fn a_vanished_part_is_lost_and_the_upload_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        let size = CHUNK + 3;
        let (m, ids) = approved(dir.path(), &[("filme.mp4", size)]);
        let id = ids[0];
        let first = vec![7u8; CHUNK as usize];
        assert_eq!(write(&m, id, 0, &first), Ok(CHUNK));
        fs::remove_file(part(&m)).unwrap();
        assert_eq!(write(&m, id, CHUNK, b"end"), Err(ApiError::UploadLost));
        assert_eq!(
            m.lock().snapshot()["batches"][0]["files"][0]["offset"],
            json!(0),
            "the page starts over from zero"
        );
        assert_eq!(write(&m, id, 0, &first), Ok(CHUNK));
        assert_eq!(write(&m, id, CHUNK, b"end"), Ok(size));
        assert_eq!(fs::metadata(part(&m)).unwrap().len(), size);
    }

    #[test]
    fn starting_over_at_zero_recreates_a_part_that_vanished_unnoticed() {
        let dir = tempfile::tempdir().unwrap();
        let (m, ids) = approved(dir.path(), &[("a.pdf", 4)]);
        assert_eq!(write(&m, ids[0], 0, b"test"), Ok(4));
        fs::remove_file(part(&m)).unwrap();
        assert_eq!(write(&m, ids[0], 0, b"test"), Ok(4));
        assert_eq!(fs::read(part(&m)).unwrap(), b"test");
    }

    #[test]
    fn a_removed_folder_is_recreated_for_the_first_chunk() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join(Uuid::new_v4().to_string());
        fs::create_dir(&root).unwrap();
        let (m, ids) = approved(&root, &[("a.pdf", 4)]);
        fs::remove_dir(&root).unwrap();
        assert_eq!(write(&m, ids[0], 0, b"test"), Ok(4));
        assert!(root.is_dir());
    }

    #[test]
    fn the_status_answers_while_two_chunks_are_written() {
        let dir = tempfile::tempdir().unwrap();
        let (m, ids) = approved(dir.path(), &[("a.bin", 4), ("b.bin", 4)]);
        let gate = Barrier::new(3);
        std::thread::scope(|scope| {
            let writers = ids
                .iter()
                .map(|id| {
                    let (m, gate, id) = (&m, &gate, *id);
                    scope.spawn(move || {
                        write_chunk(
                            || Ok(m.lock()),
                            id,
                            0,
                            checksum(b"data"),
                            b"data",
                            |p, d| {
                                gate.wait();
                                gate.wait();
                                chunk_io(p, d)
                            },
                        )
                    })
                })
                .collect::<Vec<_>>();
            gate.wait();
            let status = m
                .try_lock_for(Duration::from_secs(5))
                .expect("a disk write must not hold the shared state")
                .snapshot();
            assert_eq!(status["batches"][0]["files"].as_array().unwrap().len(), 2);
            gate.wait();
            for w in writers {
                assert_eq!(w.join().unwrap(), Ok(4));
            }
        });
        assert_eq!(m.lock().received, 8);
    }

    #[test]
    fn one_file_takes_one_write_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let (m, ids) = approved(dir.path(), &[("a.bin", 4)]);
        let r = write_chunk(
            || Ok(m.lock()),
            ids[0],
            0,
            checksum(b"data"),
            b"data",
            |p, d| {
                assert_eq!(write(&m, ids[0], 0, b"data"), Err(ApiError::Busy));
                chunk_io(p, d)
            },
        );
        assert_eq!(r, Ok(4));
    }

    #[test]
    fn canceling_during_a_write_discards_the_part() {
        let dir = tempfile::tempdir().unwrap();
        let (m, ids) = approved(dir.path(), &[("a.bin", 4)]);
        let r = write_chunk(
            || Ok(m.lock()),
            ids[0],
            0,
            checksum(b"data"),
            b"data",
            |p, d| {
                let (_, trash) = cancel_one(&mut m.lock(), ids[0]).unwrap();
                assert!(trash.is_none(), "the writer removes its own part");
                chunk_io(p, d)
            },
        );
        assert_eq!(r, Err(ApiError::ReceiptConflict));
        assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    }

    #[test]
    fn every_received_file_is_reported_to_the_conversation() {
        let dir = tempfile::tempdir().unwrap();
        let mut e = Exchange::default();
        let (b, ids) = batch(None, &[("a.pdf", 4), ("b.pdf", 5), ("c.pdf", 6)]);
        let batch_id = b.manifest.id;
        e.batches.push(b);
        let drafts = e.journal(false);
        assert_eq!(drafts.len(), 3);
        assert!(drafts.iter().all(|d| d.kind == "file"
            && d.direction == "in"
            && d.state == "pending"
            && d.r#ref.as_deref() == Some(batch_id.to_string().as_str())));
        assert_eq!(
            (drafts[1].title.as_str(), drafts[1].size),
            ("b.pdf", Some(5))
        );
        e.batches[0].root = Some(dir.path().to_owned());
        e.batches[0].files[1].canceled = true;
        e.batches[0].files[2].done = true;
        e.batches[0].files[2].published = Some(dir.path().join("c.pdf"));
        let states = e
            .journal(false)
            .into_iter()
            .map(|d| (d.state, d.path))
            .collect::<Vec<_>>();
        assert_eq!(states[0], ("receiving", None));
        assert_eq!(states[1], ("canceled", None));
        assert_eq!(states[2].0, "received");
        assert!(states[2].1.as_deref().is_some_and(|p| p.ends_with("c.pdf")));
        assert_eq!(e.journal(true)[0].state, "waiting", "the phone is away");
        e.batches[0].files[0].processing = true;
        assert_eq!(e.journal(false)[0].state, "publishing");
        e.batches[0].files[0].processing = false;
        assert_eq!(e.dismiss(batch_id, "declined"), Some(vec![]));
        let ended = e.journal(false);
        assert_eq!(ended.len(), 1, "only the unfinished file changes");
        assert_eq!(
            (ended[0].id.clone(), ended[0].state),
            (ids[0].to_string(), "declined")
        );
        assert!(e.journal(false).is_empty());
        let m = Mutex::new(e);
        assert_eq!(
            write(&m, ids[0], 0, b"test"),
            Err(ApiError::ReceiptConflict),
            "a file of a request closed on the PC"
        );
        assert_eq!(
            write(&m, Uuid::new_v4(), 0, b"test"),
            Err(ApiError::UploadLost)
        );
    }

    #[test]
    fn forbidden_folders_are_matched_by_whole_components() {
        #[cfg(windows)]
        let (blocked, allowed) = (
            vec![
                r"C:\Windows",
                r"C:\Windows\System32",
                r"\\?\C:\Windows\Temp",
                r"D:\Program Files\App",
                r"C:\Program Files (x86)",
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\StartUp",
                r"C:\Users\a\AppData\Roaming\App",
                r"C:\Users\a\.ssh",
                r"C:\Users\a\projeto\.git",
                r"C:\Users\a\.config\app",
            ],
            vec![
                r"D:\Projetos\Windows",
                r"C:\Users\a\Documents\Startup Ideas",
                r"C:\Program Files Backup",
                r"C:\Users\a\.github",
                r"C:\Users\a\Downloads\Boladao - Recebidos",
                r"\\?\D:\Músicas",
            ],
        );
        #[cfg(unix)]
        let (blocked, allowed) = (
            vec![
                "/etc",
                "/etc/cron.d",
                "/usr/local/bin",
                "/home/a/.config/autostart",
                "/home/a/.ssh",
                "/home/a/x/.git",
                "/boot",
                "/System/Library",
                "/run/user/1000",
                "/run/media",
                "/run/media/ana",
                "/run/media/ana/HD/.ssh",
                #[cfg(target_os = "macos")]
                "/private/etc",
                #[cfg(target_os = "macos")]
                "/private/etc/cups",
            ],
            vec![
                "/home/a/Startup",
                "/home/a/Música",
                "/home/a/.github",
                "/media/pendrive",
                "/home/a/windows",
                #[cfg(target_os = "linux")]
                "/run/media/ana/HD externo/Recebidos",
                #[cfg(target_os = "linux")]
                "/run/media/ana/Library/Library",
                #[cfg(target_os = "macos")]
                "/private/var/folders/zz/zyx/T/Recebidos",
            ],
        );
        for p in blocked {
            assert!(forbidden(FsPath::new(p)), "{p}");
        }
        for p in allowed {
            assert!(!forbidden(FsPath::new(p)), "{p}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_judged_and_used_by_where_it_leads() {
        use std::os::unix::fs::symlink;
        let temp = allowed_tmp();
        let disk = temp.path().join("disco");
        fs::create_dir(&disk).unwrap();
        let downloads = temp.path().join("Downloads");
        symlink(&disk, &downloads).unwrap();
        let real = disk.canonicalize().unwrap();
        assert_eq!(
            receive_target(None, Some(&downloads)),
            Ok((real.join(RECEIVED), false))
        );
        assert_eq!(validate_folder(&downloads), Ok(real));
        let trap = temp.path().join("Musicas");
        symlink("/etc", &trap).unwrap();
        assert_eq!(validate_folder(&trap), Err(ApiError::FolderDenied));
        let ssh = temp.path().join(".ssh");
        fs::create_dir(&ssh).unwrap();
        let hidden = temp.path().join("Fotos");
        symlink(&ssh, &hidden).unwrap();
        assert_eq!(validate_folder(&hidden), Err(ApiError::FolderDenied));
    }

    #[test]
    fn a_missing_receive_folder_is_created_again_and_reported() {
        let temp = allowed_tmp();
        let downloads = temp.path().join("Downloads");
        let chosen = temp.path().join("Escolhida");
        fs::create_dir(&downloads).unwrap();
        fs::create_dir(&chosen).unwrap();
        let canonical = chosen.canonicalize().unwrap();
        assert_eq!(
            receive_target(Some(&chosen), Some(&downloads)),
            Ok((canonical.clone(), false))
        );
        fs::remove_dir(&chosen).unwrap();
        assert_eq!(
            receive_target(Some(&chosen), Some(&downloads)),
            Ok((canonical, true)),
            "the configured folder comes back, with a notice"
        );
        assert!(chosen.is_dir());
        let path = receive_target(None, Some(&downloads)).unwrap();
        assert_eq!(path.0.file_name().unwrap(), RECEIVED);
        assert!(
            !path.1,
            "creating the built-in folder the first time is silent"
        );
        let hidden = temp.path().join(".ssh").join("x");
        assert_eq!(
            receive_target(Some(&hidden), Some(&downloads)),
            Err(ApiError::FolderDenied)
        );
        assert!(!hidden.exists());
        assert_eq!(receive_target(None, None), Err(ApiError::FolderMissing));
    }

    #[test]
    fn a_missing_folder_is_checked_before_anything_is_created() {
        let temp = allowed_tmp();
        let downloads = temp.path().join("Downloads");
        fs::create_dir(&downloads).unwrap();
        let climbs = temp
            .path()
            .join("nova")
            .join("..")
            .join("..")
            .join(".ssh")
            .join("x");
        assert_eq!(
            receive_target(Some(&climbs), Some(&downloads)),
            Err(ApiError::FolderDenied)
        );
        let dotted = temp.path().join(".ssh.").join("x");
        assert_eq!(
            receive_target(Some(&dotted), Some(&downloads)),
            Err(ApiError::FolderDenied)
        );
        let entries = fs::read_dir(temp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>();
        assert_eq!(entries, ["Downloads"], "no folder was created");
        #[cfg(windows)]
        {
            // Windows drops a trailing dot: "ProgramData." is ProgramData.
            let system = PathBuf::from(format!(r"C:\ProgramData.\boladao-f7-{}", Uuid::new_v4()));
            assert_eq!(
                receive_target(Some(&system), Some(&downloads)),
                Err(ApiError::FolderDenied)
            );
            assert!(!PathBuf::from(r"C:\ProgramData")
                .join(system.file_name().unwrap())
                .exists());
        }
    }

    #[test]
    fn a_late_chunk_of_an_expired_request_is_a_change_on_the_pc() {
        let dir = tempfile::tempdir().unwrap();
        let (m, ids) = approved(dir.path(), &[("a.pdf", 4)]);
        let last = m.lock().batches[0].last;
        let mut trash = vec![];
        assert!(!m
            .lock()
            .expire(last + Duration::from_secs(1799), &mut trash));
        assert!(m
            .lock()
            .expire(last + Duration::from_secs(1900), &mut trash));
        assert_eq!(
            write(&m, ids[0], 0, b"test"),
            Err(ApiError::ReceiptConflict)
        );
    }

    #[tokio::test]
    async fn desktop_helpers_answer_with_codes() {
        assert_eq!(share_sizes(vec![]).await, Err("invalid".into()));
        assert_eq!(
            share_sizes(vec![PathBuf::from("x"); 101]).await,
            Err("invalid".into())
        );
    }

    #[test]
    fn folder_problems_have_desktop_codes() {
        let temp = allowed_tmp();
        assert_eq!(
            validate_folder(&temp.path().join("absent")),
            Err(ApiError::FolderMissing)
        );
        assert_eq!(
            validate_folder(FsPath::new("relativa")),
            Err(ApiError::FolderMissing)
        );
        let ssh = temp.path().join(".ssh");
        fs::create_dir(&ssh).unwrap();
        assert_eq!(validate_folder(&ssh), Err(ApiError::FolderDenied));
        assert_eq!(ApiError::FolderDenied.to_string(), "folder_denied");
        assert_eq!(ApiError::Quota.to_string(), "quota");
    }

    #[cfg(windows)]
    #[test]
    fn received_files_are_marked_as_coming_from_the_internet() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("foto.jpg");
        fs::write(&file, b"jpg").unwrap();
        mark_downloaded(&file);
        let mut stream = file.clone().into_os_string();
        stream.push(":Zone.Identifier");
        let zone = fs::read_to_string(PathBuf::from(stream)).unwrap();
        assert!(zone.contains("[ZoneTransfer]") && zone.contains("ZoneId=3"));
        assert_eq!(fs::read(&file).unwrap(), b"jpg");
    }

    #[test]
    fn separate_volume_budgets_and_unknown_mounts() {
        let pending = vec![
            (Some("first".into()), 13),
            (Some("second".into()), 59),
            (Some("first".into()), 7),
            (None, 3),
        ];
        assert_eq!(reserved_bytes(&pending, Some("first")), 23);
        assert_eq!(reserved_bytes(&pending, Some("second")), 62);
        assert_eq!(reserved_bytes(&pending, None), 82);
        let root = tempfile::tempdir().unwrap();
        let sub = root.path().join("pasta com acento á");
        fs::create_dir(&sub).unwrap();
        let key = storage_volume(root.path()).unwrap();
        assert_eq!(storage_volume(&sub), Some(key));
        assert_eq!(
            ensure_room(&sub, &[(None, u64::MAX)], 1),
            Err(ApiError::StorageFull)
        );
    }

    #[test]
    fn receive_folder_is_exact_and_legacy_parent_is_idempotent() {
        let temp = allowed_tmp();
        let path = destination(temp.path()).unwrap();
        assert_eq!(path.file_name().unwrap(), RECEIVED);
        assert_eq!(destination(&path).unwrap(), path);
        assert_eq!(
            validate_folder(temp.path()).unwrap(),
            temp.path().canonicalize().unwrap()
        );
        assert!(validate_folder(&temp.path().join("absent")).is_err());
    }

    #[test]
    fn only_a_real_change_asks_for_an_update() {
        let mut e = Exchange::default();
        // A repeated manifest gives back the same request and changes nothing.
        let req = request(Uuid::new_v4(), &[("a.pdf", 4), ("b.pdf", 4)]);
        let (first, new) = add_batch(&mut e, req.clone()).unwrap();
        assert!(new);
        assert_eq!(add_batch(&mut e, req.clone()), Ok((first, false)));
        // An unknown request answers the same to the phone, and changes nothing.
        assert_eq!(e.dismiss(Uuid::new_v4(), "canceled"), None);
        // Canceling a file twice: only the first time is a change.
        let file = e.batches[0].files[0].id;
        assert_eq!(cancel_one(&mut e, file), Ok((true, None)));
        assert_eq!(cancel_one(&mut e, file), Ok((false, None)));
        // Clearing a note that is not there changes nothing; a text, or clearing it, does.
        assert_eq!(e.set_text(String::new(), "in"), Ok((false, None)));
        let (changed, id) = e.set_text("oi".into(), "in").unwrap();
        assert!(changed && id.is_some());
        assert_eq!(e.set_text(String::new(), "out"), Ok((true, None)));
        // The known request leaves, once.
        assert_eq!(e.dismiss(req.id, "canceled"), Some(vec![]));
        assert_eq!(e.dismiss(req.id, "canceled"), None, "already gone");
    }

    /// Phones connected at once, each with a fresh session.
    fn phones(n: usize) -> (Mutex<Access>, Vec<Uuid>) {
        let mut access = Access::default();
        let ids = (0..n).map(|_| Uuid::new_v4()).collect::<Vec<_>>();
        for id in &ids {
            access.sessions.push(Session::new(
                *id,
                Uuid::new_v4().to_string(),
                "Celular".into(),
                Uuid::new_v4().to_string(),
                CancellationToken::new(),
            ));
        }
        (Mutex::new(access), ids)
    }

    #[test]
    fn the_room_kept_free_on_disk_counts_the_uploads_of_every_phone() {
        let dir = allowed_tmp();
        let (m, ids) = phones(3);
        let (a, b, c) = (ids[0], ids[1], ids[2]);
        let mut limits = Limits::read(&crate::settings::AppSettings::default());
        limits.reserve = 0;
        // B is receiving a file larger than any disk: what is left of it holds the disk
        // for everyone, since the disk is one.
        let (big, files) = batch(Some(dir.path()), &[("grande.bin", u64::MAX / 2)]);
        exchange_of(&m, b).unwrap().batches.push(big);
        assert!(elsewhere(&m.lock(), b).is_empty(), "nobody counts twice");
        assert_eq!(
            elsewhere(&m.lock(), a),
            vec![(dir.path().to_owned(), u64::MAX / 2, None, 0)]
        );
        let ask = |phone: Uuid| {
            let (asked, _) = batch(None, &[("a.pdf", 4)]);
            let id = asked.manifest.id;
            exchange_of(&m, phone).unwrap().batches.push(asked);
            approve(
                || exchange_of(&m, phone),
                || elsewhere(&m.lock(), phone),
                id,
                Some(dir.path()),
                limits,
                false,
            )
        };
        assert_eq!(ask(a), Err(ApiError::StorageFull));
        assert_eq!(ask(c), Err(ApiError::StorageFull));
        // B's file ends: its room is free for the others again.
        exchange_of(&m, b).unwrap().batches[0].files[0].canceled = true;
        // The quota per connection stays each phone's own (Settings: "Por conexão").
        exchange_of(&m, b).unwrap().received = u64::MAX;
        assert_eq!(ask(a), Ok(()));
        assert_eq!(ask(c), Ok(()));
        assert_eq!(
            exchange_of(&m, b).unwrap().batches[0].files[0].id,
            files[0],
            "B's request is still B's"
        );
    }

    #[test]
    fn ending_one_phone_keeps_everything_of_the_others() {
        let base = tempfile::tempdir().unwrap();
        let (m, ids) = phones(3);
        let mut made = vec![];
        for phone in &ids {
            // A conversion folder with a partial file, and an archive, for each phone.
            let root = base
                .path()
                .join("incoming")
                .join(Uuid::new_v4().to_string());
            fs::create_dir_all(&root).unwrap();
            let (mut own, files) = batch(Some(&root), &[("vídeo.mp4", 10)]);
            let part = root.join(format!(".{}.part", files[0]));
            fs::write(&part, b"12345").unwrap();
            own.files[0].stage = Some(part.clone());
            own.files[0].offset = 5;
            let zip = base
                .path()
                .join("archives")
                .join(Uuid::new_v4().to_string())
                .join("Boladao.zip");
            fs::create_dir_all(zip.parent().unwrap()).unwrap();
            fs::write(&zip, b"zip").unwrap();
            let mut e = exchange_of(&m, *phone).unwrap();
            e.batches.push(own);
            e.archives.push(zip.clone());
            made.push((root, part, zip));
        }
        // B, paired between A and C, ends.
        let ended = m.lock().take(ids[1]);
        // The session leaves the lock first; its files go when it is dropped.
        drop(ended);
        let (b_root, b_part, b_zip) = made.remove(1);
        assert!(
            !b_part.exists() && !b_zip.exists(),
            "B's own files leave with it"
        );
        for (phone, (root, part, zip)) in [ids[0], ids[2]].iter().zip(&made) {
            assert!(part.exists() && zip.exists() && root.is_dir());
            let e = exchange_of(&m, *phone).unwrap();
            assert_eq!(e.batches.len(), 1);
            assert_eq!(e.batches[0].files[0].offset, 5);
            assert_eq!(e.batches[0].files[0].stage.as_deref(), Some(part.as_path()));
            assert_eq!(&e.archives, &[zip.clone()]);
        }
        // The cleanup still protects the folders of A and C, and only B's empty ones go.
        let live = transfers::live_roots(&m.lock());
        assert_eq!(live, vec![made[0].0.clone(), made[1].0.clone()]);
        transfers::sweep(
            base.path(),
            &|p| live.iter().any(|r| r == p),
            false,
            Duration::ZERO,
        );
        assert!(!b_root.exists() && !b_zip.parent().unwrap().exists());
        assert!(made
            .iter()
            .all(|(_, part, zip)| part.exists() && zip.exists()));
    }

    #[test]
    fn an_id_of_another_phone_answers_as_a_random_one() {
        let dir = allowed_tmp();
        let (m, ids) = phones(2);
        let (a, b) = (ids[0], ids[1]);
        let (of_b, files) = batch(Some(dir.path()), &[("b.pdf", 4)]);
        let (batch_b, file_b, closed_b) = (of_b.manifest.id, files[0], Uuid::new_v4());
        {
            let mut e = exchange_of(&m, b).unwrap();
            e.batches.push(of_b);
            e.closed_files.push_back(closed_b);
        }
        let random = Uuid::new_v4();
        let data = b"1234";
        let chunk = |phone: Uuid, id: Uuid| {
            write_chunk(
                || exchange_of(&m, phone),
                id,
                0,
                checksum(data),
                data,
                chunk_io,
            )
        };
        let cancel = |id: Uuid| cancel_one(&mut exchange_of(&m, a).unwrap(), id);
        assert_eq!(
            chunk(b, closed_b),
            Err(ApiError::ReceiptConflict),
            "B itself knows it closed"
        );
        for id in [file_b, closed_b] {
            assert_eq!(chunk(a, id), chunk(a, random));
            assert_eq!(cancel(id), cancel(random));
        }
        assert_eq!(chunk(a, random), Err(ApiError::UploadLost));
        // B's request, asked by A: not there, like any other.
        let mut limits = Limits::read(&crate::settings::AppSettings::default());
        limits.reserve = 0;
        let approve_by_a = |id: Uuid| {
            approve(
                || exchange_of(&m, a),
                || elsewhere(&m.lock(), a),
                id,
                Some(dir.path()),
                limits,
                false,
            )
        };
        assert_eq!(approve_by_a(batch_b), approve_by_a(random));
        assert_eq!(approve_by_a(random), Err(ApiError::ReceiptConflict));
        assert!(exchange_of(&m, a)
            .unwrap()
            .dismiss(batch_b, "canceled")
            .is_none());
        // The same request id sent by A is a new request of A.
        add_batch(
            &mut exchange_of(&m, a).unwrap(),
            request(batch_b, &[("a.pdf", 1)]),
        )
        .unwrap();
        let e = exchange_of(&m, b).unwrap();
        assert_eq!(e.batches.len(), 1);
        let f = &e.batches[0].files[0];
        assert!(
            !f.canceled && f.offset == 0 && f.stage.is_none(),
            "B untouched"
        );
        assert!(!e.closed.contains(&batch_b));
        drop(e);
        assert_eq!(
            fs::read_dir(dir.path()).unwrap().count(),
            0,
            "nothing written"
        );
        assert_eq!(
            exchange_of(&m, Uuid::new_v4()).err(),
            Some(ApiError::SessionExpired)
        );
    }
}
