//! F11 · Red team dos cookies e contas (`src/cookies/mod.rs`).
//!
//! - DPAPI: o arquivo guardado não traz o texto dos cookies, e a cópia em texto do yt-dlp
//!   (`cookies/run/`) some quando a execução termina;
//! - escopo: um `cookies.txt` importado para uma plataforma leva junto os cookies de outros sites;
//! - formato Netscape: o que vem da janela de login não quebra as linhas do arquivo;
//! - o identificador da plataforma que chega pelo IPC vira caminho de pasta.
//!
//! Segurança: cada teste com arquivo começa em `Ambiente::novo`, que aponta APPDATA,
//! LOCALAPPDATA, HOME e USERPROFILE para uma pasta temporária e confere `app_local_dir()` antes
//! de tocar em qualquer arquivo. As variáveis valem para o processo inteiro: esses testes rodam
//! um por vez. O perfil oficial nunca é lido nem alterado. Os testes que gravam no cofre só rodam
//! no Windows (DPAPI): no Linux e no macOS o cofre é o chaveiro do sistema, que um teste não toca.
//!
//! Cada prova de vulnerabilidade da F11 nasceu com `#[ignore]` e falhava enquanto o defeito
//! existia; corrigido pelo dono, ela perdeu o `#[ignore]` e virou guarda de regressão.

use boladao_lib::cookies::{format_netscape_cookies_txt, NetscapeCookieEntry};

fn entry(domain: &str, path: &str, name: &str, value: &str) -> NetscapeCookieEntry {
    NetscapeCookieEntry {
        domain: domain.into(),
        include_subdomains: false,
        path: path.into(),
        secure: true,
        expires_unix: 0,
        http_only: false,
        name: name.into(),
        value: value.into(),
    }
}

/// Linhas de cookie (7 colunas ou mais) do texto Netscape.
fn cookie_lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|l| {
            (!l.starts_with('#') || l.starts_with("#HttpOnly_")) && l.split('\t').count() >= 7
        })
        .collect()
}

#[test]
fn names_and_values_cannot_add_lines_to_the_jar() {
    let text = format_netscape_cookies_txt(&[
        entry(
            "www.youtube.com",
            "/",
            "a\tb",
            "x\n.evil.example\tTRUE\t/\tTRUE\t0\tSID\troubado",
        ),
        entry("www.youtube.com", "/", "c\r\nd", "y"),
    ]);
    assert_eq!(cookie_lines(&text).len(), 2, "{text}");
    assert!(!text.contains("\n.evil.example"), "{text}");
}

#[test]
fn domains_and_paths_cannot_add_lines_to_the_jar() {
    let text = format_netscape_cookies_txt(&[
        entry(
            "www.youtube.com",
            "/\n.evil.example\tTRUE\t/\tTRUE\t0\tSID\troubado",
            "a",
            "1",
        ),
        entry(
            "www.youtube.com\n.evil.example\tTRUE\t/\tTRUE\t0\tSID\troubado\n#",
            "/",
            "b",
            "2",
        ),
    ]);
    assert!(!text.contains("\n.evil.example"), "linha injetada:\n{text}");
    assert_eq!(cookie_lines(&text).len(), 2, "{text}");
}

#[cfg(windows)]
mod cofre {
    use boladao_lib::args::CookieSource;
    use boladao_lib::cookies::{
        import_cookies_txt_file, logout_account, prepare_cookie_source, ConnectedAccount,
    };
    use boladao_lib::paths::app_local_dir;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Mutex, MutexGuard};

    static UM_POR_VEZ: Mutex<()> = Mutex::new(());

    struct Ambiente {
        base: PathBuf,
        local: PathBuf,
        _raiz: tempfile::TempDir,
        _vez: MutexGuard<'static, ()>,
    }

    impl Ambiente {
        fn novo() -> Self {
            let vez = UM_POR_VEZ.lock().unwrap_or_else(|e| e.into_inner());
            let raiz = tempfile::Builder::new()
                .prefix("boladao-f11-")
                .tempdir()
                .expect("pasta temporária");
            let base = raiz.path().to_path_buf();
            for (variavel, pasta) in [
                ("APPDATA", "roaming"),
                ("LOCALAPPDATA", "local"),
                ("HOME", "casa"),
                ("USERPROFILE", "casa"),
            ] {
                let dir = base.join(pasta);
                fs::create_dir_all(&dir).expect("pasta do perfil de teste");
                std::env::set_var(variavel, &dir);
            }
            let local = app_local_dir();
            assert!(
                local.starts_with(&base),
                "o perfil saiu da pasta de teste: {}",
                local.display()
            );
            Self {
                base,
                local,
                _raiz: raiz,
                _vez: vez,
            }
        }
    }

    const JAR: &str = "# Netscape HTTP Cookie File\n\
.youtube.com\tTRUE\t/\tTRUE\t1900000000\tSID\tsessao-youtube\n\
#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t1900000000\t__Secure-3PSID\tsessao-youtube-2\n\
.banco.example\tTRUE\t/\tTRUE\t1900000000\tSESSION\tsessao-do-banco\n\
mail.example\tFALSE\t/\tTRUE\t1900000000\tauth\tsessao-do-email\n";

    fn import(amb: &Ambiente) -> BTreeMap<String, ConnectedAccount> {
        let src = amb.base.join("cookies.txt");
        fs::write(&src, JAR).unwrap();
        let account = import_cookies_txt_file("youtube", &src).expect("importa");
        BTreeMap::from([("youtube".to_string(), account)])
    }

    #[test]
    fn stored_cookies_are_encrypted_and_the_plaintext_copy_leaves_with_the_run() {
        let amb = Ambiente::novo();
        let accounts = import(&amb);
        let stored = amb.local.join("cookies").join("youtube.cookies");
        let blob = fs::read(&stored).expect("arquivo guardado");
        let leaked = String::from_utf8_lossy(&blob);
        assert!(
            !leaked.contains("sessao-youtube") && !leaked.contains("youtube.com"),
            "texto em claro no arquivo guardado"
        );
        let (source, lease) = prepare_cookie_source("youtube", &accounts);
        let CookieSource::File(path) = source else {
            panic!("sem arquivo para o yt-dlp")
        };
        assert!(path.starts_with(amb.local.join("cookies").join("run")));
        assert!(fs::read_to_string(&path)
            .unwrap()
            .contains("sessao-youtube"));
        drop(lease);
        assert!(!path.exists(), "a cópia em texto ficou depois da execução");
    }

    #[test]
    fn an_imported_jar_keeps_only_the_platform_cookies() {
        let amb = Ambiente::novo();
        let accounts = import(&amb);
        let (source, lease) = prepare_cookie_source("youtube", &accounts);
        let CookieSource::File(path) = source else {
            panic!("sem arquivo para o yt-dlp")
        };
        let handed = fs::read_to_string(&path).unwrap();
        drop(lease);
        assert!(handed.contains("sessao-youtube"));
        // O comportamento seguro: só os domínios da plataforma vão para o cofre e para o yt-dlp.
        assert!(
            !handed.contains("banco.example") && !handed.contains("mail.example"),
            "o yt-dlp recebe os cookies do banco e do e-mail:\n{handed}"
        );
    }

    #[test]
    fn logout_never_leaves_the_profile_folder() {
        let amb = Ambiente::novo();
        // Uma pasta irmã do perfil, dentro da pasta de teste.
        let victim = amb.base.join("local").join("vitima");
        fs::create_dir_all(&victim).unwrap();
        fs::write(victim.join("importante.txt"), b"nao apague").unwrap();
        let key = "..\\..\\vitima";
        // Confere antes que o alvo calculado continua dentro da pasta de teste.
        let target =
            std::path::absolute(app_local_dir().join("webview-profiles").join(key)).unwrap();
        assert!(target.starts_with(&amb.base), "{}", target.display());
        logout_account(None::<&tauri::AppHandle>, key);
        assert!(
            victim.join("importante.txt").exists(),
            "logout_account(\"{key}\") apagou {}",
            victim.display()
        );
    }
}
