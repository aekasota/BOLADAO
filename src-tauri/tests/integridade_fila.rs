//! F10 · Integridade e concorrência da fila, da publicação e dos acompanhamentos.
//!
//! Cada teste tenta derrubar uma garantia pela API pública, sobre um perfil temporário:
//! - resultado e Biblioteca na mesma transação (`commit_result` pelo "Manter original"), com
//!   falha injetada por gatilho SQLite `RAISE(FAIL)` e nova tentativa sem cópia duplicada;
//! - publicação interrompida no meio (manifesto `publication.json`) e manifesto abandonado;
//! - "Manter original" e "Descartar" ao mesmo tempo, e duas vezes ao mesmo tempo;
//! - pastas do `.boladao-tmp`: limpeza pendente (`PendingDirs`) depois de uma nova tentativa,
//!   dois perfis no mesmo destino, junção apontando para fora;
//! - comandos concorrentes sobre os mesmos jobs (cancelar, remover, tentar de novo, reordenar,
//!   pausar tudo, limpar concluídos, enfileirar) e falhas injetadas: memória igual ao banco;
//! - "Manter os dois" concorrente (`studio::publish`) e destino somente leitura;
//! - acompanhamentos: duas varreduras com o mesmo `antes`, edição concorrente e A02 ("aprovar A
//!   enquanto C chega").
//!
//! Segurança: `Ambiente::novo` aponta APPDATA, LOCALAPPDATA, HOME, USERPROFILE e XDG para uma
//! pasta temporária e confere `app_config_dir()` antes de abrir qualquer coisa (método da F9 em
//! `perfil.rs`). As pastas de destino são sempre passadas nos ajustes: no Windows o padrão vem
//! de `SHGetKnownFolderPath`, a pasta Música real, que as variáveis não desviam. Os testes rodam
//! um por vez (`UM_POR_VEZ`). Nenhum vídeo é codificado: os arquivos são bytes sintéticos.
//!
//! Os testes que provaram os defeitos F10-2 a F10-5 passam desde as correções da F5 e ficam como
//! regressão: `cargo test --offline --manifest-path src-tauri/Cargo.toml --test integridade_fila`

use boladao_lib::bins::BinManager;
use boladao_lib::classify::SourceKind;
use boladao_lib::gamemode::GameModeMonitor;
use boladao_lib::ipc::startup::StoreHealth;
use boladao_lib::job::{job_temp_dir, staging_dir, Job, JobState, Progress, SourceMeta};
use boladao_lib::library::{sample_hash, LibraryStore};
use boladao_lib::limiter::BandwidthLimiter;
use boladao_lib::paths::{app_config_dir, app_local_dir};
use boladao_lib::queue::{EnqueueRequest, QueueManager};
use boladao_lib::settings::AppSettings;
use boladao_lib::spec::DownloadSpec;
use parking_lot::RwLock;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[cfg_attr(not(windows), allow(dead_code))]
const TMP: &str = ".boladao-tmp";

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
    biblioteca: Arc<LibraryStore>,
    saude_fila: StoreHealth,
    saude_biblioteca: StoreHealth,
    // Por último: derrubar o runtime encerra o agendador antes de a pasta temporária sumir.
    rt: tokio::runtime::Runtime,
}

/// Abre um perfil como `lib.rs::run`: Biblioteca e Fila sobre `banco`, sem motores prontos (o
/// agendador fica esperando e nenhum download começa). As pastas de destino precisam estar na
/// pasta de teste.
fn abrir_em(amb: &Ambiente, banco: &Path, musica: &Path, video: &Path) -> App {
    assert!(
        musica.starts_with(&amb.base) && video.starts_with(&amb.base),
        "destino fora da pasta de teste"
    );
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let mut cfg = AppSettings::default();
    cfg.music_root = musica.to_path_buf();
    cfg.video_root = video.to_path_buf();
    let ajustes = Arc::new(RwLock::new(cfg.clone()));
    let (biblioteca, saude_biblioteca) =
        LibraryStore::open_degradable(banco).expect("Biblioteca abre");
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
                banco,
                BinManager::with_root(amb.local.join("bin-vazio")),
                limitador,
                GameModeMonitor::new(),
                biblioteca.clone(),
                ajustes,
            )
        })
        .expect("Fila abre");
    App {
        fila,
        biblioteca,
        saude_fila,
        saude_biblioteca,
        rt,
    }
}

fn abrir(amb: &Ambiente) -> App {
    let app = abrir_em(amb, &amb.banco(), &amb.musica, &amb.video);
    assert_eq!(
        (app.saude_fila, app.saude_biblioteca),
        (StoreHealth::Ok, StoreHealth::Ok),
        "o perfil normal abre gravando"
    );
    app
}

fn estado_texto(estado: JobState) -> String {
    serde_json::to_value(estado)
        .ok()
        .and_then(|v| v.as_str().map(str::to_owned))
        .expect("estado serializável")
}

/// Um download privado da 2.0.0 salvo em `raiz` (mesmo formato de `job::test_job`).
fn job_salvo(raiz: &Path, estado: JobState, n: usize) -> Job {
    let mut spec = DownloadSpec::default();
    spec.output_root = raiz.to_owned();
    let id = Uuid::new_v4();
    let video_id = format!("f10{n:08}");
    Job {
        private_work: true,
        local: None,
        not_before: None,
        outside_once: false,
        delivery: None,
        remote_origin: None,
        sequence: 0,
        id,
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
        title: format!("Vídeo {n}"),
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

/// Um download cuja etapa da Oficina falhou, com os arquivos ainda na pasta do job.
/// O primeiro arquivo é o principal.
fn job_retido(raiz: &Path, n: usize, arquivos: &[(&str, &[u8])]) -> (Job, PathBuf) {
    let mut job = job_salvo(raiz, JobState::Failed, n);
    let out = staging_dir(job.id, raiz, true);
    fs::create_dir_all(&out).expect("pasta out");
    for (nome, bytes) in arquivos {
        fs::write(out.join(nome), bytes).expect("arquivo retido");
        job.retained.push(out.join(nome));
    }
    let pasta = job_temp_dir(job.id, raiz, true);
    (job, pasta)
}

/// Grava os jobs como uma sessão anterior teria deixado.
fn gravar_jobs(banco: &Path, jobs: &[Job]) {
    let db = Connection::open(banco).expect("boladao.db");
    db.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS queue_jobs (
            id TEXT PRIMARY KEY, priority INTEGER NOT NULL, created_at_ts INTEGER NOT NULL,
            state TEXT NOT NULL, payload_json TEXT NOT NULL);",
    )
    .expect("tabela da fila");
    for job in jobs {
        db.execute(
            "INSERT OR REPLACE INTO queue_jobs (id, priority, created_at_ts, state, payload_json) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                job.id.to_string(),
                job.priority,
                job.created_at.timestamp_millis(),
                estado_texto(job.state),
                serde_json::to_string(job).expect("job serializável")
            ],
        )
        .expect("job salvo");
    }
}

/// Conexão lateral, como outro processo ou uma ferramenta de banco.
fn lateral(banco: &Path) -> Connection {
    let db = Connection::open(banco).expect("conexão lateral");
    db.busy_timeout(Duration::from_secs(10)).expect("espera");
    db
}

/// Linhas da fila no disco: id → (coluna state, payload).
fn fila_no_banco(banco: &Path) -> BTreeMap<Uuid, (String, Value)> {
    let db = lateral(banco);
    let mut stmt = db
        .prepare("SELECT id, state, payload_json FROM queue_jobs")
        .expect("consulta");
    let linhas = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .expect("linhas");
    linhas
        .map(|l| {
            let (id, estado, payload) = l.expect("linha");
            (
                Uuid::parse_str(&id).expect("id"),
                (estado, serde_json::from_str(&payload).expect("payload")),
            )
        })
        .collect()
}

/// A garantia central da fila: a memória só segue uma mudança gravada. Ids, estado (coluna e
/// payload), prioridade e retidos iguais nos dois lados.
fn conferir_memoria_igual_ao_banco(app: &App, banco: &Path) {
    let memoria: BTreeMap<Uuid, Job> = app.fila.snapshot().into_iter().map(|j| (j.id, j)).collect();
    let disco = fila_no_banco(banco);
    let ids_memoria: Vec<&Uuid> = memoria.keys().collect();
    let ids_disco: Vec<&Uuid> = disco.keys().collect();
    assert_eq!(
        ids_memoria, ids_disco,
        "os jobs da memória e do banco divergem"
    );
    for (id, job) in &memoria {
        let (coluna, payload) = &disco[id];
        let estado = estado_texto(job.state);
        assert_eq!(coluna, &estado, "coluna state de {id}");
        assert_eq!(payload["state"], json!(estado), "payload state de {id}");
        assert_eq!(
            payload["priority"],
            json!(job.priority),
            "prioridade de {id}"
        );
        assert_eq!(
            payload["retained"].as_array().map_or(0, Vec::len),
            job.retained.len(),
            "retidos de {id}"
        );
    }
}

fn linhas_da_biblioteca(banco: &Path, id: Uuid) -> i64 {
    lateral(banco)
        .query_row(
            "SELECT count(*) FROM library_items WHERE id = ?1",
            [id.to_string()],
            |r| r.get(0),
        )
        .expect("contagem")
}

/// Arquivos soltos no destino (fora do `.boladao-tmp`).
fn arquivos_no_destino(raiz: &Path) -> BTreeSet<String> {
    fs::read_dir(raiz)
        .map(|it| {
            it.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn esperar(limite: Duration, mut pronto: impl FnMut() -> bool) -> bool {
    let fim = Instant::now() + limite;
    while Instant::now() < fim {
        if pronto() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    pronto()
}

/// Abre `caminho` sem compartilhar nada, como um player, antivírus ou sincronizador.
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

fn manifesto(pasta_do_job: &Path, entradas: &[(&str, &str, &Path)]) {
    let lista: Vec<Value> = entradas
        .iter()
        .map(|(arquivo, alvo, origem)| {
            json!({"file": arquivo, "target": alvo, "digest": sample_hash(origem).expect("hash")})
        })
        .collect();
    fs::write(
        pasta_do_job.join("publication.json"),
        serde_json::to_vec(&lista).expect("manifesto"),
    )
    .expect("manifesto gravado");
}

// ---------------------------------------------------------------------------------------------
// 1. Resultado e Biblioteca na mesma transação; publicação retomável.
// ---------------------------------------------------------------------------------------------

/// `commit_result` grava o job e a entrada da Biblioteca juntos. Uma falha no meio (gatilho na
/// tabela da Biblioteca) desfaz os dois; a nova tentativa usa o manifesto e não cria "(2)".
#[test]
fn manter_original_com_falha_na_biblioteca_reverte_e_a_nova_tentativa_nao_duplica() {
    let amb = Ambiente::novo();
    let (job, pasta) = job_retido(
        &amb.video,
        1,
        &[
            ("Vídeo.mp4", b"video original"),
            ("Vídeo.pt.srt", b"1\n00:00:01,000 --> 00:00:02,000\nOi\n"),
        ],
    );
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);

    let lado = lateral(&amb.banco());
    lado.execute_batch(
        "CREATE TRIGGER f10_falha BEFORE INSERT ON library_items
         BEGIN SELECT RAISE(FAIL, 'f10: falha injetada na Biblioteca'); END;",
    )
    .expect("gatilho");
    let falhou = app.rt.block_on(app.fila.keep_original(job.id));
    assert!(
        falhou.is_err(),
        "a falha injetada precisa chegar ao chamador"
    );

    let em_memoria = app.fila.get_job(job.id).expect("job continua na fila");
    assert_eq!(em_memoria.state, JobState::Failed);
    assert_eq!(
        em_memoria.retained.len(),
        2,
        "a memória não seguiu a gravação desfeita"
    );
    let (coluna, payload) = &fila_no_banco(&amb.banco())[&job.id];
    assert_eq!(coluna, "failed");
    assert_eq!(payload["retained"].as_array().map_or(0, Vec::len), 2);
    assert_eq!(linhas_da_biblioteca(&amb.banco(), job.id), 0);
    assert!(
        pasta.join("out").join("Vídeo.mp4").is_file(),
        "a cópia da pasta do job fica para a nova tentativa"
    );

    lado.execute_batch("DROP TRIGGER f10_falha")
        .expect("sem gatilho");
    app.rt
        .block_on(app.fila.keep_original(job.id))
        .expect("a nova tentativa conclui");
    let pronto = app.fila.get_job(job.id).expect("job");
    assert_eq!(pronto.state, JobState::Done);
    assert_eq!(linhas_da_biblioteca(&amb.banco(), job.id), 1);
    assert_eq!(
        arquivos_no_destino(&amb.video),
        BTreeSet::from(["Vídeo.mp4".to_owned(), "Vídeo.pt.srt".to_owned()]),
        "a nova tentativa reaproveita a publicação, sem \"Vídeo (2)\""
    );
    assert_eq!(
        fs::read(amb.video.join("Vídeo.mp4")).unwrap(),
        b"video original"
    );
    assert!(esperar(Duration::from_secs(30), || !pasta.exists()));
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
}

/// Mesma garantia pelo outro lado: a gravação do job falha (gatilho na fila) e a entrada da
/// Biblioteca, escrita antes na mesma transação, não fica.
#[test]
fn manter_original_com_falha_na_fila_nao_deixa_entrada_na_biblioteca() {
    let amb = Ambiente::novo();
    let (job, _) = job_retido(&amb.video, 2, &[("Clipe.mp4", b"clipe original")]);
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);

    let lado = lateral(&amb.banco());
    lado.execute_batch(&format!(
        "CREATE TRIGGER f10_falha BEFORE INSERT ON queue_jobs WHEN new.id = '{}'
         BEGIN SELECT RAISE(FAIL, 'f10: falha injetada na fila'); END;",
        job.id
    ))
    .expect("gatilho");
    assert!(app.rt.block_on(app.fila.keep_original(job.id)).is_err());
    assert_eq!(linhas_da_biblioteca(&amb.banco(), job.id), 0);
    assert!(app.biblioteca.get_by_id(job.id).is_none());
    assert_eq!(app.fila.get_job(job.id).unwrap().state, JobState::Failed);
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
}

/// Depois de um "Manter original" que falhou na gravação, os arquivos já estão no destino
/// (publicação antes do commit, por desenho). Se o dono escolhe "Descartar", o que foi publicado
/// por esse job deveria sair junto: o manifesto diz exatamente quais são e o hash confere.
#[test]
fn descartar_depois_de_manter_que_falhou_nao_deixa_copia_no_destino() {
    let amb = Ambiente::novo();
    let (job, pasta) = job_retido(
        &amb.video,
        3,
        &[("Show.mp4", b"show original"), ("Show.pt.srt", b"legenda")],
    );
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);
    let lado = lateral(&amb.banco());
    lado.execute_batch(
        "CREATE TRIGGER f10_falha BEFORE INSERT ON library_items
         BEGIN SELECT RAISE(FAIL, 'f10: disco cheio simulado'); END;",
    )
    .expect("gatilho");
    assert!(app.rt.block_on(app.fila.keep_original(job.id)).is_err());
    lado.execute_batch("DROP TRIGGER f10_falha")
        .expect("sem gatilho");

    app.fila.discard_original(job.id).expect("descartar");
    assert!(!pasta.exists());
    assert_eq!(app.fila.get_job(job.id).unwrap().state, JobState::Failed);
    assert_eq!(
        arquivos_no_destino(&amb.video),
        BTreeSet::new(),
        "o job foi descartado, mas o que ele publicou ficou no destino sem entrada na Biblioteca"
    );
}

/// Queda depois do manifesto e do primeiro link: "Manter original" de novo termina a
/// publicação, sem duplicar o que já estava no lugar.
#[test]
fn queda_no_meio_da_publicacao_retoma_sem_duplicar() {
    let amb = Ambiente::novo();
    let (job, pasta) = job_retido(
        &amb.video,
        4,
        &[
            ("Aula.mp4", b"aula"),
            ("Aula.pt.srt", b"pt"),
            ("Aula.en.srt", b"en"),
        ],
    );
    let out = pasta.join("out");
    manifesto(
        &pasta,
        &[
            ("Aula.mp4", "Aula.mp4", &out.join("Aula.mp4")),
            ("Aula.pt.srt", "Aula.pt.srt", &out.join("Aula.pt.srt")),
            ("Aula.en.srt", "Aula.en.srt", &out.join("Aula.en.srt")),
        ],
    );
    // A queda veio depois do primeiro link.
    fs::hard_link(out.join("Aula.mp4"), amb.video.join("Aula.mp4")).expect("primeiro link");
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);

    app.rt
        .block_on(app.fila.keep_original(job.id))
        .expect("retoma a publicação");
    assert_eq!(
        arquivos_no_destino(&amb.video),
        BTreeSet::from([
            "Aula.en.srt".to_owned(),
            "Aula.mp4".to_owned(),
            "Aula.pt.srt".to_owned()
        ])
    );
    assert_eq!(linhas_da_biblioteca(&amb.banco(), job.id), 1);
    let pronto = app.fila.get_job(job.id).unwrap();
    assert_eq!(pronto.outputs.first(), Some(&amb.video.join("Aula.mp4")));
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
}

/// A publicação tentou o nome livre, achou um arquivo alheio no segundo alvo, desfez o primeiro
/// link e caiu antes de apagar o manifesto (ou o antivírus segurou o manifesto). Na retomada, o
/// alvo alheio nunca é tocado e a publicação recomeça no próximo número (antes do F10-5, o job
/// ficava preso).
#[test]
fn manifesto_de_tentativa_abandonada_nao_trava_a_publicacao() {
    let amb = Ambiente::novo();
    let (job, pasta) = job_retido(
        &amb.video,
        5,
        &[("Live.mp4", b"live"), ("Live.pt.srt", b"minha legenda")],
    );
    let out = pasta.join("out");
    manifesto(
        &pasta,
        &[
            ("Live.mp4", "Live.mp4", &out.join("Live.mp4")),
            ("Live.pt.srt", "Live.pt.srt", &out.join("Live.pt.srt")),
        ],
    );
    fs::write(amb.video.join("Live.pt.srt"), b"legenda de outra pessoa").unwrap();
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);

    let resultado = app.rt.block_on(app.fila.keep_original(job.id));
    assert_eq!(
        fs::read(amb.video.join("Live.pt.srt")).unwrap(),
        b"legenda de outra pessoa",
        "o arquivo alheio nunca é tocado"
    );
    let orfao = amb.video.join("Live.mp4").exists();
    assert!(
        resultado.is_ok() && !orfao,
        "a publicação fica presa no manifesto abandonado ({resultado:?}) e deixa Live.mp4 \
         órfão no destino: {orfao}"
    );
    assert_eq!(
        app.fila.get_job(job.id).unwrap().outputs.first(),
        Some(&amb.video.join("Live (2).mp4"))
    );
}

// ---------------------------------------------------------------------------------------------
// 2. "Manter original" e "Descartar" concorrentes.
// ---------------------------------------------------------------------------------------------

#[test]
fn manter_original_duas_vezes_ao_mesmo_tempo_publica_uma_vez() {
    let amb = Ambiente::novo();
    let (job, pasta) = job_retido(
        &amb.video,
        6,
        &[
            ("Duplo.mp4", b"duplo"),
            ("Duplo.pt.srt", b"pt"),
            ("Duplo.en.srt", b"en"),
        ],
    );
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);
    let (a, b) = app.rt.block_on(async {
        tokio::join!(
            app.fila.keep_original(job.id),
            app.fila.keep_original(job.id)
        )
    });
    assert!(a.is_ok() || b.is_ok(), "{a:?} {b:?}");
    assert_eq!(app.fila.get_job(job.id).unwrap().state, JobState::Done);
    assert_eq!(linhas_da_biblioteca(&amb.banco(), job.id), 1);
    assert_eq!(
        arquivos_no_destino(&amb.video),
        BTreeSet::from([
            "Duplo.en.srt".to_owned(),
            "Duplo.mp4".to_owned(),
            "Duplo.pt.srt".to_owned()
        ]),
        "duas chamadas não podem publicar duas vezes"
    );
    assert!(esperar(Duration::from_secs(30), || !pasta.exists()));
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
}

/// "Manter" e "Descartar" no mesmo job, ao mesmo tempo (duplo clique, celular e PC). Só dois
/// finais são coerentes: concluído com tudo no destino e na Biblioteca, ou falho sem nada no
/// destino. Nunca um arquivo no destino de um job que ficou "falhou" e sem retidos.
#[test]
fn manter_e_descartar_ao_mesmo_tempo_terminam_coerentes() {
    let amb = Ambiente::novo();
    let arquivos: Vec<(String, Vec<u8>)> = (0..8)
        .map(|i| {
            let nome = if i == 0 {
                "Corrida.mp4".to_owned()
            } else {
                format!("Corrida.l{i}.srt")
            };
            (nome, vec![b'a' + i as u8; 64 * 1024])
        })
        .collect();
    let lista: Vec<(&str, &[u8])> = arquivos
        .iter()
        .map(|(n, b)| (n.as_str(), b.as_slice()))
        .collect();
    let rodadas = 48;
    let mut jobs = Vec::new();
    for n in 0..rodadas {
        // Cada job publica numa pasta própria, para os nomes não colidirem entre rodadas.
        let raiz = amb.video.join(format!("r{n:02}"));
        let (job, pasta) = job_retido(&raiz, 100 + n, &lista);
        jobs.push((job, pasta, raiz));
    }
    gravar_jobs(
        &amb.banco(),
        &jobs.iter().map(|(j, _, _)| j.clone()).collect::<Vec<_>>(),
    );
    let app = abrir(&amb);

    let mut incoerentes = Vec::new();
    for (rodada, (job, pasta, raiz)) in jobs.iter().enumerate() {
        let fila = app.fila.clone();
        let id = job.id;
        // O descarte entra em momentos diferentes da publicação: de 0 a ~2 ms.
        let atraso = Duration::from_micros(45 * rodada as u64);
        let descarte = std::thread::spawn(move || {
            std::thread::sleep(atraso);
            fila.discard_original(id)
        });
        let manter = app.rt.block_on(app.fila.keep_original(id));
        let descartar = descarte.join().expect("thread");
        std::thread::sleep(Duration::from_millis(30));
        let estado = app.fila.get_job(id).unwrap();
        let no_destino = arquivos_no_destino(raiz);
        let na_biblioteca = linhas_da_biblioteca(&amb.banco(), id);
        let concluido = estado.state == JobState::Done
            && na_biblioteca == 1
            && no_destino.len() == arquivos.len();
        // A pasta pode ainda esperar a limpeza pendente (antivírus lendo um arquivo novo).
        let descartado = estado.state == JobState::Failed
            && estado.retained.is_empty()
            && na_biblioteca == 0
            && no_destino.is_empty()
            && (!pasta.exists() || app.fila.pending_cleanup() > 0);
        if !(concluido || descartado) {
            incoerentes.push(format!(
                "{id}: estado {:?}, retidos {}, Biblioteca {na_biblioteca}, {} de {} no destino, \
                 pasta {}, pendentes {}, manter {manter:?}, descartar {descartar:?}",
                estado.state,
                estado.retained.len(),
                no_destino.len(),
                arquivos.len(),
                if pasta.exists() { "existe" } else { "sumiu" },
                app.fila.pending_cleanup()
            ));
        }
    }
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
    assert!(
        incoerentes.is_empty(),
        "{} de {rodadas} rodadas terminaram incoerentes:\n{}",
        incoerentes.len(),
        incoerentes.join("\n")
    );
}

// ---------------------------------------------------------------------------------------------
// 3. Pastas do `.boladao-tmp`.
// ---------------------------------------------------------------------------------------------

/// Cancelar com um arquivo travado deixa a pasta do job para a limpeza pendente (30 s). Se o
/// dono tenta de novo antes disso, a pasta volta a ser do job; a limpeza pendente não pode
/// apagar o que a nova execução escreveu.
#[cfg(windows)]
#[test]
fn pasta_pendente_nao_apaga_o_job_que_voltou_para_a_fila() {
    let amb = Ambiente::novo();
    let job = job_salvo(&amb.musica, JobState::Paused, 7);
    let pasta = job_temp_dir(job.id, &amb.musica, true);
    let parts = pasta.join("parts");
    fs::create_dir_all(&parts).unwrap();
    fs::write(parts.join("antigo.f137.mp4.part"), b"parcial antigo").unwrap();
    fs::write(parts.join("antigo.f140.m4a.part"), b"parcial antigo").unwrap();
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);

    let trava = travar(&parts.join("antigo.f140.m4a.part"));
    app.fila.try_cancel_job(job.id).expect("cancelar");
    assert_eq!(
        app.fila.pending_cleanup(),
        1,
        "a pasta travada espera a limpeza"
    );
    app.fila.retry_job(job.id).expect("tentar de novo");
    assert_eq!(app.fila.get_job(job.id).unwrap().state, JobState::Queued);
    // A nova execução começa a escrever na pasta do job.
    fs::write(parts.join("novo.f137.mp4.part"), b"parcial novo").unwrap();
    drop(trava);

    std::thread::sleep(Duration::from_secs(36));
    assert!(
        parts.join("novo.f137.mp4.part").exists(),
        "a limpeza pendente apagou os parciais da nova execução de um job na fila"
    );
}

/// Dois perfis (outra conta do Windows, a versão portátil, a prévia local ou o Windows Sandbox
/// com a mesma pasta) baixam no mesmo destino. A abertura de um perfil não pode apagar a pasta
/// de um job do outro, que ele não tem como conhecer.
#[test]
fn outro_perfil_no_mesmo_destino_nao_perde_o_download_em_andamento() {
    let amb = Ambiente::novo();
    let banco_b = amb.base.join("perfil-b.db");
    let job_b = job_salvo(&amb.musica, JobState::Paused, 8);
    let pasta_b = job_temp_dir(job_b.id, &amb.musica, true);
    fs::create_dir_all(pasta_b.join("parts")).unwrap();
    fs::write(
        pasta_b
            .join("parts")
            .join("Faixa [f1000000008].f251.webm.part"),
        vec![7u8; 256 * 1024],
    )
    .unwrap();
    gravar_jobs(&banco_b, &[job_b.clone()]);
    let perfil_b = abrir_em(&amb, &banco_b, &amb.musica, &amb.video);
    assert_eq!(
        perfil_b.fila.get_job(job_b.id).unwrap().state,
        JobState::Paused
    );

    // O perfil A abre depois, sem jobs, com a mesma pasta de música.
    let banco_a = amb.base.join("perfil-a.db");
    let _perfil_a = abrir_em(&amb, &banco_a, &amb.musica, &amb.video);
    std::thread::sleep(Duration::from_secs(2));
    assert!(
        pasta_b.join("parts").exists(),
        "o perfil A apagou o download pausado do perfil B"
    );
}

/// A reconciliação só apaga pastas com nome de job dentro do `.boladao-tmp`: nada fora do
/// padrão, nenhum arquivo solto, e nunca segue uma junção para fora.
#[cfg(windows)]
#[test]
fn reconciliacao_nao_sai_da_pasta_temporaria() {
    let amb = Ambiente::novo();
    let tmp = amb.musica.join(TMP);
    fs::create_dir_all(&tmp).unwrap();
    let fora = amb.base.join("Documentos do dono");
    fs::create_dir_all(&fora).unwrap();
    fs::write(fora.join("tese.docx"), b"insubstituivel").unwrap();
    let juncao = tmp.join("abcdef12");
    let criada = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&juncao)
        .arg(&fora)
        .output()
        .is_ok_and(|o| o.status.success());
    for nome in [
        "fotos",
        "ABCDEF12",
        "1234567",
        "0123456789abcdef0123456789abcdeg",
    ] {
        fs::create_dir_all(tmp.join(nome)).unwrap();
        fs::write(tmp.join(nome).join("x.part"), b"x").unwrap();
    }
    fs::write(tmp.join("fedcba98"), b"arquivo com nome de job").unwrap();
    let _app = abrir(&amb);
    std::thread::sleep(Duration::from_secs(2));

    assert_eq!(fs::read(fora.join("tese.docx")).unwrap(), b"insubstituivel");
    if criada {
        assert!(fora.exists());
    }
    for nome in [
        "fotos",
        "ABCDEF12",
        "1234567",
        "0123456789abcdef0123456789abcdeg",
    ] {
        assert!(tmp.join(nome).join("x.part").exists(), "{nome}");
    }
    assert!(tmp.join("fedcba98").is_file());
}

// ---------------------------------------------------------------------------------------------
// 4. Comandos concorrentes e falhas injetadas.
// ---------------------------------------------------------------------------------------------

fn pedido(raiz: &Path, n: usize) -> EnqueueRequest {
    let mut spec = DownloadSpec::default();
    spec.output_root = raiz.to_owned();
    serde_json::from_value(json!({
        "url": format!("https://www.youtube.com/watch?v=n{n:010}"),
        "title": format!("Novo {n}"),
        "channel_or_artist": "Canal",
        "thumb_url": null,
        "duration_s": null,
        "estimated_bytes": null,
        "extractor_key": null,
        "spec": spec,
        "high_priority": n % 3 == 0,
        "force_duplicate": false,
        "group_id": null,
        "group_title": null,
        "playlist_index": null
    }))
    .expect("pedido válido")
}

/// Gerador determinístico, para a rodada ser reproduzível.
struct Lcg(u64);
impl Lcg {
    fn proximo(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

/// Seis threads disparam cancelar, tentar de novo, pausar, retomar, remover, reordenar, pausar
/// tudo, retomar tudo, limpar concluídos e enfileirar sobre os mesmos jobs. Nada trava, nenhum
/// comando falha sem falha de disco, e no fim a memória é igual ao banco.
#[test]
fn comandos_concorrentes_mantem_memoria_igual_ao_banco() {
    let amb = Ambiente::novo();
    let estados = [
        JobState::Queued,
        JobState::Paused,
        JobState::Failed,
        JobState::Canceled,
        JobState::Done,
    ];
    let jobs: Vec<Job> = (0..40)
        .map(|n| {
            let job = job_salvo(&amb.musica, estados[n % estados.len()], 200 + n);
            let parts = job_temp_dir(job.id, &amb.musica, true).join("parts");
            fs::create_dir_all(&parts).unwrap();
            fs::write(parts.join("x.part"), b"parcial").unwrap();
            job
        })
        .collect();
    gravar_jobs(&amb.banco(), &jobs);
    let app = abrir(&amb);
    let ids = Arc::new(Mutex::new(jobs.iter().map(|j| j.id).collect::<Vec<Uuid>>()));
    let erros = Arc::new(Mutex::new(Vec::<String>::new()));
    let (fim, terminou) = std::sync::mpsc::channel();
    let fila = app.fila.clone();
    let raiz = amb.musica.clone();
    let (ids_t, erros_t) = (ids.clone(), erros.clone());
    std::thread::spawn(move || {
        std::thread::scope(|s| {
            for t in 0..6u64 {
                let (fila, ids, erros, raiz) = (&fila, &ids_t, &erros_t, &raiz);
                s.spawn(move || {
                    let mut sorte = Lcg(0x5eed_0000 + t);
                    for passo in 0..250usize {
                        let lista = ids.lock().unwrap().clone();
                        let id = lista[sorte.proximo(lista.len())];
                        let r = match sorte.proximo(10) {
                            0 => fila.try_cancel_job(id),
                            1 => fila.retry_job(id),
                            2 => fila.try_pause_job(id),
                            3 => fila.try_resume_job(id),
                            4 => fila.remove_jobs(&[id]),
                            5 => {
                                let mut ordem = fila
                                    .snapshot()
                                    .into_iter()
                                    .map(|j| j.id)
                                    .collect::<Vec<_>>();
                                ordem.reverse();
                                fila.reorder_jobs(&ordem)
                            }
                            6 => fila.pause_all(),
                            7 => fila.resume_all(),
                            8 => fila.clear_completed(),
                            _ => {
                                let n = (t as usize) * 1000 + passo;
                                fila.enqueue_single(pedido(raiz, n)).map(|r| {
                                    if let boladao_lib::queue::EnqueueOutcome::Enqueued { jobs } = r
                                    {
                                        ids.lock().unwrap().extend(jobs.iter().map(|j| j.id));
                                    }
                                })
                            }
                        };
                        if let Err(e) = r {
                            erros.lock().unwrap().push(e);
                        }
                    }
                });
            }
        });
        let _ = fim.send(());
    });
    assert!(
        terminou.recv_timeout(Duration::from_secs(120)).is_ok(),
        "os comandos concorrentes não terminaram em 2 min: possível impasse de travas"
    );
    assert!(
        erros.lock().unwrap().is_empty(),
        "comandos falharam sem falha de disco: {:?}",
        erros.lock().unwrap()
    );
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
    // Nenhum job removido deixa a pasta para trás; nenhum job cancelado também.
    let vivos: BTreeMap<Uuid, JobState> = app
        .fila
        .snapshot()
        .into_iter()
        .map(|j| (j.id, j.state))
        .collect();
    assert_eq!(app.fila.pending_cleanup(), 0);
    for job in &jobs {
        let pasta = job_temp_dir(job.id, &amb.musica, true);
        let deve_sumir = match vivos.get(&job.id) {
            None => true,
            Some(estado) => !estado.keeps_partial_files(),
        };
        if deve_sumir {
            assert!(
                !pasta.exists(),
                "pasta de {} ficou ({:?})",
                job.id,
                vivos.get(&job.id)
            );
        }
    }
}

/// Gatilhos fazem a gravação falhar em um job específico. Cada comando informa a falha e a
/// memória continua igual ao banco (nenhum meio-estado em lote).
#[test]
fn falhas_injetadas_mantem_memoria_igual_ao_banco() {
    let amb = Ambiente::novo();
    let jobs: Vec<Job> = [
        JobState::Queued,
        JobState::Queued,
        JobState::Failed,
        JobState::Done,
        JobState::Canceled,
        JobState::Paused,
    ]
    .iter()
    .enumerate()
    .map(|(n, e)| job_salvo(&amb.musica, *e, 300 + n))
    .collect();
    gravar_jobs(&amb.banco(), &jobs);
    let app = abrir(&amb);
    let lado = lateral(&amb.banco());
    let (a, b, falho, feito, cancelado, pausado) = (
        jobs[0].id, jobs[1].id, jobs[2].id, jobs[3].id, jobs[4].id, jobs[5].id,
    );

    // Remover dois, com o segundo recusado pelo banco: nenhum dos dois sai.
    lado.execute_batch(&format!(
        "CREATE TRIGGER f10_del BEFORE DELETE ON queue_jobs WHEN old.id = '{b}'
         BEGIN SELECT RAISE(FAIL, 'f10'); END;"
    ))
    .unwrap();
    assert!(app.fila.remove_jobs(&[a, b]).is_err());
    assert!(app.fila.get_job(a).is_some() && app.fila.get_job(b).is_some());
    conferir_memoria_igual_ao_banco(&app, &amb.banco());

    // Limpar concluídos com o concluído recusado: o cancelado também fica (uma transação).
    lado.execute_batch(&format!(
        "DROP TRIGGER f10_del;
         CREATE TRIGGER f10_del BEFORE DELETE ON queue_jobs WHEN old.id = '{feito}'
         BEGIN SELECT RAISE(FAIL, 'f10'); END;"
    ))
    .unwrap();
    assert!(app.fila.clear_completed().is_err());
    assert!(app.fila.get_job(cancelado).is_some());
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
    lado.execute_batch("DROP TRIGGER f10_del").unwrap();

    // Gravações de um job recusadas: pausar, retomar, tentar de novo, cancelar e reordenar
    // falham e a memória fica como estava.
    lado.execute_batch(&format!(
        "CREATE TRIGGER f10_ins BEFORE INSERT ON queue_jobs WHEN new.id IN ('{a}', '{falho}', '{pausado}')
         BEGIN SELECT RAISE(FAIL, 'f10'); END;"
    ))
    .unwrap();
    assert!(app.fila.try_pause_job(a).is_err());
    assert_eq!(app.fila.get_job(a).unwrap().state, JobState::Queued);
    assert!(app.fila.retry_job(falho).is_err());
    assert_eq!(app.fila.get_job(falho).unwrap().state, JobState::Failed);
    assert!(app.fila.try_resume_job(pausado).is_err());
    assert!(app.fila.try_cancel_job(a).is_err());
    assert_eq!(app.fila.get_job(a).unwrap().state, JobState::Queued);
    let antes: Vec<(Uuid, i32)> = app
        .fila
        .snapshot()
        .iter()
        .map(|j| (j.id, j.priority))
        .collect();
    let mut ordem: Vec<Uuid> = antes.iter().map(|(id, _)| *id).collect();
    ordem.reverse();
    assert!(app.fila.reorder_jobs(&ordem).is_err());
    let depois: Vec<(Uuid, i32)> = app
        .fila
        .snapshot()
        .iter()
        .map(|j| (j.id, j.priority))
        .collect();
    assert_eq!(antes, depois, "reordenar recusado não muda a memória");
    // Pausar tudo tenta todos e informa a primeira falha; os outros pausam.
    assert!(app.fila.pause_all().is_err());
    assert_eq!(app.fila.get_job(b).unwrap().state, JobState::Paused);
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
    lado.execute_batch("DROP TRIGGER f10_ins").unwrap();
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
}

/// Enfileirar por várias threads ao mesmo tempo, com o mesmo link: um job só (a reserva
/// `RESERVE` serializa a verificação de duplicado e a gravação).
#[test]
fn enfileirar_o_mesmo_link_em_paralelo_cria_um_job() {
    let amb = Ambiente::novo();
    let app = abrir(&amb);
    let barreira = Barrier::new(8);
    let resultados: Vec<_> = std::thread::scope(|s| {
        let tarefas: Vec<_> = (0..8)
            .map(|_| {
                s.spawn(|| {
                    barreira.wait();
                    app.fila.enqueue_single(pedido(&amb.musica, 42))
                })
            })
            .collect();
        tarefas.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let novos = resultados
        .iter()
        .filter(|r| matches!(r, Ok(boladao_lib::queue::EnqueueOutcome::Enqueued { .. })))
        .count();
    assert_eq!(novos, 1, "{resultados:?}");
    assert_eq!(app.fila.snapshot().len(), 1);
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
}

// ---------------------------------------------------------------------------------------------
// 5. "Manter os dois" e destino somente leitura.
// ---------------------------------------------------------------------------------------------

/// Doze publicações com o mesmo nome, ao mesmo tempo, na mesma pasta: doze nomes diferentes e
/// cada destino com o conteúdo da sua origem (nada sobrescrito).
#[test]
fn manter_os_dois_concorrente_nunca_sobrescreve() {
    let amb = Ambiente::novo();
    let destino = amb.video.join("Oficina");
    fs::create_dir_all(&destino).unwrap();
    fs::write(destino.join("Corte.mp4"), b"arquivo do dono").unwrap();
    let origens: Vec<PathBuf> = (0..12)
        .map(|i| {
            let p = amb.base.join(format!("render-{i}.mp4"));
            fs::write(&p, format!("render {i}")).unwrap();
            p
        })
        .collect();
    let barreira = Barrier::new(origens.len());
    let destinos: Vec<PathBuf> = std::thread::scope(|s| {
        let tarefas: Vec<_> = origens
            .iter()
            .map(|origem| {
                let (barreira, destino) = (&barreira, &destino);
                s.spawn(move || {
                    barreira.wait();
                    boladao_lib::studio::publish(origem, destino, "Corte", "mp4").expect("publica")
                })
            })
            .collect();
        tarefas.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let unicos: BTreeSet<&PathBuf> = destinos.iter().collect();
    assert_eq!(unicos.len(), destinos.len(), "dois renders no mesmo nome");
    assert_eq!(
        fs::read(destino.join("Corte.mp4")).unwrap(),
        b"arquivo do dono"
    );
    for (origem, alvo) in origens.iter().zip(&destinos) {
        assert_eq!(fs::read(origem).unwrap(), fs::read(alvo).unwrap());
    }
}

/// Itens de playlist chegam com o endereço da capa no site, e a tela só mostra o que o app guarda.
/// A capa que já está no cache passa a valer no job (memória e banco) sem a rede; a que não vem
/// deixa o job como estava; um item já encerrado não é tocado.
#[test]
fn capas_de_playlist_passam_para_o_cache_local() {
    use sha2::{Digest, Sha256};
    let amb = Ambiente::novo();
    // A porta 9 do próprio computador recusa na hora: nada sai para a internet.
    let capa = |n: usize| format!("http://127.0.0.1:9/capa-{n}.jpg");
    let jobs: Vec<Job> = (0..3)
        .map(|n| {
            let estado = [JobState::Paused, JobState::Paused, JobState::Canceled][n];
            let mut job = job_salvo(&amb.video, estado, n);
            job.thumb_url = Some(capa(n));
            job
        })
        .collect();
    let arquivo = |n: usize| format!("{}.img", hex::encode(Sha256::digest(capa(n))));
    for n in [0, 2] {
        fs::write(
            boladao_lib::probe::thumbs_cache_dir().join(arquivo(n)),
            b"capa",
        )
        .unwrap();
    }
    gravar_jobs(&amb.banco(), &jobs);
    let app = abrir(&amb);

    let da_fila = |n: usize| app.fila.get_job(jobs[n].id).unwrap().thumb_url;
    let _dentro = app.rt.enter();
    app.fila.cache_covers(&app.fila.snapshot());
    let local = boladao_lib::paths::local_media_url("thumb", &arquivo(0));
    assert!(esperar(Duration::from_secs(30), || da_fila(0).as_ref()
        == Some(&local)));
    assert_eq!(da_fila(1), Some(capa(1)));
    assert_eq!(da_fila(2), Some(capa(2)));
    conferir_memoria_igual_ao_banco(&app, &amb.banco());
}

/// Aberto como administrador pelo Git Bash (é o caso do CI), o processo já nasce com o privilégio
/// de restaurar arquivos ligado, e ele move para dentro de uma pasta que nega a criação. Num app
/// aberto por uma pessoa ele vem desligado, e o teste fica igual.
#[cfg(windows)]
fn desligar_privilegio_de_restauracao() {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, SE_RESTORE_NAME, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = std::ptr::null_mut();
        assert_ne!(
            OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES, &mut token),
            0
        );
        let mut desligado: TOKEN_PRIVILEGES = std::mem::zeroed();
        desligado.PrivilegeCount = 1;
        let luid = &mut desligado.Privileges[0].Luid;
        assert_ne!(
            LookupPrivilegeValueW(std::ptr::null(), SE_RESTORE_NAME, luid),
            0
        );
        let nada = std::ptr::null_mut();
        let feito = AdjustTokenPrivileges(token, 0, &desligado, 0, nada, std::ptr::null_mut());
        CloseHandle(token);
        assert_ne!(feito, 0);
    }
}

/// Pasta de destino sem permissão de criar arquivos (ACL negando "criar arquivos" e "criar
/// pastas" só na pasta, como um compartilhamento somente leitura): "Manter original" falha, o
/// job e a cópia retida ficam intactos; com a permissão de volta, conclui uma vez só.
#[cfg(windows)]
#[test]
fn manter_original_em_pasta_somente_leitura_falha_sem_perder_nada() {
    let amb = Ambiente::novo();
    desligar_privilegio_de_restauracao();
    let raiz = amb.video.join("Protegida");
    let (job, pasta) = job_retido(&raiz, 9, &[("Doc.mp4", b"doc"), ("Doc.pt.srt", b"pt")]);
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);

    struct Acl(PathBuf);
    impl Drop for Acl {
        fn drop(&mut self) {
            let _ = std::process::Command::new("icacls")
                .arg(&self.0)
                .args(["/remove:d", "*S-1-1-0"])
                .output();
        }
    }
    let negada = std::process::Command::new("icacls")
        .arg(&raiz)
        .args(["/deny", "*S-1-1-0:(WD,AD)"])
        .output()
        .expect("icacls");
    assert!(negada.status.success(), "icacls: {negada:?}");
    let acl = Acl(raiz.clone());
    assert!(
        fs::write(raiz.join("sonda.txt"), b"x").is_err(),
        "a ACL de teste não bloqueou a criação"
    );
    let sonda = amb.base.join("sonda.txt");
    fs::write(&sonda, b"x").unwrap();
    assert!(
        fs::rename(&sonda, raiz.join("sonda.txt")).is_err(),
        "a ACL de teste não bloqueou a mudança de pasta"
    );

    let falhou = app.rt.block_on(app.fila.keep_original(job.id));
    assert!(falhou.is_err());
    let j = app.fila.get_job(job.id).unwrap();
    assert_eq!((j.state, j.retained.len()), (JobState::Failed, 2));
    assert!(pasta.join("out").join("Doc.mp4").is_file());
    assert_eq!(linhas_da_biblioteca(&amb.banco(), job.id), 0);
    conferir_memoria_igual_ao_banco(&app, &amb.banco());

    drop(acl);
    app.rt
        .block_on(app.fila.keep_original(job.id))
        .expect("conclui com a permissão de volta");
    assert_eq!(
        arquivos_no_destino(&raiz),
        BTreeSet::from(["Doc.mp4".to_owned(), "Doc.pt.srt".to_owned()])
    );
}

/// O destino já tem um arquivo com o nome, aberto sem compartilhamento por outro programa:
/// "Manter original" publica no próximo número e nunca falha nem toca no arquivo travado.
#[cfg(windows)]
#[test]
fn manter_original_com_nome_ocupado_por_arquivo_travado() {
    let amb = Ambiente::novo();
    let (job, _) = job_retido(&amb.video, 10, &[("Aberto.mp4", b"meu")]);
    fs::write(amb.video.join("Aberto.mp4"), b"alheio e aberto").unwrap();
    gravar_jobs(&amb.banco(), &[job.clone()]);
    let app = abrir(&amb);
    let trava = travar(&amb.video.join("Aberto.mp4"));
    app.rt
        .block_on(app.fila.keep_original(job.id))
        .expect("publica no próximo nome");
    drop(trava);
    assert_eq!(
        fs::read(amb.video.join("Aberto.mp4")).unwrap(),
        b"alheio e aberto"
    );
    assert_eq!(
        app.fila.get_job(job.id).unwrap().outputs.first(),
        Some(&amb.video.join("Aberto (2).mp4"))
    );
}

// ---------------------------------------------------------------------------------------------
// 6. Acompanhamentos.
// ---------------------------------------------------------------------------------------------

fn criar_acompanhamento(fila: &QueueManager, id: &str) {
    fila.patch_follow(
        id,
        Some(json!({
            "id": id,
            "url": format!("https://www.youtube.com/@{id}"),
            "paused": true,
            "automatic": false,
            "seen": [],
            "pending": []
        })),
        None,
    )
    .expect("acompanhamento criado");
}

fn pagina(fila: &QueueManager, id: &str, cursor: &str, itens: &[&str]) -> Result<usize, String> {
    let antes = fila.scan_source(id)?.ok_or("sumiu")?;
    let mut linha = antes.clone();
    linha["cursor"] = json!(cursor);
    linha["seen"] = json!(itens);
    linha["pending"] = json!(itens
        .iter()
        .map(|i| json!({"id": i, "title": format!("Item {i}")}))
        .collect::<Vec<_>>());
    fila.append_page(id, &antes, &mut linha)
}

fn versao(fila: &QueueManager, id: &str) -> String {
    fila.follow_summaries()
        .unwrap()
        .into_iter()
        .find(|s| s["id"] == id)
        .and_then(|s| s["reviewVersion"].as_str().map(str::to_owned))
        .expect("versão da revisão")
}

/// A02: o dono aprova a revisão que viu (A e B) enquanto a varredura traz C. Toda aprovação aceita
/// devolve exatamente o que o dono viu; depois de C, a versão antiga é recusada.
#[test]
fn aprovar_a_enquanto_c_chega() {
    let amb = Ambiente::novo();
    let app = abrir(&amb);
    let fila: &QueueManager = &app.fila;
    criar_acompanhamento(fila, "f10canal");
    assert_eq!(pagina(fila, "f10canal", "p1", &["a", "b"]).unwrap(), 2);
    let vista = versao(fila, "f10canal");

    let barreira = Barrier::new(2);
    let (aceitas, recusadas) = std::thread::scope(|s| {
        s.spawn(|| {
            barreira.wait();
            std::thread::sleep(Duration::from_millis(5));
            assert_eq!(pagina(fila, "f10canal", "p2", &["c"]).unwrap(), 1);
        });
        let aprovar = s.spawn(|| {
            barreira.wait();
            let (mut aceitas, mut recusadas) = (0, 0);
            for _ in 0..400 {
                match fila.confirmed_review("f10canal", Some(&vista)) {
                    Ok(linha) => {
                        let ids: Vec<&str> = linha["pending"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .filter_map(|p| p["id"].as_str())
                            .collect();
                        assert_eq!(ids, ["a", "b"], "a aprovação trouxe o que o dono não viu");
                        aceitas += 1;
                    }
                    Err(e) => {
                        assert_eq!(e, "review_changed");
                        recusadas += 1;
                    }
                }
            }
            (aceitas, recusadas)
        });
        aprovar.join().unwrap()
    });
    assert!(aceitas + recusadas == 400);
    assert_eq!(
        app.fila
            .confirmed_review("f10canal", Some(&vista))
            .unwrap_err(),
        "review_changed"
    );
}

/// Duas varreduras do mesmo acompanhamento (automática e "Verificar agora") partem do mesmo
/// `antes`: uma grava, a outra recebe "changed" e nada se mistura.
#[test]
fn duas_varreduras_com_o_mesmo_antes() {
    let amb = Ambiente::novo();
    let app = abrir(&amb);
    criar_acompanhamento(&app.fila, "f10dupla");
    let antes = app.fila.scan_source("f10dupla").unwrap().unwrap();
    let barreira = Barrier::new(2);
    let resultados: Vec<Result<usize, String>> = std::thread::scope(|s| {
        let tarefas: Vec<_> = [("c1", "x1"), ("c2", "x2")]
            .into_iter()
            .map(|(cursor, item)| {
                let (antes, barreira, fila) = (&antes, &barreira, &app.fila);
                s.spawn(move || {
                    let mut linha = antes.clone();
                    linha["cursor"] = json!(cursor);
                    linha["seen"] = json!([item]);
                    linha["pending"] = json!([{"id": item, "title": item}]);
                    barreira.wait();
                    fila.append_page("f10dupla", antes, &mut linha)
                })
            })
            .collect();
        tarefas.into_iter().map(|t| t.join().unwrap()).collect()
    });
    let gravadas = resultados.iter().filter(|r| r.is_ok()).count();
    assert_eq!(gravadas, 1, "{resultados:?}");
    assert!(resultados
        .iter()
        .any(|r| r.as_ref().is_err_and(|e| e == "changed")));
    let linha = app.fila.follow_row("f10dupla").unwrap().unwrap();
    assert_eq!(linha["seen"].as_array().unwrap().len(), 1);
}

/// Duas edições do mesmo acompanhamento com o mesmo `expected`: uma grava, a outra "changed".
#[test]
fn edicoes_concorrentes_do_acompanhamento() {
    let amb = Ambiente::novo();
    let app = abrir(&amb);
    criar_acompanhamento(&app.fila, "f10edita");
    let atual = app.fila.follow_row("f10edita").unwrap().unwrap();
    let barreira = Barrier::new(2);
    let resultados: Vec<Result<(), String>> = std::thread::scope(|s| {
        let tarefas: Vec<_> = [1, 2]
            .into_iter()
            .map(|n| {
                let (atual, barreira, fila) = (&atual, &barreira, &app.fila);
                s.spawn(move || {
                    barreira.wait();
                    fila.patch_follow("f10edita", Some(json!({"min": n})), Some(atual))
                })
            })
            .collect();
        tarefas.into_iter().map(|t| t.join().unwrap()).collect()
    });
    assert_eq!(
        resultados.iter().filter(|r| r.is_ok()).count(),
        1,
        "{resultados:?}"
    );
}
