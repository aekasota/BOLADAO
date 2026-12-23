use super::*;
use crate::{
    args::CookieSource,
    probe::ProbeScope,
    queue::EnqueueRequest,
    spec::{self, AudioFormat, Mp3Quality},
};
use axum::{
    extract::{Path, State},
    http::header::CONTENT_TYPE,
    response::{IntoResponse, Response},
    Extension, Json,
};
// Every failure of these routes carries `{"code": ...}` through `ApiError`.
type Api = Result<Json<Value>, ApiError>;
const INVALID: ApiError = ApiError::Invalid;
const BUSY: ApiError = ApiError::Busy;
const OFFLINE: ApiError = ApiError::SessionExpired;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    url: String,
    #[serde(default)]
    collection: bool,
}
fn supported(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    raw.len() <= 4096
        && matches!(url.scheme(), "https" | "http")
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.domain().is_some()
        && crate::classify::classify_url(raw).is_ok_and(|c| {
            !c.is_drm
                && (c.platform_id != "generic"
                    || (url.domain() == Some("upload.wikimedia.org")
                        && url.path().starts_with("/wikipedia/commons/")
                        && crate::mobile::is_media(std::path::Path::new(url.path()))))
        })
}
/// Why a link can't go to the phone flow: DRM gets its own explanation.
fn check_link(raw: &str) -> Result<(), ApiError> {
    if supported(raw) {
        return Ok(());
    }
    if crate::classify::classify_url(raw).is_ok_and(|c| c.is_drm) {
        Err(ApiError::Drm)
    } else {
        Err(ApiError::UnsupportedLink)
    }
}
/// An analysis and an uploaded cover last an idle hour.
const ANALYSIS_TTL_S: u64 = 3600;
/// The analysis stays while the phone uses it (sliding renewal), as of `now`.
fn touch<'a, T>(
    pending: &'a mut HashMap<Uuid, (Instant, T)>,
    id: &Uuid,
    now: Instant,
) -> Result<&'a mut T, ApiError> {
    let (at, value) = pending
        .get_mut(id)
        .filter(|(t, _)| now.saturating_duration_since(*t).as_secs() < ANALYSIS_TTL_S)
        .ok_or(ApiError::AnalysisExpired)?;
    *at = now;
    Ok(value)
}
/// Uploaded covers free their slot after an hour; the files go with `cleanup_incoming`.
fn prune(artwork: &mut HashMap<Uuid, Instant>, now: Instant) {
    artwork.retain(|_, t| now.saturating_duration_since(*t).as_secs() < ANALYSIS_TTL_S);
}
// Every limit below is per phone: each phone's state lives in its own session.
/// Analyses a phone keeps at once; a new one replaces its oldest.
const ANALYSES: usize = 12;
/// Covers a phone keeps at once.
const COVERS: usize = 12;
/// Requests of one connection, and those waiting for the PC at once.
const REQUESTS: usize = 100;
const AWAITING: usize = 6;
/// Downloads one request may queue without the PC's approval when the PC reviews phone
/// downloads (`phone_downloads_review`, `review`).
const DIRECT: usize = 4;
/// Downloads still unfinished that went into the queue without the PC's approval, before
/// the next request waits for it: of the phone that asks (`PHONE_QUEUED`) or of all phones
/// together (`QUEUED`). With the PC reviewing, a phone never reaches its own ceiling
/// (`REQUESTS` requests of `DIRECT`), as before. Going straight in, a request may bring a
/// whole list, and the phone's ceiling stops it first: one phone alone stays below half
/// the total, so it never sends the others to the PC's approval, and the sum stays bounded.
const PHONE_QUEUED: usize = REQUESTS * DIRECT;
const QUEUED: usize = 2 * PHONE_QUEUED;
/// How long a request waits in line for the analysis slot before `busy`, which the page
/// repeats by itself: enough for an ordinary analysis of each other phone.
const TURN_WAIT: Duration = Duration::from_secs(20);
/// Phones with a request at the analysis slot, running or in line.
static IN_LINE: Mutex<Vec<Uuid>> = Mutex::new(Vec::new());
/// A phone's turn at `probe_slot`, the one analysis at a time of all phones together:
/// link analyses, list pages and clip previews. Turns go in arrival order (Tokio's
/// semaphore is fair) and a phone has one request in line at most, so it waits for one
/// turn of each other phone at most, never behind a burst. Dropping the turn frees both.
struct Turn<'a> {
    _slot: tokio::sync::SemaphorePermit<'a>,
    _place: Place,
}
struct Place(Uuid);
impl Drop for Place {
    fn drop(&mut self) {
        IN_LINE.lock().retain(|d| *d != self.0)
    }
}
/// `busy` at once when the phone already has a request there, or after `wait`;
/// `session_expired` as soon as the session ends.
async fn turn<'a>(
    slot: &'a Semaphore,
    device: Uuid,
    cancel: &CancellationToken,
    wait: Duration,
) -> Result<Turn<'a>, ApiError> {
    {
        let mut line = IN_LINE.lock();
        if line.contains(&device) {
            return Err(BUSY);
        }
        line.push(device);
    }
    let place = Place(device);
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(OFFLINE),
        permit = tokio::time::timeout(wait, slot.acquire()) => match permit {
            Ok(Ok(slot)) => Ok(Turn { _slot: slot, _place: place }),
            _ => Err(BUSY),
        },
    }
}
/// The work of a session stops when the session ends: dropping it ends its engine too.
async fn until_end<T>(
    cancel: &CancellationToken,
    work: impl std::future::Future<Output = T>,
) -> Result<T, ApiError> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(OFFLINE),
        value = work => Ok(value),
    }
}
/// Keeps a phone's new analysis, with the cursor of its next page, in its own session.
fn keep(session: &mut Session, id: Uuid, info: crate::probe::ProbeResult, cursor: Option<Cursor>) {
    session
        .pending
        .retain(|_, (when, _)| when.elapsed().as_secs() < ANALYSIS_TTL_S);
    if session.pending.len() >= ANALYSES {
        if let Some(key) = session
            .pending
            .iter()
            .min_by_key(|(_, v)| v.0)
            .map(|(k, _)| *k)
        {
            session.pending.remove(&key);
        }
    }
    let pending = &session.pending;
    session.cursors.retain(|key, _| pending.contains_key(key));
    if let Some(c) = cursor {
        session.cursors.insert(id, c);
    }
    session.pending.insert(id, (Instant::now(), info));
}
/// Room for one more cover of this phone.
fn artwork_room(session: &mut Session) -> Result<(), ApiError> {
    prune(&mut session.artwork, Instant::now());
    if session.artwork.len() >= COVERS {
        Err(ApiError::ArtworkLimit)
    } else {
        Ok(())
    }
}
/// Room for one more request of this phone.
fn room(session: &Session) -> Result<(), ApiError> {
    if session.requests.len() >= REQUESTS {
        return Err(ApiError::Quota);
    }
    let awaiting = session
        .requests
        .values()
        .filter(|r| r.pending.is_some())
        .count();
    if awaiting >= AWAITING {
        return Err(BUSY);
    }
    Ok(())
}
/// The jobs that requests of these phones put in the queue without the PC's approval.
fn direct_jobs<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> HashSet<Uuid> {
    sessions
        .into_iter()
        .flat_map(|s| s.requests.values())
        .filter(|r| r.direct)
        .filter_map(|r| r.ids.as_ref())
        .flatten()
        .copied()
        .collect()
}
/// The queue as a request saw it, taken outside the lock: the direct jobs already known
/// to be queued when it started (`settled`), and those of them still unfinished (`live`).
struct Seen {
    settled: HashSet<Uuid>,
    live: HashSet<Uuid>,
}
impl Seen {
    fn of(settled: HashSet<Uuid>, queue: &[Job]) -> Self {
        let live = queue
            .iter()
            .filter(|j| settled.contains(&j.id) && !j.state.is_terminal())
            .map(|j| j.id)
            .collect();
        Self { settled, live }
    }
    /// Whether the jobs of this receipt were already in the queue the request saw.
    fn settled(&self, r: &Receipt) -> bool {
        r.ids
            .as_ref()
            .and_then(|ids| ids.first())
            .is_some_and(|id| self.settled.contains(id))
    }
}
/// Downloads these phones put in the queue without the PC's approval and that are not
/// finished: those the request saw, and every one admitted since, in flight or just queued.
fn unfinished<'a>(sessions: impl IntoIterator<Item = &'a Session>, seen: &Seen) -> usize {
    sessions
        .into_iter()
        .flat_map(|s| s.requests.values())
        .filter(|r| r.direct)
        .map(|r| match &r.ids {
            Some(ids) if seen.settled(r) => ids.iter().filter(|id| seen.live.contains(id)).count(),
            _ => r.admitted,
        })
        .sum()
}
/// Whether the next request of the phone `device` waits for the PC: `PHONE_QUEUED` of its
/// own downloads or `QUEUED` of all phones' are unfinished. Checked under the lock.
fn crowded(access: &Access, device: Uuid, seen: &Seen) -> bool {
    let own = access.session(device).map_or(0, |s| unfinished([s], seen));
    own >= PHONE_QUEUED || unfinished(&access.sessions, seen) >= QUEUED
}
/// How `QueueManager::duplicates` tells a file: the link without its noise, and the
/// request as it will run, as a copy on the PC or as a delivery to the phone.
struct Identity {
    url: String,
    pc: String,
    phone: String,
}
fn identity(
    r: &EnqueueRequest,
    device: Uuid,
    probed: Option<&crate::bins::FfmpegCapabilities>,
) -> Option<Identity> {
    let url = crate::classify::normalize_url_for_dedup(&r.url).unwrap_or_else(|| r.url.clone());
    let remote = r.delivery.as_ref().is_some_and(|d| d.remote);
    let spec =
        crate::queue::admit(r.spec.clone(), remote, probed).unwrap_or_else(|_| r.spec.clone());
    let to_phone = Delivery {
        device,
        temporary: true,
        remote: true,
    };
    Some(Identity {
        pc: crate::queue::intent(&spec, None).ok()?,
        phone: crate::queue::intent(&spec, Some(&to_phone)).ok()?,
        url,
    })
}
impl Identity {
    /// The same file for this phone, going only to it or with a copy on the PC.
    fn key(&self, temporary: bool) -> String {
        let intent = if temporary { &self.phone } else { &self.pc };
        format!("{temporary}\n{}\n{intent}", self.url)
    }
}
/// Where a file asked for by the phone `device` already is.
#[derive(Default)]
struct Copies {
    /// A finished copy in the Library, its files on disk and ready to send.
    library: Option<Vec<transfers::Grant>>,
    /// In the Library, even without its files.
    known: bool,
    /// A job still in the queue already brings it to this phone.
    to_phone: bool,
    /// A job still in the queue already makes the PC's copy.
    on_pc: bool,
}
/// Fills `to_phone` and `on_pc` from the queue.
fn in_queue(queue: &[Job], id: &Identity, device: Uuid, copies: &mut Copies) {
    for j in queue
        .iter()
        .filter(|j| !j.state.is_terminal() && j.dedup_key == id.url)
    {
        match j.delivery.as_ref() {
            Some(d) if d.temporary => {
                copies.to_phone |= d.device == device
                    && crate::queue::intent(&j.spec, Some(d)).is_ok_and(|v| v == id.phone)
            }
            d => {
                if crate::queue::intent(&j.spec, None).is_ok_and(|v| v == id.pc) {
                    copies.on_pc = true;
                    copies.to_phone |= d.is_some_and(|d| d.device == device);
                }
            }
        }
    }
}
/// What a request that goes straight in does with one of its files.
enum Fate {
    /// Downloaded as asked.
    Queue,
    /// Downloaded only for the phone: the PC's copy is there or on its way.
    OnlyToPhone,
    /// The Library's copy goes to the phone: nothing is downloaded again.
    Send(Vec<transfers::Grant>),
    /// Already downloaded for the PC, or already on its way to this phone: left out.
    Skip,
}
/// As the desktop, duplicates stay out of the PC; and the phone still gets what it asked
/// for, from the Library or with a delivery of its own, never a second copy on the PC.
fn fate(r: &EnqueueRequest, duplicate: bool, copies: Copies) -> Fate {
    let Some(d) = &r.delivery else {
        return if duplicate { Fate::Skip } else { Fate::Queue };
    };
    if copies.to_phone {
        return Fate::Skip;
    }
    if let Some(grants) = copies.library.filter(|g| !g.is_empty()) {
        return Fate::Send(grants);
    }
    match (d.temporary, duplicate || copies.on_pc || copies.known) {
        (true, true) if duplicate => Fate::Skip,
        (false, true) => Fate::OnlyToPhone,
        _ => Fate::Queue,
    }
}
/// What a request that goes straight in will do, worked out outside the lock.
#[derive(Default)]
struct Plan {
    /// The jobs to queue, each with the key of its file for this phone.
    queue: Vec<(String, (Uuid, EnqueueRequest))>,
    /// Files of the Library that go to the phone.
    sends: Vec<transfers::Grant>,
    /// Requests answered with them.
    sent: usize,
    /// Requests left out.
    skipped: usize,
}
impl Plan {
    /// Every job as compiled: nothing compared, nothing left out.
    fn as_asked(jobs: &[(Uuid, EnqueueRequest)]) -> Self {
        let queue = jobs.iter().map(|j| (String::new(), j.clone())).collect();
        Self {
            queue,
            ..Default::default()
        }
    }
}
/// The plan of a request of the phone `device` that goes straight in. `library` finds the
/// Library's copy of a file and says whether the Library knows it at all.
fn plan(
    jobs: &[(Uuid, EnqueueRequest)],
    duplicates: &[usize],
    device: Uuid,
    queue: &[Job],
    probed: Option<&crate::bins::FfmpegCapabilities>,
    library: impl Fn(&Identity) -> (Option<Vec<transfers::Grant>>, bool),
) -> Plan {
    let mut plan = Plan::default();
    for (i, (id, r)) in jobs.iter().enumerate() {
        let Some(identity) = identity(r, device, probed) else {
            // Never compared: it goes as asked, under a key nothing else has.
            plan.queue
                .push((Uuid::new_v4().to_string(), (*id, r.clone())));
            continue;
        };
        let mut copies = Copies::default();
        in_queue(queue, &identity, device, &mut copies);
        if r.delivery.is_some() && !copies.to_phone {
            (copies.library, copies.known) = library(&identity);
        }
        let temporary = r.delivery.as_ref().is_some_and(|d| d.temporary);
        match fate(r, duplicates.contains(&i), copies) {
            Fate::Queue => plan.queue.push((identity.key(temporary), (*id, r.clone()))),
            Fate::OnlyToPhone => {
                let mut r = r.clone();
                if let Some(d) = r.delivery.as_mut() {
                    d.temporary = true;
                }
                plan.queue.push((identity.key(true), (*id, r)));
            }
            Fate::Send(grants) => {
                plan.sends.extend(grants);
                plan.sent += 1;
            }
            Fate::Skip => plan.skipped += 1,
        }
    }
    plan
}
/// Whether a request waits for the PC. With the PC reviewing phone downloads, as before:
/// a long list, a copy on the PC, an unknown length, a schedule, a cover, the Workshop,
/// priority, a subscription or a duplicate. Otherwise everything goes straight in, and
/// only a crowded queue waits.
fn waits(
    reviewing: bool,
    order: &Order,
    jobs: &[(Uuid, EnqueueRequest)],
    duplicates: &[usize],
    crowded: bool,
) -> bool {
    crowded || reviewing && (order.follow.is_some() || review(jobs) || !duplicates.is_empty())
}
/// How the queue records a request (`received`): the page's id within this phone's
/// conversation. A phone that pairs again finds its own requests, and an id of another
/// phone is, here, any other id. Without a conversation, within this connection.
fn record_key(session: &Session, key: Uuid) -> Uuid {
    use sha2::{Digest, Sha256};
    let scope = session.phone.as_ref().map_or_else(
        || format!("session:{}", session.id),
        |p| format!("phone:{}", p.id),
    );
    let digest = Sha256::new()
        .chain_update(b"boladao.mobile.receipt\0")
        .chain_update(scope.as_bytes())
        .chain_update(b"\0")
        .chain_update(key.as_bytes())
        .finalize();
    Uuid::from_bytes(digest[..16].try_into().unwrap_or_default())
}
// This hand-off only announces a public link to the desktop. It never
// starts an authenticated request or returns desktop metadata to the caller.
pub(super) async fn review_link(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Json(p): Json<Link>,
) -> Api {
    check_link(&p.url)?;
    if p.collection {
        return Err(INVALID);
    }
    {
        let mut access = s.access.lock();
        let session = access.session_mut(device).ok_or(OFFLINE)?;
        if let Some((_, at, link)) = &session.link_review {
            if at.elapsed().as_secs() < 300 {
                return if link == &p.url {
                    Ok(Json(json!({})))
                } else {
                    Err(BUSY)
                };
            }
        }
        session.link_review = Some((Uuid::new_v4(), Instant::now(), p.url));
    }
    s.update();
    Ok(Json(json!({})))
}
pub(super) async fn probe(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Json(p): Json<Link>,
) -> Api {
    check_link(&p.url)?;
    let cancel = s
        .access
        .lock()
        .session(device)
        .ok_or(OFFLINE)?
        .cancel
        .clone();
    // The page repeats `busy` by itself; `provider_busy` is only the provider's own limit.
    let held = turn(&s.probe_slot, device, &cancel, TURN_WAIT).await?;
    let app = s.app.state::<AppState>();
    if !app.bins.status().ready {
        return Err(BUSY);
    }
    let proxy = app.limiter.public_proxy().ok_or(BUSY)?;
    // Every analysis reads afresh: a cache shared by the phones would tell one, by its
    // speed, what another has just analyzed.
    let service = crate::probe::ProbeService::new();
    let reading = service.probe_url(
        &p.url,
        if p.collection {
            ProbeScope::FullPlaylist
        } else {
            ProbeScope::SingleVideo
        },
        &app.bins,
        Some(proxy),
        CookieSource::None,
    );
    let mut info = until_end(&cancel, reading)
        .await?
        .map_err(|err| probe_error(&err.code))?;
    drop(held);
    if info.is_playlist && !p.collection {
        return Err(INVALID);
    }
    let id = Uuid::new_v4();
    let caps = app.bins.capabilities().await;
    let cursor = if info.is_playlist && info.entries.last().is_some_and(|item| item.index > 100) {
        info.entries.pop().map(|anchor| Cursor {
            key: Uuid::new_v4(),
            start: anchor.index,
            identity: item_id(&anchor),
        })
    } else {
        None
    };
    let entries = items(&info.entries);
    let reply = json!({"version":2,"id":id,"title":info.title,"author":info.channel_or_artist,"platform":info.classification.platform_name,
        "duration":info.duration_s,"resolutions":info.video_resolutions,"audio":info.best_audio_bytes,"cover":info.thumb_url.is_some(),
        "audioOnly":!info.is_playlist && info.video_resolutions.is_empty() && info.best_audio_acodec.is_some(),
        "languages":info.audio_languages,"subtitles":info.manual_subtitles.iter().chain(&info.auto_subtitles).map(|v|&v.lang).take(150).collect::<Vec<_>>(),
        "chapters":info.chapters.len(),"live":info.is_live,"upcoming":info.is_upcoming,"collection":info.is_playlist,
        "entries":entries,"cursor":cursor.as_ref().map(|c|c.key),"count":info.playlist_count,"max":100,"presets":presets(&app.settings.read(), &caps),
        "caps":{"silence":caps.has_silenceremove,"pitch":caps.has_rubberband,"loudness":caps.has_loudnorm,"burn":caps.has_libass,"speech":caps.has_whisper,"gif":caps.has_palettegen,"gpu":!caps.hw_encoders.is_empty()}});
    keep(
        s.access.lock().session_mut(device).ok_or(OFFLINE)?,
        id,
        info,
        cursor,
    );
    Ok(Json(reply))
}
// The phone session is still valid when the media provider requires its own login.
// Don't expose stderr, account information or the original URL to the browser.
fn probe_error(code: &str) -> ApiError {
    match code {
        "bot_check" | "auth_required" => ApiError::ProviderLogin,
        "http_429" | "anti_bot_403" => ApiError::ProviderBusy,
        "unsupported_url" => ApiError::UnsupportedLink,
        "drm" => ApiError::Drm,
        "disk_full" => ApiError::StorageFull,
        _ => ApiError::ProbeFailed,
    }
}

#[test]
fn provider_auth_is_not_a_pairing_error() {
    let err = crate::errors::map_stderr_to_job_error(
        "ERROR: [youtube] Sign in to confirm you’re not a bot",
        "youtube",
        "",
    );
    assert_eq!(probe_error(&err.code), ApiError::ProviderLogin);
    assert_eq!(probe_error("auth_required"), ApiError::ProviderLogin);
    assert_eq!(probe_error("http_429"), ApiError::ProviderBusy);
    assert_eq!(probe_error("unknown"), ApiError::ProbeFailed);
}

pub(super) async fn cover(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let thumb = thumb(&mut s.access.lock(), device, &id)?;
    let name = thumb
        .rsplit('/')
        .next()
        .filter(|v| {
            v.len() == 68
                && v.strip_suffix(".img")
                    .is_some_and(|n| n.bytes().all(|b| b.is_ascii_hexdigit()))
        })
        .ok_or(INVALID)?;
    let bytes = tokio::fs::read(crate::probe::thumbs_cache_dir().join(name))
        .await
        .map_err(|_| INVALID)?;
    let mime = if bytes.starts_with(b"\xff\xd8") {
        "image/jpeg"
    } else if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else {
        return Err(INVALID);
    };
    Ok(([(CONTENT_TYPE, mime)], bytes).into_response())
}
/// The cover address of one of this phone's analyses.
fn thumb(access: &mut Access, device: Uuid, id: &Uuid) -> Result<String, ApiError> {
    let session = access.session_mut(device).ok_or(OFFLINE)?;
    touch(&mut session.pending, id, Instant::now())?
        .thumb_url
        .clone()
        .ok_or(INVALID)
}

mod plan;
use plan::{compile, presets, Options};

fn items(entries: &[crate::probe::PlaylistEntryPreview]) -> Vec<Value> {
    entries.iter().filter(|e|supported(&e.url)).map(|e|json!({"index":e.index,"title":e.title,"duration":e.duration_s,"short":e.is_short,"live":e.is_live||e.is_premiere})).collect()
}

pub(super) struct Receipt {
    duplicates: Vec<usize>,
    pending: Option<(Instant, Vec<(Uuid, EnqueueRequest)>)>,
    /// Declined on the PC.
    rejected: bool,
    /// Nobody decided in time.
    expired: bool,
    order: Order,
    ids: Option<Vec<Uuid>>,
    /// Queued without the PC's approval.
    direct: bool,
    /// Duplicates left out of a request that went straight in.
    skipped: usize,
    /// Files of the Library sent to the phone instead of a new download.
    sent: usize,
    /// Jobs admitted straight in, counted against the ceiling until the queue has them.
    admitted: usize,
    /// The file of each of them for this phone: a parallel request does not ask twice.
    keys: Vec<String>,
}
impl Receipt {
    /// Ten minutes without a decision on the PC, as of `now`: the request expires.
    fn lapse(&mut self, now: Instant) -> bool {
        let due = self
            .pending
            .as_ref()
            .is_some_and(|(when, _)| now.saturating_duration_since(*when).as_secs() >= 600);
        if due {
            self.pending = None;
            self.expired = true;
        }
        due
    }
    fn view(&self, key: &Uuid) -> Value {
        json!({"id":key,"pending":self.pending.is_some(),"declined":self.rejected,"expired":self.expired,
            "jobs":self.ids,"follow":self.order.follow.is_some(),"skipped":self.skipped,"sent":self.sent})
    }
    fn replay(&self, order: &Order) -> Api {
        if &self.order != order {
            return Err(ApiError::ReceiptConflict);
        }
        // No error code means "declined" or "expired": the receipt exists with another outcome.
        if self.rejected || self.expired {
            return Err(ApiError::ReceiptConflict);
        }
        if self.pending.is_some() {
            return Ok(Json(json!({"review":true})));
        }
        let ids = self.ids.as_ref().ok_or(BUSY)?;
        Ok(Json(
            json!({"id":ids.first(),"ids":ids,"follow":self.order.follow.is_some(),"skipped":self.skipped,"sent":self.sent}),
        ))
    }
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Order {
    request_id: Option<Uuid>,
    probe: Uuid,
    format: String,
    height: Option<u32>,
    /// A desktop preset id: its extras, folder, name template and transcription come along.
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    options: Options,
    #[serde(default)]
    others: Vec<Uuid>,
    #[serde(default)]
    entries: Vec<u32>,
    #[serde(default)]
    additional: Vec<String>,
    follow: Option<Subscription>,
}

#[derive(Deserialize, Serialize, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
struct Subscription {
    include: String,
    minimum: u32,
    shorts: bool,
}
fn selection(format: &str, height: Option<u32>) -> Result<spec::DownloadSpec, ApiError> {
    let preset = match format {
        "mp4" | "custom_mp4" | "custom_mkv" | "webm" | "mov" => "video-compat-1080",
        "mkv" => "video-max-mkv",
        "mp3" | "320" => "audio-mp3-v0",
        "wav" => "audio-wav-24-48",
        "original" | "m4a" | "opus" | "flac" | "alac" | "aiff" => "audio-original",
        _ => return Err(INVALID),
    };
    let root = PathBuf::new();
    let mut spec = spec::builtin_presets(&root, &root)
        .into_iter()
        .find(|p| p.id == preset)
        .ok_or(INVALID)?
        .spec;
    match format {
        // "Best available" (no height) and every desktop height, H.264 when the source has it.
        "mp4" => spec.max_height = height.map(|h| h.clamp(144, 8640)),
        "mkv" => spec.max_height = height,
        "alac" => spec.audio_format = AudioFormat::Alac,
        "aiff" => spec.audio_format = AudioFormat::Aiff,
        "custom_mp4" | "custom_mkv" | "webm" | "mov" => {
            spec.video_profile = spec::VideoProfile::Custom;
            spec.custom_container = match format {
                "custom_mp4" => spec::VideoContainer::Mp4,
                "webm" => spec::VideoContainer::Webm,
                "mov" => spec::VideoContainer::Mov,
                _ => spec::VideoContainer::Mkv,
            };
            spec.max_height = height;
        }
        "320" => spec.mp3_quality = Mp3Quality::Cbr320,
        "m4a" => spec.audio_format = AudioFormat::M4a,
        "opus" => spec.audio_format = AudioFormat::Opus,
        "flac" => spec.audio_format = AudioFormat::Flac,
        _ => {}
    }
    spec.output_template = "{titulo} [{id}]".into();
    Ok(spec)
}
fn artwork_path(device: Uuid, id: Uuid) -> PathBuf {
    crate::paths::app_local_dir()
        .join("mobile")
        .join("artwork")
        .join(device.to_string())
        .join(format!("{id}.jpg"))
}

pub(super) async fn artwork(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    bytes: axum::body::Bytes,
) -> Api {
    if !bytes.starts_with(&[0xff, 0xd8, 0xff])
        || !bytes.ends_with(&[0xff, 0xd9])
        || bytes.len() > 1_500_000
    {
        return Err(INVALID);
    }
    artwork_room(s.access.lock().session_mut(device).ok_or(OFFLINE)?)?;
    let id = Uuid::new_v4();
    let path = artwork_path(device, id);
    let storage = ApiError::StorageFull;
    tokio::fs::create_dir_all(path.parent().ok_or(INVALID)?)
        .await
        .map_err(|_| storage)?;
    let mut f = tokio::fs::File::create_new(&path)
        .await
        .map_err(|_| storage)?;
    let result = async {
        use tokio::io::AsyncWriteExt;
        f.write_all(&bytes).await.map_err(|_| storage)?;
        f.sync_all().await.map_err(|_| storage)?;
        drop(f);
        let bins = &s.app.state::<AppState>().bins;
        match crate::studio::cover_dimensions(bins, &path).await {
            Ok((800, 800)) => {}
            Err(e) if e.code == crate::studio::StudioCode::Unchecked => return Err(BUSY),
            _ => return Err(INVALID),
        }
        let mut a = s.access.lock();
        let session = a.session_mut(device).ok_or(OFFLINE)?;
        artwork_room(session)?;
        session.artwork.insert(id, Instant::now());
        Ok(Json(json!({"id":id})))
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(path).await;
    }
    result
}

fn prepare(
    s: &Server,
    device: Uuid,
    order: &Order,
) -> Result<Vec<(Uuid, EnqueueRequest)>, ApiError> {
    let app = s.app.state::<AppState>();
    if !app.bins.status().ready || app.limiter.public_proxy().is_none() {
        return Err(BUSY);
    }
    let sources = sources(&mut s.access.lock(), device, order)?;
    let cfg = app.settings.read();
    compile(
        order,
        device,
        sources,
        &cfg,
        &app.bins.status().capabilities,
    )
}
/// The analyses and the cover of an order, all of this phone.
fn sources(
    access: &mut Access,
    device: Uuid,
    order: &Order,
) -> Result<Vec<crate::probe::ProbeResult>, ApiError> {
    let session = access.session_mut(device).ok_or(OFFLINE)?;
    let now = Instant::now();
    prune(&mut session.artwork, now);
    if order
        .options
        .artwork
        .is_some_and(|id| !session.artwork.contains_key(&id))
    {
        return Err(ApiError::ArtworkExpired);
    }
    if order.others.len() > 11 {
        return Err(INVALID);
    }
    let mut keys = HashSet::new();
    std::iter::once(&order.probe)
        .chain(&order.others)
        .map(|k| {
            if !keys.insert(k) {
                return Err(INVALID);
            }
            touch(&mut session.pending, k, now).map(|info| info.clone())
        })
        .collect()
}
fn review(requests: &[(Uuid, EnqueueRequest)]) -> bool {
    requests.len() > DIRECT
        || requests.iter().any(|(_, r)| {
            r.delivery.as_ref().is_none_or(|d| !d.temporary)
                || r.duration_s.is_none()
                || r.at.is_some()
                || r.spec.edits.as_ref().is_some_and(|e| e.cover.is_some())
                || r.spec.workshop.whisper.is_some()
                || r.spec.workshop.make_gif.is_some()
                || r.spec.workshop.video_reencode.is_some()
                || r.high_priority
        })
}
// Explicitly project the effective outputs. Never expose the template, directory,
// command line, cookie settings, provider URL or private artwork path.
/// `caps` names each output's encoder (none in the approval list, which shows no encoder).
fn outputs(
    requests: &[(Uuid, EnqueueRequest)],
    caps: Option<&crate::bins::FfmpegCapabilities>,
) -> Vec<Value> {
    requests
        .iter()
        .map(|(_, r)| {
            crate::output::describe(
                &r.spec,
                r.title.as_deref().unwrap_or_default(),
                r.duration_s,
                caps,
            )
        })
        .collect()
}

pub(super) async fn preview(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Json(order): Json<Order>,
) -> Api {
    let requests = prepare(&s, device, &order)?;
    let app = s.app.state::<AppState>();
    let reviewing = app.settings.read().phone_downloads_review;
    // The decision `enqueue` takes now, but duplicates: they are known on sending.
    let wait = if reviewing {
        order.follow.is_some() || review(&requests)
    } else {
        let settled = direct_jobs(&s.access.lock().sessions);
        let queue = app.queue.clone();
        let seen = tokio::task::spawn_blocking(move || Seen::of(settled, &queue.public_snapshot()))
            .await
            .map_err(|_| BUSY)?;
        crowded(&s.access.lock(), device, &seen)
    };
    // The encoder each output names is the one that will run (GPU test of a first start).
    let caps = app.bins.capabilities().await;
    let pc_time = requests
        .first()
        .and_then(|v| v.1.at)
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M UTC%:z")
                .to_string()
        });
    Ok(Json(
        json!({"pcTime":pc_time,"count":requests.len(),"outputs":outputs(&requests, Some(&caps)),"review":wait,"name":requests.first().and_then(|v|v.1.spec.edits.as_ref()).map(|e|&e.name)}),
    ))
}
pub(super) fn approvals(session: &Session) -> Vec<Value> {
    session.requests.iter().filter_map(|(key,r)|{
        let (when,jobs)=r.pending.as_ref()?;
        if when.elapsed().as_secs()>=600{return None}
        let first=&jobs.first()?.1;
        Some(json!({"id":key,"duplicates":r.duplicates,"slots":jobs.iter().map(|j|j.0).collect::<Vec<_>>(),"title":if r.order.follow.is_some(){first.group_title.as_ref()}else{first.title.as_ref()},"count":jobs.len(),"follow":r.order.follow,"format":r.order.format,"outputs":outputs(jobs, None),"destination":r.order.options.destination,"at":first.at,"priority":first.high_priority,"platform":url::Url::parse(&first.url).ok()?.host_str(),"unknown":jobs.iter().any(|j|j.1.duration_s.is_none())}))
    }).collect()
}

pub(super) async fn enqueue(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Json(order): Json<Order>,
) -> Api {
    let key = order.request_id.unwrap_or(order.probe);
    let (record, settled) = {
        let a = s.access.lock();
        let session = a.session(device).ok_or(OFFLINE)?;
        if let Some(receipt) = session.requests.get(&key) {
            return receipt.replay(&order);
        }
        (record_key(session, key), direct_jobs(&a.sessions))
    };
    let jobs = prepare(&s, device, &order)?;
    let app = s.app.state::<AppState>();
    let reviewing = app.settings.read().phone_downloads_review;
    let (queue, library) = (app.queue.clone(), app.library.clone());
    let status = app.bins.status();
    let probed = status.ready.then_some(status.capabilities);
    let subscription = order.follow.is_some();
    let (jobs, duplicates, plan, seen) = tokio::task::spawn_blocking(move || {
        // The queue remembers a request across the connections of this phone: the page
        // treats this as success.
        if queue.received(record).map_err(|_| BUSY)? {
            return Err(ApiError::AlreadyReceived);
        }
        let duplicates = queue.duplicates(&jobs).map_err(|_| BUSY)?;
        let snapshot = queue.public_snapshot();
        let seen = Seen::of(settled, &snapshot);
        // A subscription downloads nothing now: its duplicates are the PC's to see later.
        let plan = (!reviewing && !subscription).then(|| {
            plan(
                &jobs,
                &duplicates,
                device,
                &snapshot,
                probed.as_ref(),
                |id| in_library(&library, id),
            )
        });
        Ok((jobs, duplicates, plan, seen))
    })
    .await
    .map_err(|_| BUSY)??;
    if let Some(filter) = &order.follow {
        if jobs.len() != 1
            || jobs.first().is_none_or(|j| j.1.collection_url.is_none())
            || filter.include.len() > 150
            || filter.minimum > 86400
            || !order.options.subscription_compatible()
            || filter.include.chars().any(char::is_control)
        {
            return Err(INVALID);
        }
    }
    let wait = waits(reviewing, &order, &jobs, &duplicates, false);
    let follow = order.follow.clone();
    let plan = plan.unwrap_or_else(|| Plan::as_asked(&jobs));
    let request = Request {
        jobs,
        duplicates,
        wait,
        plan,
    };
    let step = admit(&mut s.access.lock(), device, key, order, request, &seen)?;
    let (jobs, sends) = match step {
        Step::Answer(answer) => return answer,
        Step::Review => {
            s.update();
            return Ok(Json(json!({"review":true})));
        }
        Step::Queue(jobs, sends) => (jobs, sends),
    };
    if !sends.is_empty() {
        // As the PC's "send to the phone": the files that already exist, never a new copy.
        s.share(device, sends, true).map_err(|_| OFFLINE)?;
    }
    if let Some(filter) = follow {
        subscribe(&s, device, key, &jobs, &filter)?;
    } else if !jobs.is_empty() {
        return submit(s, device, key, jobs).await;
    }
    let a = s.access.lock();
    let receipt = a
        .session(device)
        .and_then(|x| x.requests.get(&key))
        .ok_or(OFFLINE)?;
    receipt.replay(&receipt.order)
}
/// The Library's copy of a file, ready to send if its files are on disk, and whether the
/// Library knows the file at all.
fn in_library(
    library: &crate::library::LibraryStore,
    id: &Identity,
) -> (Option<Vec<transfers::Grant>>, bool) {
    let known = std::cell::Cell::new(false);
    let found = library.find_download(&id.url, |e| {
        let same = crate::queue::intent(&e.spec, None).is_ok_and(|v| v == id.pc);
        known.set(known.get() | same);
        same
    });
    let grants = found.map(|e| {
        std::iter::once(&e.primary_path)
            .chain(&e.extra_paths)
            .filter_map(|p| transfers::Grant::new(p))
            .collect::<Vec<_>>()
    });
    (grants, known.get())
}

/// A request on its way into the session: as compiled, and as it would go straight in.
struct Request {
    jobs: Jobs,
    duplicates: Vec<usize>,
    /// It waits for the PC whatever the queue looks like (`waits`).
    wait: bool,
    plan: Plan,
}
/// What `enqueue` does with a request once this phone's session has its receipt.
enum Step {
    /// The request was known: this is the answer.
    Answer(Api),
    /// It waits for the PC's approval.
    Review,
    /// These jobs go into the queue, and these files of the Library to the phone, now.
    Queue(Jobs, Vec<transfers::Grant>),
}
/// Records a request in the session of the phone that made it. The ceiling is checked
/// here, under the lock, with every job admitted before, those still in flight included;
/// and a file another request of this phone is already bringing is left out.
fn admit(
    access: &mut Access,
    device: Uuid,
    key: Uuid,
    order: Order,
    request: Request,
    seen: &Seen,
) -> Result<Step, ApiError> {
    let session = access.session(device).ok_or(OFFLINE)?;
    if let Some(r) = session.requests.get(&key) {
        return Ok(Step::Answer(r.replay(&order)));
    }
    room(session)?;
    let wait = request.wait || crowded(access, device, seen);
    let session = access.session_mut(device).ok_or(OFFLINE)?;
    let mut receipt = Receipt {
        duplicates: request.duplicates,
        order,
        ids: None,
        pending: None,
        rejected: false,
        expired: false,
        direct: !wait,
        skipped: 0,
        sent: 0,
        admitted: 0,
        keys: vec![],
    };
    if wait {
        receipt.pending = Some((Instant::now(), request.jobs));
        session.requests.insert(key, receipt);
        return Ok(Step::Review);
    }
    let coming = session
        .requests
        .values()
        .filter(|r| r.direct && !seen.settled(r))
        .flat_map(|r| r.keys.iter().cloned())
        .collect::<HashSet<_>>();
    let plan = request.plan;
    let (mut keys, mut jobs) = (vec![], vec![]);
    let mut skipped = plan.skipped;
    for (file, job) in plan.queue {
        if !file.is_empty() && coming.contains(&file) {
            skipped += 1;
        } else {
            keys.push(file);
            jobs.push(job);
        }
    }
    receipt.skipped = skipped;
    receipt.sent = plan.sent;
    receipt.admitted = jobs.len();
    receipt.keys = keys;
    // Nothing to download: the answer is ready now.
    if jobs.is_empty() && receipt.order.follow.is_none() {
        receipt.ids = Some(vec![]);
    }
    session.requests.insert(key, receipt);
    Ok(Step::Queue(jobs, plan.sends))
}

/// The folder a desktop decision picked, when it picked one.
fn decision_folder(folder: Option<&std::path::Path>) -> Result<(), ApiError> {
    match folder {
        Some(p) if !p.is_absolute() => Err(INVALID),
        Some(p) if !p.is_dir() => Err(ApiError::FolderMissing),
        _ => Ok(()),
    }
}

pub(super) async fn decide(
    s: Arc<Server>,
    device: Uuid,
    key: Uuid,
    allow: bool,
    selected: Option<Vec<Uuid>>,
    folder: Option<std::path::PathBuf>,
) -> Result<(), String> {
    // Errors are API error codes, as the rest of the exchange answers the desktop.
    let code = |e: ApiError| e.to_string();
    if allow {
        decision_folder(folder.as_deref()).map_err(code)?;
    }
    let (jobs, subscription) =
        settle(&mut s.access.lock(), device, key, allow, selected, folder).map_err(code)?;
    if let Some(jobs) = jobs {
        if let Some(filter) = subscription {
            return subscribe(&s, device, key, &jobs, &filter).map_err(code);
        }
        let _ = submit(s.clone(), device, key, jobs).await.map_err(code)?;
    }
    s.update();
    Ok(())
}
type Jobs = Vec<(Uuid, EnqueueRequest)>;
/// A local subscription for the collection of a request, allowed on the PC or straight in.
/// It needs the PC to review each new item: it never keeps the pairing or gives the
/// browser access to future items.
fn subscribe(
    s: &Server,
    device: Uuid,
    key: Uuid,
    jobs: &[(Uuid, EnqueueRequest)],
    filter: &Subscription,
) -> Result<(), ApiError> {
    let req = &jobs.first().ok_or(ApiError::ReceiptConflict)?.1;
    let url = req.collection_url.as_ref().ok_or(INVALID)?;
    let key_url = crate::classify::classify_url(url)
        .map_err(|_| INVALID)?
        .normalized_url;
    let mut spec = req.spec.clone();
    spec.extra_ytdlp_args.clear();
    spec.edits = None;
    let row = json!({"id":format!("collection:{key_url}"),"title":req.group_title.as_ref().or(req.title.as_ref()),"url":key_url,
        "spec":spec,"seen":[],"pending":[],"last":0,"next":chrono::Utc::now().timestamp_millis()+5000,
        "interval":60,"baseline":true,"automatic":false,"paused":false,"failed":false,"include":filter.include,
        "exclude":"","min":filter.minimum,"max":0,"shorts":filter.shorts,"live":false,"premieres":false});
    let result = s.app.state::<AppState>().queue.create_follow(row);
    {
        let mut a = s.access.lock();
        if let Some(r) = a.session_mut(device).and_then(|x| x.requests.get_mut(&key)) {
            if result.is_ok() {
                r.ids = Some(vec![])
            } else {
                r.rejected = true
            }
        }
    }
    use tauri::Emitter;
    let _ = s.app.emit_to("main", "follow:changed", ());
    s.update();
    result.map_err(|_| INVALID)
}
/// The PC's decision on a request of the phone `device`: the jobs to queue and the
/// subscription to create, when it allows them in time. Only that phone's request.
fn settle(
    access: &mut Access,
    device: Uuid,
    key: Uuid,
    allow: bool,
    selected: Option<Vec<Uuid>>,
    folder: Option<PathBuf>,
) -> Result<(Option<Jobs>, Option<Subscription>), ApiError> {
    let r = access
        .session_mut(device)
        .and_then(|x| x.requests.get_mut(&key))
        .ok_or(OFFLINE)?;
    if allow && r.order.follow.is_none() {
        let (_, current) = r.pending.as_ref().ok_or(ApiError::ReceiptConflict)?;
        if let Some(ids) = &selected {
            if ids.is_empty()
                || ids.len() > current.len()
                || ids.iter().any(|id| !current.iter().any(|v| v.0 == *id))
            {
                return Err(ApiError::ReceiptConflict);
            }
        } else if !r.duplicates.is_empty() {
            // Duplicates need the reviewed selection.
            return Err(INVALID);
        }
    }
    let (when, mut jobs) = r.pending.take().ok_or(ApiError::ReceiptConflict)?;
    if allow && r.order.follow.is_none() {
        if let Some(ids) = selected {
            jobs.retain(|(id, _)| ids.contains(id));
        }
        if let Some(root) = folder {
            for (_, req) in &mut jobs {
                if !req.delivery.as_ref().is_some_and(|d| d.temporary) {
                    req.spec.output_root = root.clone()
                }
            }
        }
    }
    Ok(if !allow {
        r.rejected = true;
        (None, None)
    } else if when.elapsed().as_secs() >= 600 {
        r.expired = true;
        (None, None)
    } else {
        (Some(jobs), r.order.follow.clone())
    })
}

async fn submit(s: Arc<Server>, device: Uuid, key: Uuid, jobs: Jobs) -> Api {
    let queue = s.app.state::<AppState>().queue.clone();
    tokio::task::spawn_blocking(move || {
        let record = record_key(s.access.lock().session(device).ok_or(OFFLINE)?, key);
        let result = queue.enqueue_batch(jobs, Some((device, record)));
        let mut a = s.access.lock();
        let session = a.session_mut(device).ok_or(OFFLINE)?;
        let Ok(jobs) = result else {
            session.requests.remove(&key);
            return Err(BUSY);
        };
        let receipt = session.requests.get_mut(&key).ok_or(OFFLINE)?;
        receipt.ids = Some(jobs.iter().map(|j| j.id).collect());
        s.wake();
        receipt.replay(&receipt.order)
    })
    .await
    .map_err(|_| BUSY)?
}
pub(super) async fn control(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Path((id, action)): Path<(Uuid, String)>,
) -> Api {
    if !matches!(action.as_str(), "pause" | "resume" | "cancel" | "retry") {
        return Err(INVALID);
    }
    let queue = s.app.state::<AppState>().queue.clone();
    if !controllable(queue.get_job(id).as_ref(), device, &action) {
        return Err(INVALID);
    }
    tokio::task::spawn_blocking(move || match action.as_str() {
        "pause" => queue.pause_job(id),
        "resume" | "retry" => queue.resume_job(id),
        "cancel" => queue.cancel_job(id),
        _ => (),
    })
    .await
    .map_err(|_| INVALID)?;
    s.wake();
    Ok(Json(json!({})))
}
/// Whether the phone `device` may act on this job: only one it asked for, in a state
/// that allows the action. Another phone's job is, here, a job that does not exist.
fn controllable(job: Option<&Job>, device: Uuid, action: &str) -> bool {
    job.is_some_and(|j| {
        j.remote_origin == Some(device)
            && if action == "retry" {
                j.state == JobState::Failed && j.attempts < 4
            } else {
                !j.state.is_terminal()
            }
    })
}
#[test]
fn mobile_options_are_bounded() {
    assert!(supported("https://youtu.be/dQw4w9WgXcQ"));
    for u in [
        "http://localhost",
        "https://spotify.com",
        "file:///file",
        "https://127.0.0.1",
        "https://user@youtube.com/",
    ] {
        assert!(!supported(u))
    }
    assert_eq!(selection("mp4", Some(9999)).unwrap().max_height, Some(8640));
    assert!(selection("other", None).is_err());
}

#[test]
fn replay_requires_identical_committed_intent() {
    let order: Order =
        serde_json::from_value(json!({"probe":Uuid::new_v4(),"format":"mp3"})).unwrap();
    let mut r = Receipt {
        duplicates: vec![],
        pending: None,
        rejected: false,
        expired: false,
        order: order.clone(),
        ids: None,
        direct: false,
        skipped: 0,
        sent: 0,
        admitted: 0,
        keys: vec![],
    };
    assert_eq!(r.replay(&order).unwrap_err(), BUSY);
    r.ids = Some(vec![Uuid::new_v4()]);
    assert!(r.replay(&order).is_ok());
    assert_eq!(
        r.replay(&Order {
            format: "wav".into(),
            ..order
        })
        .unwrap_err(),
        ApiError::ReceiptConflict
    );
}

#[test]
fn download_routes_answer_with_c7_codes() {
    assert_eq!(
        check_link("https://open.spotify.com/track/abc"),
        Err(ApiError::Drm)
    );
    assert_eq!(
        check_link("https://example.com/a"),
        Err(ApiError::UnsupportedLink)
    );
    assert_eq!(check_link("https://youtu.be/dQw4w9WgXcQ"), Ok(()));
    for (code, error) in [
        ("bot_check", ApiError::ProviderLogin),
        ("auth_required", ApiError::ProviderLogin),
        ("http_429", ApiError::ProviderBusy),
        ("anti_bot_403", ApiError::ProviderBusy),
        ("unsupported_url", ApiError::UnsupportedLink),
        ("disk_full", ApiError::StorageFull),
        ("network_transient", ApiError::ProbeFailed),
    ] {
        assert_eq!(probe_error(code), error, "{code}");
    }
    let order: Order =
        serde_json::from_value(json!({"probe":Uuid::new_v4(),"format":"mp3"})).unwrap();
    let r = Receipt {
        duplicates: vec![],
        pending: None,
        rejected: false,
        expired: false,
        order: order.clone(),
        ids: Some(vec![Uuid::new_v4()]),
        direct: false,
        skipped: 0,
        sent: 0,
        admitted: 0,
        keys: vec![],
    };
    assert_eq!(
        r.replay(&Order {
            format: "wav".into(),
            ..order
        })
        .unwrap_err(),
        ApiError::ReceiptConflict
    );
}

#[test]
fn a_request_nobody_decided_expires_instead_of_being_declined() {
    let order: Order =
        serde_json::from_value(json!({"probe":Uuid::new_v4(),"format":"mp3"})).unwrap();
    let asked = Instant::now();
    let mut r = Receipt {
        duplicates: vec![],
        pending: Some((asked, vec![])),
        rejected: false,
        expired: false,
        order: order.clone(),
        ids: None,
        direct: false,
        skipped: 0,
        sent: 0,
        admitted: 0,
        keys: vec![],
    };
    assert!(!r.lapse(asked + Duration::from_secs(599)));
    let now = asked + Duration::from_secs(601);
    assert!(r.lapse(now));
    let view = r.view(&Uuid::nil());
    assert_eq!(
        (&view["pending"], &view["declined"], &view["expired"]),
        (&json!(false), &json!(false), &json!(true))
    );
    assert_eq!(r.replay(&order).unwrap_err(), ApiError::ReceiptConflict);
    assert!(!r.lapse(now), "only once");
}

#[test]
fn a_desktop_decision_answers_with_c7_codes() {
    assert_eq!(decision_folder(None), Ok(()));
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(decision_folder(Some(dir.path())), Ok(()));
    assert_eq!(
        decision_folder(Some(&dir.path().join("gone"))),
        Err(ApiError::FolderMissing)
    );
    assert_eq!(
        decision_folder(Some(std::path::Path::new("relative"))),
        Err(ApiError::Invalid)
    );
}

#[test]
fn an_analysis_renews_with_use_and_expires_after_an_idle_hour() {
    let fresh = Uuid::new_v4();
    let stale = Uuid::new_v4();
    // The clock goes forward, never back: on Windows an `Instant` starts when the machine does,
    // and a CI machine may be minutes old.
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    let now = at(3700);
    let mut pending = HashMap::from([(fresh, (at(700), ())), (stale, (start, ()))]);
    assert!(touch(&mut pending, &fresh, now).is_ok());
    assert_eq!(pending[&fresh].0, now, "used now");
    assert_eq!(
        touch(&mut pending, &stale, now).map(|_| ()),
        Err(ApiError::AnalysisExpired)
    );
    assert_eq!(
        touch(&mut pending, &Uuid::new_v4(), now).map(|_| ()),
        Err(ApiError::AnalysisExpired)
    );
    let mut artwork = HashMap::from([(fresh, at(3690)), (stale, start)]);
    prune(&mut artwork, now);
    assert!(artwork.contains_key(&fresh) && !artwork.contains_key(&stale));
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Sample {
    probe: Uuid,
    start: f64,
}
pub(super) async fn sample(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Json(p): Json<Sample>,
) -> Api {
    let (url, end, cancel) = clip(&mut s.access.lock(), device, &p)?;
    let held = turn(&s.probe_slot, device, &cancel, TURN_WAIT).await?;
    let id = Uuid::new_v4();
    let future = crate::remote_preview::generate(
        s.app.state::<AppState>(),
        url,
        p.start,
        end,
        id,
        true,
        false,
    );
    tokio::pin!(future);
    let asset = tokio::select! {
        result=&mut future=>result.map_err(|_|ApiError::ProbeFailed)?,
        _=cancel.cancelled()=>{crate::remote_preview::cancel_sample(id);return Err(OFFLINE)}
    };
    drop(held);
    if let Some(token) = asset.token {
        crate::studio::revoke_media(token)
    }
    let grant = transfers::Grant::new(&asset.path).ok_or(INVALID)?;
    let reply = json!({"id":grant.id,"start":p.start,"audio":asset.video.is_none()});
    let mut a = s.access.lock();
    a.session_mut(device).ok_or(OFFLINE)?.sample = Some((Instant::now(), grant));
    Ok(Json(reply))
}
/// What a clip preview of one of this phone's analyses needs: its link, where the clip
/// ends and the end of the session.
fn clip(
    access: &mut Access,
    device: Uuid,
    p: &Sample,
) -> Result<(String, f64, CancellationToken), ApiError> {
    let session = access.session_mut(device).ok_or(OFFLINE)?;
    let cancel = session.cancel.child_token();
    let info = touch(&mut session.pending, &p.probe, Instant::now())?;
    if info.is_live || info.is_playlist || !supported(&info.url) || !p.start.is_finite() {
        return Err(INVALID);
    }
    let end = info.duration_s.ok_or(INVALID)?.min(p.start + 30.);
    Ok((info.url.clone(), end, cancel))
}

pub(super) fn expire(session: &mut Session, now: Instant) -> bool {
    let age = |t: Instant| now.saturating_duration_since(t).as_secs();
    let mut changed = false;
    for r in session.requests.values_mut() {
        changed |= r.lapse(now);
    }
    if session.sample.as_ref().is_some_and(|(t, _)| age(*t) >= 600) {
        session.sample = None
    }
    // The files stay for queued jobs; `cleanup_incoming` removes them a day later.
    prune(&mut session.artwork, now);
    session.pending.retain(|_, (t, _)| age(*t) < ANALYSIS_TTL_S);
    let pending = &session.pending;
    session.cursors.retain(|key, _| pending.contains_key(key));
    changed
}
pub(super) fn receipts(session: &Session) -> Vec<Value> {
    session
        .requests
        .iter()
        .map(|(key, r)| r.view(key))
        .collect()
}

pub(super) struct Cursor {
    key: Uuid,
    start: u32,
    identity: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Next {
    probe: Uuid,
    cursor: Uuid,
}
fn item_id(item: &crate::probe::PlaylistEntryPreview) -> String {
    if item.id.is_empty() {
        item.url.clone()
    } else {
        item.id.clone()
    }
}
pub(super) async fn more(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Json(data): Json<Next>,
) -> Api {
    let (cls, start, anchor, cancel) = continuation(&mut s.access.lock(), device, &data)?;
    let held = turn(&s.probe_slot, device, &cancel, TURN_WAIT).await?;
    let app = s.app.state::<AppState>();
    let proxy = app.limiter.public_proxy().ok_or(BUSY)?;
    let reading =
        crate::probe::collection_page(&cls, start, &app.bins, Some(proxy), CookieSource::None);
    let page = until_end(&cancel, reading)
        .await?
        .map_err(|_| ApiError::ProbeFailed)?;
    drop(held);
    // The collection changed since the analysis: the phone analyzes it again.
    if !anchor.strip_prefix("hash:").map_or_else(
        || page.entries.first().is_some_and(|e| item_id(e) == anchor),
        |hash| hash == page.first,
    ) {
        return Err(ApiError::AnalysisExpired);
    }
    let mut a = s.access.lock();
    let session = a.session_mut(device).ok_or(OFFLINE)?;
    if !session
        .cursors
        .get(&data.probe)
        .is_some_and(|c| c.key == data.cursor)
    {
        return Err(ApiError::AnalysisExpired);
    }
    let info = touch(&mut session.pending, &data.probe, Instant::now())?;
    let mut seen = info
        .entries
        .iter()
        .map(item_id)
        .collect::<std::collections::HashSet<_>>();
    let fresh = page
        .entries
        .into_iter()
        .filter(|e| seen.insert(item_id(e)))
        .collect::<Vec<_>>();
    let entries = items(&fresh);
    info.entries.extend(fresh);
    session.cursors.remove(&data.probe);
    let cursor = if let (Some(start), Some(hash)) = (page.next, page.anchor) {
        let key = Uuid::new_v4();
        session.cursors.insert(
            data.probe,
            Cursor {
                key,
                start,
                identity: format!("hash:{hash}"),
            },
        );
        Some(key)
    } else {
        None
    };
    Ok(Json(json!({"entries":entries,"cursor":cursor})))
}
/// Where the next page of one of this phone's lists starts: the list, the position, the
/// item that must open the page and the end of the session.
fn continuation(
    access: &mut Access,
    device: Uuid,
    next: &Next,
) -> Result<
    (
        crate::classify::Classification,
        u32,
        String,
        CancellationToken,
    ),
    ApiError,
> {
    let session = access.session_mut(device).ok_or(OFFLINE)?;
    let loaded = session
        .pending
        .values()
        .map(|(_, p)| p.entries.len())
        .sum::<usize>();
    let cls = touch(&mut session.pending, &next.probe, Instant::now())?
        .classification
        .clone();
    let cursor = session
        .cursors
        .get(&next.probe)
        .filter(|c| c.key == next.cursor)
        .ok_or(ApiError::AnalysisExpired)?;
    if cursor.start > 10000 || loaded > 9900 {
        return Err(BUSY);
    }
    let anchor = cursor.identity.clone();
    Ok((cls, cursor.start, anchor, session.cancel.clone()))
}

#[cfg(test)]
mod phones {
    use super::*;

    const LINK: &str = "https://www.youtube.com/watch?v=dQw4w9WgXcQ";
    fn analysis() -> crate::probe::ProbeResult {
        serde_json::from_value(json!({"url":LINK,
            "classification":crate::classify::classify_url(LINK).unwrap(),"extractor_key":"Youtube",
            "id":"x","title":"Faixa","channel_or_artist":"Canal","upload_date":null,"duration_s":120.0,
            "thumb_url":"https://i.ytimg.com/vi/x/hq.jpg","is_portrait":false,"is_playlist":false,
            "playlist_title":null,"playlist_count":null,"entries":[],"video_resolutions":[],
            "best_audio_bytes":null,"best_audio_acodec":"opus","audio_languages":[],
            "manual_subtitles":[],"auto_subtitles":[],"chapters":[],"is_live":false,
            "is_upcoming":false,"release_timestamp":null}))
        .unwrap()
    }
    /// A paired phone of the conversation `name`.
    fn phone(name: &str) -> Session {
        let mut s = Session::new(
            Uuid::new_v4(),
            String::new(),
            name.into(),
            String::new(),
            CancellationToken::new(),
        );
        s.phone = Some(conversations::Phone {
            id: name.into(),
            key_hash: String::new(),
            name: name.into(),
        });
        s
    }
    fn order(probe: Uuid, options: Value) -> Order {
        serde_json::from_value(json!({"probe":probe,"format":"mp3","options":options})).unwrap()
    }
    fn receipt(pending: Option<Jobs>, ids: Option<Vec<Uuid>>) -> Receipt {
        Receipt {
            duplicates: vec![],
            pending: pending.map(|jobs| (Instant::now(), jobs)),
            rejected: false,
            expired: false,
            order: order(Uuid::new_v4(), json!({})),
            ids,
            direct: false,
            skipped: 0,
            sent: 0,
            admitted: 0,
            keys: vec![],
        }
    }
    /// What a phone owns: an analysis with the cursor of its next page, a cover and a
    /// request waiting for the PC.
    struct Owned {
        probe: Uuid,
        cursor: Uuid,
        cover: Uuid,
        request: Uuid,
    }
    fn stocked(name: &str) -> (Session, Owned) {
        let mut s = phone(name);
        let ids = Owned {
            probe: Uuid::new_v4(),
            cursor: Uuid::new_v4(),
            cover: Uuid::new_v4(),
            request: Uuid::new_v4(),
        };
        let next = Cursor {
            key: ids.cursor,
            start: 101,
            identity: "item".into(),
        };
        keep(&mut s, ids.probe, analysis(), Some(next));
        s.artwork.insert(ids.cover, Instant::now());
        let jobs = compile(
            &order(ids.probe, json!({})),
            s.id,
            vec![analysis()],
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        s.requests.insert(ids.request, receipt(Some(jobs), None));
        (s, ids)
    }

    /// From the phone `me`, every lookup of an id of the other phone answers exactly as a
    /// random id, and its own ids work.
    fn only_its_own(access: &mut Access, me: Uuid, mine: &Owned, theirs: &Owned) {
        let random = Uuid::new_v4();
        let expired = Some(ApiError::AnalysisExpired);

        // Analyses and their covers.
        assert_eq!(thumb(access, me, &theirs.probe).err(), expired);
        assert_eq!(thumb(access, me, &random).err(), expired);
        assert!(thumb(access, me, &mine.probe).is_ok());

        // An order: its analyses and its uploaded cover.
        let mut sources_of = |probe, options, others| {
            let mut o = order(probe, options);
            o.others = others;
            sources(access, me, &o).err()
        };
        assert_eq!(sources_of(theirs.probe, json!({}), vec![]), expired);
        assert_eq!(sources_of(random, json!({}), vec![]), expired);
        assert_eq!(sources_of(mine.probe, json!({}), vec![]), None);
        assert_eq!(
            sources_of(mine.probe, json!({}), vec![theirs.probe]),
            expired
        );
        assert_eq!(sources_of(mine.probe, json!({}), vec![random]), expired);
        let artwork = Some(ApiError::ArtworkExpired);
        let cover = |id: Uuid| json!({ "artwork": id });
        assert_eq!(sources_of(mine.probe, cover(theirs.cover), vec![]), artwork);
        assert_eq!(sources_of(mine.probe, cover(random), vec![]), artwork);
        assert_eq!(sources_of(mine.probe, cover(mine.cover), vec![]), None);

        // Clip previews.
        let sample = |probe| Sample { probe, start: 0. };
        assert_eq!(clip(access, me, &sample(theirs.probe)).err(), expired);
        assert_eq!(clip(access, me, &sample(random)).err(), expired);
        assert!(clip(access, me, &sample(mine.probe)).is_ok());

        // Cursors of list pages: the other phone's, or its cursor on an own analysis.
        let next = |probe, cursor| Next { probe, cursor };
        for (probe, cursor) in [
            (theirs.probe, theirs.cursor),
            (random, random),
            (mine.probe, theirs.cursor),
            (mine.probe, random),
        ] {
            assert_eq!(
                continuation(access, me, &next(probe, cursor)).err(),
                expired
            );
        }
        let own = continuation(access, me, &next(mine.probe, mine.cursor)).unwrap();
        assert_eq!((own.1, own.2.as_str()), (101, "item"));

        // Requests: the phone's view and the PC's approval cards.
        let session = access.session(me).unwrap();
        assert!(session.requests.get(&theirs.request).is_none());
        let listed = |values: Vec<Value>| {
            values
                .iter()
                .map(|v| v["id"].as_str().unwrap_or_default().to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(listed(receipts(session)), [mine.request.to_string()]);
        assert_eq!(listed(approvals(session)), [mine.request.to_string()]);
    }

    #[test]
    fn an_id_of_another_phone_answers_like_a_random_one() {
        let (a, mine) = stocked("a");
        let (b, theirs) = stocked("b");
        let (ia, ib) = (a.id, b.id);
        let mut access = Access::default();
        access.sessions.extend([a, b]);
        only_its_own(&mut access, ia, &mine, &theirs);
        only_its_own(&mut access, ib, &theirs, &mine);

        // The PC decides a request only with the session of the phone that made it.
        let random = Uuid::new_v4();
        for allow in [true, false] {
            for key in [theirs.request, random] {
                let decided = settle(&mut access, ia, key, allow, None, None);
                assert_eq!(decided.err(), Some(OFFLINE));
            }
        }
        let waiting = |access: &Access, device, key| {
            access
                .session(device)
                .and_then(|s| s.requests.get(&key))
                .is_some_and(|r| r.pending.is_some() && !r.rejected)
        };
        assert!(
            waiting(&access, ib, theirs.request),
            "B's request is untouched"
        );
        assert!(matches!(
            settle(&mut access, ib, theirs.request, false, None, None),
            Ok((None, None))
        ));
        assert!(!waiting(&access, ib, theirs.request));
        assert!(
            waiting(&access, ia, mine.request),
            "A's request is untouched"
        );

        // Jobs in the queue.
        let mut job = crate::job::test_job(std::path::Path::new("x"), JobState::Queued);
        job.remote_origin = Some(ib);
        for action in ["pause", "resume", "cancel"] {
            assert!(!controllable(Some(&job), ia, action));
            assert!(!controllable(None, ia, action));
            assert!(controllable(Some(&job), ib, action));
        }
    }

    #[test]
    fn the_queue_records_a_request_within_its_conversation() {
        let key = Uuid::new_v4();
        let (a, b, a_again) = (phone("a"), phone("b"), phone("a"));
        assert_eq!(
            record_key(&a, key),
            record_key(&a_again, key),
            "a phone that pairs again finds its own requests"
        );
        assert_ne!(
            record_key(&a, key),
            record_key(&b, key),
            "the same id from another phone is another request"
        );
        assert_ne!(record_key(&a, key), key);
        assert_ne!(record_key(&a, key), record_key(&a, Uuid::new_v4()));
        let (mut x, mut y) = (phone("a"), phone("a"));
        x.phone = None;
        y.phone = None;
        assert_ne!(record_key(&x, key), record_key(&a, key));
        assert_ne!(
            record_key(&x, key),
            record_key(&y, key),
            "without a conversation, within the connection"
        );
    }

    #[test]
    fn each_phone_has_its_own_limits() {
        let mut access = Access::default();
        access.sessions.extend([phone("a"), phone("b")]);
        let (ia, ib) = (access.sessions[0].id, access.sessions[1].id);
        let mut both = |f: &mut dyn FnMut(&mut Session, &mut Session)| {
            let (left, right) = access.sessions.split_at_mut(1);
            f(&mut left[0], &mut right[0])
        };

        // Analyses: A's newest replaces A's oldest, never one of B's.
        both(&mut |a, b| {
            let (oldest, of_b) = (Uuid::new_v4(), Uuid::new_v4());
            keep(b, of_b, analysis(), None);
            keep(a, oldest, analysis(), None);
            if let Some(entry) = a.pending.get_mut(&oldest) {
                entry.0 -= Duration::from_millis(1);
            }
            for _ in 0..ANALYSES {
                keep(a, Uuid::new_v4(), analysis(), None);
            }
            assert_eq!(a.pending.len(), ANALYSES);
            assert!(!a.pending.contains_key(&oldest));
            assert_eq!(b.pending.len(), 1);
            for _ in 1..ANALYSES {
                keep(b, Uuid::new_v4(), analysis(), None);
            }
            assert_eq!(b.pending.len(), ANALYSES);
            assert!(b.pending.contains_key(&of_b));
        });

        // Covers.
        both(&mut |a, b| {
            for _ in 0..COVERS {
                assert_eq!(artwork_room(a), Ok(()));
                a.artwork.insert(Uuid::new_v4(), Instant::now());
            }
            assert_eq!(artwork_room(a), Err(ApiError::ArtworkLimit));
            assert_eq!(artwork_room(b), Ok(()));
        });

        // Requests waiting for the PC, then the requests of the connection.
        both(&mut |a, b| {
            for _ in 0..AWAITING {
                assert_eq!(room(a), Ok(()));
                a.requests
                    .insert(Uuid::new_v4(), receipt(Some(vec![]), None));
            }
            assert_eq!(room(a), Err(BUSY));
            assert_eq!(room(b), Ok(()));
            for _ in AWAITING..REQUESTS {
                a.requests
                    .insert(Uuid::new_v4(), receipt(None, Some(vec![])));
            }
            assert_eq!(room(a), Err(ApiError::Quota));
            assert_eq!(room(b), Ok(()));
        });

        assert!(access.session(ia).is_some() && access.session(ib).is_some());
    }

    fn queued_job() -> Job {
        crate::job::test_job(std::path::Path::new("x"), JobState::Queued)
    }
    /// `n` requests of `DIRECT` unfinished downloads each, `direct` or approved on the PC.
    fn fill(s: &mut Session, n: usize, direct: bool, queue: &mut Vec<Job>) {
        for _ in 0..n {
            let jobs = (0..DIRECT).map(|_| queued_job()).collect::<Vec<_>>();
            let mut r = receipt(None, Some(jobs.iter().map(|j| j.id).collect()));
            r.direct = direct;
            s.requests.insert(Uuid::new_v4(), r);
            queue.extend(jobs);
        }
    }

    /// Whether the next request of the phone `i` waits for the PC because of the queue.
    fn asks(access: &Access, i: usize, queue: &[Job]) -> bool {
        let seen = Seen::of(direct_jobs(&access.sessions), queue);
        crowded(access, access.sessions[i].id, &seen)
    }
    /// One request that went straight in with a list of `n` unfinished downloads.
    fn list(s: &mut Session, n: usize, queue: &mut Vec<Job>) {
        let jobs = (0..n).map(|_| queued_job()).collect::<Vec<_>>();
        let mut r = receipt(None, Some(jobs.iter().map(|j| j.id).collect()));
        r.direct = true;
        s.requests.insert(Uuid::new_v4(), r);
        queue.extend(jobs);
    }

    #[test]
    fn a_phone_alone_never_sees_a_difference_up_to_the_old_ceiling() {
        let mut access = Access::default();
        access.sessions.push(phone("a"));
        // Downloads of its earlier connections belong to no live request.
        let mut queue = (0..QUEUED).map(|_| queued_job()).collect::<Vec<_>>();
        // Every request the connection allows still goes straight in, up to the last one.
        for made in 0..REQUESTS {
            assert_eq!(room(&access.sessions[0]), Ok(()));
            assert!(!asks(&access, 0, &queue), "request {}", made + 1);
            fill(&mut access.sessions[0], 1, true, &mut queue);
        }
        assert_eq!(
            room(&access.sessions[0]),
            Err(ApiError::Quota),
            "and then the quota, as before"
        );
        // A batch the PC approved never counts either.
        let mut approved = phone("b");
        let mut big = (0..QUEUED * 2).map(|_| queued_job()).collect::<Vec<_>>();
        let ids = big.iter().map(|j| j.id).collect();
        approved
            .requests
            .insert(Uuid::new_v4(), receipt(None, Some(ids)));
        queue.append(&mut big);
        let alone = Access {
            sessions: vec![approved],
            ..Default::default()
        };
        assert!(!asks(&alone, 0, &queue));
    }

    /// The security review's proof (`sec_poc_one_phone_alone_sends_the_others_to_review`),
    /// fixed: after A's 100 requests, B's next request still goes straight in, and so does
    /// every request B's connection allows.
    #[test]
    fn one_phone_alone_never_sends_the_others_to_review() {
        let mut access = Access::default();
        access.sessions.extend([phone("a"), phone("b")]);
        let mut queue = vec![];
        for _ in 0..REQUESTS {
            assert!(!asks(&access, 0, &queue));
            fill(&mut access.sessions[0], 1, true, &mut queue);
        }
        assert_eq!(room(&access.sessions[1]), Ok(()));
        assert!(!asks(&access, 1, &queue), "B's request goes straight in");
        for _ in 1..REQUESTS {
            fill(&mut access.sessions[1], 1, true, &mut queue);
            assert!(!asks(&access, 1, &queue));
        }
        assert_eq!(room(&access.sessions[1]), Ok(()), "B's last request too");
    }

    #[test]
    fn four_phones_together_stay_within_the_ceiling() {
        let mut access = Access::default();
        access
            .sessions
            .extend([phone("a"), phone("b"), phone("c"), phone("d")]);
        let mut queue = vec![];
        let share = QUEUED / DIRECT / MAX_PHONES;
        for (i, s) in access.sessions.iter_mut().enumerate() {
            fill(s, share - usize::from(i == 3), true, &mut queue);
            // Approved on the PC: never counted.
            fill(s, 1, false, &mut queue);
        }
        let phones = 0..access.sessions.len();
        assert!(
            phones.clone().all(|i| !asks(&access, i, &queue)),
            "one short"
        );
        fill(&mut access.sessions[3], 1, true, &mut queue);
        let direct = direct_jobs(&access.sessions);
        assert_eq!(direct.len(), QUEUED);
        assert!(
            phones.clone().all(|i| asks(&access, i, &queue)),
            "the next request of any phone waits for the PC"
        );
        // One download ends: the queue is open again for everyone.
        if let Some(j) = queue.iter_mut().find(|j| direct.contains(&j.id)) {
            j.state = JobState::Done;
        }
        assert!(phones.clone().all(|i| !asks(&access, i, &queue)));
        for s in &access.sessions {
            assert_eq!(room(s), Ok(()), "each phone still within its own limits");
        }
    }

    #[test]
    fn going_straight_in_one_phone_with_long_lists_stops_at_its_own_ceiling() {
        let mut access = Access::default();
        access.sessions.extend([phone("a"), phone("b")]);
        let mut queue = vec![];
        // Whole lists go straight in: A's own ceiling stops A, never B.
        for _ in 0..PHONE_QUEUED / 100 {
            assert!(!asks(&access, 0, &queue));
            list(&mut access.sessions[0], 100, &mut queue);
        }
        assert!(
            asks(&access, 0, &queue),
            "A's next request waits for the PC"
        );
        assert!(!asks(&access, 1, &queue), "B's goes straight in");
        // Even past its ceiling by a last long list, A alone stays below the total.
        let last = direct_jobs([&access.sessions[0]]);
        if let Some(j) = queue.iter_mut().find(|j| last.contains(&j.id)) {
            j.state = JobState::Done;
        }
        assert!(!asks(&access, 0, &queue));
        list(&mut access.sessions[0], 100, &mut queue);
        assert!(direct_jobs(&access.sessions).len() < QUEUED);
        assert!(!asks(&access, 1, &queue));
    }

    /// Requests that waited for the PC before 2.0.0, compiled as the phone asks for them.
    fn reviewed_before() -> Vec<(&'static str, Order, Jobs)> {
        let caps = crate::bins::FfmpegCapabilities {
            has_whisper: true,
            ..Default::default()
        };
        let compile_as = |options: Value, extra: Value, src: crate::probe::ProbeResult| {
            let mut o = json!({"probe":Uuid::new_v4(),"format":"mp3","options":options});
            if let (Some(base), Some(add)) = (o.as_object_mut(), extra.as_object()) {
                base.extend(add.clone());
            }
            let order: Order = serde_json::from_value(o).unwrap();
            let jobs = compile(
                &order,
                Uuid::new_v4(),
                vec![src],
                &Default::default(),
                &caps,
            )
            .unwrap();
            (order, jobs)
        };
        let list = "https://www.youtube.com/playlist?list=PL123";
        let mut playlist = analysis();
        playlist.url = list.into();
        playlist.is_playlist = true;
        playlist.duration_s = None;
        playlist.classification = crate::classify::classify_url(list).unwrap();
        playlist.entries = (1..=5)
            .map(|i| {
                serde_json::from_value(json!({"index":i,"id":format!("v{i}"),
                    "url":format!("https://www.youtube.com/watch?v=dQw4w9WgXc{i}"),"title":"Faixa",
                    "uploader":null,"duration_s":60.0,"thumb_url":null,"is_short":false,"is_live":false}))
                .unwrap()
            })
            .collect();
        let at = chrono::Utc::now().timestamp() + 3600;
        let follow = json!({"follow":{"include":"","minimum":0,"shorts":false}});
        let cases = [
            (
                "a list of 5",
                json!({}),
                json!({"entries":[1,2,3,4,5]}),
                playlist.clone(),
            ),
            (
                "a copy on the PC",
                json!({"destination":"both"}),
                json!({}),
                analysis(),
            ),
            ("scheduled", json!({ "at": at }), json!({}), analysis()),
            ("priority", json!({"now":true}), json!({}), analysis()),
            (
                "the Workshop",
                json!({"speech":true}),
                json!({}),
                analysis(),
            ),
            (
                "a subscription",
                json!({}),
                json!({"entries":[1]}),
                playlist,
            ),
        ];
        cases
            .into_iter()
            .map(|(name, options, mut extra, src)| {
                if name == "a subscription" {
                    extra["follow"] = follow["follow"].clone();
                }
                let (order, jobs) = compile_as(options, extra, src);
                (name, order, jobs)
            })
            .collect()
    }

    #[test]
    fn going_straight_in_nothing_but_a_crowded_queue_waits_for_the_pc() {
        for (name, order, jobs) in reviewed_before() {
            assert!(
                order.follow.is_some() || review(&jobs),
                "{name} waited before"
            );
            assert!(!waits(false, &order, &jobs, &[], false), "{name} goes in");
            assert!(
                waits(false, &order, &jobs, &[], true),
                "{name}: crowded waits"
            );
            // With the PC reviewing phone downloads, as before.
            assert!(waits(true, &order, &jobs, &[], false), "{name} waits");
        }
        let (_, order, jobs) = reviewed_before().remove(1);
        assert!(
            !waits(false, &order, &jobs, &[0], false),
            "a duplicate goes out"
        );
        assert!(
            waits(true, &order, &jobs, &[0], false),
            "a duplicate waits, as before"
        );
        let mut simple = jobs.clone();
        simple[0].1.delivery = Some(crate::mobile::Delivery {
            device: Uuid::new_v4(),
            temporary: true,
            remote: true,
        });
        assert!(!review(&simple));
        assert!(!waits(true, &order, &simple, &[], false), "as before");
    }

    /// A request that goes straight in, planned against `queue` and a Library that has
    /// `library` (its copy's files, and whether it knows the file at all).
    fn planned(
        jobs: &Jobs,
        duplicates: &[usize],
        device: Uuid,
        queue: &[Job],
        library: (Option<Vec<transfers::Grant>>, bool),
    ) -> Plan {
        let asked = std::cell::Cell::new(0);
        let plan = plan(jobs, duplicates, device, queue, None, |_| {
            asked.set(asked.get() + 1);
            library.clone()
        });
        if jobs.iter().all(|j| j.1.delivery.is_none()) {
            assert_eq!(
                asked.get(),
                0,
                "the PC's own copy never looks for one to send"
            );
        }
        plan
    }
    /// One compiled request for the destination `destination` ("computer", "phone", "both").
    fn to(destination: &str, device: Uuid) -> (Order, Jobs) {
        let order = order(Uuid::new_v4(), json!({ "destination": destination }));
        let jobs = compile(
            &order,
            device,
            vec![analysis()],
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
        (order, jobs)
    }
    /// A job still in the queue that makes the same file as `r`, for `delivery`.
    fn same_as(r: &EnqueueRequest, delivery: Option<Delivery>) -> Job {
        let mut j = queued_job();
        j.dedup_key = crate::classify::normalize_url_for_dedup(&r.url).unwrap();
        j.spec = crate::queue::admit(r.spec.clone(), true, None).unwrap();
        j.delivery = delivery;
        j
    }
    /// A copy on the PC's disk, ready to send.
    fn on_disk(dir: &std::path::Path) -> Vec<transfers::Grant> {
        let path = dir.join("Faixa.mp3");
        std::fs::write(&path, b"ID3 audio").unwrap();
        vec![transfers::Grant::new(&path).unwrap()]
    }
    fn going_in(jobs: Jobs, plan: Plan) -> Request {
        Request {
            jobs,
            duplicates: vec![],
            wait: false,
            plan,
        }
    }
    fn nothing_seen() -> Seen {
        Seen::of(HashSet::new(), &[])
    }
    fn answer(step: Result<Step, ApiError>) -> Value {
        match step {
            Ok(Step::Answer(Ok(Json(v)))) => v,
            _ => panic!("an answer"),
        }
    }

    #[test]
    fn the_pc_copy_stays_out_when_it_is_a_duplicate() {
        let device = Uuid::new_v4();
        let (_, jobs) = to("computer", device);
        let dir = tempfile::tempdir().unwrap();
        let plan = planned(&jobs, &[0], device, &[], (Some(on_disk(dir.path())), true));
        assert_eq!((plan.queue.len(), plan.sent, plan.skipped), (0, 0, 1));
        let plan = planned(&jobs, &[], device, &[], (None, false));
        assert_eq!(
            (plan.queue.len(), plan.skipped),
            (1, 0),
            "not a duplicate: in"
        );
    }

    #[test]
    fn both_with_the_file_in_the_library_sends_it_to_the_phone_without_a_new_job() {
        let device = Uuid::new_v4();
        let (order, jobs) = to("both", device);
        let dir = tempfile::tempdir().unwrap();
        let plan = planned(&jobs, &[0], device, &[], (Some(on_disk(dir.path())), true));
        assert_eq!((plan.queue.len(), plan.sent, plan.skipped), (0, 1, 0));
        assert_eq!(plan.sends.len(), 1);
        let mut access = Access::default();
        let mut phone = phone("a");
        phone.id = device;
        access.sessions.push(phone);
        let key = Uuid::new_v4();
        let step = admit(
            &mut access,
            device,
            key,
            order.clone(),
            going_in(jobs, plan),
            &nothing_seen(),
        );
        assert!(matches!(step, Ok(Step::Queue(ref j, ref g)) if j.is_empty() && g.len() == 1));
        let receipt = &access.sessions[0].requests[&key];
        assert_eq!(
            receipt.replay(&order).unwrap().0,
            json!({"id":null,"ids":[],"follow":false,"skipped":0,"sent":1})
        );
        assert_eq!(receipt.view(&key)["sent"], 1);
        // The phone also gets it from the Library when it asked only for itself.
        let (_, jobs) = to("phone", device);
        let plan = planned(&jobs, &[], device, &[], (Some(on_disk(dir.path())), true));
        assert_eq!((plan.queue.len(), plan.sent), (0, 1));
    }

    /// A Library with one finished download of `r`'s link, made as `spec`, its file on disk.
    fn library_with(
        dir: &std::path::Path,
        r: &EnqueueRequest,
        spec: spec::DownloadSpec,
    ) -> crate::library::LibraryStore {
        let store = crate::library::LibraryStore::open_at(&dir.join("boladao.db")).unwrap();
        let file = dir.join("Faixa.mp4");
        std::fs::write(&file, b"ftyp video").unwrap();
        let entry: crate::library::LibraryEntry = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "url": r.url,
            "dedup_key": crate::classify::normalize_url_for_dedup(&r.url).unwrap(),
            "platform_id": "youtube", "platform_name": "YouTube", "title": "Faixa",
            "channel_or_artist": "Canal", "thumb_url": null, "is_playlist_origin": false,
            "playlist_url": null, "mode": spec.mode, "format_badge": "", "primary_path": file,
            "extra_paths": [], "file_exists": true, "waveform_url": null, "spectrogram_url": null,
            "details": {"file_size_bytes": 10}, "equivalent_cmd": "", "spec": spec, "created_at": chrono::Utc::now(),
        }))
        .unwrap();
        store.insert_or_update(&entry).unwrap();
        store
    }

    #[test]
    fn only_the_same_format_of_the_link_is_sent_from_the_library() {
        let device = Uuid::new_v4();
        let (_, jobs) = to("both", device);
        let r = &jobs[0].1;
        let id = identity(r, device, None).unwrap();
        // The Library has the link as an MP4: the phone asked for an MP3.
        let dir = tempfile::tempdir().unwrap();
        let video = selection("mp4", None).unwrap();
        let other = library_with(dir.path(), r, video);
        let (grants, known) = in_library(&other, &id);
        assert!(grants.is_none() && !known, "another format is another file");
        let normal = plan(&jobs, &[], device, &[], None, |id| in_library(&other, id));
        assert_eq!((normal.sent, normal.skipped, normal.queue.len()), (0, 0, 1));
        let asked = &normal.queue[0].1 .1;
        assert!(
            asked.delivery.as_ref().is_some_and(|d| !d.temporary),
            "a normal download, with its copy on the PC"
        );
        // The same format, as the request will run: sent from the Library, nothing queued.
        let dir = tempfile::tempdir().unwrap();
        let same = crate::queue::admit(r.spec.clone(), true, None).unwrap();
        let library = library_with(dir.path(), r, same);
        let (grants, known) = in_library(&library, &id);
        assert!(known && grants.is_some_and(|g| g.len() == 1));
        let sent = plan(&jobs, &[0], device, &[], None, |id| {
            in_library(&library, id)
        });
        assert_eq!((sent.sent, sent.skipped, sent.queue.len()), (1, 0, 0));
    }

    #[test]
    fn a_file_the_pc_is_still_downloading_goes_to_the_phone_on_its_own() {
        let device = Uuid::new_v4();
        let (_, jobs) = to("phone", device);
        let pc = same_as(&jobs[0].1, None);
        let plan = planned(&jobs, &[], device, std::slice::from_ref(&pc), (None, false));
        assert_eq!(plan.queue.len(), 1, "a delivery of its own");
        let r = &plan.queue[0].1 .1;
        assert!(r
            .delivery
            .as_ref()
            .is_some_and(|d| d.temporary && d.device == device));
        // `both`: only for the phone, the PC's copy is already on its way.
        let (_, jobs) = to("both", device);
        let plan = planned(
            &jobs,
            &[0],
            device,
            std::slice::from_ref(&pc),
            (None, false),
        );
        assert_eq!(plan.queue.len(), 1);
        let r = &plan.queue[0].1 .1;
        assert!(r
            .delivery
            .as_ref()
            .is_some_and(|d| d.temporary && d.device == device));
        // Known to the Library but gone from the disk: the same, no second copy on the PC.
        let plan = planned(&jobs, &[], device, &[], (None, true));
        assert!(plan.queue[0]
            .1
             .1
            .delivery
            .as_ref()
            .is_some_and(|d| d.temporary));
        // Nothing anywhere: as asked.
        let plan = planned(&jobs, &[], device, &[], (None, false));
        assert!(plan.queue[0]
            .1
             .1
            .delivery
            .as_ref()
            .is_some_and(|d| !d.temporary));
    }

    #[test]
    fn a_file_already_on_its_way_to_this_phone_stays_out_and_another_phone_s_never_counts() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let (_, jobs) = to("phone", a);
        let delivery = |device, temporary| Delivery {
            device,
            temporary,
            remote: true,
        };
        // Its own delivery, or its own copy-and-phone download, still in the queue: once is
        // enough, even when the queue had not told the request yet (`duplicates`).
        for own in [delivery(a, true), delivery(a, false)] {
            let mine = same_as(&jobs[0].1, Some(own));
            let plan = planned(&jobs, &[], a, &[mine], (None, false));
            assert_eq!((plan.queue.len(), plan.skipped), (0, 1));
        }
        let mine = same_as(&jobs[0].1, Some(delivery(a, true)));
        let plan = planned(&jobs, &[0], a, &[mine], (None, false));
        assert_eq!((plan.queue.len(), plan.skipped), (0, 1));
        // Another phone's are its own.
        for theirs in [delivery(b, true), delivery(b, false)] {
            let theirs = same_as(&jobs[0].1, Some(theirs));
            let plan = planned(&jobs, &[], a, &[theirs], (None, false));
            assert_eq!(
                (plan.queue.len(), plan.skipped),
                (1, 0),
                "B's delivery is B's"
            );
        }
    }

    #[test]
    fn duplicates_stay_out_and_the_phone_hears_how_many() {
        let device = Uuid::new_v4();
        let (_, order, jobs) = reviewed_before().remove(0);
        assert_eq!(jobs.len(), 5);
        let jobs = jobs
            .into_iter()
            .map(|(id, mut r)| {
                r.delivery = None;
                (id, r)
            })
            .collect::<Vec<_>>();
        let ids = jobs.iter().map(|j| j.0).collect::<Vec<_>>();
        let plan = planned(&jobs, &[1, 3], device, &[], (None, false));
        assert_eq!(plan.skipped, 2);
        assert_eq!(
            plan.queue.iter().map(|q| q.1 .0).collect::<Vec<_>>(),
            [ids[0], ids[2], ids[4]]
        );
        let mut access = Access::default();
        access.sessions.push(phone("a"));
        let me = access.sessions[0].id;
        let key = Uuid::new_v4();
        let step = admit(
            &mut access,
            me,
            key,
            order.clone(),
            going_in(jobs, plan),
            &nothing_seen(),
        );
        assert!(matches!(step, Ok(Step::Queue(ref j, _)) if j.len() == 3));
        // Once queued, the answer and its repetition say how many stayed out.
        let receipt = access.sessions[0].requests.get_mut(&key).unwrap();
        assert!(receipt.direct && receipt.pending.is_none());
        assert_eq!(receipt.admitted, 3);
        receipt.ids = Some(vec![ids[0], ids[2], ids[4]]);
        let expected =
            json!({"id":ids[0],"ids":[ids[0],ids[2],ids[4]],"follow":false,"skipped":2,"sent":0});
        assert_eq!(receipt.replay(&order).unwrap().0, expected);
        assert_eq!(receipt.view(&key)["skipped"], 2);
        let again = going_in(vec![], Plan::default());
        assert_eq!(
            answer(admit(&mut access, me, key, order, again, &nothing_seen())),
            expected
        );
    }

    #[test]
    fn a_request_with_only_duplicates_creates_nothing() {
        let (order, jobs) = to("computer", Uuid::new_v4());
        let plan = planned(&jobs, &[0], Uuid::new_v4(), &[], (None, false));
        assert_eq!((plan.queue.len(), plan.skipped), (0, 1));
        let mut access = Access::default();
        access.sessions.push(phone("a"));
        let me = access.sessions[0].id;
        let key = Uuid::new_v4();
        let step = admit(
            &mut access,
            me,
            key,
            order.clone(),
            going_in(jobs, plan),
            &nothing_seen(),
        );
        assert!(matches!(step, Ok(Step::Queue(ref j, ref g)) if j.is_empty() && g.is_empty()));
        let expected = json!({"id":null,"ids":[],"follow":false,"skipped":1,"sent":0});
        let receipt = &access.sessions[0].requests[&key];
        assert_eq!(receipt.replay(&order).unwrap().0, expected);
        assert_eq!(receipt.admitted, 0, "the queue never sees a job");
        // The repetition answers the same.
        let again = going_in(vec![], Plan::default());
        assert_eq!(
            answer(admit(&mut access, me, key, order, again, &nothing_seen())),
            expected
        );
    }

    #[test]
    fn a_crowded_or_reviewed_request_waits_for_the_pc_as_before() {
        let (_, order, jobs) = reviewed_before().remove(0);
        let mut access = Access::default();
        access.sessions.push(phone("a"));
        let me = access.sessions[0].id;
        let key = Uuid::new_v4();
        let request = Request {
            plan: Plan::as_asked(&jobs),
            jobs,
            duplicates: vec![2],
            wait: true,
        };
        let step = admit(
            &mut access,
            me,
            key,
            order.clone(),
            request,
            &nothing_seen(),
        );
        assert!(matches!(step, Ok(Step::Review)));
        let receipt = &access.sessions[0].requests[&key];
        assert!(!receipt.direct && receipt.pending.is_some() && receipt.ids.is_none());
        assert_eq!(receipt.duplicates, [2], "the PC sees the duplicates");
        assert_eq!(approvals(&access.sessions[0]).len(), 1);
        let again = going_in(vec![], Plan::default());
        assert_eq!(
            answer(admit(&mut access, me, key, order, again, &nothing_seen())),
            json!({"review":true})
        );
    }

    /// `n` jobs of a long list, each its own file.
    fn long_list(n: usize) -> (Jobs, Plan) {
        let (_, jobs) = to("phone", Uuid::new_v4());
        let jobs = (0..n)
            .map(|_| (Uuid::new_v4(), jobs[0].1.clone()))
            .collect::<Vec<_>>();
        let queue = jobs
            .iter()
            .map(|j| (Uuid::new_v4().to_string(), j.clone()))
            .collect();
        let plan = Plan {
            queue,
            ..Default::default()
        };
        (jobs, plan)
    }

    #[test]
    fn requests_admitted_before_any_submit_respect_the_ceiling() {
        let mut access = Access::default();
        access.sessions.extend([phone("a"), phone("b")]);
        let (a, b) = (access.sessions[0].id, access.sessions[1].id);
        let seen = nothing_seen();
        // Four lists of 100 in parallel: none is in the queue yet, all count.
        for _ in 0..PHONE_QUEUED / 100 {
            let (jobs, plan) = long_list(100);
            let step = admit(
                &mut access,
                a,
                Uuid::new_v4(),
                order(Uuid::new_v4(), json!({})),
                going_in(jobs, plan),
                &seen,
            );
            assert!(matches!(step, Ok(Step::Queue(ref j, _)) if j.len() == 100));
        }
        assert_eq!(unfinished([&access.sessions[0]], &seen), PHONE_QUEUED);
        let (jobs, plan) = long_list(100);
        let step = admit(
            &mut access,
            a,
            Uuid::new_v4(),
            order(Uuid::new_v4(), json!({})),
            going_in(jobs, plan),
            &seen,
        );
        assert!(
            matches!(step, Ok(Step::Review)),
            "A's fifth waits for the PC"
        );
        // B and C still go straight in, up to the total of all phones.
        access.sessions.push(phone("c"));
        let c = access.sessions[2].id;
        for (phone, n) in [(b, 100), (b, 100), (b, 100), (c, 99)] {
            let (jobs, plan) = long_list(n);
            let step = admit(
                &mut access,
                phone,
                Uuid::new_v4(),
                order(Uuid::new_v4(), json!({})),
                going_in(jobs, plan),
                &seen,
            );
            assert!(matches!(step, Ok(Step::Queue(..))));
        }
        assert_eq!(unfinished(&access.sessions, &seen), QUEUED - 1);
        let (jobs, plan) = long_list(1);
        let step = admit(
            &mut access,
            b,
            Uuid::new_v4(),
            order(Uuid::new_v4(), json!({})),
            going_in(jobs, plan),
            &seen,
        );
        assert!(
            matches!(step, Ok(Step::Queue(..))),
            "one short of the total"
        );
        let (jobs, plan) = long_list(1);
        let step = admit(
            &mut access,
            b,
            Uuid::new_v4(),
            order(Uuid::new_v4(), json!({})),
            going_in(jobs, plan),
            &seen,
        );
        assert!(unfinished([&access.sessions[1]], &seen) < PHONE_QUEUED);
        assert!(
            matches!(step, Ok(Step::Review)),
            "then the total stops B too"
        );
        // Once queued, the queue says what is still unfinished.
        let ids = access.sessions[0]
            .requests
            .values_mut()
            .filter(|r| r.direct)
            .flat_map(|r| {
                let ids = (0..r.admitted).map(|_| Uuid::new_v4()).collect::<Vec<_>>();
                r.ids = Some(ids.clone());
                ids
            })
            .collect::<Vec<_>>();
        let queue = ids
            .iter()
            .map(|id| {
                let mut j = queued_job();
                j.id = *id;
                j.state = JobState::Done;
                j
            })
            .collect::<Vec<_>>();
        let seen = Seen::of(ids.iter().copied().collect(), &queue);
        assert_eq!(
            unfinished([&access.sessions[0]], &seen),
            0,
            "A's lists finished"
        );
        assert!(!crowded(&access, a, &seen));
    }

    #[test]
    fn a_link_in_two_parallel_requests_of_a_phone_is_downloaded_once() {
        let mut access = Access::default();
        access.sessions.push(phone("a"));
        let me = access.sessions[0].id;
        let (order_1, jobs) = to("phone", me);
        let first = planned(&jobs, &[], me, &[], (None, false));
        let (order_2, again) = to("phone", me);
        // The second analyzed the queue before the first got there.
        let second = planned(&again, &[], me, &[], (None, false));
        assert_eq!(first.queue[0].0, second.queue[0].0, "the same file");
        let seen = nothing_seen();
        let step = admit(
            &mut access,
            me,
            Uuid::new_v4(),
            order_1,
            going_in(jobs, first),
            &seen,
        );
        assert!(matches!(step, Ok(Step::Queue(ref j, _)) if j.len() == 1));
        let key = Uuid::new_v4();
        let step = admit(
            &mut access,
            me,
            key,
            order_2.clone(),
            going_in(again, second),
            &seen,
        );
        assert!(matches!(step, Ok(Step::Queue(ref j, _)) if j.is_empty()));
        assert_eq!(
            access.sessions[0].requests[&key]
                .replay(&order_2)
                .unwrap()
                .0,
            json!({"id":null,"ids":[],"follow":false,"skipped":1,"sent":0})
        );
        // Another phone's request of the same link is its own.
        access.sessions.push(phone("b"));
        let other = access.sessions[1].id;
        let (order_3, theirs) = to("phone", other);
        let plan = planned(&theirs, &[], other, &[], (None, false));
        let step = admit(
            &mut access,
            other,
            Uuid::new_v4(),
            order_3,
            going_in(theirs, plan),
            &seen,
        );
        assert!(matches!(step, Ok(Step::Queue(ref j, _)) if j.len() == 1));
    }

    #[tokio::test]
    async fn phones_take_turns_at_the_analysis_slot_in_arrival_order() {
        let slot = Arc::new(Semaphore::new(1));
        let live = CancellationToken::new();
        let (a, b, c) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let held = turn(&slot, a, &live, TURN_WAIT).await.unwrap();
        let served = Arc::new(Mutex::new(Vec::new()));
        let mut line = vec![];
        for phone in [b, c] {
            let (slot, live, served) = (slot.clone(), live.clone(), served.clone());
            line.push(tokio::spawn(async move {
                let got = turn(&slot, phone, &live, TURN_WAIT).await;
                assert!(got.is_ok());
                served.lock().push(phone);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }));
            // B is in line before C asks.
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        // A phone never waits behind itself, and a burst of one takes no place ahead of
        // another: its second request answers `busy` at once.
        assert_eq!(turn(&slot, a, &live, TURN_WAIT).await.err(), Some(BUSY));
        assert_eq!(turn(&slot, b, &live, TURN_WAIT).await.err(), Some(BUSY));
        drop(held);
        for waiting in line {
            waiting.await.unwrap();
        }
        assert_eq!(*served.lock(), [b, c]);
        // Every place was given back.
        for phone in [a, b, c] {
            assert!(turn(&slot, phone, &live, TURN_WAIT).await.is_ok());
        }
    }

    #[tokio::test]
    async fn a_turn_waits_a_bounded_time_and_ends_with_the_session() {
        let slot = Semaphore::new(1);
        let live = CancellationToken::new();
        let held = turn(&slot, Uuid::new_v4(), &live, TURN_WAIT).await.unwrap();
        let b = Uuid::new_v4();
        let asked = Instant::now();
        let short = Duration::from_millis(50);
        assert_eq!(turn(&slot, b, &live, short).await.err(), Some(BUSY));
        assert!(asked.elapsed() < Duration::from_secs(5));
        // The answer gave the place back; the end of the session ends the wait at once.
        let ended = CancellationToken::new();
        let (waited, ()) = tokio::join!(turn(&slot, b, &ended, TURN_WAIT), async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            ended.cancel();
        });
        assert_eq!(waited.err(), Some(OFFLINE));
        // So does the analysis of a session that ends.
        let analysis = std::future::pending::<()>();
        assert_eq!(until_end(&ended, analysis).await, Err(OFFLINE));
        assert_eq!(until_end(&live, async { 7 }).await, Ok(7));
        drop(held);
        assert_eq!(
            turn(&slot, b, &ended, TURN_WAIT).await.err(),
            Some(OFFLINE),
            "an ended session never gets a turn"
        );
        assert!(turn(&slot, b, &live, TURN_WAIT).await.is_ok());
    }
}
