//! F11 · CSP e capacidades do Tauri (`tauri.conf.json`, `capabilities/`).
//!
//! Lê os arquivos que o build usa e confere o que a janela principal pode carregar e chamar:
//! scripts só do próprio app, nenhuma origem remota com IPC, janelas de login sem permissão
//! alguma e nenhum plugin que abra arquivo, shell ou rede por conta própria.
//!
//! Cada prova de vulnerabilidade da F11 nasceu com `#[ignore]` e falhava enquanto o defeito
//! existia; corrigido pelo dono, ela perdeu o `#[ignore]` e virou guarda de regressão.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

fn json(rel: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(rel);
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap()
}

/// Diretivas da CSP: nome → fontes.
fn csp() -> BTreeMap<String, Vec<String>> {
    let conf = json("tauri.conf.json");
    let text = conf["app"]["security"]["csp"]
        .as_str()
        .expect("CSP em texto no tauri.conf.json")
        .to_owned();
    text.split(';')
        .filter_map(|d| {
            let mut parts = d.split_whitespace();
            let name = parts.next()?.to_ascii_lowercase();
            Some((name, parts.map(str::to_owned).collect()))
        })
        .collect()
}

#[test]
fn the_main_window_runs_only_its_own_scripts() {
    let csp = csp();
    assert_eq!(
        csp.get("default-src").map(Vec::as_slice),
        Some(&["'self'".to_owned()][..])
    );
    let scripts = csp
        .get("script-src")
        .or_else(|| csp.get("default-src"))
        .unwrap();
    assert_eq!(scripts, &["'self'"], "script-src: {scripts:?}");
    for (name, sources) in &csp {
        for s in sources {
            assert!(
                !matches!(
                    s.as_str(),
                    "*" | "'unsafe-eval'"
                        | "'wasm-unsafe-eval'"
                        | "http:"
                        | "https:"
                        | "ws:"
                        | "wss:"
                ),
                "{name} libera {s}"
            );
            if name == "script-src" || name == "connect-src" {
                assert!(
                    !s.starts_with("https://") && !s.starts_with("http://")
                        || s.contains(".localhost"),
                    "{name} libera a origem remota {s}"
                );
            }
        }
    }
    let conf = json("tauri.conf.json");
    let security = &conf["app"]["security"];
    assert_ne!(
        security["dangerousDisableAssetCspModification"],
        Value::Bool(true)
    );
    assert!(
        security["assetProtocol"]["enable"] != Value::Bool(true),
        "assetProtocol ligado"
    );
    assert_ne!(conf["app"]["withGlobalTauri"], Value::Bool(true));
    assert!(security.get("dangerousRemoteDomainIpcAccess").is_none());
}

#[test]
fn the_csp_closes_the_directives_without_fallback() {
    let csp = csp();
    // F11-12, corrigida pela F8: `base-uri` e `form-action` não caem em `default-src`;
    // `object-src 'none'` é a recomendação de praxe mesmo com `default-src 'self'`.
    for (name, want) in [
        ("base-uri", "'none'"),
        ("form-action", "'none'"),
        ("object-src", "'none'"),
    ] {
        assert!(
            csp.get(name)
                .is_some_and(|v| v.iter().any(|s| s == want) || v.iter().any(|s| s == "'self'")),
            "{name} ausente: {csp:?}"
        );
    }
}

#[test]
fn ipc_is_granted_only_to_the_main_window_and_never_to_remote_pages() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        seen += 1;
        let cap = json(&format!(
            "capabilities/{}",
            path.file_name().unwrap().to_string_lossy()
        ));
        let windows = cap["windows"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            windows,
            [Value::from("main")],
            "{}: janelas {windows:?}",
            path.display()
        );
        assert!(
            cap.get("webviews").is_none(),
            "{}: webviews",
            path.display()
        );
        assert!(
            cap.get("remote").is_none(),
            "{}: origem remota com IPC",
            path.display()
        );
        for p in cap["permissions"].as_array().unwrap() {
            let id = p
                .as_str()
                .or_else(|| p["identifier"].as_str())
                .unwrap_or_default();
            for forbidden in ["fs:", "shell:", "opener:", "http:", "process:", "updater:"] {
                assert!(!id.starts_with(forbidden), "{}: {id}", path.display());
            }
            assert!(!id.ends_with(":allow-all"), "{}: {id}", path.display());
        }
    }
    assert!(seen > 0, "nenhuma capacidade em {}", dir.display());
}

/// No Linux a política só ganha o player, que lê os arquivos em 127.0.0.1 (o WebKitGTK não busca
/// mídia em esquema próprio). O resto é igual ao dos outros sistemas.
#[test]
fn linux_only_adds_the_local_player_to_the_policy() {
    let read = |name: &str| -> serde_json::Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    };
    let csp = |conf: &serde_json::Value| {
        conf["app"]["security"]["csp"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    let (common, linux) = (
        csp(&read("tauri.conf.json")),
        csp(&read("tauri.linux.conf.json")),
    );
    assert!(!common.contains("127.0.0.1"), "{common}");
    let media = |policy: &str| {
        policy
            .split(';')
            .map(str::trim)
            .find(|d| d.starts_with("media-src "))
            .unwrap_or_default()
            .to_owned()
    };
    let wanted = format!("{} http://127.0.0.1:*", media(&common));
    assert_eq!(linux, common.replace(&media(&common), &wanted));
}
