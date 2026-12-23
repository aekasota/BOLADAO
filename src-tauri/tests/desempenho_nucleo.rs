//! F12 · microbenchmarks do núcleo. Todos `#[ignore]`: medem, não
//! reprovam. Rodar em release sem LTO, numa pasta de build própria (não invalida a dos outros):
//!
//! ```text
//! set CARGO_TARGET_DIR=target\f12 & set CARGO_PROFILE_RELEASE_LTO=false & set CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
//! cargo test --release --features local-preview --test desempenho_nucleo -- --ignored --nocapture --test-threads=1
//! ```
//!
//! Nada do perfil oficial: tudo em pastas temporárias, com APPDATA e LOCALAPPDATA desviados.

use boladao_lib::classify::{MediaMode, SourceKind};
use boladao_lib::ipc::startup::backup_profile;
use boladao_lib::job::{Job, JobState, Progress, SourceMeta};
use boladao_lib::library::{
    sample_hash, LibraryEntry, LibraryQuery, LibraryStore, MediaProbeDetails,
};
use boladao_lib::spec::DownloadSpec;
use chrono::Utc;
use serde::Serialize;
use std::collections::VecDeque;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use uuid::Uuid;

const JOBS: usize = 10_000;
const MIB: usize = 1 << 20;

/// As variáveis de ambiente valem para o processo inteiro: os testes deste arquivo seguram a
/// mesma trava do começo ao fim, para nenhum trocar o perfil de outro no meio (F9).
static UM_POR_VEZ: Mutex<()> = Mutex::new(());

struct Isolado {
    dir: tempfile::TempDir,
    _vez: MutexGuard<'static, ()>,
}

impl Isolado {
    fn path(&self) -> &Path {
        self.dir.path()
    }
}

fn isolar() -> Isolado {
    let vez = UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().expect("pasta temporária");
    for var in [
        "APPDATA",
        "LOCALAPPDATA",
        "HOME",
        "USERPROFILE",
        "XDG_DATA_HOME",
        "XDG_CONFIG_HOME",
    ] {
        std::env::set_var(var, dir.path());
    }
    assert!(
        boladao_lib::paths::app_config_dir().starts_with(dir.path()),
        "perfil fora da pasta temporária"
    );
    Isolado { dir, _vez: vez }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn p95(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.total_cmp(b));
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.95))
}

/// Um job como a fila guarda: concluídos com o log da execução (até 300 linhas; 40 aqui).
fn job(i: usize, linhas: usize) -> Job {
    let state = match i {
        0..=2 => JobState::Downloading,
        _ if i < JOBS / 2 => JobState::Queued,
        _ if i % 9 == 0 => JobState::Failed,
        _ => JobState::Done,
    };
    let mut log_tail = VecDeque::new();
    if state == JobState::Done {
        for k in 0..linhas {
            log_tail.push_back(format!("[download] Destination: Faixa {i} parte {k} — linha típica do yt-dlp com algum texto"));
        }
    }
    Job {
        private_work: false,
        local: None,
        not_before: None,
        outside_once: false,
        delivery: None,
        remote_origin: None,
        sequence: i as u64,
        id: Uuid::new_v4(),
        url: format!("https://www.youtube.com/watch?v=t{i:010x}"),
        dedup_key: format!("youtube:t{i:010x}"),
        source: SourceMeta {
            platform_id: "youtube".into(),
            platform_name: "YouTube".into(),
            extractor_key: "Youtube".into(),
            kind: SourceKind::Video,
            brand_color: "#FF0033".into(),
            icon_slug: "youtube".into(),
        },
        group_id: None,
        collection_url: None,
        group_title: None,
        playlist_index: None,
        title: format!("Faixa de teste número {i} — gravação ao vivo (versão estendida)"),
        channel_or_artist: format!("Canal {}", i % 17),
        thumb_url: Some(format!("http://boladaomedia.localhost/thumb/{i:064x}.img")),
        duration_s: Some(240.0),
        estimated_bytes: Some(50_000_000),
        spec: DownloadSpec::default(),
        state,
        progress: Progress::default(),
        outputs: if state == JobState::Done {
            vec![PathBuf::from(format!("C:\\Users\\Teste\\Videos\\Boladão\\YouTube\\Canal\\Faixa {i}.mp4"))]
        } else {
            vec![]
        },
        error: None,
        attempts: 1,
        priority: 0,
        created_at: Utc::now(),
        started_at: None,
        finished_at: None,
        log_tail,
        equivalent_cmd: format!("yt-dlp -f \"bv*[height<=1080]+ba/b\" -o \"%(title)s.%(ext)s\" https://www.youtube.com/watch?v=t{i:010x}"),
        retained: vec![],
    }
}

/// `queue:changed` com 10 mil jobs: `snapshot()` (clone), `public_snapshot()` (clone e limpa o
/// log) e a serialização que `app.emit` faz; contra a cópia sem o log (correção proposta).
#[test]
#[ignore]
fn fila_10k_snapshot_e_serializacao() {
    let _dir = isolar();
    for linhas in [0usize, 40, 300] {
        let jobs: Vec<Job> = (0..JOBS).map(|i| job(i, linhas)).collect();
        let mut clone_ms = vec![];
        let mut publico_ms = vec![];
        let mut json_ms = vec![];
        let mut sem_log_ms = vec![];
        let mut bytes = 0;
        for _ in 0..7 {
            let t = Instant::now();
            let snap = jobs.clone();
            clone_ms.push(ms(t.elapsed()));
            drop(snap);

            // public_snapshot() de hoje: clona tudo, inclusive o log, e depois limpa.
            let t = Instant::now();
            let mut publico = jobs.clone();
            for j in &mut publico {
                j.log_tail.clear()
            }
            publico_ms.push(ms(t.elapsed()));
            let t = Instant::now();
            let texto = serde_json::to_string(&publico).expect("json");
            json_ms.push(ms(t.elapsed()));
            bytes = texto.len();

            // Proposta: copiar sem o log (o mesmo custo de clonar jobs que não têm log).
            let base: Vec<Job> = publico;
            let t = Instant::now();
            let copia = base.clone();
            sem_log_ms.push(ms(t.elapsed()));
            drop(copia);
        }
        let (c50, c95) = p95(clone_ms);
        let (p50, p95v) = p95(publico_ms);
        let (j50, j95) = p95(json_ms);
        let (s50, s95) = p95(sem_log_ms);
        println!(
            "fila 10k, {linhas} linhas de log nos concluídos: snapshot() {c50:.1}/{c95:.1} ms · public_snapshot() {p50:.1}/{p95v:.1} ms · cópia sem log {s50:.1}/{s95:.1} ms · JSON {j50:.1}/{j95:.1} ms · {bytes} bytes ({} por job)",
            bytes / JOBS
        );
    }
}

/// O que cada `job:progress` custa no Rust: serializar o evento e a varredura de
/// `update_taskbar_progress` (todos os jobs, a cada evento), com 10 mil jobs.
#[test]
#[ignore]
fn progresso_evento_e_barra_de_tarefas() {
    let _dir = isolar();
    let jobs: Vec<Job> = (0..JOBS).map(|i| job(i, 0)).collect();
    #[derive(Serialize)]
    struct JobProgressEvent<'a> {
        id: Uuid,
        state: JobState,
        progress: &'a Progress,
        equivalent_cmd: &'a str,
        sequence: u64,
        attempts: u32,
    }
    let n = 30_000;
    let t = Instant::now();
    let mut total = 0;
    for k in 0..n {
        let j = &jobs[k % 3];
        let ev = JobProgressEvent {
            id: j.id,
            state: j.state,
            progress: &j.progress,
            equivalent_cmd: "",
            sequence: k as u64,
            attempts: 1,
        };
        total += serde_json::to_string(&ev).expect("json").len();
    }
    let por_evento = t.elapsed().as_secs_f64() * 1e6 / n as f64;
    let t = Instant::now();
    let mut soma = 0.0;
    for _ in 0..1000 {
        let ativos: Vec<&Job> = jobs.iter().filter(|j| j.state.is_active()).collect();
        soma += ativos.iter().map(|j| j.progress.pct).sum::<f64>() / ativos.len().max(1) as f64;
    }
    let varredura = t.elapsed().as_secs_f64() * 1e6 / 1000.0;
    println!(
        "job:progress: {por_evento:.2} µs por evento ({} bytes) · update_taskbar_progress com 10 mil jobs: {varredura:.1} µs por evento (a 30 eventos/s: {:.2} ms/s) {soma:.0}",
        total / n,
        varredura * 30.0 / 1000.0
    );
}

fn arquivo(dir: &Path, nome: &str, tamanho: usize) -> PathBuf {
    let path = dir.join(nome);
    let mut f = fs::File::create(&path).expect("arquivo");
    let mut bloco = vec![0u8; 4 * MIB];
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for b in bloco.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = x as u8;
    }
    let mut falta = tamanho;
    while falta > 0 {
        let n = falta.min(bloco.len());
        f.write_all(&bloco[..n]).expect("gravar");
        falta -= n;
    }
    f.sync_all().expect("sync");
    path
}

/// `sample_hash` (SHA-256 do arquivo inteiro) em 256 MiB e 2 GiB: recém-gravado (sempre lê),
/// assentado (cache por tamanho e data) e a mesma leitura com buffer de 1 MiB no lugar dos
/// 8 KiB de `io::copy`.
#[test]
#[ignore]
fn sample_hash_256m_e_2g() {
    let dir = isolar();
    for (nome, tamanho) in [("256m.bin", 256 * MIB), ("2g.bin", 2048 * MIB)] {
        let path = arquivo(dir.path(), nome, tamanho);
        let t = Instant::now();
        let a = sample_hash(&path);
        let fresco = t.elapsed();
        // O cache só vale para arquivo com data de mais de 3 s.
        let velho = std::time::SystemTime::now() - Duration::from_secs(30);
        fs::File::options()
            .write(true)
            .open(&path)
            .expect("abrir")
            .set_modified(velho)
            .expect("data");
        let t = Instant::now();
        let b = sample_hash(&path);
        let primeira = t.elapsed();
        let t = Instant::now();
        let c = sample_hash(&path);
        let cache = t.elapsed();
        assert!(a.is_some() && a == b && b == c);
        // Mesma conta com leitura em blocos de 1 MiB.
        let t = Instant::now();
        {
            use sha2::{Digest, Sha256};
            let mut f = fs::File::open(&path).expect("abrir");
            let mut h = Sha256::new();
            let mut buf = vec![0u8; MIB];
            loop {
                let n = f.read(&mut buf).expect("ler");
                if n == 0 {
                    break;
                }
                h.update(&buf[..n]);
            }
            assert_eq!(
                a.as_deref()
                    .map(|s| s.trim_start_matches("sha256:").to_owned()),
                Some(hex::encode(h.finalize()))
            );
        }
        let mib1 = t.elapsed();
        let mbs = |d: Duration| tamanho as f64 / MIB as f64 / d.as_secs_f64();
        println!(
            "sample_hash {nome}: recém-gravado {:.0} ms ({:.0} MiB/s) · assentado, 1ª {:.0} ms · com cache {:.3} ms · buffer de 1 MiB {:.0} ms ({:.0} MiB/s)",
            ms(fresco), mbs(fresco), ms(primeira), ms(cache), ms(mib1), mbs(mib1)
        );
        let _ = fs::remove_file(&path);
    }
}

fn entrada(i: usize, recheio: usize) -> LibraryEntry {
    let audio = i % 2 == 0;
    LibraryEntry {
        id: Uuid::new_v4(),
        url: format!("https://www.youtube.com/watch?v=l{i:010x}"),
        dedup_key: format!("youtube:l{i:010x}"),
        platform_id: "youtube".into(),
        platform_name: "YouTube".into(),
        title: format!(
            "Gravação {i} · {} de teste com nome comprido",
            if audio { "Álbum" } else { "Vídeo" }
        ),
        channel_or_artist: format!("Artista {}", i % 31),
        thumb_url: None,
        is_playlist_origin: false,
        playlist_url: None,
        mode: if audio {
            MediaMode::Audio
        } else {
            MediaMode::Video
        },
        format_badge: if audio {
            "FLAC".into()
        } else {
            "MP4 · 1080p".into()
        },
        primary_path: PathBuf::from(format!("C:\\Users\\Teste\\Music\\Boladão\\Item {i}.flac")),
        extra_paths: vec![],
        extra_hashes: vec![],
        file_exists: true,
        file_issue: None,
        waveform_url: None,
        spectrogram_url: None,
        details: MediaProbeDetails {
            file_size_bytes: 30_000_000,
            ..Default::default()
        },
        equivalent_cmd: "x".repeat(recheio),
        spec: DownloadSpec::default(),
        created_at: Utc::now() - chrono::Duration::seconds(i as i64 * 60),
    }
}

/// Busca da Biblioteca com 10 mil registros: termos com índice (≥ 3 letras), curtos (sem
/// índice), sem resultado e a primeira página; p50 e p95 de 40 consultas cada.
#[test]
#[ignore]
fn biblioteca_busca_10k() {
    let dir = isolar();
    let db = dir.path().join("boladao.db");
    let store = LibraryStore::open_at(&db).expect("abrir");
    let t = Instant::now();
    for i in 0..JOBS {
        store.insert_or_update(&entrada(i, 200)).expect("gravar");
    }
    println!("biblioteca: 10 mil inserções em {:.0} ms", ms(t.elapsed()));
    for (rotulo, termo) in [
        ("primeira página", ""),
        ("3+ letras", "artista 7"),
        ("comum", "gravação"),
        ("curto", "ál"),
        ("sem resultado", "zzqx"),
        ("acento dobrado", "gravacao 99"),
    ] {
        let mut v = vec![];
        let mut n = 0;
        for _ in 0..40 {
            let q = LibraryQuery {
                search: (!termo.is_empty()).then(|| termo.to_owned()),
                mode: None,
                platform_id: None,
                days_back: None,
                cursor: None,
            };
            let t = Instant::now();
            n = store.query(&q).expect("consulta").len();
            v.push(ms(t.elapsed()));
        }
        let (a, b) = p95(v);
        println!("busca {rotulo:<16} \"{termo}\": p50 {a:.1} ms · p95 {b:.1} ms · {n} itens");
    }
}

/// Abertura com um banco de ~50 MB: `LibraryStore::open_at` (esquema e migrações) e a cópia
/// antes de migrar (`backup_profile`, VACUUM INTO), que roda na primeira abertura da versão.
#[test]
#[ignore]
fn abertura_banco_50mb() {
    let dir = isolar();
    let perfil = dir.path().join("perfil");
    fs::create_dir_all(&perfil).expect("perfil");
    let db = perfil.join("boladao.db");
    {
        let store = LibraryStore::open_at(&db).expect("abrir");
        for i in 0..JOBS {
            store.insert_or_update(&entrada(i, 4000)).expect("gravar");
        }
    }
    fs::write(perfil.join("settings.json"), b"{}").expect("ajustes");
    let tamanho = fs::metadata(&db).map(|m| m.len()).unwrap_or(0)
        + fs::metadata(perfil.join("boladao.db-wal"))
            .map(|m| m.len())
            .unwrap_or(0);
    let mut abrir = vec![];
    for _ in 0..5 {
        let t = Instant::now();
        let s = LibraryStore::open_at(&db).expect("abrir");
        abrir.push(ms(t.elapsed()));
        drop(s);
    }
    let t = Instant::now();
    backup_profile(&perfil, "2.0.0", "20261222T000000").expect("cópia");
    let copia = t.elapsed();
    // Alternativa: copiar o arquivo e o WAL (nenhuma conexão aberta na abertura).
    let destino = dir.path().join("copia-direta");
    fs::create_dir_all(&destino).expect("destino");
    let t = Instant::now();
    for nome in ["boladao.db", "boladao.db-wal"] {
        if perfil.join(nome).exists() {
            fs::copy(perfil.join(nome), destino.join(nome)).expect("copiar");
        }
    }
    let direta = t.elapsed();
    let (a, b) = p95(abrir);
    println!(
        "banco {:.1} MB: LibraryStore::open_at p50 {a:.1} ms · p95 {b:.1} ms · backup_profile (VACUUM INTO) {:.0} ms · cópia do arquivo e do WAL {:.0} ms",
        tamanho as f64 / 1e6,
        ms(copia),
        ms(direta)
    );
}
