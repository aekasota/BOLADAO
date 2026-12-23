//! F10 · Integridade na abertura: banco travado, corrompido ou com linha ilegível, cópia do perfil
//! antes de migrar, marca de versão e índice de busca da Biblioteca.
//!
//! Segurança: mesmo método da F9 (`perfil.rs`): APPDATA, LOCALAPPDATA, HOME, USERPROFILE e XDG
//! apontam para uma pasta temporária, `app_config_dir()` é conferido antes de abrir e os testes
//! rodam um por vez. As pastas de destino vão sempre nos ajustes (no Windows o padrão é a pasta
//! Música real, por `SHGetKnownFolderPath`).
//!
//! Os testes que provaram os defeitos F10-1, F10-6 e F10-7 passam desde as correções da F5 e
//! ficam como regressão: `cargo test --offline --manifest-path src-tauri/Cargo.toml --test integridade_abertura`

use boladao_lib::bins::BinManager;
use boladao_lib::classify::SourceKind;
use boladao_lib::gamemode::GameModeMonitor;
use boladao_lib::ipc::startup::{backup_profile, detect_versions, StoreHealth};
#[cfg(windows)]
use boladao_lib::ipc::startup::{latest_backup, record_version};
use boladao_lib::job::{job_temp_dir, Job, JobState, Progress, SourceMeta};
use boladao_lib::library::{LibraryEntry, LibraryQuery, LibraryStore};
use boladao_lib::limiter::BandwidthLimiter;
use boladao_lib::paths::{app_config_dir, app_local_dir};
use boladao_lib::queue::{unreadable_count, QueueManager};
use boladao_lib::settings::AppSettings;
use boladao_lib::spec::DownloadSpec;
use parking_lot::RwLock;
use rusqlite::{params, Connection};
use serde_json::json;
use std::collections::{BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use uuid::Uuid;

static UM_POR_VEZ: Mutex<()> = Mutex::new(());

struct Ambiente {
    base: PathBuf,
    perfil: PathBuf,
    local: PathBuf,
    musica: PathBuf,
    video: PathBuf,
    _raiz: tempfile::TempDir,
    _vez: MutexGuard<'static, ()>,
}

impl Ambiente {
    fn novo() -> Self {
        let vez = UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
        let raiz = tempfile::Builder::new()
            .prefix("boladao-f10-")
            .tempdir()
            .expect("pasta temporária");
        let base = raiz.path().to_path_buf();
        for (variavel, pasta) in [
            ("APPDATA", "roaming"),
            ("LOCALAPPDATA", "local"),
            ("XDG_CONFIG_HOME", "roaming"),
            ("XDG_DATA_HOME", "local"),
            ("HOME", "casa"),
            ("USERPROFILE", "casa"),
        ] {
            let dir = base.join(pasta);
            fs::create_dir_all(&dir).expect("pasta do perfil de teste");
            std::env::set_var(variavel, &dir);
        }
        let perfil = app_config_dir();
        let local = app_local_dir();
        assert!(
            perfil.starts_with(&base) && local.starts_with(&base),
            "o perfil saiu da pasta de teste: {} e {}",
            perfil.display(),
            local.display()
        );
        let musica = base.join("Música");
        let video = base.join("Vídeos");
        fs::create_dir_all(&musica).expect("pasta de música");
        fs::create_dir_all(&video).expect("pasta de vídeos");
        Self {
            base,
            perfil,
            local,
            musica,
            video,
            _raiz: raiz,
            _vez: vez,
        }
    }

    fn banco(&self) -> PathBuf {
        self.perfil.join("boladao.db")
    }
}

struct App {
    fila: Arc<QueueManager>,
    saude_fila: StoreHealth,
    saude_biblioteca: StoreHealth,
    _rt: tokio::runtime::Runtime,
}

/// Abre como `lib.rs::run` (Biblioteca, depois Fila), sem motores. Aceita abertura degradada.
fn abrir(amb: &Ambiente) -> App {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let mut cfg = AppSettings::default();
    cfg.music_root = amb.musica.clone();
    cfg.video_root = amb.video.clone();
    let ajustes = Arc::new(RwLock::new(cfg.clone()));
    let (biblioteca, saude_biblioteca) =
        LibraryStore::open_degradable(&amb.banco()).expect("C6: a Biblioteca sempre abre");
    let biblioteca = Arc::new(biblioteca);
    let (fila, saude_fila) = rt
        .block_on(async {
            let limitador = BandwidthLimiter::start(
                cfg.bandwidth_profile,
                cfg.custom_limit_bps,
                cfg.light_limit_bps,
                cfg.peak_7d_bps,
            )
            .await;
            QueueManager::open_at(
                &amb.banco(),
                BinManager::with_root(amb.local.join("bin-vazio")),
                limitador,
                GameModeMonitor::new(),
                biblioteca.clone(),
                ajustes,
            )
        })
        .expect("C6: a Fila sempre abre");
    App {
        fila,
        saude_fila,
        saude_biblioteca,
        _rt: rt,
    }
}

fn estado_texto(estado: JobState) -> String {
    serde_json::to_value(estado)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .expect("estado")
}

fn job_salvo(raiz: &Path, estado: JobState, n: usize) -> Job {
    let mut spec = DownloadSpec::default();
    spec.output_root = raiz.to_owned();
    let video_id = format!("a10{n:08}");
    Job {
        private_work: true,
        local: None,
        not_before: None,
        outside_once: false,
        delivery: None,
        remote_origin: None,
        sequence: 0,
        id: Uuid::new_v4(),
        url: format!("https://www.youtube.com/watch?v={video_id}"),
        dedup_key: format!("youtube:{video_id}:video"),
        source: SourceMeta {
            platform_id: "youtube".into(),
            platform_name: "YouTube".into(),
            extractor_key: "Youtube".into(),
            kind: SourceKind::Video,
            brand_color: "#ff0000".into(),
            icon_slug: "youtube".into(),
        },
        group_id: None,
        collection_url: None,
        group_title: None,
        playlist_index: None,
        title: format!("Faixa {n}"),
        channel_or_artist: "Canal".into(),
        thumb_url: None,
        duration_s: None,
        estimated_bytes: None,
        spec,
        state: estado,
        progress: Progress::default(),
        outputs: Vec::new(),
        error: None,
        attempts: 0,
        priority: -(n as i32),
        created_at: chrono::Utc::now(),
        started_at: None,
        finished_at: None,
        log_tail: VecDeque::new(),
        equivalent_cmd: String::new(),
        retained: Vec::new(),
    }
}

fn criar_fila(db: &Connection) {
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS queue_jobs (
            id TEXT PRIMARY KEY, priority INTEGER NOT NULL, created_at_ts INTEGER NOT NULL,
            state TEXT NOT NULL, payload_json TEXT NOT NULL);",
    )
    .expect("tabela da fila");
}

fn gravar_job(db: &Connection, job: &Job) {
    db.execute(
        "INSERT OR REPLACE INTO queue_jobs (id, priority, created_at_ts, state, payload_json) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            job.id.to_string(),
            job.priority,
            job.created_at.timestamp_millis(),
            estado_texto(job.state),
            serde_json::to_string(job).expect("job")
        ],
    )
    .expect("job salvo");
}

/// Um job pausado com 1 MB já baixado na pasta dele: o que a abertura nunca pode apagar.
fn job_pausado_com_parciais(amb: &Ambiente, n: usize) -> (Job, PathBuf) {
    let job = job_salvo(&amb.musica, JobState::Paused, n);
    let parts = job_temp_dir(job.id, &amb.musica, true).join("parts");
    fs::create_dir_all(&parts).unwrap();
    fs::write(
        parts.join(format!("Faixa {n} [a10{n:08}].f251.webm.part")),
        vec![9u8; 1 << 20],
    )
    .unwrap();
    (job, parts)
}

fn perfil_com_jobs(amb: &Ambiente, jobs: &[Job]) {
    let db = Connection::open(amb.banco()).expect("boladao.db");
    criar_fila(&db);
    for job in jobs {
        gravar_job(&db, job);
    }
    db.close().map_err(|(_, e)| e).expect("fechar");
}

#[cfg(windows)]
fn travar(caminho: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(0)
        .open(caminho)
        .expect("arquivo travado")
}

/// Trava SQLite exclusiva de outra conexão (outro processo, uma ferramenta de banco).
fn trava_sqlite(banco: &Path) -> Connection {
    let db = Connection::open(banco).expect("conexão que trava");
    db.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN EXCLUSIVE; COMMIT;")
        .expect("trava exclusiva");
    db
}

fn entrada(titulo: &str, caminho: &Path) -> LibraryEntry {
    serde_json::from_value(json!({
        "id": Uuid::new_v4(), "url": "https://www.youtube.com/watch?v=qa130000001",
        "dedup_key": format!("youtube:{titulo}"), "platform_id": "youtube",
        "platform_name": "YouTube", "title": titulo, "channel_or_artist": "Canal",
        "thumb_url": null, "is_playlist_origin": false, "playlist_url": null, "mode": "audio",
        "format_badge": "MP3", "primary_path": caminho, "extra_paths": [], "file_exists": true,
        "waveform_url": null, "spectrogram_url": null, "details": {"file_size_bytes": 1},
        "equivalent_cmd": "", "spec": DownloadSpec::default(), "created_at": chrono::Utc::now(),
    }))
    .expect("entrada da Biblioteca")
}

// ---------------------------------------------------------------------------------------------
// 1. Banco travado, corrompido ou com linha ilegível.
// ---------------------------------------------------------------------------------------------

/// Outro processo segura `boladao.db` sem compartilhar (antivírus, OneDrive, uma ferramenta de
/// backup). O app abre, diz que não conseguiu ler e não muda nem um byte do arquivo; liberado
/// o arquivo, a próxima abertura vê tudo.
#[cfg(windows)]
#[test]
fn banco_travado_por_outro_processo_abre_informa_e_nao_altera() {
    let amb = Ambiente::novo();
    let (job, _) = job_pausado_com_parciais(&amb, 1);
    perfil_com_jobs(&amb, &[job.clone()]);
    let antes = fs::read(amb.banco()).unwrap();

    let trava = travar(&amb.banco());
    let inicio = Instant::now();
    let app = abrir(&amb);
    let levou = inicio.elapsed();
    assert_ne!(app.saude_fila, StoreHealth::Ok);
    assert_ne!(app.saude_biblioteca, StoreHealth::Ok);
    assert!(
        levou < Duration::from_secs(30),
        "a abertura levou {levou:?}"
    );
    drop(app);
    drop(trava);
    assert_eq!(
        fs::read(amb.banco()).unwrap(),
        antes,
        "o arquivo travado mudou"
    );

    let app = abrir(&amb);
    assert_eq!(app.saude_fila, StoreHealth::Ok);
    assert_eq!(
        app.fila.get_job(job.id).map(|j| j.state),
        Some(JobState::Paused)
    );
}

/// Mesma situação, pelo lado das pastas: sem conseguir ler a fila, a sessão não sabe quais jobs
/// existem. Antes do F10-1, a reconciliação rodava com a lista vazia e apagava as pastas de todos
/// os jobs nos destinos padrão (parciais, cópias de publicação, originais retidos de uma etapa da Oficina que falhou).
#[cfg(windows)]
#[test]
fn banco_travado_nao_apaga_os_parciais_dos_jobs() {
    let amb = Ambiente::novo();
    let (job, parts) = job_pausado_com_parciais(&amb, 2);
    perfil_com_jobs(&amb, &[job]);
    let trava = travar(&amb.banco());
    let app = abrir(&amb);
    assert_eq!(app.saude_fila, StoreHealth::Unavailable);
    std::thread::sleep(Duration::from_secs(2));
    drop(trava);
    assert!(
        parts.exists(),
        "a sessão sem fila apagou o download pausado de um job que continua no banco"
    );
}

/// A mesma falta de conhecimento com uma trava SQLite exclusiva (qualquer sistema).
#[test]
fn trava_sqlite_exclusiva_nao_apaga_os_parciais_dos_jobs() {
    let amb = Ambiente::novo();
    let (job, parts) = job_pausado_com_parciais(&amb, 3);
    perfil_com_jobs(&amb, &[job]);
    let trava = trava_sqlite(&amb.banco());
    let app = abrir(&amb);
    assert_ne!(app.saude_fila, StoreHealth::Ok);
    std::thread::sleep(Duration::from_secs(2));
    drop(trava);
    assert!(
        parts.exists(),
        "a sessão sem fila apagou o download pausado"
    );
}

/// A trava SQLite exclusiva também abre degradado e não muda o arquivo (qualquer sistema).
#[test]
fn trava_sqlite_exclusiva_abre_degradado_sem_alterar() {
    let amb = Ambiente::novo();
    let job = job_salvo(&amb.musica, JobState::Queued, 4);
    perfil_com_jobs(&amb, &[job.clone()]);
    let trava = trava_sqlite(&amb.banco());
    let antes = fs::read(amb.banco()).unwrap();
    let inicio = Instant::now();
    let app = abrir(&amb);
    assert_ne!(app.saude_fila, StoreHealth::Ok);
    assert!(inicio.elapsed() < Duration::from_secs(30));
    // A sessão degradada continua aceitando comandos, só na memória.
    assert!(app.fila.pause_all().is_ok());
    drop(app);
    drop(trava);
    assert_eq!(fs::read(amb.banco()).unwrap(), antes);
    let app = abrir(&amb);
    assert_eq!(
        app.fila.get_job(job.id).map(|j| j.state),
        Some(JobState::Queued)
    );
}

/// Perfil com um job pausado (e os parciais dele), 300 concluídos e 200 entradas da
/// Biblioteca, truncado para um terço depois do checkpoint: o cabeçalho e o esquema estão
/// inteiros, as páginas de dados não (cópia truncada por um sincronizador, setor ruim).
/// Devolve a pasta dos parciais e os bytes do arquivo corrompido.
fn perfil_truncado(amb: &Ambiente) -> (PathBuf, Vec<u8>) {
    let (pausado, parts) = job_pausado_com_parciais(amb, 5);
    let mut jobs = vec![pausado];
    for n in 0..300 {
        let mut j = job_salvo(&amb.video, JobState::Done, 1000 + n);
        j.log_tail = (0..20)
            .map(|i| format!("linha {i} {}", "x".repeat(60)))
            .collect();
        jobs.push(j);
    }
    perfil_com_jobs(&amb, &jobs);
    {
        let lib = LibraryStore::open_at(&amb.banco()).expect("Biblioteca");
        for n in 0..200 {
            lib.insert_or_update(&entrada(
                &format!("Música {n}"),
                &amb.musica.join(format!("{n}.mp3")),
            ))
            .unwrap();
        }
    }
    let db = Connection::open(amb.banco()).unwrap();
    db.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .unwrap();
    db.close().map_err(|(_, e)| e).unwrap();
    let tamanho = fs::metadata(amb.banco()).unwrap().len();
    let arquivo = fs::OpenOptions::new()
        .write(true)
        .open(amb.banco())
        .unwrap();
    arquivo.set_len(tamanho / 3).unwrap();
    drop(arquivo);
    let _ = fs::remove_file(amb.perfil.join("boladao.db-wal"));
    let _ = fs::remove_file(amb.perfil.join("boladao.db-shm"));
    let antes = fs::read(amb.banco()).unwrap();
    (parts, antes)
}

/// Corrupção real: a abertura não grava no arquivo e diz que ele está com problema.
#[test]
fn banco_truncado_abre_degradado_sem_gravar() {
    let amb = Ambiente::novo();
    let (_, antes) = perfil_truncado(&amb);
    let app = abrir(&amb);
    let saude = (app.saude_fila, app.saude_biblioteca);
    drop(app);
    assert!(
        saude.0 != StoreHealth::Ok && saude.1 != StoreHealth::Ok,
        "saúde informada {saude:?} sobre um banco corrompido"
    );
    assert_eq!(
        fs::read(amb.banco()).unwrap(),
        antes,
        "o arquivo corrompido foi alterado na abertura"
    );
}

/// O mesmo banco truncado, pelo lado das pastas: os jobs que estão nele não podem perder os
/// parciais só porque esta sessão não conseguiu lê-los.
#[test]
fn banco_truncado_nao_apaga_os_parciais_dos_jobs() {
    let amb = Ambiente::novo();
    let (parts, _) = perfil_truncado(&amb);
    let _app = abrir(&amb);
    std::thread::sleep(Duration::from_secs(2));
    assert!(parts.exists(), "a pasta do job pausado foi apagada");
}

/// Uma linha da fila que esta versão não lê (gravada por uma versão mais nova depois de um
/// retorno, ou danificada) é preservada para reparo (`unreadable_count`). A pasta desse job
/// também precisa ficar; antes do F10-1, a reconciliação não sabia que ele existia e apagava.
#[test]
fn linha_ilegivel_preserva_a_pasta_do_job() {
    let amb = Ambiente::novo();
    let (job, parts) = job_pausado_com_parciais(&amb, 6);
    let db = Connection::open(amb.banco()).unwrap();
    criar_fila(&db);
    let mut payload = serde_json::to_value(&job).unwrap();
    payload["state"] = json!("scheduled_by_a_newer_version");
    db.execute(
        "INSERT INTO queue_jobs (id, priority, created_at_ts, state, payload_json) VALUES (?1, 0, 0, 'paused', ?2)",
        params![job.id.to_string(), payload.to_string()],
    )
    .unwrap();
    db.close().map_err(|(_, e)| e).unwrap();

    let app = abrir(&amb);
    assert_eq!(app.saude_fila, StoreHealth::Ok);
    assert_eq!(unreadable_count(), 1, "a linha é preservada e informada");
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        parts.exists(),
        "a pasta do job preservado para reparo foi apagada"
    );
}

// ---------------------------------------------------------------------------------------------
// 2. Cópia do perfil antes de migrar e marca de versão.
// ---------------------------------------------------------------------------------------------

fn tem_tabela(banco: &Path, tabela: &str) -> bool {
    Connection::open(banco)
        .and_then(|db| {
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name = ?1",
                [tabela],
                |r| r.get::<_, i64>(0),
            )
        })
        .is_ok_and(|n| n > 0)
}

/// A cópia é tirada enquanto outra conexão tem uma transação aberta: entra o que foi
/// confirmado, não entra o que não foi, e a cópia passa no `integrity_check`.
#[test]
fn copia_antes_de_migrar_com_escritor_ativo_e_consistente() {
    let amb = Ambiente::novo();
    let jobs: Vec<Job> = (0..5)
        .map(|n| job_salvo(&amb.musica, JobState::Queued, 10 + n))
        .collect();
    perfil_com_jobs(&amb, &jobs);
    fs::write(amb.perfil.join("settings.json"), b"{}").unwrap();
    let escritor = Connection::open(amb.banco()).unwrap();
    escritor.execute_batch("BEGIN IMMEDIATE;").unwrap();
    gravar_job(&escritor, &job_salvo(&amb.musica, JobState::Queued, 99));

    let copia = backup_profile(&amb.perfil, "2.0.0", "20261222T100000").expect("cópia");
    escritor.execute_batch("ROLLBACK;").unwrap();
    let db = Connection::open(copia.join("boladao.db")).unwrap();
    let integro: String = db
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(integro, "ok");
    let linhas: i64 = db
        .query_row("SELECT count(*) FROM queue_jobs", [], |r| r.get(0))
        .unwrap();
    assert_eq!(linhas, 5, "só o que estava confirmado");
}

/// A 2.0.0 só grava a marca de versão quando as duas lojas abrem normalmente; até lá, cada
/// abertura tira outra cópia "antes de migrar". Depois da primeira abertura a migração já
/// rodou, então as cópias seguintes já são do banco migrado, e a retenção de 3 apaga a única
/// cópia anterior à migração.
#[test]
fn copia_de_antes_da_migracao_sobrevive_a_aberturas_interrompidas() {
    let amb = Ambiente::novo();
    perfil_com_jobs(&amb, &[job_salvo(&amb.musica, JobState::Queued, 20)]);
    fs::write(amb.perfil.join("settings.json"), b"{}").unwrap();
    assert_eq!(
        detect_versions(&amb.perfil, "2.0.0").previous.as_deref(),
        Some("1.3.0")
    );

    // 1ª abertura: copia e migra; a fila abre degradada e a marca não é gravada.
    backup_profile(&amb.perfil, "2.0.0", "20261222T080000").unwrap();
    drop(LibraryStore::open_at(&amb.banco()).unwrap());
    assert!(
        tem_tabela(&amb.banco(), "library_search"),
        "a migração rodou"
    );
    // Mais três aberturas que não chegam a `finish()`.
    for (i, stamp) in ["20261222T081000", "20261222T082000", "20261222T083000"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            detect_versions(&amb.perfil, "2.0.0").previous.as_deref(),
            Some("1.3.0"),
            "abertura {i}: ainda sem marca"
        );
        backup_profile(&amb.perfil, "2.0.0", stamp).unwrap();
    }
    let raiz = amb.perfil.join("backups");
    let pre_migracao = fs::read_dir(&raiz)
        .unwrap()
        .flatten()
        .filter(|e| !tem_tabela(&e.path().join("boladao.db"), "library_search"))
        .count();
    assert_eq!(
        pre_migracao, 1,
        "nenhuma cópia guarda o banco de antes da migração"
    );
}

/// Uma cópia que falhou (banco travado no Windows) deixa a pasta `pre-<versão>-<data>` vazia.
/// Ela não pode virar "a cópia mais recente" que o aviso de abertura mostra, nem tirar o lugar
/// de uma cópia boa na retenção de 3.
#[cfg(windows)]
#[test]
fn copia_que_falhou_nao_vira_a_mais_recente() {
    let amb = Ambiente::novo();
    perfil_com_jobs(&amb, &[job_salvo(&amb.musica, JobState::Queued, 30)]);
    fs::write(amb.perfil.join("settings.json"), b"{}").unwrap();
    let boa = backup_profile(&amb.perfil, "2.0.0", "20261222T090000").expect("cópia boa");

    // Uma versão nova, que precisa da própria cópia: a 2.0.0 completa é reaproveitada (F10-6).
    let trava = travar(&amb.banco());
    for stamp in ["20261222T091000", "20261222T092000", "20261222T093000"] {
        assert!(backup_profile(&amb.perfil, "2.0.1", stamp).is_err());
    }
    drop(trava);
    let mut problemas = Vec::new();
    let ultima = latest_backup(&amb.perfil).expect("alguma cópia");
    if !ultima.join("boladao.db").is_file() {
        problemas.push(format!(
            "o aviso de abertura aponta para uma cópia vazia: {}",
            ultima.display()
        ));
    }
    let nova = backup_profile(&amb.perfil, "2.0.1", "20261222T094000").expect("nova cópia boa");
    if !nova.join("boladao.db").is_file() {
        problemas.push(format!(
            "a cópia da 2.0.1 está incompleta: {}",
            nova.display()
        ));
    }
    if !boa.join("boladao.db").is_file() {
        problemas.push("a cópia boa foi apagada para dar lugar a pastas vazias".into());
    }
    assert!(problemas.is_empty(), "{}", problemas.join("; "));
}

/// A marca de versão é trocada por arquivo temporário e `rename`. Com o destino travado, a troca
/// falha, a marca antiga fica e nenhum temporário sobra.
#[cfg(windows)]
#[test]
fn marca_de_versao_com_rename_que_falha_preserva_a_anterior() {
    let amb = Ambiente::novo();
    record_version(&amb.perfil, "1.9.0").unwrap();
    let trava = travar(&amb.perfil.join("last-version"));
    assert!(record_version(&amb.perfil, "2.0.0").is_err());
    drop(trava);
    assert_eq!(
        fs::read_to_string(amb.perfil.join("last-version")).unwrap(),
        "1.9.0"
    );
    let sobras: Vec<String> = fs::read_dir(&amb.perfil)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".tmp"))
        .collect();
    assert!(sobras.is_empty(), "{sobras:?}");
}

// ---------------------------------------------------------------------------------------------
// 3. Índice de busca da Biblioteca (FTS5).
// ---------------------------------------------------------------------------------------------

/// Duas conexões (a da Biblioteca e a da Fila usam o mesmo arquivo) gravam, regravam e apagam
/// entradas ao mesmo tempo. O índice fica com exatamente uma linha por entrada, com o mesmo
/// rowid, e a busca acha cada título vivo uma vez.
#[test]
fn indice_de_busca_coerente_com_escritas_concorrentes() {
    let amb = Ambiente::novo();
    let a = Arc::new(LibraryStore::open_at(&amb.banco()).unwrap());
    let b = Arc::new(LibraryStore::open_at(&amb.banco()).unwrap());
    let barreira = Barrier::new(4);
    let vivos: Vec<Vec<LibraryEntry>> = std::thread::scope(|s| {
        let tarefas: Vec<_> = (0..4)
            .map(|t| {
                let loja = if t % 2 == 0 { a.clone() } else { b.clone() };
                let (barreira, musica) = (&barreira, &amb.musica);
                s.spawn(move || {
                    barreira.wait();
                    let mut vivos = Vec::new();
                    for n in 0..60 {
                        let mut e = entrada(
                            &format!("Canção {t} {n}"),
                            &musica.join(format!("{t}-{n}.mp3")),
                        );
                        loja.insert_or_update(&e).unwrap();
                        e.title = format!("Coração {t} {n}");
                        loja.insert_or_update(&e).unwrap();
                        if n % 3 == 0 {
                            loja.delete_entry(e.id, false).unwrap();
                        } else {
                            vivos.push(e);
                        }
                    }
                    vivos
                })
            })
            .collect();
        tarefas.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let db = Connection::open(amb.banco()).unwrap();
    let (itens, indice, sem_indice): (i64, i64, i64) = db
        .query_row(
            "SELECT (SELECT count(*) FROM library_items),
                    (SELECT count(*) FROM library_search),
                    (SELECT count(*) FROM library_items i
                       WHERE NOT EXISTS (SELECT 1 FROM library_search s WHERE s.rowid = i.rowid))",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    let total: usize = vivos.iter().map(Vec::len).sum();
    assert_eq!((itens, indice, sem_indice), (total as i64, total as i64, 0));
    let achados = a
        .query(&LibraryQuery {
            search: Some("canção".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(achados.is_empty(), "o título antigo ficou no índice");
    let achados: BTreeSet<Uuid> = a
        .query(&LibraryQuery {
            search: Some("coracao 2 5".into()),
            ..Default::default()
        })
        .unwrap()
        .into_iter()
        .map(|e| e.id)
        .collect();
    let esperado: BTreeSet<Uuid> = vivos[2]
        .iter()
        .filter(|e| e.title.starts_with("Coração 2 5"))
        .map(|e| e.id)
        .collect();
    assert_eq!(achados, esperado);
    let _ = &amb.base;
}
