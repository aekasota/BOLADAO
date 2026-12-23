//! The files the app plays, on Linux. WebKitGTK never asks a custom scheme for media (WebKit bug
//! 146351), so there `boladaomedia://` shows images but plays nothing. The same leased files are
//! served on the loopback address instead, and only to this window: the path holds a secret made
//! at each start, and a request that names another host (a page whose domain resolves to
//! 127.0.0.1) gets nothing. No other origin may read the answers.

use crate::studio;
use axum::{
    body::{Body, Bytes},
    extract::{Path, Request},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
    Router,
};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::{io, time::Duration};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use uuid::Uuid;

const PIECE: usize = 256 * 1024;
/// Open connections at once; past them, the next one waits to be accepted.
const CONNECTIONS: usize = 64;
/// Time a connection may take to send its request. Any program on the PC can open one.
const SILENT: Duration = Duration::from_secs(10);

/// Starts the server and returns the address the player puts before a token, or `None` when the
/// system has no loopback to give.
pub fn start() -> Option<String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).ok()?;
    listener.set_nonblocking(true).ok()?;
    let host = listener.local_addr().ok()?.to_string();
    let secret = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let app = router(&host, &secret);
    tauri::async_runtime::spawn(async move {
        if let Ok(listener) = TcpListener::from_std(listener) {
            serve(listener, app, SILENT).await;
        }
    });
    Some(format!("http://{host}/{secret}/play/"))
}

async fn serve(listener: TcpListener, app: Router, silent: Duration) {
    let slots = Arc::new(Semaphore::new(CONNECTIONS));
    while let Ok(slot) = slots.clone().acquire_owned().await {
        let Ok((socket, _)) = listener.accept().await else {
            tokio::time::sleep(Duration::from_millis(200)).await;
            continue;
        };
        let service = TowerToHyperService::new(app.clone());
        tokio::spawn(async move {
            let _slot = slot;
            let mut http = hyper::server::conn::http1::Builder::new();
            http.timer(TokioTimer::new()).header_read_timeout(silent);
            let _ = http.serve_connection(TokioIo::new(socket), service).await;
        });
    }
}

fn router(host: &str, secret: &str) -> Router {
    let host: Arc<str> = host.into();
    Router::new()
        .route(&format!("/{secret}/play/{{token}}"), get(play))
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            let host = host.clone();
            async move {
                let named = request.headers().get(header::HOST);
                if named.is_some_and(|h| h.as_bytes() == host.as_bytes()) {
                    next.run(request).await
                } else {
                    StatusCode::NOT_FOUND.into_response()
                }
            }
        }))
}

/// The file behind a token and its size, renewing the lease. It touches the disk.
async fn leased_file(token: Uuid) -> Option<(PathBuf, u64)> {
    let leased = tokio::task::spawn_blocking(move || studio::leased_file(token));
    leased.await.ok().flatten()
}

/// A leased file, or the range asked for, to its end: GStreamer reads in sequence and takes the
/// end of an answer for the end of the file, so nothing is cut short as in `studio::play`.
async fn play(Path(token): Path<Uuid>, headers: HeaderMap) -> Response {
    let Some((path, size)) = leased_file(token).await.filter(|(_, size)| *size > 0) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let range = headers.get(header::RANGE).and_then(|v| v.to_str().ok());
    let asked = match range {
        Some(range) => crate::mobile::parse_range(range, size),
        None => Some((0, size - 1)),
    };
    let Some((start, end)) = asked else {
        let whole = [(header::CONTENT_RANGE, format!("bytes */{size}"))];
        return (StatusCode::RANGE_NOT_SATISFIABLE, whole).into_response();
    };
    let kind = studio::media_type(&path);
    let opened = async {
        let mut file = tokio::fs::File::open(path).await?;
        file.seek(io::SeekFrom::Start(start)).await?;
        Ok::<_, io::Error>(file)
    };
    let Ok(mut file) = opened.await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let length = end - start + 1;
    let pieces = async_stream::stream! {
        let mut left = length;
        let mut piece = vec![0u8; PIECE];
        while left > 0 {
            // Each piece renews the lease; one that was revoked ends the answer.
            if leased_file(token).await.is_none() {
                yield Err(io::Error::from(io::ErrorKind::PermissionDenied));
                break;
            }
            let want = PIECE.min(usize::try_from(left).unwrap_or(PIECE));
            match file.read(&mut piece[..want]).await {
                Ok(0) => {
                    yield Err(io::ErrorKind::UnexpectedEof.into());
                    break;
                }
                Ok(n) => {
                    left -= n as u64;
                    yield Ok(Bytes::copy_from_slice(&piece[..n]));
                }
                Err(e) => {
                    yield Err(e);
                    break;
                }
            }
        }
    };
    let mut answer = Response::new(Body::from_stream(pieces));
    let fixed = [
        (header::ACCEPT_RANGES, "bytes"),
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        // A file never opens as a document (F11-7).
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'"),
        (header::CONTENT_TYPE, kind),
    ];
    let out = answer.headers_mut();
    for (name, value) in fixed {
        out.insert(name, header::HeaderValue::from_static(value));
    }
    out.insert(header::CONTENT_LENGTH, length.into());
    if range.is_some() {
        if let Ok(value) = format!("bytes {start}-{end}/{size}").parse() {
            out.insert(header::CONTENT_RANGE, value);
        }
        *answer.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server whose secret is "segredo".
    async fn open(silent: Duration) -> (String, reqwest::Client) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let host = listener.local_addr().unwrap().to_string();
        let app = router(&host, "segredo");
        tokio::spawn(serve(listener, app, silent));
        (host, reqwest::Client::builder().no_proxy().build().unwrap())
    }

    #[tokio::test]
    async fn revoking_a_file_cuts_the_answer_under_way() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("longo.wav");
        // More than the socket buffers hold, so most of it is still to be sent.
        const SIZE: usize = 128 << 20;
        std::fs::File::create(&file)
            .and_then(|f| f.set_len(SIZE as u64))
            .unwrap();
        let token = studio::lease(&file);
        let (host, client) = open(SILENT).await;
        let address = format!("http://{host}/segredo/play/{token}");
        let mut answer = client.get(address).send().await.unwrap();
        let mut got = answer.chunk().await.unwrap().unwrap().len();
        studio::revoke_media(token);
        let cut = loop {
            match answer.chunk().await {
                Ok(Some(piece)) => got += piece.len(),
                Ok(None) => break false,
                Err(_) => break true,
            }
        };
        assert!(cut && got < SIZE, "{got} of {SIZE}, cut: {cut}");
    }

    #[tokio::test]
    async fn a_connection_that_says_nothing_is_closed() {
        let (host, _) = open(Duration::from_millis(100)).await;
        let mut mute = tokio::net::TcpStream::connect(host).await.unwrap();
        let mut answer = vec![];
        let closed = tokio::time::timeout(Duration::from_secs(10), mute.read_to_end(&mut answer));
        assert!(closed.await.is_ok(), "still open");
    }

    #[tokio::test]
    async fn a_leased_file_plays_whole_and_by_ranges_only_for_this_window() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Canção 100%.wav");
        // Longer than the 2 MiB a single answer of the custom scheme carries.
        let bytes: Vec<u8> = (0..5_000_003u32).map(|n| (n % 251) as u8).collect();
        std::fs::write(&file, &bytes).unwrap();
        let token = studio::lease(&file);

        let (host, client) = open(SILENT).await;
        let address = format!("http://{host}/segredo/play/{token}");

        let whole = client.get(&address).send().await.unwrap();
        assert_eq!(whole.status(), 200);
        assert_eq!(whole.headers()["content-type"], "audio/wav");
        assert_eq!(whole.headers()["accept-ranges"], "bytes");
        assert_eq!(whole.headers()["content-length"], "5000003");
        assert!(whole.headers().get("access-control-allow-origin").is_none());
        assert_eq!(whole.bytes().await.unwrap(), bytes);

        let tail = client.get(&address).header("range", "bytes=1000-");
        let tail = tail.send().await.unwrap();
        assert_eq!(tail.status(), 206);
        assert_eq!(
            tail.headers()["content-range"],
            "bytes 1000-5000002/5000003"
        );
        assert_eq!(tail.bytes().await.unwrap(), bytes[1000..]);
        let past = client.get(&address).header("range", "bytes=5000003-");
        assert_eq!(past.send().await.unwrap().status(), 416);
        let head = client.head(&address).send().await.unwrap();
        assert_eq!(head.status(), 200);
        assert_eq!(head.headers()["content-length"], "5000003");

        // Another secret, another token, another host: one same answer.
        for (path, named) in [
            (format!("outro/play/{token}"), host.as_str()),
            (format!("segredo/play/{}", Uuid::new_v4()), host.as_str()),
            (format!("segredo/play/{token}"), "site.example"),
        ] {
            let request = client.get(format!("http://{host}/{path}"));
            let answer = request.header("host", named).send().await.unwrap();
            assert_eq!(answer.status(), 404, "{path} {named}");
        }
        studio::revoke_media(token);
        assert_eq!(client.get(&address).send().await.unwrap().status(), 404);
    }
}
