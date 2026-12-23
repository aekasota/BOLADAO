use base64::Engine;
use parking_lot::Mutex;
use rand::RngCore;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::VecDeque;
use std::io;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

const CHUNK_BYTES: usize = 16 * 1024;
const MAX_BURST_BYTES: f64 = 256.0 * 1024.0;
const OUTBOUND_SO_RCVBUF: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BandwidthProfile {
    Unlimited,
    Balanced,
    Light,
    Custom,
}

impl Default for BandwidthProfile {
    fn default() -> Self {
        Self::Unlimited
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LimiterStatsPayload {
    pub speed_bps: u64,
    pub limit_bps: u64,
    pub profile: BandwidthProfile,
    pub peak_7d_bps: u64,
    pub sparkline_60s: Vec<u64>,
    pub proxy_port: Option<u16>,
    pub fallback_mode: bool,
    pub game_mode_override_active: bool,
}

struct BucketInner {
    rate_bps: u64,
    tokens: f64,
    last_refill: Instant,
}

pub struct TokenBucket {
    inner: Mutex<BucketInner>,
    notify: Notify,
    bytes_in_window: AtomicU64,
    total_bytes: AtomicU64,
}

impl TokenBucket {
    pub fn new(initial_rate_bps: u64) -> Arc<Self> {
        let initial_tokens = Self::burst_for(initial_rate_bps);
        Arc::new(Self {
            inner: Mutex::new(BucketInner {
                rate_bps: initial_rate_bps,
                tokens: initial_tokens,
                last_refill: Instant::now(),
            }),
            notify: Notify::new(),
            bytes_in_window: AtomicU64::new(0),
            total_bytes: AtomicU64::new(0),
        })
    }

    fn burst_for(rate_bps: u64) -> f64 {
        if rate_bps == 0 {
            MAX_BURST_BYTES
        } else {
            // Keep burst <= 125ms of bandwidth (capped at 256 KB) for tight latency control
            ((rate_bps as f64) * 0.125).clamp(CHUNK_BYTES as f64, MAX_BURST_BYTES)
        }
    }

    pub fn set_rate_bps(&self, rate_bps: u64) {
        {
            let mut g = self.inner.lock();
            let now = Instant::now();
            if g.rate_bps > 0 {
                let elapsed = now.duration_since(g.last_refill).as_secs_f64();
                let burst = Self::burst_for(g.rate_bps);
                g.tokens = (g.tokens + elapsed * g.rate_bps as f64).min(burst);
            }
            g.rate_bps = rate_bps;
            let new_burst = Self::burst_for(rate_bps);
            g.tokens = g.tokens.min(new_burst);
            g.last_refill = now;
        }
        self.notify.notify_waiters();
    }

    pub fn rate_bps(&self) -> u64 {
        self.inner.lock().rate_bps
    }

    pub fn record_bytes(&self, n: usize) {
        self.bytes_in_window.fetch_add(n as u64, Ordering::Relaxed);
        self.total_bytes.fetch_add(n as u64, Ordering::Relaxed);
    }

    pub fn drain_window_bytes(&self) -> u64 {
        self.bytes_in_window.swap(0, Ordering::Relaxed)
    }

    /// Acquires `amount` bytes from the shared token bucket, sleeping smoothly if needed
    /// and waking up immediately if `set_rate_bps` is called concurrently.
    pub async fn acquire(&self, amount: usize) {
        let needed = amount as f64;
        loop {
            let notified = self.notify.notified();
            let wait_dur = {
                let mut g = self.inner.lock();
                if g.rate_bps == 0 {
                    return;
                }
                let now = Instant::now();
                let elapsed = now.duration_since(g.last_refill).as_secs_f64();
                let burst = Self::burst_for(g.rate_bps);
                g.tokens = (g.tokens + elapsed * g.rate_bps as f64).min(burst);
                g.last_refill = now;

                if g.tokens >= needed {
                    g.tokens -= needed;
                    return;
                }
                let deficit = needed - g.tokens;
                let secs = (deficit / g.rate_bps as f64).min(0.25);
                Duration::from_secs_f64(secs.max(0.002))
            };

            tokio::select! {
                _ = tokio::time::sleep(wait_dur) => {}
                _ = notified => {}
            }
        }
    }
}

struct MetricsState {
    schedule_bps: u64,
    profile: BandwidthProfile,
    configured_custom_bps: u64,
    light_bps: u64,
    peak_7d_bps: u64,
    /// Highest speed measured today; the 7-day peak is the highest of the daily ones.
    today_peak_bps: u64,
    game_mode_active: bool,
    game_profile: BandwidthProfile,
    game_custom_bps: u64,
    ema_speed_bps: f64,
    sparkline_60s: VecDeque<u64>,
    ticks_mod_4: u8,
}

impl MetricsState {
    fn effective(&self) -> u64 {
        let base = compute_effective_limit(
            self.profile,
            self.configured_custom_bps,
            self.light_bps,
            self.peak_7d_bps,
        );
        let game = if self.game_mode_active {
            compute_effective_limit(
                self.game_profile,
                self.game_custom_bps,
                self.light_bps,
                self.peak_7d_bps,
            )
        } else {
            0
        };
        [base, game, self.schedule_bps]
            .into_iter()
            .filter(|n| *n > 0)
            .min()
            .unwrap_or(0)
    }
}
pub struct BandwidthLimiter {
    bucket: Arc<TokenBucket>,
    port: Option<u16>,
    username: String,
    password: String,
    metrics: Mutex<MetricsState>,
}

impl BandwidthLimiter {
    /// Starts the local loopback HTTP/CONNECT proxy on `127.0.0.1:0` with random session credentials.
    pub async fn start(
        initial_profile: BandwidthProfile,
        custom_bps: u64,
        light_bps: u64,
        peak_7d_bps: u64,
    ) -> Arc<Self> {
        let mut rng_bytes = [0u8; 24];
        rand::thread_rng().fill_bytes(&mut rng_bytes);
        let username = format!("b_{}", hex::encode(&rng_bytes[..8]));
        let password = hex::encode(&rng_bytes[8..]);
        let b64 =
            base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
        let expected_auth_header = format!("Basic {b64}");

        let mobile_auth = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode(format!("mobile:{password}"))
        );
        let effective =
            compute_effective_limit(initial_profile, custom_bps, light_bps, peak_7d_bps);
        let bucket = TokenBucket::new(effective);

        let listener_res = TcpListener::bind("127.0.0.1:0").await;
        let port = listener_res
            .as_ref()
            .ok()
            .and_then(|l| l.local_addr().ok())
            .map(|a| a.port());

        let mut spark = VecDeque::with_capacity(60);
        for _ in 0..60 {
            spark.push_back(0);
        }

        let limiter = Arc::new(Self {
            bucket: bucket.clone(),
            port,
            username,
            password,
            metrics: Mutex::new(MetricsState {
                schedule_bps: 0,
                profile: initial_profile,
                configured_custom_bps: custom_bps,
                light_bps,
                peak_7d_bps,
                today_peak_bps: 0,
                game_mode_active: false,
                game_profile: BandwidthProfile::Light,
                game_custom_bps: light_bps,
                ema_speed_bps: 0.0,
                sparkline_60s: spark,
                ticks_mod_4: 0,
            }),
        });

        if let Ok(listener) = listener_res {
            let bucket_bg = bucket;
            let auth_bg = expected_auth_header;
            tokio::spawn(async move {
                loop {
                    let Ok((client, peer)) = listener.accept().await else {
                        break;
                    };
                    if !peer.ip().is_loopback() {
                        continue;
                    }
                    let b = bucket_bg.clone();
                    let auth = auth_bg.clone();
                    let mobile = mobile_auth.clone();
                    tokio::spawn(async move {
                        let _ = handle_proxy_client(client, b, &auth, &mobile).await;
                    });
                }
            });
        }

        limiter
    }

    pub fn proxy_url(&self) -> Option<String> {
        self.port
            .map(|p| format!("http://{}:{}@127.0.0.1:{p}", self.username, self.password))
    }

    pub fn public_proxy(&self) -> Option<String> {
        self.port
            .map(|p| format!("http://mobile:{}@127.0.0.1:{p}", self.password))
    }

    pub fn port(&self) -> Option<u16> {
        self.port
    }

    pub fn is_fallback_mode(&self) -> bool {
        self.port.is_none()
    }

    pub fn current_limit_bps(&self) -> u64 {
        self.bucket.rate_bps()
    }

    pub fn set_agenda(&self, bps: u64) {
        let mut m = self.metrics.lock();
        if m.schedule_bps != bps {
            m.schedule_bps = bps;
            self.bucket.set_rate_bps(m.effective());
        }
    }

    pub fn apply_profile(
        &self,
        profile: BandwidthProfile,
        custom_bps: Option<u64>,
        light_bps: Option<u64>,
    ) {
        let eff = {
            let mut m = self.metrics.lock();
            m.profile = profile;
            if let Some(c) = custom_bps {
                m.configured_custom_bps = c;
            }
            if let Some(l) = light_bps {
                m.light_bps = l;
            }
            m.effective()
        };
        self.bucket.set_rate_bps(eff);
    }

    /// Restores today's peak measured earlier in the day (it was saved in the settings).
    pub fn seed_today_peak(&self, bps: u64) {
        let mut m = self.metrics.lock();
        m.today_peak_bps = bps;
        m.peak_7d_bps = m.peak_7d_bps.max(bps);
    }

    /// A new day began: today's peak starts over and the 7-day peak drops the day that expired.
    pub fn start_new_day(&self, peak_7d_bps: u64) {
        let mut m = self.metrics.lock();
        m.today_peak_bps = 0;
        m.peak_7d_bps = peak_7d_bps;
    }

    pub fn set_game_mode_active(
        &self,
        active: bool,
        game_profile: BandwidthProfile,
        game_custom_bps: u64,
    ) {
        let eff = {
            let mut m = self.metrics.lock();
            m.game_mode_active = active;
            m.game_profile = game_profile;
            m.game_custom_bps = game_custom_bps;
            m.effective()
        };
        self.bucket.set_rate_bps(eff);
    }

    /// Called every 250ms (4 Hz) to sample bandwidth, update the 60 s sparkline and the peaks, and
    /// return the stats plus today's new peak, when there is one worth saving.
    pub fn sample_tick_250ms(&self) -> (LimiterStatsPayload, Option<u64>) {
        let bytes = self.bucket.drain_window_bytes();
        let inst_bps = (bytes * 4) as f64;
        let mut new_peak = None;

        let mut m = self.metrics.lock();
        if m.ema_speed_bps < 1.0 && inst_bps > 0.0 {
            m.ema_speed_bps = inst_bps;
        } else {
            m.ema_speed_bps = m.ema_speed_bps * 0.65 + inst_bps * 0.35;
        }
        let speed_bps = if m.ema_speed_bps < 512.0 && bytes == 0 {
            m.ema_speed_bps = 0.0;
            0
        } else {
            m.ema_speed_bps as u64
        };

        // 5% steps, so a speed that is still climbing does not rewrite the settings every tick.
        if speed_bps > 256 * 1024 && speed_bps > m.today_peak_bps + m.today_peak_bps / 20 {
            m.today_peak_bps = speed_bps;
            m.peak_7d_bps = m.peak_7d_bps.max(speed_bps);
            new_peak = Some(speed_bps);
        }

        m.ticks_mod_4 = (m.ticks_mod_4 + 1) % 4;
        if m.ticks_mod_4 == 0 {
            if m.sparkline_60s.len() >= 60 {
                m.sparkline_60s.pop_front();
            }
            m.sparkline_60s.push_back(speed_bps);
        }

        let active_profile = if m.game_mode_active {
            m.game_profile
        } else {
            m.profile
        };

        let payload = LimiterStatsPayload {
            speed_bps,
            limit_bps: self.bucket.rate_bps(),
            profile: active_profile,
            peak_7d_bps: m.peak_7d_bps,
            sparkline_60s: m.sparkline_60s.iter().copied().collect(),
            proxy_port: self.port,
            fallback_mode: self.port.is_none(),
            game_mode_override_active: m.game_mode_active,
        };
        (payload, new_peak)
    }
}

/// Keeps the daily peaks of the last 7 days (today included), keyed by `YYYY-MM-DD`, and returns the
/// highest one. Days that do not parse are dropped.
pub fn prune_daily_peaks(
    peaks: &mut std::collections::BTreeMap<String, u64>,
    today: chrono::NaiveDate,
) -> u64 {
    let oldest = today - chrono::Duration::days(6);
    peaks.retain(|day, _| {
        chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d")
            .map(|d| d >= oldest && d <= today)
            .unwrap_or(false)
    });
    peaks.values().copied().max().unwrap_or(0)
}

fn compute_effective_limit(
    profile: BandwidthProfile,
    custom_bps: u64,
    light_bps: u64,
    peak_7d_bps: u64,
) -> u64 {
    match profile {
        BandwidthProfile::Unlimited => 0,
        BandwidthProfile::Balanced => {
            let base = if peak_7d_bps > 1024 * 1024 {
                peak_7d_bps
            } else {
                10 * 1024 * 1024 // sensible 10 MB/s baseline until real peak is measured
            };
            ((base as f64) * 0.60) as u64
        }
        BandwidthProfile::Light => light_bps.max(128 * 1024),
        BandwidthProfile::Custom => custom_bps.max(128 * 1024),
    }
}

/// Opens a TCP connection to `host:port` with `SO_RCVBUF = 256 KB` set BEFORE `connect`
/// so Windows TCP receive window auto-tuning cannot buffer megabytes of burst traffic.
async fn connect_tuned_upstream(host: &str, port: u16, public_only: bool) -> io::Result<TcpStream> {
    let host_owned = host.to_string();
    // A resolver that never answers must not hold the download either.
    let resolve = tokio::task::spawn_blocking(move || {
        let mut addresses: Vec<_> = (host_owned.as_str(), port).to_socket_addrs()?.collect();
        if public_only {
            // Keep the OS order for YouTube's dual-stack hosts. Restrict every resolved
            // destination independently, including redirects and mixed DNS responses.
            let local = if youtube_host(&host_owned) && addresses.iter().any(SocketAddr::is_ipv6) {
                if_addrs::get_if_addrs().ok()
            } else {
                None
            };
            addresses.retain(|addr| {
                matches!(port, 80 | 443)
                    && match addr.ip() {
                        std::net::IpAddr::V4(_) => public_ip(addr.ip()),
                        std::net::IpAddr::V6(ip) => local.as_ref().is_some_and(|interfaces| {
                            public_youtube_v6(
                                ip,
                                interfaces.iter().filter_map(|i| match i.ip() {
                                    std::net::IpAddr::V6(v6) => Some(v6),
                                    _ => None,
                                }),
                            )
                        }),
                    }
            });
        }
        Ok::<_, io::Error>(addresses)
    });
    let addrs: Vec<SocketAddr> = tokio::time::timeout(Duration::from_secs(10), resolve)
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e))??;
    connect_any(addrs, connect_wait(public_only)).await
}

/// Per address. The phone's probes leave time for an IPv4 fallback inside their socket
/// timeout; the desktop no longer waits for the system's own (20 s to 2 min).
fn connect_wait(public_only: bool) -> Duration {
    Duration::from_secs(if public_only { 4 } else { 10 })
}

/// The system's order with the two families taking turns: a home whose IPv6 leads nowhere reaches
/// IPv4 on the second attempt, not after every IPv6 address of the site.
fn alternate(addrs: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let first_is_v6 = addrs.first().is_some_and(SocketAddr::is_ipv6);
    let (mut one, mut other): (VecDeque<_>, VecDeque<_>) =
        addrs.into_iter().partition(|a| a.is_ipv6() == first_is_v6);
    let mut turns = Vec::with_capacity(one.len() + other.len());
    while !one.is_empty() || !other.is_empty() {
        turns.extend(one.pop_front());
        turns.extend(other.pop_front());
    }
    turns
}

/// How long an address stays silent before the next one is tried alongside it. Longer than a
/// browser's quarter of a second: YouTube signs a media link for the address that asked for it, so
/// one lost packet, sent again after a second, must not move the download to the other family.
const HEAD_START: Duration = Duration::from_millis(1500);

/// The first address to answer wins. A silent one is given up after `wait`, but the others do
/// not stand in line behind it: each dead route used to cost its whole `wait`, on every
/// connection.
async fn connect_any(addrs: Vec<SocketAddr>, wait: Duration) -> io::Result<TcpStream> {
    let mut last_err = io::Error::new(io::ErrorKind::NotFound, "Nenhum endereço resolvido");
    let mut next = alternate(addrs).into_iter();
    // Dropped on return, which closes the attempts that lost.
    let mut tries = tokio::task::JoinSet::new();
    loop {
        if let Some(addr) = next.next() {
            tries.spawn(connect_one(addr, wait));
        }
        let head_start = if next.len() > 0 { HEAD_START } else { wait };
        match tokio::time::timeout(head_start, tries.join_next()).await {
            Ok(Some(Ok(Ok(stream)))) => return Ok(stream),
            Ok(Some(Ok(Err(e)))) => last_err = e,
            Ok(None) => return Err(last_err),
            // Still silent, or an attempt that did not run: on to the next address.
            Err(_) | Ok(Some(Err(_))) => {}
        }
    }
}

async fn connect_one(addr: SocketAddr, wait: Duration) -> io::Result<TcpStream> {
    let domain = if addr.is_ipv4() {
        Domain::IPV4
    } else {
        Domain::IPV6
    };
    let sock = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    let _ = sock.set_recv_buffer_size(OUTBOUND_SO_RCVBUF);
    let _ = sock.set_nodelay(true);
    sock.set_nonblocking(true)?;

    // A non-blocking connect reports "in progress": WSAEWOULDBLOCK (10035) on Windows,
    // EINPROGRESS on Linux (115) and macOS (36).
    #[cfg(windows)]
    let connect_pending = 10035;
    #[cfg(unix)]
    let connect_pending = libc::EINPROGRESS;
    match sock.connect(&addr.into()) {
        Err(err)
            if err.raw_os_error() != Some(connect_pending)
                && err.kind() != io::ErrorKind::WouldBlock =>
        {
            return Err(err)
        }
        _ => {}
    }

    let stream = TcpStream::from_std(sock.into())?;
    tokio::time::timeout(wait, stream.writable())
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    match stream.take_error()? {
        Some(err) => Err(err),
        None => Ok(stream),
    }
}

fn youtube_host(host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    ["youtube.com", "youtu.be", "googlevideo.com", "ytimg.com"]
        .iter()
        .any(|domain| {
            host == *domain || host.strip_suffix(domain).is_some_and(|s| s.ends_with('.'))
        })
}

fn public_youtube_v6(
    ip: std::net::Ipv6Addr,
    mut local: impl Iterator<Item = std::net::Ipv6Addr>,
) -> bool {
    let [a, b, ..] = ip.segments();
    // Global unicast only. Exclude special-purpose, documentation, transition and
    // local site prefixes even when an interface has a globally routable address.
    (0x2000..0x4000).contains(&a)
        && !(a == 0x2001 && (b < 0x200 || b == 0xdb8))
        && !matches!(a, 0x2002 | 0x3ffe | 0x3fff)
        && !local.any(|own| own.segments()[..3] == ip.segments()[..3])
}

fn public_ip(ip: std::net::IpAddr) -> bool {
    let std::net::IpAddr::V4(ip) = ip else {
        return false;
    };
    let [a, b, _, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 198 && (18..=19).contains(&b))
        || (a == 192 && matches!(b, 0 | 88)))
}

async fn handle_proxy_client(
    mut client: TcpStream,
    bucket: Arc<TokenBucket>,
    expected_auth: &str,
    mobile_auth: &str,
) -> io::Result<()> {
    let _ = client.set_nodelay(true);
    let mut header_buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 1024];

    let header_end = loop {
        if header_buf.len() > 32 * 1024 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Cabeçalho HTTP muito longo",
            ));
        }
        let n = client.read(&mut tmp).await?;
        if n == 0 {
            return Ok(());
        }
        header_buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = find_double_crlf(&header_buf) {
            break pos;
        }
    };

    let header_str = String::from_utf8_lossy(&header_buf[..header_end]);
    let mut lines = header_str.lines();
    let req_line = lines
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Requisição vazia"))?;

    // Constant-time check of Proxy-Authorization
    let mut authed = false;
    let mut public_only = false;
    for line in lines.clone() {
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("Proxy-Authorization") {
                if constant_time_eq(val.trim().as_bytes(), mobile_auth.as_bytes()) {
                    public_only = true;
                    authed = true;
                }
                if constant_time_eq(val.trim().as_bytes(), expected_auth.as_bytes()) {
                    authed = true;
                }
            }
        }
    }
    if !authed {
        client
            .write_all(
                b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"Boladao\"\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
            )
            .await?;
        return Ok(());
    }

    let mut req_parts = req_line.split_whitespace();
    let method = req_parts.next().unwrap_or("");
    let target = req_parts.next().unwrap_or("");
    let version = req_parts.next().unwrap_or("HTTP/1.1");

    let leftover = &header_buf[header_end + 4..];

    if method.eq_ignore_ascii_case("CONNECT") {
        let (host, port) = parse_host_port(target, 443)?;
        let mut upstream = connect_tuned_upstream(&host, port, public_only).await?;
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await?;
        if !leftover.is_empty() {
            upstream.write_all(leftover).await?;
        }
        relay_throttled_bidirectional(client, upstream, bucket).await?;
    } else {
        // Absolute-URI HTTP request (`GET http://host:port/path HTTP/1.1`)
        let parsed =
            url::Url::parse(target).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        let host = parsed
            .host_str()
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Sem host"))?
            .to_string();
        let port = parsed.port_or_known_default().unwrap_or(80);
        let mut path_and_query = parsed.path().to_string();
        if path_and_query.is_empty() {
            path_and_query.push('/');
        }
        if let Some(q) = parsed.query() {
            path_and_query.push('?');
            path_and_query.push_str(q);
        }

        let mut upstream = connect_tuned_upstream(&host, port, public_only).await?;
        let mut forwarded = format!("{method} {path_and_query} {version}\r\n");
        for line in header_str.lines().skip(1) {
            if let Some((name, _)) = line.split_once(':') {
                let n_trim = name.trim();
                if n_trim.eq_ignore_ascii_case("Proxy-Authorization")
                    || n_trim.eq_ignore_ascii_case("Proxy-Connection")
                {
                    continue;
                }
            }
            forwarded.push_str(line);
            forwarded.push_str("\r\n");
        }
        forwarded.push_str("Connection: close\r\n\r\n");
        upstream.write_all(forwarded.as_bytes()).await?;
        if !leftover.is_empty() {
            upstream.write_all(leftover).await?;
        }
        relay_throttled_bidirectional(client, upstream, bucket).await?;
    }

    Ok(())
}

async fn relay_throttled_bidirectional(
    client: TcpStream,
    upstream: TcpStream,
    bucket: Arc<TokenBucket>,
) -> io::Result<()> {
    let (mut c_read, mut c_write) = client.into_split();
    let (mut u_read, mut u_write) = upstream.into_split();

    let c2u = async move {
        let mut buf = [0u8; 8 * 1024];
        loop {
            let n = c_read.read(&mut buf).await?;
            if n == 0 {
                let _ = u_write.shutdown().await;
                break;
            }
            u_write.write_all(&buf[..n]).await?;
        }
        Ok::<(), io::Error>(())
    };

    let u2c = async move {
        let mut buf = [0u8; CHUNK_BYTES];
        loop {
            let n = u_read.read(&mut buf).await?;
            if n == 0 {
                let _ = c_write.shutdown().await;
                break;
            }
            bucket.acquire(n).await;
            bucket.record_bytes(n);
            c_write.write_all(&buf[..n]).await?;
        }
        Ok::<(), io::Error>(())
    };

    let _ = tokio::join!(c2u, u2c);
    Ok(())
}

fn find_double_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_host_port(target: &str, default_port: u16) -> io::Result<(String, u16)> {
    if let Some((h, p)) = target.rsplit_once(':') {
        if let Ok(port) = p.parse::<u16>() {
            return Ok((h.trim_matches(['[', ']']).to_string(), port));
        }
    }
    Ok((target.trim_matches(['[', ']']).to_string(), default_port))
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn a_silent_address_gives_way_to_the_next_one_in_time() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap();
        // TEST-NET-1: nothing answers there; the attempt fails or times out.
        let silent: std::net::SocketAddr = "192.0.2.1:9".parse().unwrap();
        let wait = std::time::Duration::from_millis(400);
        let started = std::time::Instant::now();
        let stream = super::connect_any(vec![silent, open], wait).await.unwrap();
        assert_eq!(stream.peer_addr().unwrap(), open);
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
        let started = std::time::Instant::now();
        assert!(super::connect_any(vec![silent], wait).await.is_err());
        assert!(
            started.elapsed() < std::time::Duration::from_secs(3),
            "the desktop proxy never hangs on a dead host"
        );
    }

    #[tokio::test]
    async fn a_silent_address_costs_a_moment() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let open = listener.local_addr().unwrap();
        // Two dead routes ahead of the good one, with the desktop's real wait.
        let silent = ["[2001:db8::1]:9", "192.0.2.1:9"].map(|a| a.parse().unwrap());
        let started = std::time::Instant::now();
        let stream =
            super::connect_any(vec![silent[0], silent[1], open], super::connect_wait(false))
                .await
                .unwrap();
        assert_eq!(stream.peer_addr().unwrap(), open);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn a_dead_family_never_holds_the_other_one() {
        let of = |list: &[&str]| -> Vec<std::net::SocketAddr> {
            list.iter().map(|a| a.parse().unwrap()).collect()
        };
        let six = ["[2800::1]:1", "[2800::2]:1", "[2800::3]:1"];
        assert_eq!(
            super::alternate(of(&[six[0], six[1], six[2], "8.8.8.8:1"])),
            of(&[six[0], "8.8.8.8:1", six[1], six[2]])
        );
        assert_eq!(super::alternate(of(&six)), of(&six));
    }

    #[test]
    fn the_desktop_has_a_connect_timeout_too() {
        assert_eq!(super::connect_wait(true), std::time::Duration::from_secs(4));
        assert_eq!(
            super::connect_wait(false),
            std::time::Duration::from_secs(10)
        );
    }

    #[test]
    fn youtube_dual_stack_excludes_other_hosts_and_special_networks() {
        assert!(youtube_host("www.youtube.com"));
        assert!(youtube_host("r1.googlevideo.com"));
        assert!(!youtube_host("notyoutube.com"));
        assert!(!youtube_host("youtube.com.example.org"));
        let local = "2804:1234:abcd:7::1".parse().unwrap();
        for ip in [
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "fe80::2",
            "2001:db8::1",
            "2002:7f00:1::1",
            "2001::1",
            "64:ff9b::1",
            "2804:1234:abcd:8::2",
        ] {
            assert!(
                !public_youtube_v6(ip.parse().unwrap(), std::iter::once(local)),
                "{ip}"
            );
        }
        assert!(public_youtube_v6(
            "2800:3f0:4001::1".parse().unwrap(),
            std::iter::once(local)
        ));
    }

    #[test]
    fn mobile_egress_rejects_non_public_addresses() {
        for ip in [
            "127.0.0.1",
            "0.0.0.0",
            "10.0.0.8",
            "172.17.0.1",
            "192.168.0.33",
            "169.254.1.1",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "224.0.0.1",
        ] {
            assert!(!super::public_ip(ip.parse().unwrap()), "{ip}");
        }
        assert!(super::public_ip("1.1.1.1".parse().unwrap()));
    }

    #[test]
    fn the_seven_day_peak_forgets_older_days() {
        use std::collections::BTreeMap;
        let today = chrono::NaiveDate::from_ymd_opt(2026, 11, 22).unwrap();
        let mut peaks: BTreeMap<String, u64> = [
            ("2026-11-14", 90),
            ("2026-11-15", 80),
            ("2026-11-16", 30),
            ("2026-11-22", 20),
            ("lixo", 999),
        ]
        .into_iter()
        .map(|(d, v)| (d.to_string(), v))
        .collect();

        assert_eq!(prune_daily_peaks(&mut peaks, today), 30);
        assert_eq!(peaks.len(), 2, "só ficam os 7 últimos dias: {peaks:?}");
    }

    use super::*;

    /// Starts a tiny local HTTP server that streams `total_bytes` of payload.
    async fn start_dummy_http_origin(total_bytes: usize) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut req_buf = [0u8; 1024];
                    let _ = sock.read(&mut req_buf).await;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {total_bytes}\r\nConnection: close\r\n\r\n"
                    );
                    if sock.write_all(header.as_bytes()).await.is_err() {
                        return;
                    }
                    let chunk = vec![0xABu8; 32 * 1024];
                    let mut rem = total_bytes;
                    while rem > 0 {
                        let send = rem.min(chunk.len());
                        if sock.write_all(&chunk[..send]).await.is_err() {
                            break;
                        }
                        rem -= send;
                    }
                });
            }
        });
        port
    }

    #[tokio::test]
    async fn token_bucket_20mb_at_2mbps_finishes_in_10s_and_changes_rate_live() {
        let total_size = 20 * 1024 * 1024; // 20 MB
        let rate_2mbps = 2 * 1024 * 1024; // 2 MB/s
        let origin_port = start_dummy_http_origin(total_size).await;

        let limiter =
            BandwidthLimiter::start(BandwidthProfile::Custom, rate_2mbps, rate_2mbps, 0).await;
        let proxy_url = limiter.proxy_url().expect("Proxy local deve subir");

        let client = reqwest::Client::builder()
            .proxy(reqwest::Proxy::http(&proxy_url).unwrap())
            .build()
            .unwrap();

        // Part A: 20 MB at 2 MB/s -> about 10 s, never less. A loaded machine wakes the proxy
        // late and takes longer, so only a limiter that holds far too much passes the ceiling.
        let t0 = Instant::now();
        let resp = client
            .get(format!("http://127.0.0.1:{origin_port}/video.bin"))
            .send()
            .await
            .unwrap();
        let body = resp.bytes().await.unwrap();
        let elapsed = t0.elapsed().as_secs_f64();
        assert_eq!(body.len(), total_size);
        assert!(
            (9.0..=25.0).contains(&elapsed),
            "20 MB a 2 MB/s deveria levar ~10s, levou {elapsed:.2}s"
        );

        // Part B: a rate change reaches a transfer in progress. A 16 MB download starts at
        // 1 MB/s; after 2 s (~2 MB in, 14 MB left) the limit goes away. Those 14 MB would take
        // 14 s more at the old rate and take a moment without it.
        let limiter_dyn =
            BandwidthLimiter::start(BandwidthProfile::Custom, 1024 * 1024, 1024 * 1024, 0).await;
        let client_dyn = reqwest::Client::builder()
            .proxy(reqwest::Proxy::http(limiter_dyn.proxy_url().unwrap()).unwrap())
            .build()
            .unwrap();
        let origin_16mb = start_dummy_http_origin(16 * 1024 * 1024).await;

        let limiter_switch = limiter_dyn.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(2)).await;
            limiter_switch.apply_profile(BandwidthProfile::Unlimited, None, None);
        });

        let t_dyn = Instant::now();
        let bytes_dyn = client_dyn
            .get(format!("http://127.0.0.1:{origin_16mb}/fast.bin"))
            .send()
            .await
            .unwrap()
            .bytes()
            .await
            .unwrap();
        let dyn_elapsed = t_dyn.elapsed().as_secs_f64();
        assert_eq!(bytes_dyn.len(), 16 * 1024 * 1024);
        assert!(
            (2.0..10.0).contains(&dyn_elapsed),
            "a mudança de limite não chegou ao download em andamento: {dyn_elapsed:.2}s"
        );
    }
}
