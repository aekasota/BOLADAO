//! F11 · Red team do atualizador e do instalador (`src/updater`, `src/installer`).
//!
//! - versão do manifesto com caracteres estranhos, pré-release, estouro e downgrade
//!   (`updater::is_newer`, a porta de entrada do manifesto);
//! - assinatura minisign: o comentário confiável é autenticado, o não confiável não, e a chave
//!   embutida é a de `updater/mod.rs:56` (mesma assinatura de teste do módulo);
//! - URL do manifesto fora das releases: `updater::release_url_ok` contra a URL que o `reqwest`
//!   de fato pede depois de normalizar `..`;
//! - marcador `BOLADAO_INSTALL!` e a comparação de caminhos que decide quais processos fechar.
//!
//! Nada aqui baixa, instala ou fecha processo de verdade. Cada prova de vulnerabilidade da F11
//! nasceu com `#[ignore]`; corrigida pelo dono, perdeu o `#[ignore]` e virou guarda de regressão.

use base64::Engine;
use boladao_lib::updater::is_newer;

/// `updater/mod.rs:56`.
const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEU0MDAzRjZFRjRDNTYwNDcKUldSSFlNWDBiajhBNVB2OEtrRml6M0Z2clVONWMyTlFjazJNdlpJaXNuUmljYllPbVdYZmY3cG8K";
/// Assinatura de `b"teste\n"` com a chave privada da release (`updater/mod.rs:691`).
const SIGNED: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVSSFlNWDBiajhBNUZ3RnJyN2ZMdVk3UmlWMVVld1BtVVJNR2tSSTlFYlVqVktabzVxeEdQMHpzTTk0SW5LWm1IVC9aUVJZSkFPSTJkdTY1MXhMS2poOElWdXN2RkpKWXd3PQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk1MzQ1MDIzCWZpbGU6c2lndGVzdC5iaW4KWWdkQ0xaN2oyNjRrNlBjTTA5RFBwSDBmbkUraEtsbEZRaG8rb2lsa2N2U1NQUDdKOTJRZ04ya3NSb3ZPZld4TElxYlRLR1FNcVU0bzhaU0dNdFF6Qnc9PQo=";
/// `updater/mod.rs:52`.
const DOWNLOAD_PREFIX: &str = "https://github.com/aekasota/BOLADAO/releases/download/";

fn text(b64: &str) -> String {
    String::from_utf8(
        base64::engine::general_purpose::STANDARD
            .decode(b64)
            .unwrap(),
    )
    .unwrap()
}

#[test]
fn only_plain_newer_releases_are_installed() {
    assert!(is_newer("2.0.1", "2.0.0"));
    assert!(is_newer("v2.0.1", "2.0.0"));
    for hostile in [
        "2.0.1-rc.1",
        "2.0.1+build",
        "2.0.1 ",
        " 2.0.1",
        "2.0.1\n",
        "2.0.1\0",
        "2.0",
        "2.0.1.0",
        "2.0.1/../../x",
        "2.0.1\\..\\x",
        "..\\..\\9.9.9",
        "\u{ff12}.0.1",
        "٢.0.1",
        "+2.0.1",
        "-2.0.1",
        "V2.0.1",
        "vv2.0.1",
        "18446744073709551616.0.0",
        "9.9.9e0",
        "",
    ] {
        assert!(!is_newer(hostile, "2.0.0"), "{hostile:?}");
    }
    // Downgrade e reinstalação da mesma versão.
    assert!(!is_newer("1.3.0", "2.0.0"));
    assert!(!is_newer("2.0.0", "2.0.0"));
    assert!(!is_newer("v1.99.99", "2.0.0"));
}

#[test]
fn the_trusted_comment_is_authenticated_and_the_untrusted_one_is_not() {
    let key = minisign_verify::PublicKey::decode(&text(PUBLIC_KEY)).unwrap();
    let original = text(SIGNED);
    let sig = minisign_verify::Signature::decode(&original).unwrap();
    assert!(key.verify(b"teste\n", &sig, true).is_ok());
    assert!(key.verify(b"teste adulterado\n", &sig, true).is_err());

    // Trocar o comentário confiável invalida a assinatura global.
    let forged = original.replace("file:sigtest.bin", "file:Boladao-9.9.9.exe");
    assert_ne!(forged, original);
    let forged = minisign_verify::Signature::decode(&forged).unwrap();
    assert!(key.verify(b"teste\n", &forged, true).is_err());

    // O comentário não confiável muda à vontade: o atualizador não pode decidir nada por ele.
    let relabeled = original.replace("signature from tauri secret key", "versao 9.9.9");
    let relabeled = minisign_verify::Signature::decode(&relabeled).unwrap();
    assert!(key.verify(b"teste\n", &relabeled, true).is_ok());

    // O que a assinatura autentica além dos bytes: horário e nome do arquivo, nunca a versão, e o
    // nome da release é fixo (`Boladao-Instalador.exe`). Por isso o atualizador decide o downgrade
    // pelo horário assinado contra o horário do build (F11-3, corrigida pela F8 com o teste do
    // próprio módulo).
    assert_eq!(
        sig.trusted_comment(),
        "timestamp:1795345023\tfile:sigtest.bin"
    );
}

#[test]
fn a_manifest_url_that_passes_the_check_stays_inside_the_releases() {
    // F11-4, corrigida pela F8: a URL é conferida depois de normalizada.
    assert!(boladao_lib::updater::release_url_ok(
        &format!("{DOWNLOAD_PREFIX}v9.9.9/Boladao-Instalador.exe"),
        "9.9.9"
    ));
    for url in [
        // Cinco segmentos `..` saem de `aekasota/BOLADAO`: o pedido vai para o repositório de
        // outra conta do GitHub.
        format!("{DOWNLOAD_PREFIX}v9.9.9/../../../../../atacante/repo/releases/download/v1/Boladao-Instalador.exe"),
        format!("{DOWNLOAD_PREFIX}%2e%2e/%2e%2e/%2e%2e/%2e%2e/atacante/repo/x.exe"),
        format!("{DOWNLOAD_PREFIX}v9.9.9\\..\\..\\..\\..\\..\\atacante\\repo\\x.exe"),
        // Um nível só: outro arquivo do mesmo repositório, fora de `releases/download`.
        format!("{DOWNLOAD_PREFIX}../../raw/main/x.exe"),
    ] {
        // A checagem do atualizador e o endereço que o reqwest pede de fato.
        let passes_today = boladao_lib::updater::release_url_ok(&url, "9.9.9");
        let requested = url::Url::parse(&url).unwrap();
        let inside = requested.host_str() == Some("github.com")
            && requested
                .path()
                .starts_with("/aekasota/BOLADAO/releases/download/");
        assert!(
            !passes_today || inside,
            "{url} passa e o pedido vai para {requested}"
        );
    }
}

#[cfg(windows)]
mod installer {
    use boladao_lib::installer::{
        copy_clean_executable, has_installer_magic, setup_requested, INSTALLER_MAGIC,
    };
    use std::fs;

    #[test]
    fn the_installer_mark_is_only_the_last_16_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Boladao-Instalador.exe");
        let mut bytes = b"MZ\x90\0corpo do app".to_vec();
        bytes.extend_from_slice(INSTALLER_MAGIC);
        fs::write(&exe, &bytes).unwrap();
        assert!(has_installer_magic(&exe));

        // A cópia instalada sai sem o marcador e abre como app.
        let installed = dir.path().join("app").join("Boladão.exe");
        copy_clean_executable(&exe, &installed).unwrap();
        assert_eq!(fs::read(&installed).unwrap(), b"MZ\x90\0corpo do app");
        assert!(!has_installer_magic(&installed));

        // Marcador no meio, arquivo curto ou vazio: não é instalador.
        let middle = dir.path().join("meio.exe");
        let mut m = INSTALLER_MAGIC.to_vec();
        m.extend_from_slice(b"resto");
        fs::write(&middle, m).unwrap();
        assert!(!has_installer_magic(&middle));
        let short = dir.path().join("curto.exe");
        fs::write(&short, b"BOLADAO").unwrap();
        assert!(!has_installer_magic(&short));
        assert!(!has_installer_magic(&dir.path().join("ausente.exe")));

        // Limite conhecido: um bloco Authenticode anexado depois some com o marcador.
        let signed = dir.path().join("assinado.exe");
        let mut s = bytes.clone();
        s.extend_from_slice(&[0u8; 512]);
        fs::write(&signed, s).unwrap();
        assert!(!has_installer_magic(&signed));
    }

    #[test]
    fn only_a_real_argument_starts_setup() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(setup_requested(&args(&["Boladão.exe", "--installer"])));
        assert!(setup_requested(&args(&["Boladão.exe", "--uninstall"])));
        // O nome do próprio executável, um link colado ou um prefixo não contam.
        assert!(!setup_requested(&args(&["--installer"])));
        assert!(!setup_requested(&args(&[
            "Boladão.exe",
            "https://x/--installer"
        ])));
        assert!(!setup_requested(&args(&["Boladão.exe", "--installer=1"])));
        assert!(!setup_requested(&args(&["Boladão.exe", "--INSTALLER"])));
    }

    /// O nome curto 8.3 de `path`, se o volume gera nomes curtos.
    fn short_path(path: &std::path::Path) -> Option<std::path::PathBuf> {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
        let wide = path
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>();
        let mut buf = vec![0u16; 1024];
        // Os dois buffers vivem durante a chamada e o tamanho está em unidades UTF-16.
        let n = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) };
        (n > 0 && (n as usize) < buf.len())
            .then(|| std::ffi::OsString::from_wide(&buf[..n as usize]).into())
    }

    #[test]
    fn an_83_or_differently_cased_path_names_the_same_installed_exe() {
        // `close_instances_running` compara o caminho do processo com o do instalado por
        // `fs::canonicalize` (`installer/mod.rs:223-228`): grafias diferentes do mesmo arquivo
        // batem, e um arquivo com o mesmo nome em outra pasta não.
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Pasta Com Nome Comprido");
        fs::create_dir_all(&folder).unwrap();
        let exe = folder.join("Boladão.exe");
        fs::write(&exe, b"MZ").unwrap();
        let other = dir.path().join("outra").join("Boladão.exe");
        fs::create_dir_all(other.parent().unwrap()).unwrap();
        fs::write(&other, b"MZ").unwrap();
        let canon = |p: &std::path::Path| fs::canonicalize(p).unwrap();
        let upper = std::path::PathBuf::from(exe.to_string_lossy().to_uppercase());
        assert_eq!(canon(&upper), canon(&exe));
        if let Some(short) = short_path(&exe) {
            assert_ne!(short, exe);
            assert_eq!(canon(&short), canon(&exe));
        }
        assert_ne!(canon(&other), canon(&exe));
    }
}
