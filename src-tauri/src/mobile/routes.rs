use super::*;
use axum::{
    body::Body,
    extract::{ConnectInfo, DefaultBodyLimit, Path, Request, State},
    http::{header::*, HeaderMap, Method, Uri},
    middleware::{self, Next},
    response::{
        sse::{Event, KeepAlive},
        IntoResponse, Response, Sse,
    },
    routing::{get, post},
    Extension, Json, Router,
};
use include_dir::{include_dir, Dir};
use std::{
    convert::Infallible,
    net::SocketAddr,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
static ASSETS: Dir = include_dir!("$CARGO_MANIFEST_DIR/../build-mobile");

/// Bound open sockets even before a peer has finished sending its headers. A connection
/// waiting for its next request is closed after `IDLE`, so idle keep-alives never hold
/// the 32 slots; with every slot taken, the page gets `busy` and tries again.
pub(super) async fn serve(
    listener: tokio::net::TcpListener,
    router: Router,
    stop: CancellationToken,
) {
    let slots = Arc::new(Semaphore::new(32));
    loop {
        let result = tokio::select! {biased;_=stop.cancelled()=>break,p=listener.accept()=>p};
        let Ok((socket, peer)) = result else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        if !matches!(peer.ip(),std::net::IpAddr::V4(ip) if ip.is_private()) {
            continue;
        }
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            refuse(socket);
            continue;
        };
        let (router, token) = (router.clone(), stop.clone());
        tokio::spawn(async move {
            let _permit = permit;
            connection(socket, peer, router, token, IDLE, STALL).await
        });
    }
}
/// Time a connection may wait for the headers of its next request, idle keep-alives
/// included (hyper starts this timer as soon as a connection waits for a request).
const IDLE: Duration = Duration::from_secs(10);
/// Time an answer may wait for the phone to read it before the connection is dropped.
const STALL: Duration = Duration::from_secs(60);
/// One connection. It closes when the session it served ends, or when the phone has not
/// read for `stall`, so nothing it serves (a stream, its slots, a transfer) outlives the
/// session or waits on a phone that stopped reading (M1).
async fn connection(
    socket: tokio::net::TcpStream,
    peer: SocketAddr,
    router: Router,
    stop: CancellationToken,
    idle: Duration,
    stall: Duration,
) {
    use hyper_util::{
        rt::{TokioIo, TokioTimer},
        service::TowerToHyperService,
    };
    let link = Link::default();
    let writes = Arc::new(Writes::default());
    let service = TowerToHyperService::new(
        router
            .layer(Extension(ConnectInfo(peer)))
            .layer(Extension(link.clone())),
    );
    let mut http = hyper::server::conn::http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(idle)
        .max_buf_size(32768);
    let socket = Watched {
        io: socket,
        writes: writes.clone(),
    };
    let conn = http.serve_connection(TokioIo::new(socket), service);
    tokio::pin!(conn);
    let closing = async {
        tokio::select! {_=stop.cancelled()=>{},_=link.ended()=>{}}
    };
    tokio::select! {
        _=&mut conn=>{},
        _=writes.stalled(stall)=>{},
        _=closing=>{
            // Give the SSE client a chance to show "closed" on an intentional stop or at
            // the end of its session. A phone that does not read is dropped meanwhile.
            conn.as_mut().graceful_shutdown();
            let _=tokio::time::timeout(Duration::from_millis(300),conn).await;
        }
    }
}
/// The session a connection serves: the first one a request on it authenticated, or the
/// one a pairing on it created.
#[derive(Clone, Default)]
struct Link(
    Arc<(
        Mutex<Option<(Uuid, CancellationToken)>>,
        tokio::sync::Notify,
    )>,
);
impl Link {
    /// Ties the connection to the session of a request, if it is not tied yet. Whether the
    /// connection serves that session: another session's request closes it after answering.
    fn bind(&self, id: Uuid, cancel: &CancellationToken) -> bool {
        let mut bound = self.0 .0.lock();
        if let Some((current, _)) = &*bound {
            return *current == id;
        }
        *bound = Some((id, cancel.clone()));
        drop(bound);
        self.0 .1.notify_waiters();
        true
    }
    /// A pairing on this connection made session `id`: the connection follows it from now
    /// on, so the end of the session it replaces never closes it with the answer on it.
    fn rebind(&self, id: Uuid, cancel: &CancellationToken) {
        *self.0 .0.lock() = Some((id, cancel.clone()));
        self.0 .1.notify_waiters();
    }
    /// Resolves when the session the connection serves ends.
    async fn ended(&self) {
        loop {
            // Listen before reading, so a binding made meanwhile is not missed.
            let moved = self.0 .1.notified();
            tokio::pin!(moved);
            moved.as_mut().enable();
            let current = self.0 .0.lock().as_ref().map(|(id, c)| (*id, c.clone()));
            let Some((id, cancel)) = current else {
                moved.as_mut().await;
                continue;
            };
            tokio::select! {
                _=cancel.cancelled()=>{
                    // Unless a pairing moved the connection to its new session meanwhile.
                    if self.0 .0.lock().as_ref().is_some_and(|(now, _)| *now == id) {
                        return;
                    }
                }
                _=moved.as_mut()=>{}
            }
        }
    }
}
/// Since when an answer has been waiting for the phone to read it, if one is.
#[derive(Default)]
struct Writes(Mutex<Option<Instant>>);
impl Writes {
    fn note(&self, waiting: bool) {
        let mut since = self.0.lock();
        match (waiting, *since) {
            (true, None) => *since = Some(Instant::now()),
            (false, Some(_)) => *since = None,
            _ => {}
        }
    }
    /// Resolves once a write has waited for `limit`.
    async fn stalled(&self, limit: Duration) {
        loop {
            let waited = (*self.0.lock()).map(|since| since.elapsed());
            let nap = match waited {
                Some(w) if w >= limit => return,
                Some(w) => limit - w,
                None => limit / 4,
            };
            tokio::time::sleep(nap).await;
        }
    }
}
/// The socket of a connection, noting whether each write went out or waits for the phone.
struct Watched {
    io: tokio::net::TcpStream,
    writes: Arc<Writes>,
}
impl AsyncRead for Watched {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}
impl AsyncWrite for Watched {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let r = Pin::new(&mut self.io).poll_write(cx, buf);
        self.writes.note(r.is_pending());
        r
    }
    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[std::io::IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        let r = Pin::new(&mut self.io).poll_write_vectored(cx, bufs);
        self.writes.note(r.is_pending());
        r
    }
    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}
/// Refusals in progress, outside the 32 slots.
static REFUSING: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// No free slot: a short coded answer instead of a silent reset. The page retries `busy`.
///
/// Closing with the phone's request still unread makes Windows send a reset, which can
/// throw away the answer already sent. So the answer is followed by a FIN and the request
/// is drained, within 16 KiB and 500 ms, so a slow sender holds nothing. At most 16 run at
/// once; beyond that the answer is written as is.
fn refuse(socket: tokio::net::TcpStream) {
    use std::sync::atomic::Ordering::SeqCst;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    const BUSY: &[u8] = b"HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nConnection: close\r\nContent-Length: 15\r\n\r\n{\"code\":\"busy\"}";
    if REFUSING.fetch_add(1, SeqCst) >= 16 {
        REFUSING.fetch_sub(1, SeqCst);
        let _ = socket.try_write(BUSY);
        return;
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            REFUSING.fetch_sub(1, SeqCst);
        }
    }
    tokio::spawn(async move {
        let _done = Done;
        let mut socket = socket;
        let _ = tokio::time::timeout(Duration::from_millis(500), async {
            socket.write_all(BUSY).await?;
            socket.shutdown().await?;
            let mut buf = [0u8; 4096];
            let mut total = 0;
            while total < 16384 {
                let n = socket.read(&mut buf).await?;
                if n == 0 {
                    break;
                }
                total += n;
            }
            Ok::<_, std::io::Error>(())
        })
        .await;
    });
}

pub(super) fn router(s: Arc<Server>) -> Router {
    let routes = Router::new()
        .route("/api/v1/pair", post(pair))
        .route("/api/v1/session", get(snapshot).delete(disconnect))
        .route("/api/v1/events", get(events))
        .route("/api/v1/files", get(snapshot))
        .route("/api/v1/files/{id}", get(file))
        .route("/api/v1/cover/{id}", get(downloads::cover))
        .route("/api/v1/collection", post(downloads::more))
        .route("/api/v1/sample", post(downloads::sample))
        .route(
            "/api/v1/artwork",
            axum::routing::put(downloads::artwork).layer(DefaultBodyLimit::max(1500000)),
        )
        .route("/api/v1/plan", post(downloads::preview))
        .route("/api/v1/probe", post(downloads::probe))
        .route("/api/v1/review-link", post(downloads::review_link))
        .route("/api/v1/downloads", get(snapshot).post(downloads::enqueue))
        .route("/api/v1/downloads/{id}/{action}", post(downloads::control))
        .route("/api/v1/zip", post(exchange::archive))
        .route(
            "/api/v1/uploads",
            post(exchange::manifest).layer(DefaultBodyLimit::max(32768)),
        )
        .route(
            "/api/v1/uploads/{id}",
            axum::routing::delete(exchange::cancel),
        )
        .route(
            "/api/v1/upload/{id}/{offset}/{hash}",
            axum::routing::put(exchange::chunk).layer(DefaultBodyLimit::max(4194304)),
        )
        .route(
            "/api/v1/upload/{id}",
            axum::routing::delete(exchange::cancel_one_request),
        )
        .route("/api/v1/upload/{id}/complete", post(exchange::complete))
        .route("/api/v1/text", post(exchange::text))
        .fallback(get(asset))
        .layer(middleware::from_fn_with_state(s.clone(), guard))
        .with_state(s);
    seal(routes)
}
/// The layers every answer goes through, session or not: the default body limit, the error
/// code on any error and the security headers.
fn seal(routes: Router) -> Router {
    routes
        .layer(DefaultBodyLimit::max(8192))
        .layer(middleware::from_fn(stamp))
}

fn trusted(h: &HeaderMap, addr: &str, method: &Method) -> bool {
    let origin = format!("http://{addr}");
    h.get(HOST).is_some_and(|v| v == addr)
        && h.get(ORIGIN).is_none_or(|v| v == origin.as_str())
        && h.get("sec-fetch-site")
            .is_none_or(|v| v == "same-origin" || v == "none")
        && (matches!(*method, Method::GET | Method::HEAD)
            || (h.contains_key(ORIGIN) && h.get("x-boladao").is_some_and(|v| v == "1")))
}
/// A week, in seconds. Without an age the cookie dies with the browser, which iOS ends in the
/// background; whether the session still lives is for the server alone to say.
const COOKIE_AGE: u32 = 604800;
fn cookie_name(s: &Server) -> String {
    format!("boladao_{}", s.addr.rsplit(':').next().unwrap_or_default())
}
async fn stamp(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    let mut response = with_code(&path, next.run(request).await);
    // Vite names each file under /assets/ by its hash, so a name never changes content and
    // the phone keeps it. The page, the API, media and errors are never stored.
    let hashed = hashed_name(&path) && response.status() == StatusCode::OK;
    let cache = if hashed {
        "public, max-age=31536000, immutable"
    } else {
        "private, no-store"
    };
    let h = response.headers_mut();
    h.insert(CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(CONTENT_SECURITY_POLICY,HeaderValue::from_static("default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; media-src 'self' blob:; object-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"));
    response
}
/// A page file Vite named by its content: `/assets/<name>-<8 hash characters>.<ext>`,
/// directly under `/assets/`. Only these may be kept by the phone.
fn hashed_name(path: &str) -> bool {
    let Some(name) = path.strip_prefix("/assets/") else {
        return false;
    };
    let Some((base, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let Some(cut) = base.len().checked_sub(8) else {
        return false;
    };
    let (head, hash) = (base.get(..cut).unwrap_or(""), base.get(cut..).unwrap_or(""));
    !name.contains('/')
        && !ext.is_empty()
        && head.len() >= 2
        && head.ends_with('-')
        && hash
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
/// Same origin, a live session for the API, upload slots and a time limit. The connection
/// is tied to the session it serves (M1).
async fn guard(State(s): State<Arc<Server>>, mut request: Request, next: Next) -> Response {
    let h = request.headers();
    if !trusted(h, &s.addr, request.method()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if s.stop.is_cancelled() {
        return ApiError::SessionExpired.into_response();
    }
    let path = request.uri().path();
    let mut foreign = false;
    // Only a session uploads, and its slots are held until the answer.
    let _upload_slots = if path.starts_with("/api/") && path != "/api/v1/pair" {
        let prefix = format!("{}=", cookie_name(&s));
        let value = h
            .get(COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').find_map(|v| v.trim().strip_prefix(&prefix)));
        let uploads = (request.method() == Method::PUT).then_some(&s.uploads);
        let found = authenticate(&mut s.access.lock(), value, uploads);
        let pass = match found {
            Ok(pass) => pass,
            Err(e) => return e.into_response(),
        };
        if let Some(link) = request.extensions().get::<Link>() {
            foreign = !link.bind(pass.id, &pass.cancel);
        }
        request.extensions_mut().insert(pass.id);
        pass.uploads
    } else {
        None
    };
    let limit = limit_for(request.uri().path());
    let mut response = tokio::select! {
        _=s.stop.cancelled()=>ApiError::SessionExpired.into_response(),
        res=tokio::time::timeout(limit,next.run(request))=>res.unwrap_or_else(|_|ApiError::Busy.into_response())
    };
    if foreign {
        // A connection already serving another session answers and closes, so it never
        // outlives a session it serves.
        response
            .headers_mut()
            .insert(CONNECTION, HeaderValue::from_static("close"));
    }
    response
}
/// What a request cookie opens: its session, the end of that session (the connection
/// closes with it) and, for an upload, the upload slots.
struct Pass {
    id: Uuid,
    cancel: CancellationToken,
    uploads: Option<Slots>,
}
/// The session of a request cookie and, for an upload (`uploads`, the total), its upload
/// slots, or `busy`. Only that session's `last` moves. A cookie that is not a live
/// session's, whether made up, ended or another phone's id, gets the same
/// `session_expired`, in the same time (invariant 1). The limits are fixed, 2 per phone
/// and 8 in all: the shares add up to the total, so no phone waits for another and no
/// answer depends on how many phones are connected (M2).
fn authenticate(
    a: &mut Access,
    cookie: Option<&str>,
    uploads: Option<&Arc<Semaphore>>,
) -> Result<Pass, ApiError> {
    let session = cookie
        .and_then(|v| a.by_cookie_mut(v))
        .ok_or(ApiError::SessionExpired)?;
    session.last = Instant::now();
    let uploads = match uploads {
        Some(all) => Some(slot(&session.uploads, all).ok_or(ApiError::Busy)?),
        None => None,
    };
    Ok(Pass {
        id: session.id,
        cancel: session.cancel.clone(),
        uploads,
    })
}
/// A phone's own slot and one of the total, held together until dropped.
pub(super) type Slots = (
    tokio::sync::OwnedSemaphorePermit,
    tokio::sync::OwnedSemaphorePermit,
);
/// A slot of something the phones share: the phone's own share first, then the total. A
/// phone that has used its share up is refused without touching the total, so it never
/// takes the slot another phone would get (invariant 9).
pub(super) fn slot(own: &Arc<Semaphore>, all: &Arc<Semaphore>) -> Option<Slots> {
    let own = own.clone().try_acquire_owned().ok()?;
    Some((own, all.clone().try_acquire_owned().ok()?))
}
/// How long a request may take. Analyses, previews, archives and the final check of a
/// large upload can take minutes; they stay out of the 75 s cut, under a 10 min cap.
fn limit_for(path: &str) -> Duration {
    // No session yet: 8 KiB arrive in seconds, or the slot goes back to the real phone.
    if path == "/api/v1/pair" {
        return Duration::from_secs(10);
    }
    let long = matches!(
        path,
        "/api/v1/probe" | "/api/v1/collection" | "/api/v1/sample" | "/api/v1/zip"
    ) || path.starts_with("/api/v1/upload/") && path.ends_with("/complete");
    Duration::from_secs(if long { 600 } else { 75 })
}
/// An error code for every API answer: an error that left its handler without a code (an
/// extractor rejection, a route not converted yet) gets the closest one.
fn with_code(path: &str, response: Response) -> Response {
    let status = response.status();
    let coded = response
        .headers()
        .get(CONTENT_TYPE)
        .is_some_and(|v| v.as_bytes().starts_with(b"application/json"));
    if !path.starts_with("/api/")
        || coded
        || !(status.is_client_error() || status.is_server_error())
    {
        return response;
    }
    let (mut parts, _) = response.into_parts();
    let mut coded = ApiError::fallback(status).into_response();
    parts.headers.remove(CONTENT_LENGTH);
    parts.headers.remove(CONTENT_TYPE);
    for (k, v) in coded.headers_mut().drain() {
        if let Some(k) = k {
            parts.headers.insert(k, v);
        }
    }
    Response::from_parts(parts, coded.into_body())
}
async fn asset(uri: Uri) -> Result<Response, StatusCode> {
    let path = match uri.path() {
        "/" => "index.html",
        p => p.trim_start_matches('/'),
    };
    let f = ASSETS.get_file(path).ok_or(StatusCode::NOT_FOUND)?;
    Ok((
        [(
            CONTENT_TYPE,
            mime_guess::from_path(path)
                .first_or_octet_stream()
                .to_string(),
        )],
        Body::from(f.contents()),
    )
        .into_response())
}
#[derive(Deserialize)]
struct Pair {
    code: String,
    /// 128 random bits the page keeps in `localStorage` (32 lowercase hex). The PC keeps
    /// only its SHA-256, to bring the phone back to its conversation.
    #[serde(default)]
    device_key: Option<String>,
}
async fn pair(
    State(s): State<Arc<Server>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    link: Option<Extension<Link>>,
    h: HeaderMap,
    Json(p): Json<Pair>,
) -> Result<Response, ApiError> {
    let key = match p.device_key.as_deref() {
        Some(key) => conversations::key_hash(key)?,
        None => conversations::anonymous(),
    };
    let ua = h
        .get(USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let name = conversations::device_name(ua);
    let cookie = pairing::secret();
    let id = Uuid::new_v4();
    let (result, changed) = admit(&mut s.access.lock(), peer.ip(), &p.code, || {
        Session::new(
            id,
            cookie.clone(),
            name.clone(),
            key.clone(),
            s.stop.child_token(),
        )
    });
    // A used-up or locked invite must reach the PC at once. A pairing reaches it once the
    // phone is identified, below, so the PC shows it with its conversation's name.
    if changed && result.is_err() {
        s.update();
    }
    // The browser's older session, if any, is out of the list already. Dropping it removes
    // its files and closes its connections: that waits until the answer is ready.
    let replaced = result?;
    let unclaimed = Unclaimed(Some((&*s, id)));
    // Only after a valid code: the database is never touched by a guess. A slow profile
    // database does not keep the used code on the PC: the new one shows meanwhile.
    let identify = s.identify(id, key, name);
    tokio::pin!(identify);
    if tokio::time::timeout(Duration::from_millis(300), identify.as_mut())
        .await
        .is_err()
    {
        s.update();
        identify.await;
    }
    unclaimed.claim();
    let mine = s.access.lock().session(id).map(|x| x.cancel.clone());
    // The browser may send this on a connection of the session it replaces. From now on
    // that connection serves the new session, so the old one's end never takes the answer.
    if let (Some(Extension(link)), Some(cancel)) = (&link, &mine) {
        link.rebind(id, cancel);
    }
    let answer = match mine {
        Some(_) => Ok((
            [(
                SET_COOKIE,
                format!(
                    "{}={cookie}; Path=/api/v1; Max-Age={COOKIE_AGE}; HttpOnly; SameSite=Strict",
                    cookie_name(&s)
                ),
            )],
            Json(json!({"ok":true})),
        )
            .into_response()),
        // A newer pairing of the same browser, or the PC, ended it meanwhile. No cookie:
        // the browser keeps the newer session's.
        None => Err(ApiError::SessionExpired),
    };
    // The replaced session's files leave the disk off the async threads, answer ready.
    if !replaced.is_empty() {
        tokio::task::spawn_blocking(move || drop(replaced));
    }
    s.update();
    answer
}
/// The locked part of a pairing. A full server refuses before the code is looked at, so
/// the refusal neither uses the invite up nor counts as a guess (invariant 4). A good code
/// adds the session; `attempt` has already replaced the code, so it pairs one phone only
/// and the next status shows the new one (invariant 5). In the same step an older session
/// of the same browser ends: one live session per browser, even when two pairings race,
/// and without the database (invariant 8, B5). Hands back the ended sessions, to drop
/// after unlocking, and whether the state the PC shows changed.
fn admit(
    a: &mut Access,
    peer: std::net::IpAddr,
    code: &str,
    session: impl FnOnce() -> Session,
) -> (Result<Vec<Session>, ApiError>, bool) {
    if a.full() {
        return (Err(ApiError::DeviceTaken), false);
    }
    let (result, changed) = a.invite.attempt(peer, code);
    if let Err(e) = result {
        return (Err(e), changed);
    }
    let new = session();
    let id = new.id;
    a.sessions.push(new);
    let ended = superseded(a, id)
        .into_iter()
        .filter_map(|old| end(a, old))
        .collect();
    (Ok(ended), changed)
}
/// The other sessions of the browser that paired as `id`, the same `key_hash`: a browser
/// keeps only its newest session, and the old page gets `session_expired`. A page without
/// a key has a random one and never matches.
fn superseded(a: &Access, id: Uuid) -> Vec<Uuid> {
    let Some(key) = a.session(id).map(|s| s.key_hash.as_str()) else {
        return vec![];
    };
    a.sessions
        .iter()
        .filter(|s| s.id != id && !key.is_empty() && pairing::same(&s.key_hash, key))
        .map(|s| s.id)
        .collect()
}
/// A session whose pairing has not answered yet. If the request ends first (its time
/// limit, a dropped connection), nobody holds the cookie: the session ends at once instead
/// of taking a phone's place for 30 min.
struct Unclaimed<'a>(Option<(&'a Server, Uuid)>);
impl Unclaimed<'_> {
    fn claim(mut self) {
        self.0 = None
    }
}
impl Drop for Unclaimed<'_> {
    fn drop(&mut self) {
        if let Some((s, id)) = self.0.take() {
            s.disconnect(id)
        }
    }
}

async fn disconnect(State(s): State<Arc<Server>>, Extension(id): Extension<Uuid>) -> StatusCode {
    s.disconnect(id);
    StatusCode::NO_CONTENT
}
async fn file(
    State(s): State<Arc<Server>>,
    Extension(device): Extension<Uuid>,
    Path(id): Path<Uuid>,
    h: HeaderMap,
    method: Method,
) -> Result<Response, ApiError> {
    transfers::send(s, device, id, h, method).await
}
/// The page is rebuilt when something changes. Only progress, which the queue does not
/// announce, is sampled: every second while a transfer or a job moves, every 15 s while
/// jobs wait (their reasons depend on the clock), and never when all is still.
fn pace(view: &Value) -> Option<Duration> {
    let states = view["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|j| j["state"].as_str())
        .collect::<Vec<_>>();
    let sending = view["active"].as_array().is_some_and(|a| !a.is_empty());
    if sending
        || states.iter().any(|s| {
            matches!(
                *s,
                "probing" | "downloading" | "postprocessing" | "workshop"
            )
        })
    {
        Some(Duration::from_secs(1))
    } else if states
        .iter()
        .any(|s| !matches!(*s, "done" | "failed" | "canceled"))
    {
        Some(Duration::from_secs(15))
    } else {
        None
    }
}
/// What one phone sees: only its own session, jobs and transfers, never the PC status nor
/// another phone (invariant 7). The session is read once, so the parts always agree.
fn view(s: &Server, id: Uuid) -> Option<Value> {
    let (exchange, receipts, view_id, files) = {
        let access = s.access.lock();
        let session = access.session(id)?;
        (
            session.exchange.snapshot(),
            downloads::receipts(session),
            session.view_id,
            session.files.iter().map(|g| g.info()).collect::<Vec<_>>(),
        )
    };
    let app = s.app.state::<AppState>();
    let jobs = app.queue.for_device(id);
    let transfer = s
        .active
        .lock()
        .values()
        .filter(|v| v.device == id)
        .map(|v| v.info())
        .collect::<Vec<_>>();
    let cfg = app.settings.read();
    Some(
        json!({"viewId":view_id,"exchange":exchange,"receipts":receipts,"limits":exchange::Limits::read(&cfg),"files":files,"active":transfer,"jobs":jobs,"theme":cfg.theme,"lang":crate::i18n::current(),"reduce":cfg.reduce_motion||app.gamemode.status().active,"formats":exchange::workshop_formats(&app)}),
    )
}
async fn snapshot(
    State(s): State<Arc<Server>>,
    Extension(id): Extension<Uuid>,
) -> Result<Json<Value>, ApiError> {
    view(&s, id).map(Json).ok_or(ApiError::SessionExpired)
}
async fn events(
    State(s): State<Arc<Server>>,
    Extension(id): Extension<Uuid>,
) -> Result<Response, ApiError> {
    let (cancel, own) = {
        let a = s.access.lock();
        let session = a.session(id).ok_or(ApiError::SessionExpired)?;
        (session.cancel.clone(), session.events.clone())
    };
    let permit = slot(&own, &s.events).ok_or(ApiError::Busy)?;
    let stream = async_stream::stream! {
        let _permit=permit;
        let mut previous=Value::Null;
        loop{
            // Listen before reading, so a change made while the view is built is not lost.
            let changed=s.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let Some(v)=view(&s,id) else{break};
            let wait=pace(&v);
            if previous!=v{
                yield Ok::<_,Infallible>(Event::default().data(v.to_string()));
                previous=v;
            }
            let tick=async{
                match wait{
                    Some(d)=>tokio::time::sleep(d).await,
                    None=>std::future::pending().await,
                }
            };
            tokio::select!{_=cancel.cancelled()=>break,_=changed=>{},_=tick=>{}}
        }
        yield Ok(Event::default().event("closed").data("1"));
    };
    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(12)))
        .into_response())
}
#[tokio::test]
async fn every_api_error_reaches_the_page_with_a_code() {
    async fn body(r: Response) -> String {
        String::from_utf8(
            axum::body::to_bytes(r.into_body(), 4096)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    }
    // Extractor rejections (bad JSON, body limit, bad path) arrive as plain text.
    let plain = (StatusCode::UNPROCESSABLE_ENTITY, "Failed to parse").into_response();
    let r = with_code("/api/v1/pair", plain);
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body(r).await, r#"{"code":"invalid"}"#);
    let coded = with_code("/api/v1/uploads", ApiError::Quota.into_response());
    assert_eq!(body(coded).await, r#"{"code":"quota"}"#);
    let bare = with_code("/api/v1/session", StatusCode::UNAUTHORIZED.into_response());
    assert_eq!(body(bare).await, r#"{"code":"session_expired"}"#);
    // Pages and successful answers are untouched.
    let page = with_code("/missing.js", StatusCode::NOT_FOUND.into_response());
    assert_eq!(body(page).await, "");
    let ok = with_code("/api/v1/session", Json(json!({"ok":true})).into_response());
    assert_eq!(body(ok).await, r#"{"ok":true}"#);
}

#[test]
fn host_and_cross_site_guards() {
    let addr = "192.168.1.4:40503";
    let mut h = HeaderMap::new();
    h.insert(HOST, addr.parse().unwrap());
    assert!(trusted(&h, addr, &Method::GET));
    assert!(!trusted(&h, addr, &Method::POST));
    h.insert(ORIGIN, "http://192.168.1.4:40503".parse().unwrap());
    h.insert("x-boladao", "1".parse().unwrap());
    assert!(trusted(&h, addr, &Method::POST));
    assert!(!trusted(&h, "elsewhere", &Method::GET));
    h.insert(ORIGIN, "https://unrelated.invalid".parse().unwrap());
    assert!(!trusted(&h, addr, &Method::GET));
    assert!(!trusted(&h, addr, &Method::OPTIONS));
    h.insert(ORIGIN, "http://192.168.1.4:40503".parse().unwrap());
    for site in ["same-site", "cross-site"] {
        h.insert("sec-fetch-site", site.parse().unwrap());
        assert!(!trusted(&h, addr, &Method::POST), "{site}");
    }
    h.remove("sec-fetch-site");
    for host in ["192.168.1.4:40504", "192.168.1.4"] {
        h.insert(HOST, host.parse().unwrap());
        assert!(!trusted(&h, addr, &Method::POST), "{host}");
    }
}
#[test]
fn the_page_is_recomputed_only_when_something_moves() {
    let done =
        json!({"active":[],"jobs":[{"state":"done"},{"state":"failed"},{"state":"canceled"}]});
    assert_eq!(pace(&done), None, "idle: changes alone wake the stream");
    let scheduled = json!({"active":[],"jobs":[{"state":"queued","at":1_900_000_000_000_i64}]});
    assert_eq!(pace(&scheduled), Some(Duration::from_secs(15)));
    let paused = json!({"active":[],"jobs":[{"state":"paused"}]});
    assert_eq!(pace(&paused), Some(Duration::from_secs(15)));
    for state in ["probing", "downloading", "postprocessing", "workshop"] {
        let moving = json!({"active":[],"jobs":[{"state":state}]});
        assert_eq!(pace(&moving), Some(Duration::from_secs(1)), "{state}");
    }
    let sending = json!({"active":[{"id":"x"}],"jobs":[]});
    assert_eq!(pace(&sending), Some(Duration::from_secs(1)));
}

#[test]
fn long_analyses_have_room_and_the_rest_keeps_75_s() {
    for path in [
        "/api/v1/probe",
        "/api/v1/collection",
        "/api/v1/sample",
        "/api/v1/zip",
        "/api/v1/upload/0b5c3e8e-5b1a-4a0e-9c2a-3f1a2b3c4d5e/complete",
    ] {
        assert_eq!(limit_for(path), Duration::from_secs(600), "{path}");
    }
    for path in [
        "/api/v1/session",
        "/api/v1/uploads",
        "/api/v1/upload/0b5c3e8e-5b1a-4a0e-9c2a-3f1a2b3c4d5e/0/1",
        "/api/v1/plan",
    ] {
        assert_eq!(limit_for(path), Duration::from_secs(75), "{path}");
    }
    // No session yet: a slow body must not hold a slot (F11-2).
    assert_eq!(limit_for("/api/v1/pair"), Duration::from_secs(10));
}

/// How long a test waits for what must happen: far more than it takes, for a loaded machine.
#[cfg(test)]
const PATIENCE: Duration = Duration::from_secs(30);
#[cfg(test)]
async fn read_until(c: &mut tokio::net::TcpStream, needle: &str) -> String {
    use tokio::io::AsyncReadExt;
    let mut all = Vec::new();
    let mut buf = [0u8; 4096];
    while !String::from_utf8_lossy(&all).contains(needle) {
        let n = tokio::time::timeout(PATIENCE, c.read(&mut buf))
            .await
            .expect("answer in time")
            .unwrap();
        assert!(n > 0, "closed before the answer");
        all.extend_from_slice(&buf[..n]);
    }
    String::from_utf8_lossy(&all).into_owned()
}

#[tokio::test]
async fn an_idle_connection_frees_its_socket_and_a_slow_answer_still_arrives() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let router = Router::new()
        .route("/fast", get(|| async { "pronto" }))
        .route(
            "/slow",
            get(|| async {
                tokio::time::sleep(Duration::from_millis(800)).await;
                "demorado"
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let token = stop.clone();
    tokio::spawn(async move {
        while let Ok((socket, peer)) = listener.accept().await {
            tokio::spawn(connection(
                socket,
                peer,
                router.clone(),
                token.clone(),
                Duration::from_millis(300),
                STALL,
            ));
        }
    });
    let mut idle = tokio::net::TcpStream::connect(addr).await.unwrap();
    idle.write_all(b"GET /fast HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    read_until(&mut idle, "pronto").await;
    let mut rest = [0u8; 64];
    let closed = tokio::time::timeout(PATIENCE, idle.read(&mut rest)).await;
    assert!(
        matches!(closed, Ok(Ok(0)) | Ok(Err(_))),
        "an idle keep-alive connection is closed"
    );
    let mut slow = tokio::net::TcpStream::connect(addr).await.unwrap();
    slow.write_all(b"GET /slow HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    assert!(read_until(&mut slow, "demorado").await.contains("200 OK"));
    stop.cancel();
}

#[tokio::test]
async fn a_full_server_answers_busy_even_after_the_request_arrived() {
    use tokio::io::AsyncWriteExt;
    // The phone's request sits unread when the server refuses. Closing like that makes
    // Windows send a reset, and the phone may lose the answer. Repeat to catch it.
    for round in 0..30 {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut client = tokio::net::TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (server, _) = listener.accept().await.unwrap();
        client
            .write_all(
                b"POST /api/v1/text HTTP/1.1\r\nHost: x\r\nContent-Length: 6\r\n\r\n\"oi\"\r\n",
            )
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(15)).await;
        refuse(server);
        let answer = read_until(&mut client, "}").await;
        assert!(
            answer.starts_with("HTTP/1.1 429"),
            "round {round}: {answer}"
        );
        assert!(answer.ends_with(r#"{"code":"busy"}"#), "round {round}");
    }
}

#[tokio::test]
async fn a_full_server_answers_busy_instead_of_dropping_the_phone() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut client = tokio::net::TcpStream::connect(listener.local_addr().unwrap())
        .await
        .unwrap();
    let (server, _) = listener.accept().await.unwrap();
    refuse(server);
    let answer = read_until(&mut client, "}").await;
    assert!(answer.starts_with("HTTP/1.1 429"));
    assert!(answer.contains("Connection: close"));
    assert!(answer.ends_with(r#"{"code":"busy"}"#));
}

#[tokio::test]
async fn the_router_answers_every_rejection_with_a_code() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    async fn pair_like(Json(_): Json<Pair>) -> StatusCode {
        StatusCode::NO_CONTENT
    }
    async fn chunk_like(_: axum::body::Bytes) -> StatusCode {
        StatusCode::NO_CONTENT
    }
    // The real layers and extractors; only the handlers are stand-ins.
    let app = seal(
        Router::new()
            .route("/api/v1/pair", post(pair_like))
            .route(
                "/api/v1/upload/{id}/{offset}/{hash}",
                axum::routing::put(chunk_like).layer(DefaultBodyLimit::max(16)),
            )
            .fallback(get(asset)),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let token = stop.clone();
    tokio::spawn(async move {
        while let Ok((socket, peer)) = listener.accept().await {
            tokio::spawn(connection(
                socket,
                peer,
                app.clone(),
                token.clone(),
                IDLE,
                STALL,
            ));
        }
    });
    let call = |method: &'static str, uri: &'static str, body: &'static str| async move {
        let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
        let head = format!(
            "{method} {uri} HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        c.write_all(head.as_bytes()).await.unwrap();
        let mut answer = String::new();
        tokio::time::timeout(PATIENCE, c.read_to_string(&mut answer))
            .await
            .unwrap()
            .unwrap();
        let status = answer.get(9..12).unwrap_or_default().to_owned();
        let body = answer
            .split_once("\r\n\r\n")
            .map(|(_, b)| b.to_owned())
            .unwrap_or_default();
        (status.starts_with('4'), body)
    };
    let invalid = (true, r#"{"code":"invalid"}"#.to_string());
    assert_eq!(
        call("POST", "/api/v1/pair", "{nope").await,
        invalid,
        "bad JSON"
    );
    assert_eq!(call("GET", "/api/v1/pair", "").await, invalid, "405");
    assert_eq!(
        call("POST", "/api/v1/nada", "{}").await,
        invalid,
        "unknown route"
    );
    assert_eq!(
        call("PUT", "/api/v1/upload/a/0/1", "0123456789abcdefXYZ").await,
        invalid,
        "body too large"
    );
    stop.cancel();
}

#[test]
fn only_names_with_a_build_hash_count_as_hashed() {
    for path in [
        "/assets/Choices-By8I-Zuj.css",
        "/assets/32x32-DRZcnrp-.png",
        "/assets/Archivo-Variable-DuIT1y7V.ttf",
        "/assets/main-a_B9z-0q.js",
    ] {
        assert!(hashed_name(path), "{path}");
    }
    for path in [
        "/assets/logo.png",
        "/assets/x-abc123.js",
        "/assets/x_abcdefgh.js",
        "/assets/-abcdefgh.js",
        "/assets/x-abc*efgh.js",
        "/assets/x-abcdefgh",
        "/assets/sub/x-abcdefgh.js",
        "/index-abcdefgh.html",
    ] {
        assert!(!hashed_name(path), "{path}");
    }
}

#[tokio::test]
async fn only_hashed_page_files_are_cached() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let app = seal(Router::new().fallback(get(asset)));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let token = stop.clone();
    tokio::spawn(async move {
        while let Ok((socket, peer)) = listener.accept().await {
            tokio::spawn(connection(
                socket,
                peer,
                app.clone(),
                token.clone(),
                IDLE,
                STALL,
            ));
        }
    });
    let head = |path: String| async move {
        let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
        let ask = format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
        c.write_all(ask.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        tokio::time::timeout(PATIENCE, c.read_to_end(&mut answer))
            .await
            .unwrap()
            .unwrap();
        let text = String::from_utf8_lossy(&answer).into_owned();
        let status = text.get(9..12).unwrap_or_default().to_owned();
        let header = |name: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(&format!("{name}: ")))
                .unwrap_or_default()
                .to_owned()
        };
        let cache = header("cache-control");
        let guards = (
            header("x-content-type-options"),
            header("content-security-policy"),
        );
        (status, cache, guards)
    };
    let hashed = ASSETS
        .get_dir("assets")
        .and_then(|d| d.files().next())
        .map(|f| format!("/{}", f.path().to_string_lossy().replace('\\', "/")))
        .expect("the phone page has hashed files");
    let (status, cache, (nosniff, csp)) = head(hashed).await;
    assert_eq!(
        (status.as_str(), cache.as_str()),
        ("200", "public, max-age=31536000, immutable")
    );
    // The cached file keeps the same guards as everything else.
    assert_eq!(nosniff, "nosniff");
    assert!(csp.starts_with("default-src 'self'") && csp.contains("object-src 'none'"));
    for path in ["/index.html", "/", "/api/v1/session"] {
        assert_eq!(head(path.into()).await.1, "private, no-store", "{path}");
    }
    // A missing file, or a climb out of /assets/, is never kept for a year.
    for path in [
        "/assets/nada-abc123.js",
        "/assets/../index.html",
        "/assets/%2e%2e/index.html",
        "/assets/..\\index.html",
    ] {
        let (status, cache, _) = head(path.into()).await;
        assert_eq!(
            (status.as_str(), cache.as_str()),
            ("404", "private, no-store"),
            "{path}"
        );
    }
    stop.cancel();
}

#[cfg(test)]
fn address(n: u8) -> std::net::IpAddr {
    std::net::IpAddr::V4(Ipv4Addr::new(192, 168, 1, n))
}
#[cfg(test)]
fn code_of(a: &Access) -> String {
    a.invite.display("http://192.168.1.5:42000")["pin"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}
/// A session that has just paired, from a page with `key` (or none: a random one).
#[cfg(test)]
fn paired(id: Uuid, key: Option<&str>) -> Session {
    let key = key.map_or_else(conversations::anonymous, str::to_owned);
    Session::new(
        id,
        pairing::secret(),
        "Android · Chrome".into(),
        key,
        CancellationToken::new(),
    )
}
#[cfg(test)]
fn ids(a: &Access) -> Vec<Uuid> {
    a.sessions.iter().map(|s| s.id).collect()
}
/// A pairing's outcome, with the ended sessions counted.
#[cfg(test)]
fn outcome(r: (Result<Vec<Session>, ApiError>, bool)) -> (Result<usize, ApiError>, bool) {
    (r.0.map(|ended| ended.len()), r.1)
}

#[test]
fn a_full_server_refuses_before_the_code_is_checked() {
    let mut a = Access::default();
    for _ in 0..MAX_PHONES {
        a.sessions.push(paired(Uuid::new_v4(), None));
    }
    let code = code_of(&a);
    // Far more wrong guesses than the lock takes (18), then the right code: all refused
    // alike, and none of them counts.
    for n in 0..30 {
        let refused = admit(&mut a, address(n), "000000", || {
            paired(Uuid::new_v4(), None)
        });
        assert_eq!(
            outcome(refused),
            (Err(ApiError::DeviceTaken), false),
            "guess {n}"
        );
    }
    let right = admit(&mut a, address(40), &code, || paired(Uuid::new_v4(), None));
    assert_eq!(outcome(right), (Err(ApiError::DeviceTaken), false));
    assert_eq!(a.sessions.len(), MAX_PHONES);
    assert_eq!(code_of(&a), code, "the invite was not used up");
    // A place opens: the same code still pairs, from an address that "guessed" while the
    // server was full, so neither a guess nor a wait was counted.
    let first = a.sessions[0].id;
    drop(a.take(first));
    let id = Uuid::new_v4();
    let paired_now = admit(&mut a, address(0), &code, || paired(id, None));
    assert_eq!(outcome(paired_now).0, Ok(0));
    assert_eq!(a.sessions.last().map(|s| s.id), Some(id));
}

#[test]
fn one_code_pairs_one_phone_and_the_limit_holds() {
    let mut a = Access::default();
    let mut order = vec![];
    for n in 0..MAX_PHONES as u8 {
        let code = code_of(&a);
        let id = Uuid::new_v4();
        let (result, changed) = outcome(admit(&mut a, address(n), &code, || paired(id, None)));
        assert_eq!(result, Ok(0));
        assert!(changed, "the PC must show the new code");
        order.push(id);
        assert_ne!(
            code_of(&a),
            code,
            "the next status already shows a new code"
        );
        // The same code sent again, as by a second phone that read the same QR code.
        let again = admit(&mut a, address(100 + n), &code, || {
            paired(Uuid::new_v4(), None)
        });
        let expected = if a.full() {
            ApiError::DeviceTaken
        } else {
            ApiError::PairingInvalid
        };
        assert_eq!(outcome(again).0, Err(expected), "phone {n}");
    }
    assert_eq!(ids(&a), order, "in pairing order");
    // The code hidden while full pairs nobody either.
    let hidden = code_of(&a);
    let fifth = admit(&mut a, address(200), &hidden, || {
        paired(Uuid::new_v4(), None)
    });
    assert_eq!(outcome(fifth).0, Err(ApiError::DeviceTaken));
    assert_eq!(a.sessions.len(), MAX_PHONES);
}

#[test]
fn a_browser_that_pairs_again_replaces_its_session_without_the_database() {
    let mut a = Access::default();
    let [old, other, anonymous] = [(); 3].map(|_| Uuid::new_v4());
    a.sessions.push(paired(old, Some("ana")));
    a.sessions.push(paired(other, Some("bia")));
    a.sessions.push(paired(anonymous, None));
    let old_end = a.sessions[0].cancel.clone();
    // None of them was identified: no conversation, as with the database unavailable.
    assert!(a.sessions.iter().all(|s| s.phone.is_none()));
    let new = Uuid::new_v4();
    let code = code_of(&a);
    let ended = admit(&mut a, address(1), &code, || paired(new, Some("ana")))
        .0
        .unwrap_or_default();
    assert_eq!(ended.iter().map(|s| s.id).collect::<Vec<_>>(), vec![old]);
    assert!(
        !old_end.is_cancelled(),
        "it ends when dropped, after the lock"
    );
    drop(ended);
    assert!(old_end.is_cancelled(), "the old page's connections close");
    assert_eq!(ids(&a), vec![other, anonymous, new]);
    // Pairing again at once, as a racing request does (the lock puts one after the other):
    // the newest stays.
    let newer = Uuid::new_v4();
    let code = code_of(&a);
    let ended = admit(&mut a, address(2), &code, || paired(newer, Some("ana")))
        .0
        .unwrap_or_default();
    assert_eq!(ended.iter().map(|s| s.id).collect::<Vec<_>>(), vec![new]);
    drop(ended);
    assert_eq!(ids(&a), vec![other, anonymous, newer]);
    // Pages without a key never replace each other, nor does an empty key match.
    let lone = Uuid::new_v4();
    let code = code_of(&a);
    let ended = admit(&mut a, address(3), &code, || paired(lone, None));
    assert_eq!(outcome(ended).0, Ok(0));
    assert_eq!(ids(&a), vec![other, anonymous, newer, lone]);
    let mut b = Access::default();
    for id in [old, new] {
        let token = CancellationToken::new();
        b.sessions.push(Session::new(
            id,
            pairing::secret(),
            "x".into(),
            String::new(),
            token,
        ));
    }
    assert!(superseded(&b, new).is_empty());
}

#[test]
fn every_phone_gets_the_same_slots_however_many_are_connected() {
    // The shares add up to the totals, so no phone ever waits for another (M2).
    assert!(PHONE_UPLOADS * MAX_PHONES <= UPLOADS);
    assert!(PHONE_EVENTS * MAX_PHONES <= EVENTS);
    let mut seen = vec![];
    for others in 0..MAX_PHONES {
        for busy in [false, true] {
            let mut a = Access::default();
            for _ in 0..=others {
                a.sessions.push(paired(Uuid::new_v4(), None));
            }
            let cookies = a
                .sessions
                .iter()
                .map(|s| s.cookie.clone())
                .collect::<Vec<_>>();
            let (uploads, events) = (
                Arc::new(Semaphore::new(UPLOADS)),
                Arc::new(Semaphore::new(EVENTS)),
            );
            // The others take all they can, or nothing: phone A, connecting last, sees
            // the same either way, and nothing the others hold is taken from them.
            let mut theirs = vec![];
            let mut streams = vec![];
            if busy {
                let shares = a
                    .sessions
                    .iter()
                    .map(|s| s.events.clone())
                    .collect::<Vec<_>>();
                for (cookie, share) in cookies.iter().zip(&shares).skip(1) {
                    while let Some(p) = slot(share, &events) {
                        streams.push(p);
                    }
                    while let Ok(p) = authenticate(&mut a, Some(cookie), Some(&uploads)) {
                        theirs.push(p);
                    }
                }
            }
            let held = (theirs.len(), streams.len());
            let mut mine = vec![];
            while let Ok(p) = authenticate(&mut a, Some(&cookies[0]), Some(&uploads)) {
                mine.push(p);
            }
            let refused = authenticate(&mut a, Some(&cookies[0]), Some(&uploads));
            assert!(matches!(refused, Err(ApiError::Busy)));
            let mut my_streams = vec![];
            while let Some(p) = slot(&a.sessions[0].events, &events) {
                my_streams.push(p);
            }
            assert_eq!(
                held,
                (theirs.len(), streams.len()),
                "nothing was taken back"
            );
            seen.push((mine.len(), my_streams.len()));
        }
    }
    assert_eq!(seen, vec![(PHONE_UPLOADS, PHONE_EVENTS); 2 * MAX_PHONES]);
}

#[tokio::test]
async fn another_phones_cookie_or_id_answers_like_a_made_up_one() {
    async fn answer(r: Result<Pass, ApiError>) -> String {
        let r = r.err().map(IntoResponse::into_response);
        let Some(r) = r else {
            return "found".into();
        };
        let (parts, body) = r.into_parts();
        let body = axum::body::to_bytes(body, 4096).await.unwrap_or_default();
        format!(
            "{} {:?} {}",
            parts.status,
            parts.headers,
            String::from_utf8_lossy(&body)
        )
    }
    let before = Instant::now() - Duration::from_millis(1);
    let mut a = Access::default();
    let (mine, theirs) = (Uuid::new_v4(), Uuid::new_v4());
    for id in [mine, theirs] {
        let mut s = paired(id, None);
        s.last = before;
        a.sessions.push(s);
    }
    let (my_cookie, their_view) = (a.sessions[0].cookie.clone(), a.sessions[1].view_id);
    let all = Arc::new(Semaphore::new(UPLOADS));
    // A's cookie finds A only, and only A's clock moves.
    let found = authenticate(&mut a, Some(&my_cookie), Some(&all));
    assert!(matches!(&found, Ok(p) if p.id == mine && p.uploads.is_some()));
    assert!(matches!(
        authenticate(&mut a, Some(&my_cookie), None),
        Ok(Pass { uploads: None, .. })
    ));
    assert!(a.session(mine).is_some_and(|s| s.last > before));
    assert!(a.session(theirs).is_some_and(|s| s.last == before));
    // B's ids, A's cookie bent, an ended session's cookie, nothing: one same answer.
    let random = answer(authenticate(&mut a, Some(&pairing::secret()), None)).await;
    assert!(random.contains(r#"{"code":"session_expired"}"#), "{random}");
    let cut = &my_cookie[..my_cookie.len() - 1];
    let bent = format!("{cut}{}", if my_cookie.ends_with('0') { '1' } else { '0' });
    let theirs_text = theirs.to_string();
    let view_text = their_view.to_string();
    let tries = [
        Some(theirs_text.as_str()),
        Some(view_text.as_str()),
        Some(bent.as_str()),
        Some(cut),
        Some(""),
        None,
    ];
    for cookie in tries {
        let other = answer(authenticate(&mut a, cookie, Some(&all))).await;
        assert_eq!(other, random, "{cookie:?}");
    }
    drop(a.take(mine));
    let ended = answer(authenticate(&mut a, Some(&my_cookie), None)).await;
    assert_eq!(ended, random);
    assert!(a.session(theirs).is_some_and(|s| s.last == before));
    // Only A's upload holds a slot of the total: a refused cookie takes none.
    assert_eq!(all.available_permits(), UPLOADS - 1);
    drop(found);
    assert_eq!(all.available_permits(), UPLOADS);
}

#[tokio::test]
async fn a_connection_follows_the_session_it_serves() {
    let (a, b) = (CancellationToken::new(), CancellationToken::new());
    let (ida, idb) = (Uuid::new_v4(), Uuid::new_v4());
    let link = Link::default();
    let ended = link.clone();
    let watch = tokio::spawn(async move { ended.ended().await });
    tokio::task::yield_now().await;
    assert!(link.bind(ida, &a));
    assert!(link.bind(ida, &a), "the same session again");
    assert!(!link.bind(idb, &b), "another session's request closes it");
    b.cancel();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !watch.is_finished(),
        "only the end of its own session counts"
    );
    a.cancel();
    let done = tokio::time::timeout(PATIENCE, watch).await;
    assert!(matches!(done, Ok(Ok(()))));
    // A pairing moves the connection to its new session before the old one ends.
    let (old, new) = (CancellationToken::new(), CancellationToken::new());
    let (idold, idnew) = (Uuid::new_v4(), Uuid::new_v4());
    let link = Link::default();
    assert!(link.bind(idold, &old));
    let ended = link.clone();
    let watch = tokio::spawn(async move { ended.ended().await });
    tokio::task::yield_now().await;
    link.rebind(idnew, &new);
    old.cancel();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !watch.is_finished(),
        "the replaced session's end does not count"
    );
    assert!(
        link.bind(idnew, &new),
        "its next requests are the new session's"
    );
    new.cancel();
    let done = tokio::time::timeout(PATIENCE, watch).await;
    assert!(matches!(done, Ok(Ok(()))));
}

#[tokio::test]
async fn a_pairing_answer_survives_the_end_of_the_session_it_replaces() {
    use tokio::io::AsyncWriteExt;
    let old = paired(Uuid::new_v4(), Some("ana"));
    let new = paired(Uuid::new_v4(), Some("ana"));
    let (old_id, old_end) = (old.id, old.cancel.clone());
    let (new_id, new_end) = (new.id, new.cancel.clone());
    let replaced = Arc::new(Mutex::new(Some(old)));
    let app = Router::new()
        // A request of the old session ties the keep-alive connection to it, as the guard.
        .route(
            "/old",
            get(move |Extension(link): Extension<Link>| async move {
                link.bind(old_id, &old_end);
                "old"
            }),
        )
        // The pairing on the same connection: the new session, then the old one ends and
        // its files take long to leave, before the answer goes out.
        .route(
            "/pair",
            get(move |Extension(link): Extension<Link>| {
                let (replaced, new_end) = (replaced.clone(), new_end.clone());
                async move {
                    link.rebind(new_id, &new_end);
                    let old = replaced.lock().take();
                    drop(old);
                    tokio::time::sleep(Duration::from_millis(800)).await;
                    "paired"
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let token = stop.clone();
    tokio::spawn(async move {
        while let Ok((socket, peer)) = listener.accept().await {
            tokio::spawn(connection(
                socket,
                peer,
                app.clone(),
                token.clone(),
                IDLE,
                STALL,
            ));
        }
    });
    let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
    c.write_all(b"GET /old HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    read_until(&mut c, "old").await;
    c.write_all(b"GET /pair HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    assert!(read_until(&mut c, "paired").await.contains("paired"));
    drop(new);
    stop.cancel();
}

/// A server whose `/file` answer, like `transfers::send`, holds two slots and sees the end
/// of the session only when hyper asks it for more, after the guard tied the connection
/// to the session. The answers flow without end.
#[cfg(test)]
async fn file_server(
    session: &Session,
    all: &Arc<Semaphore>,
    stall: Duration,
) -> (SocketAddr, CancellationToken) {
    let (own, all, cancel, id) = (
        session.transfers.clone(),
        all.clone(),
        session.cancel.clone(),
        session.id,
    );
    let files = Router::new().route(
        "/file",
        get(move |Extension(link): Extension<Link>| {
            let (slots, cancel) = (slot(&own, &all), cancel.clone());
            async move {
                link.bind(id, &cancel);
                let stream = async_stream::stream! {
                    let _slots = slots;
                    while !cancel.is_cancelled() {
                        yield Ok::<_, Infallible>(axum::body::Bytes::from(vec![0u8; 128 * 1024]));
                    }
                };
                Response::new(Body::from_stream(stream))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let token = stop.clone();
    tokio::spawn(async move {
        while let Ok((socket, peer)) = listener.accept().await {
            tokio::spawn(connection(
                socket,
                peer,
                files.clone(),
                token.clone(),
                IDLE,
                stall,
            ));
        }
    });
    (addr, stop)
}
/// A phone that asks for the file, reads the head and then stops reading.
#[cfg(test)]
async fn ask_and_stop_reading(addr: SocketAddr) -> tokio::net::TcpStream {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
    c.write_all(b"GET /file HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    let mut head = [0u8; 4096];
    let n = c.read(&mut head).await.unwrap();
    assert!(String::from_utf8_lossy(&head[..n]).starts_with("HTTP/1.1 200"));
    c
}
#[cfg(test)]
async fn all_back(all: &Semaphore, total: usize, within: Duration) -> bool {
    tokio::time::timeout(within, async {
        while all.available_permits() < total {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .is_ok()
}

#[tokio::test]
async fn an_ended_session_frees_its_slots_even_while_the_phone_does_not_read() {
    let session = paired(Uuid::new_v4(), None);
    let own = session.transfers.clone();
    let all = Arc::new(Semaphore::new(TRANSFERS));
    // No write limit here: only the end of the session can free them.
    let (addr, stop) = file_server(&session, &all, Duration::from_secs(600)).await;
    let mut phones = vec![];
    for _ in 0..PHONE_TRANSFERS {
        phones.push(ask_and_stop_reading(addr).await);
    }
    // The phone stops reading: the buffers fill up and hyper stops asking the stream.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(all.available_permits(), TRANSFERS - PHONE_TRANSFERS);
    // The session ends (end, then the drop after the lock): its token is cancelled.
    drop(session);
    assert!(
        all_back(&all, TRANSFERS, PATIENCE).await,
        "the slots of an ended session come back while the phone still does not read"
    );
    assert_eq!(own.available_permits(), PHONE_TRANSFERS);
    drop(phones);
    stop.cancel();
}

#[tokio::test]
async fn a_phone_that_stops_reading_lets_go_and_one_that_reads_keeps_going() {
    use tokio::io::AsyncReadExt;
    let (quiet, reading) = (paired(Uuid::new_v4(), None), paired(Uuid::new_v4(), None));
    let (all_quiet, all_reading) = (Arc::new(Semaphore::new(1)), Arc::new(Semaphore::new(1)));
    // Longer than any pause of a loaded machine, so only a phone that really stopped reading
    // reaches it.
    let stall = Duration::from_secs(3);
    let (addr_quiet, stop_quiet) = file_server(&quiet, &all_quiet, stall).await;
    let (addr_reading, stop_reading) = file_server(&reading, &all_reading, stall).await;
    let stopped = ask_and_stop_reading(addr_quiet).await;
    let mut reader = ask_and_stop_reading(addr_reading).await;
    let enough = CancellationToken::new();
    let done = enough.clone();
    let reads = tokio::spawn(async move {
        let mut buf = vec![0u8; 1 << 20];
        while !done.is_cancelled() {
            if matches!(reader.read(&mut buf).await, Ok(0) | Err(_)) {
                return false;
            }
        }
        true
    });
    assert!(
        all_back(&all_quiet, 1, PATIENCE).await,
        "a phone that stopped reading does not hold the slots"
    );
    assert_eq!(
        all_reading.available_permits(),
        0,
        "the reading phone keeps its file"
    );
    enough.cancel();
    assert!(matches!(reads.await, Ok(true)), "and its connection stays");
    drop(stopped);
    stop_quiet.cancel();
    stop_reading.cancel();
}

#[tokio::test]
async fn a_reading_phone_still_gets_the_last_words_when_its_session_ends() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let session = paired(Uuid::new_v4(), None);
    let (cancel, id) = (session.cancel.clone(), session.id);
    // Like the event stream: quiet until the session ends, then "closed" and the end.
    let events = Router::new().route(
        "/events",
        get(move |Extension(link): Extension<Link>| {
            let cancel = cancel.clone();
            async move {
                link.bind(id, &cancel);
                let stream = async_stream::stream! {
                    yield Ok::<_, Infallible>("open\n");
                    cancel.cancelled().await;
                    yield Ok("closed\n");
                };
                Response::new(Body::from_stream(stream))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = CancellationToken::new();
    let token = stop.clone();
    tokio::spawn(async move {
        while let Ok((socket, peer)) = listener.accept().await {
            tokio::spawn(connection(
                socket,
                peer,
                events.clone(),
                token.clone(),
                IDLE,
                STALL,
            ));
        }
    });
    let mut c = tokio::net::TcpStream::connect(addr).await.unwrap();
    c.write_all(b"GET /events HTTP/1.1\r\nHost: x\r\n\r\n")
        .await
        .unwrap();
    read_until(&mut c, "open").await;
    drop(session);
    let mut rest = String::new();
    let all = tokio::time::timeout(PATIENCE, c.read_to_string(&mut rest)).await;
    assert!(matches!(all, Ok(Ok(_))), "the connection closes");
    assert!(rest.contains("closed"), "after the last words: {rest:?}");
    stop.cancel();
}
