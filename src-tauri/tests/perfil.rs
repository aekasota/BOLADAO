//! Perfil e abertura (F9):
//!
//! - migração de um perfil 1.3.0 sintético, `fixtures/perfil-1.3.0/perfil.json`, escrito pelo
//!   esquema da tag `v1.3.0` sem rodar a 1.3.0;
//! - limpeza do `.boladao-tmp` na abertura, ao cancelar, ao remover e ao limpar concluídos;
//! - abertura com o banco corrompido ou somente leitura;
//! - pausar, retomar, cancelar e remover informam quando não conseguem gravar;
//! - versão anterior e cópia do perfil antes de migrar, sobre o perfil 1.3.0;
//! - acompanhamentos (URL validada, histórico que termina quando o job sai) e
//!   Biblioteca (entrada da 1.3.0 apagada com o arquivo, busca curta sem acento).
//!
//! Segurança: todo teste começa em `Ambiente::novo`, que aponta APPDATA, LOCALAPPDATA, HOME,
//! USERPROFILE e as pastas XDG para uma pasta temporária e confere `app_config_dir()` antes de
//! abrir qualquer coisa. As variáveis valem para o processo inteiro, por isso os testes deste
//! arquivo rodam um por vez. O perfil oficial nunca é lido nem alterado.
//!
//! `abrir` é o único ponto que depende da assinatura de `QueueManager::open_at` e
//! `LibraryStore::open_degradable` (o banco é passado por caminho; nada usa AppHandle). Se a
//! abertura mudar de forma, ajuste só ali.

use boladao_lib::bins::BinManager;
use boladao_lib::gamemode::GameModeMonitor;
use boladao_lib::ipc::startup::{backup_profile, detect_versions, record_version, StoreHealth};
use boladao_lib::library::{LibraryQuery, LibraryStore};
use boladao_lib::limiter::BandwidthLimiter;
use boladao_lib::paths::{app_config_dir, app_local_dir};
use boladao_lib::queue::{unreadable_count, QueueManager};
use boladao_lib::settings::{load_or_init_settings, AppSettings};
use parking_lot::RwLock;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use uuid::Uuid;

const PERFIL_1_3_0: &str = include_str!("fixtures/perfil-1.3.0/perfil.json");
const TMP: &str = ".boladao-tmp";

const CONCLUIDO: &str = "a1000000-0000-4000-8000-000000000001";
const PAUSADO: &str = "b2000000-0000-4000-8000-000000000002";
const BAIXANDO: &str = "c3000000-0000-4000-8000-000000000003";
const FALHOU: &str = "d4000000-0000-4000-8000-000000000004";
const CANCELADO: &str = "e5000000-0000-4000-8000-000000000005";
const FAIXA_1: &str = "f6000000-0000-4000-8000-000000000006";
const FAIXA_2: &str = "f7000000-0000-4000-8000-000000000007";
/// Job privado da 2.0.0 (`<id>/out` e `<id>/parts`), acrescentado ao perfil só nos testes de
/// cancelamento: a 1.3.0 não tinha esse formato.
const PRIVADO: &str = "a9000000-0000-4000-8000-000000000009";
const ENTRADA_AUDIO: &str = "11000000-0000-4000-8000-000000000011";
const ENTRADA_VIDEO: &str = "22000000-0000-4000-8000-000000000022";

static UM_POR_VEZ: Mutex<()> = Mutex::new(());
static SEQUENCIA: AtomicU64 = AtomicU64::new(0);

/// Pasta temporária com nome sem letras sorteadas: dentro de `target/tmp` (CARGO_TARGET_TMPDIR, e
/// não no TEMP do sistema, que no macOS tem letras aleatórias) e com sufixo só de dígitos. Assim as
/// buscas curtas dos testes não acham a agulha no caminho por acaso.
fn pasta_temporaria() -> tempfile::TempDir {
    let agora = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    tempfile::Builder::new()
        .prefix(&format!(
            "boladao-perfil-{}-{}-{}",
            std::process::id(),
            agora,
            SEQUENCIA.fetch_add(1, Ordering::Relaxed)
        ))
        .rand_bytes(0)
        .tempdir_in(env!("CARGO_TARGET_TMPDIR"))
        .expect("pasta temporária")
}

struct Ambiente {
    /// Pasta temporária de todo o teste: perfil, destinos e casa.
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
        let raiz = pasta_temporaria();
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
        // Os destinos padrão vêm de SHGetKnownFolderPath (as pastas reais de Música e Vídeos), que
        // não seguem as variáveis acima. Os ajustes do perfil de teste já nascem apontando para
        // a pasta temporária; o fixture da 1.3.0 regrava os mesmos caminhos.
        fs::write(
            perfil.join("settings.json"),
            serde_json::to_vec_pretty(&json!({"music_root": musica, "video_root": video}))
                .expect("ajustes de teste"),
        )
        .expect("settings.json de teste");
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

    /// Pasta temporária de um job da 1.3.0 (`<raiz>/.boladao-tmp/<8 primeiros do id>`).
    fn pasta_do_job(&self, raiz: &Path, id: &str) -> PathBuf {
        raiz.join(TMP).join(&id[..8])
    }
}

struct App {
    fila: Arc<QueueManager>,
    biblioteca: Arc<LibraryStore>,
    ajustes: Arc<RwLock<AppSettings>>,
    saude_fila: StoreHealth,
    saude_biblioteca: StoreHealth,
    // Por último: derrubar o runtime encerra o agendador antes de a pasta temporária sumir.
    _rt: tokio::runtime::Runtime,
}

/// Abre o perfil como `lib.rs::run` abre: ajustes, Biblioteca e Fila, sem motores prontos (o
/// agendador fica esperando e nenhum download começa).
fn abrir(amb: &Ambiente) -> Result<App, String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let ajustes = Arc::new(RwLock::new(load_or_init_settings()));
    {
        // Falha cedo se algum destino escapar da pasta de teste (a limpeza do .boladao-tmp e a
        // reconciliação mexem nessas pastas).
        let cfg = ajustes.read();
        for (nome, pasta) in [
            ("music_root", &cfg.music_root),
            ("video_root", &cfg.video_root),
        ] {
            assert!(
                pasta.starts_with(&amb.base),
                "{nome} fora da pasta de teste: {}",
                pasta.display()
            );
        }
    }
    let (biblioteca, saude_biblioteca) = LibraryStore::open_degradable(&amb.banco())?;
    let biblioteca = Arc::new(biblioteca);
    let cfg = ajustes.read().clone();
    let (fila, saude_fila) = rt.block_on(async {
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
            ajustes.clone(),
        )
    })?;
    Ok(App {
        fila,
        biblioteca,
        ajustes,
        saude_fila,
        saude_biblioteca,
        _rt: rt,
    })
}

fn abrir_ou_falhar(amb: &Ambiente) -> App {
    match abrir(amb) {
        Ok(app) => {
            assert_eq!(
                (app.saude_fila, app.saude_biblioteca),
                (StoreHealth::Ok, StoreHealth::Ok),
                "o perfil normal abre gravando"
            );
            app
        }
        Err(e) => panic!("a abertura falhou: {e}"),
    }
}

/// Troca `{music}` e `{video}` pelas pastas de teste e herda as receitas marcadas com `$base`.
fn expandir(valor: &mut Value, musica: &Path, video: &Path, receitas: &Value) {
    if let Some(base) = valor.as_object_mut().and_then(|o| o.remove("$base")) {
        let nome = base.as_str().unwrap_or_default();
        let mut herdado = receitas
            .get(nome)
            .cloned()
            .unwrap_or_else(|| panic!("receita base {nome} ausente"));
        if let (Some(destino), Some(trocas)) = (herdado.as_object_mut(), valor.as_object()) {
            for (chave, novo) in trocas {
                destino.insert(chave.clone(), novo.clone());
            }
        }
        *valor = herdado;
    }
    match valor {
        Value::String(texto) => {
            let (raiz, resto) = if let Some(resto) = texto.strip_prefix("{music}") {
                (musica, resto)
            } else if let Some(resto) = texto.strip_prefix("{video}") {
                (video, resto)
            } else {
                return;
            };
            let caminho = resto
                .split('/')
                .filter(|parte| !parte.is_empty())
                .fold(raiz.to_path_buf(), |c, parte| c.join(parte));
            *texto = caminho.to_string_lossy().into_owned();
        }
        Value::Array(itens) => {
            for item in itens {
                expandir(item, musica, video, receitas);
            }
        }
        Value::Object(campos) => {
            for item in campos.values_mut() {
                expandir(item, musica, video, receitas);
            }
        }
        _ => {}
    }
}

fn texto<'a>(valor: &'a Value, campo: &str) -> &'a str {
    valor[campo]
        .as_str()
        .unwrap_or_else(|| panic!("{campo} sem texto em {valor}"))
}

fn instante(valor: &Value) -> chrono::DateTime<chrono::FixedOffset> {
    chrono::DateTime::parse_from_rfc3339(texto(valor, "created_at")).expect("data RFC 3339")
}

fn escrever(caminho: &Path, bytes: &[u8]) {
    if let Some(pai) = caminho.parent() {
        fs::create_dir_all(pai).expect("pasta do arquivo");
    }
    fs::write(caminho, bytes).expect("arquivo de teste");
}

/// Escreve o perfil 1.3.0 como a 1.3.0 deixaria: `settings.json`, `boladao.db` em WAL com as
/// duas tabelas dela, os arquivos baixados e as pastas `.boladao-tmp`. `ajuste` mexe no perfil
/// antes de expandir os caminhos. Devolve o perfil expandido.
fn gravar_perfil_1_3_0(amb: &Ambiente, ajuste: impl FnOnce(&mut Value)) -> Value {
    let mut perfil: Value = serde_json::from_str(PERFIL_1_3_0).expect("perfil.json válido");
    ajuste(&mut perfil);
    let receitas = perfil["specs"].clone();
    for chave in [
        "settings",
        "jobs",
        "library",
        "arquivos",
        "temporarios_orfaos",
        "temporarios_fora_do_padrao",
    ] {
        expandir(&mut perfil[chave], &amb.musica, &amb.video, &receitas);
    }

    fs::write(
        amb.perfil.join("settings.json"),
        serde_json::to_vec_pretty(&perfil["settings"]).expect("settings"),
    )
    .expect("settings.json");

    let db = Connection::open(amb.banco()).expect("boladao.db");
    for sql in perfil["ddl"].as_array().expect("ddl") {
        db.execute_batch(sql.as_str().expect("sql"))
            .expect("esquema da 1.3.0");
    }
    for job in perfil["jobs"].as_array().expect("jobs") {
        let p = &job["payload"];
        db.execute(
            "INSERT INTO queue_jobs (id, priority, created_at_ts, state, payload_json) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                texto(p, "id"),
                p["priority"].as_i64().expect("priority"),
                instante(p).timestamp_millis(),
                texto(p, "state"),
                p.to_string()
            ],
        )
        .expect("job da 1.3.0");
    }
    for e in perfil["library"].as_array().expect("library") {
        // Mesma busca que a 1.3.0 gravava em `insert_or_update`; a data vai em segundos.
        let busca = format!(
            "{} {} {} {}",
            texto(e, "title").to_lowercase(),
            texto(e, "channel_or_artist").to_lowercase(),
            texto(e, "platform_name").to_lowercase(),
            texto(e, "format_badge").to_lowercase()
        );
        db.execute(
            "INSERT INTO library_items (id, created_at_ts, dedup_key, platform_id, mode, search_blob, payload_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                texto(e, "id"),
                instante(e).timestamp(),
                texto(e, "dedup_key"),
                texto(e, "platform_id"),
                texto(e, "mode"),
                busca,
                e.to_string()
            ],
        )
        .expect("entrada da 1.3.0");
    }
    db.close().map_err(|(_, e)| e).expect("fechar boladao.db");

    for arquivo in perfil["arquivos"].as_array().expect("arquivos") {
        let tamanho = arquivo["bytes"].as_u64().expect("bytes") as usize;
        let conteudo: Vec<u8> = (0..tamanho).map(|i| (i % 251) as u8).collect();
        escrever(Path::new(texto(arquivo, "caminho")), &conteudo);
    }
    for job in perfil["jobs"].as_array().expect("jobs") {
        let raiz = PathBuf::from(texto(&job["payload"]["spec"], "output_root"));
        for rel in job["temporarios"].as_array().expect("temporarios") {
            escrever(
                &raiz.join(TMP).join(rel.as_str().expect("caminho")),
                b"parcial",
            );
        }
    }
    for chave in ["temporarios_orfaos", "temporarios_fora_do_padrao"] {
        for caminho in perfil[chave].as_array().expect(chave) {
            escrever(Path::new(caminho.as_str().expect("caminho")), b"sobra");
        }
    }
    perfil
}

fn com_job_privado(perfil: &mut Value) {
    let mut job = perfil["jobs"]
        .as_array()
        .and_then(|jobs| jobs.iter().find(|j| j["payload"]["id"] == PAUSADO))
        .cloned()
        .expect("job pausado no perfil");
    job["payload"]["id"] = json!(PRIVADO);
    job["payload"]["private_work"] = json!(true);
    job["payload"]["title"] = json!("Privado pausado");
    job["payload"]["dedup_key"] = json!("youtube:qa200000009:video:compatible:1080");
    let id = Uuid::parse_str(PRIVADO).expect("uuid").simple().to_string();
    job["temporarios"] = json!([
        format!("{id}/parts/Privado [qa200000009].f137.mp4.part"),
        format!("{id}/out/Privado [qa200000009].mp4"),
    ]);
    perfil["jobs"].as_array_mut().expect("jobs").push(job);
}

fn job(app: &App, id: &str) -> Value {
    let job = app
        .fila
        .get_job(Uuid::parse_str(id).expect("uuid"))
        .unwrap_or_else(|| panic!("o job {id} sumiu da fila"));
    serde_json::to_value(job).expect("job")
}

fn existe(caminho: &Path) -> bool {
    fs::symlink_metadata(caminho).is_ok()
}

fn esperar(condicao: impl Fn() -> bool, prazo: Duration) -> bool {
    let fim = Instant::now() + prazo;
    loop {
        if condicao() {
            return true;
        }
        if Instant::now() > fim {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A reconciliação do `.boladao-tmp` roda fora da thread principal logo depois da abertura.
/// Espera as pastas órfãs do perfil sumirem (até 30 s): só então faz sentido conferir o que
/// precisa ficar. Devolve se elas sumiram.
fn esperar_reconciliacao(amb: &Ambiente) -> bool {
    // A pasta de 8 dígitos (formato da 1.3.0) é sempre deste perfil, então sempre sai.
    let orfa = amb.musica.join(TMP).join("0badc0de");
    esperar(|| !existe(&orfa), Duration::from_secs(30))
}

const PRIVADA_ORFA: &str = "0123456789abcdef0123456789abcdef";

/// Marca uma pasta de job privado (32 dígitos) como de um perfil (arquivo `.perfil`).
fn marcar_dono(pasta: &Path, perfil: &Path) {
    escrever(
        &pasta.join(boladao_lib::paths::OWNER_FILE),
        boladao_lib::paths::profile_tag_for(perfil).as_bytes(),
    );
}

#[test]
fn migracao_1_3_0_preserva_fila_biblioteca_e_ajustes() {
    let amb = Ambiente::novo();
    let perfil = gravar_perfil_1_3_0(&amb, |_| {});
    let app = abrir_ou_falhar(&amb);

    let ajustes = serde_json::to_value(&*app.ajustes.read()).expect("ajustes");
    let antes = &perfil["settings"];
    for campo in [
        "theme",
        "language",
        "music_root",
        "video_root",
        "collision_policy",
        "global_concurrency",
        "bandwidth_profile",
        "custom_limit_bps",
        "speed_unit",
        "game_mode_override",
        "game_exe_list",
        "reduce_motion",
        "shader_stripe_density",
        "recent_folders",
        "favorite_folders",
    ] {
        assert_eq!(ajustes[campo], antes[campo], "ajuste {campo} da 1.3.0");
    }
    let receitas = ajustes["custom_presets"].as_array().expect("receitas");
    assert!(
        receitas
            .iter()
            .any(|r| r["id"] == "qa-receita-1-3-0" && r["name"] == "Receita da 1.3.0"),
        "a receita pessoal da 1.3.0 sumiu: {receitas:?}"
    );
    assert_eq!(
        ajustes["last_spec_by_platform"]["youtube"]["max_height"], 720,
        "a última receita por plataforma sumiu"
    );

    assert_eq!(unreadable_count(), 0, "linha da fila da 1.3.0 ilegível");
    assert_eq!(app.fila.snapshot().len(), 7, "a fila da 1.3.0 tem 7 jobs");
    for (id, estado) in [
        (CONCLUIDO, "done"),
        (PAUSADO, "paused"),
        (BAIXANDO, "queued"),
        (FALHOU, "failed"),
        (CANCELADO, "canceled"),
        (FAIXA_1, "queued"),
        (FAIXA_2, "queued"),
    ] {
        assert_eq!(job(&app, id)["state"], estado, "estado do job {id}");
    }
    let concluido = job(&app, CONCLUIDO);
    assert_eq!(
        concluido["outputs"][0], perfil["jobs"][0]["payload"]["outputs"][0],
        "o arquivo do job concluído"
    );
    let falhou = job(&app, FALHOU);
    assert_eq!(falhou["error"]["code"], "bot_check");
    assert_eq!(
        falhou["error"]["action"],
        json!({"type": "login", "payload": {"platform": "youtube"}})
    );
    let faixa = job(&app, FAIXA_2);
    assert_eq!(faixa["group_id"], "90000000-0000-4000-8000-000000000090");
    assert_eq!(faixa["playlist_index"], 2);
    assert_eq!(faixa["spec"]["playlist_numbering"], true);

    let todas = app
        .biblioteca
        .query(&LibraryQuery::default())
        .expect("consulta da Biblioteca");
    let ids: Vec<String> = todas.iter().map(|e| e.id.to_string()).collect();
    assert!(
        ids.contains(&ENTRADA_AUDIO.to_string()) && ids.contains(&ENTRADA_VIDEO.to_string()),
        "entradas da 1.3.0 na Biblioteca: {ids:?}"
    );
    let busca = app
        .biblioteca
        .query(&LibraryQuery {
            search: Some("cancao".into()),
            ..LibraryQuery::default()
        })
        .expect("busca sem acento");
    assert_eq!(
        busca.iter().map(|e| e.id.to_string()).collect::<Vec<_>>(),
        vec![ENTRADA_AUDIO.to_string()],
        "a busca sem acento acha a entrada da 1.3.0"
    );
    let video = todas
        .iter()
        .find(|e| e.id.to_string() == ENTRADA_VIDEO)
        .expect("entrada de vídeo");
    assert!(
        !video.file_exists,
        "o arquivo que saiu da pasta aparece como ausente"
    );
}

#[test]
fn migracao_1_3_0_mantem_os_parciais_que_ainda_podem_retomar() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    let _app = abrir_ou_falhar(&amb);
    esperar_reconciliacao(&amb);
    for (raiz, id, arquivo) in [
        (&amb.video, PAUSADO, "Filme [qa130000002].f137.mp4.part"),
        (&amb.video, PAUSADO, "Filme [qa130000002].f137.mp4.ytdl"),
        (&amb.video, BAIXANDO, "Aula [qa130000003].f22.mp4.part"),
        (&amb.musica, FALHOU, "Podcast [qa130000004].webm.part"),
    ] {
        let parcial = amb.pasta_do_job(raiz, id).join(arquivo);
        assert!(
            parcial.is_file(),
            "parcial de job que ainda retoma sumiu: {}",
            parcial.display()
        );
    }
}

#[test]
fn abertura_remove_pastas_temporarias_de_jobs_que_nao_existem_mais() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    // A pasta privada órfã leva a marca deste perfil: é dele e pode sair.
    marcar_dono(&amb.musica.join(TMP).join(PRIVADA_ORFA), &amb.perfil);
    let _app = abrir_ou_falhar(&amb);
    let terminou = esperar_reconciliacao(&amb);
    let tmp = amb.musica.join(TMP);
    for orfa in ["0badc0de", PRIVADA_ORFA] {
        assert!(
            esperar(|| !existe(&tmp.join(orfa)), Duration::from_secs(30)),
            "pasta de job inexistente ficou 30 s depois da abertura: {orfa}"
        );
    }
    assert!(terminou);
}

#[test]
fn abertura_nao_toca_em_pastas_fora_do_padrao_de_id() {
    let amb = Ambiente::novo();
    let perfil = gravar_perfil_1_3_0(&amb, |_| {});
    let _app = abrir_ou_falhar(&amb);
    esperar_reconciliacao(&amb);
    for caminho in perfil["temporarios_fora_do_padrao"]
        .as_array()
        .expect("lista")
    {
        let caminho = Path::new(caminho.as_str().expect("caminho"));
        assert!(
            caminho.is_file(),
            "a abertura apagou algo fora do padrão de id: {}",
            caminho.display()
        );
    }
}

#[test]
fn abertura_remove_a_pasta_de_job_cancelado() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    let _app = abrir_ou_falhar(&amb);
    // Um job cancelado não retoma (`keeps_partial_files` é falso); cancelar na 2.0.0 já apaga a
    // pasta inteira, então a sobra da 1.3.0 também sai na abertura.
    let sobra = amb.pasta_do_job(&amb.musica, CANCELADO);
    assert!(
        esperar(|| !existe(&sobra), Duration::from_secs(30)),
        "a pasta do job cancelado na 1.3.0 ficou 30 s depois da abertura: {}",
        sobra.display()
    );
}

#[test]
fn cancelar_apaga_a_pasta_inteira_do_job() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, com_job_privado);
    let app = abrir_ou_falhar(&amb);
    esperar_reconciliacao(&amb);
    let privado = amb
        .video
        .join(TMP)
        .join(Uuid::parse_str(PRIVADO).expect("uuid").simple().to_string());
    let pausado = amb.pasta_do_job(&amb.video, PAUSADO);
    assert!(privado.join("parts").is_dir() && pausado.is_dir());

    app.fila.cancel_job(Uuid::parse_str(PRIVADO).expect("uuid"));
    assert_eq!(job(&app, PRIVADO)["state"], "canceled");
    assert!(
        !existe(&privado),
        "cancelar o job privado deixou {} (parts/ inclusive)",
        privado.display()
    );

    app.fila.cancel_job(Uuid::parse_str(PAUSADO).expect("uuid"));
    assert_eq!(job(&app, PAUSADO)["state"], "canceled");
    assert!(
        !existe(&pausado),
        "cancelar o job pausado deixou {}",
        pausado.display()
    );
}

#[test]
fn cancelar_nao_toca_nos_parciais_de_outros_jobs() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, com_job_privado);
    let app = abrir_ou_falhar(&amb);
    esperar_reconciliacao(&amb);
    app.fila.cancel_job(Uuid::parse_str(PRIVADO).expect("uuid"));
    app.fila.cancel_job(Uuid::parse_str(PAUSADO).expect("uuid"));
    let outro = amb
        .pasta_do_job(&amb.video, BAIXANDO)
        .join("Aula [qa130000003].f22.mp4.part");
    assert!(
        outro.is_file(),
        "cancelar um job apagou o parcial de outro: {}",
        outro.display()
    );
    let falhou = amb
        .pasta_do_job(&amb.musica, FALHOU)
        .join("Podcast [qa130000004].webm.part");
    assert!(falhou.is_file(), "o parcial do job com falha sumiu");
}

#[test]
fn remover_e_limpar_concluidos_apagam_a_pasta_do_job() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    let app = abrir_ou_falhar(&amb);
    esperar_reconciliacao(&amb);

    let falhou = amb.pasta_do_job(&amb.musica, FALHOU);
    assert!(falhou.is_dir(), "o job com falha guarda o parcial");
    app.fila
        .remove_jobs(&[Uuid::parse_str(FALHOU).expect("uuid")])
        .expect("remover o job com falha");
    assert!(app
        .fila
        .get_job(Uuid::parse_str(FALHOU).expect("uuid"))
        .is_none());
    assert!(
        !existe(&falhou),
        "remover o job deixou a pasta {}",
        falhou.display()
    );

    // Sobras que um job concluído ou cancelado deixou depois da abertura.
    let concluido = amb.pasta_do_job(&amb.musica, CONCLUIDO);
    let cancelado = amb.pasta_do_job(&amb.musica, CANCELADO);
    escrever(&concluido.join("Canção do Exílio.webm"), b"sobra");
    escrever(
        &cancelado.join("Cancelado [qa130000005].webm.part"),
        b"sobra",
    );
    app.fila.clear_completed().expect("limpar concluídos");
    for (id, pasta) in [(CONCLUIDO, &concluido), (CANCELADO, &cancelado)] {
        assert!(app
            .fila
            .get_job(Uuid::parse_str(id).expect("uuid"))
            .is_none());
        assert!(
            !existe(pasta),
            "limpar concluídos deixou a pasta {}",
            pasta.display()
        );
    }
    assert!(
        amb.pasta_do_job(&amb.video, PAUSADO).is_dir(),
        "limpar concluídos apagou o parcial de um job pausado"
    );
}

/// Arquivos do perfil com o mesmo conteúdo de `bytes`, em qualquer subpasta.
fn copias_de(pasta: &Path, bytes: &[u8]) -> Vec<PathBuf> {
    let mut achados = Vec::new();
    let mut pendentes = vec![pasta.to_path_buf()];
    while let Some(dir) = pendentes.pop() {
        let Ok(itens) = fs::read_dir(&dir) else {
            continue;
        };
        for item in itens.flatten() {
            let caminho = item.path();
            if caminho.is_dir() {
                pendentes.push(caminho);
            } else if fs::read(&caminho).is_ok_and(|c| c == bytes) {
                achados.push(caminho);
            }
        }
    }
    achados
}

#[test]
fn abertura_com_banco_corrompido_nao_derruba_o_app() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    let lixo: Vec<u8> = b"isto nao e um banco SQLite\0"
        .iter()
        .copied()
        .chain((0..8192u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8))
        .collect();
    fs::write(amb.banco(), &lixo).expect("banco corrompido");

    let app = match abrir(&amb) {
        Ok(app) => app,
        Err(e) => panic!("o banco corrompido impediu a abertura (5.1, C6): {e}"),
    };
    assert_eq!(
        (app.saude_fila, app.saude_biblioteca),
        (StoreHealth::Unavailable, StoreHealth::Unavailable),
        "C6: banco ilegível aparece como indisponível"
    );
    let _ = app.fila.snapshot();
    let _ = app.biblioteca.query(&LibraryQuery::default());
    assert!(
        !copias_de(&amb.perfil, &lixo).is_empty(),
        "o banco corrompido não foi preservado para reparo"
    );
}

/// Marca o arquivo como somente leitura e desfaz ao sair (no Windows, um arquivo somente leitura
/// impede apagar a pasta temporária).
struct SomenteLeitura(PathBuf);

impl SomenteLeitura {
    fn marcar(caminho: PathBuf) -> Option<Self> {
        let mut permissoes = fs::metadata(&caminho).expect("banco").permissions();
        permissoes.set_readonly(true);
        fs::set_permissions(&caminho, permissoes).expect("somente leitura");
        let guarda = Self(caminho);
        // Como root (CI em contêiner), o sistema ignora a marca e o teste não prova nada.
        if fs::OpenOptions::new().write(true).open(&guarda.0).is_ok() {
            return None;
        }
        Some(guarda)
    }
}

impl Drop for SomenteLeitura {
    fn drop(&mut self) {
        if let Ok(meta) = fs::metadata(&self.0) {
            let mut permissoes = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            permissoes.set_readonly(false);
            let _ = fs::set_permissions(&self.0, permissoes);
        }
    }
}

#[test]
fn abertura_com_banco_somente_leitura_mostra_a_fila() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    let antes = fs::read(amb.banco()).expect("banco");
    let Some(_marca) = SomenteLeitura::marcar(amb.banco()) else {
        eprintln!("ignorado: o sistema deixa gravar em arquivo somente leitura (root)");
        return;
    };

    let app = match abrir(&amb) {
        Ok(app) => app,
        Err(e) => panic!("o banco somente leitura impediu a abertura (5.1, C6): {e}"),
    };
    assert_eq!(
        (app.saude_fila, app.saude_biblioteca),
        (StoreHealth::ReadOnly, StoreHealth::ReadOnly),
        "C6: banco sem gravação aparece como somente leitura"
    );
    assert_eq!(
        app.fila.snapshot().len(),
        7,
        "a fila da 1.3.0 aparece mesmo sem poder gravar"
    );
    assert!(
        app.biblioteca
            .query(&LibraryQuery::default())
            .is_ok_and(|itens| itens.len() == 2),
        "a Biblioteca aparece mesmo sem poder gravar"
    );
    // Mexer na fila sem poder gravar informa a falha e não derruba o app.
    // O resultado (erro esperado, sem poder gravar) não importa aqui: só não pode derrubar.
    let _ = app.fila.pause_job(Uuid::parse_str(FAIXA_1).expect("uuid"));
    let _ = app.fila.cancel_job(Uuid::parse_str(FAIXA_2).expect("uuid"));
    drop(app);
    assert_eq!(
        fs::read(amb.banco()).expect("banco"),
        antes,
        "o banco somente leitura foi alterado"
    );
}

#[test]
fn entrada_da_1_3_0_pode_ser_apagada_com_o_arquivo() {
    let amb = Ambiente::novo();
    let perfil = gravar_perfil_1_3_0(&amb, |_| {});
    let app = abrir_ou_falhar(&amb);
    let arquivo = PathBuf::from(texto(&perfil["library"][0], "primary_path"));
    assert!(arquivo.is_file());
    app.biblioteca
        .delete_entry(Uuid::parse_str(ENTRADA_AUDIO).expect("uuid"), true)
        .expect("apagar a entrada da 1.3.0 com o arquivo");
    assert!(!arquivo.exists(), "o arquivo da entrada da 1.3.0 ficou");
}

/// Faz toda gravação na fila falhar na hora, como um disco cheio, até `liberar`.
struct GravacaoBloqueada(Connection);

impl GravacaoBloqueada {
    fn ligar(banco: &Path) -> Self {
        let db = Connection::open(banco).expect("segunda conexão");
        db.execute_batch(
            "CREATE TRIGGER qa_sem_insert BEFORE INSERT ON queue_jobs BEGIN SELECT RAISE(ABORT, 'disco cheio simulado'); END;
             CREATE TRIGGER qa_sem_update BEFORE UPDATE ON queue_jobs BEGIN SELECT RAISE(ABORT, 'disco cheio simulado'); END;
             CREATE TRIGGER qa_sem_delete BEFORE DELETE ON queue_jobs BEGIN SELECT RAISE(ABORT, 'disco cheio simulado'); END;",
        )
        .expect("gatilhos de falha");
        Self(db)
    }

    fn liberar(self) -> Connection {
        self.0
            .execute_batch(
                "DROP TRIGGER qa_sem_insert; DROP TRIGGER qa_sem_update; DROP TRIGGER qa_sem_delete;",
            )
            .expect("remover os gatilhos");
        self.0
    }
}

#[test]
fn comandos_informam_quando_nao_conseguem_gravar() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    let app = abrir_ou_falhar(&amb);
    esperar_reconciliacao(&amb);
    let id = |texto: &str| Uuid::parse_str(texto).expect("uuid");
    let parcial = amb.pasta_do_job(&amb.musica, FALHOU);

    let bloqueio = GravacaoBloqueada::ligar(&amb.banco());
    assert!(
        app.fila.try_pause_job(id(FAIXA_1)).is_err(),
        "pausar sem gravar informa a falha"
    );
    assert!(
        app.fila.try_resume_job(id(PAUSADO)).is_err(),
        "retomar sem gravar informa a falha"
    );
    assert!(
        app.fila.try_cancel_job(id(FAIXA_2)).is_err(),
        "cancelar sem gravar informa a falha"
    );
    assert!(
        app.fila.remove_jobs(&[id(FALHOU)]).is_err(),
        "remover sem gravar informa a falha"
    );
    // Nada muda pela metade: o estado na tela segue o banco e a pasta do job fica.
    for (job_id, estado) in [
        (FAIXA_1, "queued"),
        (PAUSADO, "paused"),
        (FAIXA_2, "queued"),
        (FALHOU, "failed"),
    ] {
        assert_eq!(
            job(&app, job_id)["state"],
            estado,
            "{job_id} mudou sem gravar"
        );
    }
    assert!(parcial.is_dir(), "remover sem gravar apagou o parcial");

    let db = bloqueio.liberar();
    app.fila
        .try_pause_job(id(FAIXA_1))
        .expect("pausar depois de liberar");
    app.fila
        .try_resume_job(id(PAUSADO))
        .expect("retomar depois de liberar");
    app.fila
        .try_cancel_job(id(FAIXA_2))
        .expect("cancelar depois de liberar");
    let gravado = |job_id: &str| -> String {
        db.query_row(
            "SELECT state FROM queue_jobs WHERE id = ?1",
            [job_id],
            |r| r.get(0),
        )
        .expect("linha do job")
    };
    assert_eq!(gravado(FAIXA_1), "paused");
    assert_eq!(gravado(PAUSADO), "queued");
    assert_eq!(gravado(FAIXA_2), "canceled");
    assert_eq!(job(&app, FAIXA_1)["state"], "paused");
}

#[test]
fn perfil_1_3_0_tem_versao_anterior_e_copia_antes_de_migrar() {
    let amb = Ambiente::novo();
    let perfil = gravar_perfil_1_3_0(&amb, |_| {});
    let versoes = serde_json::to_value(detect_versions(&amb.perfil, "2.0.0")).expect("versões");
    assert_eq!(
        versoes,
        json!({"current": "2.0.0", "previous": "1.3.0", "first_run": false}),
        "C3: perfil da 1.3.0 sem marca"
    );

    // Uma cópia por versão (a de antes das migrações dela); ficam as 3 mais recentes.
    let mut copias = Vec::new();
    for (versao, carimbo) in [
        ("1.9.0", "20261221T100000"),
        ("1.9.1", "20261221T110000"),
        ("1.9.2", "20261221T120000"),
        ("2.0.0", "20261221T130000"),
    ] {
        copias.push(backup_profile(&amb.perfil, versao, carimbo).expect("cópia do perfil"));
    }
    let repetida = backup_profile(&amb.perfil, "2.0.0", "20261221T140000").expect("cópia repetida");
    assert_eq!(
        repetida, copias[3],
        "a mesma versão reaproveita a cópia de antes das migrações"
    );
    let ultima = copias.last().expect("cópia");
    let db = Connection::open(ultima.join("boladao.db")).expect("cópia do banco");
    let conta = |tabela: &str| -> i64 {
        db.query_row(&format!("SELECT count(*) FROM {tabela}"), [], |r| r.get(0))
            .expect("contagem")
    };
    assert_eq!(conta("queue_jobs"), 7, "5.2: a fila inteira na cópia");
    assert_eq!(
        conta("library_items"),
        2,
        "5.2: a Biblioteca inteira na cópia"
    );
    assert_eq!(
        serde_json::from_slice::<Value>(
            &fs::read(ultima.join("settings.json")).expect("cópia dos ajustes")
        )
        .expect("ajustes copiados")["theme"],
        perfil["settings"]["theme"]
    );
    let restantes: Vec<_> = fs::read_dir(amb.perfil.join("backups"))
        .expect("pasta de cópias")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        restantes.len(),
        3,
        "5.2: ficam as 3 cópias mais recentes: {restantes:?}"
    );
    assert!(
        !restantes.iter().any(|n| n.ends_with("T100000")),
        "a mais antiga sai"
    );

    record_version(&amb.perfil, "2.0.0").expect("gravar a versão");
    let depois = serde_json::to_value(detect_versions(&amb.perfil, "2.0.0")).expect("versões");
    assert_eq!(depois["previous"], "2.0.0");
    assert_eq!(depois["first_run"], false);

    let vazio = pasta_temporaria();
    let novo = serde_json::to_value(detect_versions(vazio.path(), "2.0.0")).expect("versões");
    assert_eq!(novo["previous"], Value::Null);
    assert_eq!(novo["first_run"], true, "C3: perfil novo");
}

/// Entradas com título e pasta acentuados para a busca curta (menos de 3 letras não usa o índice
/// e cai no fallback). O caminho não repete o título, para o achado vir de um campo só.
fn com_entradas_acentuadas(perfil: &mut Value) {
    let base = perfil["library"][0].clone();
    let mut titulo = base.clone();
    titulo["id"] = json!("33000000-0000-4000-8000-000000000033");
    titulo["dedup_key"] = json!("youtube:qa130000033:audio:mp3");
    titulo["title"] = json!("Ótimo Ñandú");
    titulo["primary_path"] = json!("{music}/qa/1.mp3");
    let mut pasta = base;
    pasta["id"] = json!("44000000-0000-4000-8000-000000000044");
    pasta["dedup_key"] = json!("youtube:qa130000044:audio:mp3");
    pasta["title"] = json!("Faixa simples");
    pasta["channel_or_artist"] = json!("QA");
    pasta["primary_path"] = json!("{music}/ÁLBUM DA QA/2.mp3");
    let lista = perfil["library"].as_array_mut().expect("library");
    lista.push(titulo);
    lista.push(pasta);
}

/// Minúsculas sem acento, para conferir que a agulha não está no caminho temporário (que tem
/// letras sorteadas) e o achado vem mesmo do campo testado.
fn dobrar(texto: &str) -> String {
    texto
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            outro => outro,
        })
        .collect()
}

/// A busca curta também olha o caminho: a agulha não pode estar na pasta de teste, senão o teste
/// passaria pelo caminho e não pelo título. Com `pasta_temporaria` o nome é fixo, só dígitos.
fn fora_do_caminho(amb: &Ambiente, agulha: &str) {
    let raiz = dobrar(&amb.musica.to_string_lossy());
    assert!(
        !raiz.contains(&dobrar(agulha)),
        "a agulha {agulha:?} aparece no caminho de teste {raiz} (CARGO_TARGET_TMPDIR)"
    );
}

fn busca(app: &App, texto: &str) -> Vec<String> {
    app.biblioteca
        .query(&LibraryQuery {
            search: Some(texto.into()),
            ..LibraryQuery::default()
        })
        .expect("busca")
        .iter()
        .map(|e| e.id.to_string())
        .collect()
}

#[test]
fn busca_curta_acha_maiusculas_acentuadas_do_titulo() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, com_entradas_acentuadas);
    let app = abrir_ou_falhar(&amb);
    fora_do_caminho(&amb, "ÓT");
    assert!(
        busca(&app, "ÓT").contains(&"33000000-0000-4000-8000-000000000033".to_string()),
        "\"ÓT\" acha \"Ótimo\""
    );
}

#[test]
fn busca_curta_ignora_acentos() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, com_entradas_acentuadas);
    let app = abrir_ou_falhar(&amb);
    for agulha in ["ot", "na"] {
        fora_do_caminho(&amb, agulha);
        assert!(
            busca(&app, agulha).contains(&"33000000-0000-4000-8000-000000000033".to_string()),
            "\"{agulha}\" sem acento acha \"Ótimo Ñandú\""
        );
    }
}

#[test]
fn busca_curta_acha_pela_pasta_acentuada() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, com_entradas_acentuadas);
    let app = abrir_ou_falhar(&amb);
    for agulha in ["ál", "ÁL"] {
        assert!(
            busca(&app, agulha).contains(&"44000000-0000-4000-8000-000000000044".to_string()),
            "\"{agulha}\" acha a entrada pela pasta \"ÁLBUM DA QA\""
        );
    }
}

fn acompanhamento(url: &str) -> Value {
    json!({
        "id": "qa:5.10",
        "url": url,
        "title": "Canal da QA",
        "paused": true,
        "automatic": false,
        "next": 0,
        "seen": [],
        "pending": []
    })
}

#[test]
fn acompanhamento_so_aceita_link_valido() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    let app = abrir_ou_falhar(&amb);
    for ruim in [
        "javascript:alert(1)",
        "file:///C:/Windows/win.ini",
        "nao e um link",
        "",
    ] {
        assert!(
            app.fila
                .patch_follow("qa:5.10", Some(acompanhamento(ruim)), None)
                .is_err(),
            "o acompanhamento aceitou {ruim:?}"
        );
        assert!(app.fila.follow_row("qa:5.10").expect("leitura").is_none());
    }
    let bom = "https://www.youtube.com/@boladao-qa/videos";
    app.fila
        .patch_follow("qa:5.10", Some(acompanhamento(bom)), None)
        .expect("link válido");
    assert!(
        app.fila
            .patch_follow("qa:5.10", Some(json!({"url": "javascript:alert(1)"})), None)
            .is_err(),
        "trocar para um link inválido"
    );
    let salvo = app
        .fila
        .follow_row("qa:5.10")
        .expect("leitura")
        .expect("acompanhamento");
    assert_eq!(salvo["url"], bom, "o link inválido não substitui o salvo");
}

#[test]
fn historico_do_acompanhamento_termina_quando_o_job_sai() {
    let amb = Ambiente::novo();
    gravar_perfil_1_3_0(&amb, |_| {});
    let app = abrir_ou_falhar(&amb);
    app.fila
        .patch_follow(
            "qa:5.10",
            Some(acompanhamento("https://www.youtube.com/@boladao-qa/videos")),
            None,
        )
        .expect("acompanhamento");
    // O registro que o acompanhamento grava ao pôr um item na fila (follow_store::resolve só é
    // alcançável de dentro do crate), ligado a uma faixa ainda na fila.
    Connection::open(amb.banco())
        .expect("segunda conexão")
        .execute(
            "INSERT INTO follow_events(source, item, title, status, job, at) VALUES ('qa:5.10', 'item-1', 'Faixa 1', 'queued', ?1, 1)",
            [FAIXA_1],
        )
        .expect("histórico");
    assert_eq!(
        app.fila.follow_history("qa:5.10", 0).expect("histórico")[0]["state"],
        "queued"
    );
    app.fila
        .remove_jobs(&[Uuid::parse_str(FAIXA_1).expect("uuid")])
        .expect("remover a faixa");
    let estado = app.fila.follow_history("qa:5.10", 0).expect("histórico")[0]["state"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        ![
            "queued",
            "probing",
            "waiting_premiere",
            "downloading",
            "postprocessing",
            "workshop",
            "paused"
        ]
        .contains(&estado.as_str()),
        "o histórico ficou em {estado:?} depois de o job sair da fila"
    );
}

#[test]
fn entrada_da_1_3_0_pode_ser_religada_e_ganha_o_sha256() {
    let amb = Ambiente::novo();
    let perfil = gravar_perfil_1_3_0(&amb, |_| {});
    let app = abrir_ou_falhar(&amb);
    let id = Uuid::parse_str(ENTRADA_VIDEO).expect("uuid");
    let original = PathBuf::from(texto(&perfil["library"][1], "primary_path"));
    let nome = original.file_name().expect("nome do arquivo");
    let movida = amb.video.join("Vídeos movidos");
    let tamanho = perfil["library"][1]["details"]["file_size_bytes"]
        .as_u64()
        .expect("tamanho") as usize;
    escrever(&movida.join(nome), &vec![7u8; tamanho]);

    let achadas = app
        .biblioteca
        .recover_folder(id, movida.clone(), None)
        .expect("procurar na pasta");
    assert!(
        achadas.iter().any(|(achada, _)| *achada == id),
        "5.11: a entrada da 1.3.0 (sem identificação) não foi achada na pasta nova: {achadas:?}"
    );
    app.biblioteca
        .recover_folder(id, movida.clone(), Some(vec![id]))
        .expect("religar");
    let religada =
        serde_json::to_value(app.biblioteca.get_by_id(id).expect("entrada")).expect("entrada");
    assert_eq!(
        religada["primary_path"],
        movida.join(nome).to_string_lossy().as_ref()
    );
    assert!(
        religada["details"]["sample_hash"]
            .as_str()
            .is_some_and(|h| h.starts_with("sha256:")),
        "5.11: religar grava o SHA-256 completo: {}",
        religada["details"]["sample_hash"]
    );
}

#[test]
fn abertura_preserva_pasta_privada_que_nao_e_deste_perfil() {
    // A pasta de destino pode ser dividida com outro perfil (prévia e oficial, outro usuário):
    // uma pasta de 32 dígitos sem marca, ou com a marca de outro perfil, nunca sai na abertura.
    let amb = Ambiente::novo();
    let outra = amb
        .musica
        .join(TMP)
        .join("fedcba9876543210fedcba9876543210");
    gravar_perfil_1_3_0(&amb, |_| {});
    escrever(
        &outra.join("parts").join("Outro.webm.part"),
        b"de outro perfil",
    );
    marcar_dono(&outra, &amb.base.join("outro-perfil"));
    let _app = abrir_ou_falhar(&amb);
    assert!(esperar_reconciliacao(&amb), "a reconciliação não rodou");
    for pasta in [amb.musica.join(TMP).join(PRIVADA_ORFA), outra] {
        assert!(
            pasta.join("parts").is_dir(),
            "a abertura apagou uma pasta que não é deste perfil: {}",
            pasta.display()
        );
    }
}
