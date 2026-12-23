//! Only session-scoped grants cross the LAN. Delivery IDs persisted in the queue are
//! routing labels, never credentials. A new pairing always creates a different label.
pub mod conversations;
pub mod exchange;
mod pairing;
mod routes;
mod transfers;
pub(crate) use transfers::range as parse_range;
pub use transfers::{cleanup, image_type, is_media, mark_completed};
mod downloads;
use crate::{
    ipc::AppState,
    job::{Job, JobState},
};
use axum::http::StatusCode;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    net::Ipv4Addr,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// The only error body of `/api/v1/*` is `{"code": ...}`. The page translates the
/// code, never the HTTP status, so each status here is informational.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code)] // Some codes belong to the download routes and are emitted there.
enum ApiError {
    PairingInvalid,
    PairingWait,
    /// Wrong guesses added up: pairing waits for "new code" on the PC.
    PairingLocked,
    SessionExpired,
    DeviceTaken,
    AnalysisExpired,
    ArtworkExpired,
    ArtworkLimit,
    ReceiptConflict,
    AlreadyReceived,
    UploadLost,
    UploadMismatch,
    StorageFull,
    Quota,
    UnsupportedLink,
    Drm,
    ProviderLogin,
    ProviderBusy,
    ProbeFailed,
    Busy,
    GameMode,
    Invalid,
    /// Desktop only (`exchange_action`): the folder cannot be written or is a system one.
    FolderDenied,
    /// Desktop only: the folder does not exist or cannot be reached.
    FolderMissing,
}
impl ApiError {
    #[cfg(test)]
    const ALL: [ApiError; 24] = [
        Self::PairingInvalid,
        Self::PairingWait,
        Self::PairingLocked,
        Self::SessionExpired,
        Self::DeviceTaken,
        Self::AnalysisExpired,
        Self::ArtworkExpired,
        Self::ArtworkLimit,
        Self::ReceiptConflict,
        Self::AlreadyReceived,
        Self::UploadLost,
        Self::UploadMismatch,
        Self::StorageFull,
        Self::Quota,
        Self::UnsupportedLink,
        Self::Drm,
        Self::ProviderLogin,
        Self::ProviderBusy,
        Self::ProbeFailed,
        Self::Busy,
        Self::GameMode,
        Self::Invalid,
        Self::FolderDenied,
        Self::FolderMissing,
    ];
    fn code(self) -> &'static str {
        match self {
            Self::PairingInvalid => "pairing_invalid",
            Self::PairingWait => "pairing_wait",
            Self::PairingLocked => "pairing_locked",
            Self::SessionExpired => "session_expired",
            Self::DeviceTaken => "device_taken",
            Self::AnalysisExpired => "analysis_expired",
            Self::ArtworkExpired => "artwork_expired",
            Self::ArtworkLimit => "artwork_limit",
            Self::ReceiptConflict => "receipt_conflict",
            Self::AlreadyReceived => "already_received",
            Self::UploadLost => "upload_lost",
            Self::UploadMismatch => "upload_mismatch",
            Self::StorageFull => "storage_full",
            Self::Quota => "quota",
            Self::UnsupportedLink => "unsupported_link",
            Self::Drm => "drm",
            Self::ProviderLogin => "provider_login",
            Self::ProviderBusy => "provider_busy",
            Self::ProbeFailed => "probe_failed",
            Self::Busy => "busy",
            Self::GameMode => "game_mode",
            Self::Invalid => "invalid",
            Self::FolderDenied => "folder_denied",
            Self::FolderMissing => "folder_missing",
        }
    }
    fn status(self) -> StatusCode {
        match self {
            Self::PairingInvalid | Self::SessionExpired => StatusCode::UNAUTHORIZED,
            Self::PairingWait | Self::ArtworkLimit | Self::Busy | Self::GameMode => {
                StatusCode::TOO_MANY_REQUESTS
            }
            Self::DeviceTaken
            | Self::ReceiptConflict
            | Self::AlreadyReceived
            | Self::UploadMismatch => StatusCode::CONFLICT,
            Self::AnalysisExpired | Self::ArtworkExpired | Self::UploadLost => StatusCode::GONE,
            Self::StorageFull => StatusCode::INSUFFICIENT_STORAGE,
            Self::Quota => StatusCode::PAYLOAD_TOO_LARGE,
            Self::ProviderLogin => StatusCode::FAILED_DEPENDENCY,
            Self::ProviderBusy => StatusCode::SERVICE_UNAVAILABLE,
            Self::ProbeFailed => StatusCode::BAD_GATEWAY,
            Self::UnsupportedLink | Self::Drm | Self::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
            Self::FolderDenied => StatusCode::FORBIDDEN,
            Self::PairingLocked => StatusCode::LOCKED,
            Self::FolderMissing => StatusCode::NOT_FOUND,
        }
    }
    /// Code for an error that left a handler without one (extractor rejections,
    /// routes not converted yet). Every API error keeps its code.
    fn fallback(status: StatusCode) -> Self {
        match status {
            StatusCode::UNAUTHORIZED => Self::SessionExpired,
            StatusCode::TOO_MANY_REQUESTS => Self::Busy,
            StatusCode::INSUFFICIENT_STORAGE => Self::StorageFull,
            StatusCode::FAILED_DEPENDENCY => Self::ProviderLogin,
            StatusCode::SERVICE_UNAVAILABLE => Self::ProviderBusy,
            StatusCode::BAD_GATEWAY => Self::ProbeFailed,
            s if s.is_server_error() => Self::Busy,
            _ => Self::Invalid,
        }
    }
}
/// The code alone: what `exchange_action` rejects with on the desktop.
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.code())
    }
}
impl axum::response::IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (self.status(), axum::Json(json!({"code":self.code()}))).into_response()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Delivery {
    pub device: Uuid,
    #[serde(default)]
    pub temporary: bool,
    #[serde(default)]
    pub remote: bool,
}
impl Delivery {
    pub fn prepare(&self, id: Uuid, spec: &mut crate::spec::DownloadSpec) {
        if self.temporary {
            spec.output_root = temp_dir(id)
        }
    }
}
fn temp_dir(id: Uuid) -> PathBuf {
    crate::paths::app_local_dir()
        .join("mobile")
        .join("transfers")
        .join(id.to_string())
}

struct Session {
    exchange: exchange::Exchange,
    id: Uuid,
    cookie: String,
    view_id: Uuid,
    device: String,
    last: Instant,
    files: Vec<transfers::Grant>,
    sample: Option<(Instant, transfers::Grant)>,
    artwork: HashMap<Uuid, Instant>,
    cursors: HashMap<Uuid, downloads::Cursor>,
    requests: HashMap<Uuid, downloads::Receipt>,
    link_review: Option<(Uuid, Instant, String)>,
    pending: HashMap<Uuid, (Instant, crate::probe::ProbeResult)>,
    cancel: CancellationToken,
    /// The conversation this phone belongs to, once identified.
    phone: Option<conversations::Phone>,
    /// When it paired, in ms since the epoch (UTC).
    since: i64,
    /// This phone's share of `Server::uploads` (phone to PC, PUT).
    uploads: Arc<Semaphore>,
    /// This phone's share of `Server::transfers` (PC to phone).
    transfers: Arc<Semaphore>,
    /// This phone's share of `Server::events` (event streams and long waits).
    events: Arc<Semaphore>,
    /// SHA-256 of the page's `device_key` (or a random one without it), known from the
    /// pairing on: the same browser pairing again replaces this session (B5).
    key_hash: String,
}
impl Session {
    /// A session that has just paired: nothing shared yet, all its slots free.
    fn new(
        id: Uuid,
        cookie: String,
        device: String,
        key_hash: String,
        cancel: CancellationToken,
    ) -> Self {
        Self {
            exchange: Default::default(),
            id,
            cookie,
            view_id: Uuid::new_v4(),
            device,
            last: Instant::now(),
            files: vec![],
            sample: None,
            artwork: HashMap::new(),
            cursors: HashMap::new(),
            requests: HashMap::new(),
            link_review: None,
            pending: HashMap::new(),
            cancel,
            phone: None,
            since: chrono::Utc::now().timestamp_millis(),
            uploads: Arc::new(Semaphore::new(PHONE_UPLOADS)),
            transfers: Arc::new(Semaphore::new(PHONE_TRANSFERS)),
            events: Arc::new(Semaphore::new(PHONE_EVENTS)),
            key_hash,
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        self.cancel.cancel()
    }
}
/// Phones connected at the same time, at most.
pub(crate) const MAX_PHONES: usize = 4;
/// Slots per phone and for all phones together. Fixed: none depends on how many phones
/// are connected, so no answer tells a phone about the others (M2). Each total fits every
/// phone's own share, so no phone ever waits on another.
/// Uploads from phones to the PC (PUT).
const PHONE_UPLOADS: usize = 2;
const UPLOADS: usize = PHONE_UPLOADS * MAX_PHONES;
/// Downloads and archives from the PC to phones.
const PHONE_TRANSFERS: usize = 3;
const TRANSFERS: usize = PHONE_TRANSFERS * MAX_PHONES;
/// Event streams and long waits.
const PHONE_EVENTS: usize = 4;
const EVENTS: usize = PHONE_EVENTS * MAX_PHONES;
struct Access {
    invite: pairing::Invite,
    /// In pairing order, oldest first.
    sessions: Vec<Session>,
}
impl Default for Access {
    fn default() -> Self {
        Self {
            invite: pairing::Invite::new(),
            sessions: Vec::new(),
        }
    }
}
impl Access {
    fn session(&self, id: Uuid) -> Option<&Session> {
        self.sessions.iter().find(|s| s.id == id)
    }
    fn session_mut(&mut self, id: Uuid) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|s| s.id == id)
    }
    /// The session of a request cookie. Every session is compared, each in constant
    /// time, so the time taken tells nothing about which one matched or how closely.
    fn by_cookie_mut(&mut self, cookie: &str) -> Option<&mut Session> {
        let mut found = None;
        for (i, s) in self.sessions.iter().enumerate() {
            if pairing::same(&s.cookie, cookie) & !s.cookie.is_empty() {
                found = Some(i)
            }
        }
        self.sessions.get_mut(found?)
    }
    /// Removes a session. The caller drops it after releasing the lock: dropping removes
    /// files and cancels its work.
    fn take(&mut self, id: Uuid) -> Option<Session> {
        let i = self.sessions.iter().position(|s| s.id == id)?;
        Some(self.sessions.remove(i))
    }
    /// No slot left: pairing is refused before the code is checked, and no code shows.
    fn full(&self) -> bool {
        self.sessions.len() >= MAX_PHONES
    }
}
struct Server {
    app: AppHandle,
    addr: String,
    access: Mutex<Access>,
    stop: CancellationToken,
    events: Arc<Semaphore>,
    changed: tokio::sync::Notify,
    probe_slot: Semaphore,
    uploads: Arc<Semaphore>,
    transfers: Arc<Semaphore>,
    active: Mutex<HashMap<Uuid, transfers::Activity>>,
    store: Arc<conversations::Store>,
    journal: Mutex<conversations::Journal>,
    flushing: Mutex<()>,
    /// Something the conversation may show changed; the next tick records it.
    dirty: std::sync::atomic::AtomicBool,
    /// Status updates to the PC and wake-ups of the phones' views, grouped (B4).
    beat: Beat,
    /// The status events to the PC, closed by the last one (`{}`).
    outbox: Outbox,
}
impl Server {
    /// Something the PC and the phones may show changed. It goes out with the next beat.
    fn update(&self) {
        if self.stop.is_cancelled() {
            return;
        }
        self.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
        self.beat.ask(true);
    }
    /// Something only the phones' views may show changed (the queue, a decision).
    fn wake(&self) {
        self.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
        self.beat.ask(false);
    }
    /// Sends the beats while the server runs: the phones' views wake up and, when asked,
    /// the PC gets the status.
    async fn pace(self: Arc<Self>) {
        beats(&self.beat, &self.stop, PACE, |status| {
            self.changed.notify_waiters();
            if status {
                self.outbox.send(|| {
                    let _ = self.app.emit_to("main", "mobile:status", self.status());
                });
            }
        })
        .await
    }
    fn status(&self) -> Value {
        // The PC sees whose transfer each one is; a phone only ever sees its own.
        let active = self
            .active
            .lock()
            .values()
            .map(|v| {
                let mut info = v.info();
                info["device"] = json!(v.device);
                info
            })
            .collect::<Vec<_>>();
        status_of(
            &self.access.lock(),
            &format!("http://{}", self.addr),
            active,
        )
    }
    /// Media files for the phone. `message` makes each new one a conversation event;
    /// outputs of a download sent to the phone are already its `download` event.
    fn publish(&self, device: Uuid, paths: &[PathBuf], message: bool) -> Result<(), String> {
        let grants = paths
            .iter()
            .filter_map(|p| transfers::Grant::new(p))
            .collect::<Vec<_>>();
        if grants.is_empty() {
            return Err("missing".into());
        }
        self.share(device, grants, message)
    }
    fn share(
        &self,
        device: Uuid,
        grants: Vec<transfers::Grant>,
        message: bool,
    ) -> Result<(), String> {
        let mut access = self.access.lock();
        let session = access.session_mut(device).ok_or("offline")?;
        for g in grants {
            if !session.files.iter().any(|x| x.same(&g)) {
                if message {
                    self.note(session, conversations::shared_draft(&g));
                }
                session.files.push(g)
            }
        }
        drop(access);
        self.update();
        Ok(())
    }
    /// Ends one session. Its files are removed after the lock is released.
    fn disconnect(&self, id: Uuid) {
        let old = end(&mut self.access.lock(), id);
        drop(old);
        self.update()
    }
    async fn maintenance(self: Arc<Self>) {
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut n = 0;
        // Sessions seen away at the last tick.
        let mut away = HashSet::new();
        loop {
            tokio::select! {_ = self.stop.cancelled()=>return,_=tick.tick()=>{}}
            n += 1;
            let mut trash = vec![];
            let mut ended = vec![];
            let sending = self
                .active
                .lock()
                .values()
                .map(|v| v.device)
                .collect::<HashSet<_>>();
            let expecting = self.app.state::<AppState>().queue.expected_by();
            let changed = upkeep(
                &mut self.access.lock(),
                Instant::now(),
                &sending,
                &expecting,
                &mut away,
                &mut trash,
                &mut ended,
            );
            // Files leave the disk without holding the session.
            drop(ended);
            for p in trash {
                let _ = tokio::fs::remove_file(p).await;
            }
            if changed || !self.active.lock().is_empty() {
                self.update()
            }
            if self.dirty.swap(false, std::sync::atomic::Ordering::Relaxed) {
                let server = self.clone();
                let _ = tokio::task::spawn_blocking(move || server.sync()).await;
            }
            if n % 10 == 0 {
                let ip = self.addr.split(':').next().unwrap_or_default().to_owned();
                if matches!(tokio::task::spawn_blocking(interfaces).await,Ok(list) if !list.contains(&ip))
                {
                    let state = self.app.state::<AppState>();
                    let mut slot = state.mobile.0.lock();
                    if slot.as_ref().is_some_and(|s| Arc::ptr_eq(s, &self)) {
                        slot.take();
                        drop(slot);
                        self.shutdown()
                    }
                    return;
                }
            }
        }
    }
    fn tray(&self, enabled: bool) {
        if let Some(items) = self.app.try_state::<crate::TrayItems>() {
            for item in &items.0 {
                if item.id().as_ref() == "mobile_stop" {
                    let _ = item.set_enabled(enabled);
                }
            }
        }
    }
    fn shutdown(self: &Arc<Self>) {
        self.tray(false);
        self.stop.cancel();
        let old = std::mem::take(&mut self.access.lock().sessions);
        drop(old);
        // Last states for the conversation. If the app exits first, the next opening
        // closes whatever stayed unfinished.
        let server = self.clone();
        tauri::async_runtime::spawn_blocking(move || server.sync());
        // The last word: no status of this server reaches the PC after it.
        self.outbox.close(|| {
            let _ = self.app.emit_to("main", "mobile:status", json!({}));
        });
    }
    /// The status an action answers with: `{}` once the server has closed.
    fn reply(&self) -> Value {
        let mut status = json!({});
        self.outbox.send(|| status = self.status());
        status
    }
}
/// The status events to the PC. Each one goes out under the lock, and closing sends the
/// last one (`{}`) under it too: a beat that was about to go out never arrives after the
/// closing, whichever thread sends it.
#[derive(Default)]
struct Outbox(Mutex<bool>);
impl Outbox {
    /// Runs `send` unless closed. Returns whether it ran.
    fn send(&self, send: impl FnOnce()) -> bool {
        let closed = self.0.lock();
        if *closed {
            return false;
        }
        send();
        true
    }
    /// Runs `last` and closes, once. Returns whether it ran.
    fn close(&self, last: impl FnOnce()) -> bool {
        let mut closed = self.0.lock();
        if *closed {
            return false;
        }
        *closed = true;
        last();
        true
    }
}
/// Ends a session under the caller's lock. The invite stays as it is: the code that
/// paired it was replaced at pairing (F9), and a lock or a wait still holds. Only a code
/// that ran out while the server was full is replaced, so the slot that reopens never
/// shows it. The session is handed back to be dropped (and its files removed) after
/// unlocking. An unknown id changes nothing.
fn end(access: &mut Access, id: Uuid) -> Option<Session> {
    let old = access.take(id)?;
    if access.invite.due() {
        access.invite.renew();
    }
    Some(old)
}
/// Status updates and wake-ups go out at most this often (~10 Hz).
const PACE: Duration = Duration::from_millis(100);
/// What the next beat carries: a wake-up of the phones' views, and the PC status if asked.
#[derive(Default)]
struct Beat {
    wake: std::sync::atomic::AtomicBool,
    status: std::sync::atomic::AtomicBool,
    asked: tokio::sync::Notify,
}
impl Beat {
    fn ask(&self, status: bool) {
        use std::sync::atomic::Ordering::SeqCst;
        if status {
            self.status.store(true, SeqCst);
        }
        self.wake.store(true, SeqCst);
        // A permit stays for a pacer that is not waiting yet, so nothing asked is lost.
        self.asked.notify_one();
    }
    /// What was asked since the last beat: `Some(status)`, or `None` for nothing.
    fn take(&self) -> Option<bool> {
        use std::sync::atomic::Ordering::SeqCst;
        let wake = self.wake.swap(false, SeqCst);
        let status = self.status.swap(false, SeqCst);
        (wake || status).then_some(status)
    }
}
/// Sends what was asked: the first beat at once, then at most one per `every`, at the end
/// of the window, carrying everything asked during it. The last request is never lost.
async fn beats(beat: &Beat, stop: &CancellationToken, every: Duration, mut send: impl FnMut(bool)) {
    loop {
        let Some(status) = beat.take() else {
            tokio::select! {_ = stop.cancelled()=>return, _ = beat.asked.notified()=>{}}
            continue;
        };
        send(status);
        tokio::select! {_ = stop.cancelled()=>return, _ = tokio::time::sleep(every)=>{}}
    }
}
/// A phone quiet for this long shows as away on the PC.
const AWAY: Duration = Duration::from_secs(90);
/// A session quiet for this long ends, unless one of its own transfers is running.
const IDLE: Duration = Duration::from_secs(1800);
/// The same while something still waits for the phone: a download it asked for, or a file
/// ready to be saved. A phone put away with its screen off sends nothing, and finds its
/// downloads when it comes back; files for the phone are kept for this long too.
const KEPT: Duration = Duration::from_secs(86400);
fn away(s: &Session, now: Instant) -> bool {
    now.saturating_duration_since(s.last) > AWAY
}
/// One second of upkeep under the lock, as of `now`. `sending` holds the sessions with a
/// transfer running, `expecting` the ones with a download still in the queue and
/// `away_before` the sessions seen away at the last tick. Ended sessions go to `ended`, to be
/// dropped after unlocking, and partial files to delete to `trash`. Returns whether the PC
/// must see a new status.
fn upkeep(
    access: &mut Access,
    now: Instant,
    sending: &HashSet<Uuid>,
    expecting: &HashSet<Uuid>,
    away_before: &mut HashSet<Uuid>,
    trash: &mut Vec<PathBuf>,
    ended: &mut Vec<Session>,
) -> bool {
    let mut changed = false;
    let mut idle = vec![];
    for s in &mut access.sessions {
        changed |= housekeep(s, now, trash);
        let gone = away(s, now);
        if gone != away_before.contains(&s.id) {
            changed = true;
            if gone {
                away_before.insert(s.id);
            } else {
                away_before.remove(&s.id);
            }
        }
        let limit = if expecting.contains(&s.id) || !s.files.is_empty() {
            KEPT
        } else {
            IDLE
        };
        if now.saturating_duration_since(s.last) > limit && !sending.contains(&s.id) {
            idle.push(s.id)
        }
    }
    // Files kept for phones that left never hold the last slot: the one away the longest gives it up.
    if access.full() && idle.is_empty() {
        let kept = access.sessions.iter().filter(|s| {
            now.saturating_duration_since(s.last) > IDLE
                && !expecting.contains(&s.id)
                && !sending.contains(&s.id)
        });
        idle.extend(kept.min_by_key(|s| s.last).map(|s| s.id));
    }
    for id in idle {
        ended.extend(end(access, id));
        changed = true
    }
    away_before.retain(|id| access.session(*id).is_some());
    // While there is a slot, the shown code is replaced every two minutes.
    if !access.full() && access.invite.due() {
        changed |= access.invite.renew();
    }
    changed
}
/// What the desktop asks of the sessions and the invite, under the lock. A session that
/// ends is handed back to be dropped after unlocking.
fn act(access: &mut Access, action: &str, device: Option<Uuid>) -> Result<Option<Session>, String> {
    match action {
        "disconnect" => Ok(end(access, device.ok_or("missing")?)),
        // The only way out of a pairing lock: someone at the PC asks for a new code. There
        // is no code to show while every slot is taken.
        "refresh" => {
            if !access.full() {
                access.invite.reset()
            }
            Ok(None)
        }
        _ => Err("invalid".into()),
    }
}
/// Whether a job's sources are files sent by the phone (kept in `mobile/incoming`).
fn from_phone(sources: &[&std::path::Path], incoming: &std::path::Path) -> bool {
    !sources.is_empty() && sources.iter().all(|p| p.starts_with(incoming))
}
/// One second of upkeep for a session, as of `now`. Partial files to delete go to `trash`.
/// Analyses follow the sliding validity of `downloads::expire` (F6), nothing shorter.
fn housekeep(s: &mut Session, now: Instant, trash: &mut Vec<PathBuf>) -> bool {
    s.exchange.expire(now, trash) | downloads::expire(s, now)
}
/// Desktop status: every phone in pairing order, and the invite while there is a slot.
/// The invite travels with every update, so a renewed QR code and PIN replace the old
/// ones instead of disappearing.
fn status_of(access: &Access, base: &str, active: Vec<Value>) -> Value {
    let now = Instant::now();
    let phones = access
        .sessions
        .iter()
        .map(|s| phone_status(s, now))
        .collect::<Vec<_>>();
    let mut status = json!({"url":base,"limit":MAX_PHONES,"phones":phones,"active":active});
    if !access.full() {
        status["invite"] = access.invite.display(base);
    }
    status
}
fn phone_status(s: &Session, now: Instant) -> Value {
    let link = s
        .link_review
        .as_ref()
        .filter(|(_, start, _)| start.elapsed().as_secs() < 300)
        .and_then(|(id, _, value)| {
            Some(json!({"id":id,"host":url::Url::parse(value).ok()?.domain()?}))
        });
    json!({"device":s.id,"name":s.device,"since":s.since,"away":away(s, now),
        "count":s.files.len(),"phone":s.phone.as_ref().map(|p|&p.id),
        "reviews":downloads::approvals(s),"linkReview":link,"exchange":s.exchange.desktop_snapshot()})
}
/// Networks that exist only inside the computer or a VPN: a phone on the Wi-Fi never gets to
/// them, so they are offered last.
fn unreachable_by_phones(interface: &str) -> bool {
    const ANYWHERE: &[&str] = &[
        "vpn",
        "virtual",
        "virbr",
        "vether",
        "docker",
        "podman",
        "lxc",
        "lxd",
        "incus",
        "flannel",
        "vmware",
        "vmnet",
        "tun",
        "tailscale",
        "wireguard",
        "nordlynx",
        "wsl",
        "vbox",
    ];
    // Short names of Linux: Docker's own bridges (`br-1a2b…`, not the `br0` of a real one),
    // WireGuard, ZeroTier, CNI, PPP and TAP.
    const START: &[&str] = &["br-", "wg", "zt", "cni", "ppp", "tap"];
    let name = interface.to_lowercase();
    ANYWHERE.iter().any(|v| name.contains(v)) || START.iter().any(|v| name.starts_with(v))
}
fn interfaces() -> Vec<String> {
    let primary = std::net::UdpSocket::bind("0.0.0.0:0").ok().and_then(|s| {
        // A UDP connect only asks the routing table for an interface. No packet is sent.
        s.connect("192.0.2.1:9").ok()?;
        Some(s.local_addr().ok()?.ip())
    });
    // Avoid selecting a VPN when an ordinary LAN is available.
    let mut rows = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| {
            let std::net::IpAddr::V4(ip) = i.ip() else {
                return None;
            };
            if !ip.is_private() {
                return None;
            }
            Some((
                unreachable_by_phones(&i.name),
                Some(i.ip()) != primary,
                ip.to_string(),
            ))
        })
        .collect::<Vec<_>>();
    rows.sort();
    rows.dedup();
    rows.into_iter().map(|(_, _, ip)| ip).collect()
}
/// The phone server, when running, and the conversations, which outlive it.
#[derive(Default)]
pub struct Mobile(Mutex<Option<Arc<Server>>>, Arc<conversations::Store>);
impl Mobile {
    pub fn notify(&self) {
        if let Some(s) = self.0.lock().as_ref() {
            s.wake()
        }
    }
    /// The conversations of the phones connected now, in pairing order. A phone whose
    /// conversation is still being found is left out.
    fn online_phones(&self) -> Vec<(Arc<Server>, String)> {
        let Some(server) = self.0.lock().clone() else {
            return vec![];
        };
        let ids = server
            .access
            .lock()
            .sessions
            .iter()
            .filter_map(|s| Some(s.phone.as_ref()?.id.clone()))
            .collect::<Vec<_>>();
        ids.into_iter().map(|id| (server.clone(), id)).collect()
    }
    pub fn running(&self) -> bool {
        self.0.lock().is_some()
    }
    pub fn stop(&self) {
        let old = self.0.lock().take();
        if let Some(s) = old {
            s.shutdown()
        }
    }
    pub fn validate(&self, target: &Option<Delivery>) -> Result<(), String> {
        if let Some(d) = target {
            if d.remote
                || !self
                    .0
                    .lock()
                    .as_ref()
                    .is_some_and(|s| s.access.lock().session(d.device).is_some())
            {
                return Err("offline".into());
            }
        }
        Ok(())
    }
    pub fn complete(&self, job: &Job) {
        let Some(d) = &job.delivery else { return };
        let server = self.0.lock().clone();
        let paths = job.outputs.clone();
        let incoming = crate::paths::app_local_dir()
            .join("mobile")
            .join("incoming");
        let sources = job.local.iter().flat_map(|p| &p.parts);
        // A copy kept on the PC of something made from a phone's file is marked like the
        // file itself (M8).
        let mark = !d.temporary
            && from_phone(
                &sources.map(|s| s.asset.path.as_path()).collect::<Vec<_>>(),
                &incoming,
            );
        let id = d.device;
        // Any thread may finish a job: the app's runtime, not the caller's.
        tauri::async_runtime::spawn_blocking(move || {
            if mark {
                for p in &paths {
                    exchange::mark_downloaded(p);
                }
            }
            if let Some(s) = server {
                let _ = s.publish(id, &paths, false);
            }
        });
    }
    pub fn busy(&self) -> bool {
        self.0.lock().as_ref().is_some_and(|s| {
            let upload = s.access.lock().sessions.iter().any(|a| a.exchange.busy());
            upload || !s.active.lock().is_empty()
        })
    }
}
#[tauri::command]
pub async fn mobile_action(
    app: AppHandle,
    action: String,
    ip: Option<String>,
    id: Option<Uuid>,
    device: Option<Uuid>,
    folder: Option<PathBuf>,
) -> Result<Value, String> {
    let state = app.state::<AppState>();
    let mobile = &state.mobile;
    if action == "interfaces" {
        return Ok(json!(tokio::task::spawn_blocking(interfaces)
            .await
            .unwrap_or_default()));
    }
    if action == "stop" {
        mobile.stop();
        return Ok(json!({}));
    }
    if action == "start" {
        let list = tokio::task::spawn_blocking(interfaces)
            .await
            .unwrap_or_default();
        let ip = ip
            .or_else(|| list.first().cloned())
            .filter(|s| list.contains(s))
            .ok_or("network")?;
        let listener =
            tokio::net::TcpListener::bind((ip.parse::<Ipv4Addr>().map_err(|_| "network")?, 0))
                .await
                .map_err(|_| "network")?;
        let addr = listener.local_addr().map_err(|_| "network")?.to_string();
        let s = Arc::new(Server {
            app: app.clone(),
            addr,
            access: Mutex::default(),
            stop: CancellationToken::new(),
            events: Arc::new(Semaphore::new(EVENTS)),
            changed: Default::default(),
            probe_slot: Semaphore::new(1),
            uploads: Arc::new(Semaphore::new(UPLOADS)),
            transfers: Arc::new(Semaphore::new(TRANSFERS)),
            active: Mutex::default(),
            store: mobile.1.clone(),
            journal: Mutex::default(),
            flushing: Mutex::new(()),
            dirty: Default::default(),
            beat: Beat::default(),
            outbox: Outbox::default(),
        });
        let mut slot = mobile.0.lock();
        if slot.is_none() {
            *slot = Some(s.clone());
            let router = routes::router(s.clone());
            let token = s.stop.clone();
            tokio::spawn(routes::serve(listener, router, token));
            tokio::spawn(s.clone().maintenance());
            tokio::spawn(s.clone().pace());
            drop(slot);
            s.tray(true);
            s.update()
        }
    }
    if action == "save" {
        let j = state.queue.get_job(id.ok_or("missing")?).ok_or("missing")?;
        let folder = folder.ok_or("missing")?;
        tokio::task::spawn_blocking(move || transfers::save(j, folder))
            .await
            .map_err(|_| "missing")??;
        return Ok(json!({}));
    }
    let server = mobile.0.lock().clone();
    let Some(s) = server else {
        return if action == "status" {
            Ok(json!({}))
        } else {
            Err("offline".into())
        };
    };
    match action.as_str() {
        "disconnect" | "refresh" => {
            let old = act(&mut s.access.lock(), &action, device)?;
            // Files leave the disk without holding the sessions.
            drop(old);
            s.update()
        }
        "cancel" => {
            if let Some(t) = s.active.lock().get(&id.ok_or("missing")?) {
                t.cancel.cancel()
            }
        }
        "share" | "library" => {
            let id = id.ok_or("missing")?;
            let device = device.ok_or("offline")?;
            let app = app.clone();
            let library = action == "library";
            let server = s.clone();
            tokio::task::spawn_blocking(move || {
                let st = app.state::<AppState>();
                let files = if library {
                    let e = st.library.get_by_id(id).ok_or("missing")?;
                    std::iter::once(e.primary_path)
                        .chain(e.extra_paths)
                        .collect()
                } else {
                    st.queue
                        .get_job(id)
                        .filter(|j| j.state == JobState::Done)
                        .ok_or("missing")?
                        .outputs
                };
                server.publish(device, &files, true)
            })
            .await
            .map_err(|_| "missing")??;
        }
        "status" | "start" => {}
        _ => return Err("invalid".into()),
    }
    Ok(s.reply())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::response::IntoResponse;

    #[test]
    fn every_contract_code_keeps_its_exact_name() {
        let names = ApiError::ALL.iter().map(|c| c.code()).collect::<Vec<_>>();
        assert_eq!(
            names,
            [
                "pairing_invalid",
                "pairing_wait",
                "pairing_locked",
                "session_expired",
                "device_taken",
                "analysis_expired",
                "artwork_expired",
                "artwork_limit",
                "receipt_conflict",
                "already_received",
                "upload_lost",
                "upload_mismatch",
                "storage_full",
                "quota",
                "unsupported_link",
                "drm",
                "provider_login",
                "provider_busy",
                "probe_failed",
                "busy",
                "game_mode",
                "invalid",
                "folder_denied",
                "folder_missing",
            ]
        );
        for code in ApiError::ALL {
            let status = code.status();
            assert!(
                status.is_client_error() || status.is_server_error(),
                "{status}"
            );
        }
    }

    #[tokio::test]
    async fn an_error_answers_with_only_its_code_as_json() {
        let response = ApiError::UploadLost.into_response();
        assert_eq!(response.status(), StatusCode::GONE);
        assert_eq!(
            response.headers()[axum::http::header::CONTENT_TYPE],
            "application/json"
        );
        let body = axum::body::to_bytes(response.into_body(), 1024)
            .await
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"code":"upload_lost"})
        );
    }

    #[test]
    fn statuses_without_a_code_get_the_closest_one() {
        for (status, code) in [
            (StatusCode::UNAUTHORIZED, ApiError::SessionExpired),
            (StatusCode::TOO_MANY_REQUESTS, ApiError::Busy),
            (StatusCode::INSUFFICIENT_STORAGE, ApiError::StorageFull),
            (StatusCode::FAILED_DEPENDENCY, ApiError::ProviderLogin),
            (StatusCode::SERVICE_UNAVAILABLE, ApiError::ProviderBusy),
            (StatusCode::BAD_GATEWAY, ApiError::ProbeFailed),
            (StatusCode::PAYLOAD_TOO_LARGE, ApiError::Invalid),
            (StatusCode::BAD_REQUEST, ApiError::Invalid),
            (StatusCode::INTERNAL_SERVER_ERROR, ApiError::Busy),
        ] {
            assert_eq!(ApiError::fallback(status), code, "{status}");
        }
    }

    fn session(phone: Option<conversations::Phone>) -> Session {
        let mut s = Session::new(
            Uuid::new_v4(),
            String::new(),
            "Celular da Ana".into(),
            conversations::anonymous(),
            CancellationToken::new(),
        );
        s.phone = phone;
        s
    }

    #[test]
    fn outputs_made_from_a_phone_file_are_marked_too() {
        let incoming = std::path::Path::new("C:/perfil/mobile/incoming");
        let sent = incoming.join("0b5c3e8e").join("arquivo.mp4");
        let local = std::path::Path::new("D:/Músicas/faixa.flac");
        assert!(from_phone(&[sent.as_path()], incoming));
        assert!(!from_phone(&[local], incoming));
        assert!(!from_phone(&[], incoming));
    }

    #[test]
    fn the_home_network_comes_before_vpns_and_container_bridges() {
        for name in [
            "docker0",
            "br-9f2c1a7be0d4",
            "virbr0",
            "wg0",
            "tun0",
            "tailscale0",
            "vEthernet (WSL)",
            "utun3",
        ] {
            assert!(unreachable_by_phones(name), "{name}");
        }
        for name in [
            "wlp0s20f3",
            "enp3s0",
            "eth0",
            "br0",
            "bond0",
            "en0",
            "Wi-Fi",
            "Ethernet 2",
        ] {
            assert!(!unreachable_by_phones(name), "{name}");
        }
    }

    #[test]
    fn an_analysis_lives_through_the_sliding_hour() {
        const LINK: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
        let probe: crate::probe::ProbeResult = serde_json::from_value(json!({"url":LINK,
            "classification":crate::classify::classify_url(LINK).unwrap(),"extractor_key":"Youtube",
            "id":"x","title":"Faixa","channel_or_artist":"Canal","upload_date":null,"duration_s":120.0,
            "thumb_url":null,"is_portrait":false,"is_playlist":false,"playlist_title":null,
            "playlist_count":null,"entries":[],"video_resolutions":[],"best_audio_bytes":null,
            "best_audio_acodec":"opus","audio_languages":[],"manual_subtitles":[],"auto_subtitles":[],
            "chapters":[],"is_live":false,"is_upcoming":false,"release_timestamp":null}))
        .unwrap();
        let mut s = session(None);
        let key = Uuid::new_v4();
        let made = Instant::now();
        s.pending.insert(key, (made, probe));
        housekeep(&mut s, made + Duration::from_secs(700), &mut vec![]);
        assert!(
            s.pending.contains_key(&key),
            "the analysis lasts 60 min (F6)"
        );
    }

    fn ip(n: u8) -> std::net::IpAddr {
        std::net::IpAddr::V4(Ipv4Addr::new(192, 168, 1, n))
    }
    /// The code the invite holds, shown or not.
    fn code(access: &Access) -> Value {
        access.invite.display("http://x")["pin"].clone()
    }
    /// Wrong guesses from many addresses until pairing locks.
    fn lock(access: &mut Access) {
        for n in 0..18u8 {
            let _ = access.invite.attempt(ip(100 + n), "bad");
        }
        assert_eq!(access.invite.display("http://x")["locked"], json!(true));
    }
    fn full(access: &mut Access) -> Vec<Uuid> {
        while !access.full() {
            access.sessions.push(session(None));
        }
        access.sessions.iter().map(|s| s.id).collect()
    }

    #[test]
    fn a_paired_phone_shows_its_conversation_and_the_invite_while_there_is_a_slot() {
        let mut access = Access::default();
        access.sessions.push(session(Some(conversations::Phone {
            id: "conversa".into(),
            key_hash: String::new(),
            name: "Celular da Ana".into(),
        })));
        let status = status_of(&access, "http://192.168.1.5:42000", vec![]);
        assert_eq!(status["limit"], json!(MAX_PHONES));
        assert_eq!(status["phones"][0]["phone"], json!("conversa"));
        assert_eq!(status["phones"][0]["name"], json!("Celular da Ana"));
        assert!(status["phones"][0]["exchange"]["messages"]
            .as_array()
            .is_some());
        assert!(status["invite"]["pin"]
            .as_str()
            .is_some_and(|p| p.len() == 6));
    }

    #[test]
    fn pairing_shows_a_fresh_code_at_once_and_ending_keeps_it() {
        let mut access = Access::default();
        let used = code(&access);
        let pin = used.as_str().unwrap().to_owned();
        assert_eq!(access.invite.attempt(ip(2), &pin), (Ok(()), true));
        let paired = session(None);
        let id = paired.id;
        access.sessions.push(paired);
        let next = status_of(&access, "http://x", vec![])["invite"]["pin"].clone();
        assert!(next.is_string());
        assert_ne!(next, used, "the code just used is never shown again");
        assert_eq!(
            access.invite.attempt(ip(3), &pin).0,
            Err(ApiError::PairingInvalid)
        );
        let old = end(&mut access, id);
        assert!(old.is_some() && access.sessions.is_empty());
        assert_eq!(code(&access), next, "disconnecting leaves the invite alone");
        assert!(!access.invite.due());
    }

    #[test]
    fn a_full_server_shows_no_code_and_a_reopened_slot_shows_a_new_one() {
        let mut access = Access::default();
        let ids = full(&mut access);
        assert_eq!(ids.len(), MAX_PHONES);
        let status = status_of(&access, "http://x", vec![]);
        assert!(status.get("invite").is_none());
        assert_eq!(status["phones"].as_array().map(Vec::len), Some(MAX_PHONES));
        // Still within its two minutes: the code made at the last pairing shows as is.
        let fresh = code(&access);
        assert!(end(&mut access, ids[1]).is_some());
        let status = status_of(&access, "http://x", vec![]);
        assert_eq!(status["invite"]["pin"], fresh);
        assert!(!access.invite.due());
        // Ran out while full: the slot that reopens shows a new one at once.
        access.sessions.push(session(None));
        assert!(access.full());
        access.invite.run_out();
        let stale = code(&access);
        assert!(end(&mut access, ids[2]).is_some());
        let shown = status_of(&access, "http://x", vec![])["invite"]["pin"].clone();
        assert!(shown.is_string());
        assert_ne!(shown, stale, "a code that ran out never shows");
        assert!(!access.invite.due());
    }

    #[test]
    fn ending_a_session_never_lifts_a_pairing_lock() {
        let mut access = Access::default();
        let ids = full(&mut access);
        lock(&mut access);
        for id in ids {
            assert!(end(&mut access, id).is_some());
            assert_eq!(access.invite.display("http://x")["locked"], json!(true));
        }
        assert!(access.sessions.is_empty());
    }

    #[test]
    fn refresh_works_only_with_a_free_slot() {
        let mut access = Access::default();
        let ids = full(&mut access);
        lock(&mut access);
        assert!(act(&mut access, "refresh", None).unwrap().is_none());
        assert_eq!(
            access.invite.display("http://x")["locked"],
            json!(true),
            "no code while every slot is taken"
        );
        drop(end(&mut access, ids[0]));
        let status = status_of(&access, "http://x", vec![]);
        assert_eq!(
            status["invite"]["locked"],
            json!(true),
            "a slot that reopens keeps the lock"
        );
        assert!(act(&mut access, "refresh", None).unwrap().is_none());
        let status = status_of(&access, "http://x", vec![]);
        assert_eq!(status["invite"]["locked"], json!(false));
        assert!(status["invite"]["pin"].is_string());
        assert_eq!(access.sessions.len(), MAX_PHONES - 1);
    }

    #[test]
    fn the_status_lists_the_phones_in_pairing_order_without_the_old_fields() {
        let mut access = Access::default();
        let (mut a, b) = (session(None), session(None));
        a.device = "iPhone · Safari".into();
        a.since = 1;
        let (id_a, id_b) = (a.id, b.id);
        access.sessions.extend([a, b]);
        let sent = json!({"id":Uuid::new_v4(),"device":id_b,"sent":0,"total":9,"speed":0});
        let status = status_of(&access, "http://x", vec![sent.clone()]);
        let mut keys = status
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        keys.sort();
        assert_eq!(keys, ["active", "invite", "limit", "phones", "url"]);
        assert_eq!(status["active"], json!([sent]));
        let phones = status["phones"].as_array().unwrap();
        assert_eq!(phones.len(), 2);
        assert_eq!(phones[0]["device"], json!(id_a));
        assert_eq!(phones[1]["device"], json!(id_b));
        assert_eq!(phones[0]["name"], json!("iPhone · Safari"));
        assert_eq!(phones[0]["since"], json!(1));
        for p in phones {
            let mut keys = p.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
            keys.sort();
            assert_eq!(
                keys,
                [
                    "away",
                    "count",
                    "device",
                    "exchange",
                    "linkReview",
                    "name",
                    "phone",
                    "reviews",
                    "since"
                ]
            );
            assert_eq!(p["away"], json!(false));
            assert_eq!(p["count"], json!(0));
            assert!(p["phone"].is_null() && p["linkReview"].is_null());
        }
    }

    #[test]
    fn disconnecting_needs_the_device_and_ends_only_that_one() {
        let mut access = Access::default();
        let (a, b) = (session(None), session(None));
        let (id_a, id_b) = (a.id, b.id);
        access.sessions.extend([a, b]);
        assert_eq!(
            act(&mut access, "disconnect", None).err().as_deref(),
            Some("missing")
        );
        assert_eq!(access.sessions.len(), 2);
        assert!(act(&mut access, "disconnect", Some(Uuid::new_v4()))
            .unwrap()
            .is_none());
        let old = act(&mut access, "disconnect", Some(id_b)).unwrap();
        assert_eq!(old.map(|s| s.id), Some(id_b));
        assert_eq!(
            access.sessions.iter().map(|s| s.id).collect::<Vec<_>>(),
            [id_a]
        );
        assert_eq!(
            act(&mut access, "other", None).err().as_deref(),
            Some("invalid")
        );
    }

    #[test]
    fn inactivity_ends_only_the_idle_session_without_its_own_transfer() {
        let start = Instant::now();
        let mut access = Access::default();
        let (idle, mut recent, sending) = (session(None), session(None), session(None));
        // Half an hour later: `recent` was used 100 s before.
        let now = start + IDLE + Duration::from_secs(1);
        recent.last = now - Duration::from_secs(100);
        let ids = [idle.id, recent.id, sending.id];
        access.sessions.extend([idle, recent, sending]);
        let code_before = code(&access);
        let (mut away, mut trash, mut ended) = (HashSet::new(), vec![], vec![]);
        let busy = HashSet::from([ids[2]]);
        assert!(upkeep(
            &mut access,
            now,
            &busy,
            &HashSet::new(),
            &mut away,
            &mut trash,
            &mut ended
        ));
        assert_eq!(ended.iter().map(|s| s.id).collect::<Vec<_>>(), [ids[0]]);
        assert_eq!(
            access.sessions.iter().map(|s| s.id).collect::<Vec<_>>(),
            [ids[1], ids[2]]
        );
        assert_eq!(away, HashSet::from([ids[1], ids[2]]));
        assert_eq!(code(&access), code_before);
        let status = status_of(&access, "http://x", vec![]);
        assert!(status["phones"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["device"] != json!(ids[0])));
    }

    #[test]
    fn a_phone_put_away_comes_back_to_its_downloads_within_a_day() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.mp3");
        std::fs::write(&file, b"mp3").unwrap();
        let start = Instant::now();
        let mut access = Access::default();
        let (idle, waiting, mut ready) = (session(None), session(None), session(None));
        ready.files.push(transfers::Grant::new(&file).unwrap());
        let ids = [idle.id, waiting.id, ready.id];
        access.sessions.extend([idle, waiting, ready]);
        let (mut away, mut trash) = (HashSet::new(), vec![]);
        let expecting = HashSet::from([ids[1]]);
        let mut left_at = |after: Duration| {
            let mut ended = vec![];
            upkeep(
                &mut access,
                start + after,
                &HashSet::new(),
                &expecting,
                &mut away,
                &mut trash,
                &mut ended,
            );
            ended.iter().map(|s| s.id).collect::<Vec<_>>()
        };
        assert_eq!(
            left_at(IDLE + Duration::from_secs(5)),
            [ids[0]],
            "only the phone nothing waits for"
        );
        assert!(left_at(KEPT - Duration::from_secs(5)).is_empty());
        assert_eq!(left_at(KEPT + Duration::from_secs(5)), [ids[1], ids[2]]);
    }

    #[test]
    fn files_kept_for_phones_that_left_do_not_hold_the_last_slot() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.mp3");
        std::fs::write(&file, b"mp3").unwrap();
        let start = Instant::now();
        let mut access = Access::default();
        let ids = full(&mut access);
        for (i, s) in access.sessions.iter_mut().enumerate() {
            s.last = start - Duration::from_secs(i as u64);
            s.files.push(transfers::Grant::new(&file).unwrap());
        }
        // The one away the longest has a download in the queue.
        let expecting = HashSet::from([ids[MAX_PHONES - 1]]);
        let left_at = |access: &mut Access, after: Duration| {
            let mut ended = vec![];
            upkeep(
                access,
                start + after,
                &HashSet::new(),
                &expecting,
                &mut HashSet::new(),
                &mut vec![],
                &mut ended,
            );
            ended.iter().map(|s| s.id).collect::<Vec<_>>()
        };
        assert!(left_at(&mut access, IDLE - Duration::from_secs(5)).is_empty());
        let later = IDLE + Duration::from_secs(60);
        assert_eq!(left_at(&mut access, later), [ids[MAX_PHONES - 2]]);
        assert!(!access.full());
        assert!(
            left_at(&mut access, later).is_empty(),
            "with a slot free, the others keep their files"
        );
    }

    #[test]
    fn the_invite_renews_with_phones_connected_while_there_is_a_slot() {
        let mut access = Access::default();
        access.sessions.push(session(None));
        let first = code(&access);
        let (mut away, mut trash, mut ended) = (HashSet::new(), vec![], vec![]);
        let mut tick = |access: &mut Access| {
            upkeep(
                access,
                Instant::now(),
                &HashSet::new(),
                &HashSet::new(),
                &mut away,
                &mut trash,
                &mut ended,
            )
        };
        assert!(!tick(&mut access), "nothing due yet");
        assert_eq!(code(&access), first);
        access.invite.run_out();
        assert!(tick(&mut access));
        let second = code(&access);
        assert!(second.is_string());
        assert_ne!(second, first, "two minutes later, a new code");
        full(&mut access);
        access.invite.run_out();
        tick(&mut access);
        assert_eq!(code(&access), second, "a full server renews nothing");
        assert!(access.invite.due());
        assert_eq!(access.sessions.len(), MAX_PHONES);
    }

    #[test]
    fn a_pairing_lock_never_touches_the_connected_phones() {
        let mut access = Access::default();
        let (mut a, mut b) = (session(None), session(None));
        a.cookie = pairing::secret();
        b.cookie = pairing::secret();
        let (cookie_a, cookie_b) = (a.cookie.clone(), b.cookie.clone());
        access.sessions.extend([a, b]);
        lock(&mut access);
        let (mut away, mut trash, mut ended) = (HashSet::new(), vec![], vec![]);
        upkeep(
            &mut access,
            Instant::now(),
            &HashSet::new(),
            &HashSet::new(),
            &mut away,
            &mut trash,
            &mut ended,
        );
        assert!(ended.is_empty() && away.is_empty());
        assert!(access.by_cookie_mut(&cookie_a).is_some());
        assert!(access.by_cookie_mut(&cookie_b).is_some());
        let status = status_of(&access, "http://x", vec![]);
        assert_eq!(status["phones"].as_array().map(Vec::len), Some(2));
        assert_eq!(status["invite"]["locked"], json!(true));
    }

    #[test]
    fn each_cookie_finds_only_its_own_session() {
        let mut access = Access::default();
        let (mut a, mut b) = (session(None), session(None));
        a.cookie = pairing::secret();
        b.cookie = pairing::secret();
        let (id_a, id_b) = (a.id, b.id);
        let (cookie_a, cookie_b) = (a.cookie.clone(), b.cookie.clone());
        access.sessions.extend([a, b]);
        assert_eq!(access.by_cookie_mut(&cookie_a).map(|s| s.id), Some(id_a));
        assert_eq!(access.by_cookie_mut(&cookie_b).map(|s| s.id), Some(id_b));
        assert!(access.by_cookie_mut(&cookie_a[..63]).is_none());
        assert!(access.by_cookie_mut(&format!("{cookie_a}0")).is_none());
        assert!(access.by_cookie_mut("").is_none());
        access.sessions[0].cookie.clear();
        assert!(
            access.by_cookie_mut("").is_none(),
            "an empty cookie never matches"
        );
    }

    #[test]
    fn ending_one_session_keeps_the_others_in_pairing_order() {
        let mut access = Access::default();
        let phone = |id: &str| conversations::Phone {
            id: id.into(),
            key_hash: String::new(),
            name: id.into(),
        };
        let all = [
            session(Some(phone("a"))),
            session(Some(phone("b"))),
            session(Some(phone("c"))),
        ];
        let ids = all.iter().map(|s| s.id).collect::<Vec<_>>();
        access.sessions.extend(all);
        let untouched = access.invite.display("http://x")["pin"].clone();
        assert!(end(&mut access, Uuid::new_v4()).is_none());
        assert_eq!(access.invite.display("http://x")["pin"], untouched);
        assert_eq!(end(&mut access, ids[1]).map(|s| s.id), Some(ids[1]));
        assert_eq!(
            access.sessions.iter().map(|s| s.id).collect::<Vec<_>>(),
            [ids[0], ids[2]]
        );
        assert!(access.session(ids[1]).is_none());
        assert!(access.session_mut(ids[2]).is_some());
        assert!(!access.full());
    }

    /// A beat as it went out: the state then, whether the PC status went with it, and when.
    type Sent = Arc<Mutex<Vec<(usize, bool, Instant)>>>;
    /// A pacer over `beat` that records every beat.
    fn pacer(
        every: Duration,
    ) -> (
        Arc<Beat>,
        Arc<std::sync::atomic::AtomicUsize>,
        Sent,
        CancellationToken,
    ) {
        let beat = Arc::new(Beat::default());
        let state = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let sent = Sent::default();
        let stop = CancellationToken::new();
        let (b, st, se, sp) = (beat.clone(), state.clone(), sent.clone(), stop.clone());
        tokio::spawn(async move {
            beats(&b, &sp, every, |status| {
                let state = st.load(std::sync::atomic::Ordering::SeqCst);
                se.lock().push((state, status, Instant::now()))
            })
            .await
        });
        (beat, state, sent, stop)
    }
    /// The beats once `last` went out, checked to be at least `every` apart: a busy machine
    /// only makes them rarer.
    async fn beats_until(sent: &Sent, last: (usize, bool), every: Duration) -> Vec<(usize, bool)> {
        tokio::time::timeout(Duration::from_secs(30), async {
            while sent.lock().last().map(|b| (b.0, b.1)) != Some(last) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the last request always goes out");
        let got = sent.lock().clone();
        for pair in got.windows(2) {
            assert!(pair[1].2 - pair[0].2 >= every, "one beat per window");
        }
        got.into_iter().map(|(n, status, _)| (n, status)).collect()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_thousand_updates_go_out_in_few_beats_and_the_last_one_always_does() {
        let every = Duration::from_millis(50);
        let (beat, state, sent, stop) = pacer(every);
        for n in 1..=1000 {
            state.store(n, std::sync::atomic::Ordering::SeqCst);
            beat.ask(n % 2 == 0);
        }
        let got = beats_until(&sent, (1000, true), every).await;
        assert!(got.len() < 100, "{} beats", got.len());
        tokio::time::sleep(every * 3).await;
        let after = sent.lock().iter().filter(|b| b.0 == 1000).count();
        assert!(
            after <= 2,
            "nothing more after the burst: {after} beats with the last state"
        );
        stop.cancel();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_first_beat_goes_out_at_once_and_the_next_one_at_the_end_of_the_window() {
        let every = Duration::from_secs(2);
        let (beat, state, sent, stop) = pacer(every);
        state.store(1, std::sync::atomic::Ordering::SeqCst);
        let asked = Instant::now();
        beat.ask(false);
        assert_eq!(beats_until(&sent, (1, false), every).await, [(1, false)]);
        let first = sent.lock()[0].2;
        assert!(first - asked < every, "at once, not at the end of a window");
        state.store(2, std::sync::atomic::Ordering::SeqCst);
        beat.ask(true);
        assert_eq!(
            beats_until(&sent, (2, true), every).await,
            [(1, false), (2, true)],
            "waits for the end of the window"
        );
        stop.cancel();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn steady_updates_go_out_at_most_once_per_window() {
        let every = Duration::from_millis(50);
        let (beat, state, sent, stop) = pacer(every);
        let end = Instant::now() + every * 5;
        let mut n = 0;
        while Instant::now() < end {
            n += 1;
            state.store(n, std::sync::atomic::Ordering::SeqCst);
            beat.ask(true);
            tokio::task::yield_now().await;
        }
        // The last one went out.
        let got = beats_until(&sent, (n, true), every).await;
        assert!(got.len() >= 2, "{} beats", got.len());
        assert!(n > got.len(), "{n} updates in {} beats", got.len());
        stop.cancel();
    }

    #[test]
    fn nothing_reaches_the_pc_after_the_closing_word() {
        for round in 0..50 {
            let outbox = Arc::new(Outbox::default());
            let log = Arc::new(Mutex::new(Vec::<String>::new()));
            let senders = (0..4)
                .map(|n| {
                    let (outbox, log) = (outbox.clone(), log.clone());
                    std::thread::spawn(move || {
                        for i in 0..200 {
                            outbox.send(|| log.lock().push(format!("status {n} {i}")));
                        }
                    })
                })
                .collect::<Vec<_>>();
            std::thread::yield_now();
            assert!(outbox.close(|| log.lock().push("{}".into())));
            for s in senders {
                s.join().unwrap();
            }
            let log = log.lock();
            assert_eq!(log.last().map(String::as_str), Some("{}"), "round {round}");
            assert_eq!(log.iter().filter(|m| *m == "{}").count(), 1);
            assert!(!outbox.send(|| panic!("sent after closing")));
            assert!(!outbox.close(|| panic!("closed twice")));
        }
    }

    #[test]
    fn the_status_always_carries_the_invite_while_nobody_is_paired() {
        let access = Access::default();
        let status = status_of(&access, "http://192.168.1.5:42000", vec![]);
        assert!(status["invite"]["pin"]
            .as_str()
            .is_some_and(|p| p.len() == 6));
        assert!(status["invite"]["matrix"].as_array().is_some());
    }
}
