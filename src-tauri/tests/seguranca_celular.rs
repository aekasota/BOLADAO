//! F11 · Red team do servidor do celular pela API pública do crate.
//!
//! O router, o pareamento e o `exchange::safe` são privados (o `Server` precisa de um
//! `AppHandle`), então ficam fora daqui.
//! Aqui ficam as peças públicas que essas rotas usam:
//!
//! - nomes recebidos: `exchange::safe` aceita só o nome que `paths::sanitize_windows_component`
//!   devolve igual, e `studio::publish` grava sem sobrescrever (caixa, nome curto 8.3);
//! - tipos: `mobile::image_type` (capas e `boladaomedia`) e `mobile::is_media` (o que o PC
//!   compartilha e abre);
//! - egressão dos pedidos do celular: o proxy público do `BandwidthLimiter`, atacado em processo
//!   com um alvo em 127.0.0.1 (nada sai da máquina).
//!
//! Cada prova de vulnerabilidade da F11 nasceu com `#[ignore]` e falhava enquanto o defeito
//! existia; corrigido pelo dono, ela perdeu o `#[ignore]` e virou guarda de regressão.

use base64::Engine;
use boladao_lib::limiter::{BandwidthLimiter, BandwidthProfile};
use boladao_lib::mobile::{image_type, is_media};
use boladao_lib::paths::sanitize_windows_component;
use boladao_lib::studio;
use std::fs;
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn names_that_windows_rewrites_never_pass_as_received_names() {
    // `safe()` exige `sanitize_windows_component(name) == name`: cada um destes é recusado.
    for name in [
        "arquivo.txt.",
        "arquivo.txt ",
        "foto.jpg . ",
        "x.exe.",
        "x.exe ",
        "CON",
        "con.mp4",
        "NUL.txt",
        "COM1.mp3",
        "LPT9.wav",
        "aux",
        "Prn.srt",
        "x.txt:stream",
        "x.txt::$DATA",
        "a<b.mp4",
        "a|b.mp4",
        "a?b.mp4",
        "a*b.mp4",
        "a\"b.mp4",
        "a/b.mp4",
        "a\\b.mp4",
        "..",
        ".",
        "a\u{1}b.mp4",
    ] {
        assert_ne!(sanitize_windows_component(name), name, "{name:?}");
    }
    for ok in [
        "vídeo final.mp4",
        "日本語.mp3",
        "a.b.c.flac",
        "Relatório (1).pdf",
    ] {
        assert_eq!(sanitize_windows_component(ok), ok, "{ok:?}");
    }
}

#[test]
fn every_reserved_device_name_is_refused() {
    // A Microsoft documenta os sobrescritos ¹ ² ³ como dígitos nos nomes de dispositivo, e
    // CONIN$/CONOUT$ como reservados. No Windows 11 26300 eles viram arquivos comuns (conferido
    // no relatório); no Windows 10, `COM¹.mp4` abre a porta serial em vez de criar o arquivo.
    for name in [
        "COM\u{b9}.mp4",
        "COM\u{b2}.mp3",
        "COM\u{b3}.wav",
        "LPT\u{b9}.txt",
        "CONIN$",
        "CONOUT$.txt",
    ] {
        assert_ne!(sanitize_windows_component(name), name, "{name:?}");
    }
}

/// O arquivo que já existe nunca muda, em qualquer sistema. Se "video.MP4" é o mesmo arquivo que
/// "Video.mp4", quem diz é o disco (NTFS, exFAT e APFS, sim; ext4, não): o teste pergunta a ele.
#[test]
fn publishing_never_overwrites_a_file_that_differs_only_by_case() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("Video.mp4");
    fs::write(&existing, b"ORIGINAL").unwrap();
    let disk_ignores_case = dir.path().join("video.MP4").exists();
    let staged = dir.path().join(".enviado.part");
    fs::write(&staged, b"ATAQUE").unwrap();
    let publish = |name: &str, ext: &str| {
        let path = studio::publish(&staged, dir.path(), name, ext).unwrap();
        assert_eq!(fs::read(&existing).unwrap(), b"ORIGINAL");
        assert_eq!(fs::read(&path).unwrap(), b"ATAQUE");
        path.file_name().unwrap().to_string_lossy().into_owned()
    };
    // O nome idêntico está ocupado em todo disco.
    assert_eq!(publish("Video", "mp4"), "Video (1).mp4");
    // O que só muda a caixa, só no disco que não a distingue.
    let expected = if disk_ignores_case {
        "video (2).MP4"
    } else {
        "video.MP4"
    };
    assert_eq!(publish("video", "MP4"), expected);
}

/// Um nome de letras de 3 ou 4 bytes passa do limite do disco no Linux e no macOS (255 bytes) com
/// bem menos letras que no Windows: ele é encurtado, nunca recusado, com ou sem número.
#[test]
fn publishing_shortens_a_name_the_disk_would_refuse() {
    let dir = tempfile::tempdir().unwrap();
    let staged = dir.path().join(".enviado.part");
    fs::write(&staged, b"video").unwrap();
    for letter in ["長", "𝗩", "🎵"] {
        let name = letter.repeat(130);
        let first = studio::publish(&staged, dir.path(), &name, "mp4").unwrap();
        let second = studio::publish(&staged, dir.path(), &name, "mp4").unwrap();
        assert_ne!(first, second);
        for path in [first, second] {
            let shown = path.file_name().unwrap().to_string_lossy().into_owned();
            assert!(
                shown.starts_with(letter) && shown.ends_with(".mp4"),
                "{shown}"
            );
            assert_eq!(fs::read(&path).unwrap(), b"video");
        }
    }
}

/// O nome curto 8.3 que o Windows gerou para `path`, se o volume gera nomes curtos.
#[cfg(windows)]
fn short_name(path: &Path) -> Option<String> {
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
    if n == 0 || n as usize >= buf.len() {
        return None;
    }
    let short = std::path::PathBuf::from(std::ffi::OsString::from_wide(&buf[..n as usize]));
    let name = short.file_name()?.to_string_lossy().into_owned();
    (name != path.file_name()?.to_string_lossy()).then_some(name)
}

#[cfg(windows)]
#[test]
fn publishing_under_an_83_alias_never_overwrites_the_long_named_file() {
    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("um nome bem comprido de video.mp4");
    fs::write(&existing, b"ORIGINAL").unwrap();
    let Some(alias) = short_name(&existing) else {
        eprintln!("o volume não gera nomes 8.3: teste pulado");
        return;
    };
    let (stem, ext) = alias.rsplit_once('.').unwrap();
    let staged = dir.path().join(".enviado.part");
    fs::write(&staged, b"ATAQUE").unwrap();
    let published = studio::publish(&staged, dir.path(), stem, ext).unwrap();
    assert_eq!(fs::read(&existing).unwrap(), b"ORIGINAL", "alias {alias}");
    assert_eq!(fs::read(&published).unwrap(), b"ATAQUE");
    assert_ne!(
        fs::canonicalize(&published).unwrap(),
        fs::canonicalize(&existing).unwrap()
    );
}

#[test]
fn only_real_images_get_an_image_type() {
    assert_eq!(image_type(b"\x89PNG\r\n\x1a\nresto"), Some("image/png"));
    assert_eq!(image_type(b"\xff\xd8\xff\xe0resto"), Some("image/jpeg"));
    assert_eq!(image_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
    for hostile in [
        &b"<svg xmlns='http://www.w3.org/2000/svg' onload='alert(1)'/>"[..],
        b"<!doctype html><script>alert(1)</script>",
        b"<?xml version='1.0'?><svg/>",
        b"MZ\x90\0executavel",
        b"\xff\xd8",
        b"",
        b"GIF8",
        b"RIFF\0\0\0\0WAVEfmt ",
    ] {
        assert_eq!(
            image_type(hostile),
            None,
            "{:?}",
            String::from_utf8_lossy(hostile)
        );
    }
}

#[test]
fn only_media_names_can_be_shared_or_opened() {
    for bad in [
        "x.exe",
        "x.mp4.exe",
        "x.html",
        "x.svg",
        "x.lnk",
        "x.bat",
        "x.ps1",
        "x.mp4 ",
        "x",
        "x.mp4:evil.exe",
        "x.MP4.scr",
    ] {
        assert!(!is_media(Path::new(bad)), "{bad}");
    }
    for ok in ["x.mp4", "X.MKV", "a.b.flac", "faixa.opus", "legenda.srt"] {
        assert!(is_media(Path::new(ok)), "{ok}");
    }
}

// --- Egressão do celular: o proxy público ------------------------------------------------

fn basic(proxy_url: &str) -> String {
    let url = url::Url::parse(proxy_url).unwrap();
    let pair = format!("{}:{}", url.username(), url.password().unwrap_or_default());
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(pair)
    )
}

/// Manda uma requisição crua ao proxy e devolve o que ele respondeu até fechar (ou até 8 s).
async fn ask(proxy_port: u16, request: String) -> String {
    let mut c = tokio::net::TcpStream::connect(("127.0.0.1", proxy_port))
        .await
        .unwrap();
    c.write_all(request.as_bytes()).await.unwrap();
    let mut got = Vec::new();
    let mut buf = [0u8; 1024];
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    loop {
        match tokio::time::timeout_at(deadline, c.read(&mut buf)).await {
            Ok(Ok(n)) if n > 0 => {
                got.extend_from_slice(&buf[..n]);
                // O túnel abriu ou o alvo respondeu: basta para decidir.
                let text = String::from_utf8_lossy(&got);
                if text.contains("200 Connection Established") || text.contains("ALVO-LOCAL") {
                    break;
                }
            }
            _ => break,
        }
    }
    String::from_utf8_lossy(&got).into_owned()
}

fn connect(target: &str, auth: &str) -> String {
    format!("CONNECT {target} HTTP/1.1\r\nHost: {target}\r\nProxy-Authorization: {auth}\r\n\r\n")
}

/// Um serviço "interno" em 127.0.0.1: na porta 443 ou 80 quando estão livres, para que o filtro
/// de portas do proxy público não esconda o filtro de endereços.
async fn local_target() -> (tokio::net::TcpListener, bool) {
    for port in [443u16, 80] {
        if let Ok(l) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
            return (l, true);
        }
    }
    (
        tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(),
        false,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_phone_proxy_never_reaches_loopback_or_the_lan() {
    let limiter = BandwidthLimiter::start(BandwidthProfile::Unlimited, 0, 0, 0).await;
    let proxy_port = limiter.port().expect("proxy local");
    let desktop = basic(&limiter.proxy_url().unwrap());
    let phone = basic(&limiter.public_proxy().unwrap());

    let (listener, well_known) = local_target().await;
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = listener.accept().await {
            let _ = s
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\nALVO-LOCAL")
                .await;
        }
    });

    // Sem credencial ou com uma errada: 407.
    let none = ask(
        proxy_port,
        format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\nHost: x\r\n\r\n"),
    )
    .await;
    assert!(none.starts_with("HTTP/1.1 407"), "{none}");
    let wrong = ask(
        proxy_port,
        connect(&format!("127.0.0.1:{port}"), "Basic bW9iaWxlOnh4"),
    )
    .await;
    assert!(wrong.starts_with("HTTP/1.1 407"), "{wrong}");

    // Controle: o desktop alcança o alvo, então ele existe e responde pelo proxy.
    let control = ask(proxy_port, connect(&format!("127.0.0.1:{port}"), &desktop)).await;
    assert!(control.contains("200 Connection Established"), "{control}");

    // O celular não alcança o alvo por nenhuma grafia do endereço. Só literais e `localhost`:
    // grafias como `127.1` ou `0x7f000001` podem virar consulta DNS fora da máquina, e o filtro
    // vale para o endereço já resolvido de qualquer forma.
    let mut targets = vec![
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
        format!("[::ffff:127.0.0.1]:{port}"),
        format!("[::ffff:7f00:1]:{port}"),
        format!("0.0.0.0:{port}"),
        format!("[::]:{port}"),
        format!("[64:ff9b::7f00:1]:{port}"),
        format!("[2002:7f00:1::]:{port}"),
        "169.254.169.254:80".into(),
        "10.0.0.1:443".into(),
        "172.16.0.1:443".into(),
        "192.168.0.1:443".into(),
        "100.64.0.1:443".into(),
        "[fe80::1]:443".into(),
        "[fd00::1]:443".into(),
    ];
    if !well_known {
        eprintln!("443 e 80 ocupadas: o filtro de portas também atua no alvo local");
    }
    targets.dedup();
    for target in &targets {
        let answer = ask(proxy_port, connect(target, &phone)).await;
        assert!(
            !answer.contains("200 Connection Established") && !answer.contains("ALVO-LOCAL"),
            "o celular abriu um túnel para {target}: {answer}"
        );
    }
    // Pedido absoluto (proxy HTTP simples), com e sem nome.
    for target in [format!("127.0.0.1:{port}"), format!("localhost:{port}")] {
        let get = format!(
            "GET http://{target}/ HTTP/1.1\r\nHost: {target}\r\nProxy-Authorization: {phone}\r\n\r\n"
        );
        let answer = ask(proxy_port, get).await;
        assert!(
            !answer.contains("ALVO-LOCAL"),
            "GET para {target}: {answer}"
        );
    }
    // Duas credenciais no mesmo pedido: a do celular mantém a restrição.
    let both = format!(
        "CONNECT 127.0.0.1:{port} HTTP/1.1\r\nProxy-Authorization: {phone}\r\nProxy-Authorization: {desktop}\r\n\r\n"
    );
    let answer = ask(proxy_port, both).await;
    assert!(!answer.contains("200 Connection Established"), "{answer}");
}
