//! F11 · Red team dos argumentos extras do yt-dlp (`src/args/mod.rs`).
//!
//! - lista de bloqueio: prefixos, `=valor`, curtas agrupadas, aspas, maiúsculas, unicode, `--`
//!   no meio e opções de configuração;
//! - oráculo: o yt-dlp real de `vendor/bin/ytdlp` diz quais curtas levam valor, e o Boladão
//!   precisa ler cada grupo (`-xo`) do mesmo jeito. Só opções que não usam a rede: nenhum teste
//!   passa uma URL, `-U` ou `-h`;
//! - comando equivalente: nenhuma senha, cabeçalho, token ou credencial do proxy aparece.
//!
//! Cada prova de vulnerabilidade da F11 nasceu com `#[ignore]` e falhava enquanto o defeito
//! existia; corrigido pelo dono, ela perdeu o `#[ignore]` e virou guarda de regressão.

use boladao_lib::args::{format_equivalent_command, split_extra_args, validate_extra_args};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Como a fila decide: o texto vira tokens como nos Ajustes e cada token passa pela lista.
fn blocked(text: &str) -> bool {
    match split_extra_args(text) {
        Ok(tokens) => validate_extra_args(&tokens).is_err(),
        // Aspas abertas nunca chegam ao yt-dlp.
        Err(_) => true,
    }
}

#[test]
fn every_bypass_attempt_on_the_blocklist_is_refused() {
    let attempts = [
        // Execução de programa e o que a habilita.
        "--exec calc",
        "--exec=calc",
        "--exe calc",
        "--ex=calc",
        "--EXEC calc",
        "--Exec=calc",
        "\"--exec\" calc",
        "'--exec' calc",
        "--ex\"ec\" calc",
        "--ex'e'c calc",
        "   --exec    calc",
        "\u{a0}--exec calc",
        "--exec-before-download calc",
        "--exec-b calc",
        "--alias x --exec",
        "--al x",
        "--netrc-cmd calc",
        "--netrc-c calc",
        "--js-runtimes node:C:\\evil.exe",
        "--js-r node",
        "--downloader C:\\evil.exe",
        "--external-downloader C:\\evil.exe",
        "--downloader-args x",
        "--ppa ffmpeg:-y",
        "--postprocessor-args x",
        "--use-postprocessor X",
        "--ffmpeg-location C:\\evil",
        "--plugin-dirs C:\\x",
        // Arquivos de configuração e listas locais.
        "--config-location x.conf",
        "--config-locations x.conf",
        "--config-loc x.conf",
        "--conf x.conf",
        "--load-info-json x.json",
        "--load x.json",
        "-a lista.txt",
        "-xa lista.txt",
        "-ilista.txt -a x",
        "--batch-file=lista.txt",
        // Contas e cookies.
        "--cookies c.txt",
        "--cookies=c.txt",
        "--cookies-from-browser chrome",
        "--cookies-f chrome",
        "--netrc",
        "-n",
        "-xn",
        "--netrc-location x",
        // Saída, proxy e motor.
        "-o C:\\Windows\\x",
        "-xo C:\\x",
        "-o%(title)s",
        "-P C:\\",
        "-Phome:C:\\",
        "--paths home:C:\\",
        "--proxy http://x",
        "--proxy=",
        "--geo-verification-proxy x",
        "--enable-file-urls",
        "-U",
        "-vU",
        "--update",
        "--update-to nightly",
        "--rm-cache-dir",
        "--cache-dir x",
        "--download-archive x",
        // O que o Boladão lê da saída.
        "--print filename",
        "--print=filename",
        "-O title",
        "-xO title",
        "--print-to-file x y",
        "--newline",
        "--no-progress",
        "--progress-template x",
        "--encoding x",
        "--color always",
        "--compat-options all",
        "--write-link",
        "--write-desktop-link",
        // Cabeçalhos com cookies no log e código buscado na web.
        "--print-traffic",
        "--print-t",
        "--remote-components ejs:github",
        "--remote-components=ejs:npm",
        "--remote ejs:github",
        // Terminar sem baixar nada.
        "-j",
        "-J",
        "-F",
        "-g",
        "-s",
        "-qs",
        "--simulate",
        "--skip-download",
        "--get-url",
        "--get-title",
        // Fim das opções no meio: a URL vira argumento solto.
        "--",
        "-f best -- https://x",
    ];
    let passed = attempts
        .iter()
        .filter(|a| !blocked(a))
        .copied()
        .collect::<Vec<_>>();
    assert!(passed.is_empty(), "passaram pela lista: {passed:?}");
}

#[test]
fn ordinary_extras_keep_working() {
    for ok in [
        "-f bestaudio",
        "-S res:720",
        "-x",
        "--progress",
        "--embed-thumbnail",
        "--sponsorblock-remove sponsor",
        "--add-header \"User-Agent: Foo Bar\"",
        "-fo",
        "-x -f ba",
        "-t mp3",
        "--no-cookies",
        "--no-exec",
    ] {
        assert!(!blocked(ok), "bloqueou um extra legítimo: {ok}");
    }
    assert_eq!(
        split_extra_args("--add-header \"User-Agent: Foo Bar\"").unwrap(),
        ["--add-header", "User-Agent: Foo Bar"]
    );
}

#[test]
fn hidden_short_options_are_refused_too() {
    // F11-9, corrigida pela F6: `-e` é o atalho oculto (SUPPRESS_HELP) de `--get-title`, já
    // proibido; o yt-dlp só imprime o título e o job termina sem arquivo.
    assert!(blocked("-e"), "-e");
    assert!(blocked("-xe"), "-xe");
}

/// O yt-dlp que esta cópia do projeto baixou: em `vendor/bin` no Windows e na pasta do próprio
/// sistema, dentro dela, no Linux e no macOS.
fn ytdlp() -> Option<PathBuf> {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("vendor")
        .join("bin");
    let arch = std::env::consts::ARCH;
    let (folder, exe) = match std::env::consts::OS {
        "linux" => (vendor.join(format!("{arch}-unknown-linux-gnu")), "yt-dlp"),
        "macos" => (vendor.join(format!("{arch}-apple-darwin")), "yt-dlp"),
        _ => (vendor, "yt-dlp.exe"),
    };
    let path = folder.join("ytdlp").join(exe);
    path.is_file().then_some(path)
}

/// O que o yt-dlp responde a uma linha sem URL: ele analisa as opções e para no aviso de uso,
/// sem tocar na rede.
fn ytdlp_says(exe: &Path, args: &[&str]) -> String {
    let out = Command::new(exe)
        .arg("--ignore-config")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("yt-dlp roda");
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn short_bundles_are_read_like_ytdlp_reads_them() {
    let Some(exe) = ytdlp() else {
        eprintln!("yt-dlp ausente em vendor/bin: oráculo pulado");
        return;
    };
    // Letras que a lista proíbe sozinhas, mais `U` (atualiza pela rede) e `h` (ajuda).
    let skip = "oOPaUnsjJFgh";
    let letters = ('a'..='z')
        .chain('A'..='Z')
        .chain('0'..='9')
        .filter(|c| !skip.contains(*c))
        .collect::<Vec<_>>();
    let answers = std::thread::scope(|scope| {
        letters
            .chunks(8)
            .map(|group| {
                let exe = exe.clone();
                scope.spawn(move || {
                    group
                        .iter()
                        .map(|c| (*c, ytdlp_says(&exe, &[&format!("-{c}")])))
                        .collect::<Vec<_>>()
                })
            })
            .collect::<Vec<_>>()
            .into_iter()
            .flat_map(|h| h.join().expect("oráculo"))
            .collect::<Vec<_>>()
    });
    let mut mismatches = vec![];
    let mut known = vec![];
    for (c, said) in answers {
        if said.contains("no such option") {
            continue;
        }
        known.push(c);
        let takes_value = said.contains("requires 1 argument");
        // `-<c>o`: se `c` leva valor, o `o` é esse valor (permitido); senão, é `-o` (proibido).
        let allowed = !blocked(&format!("-{c}o"));
        if allowed != takes_value {
            mismatches.push((c, takes_value, allowed));
        }
    }
    assert!(
        known.len() >= 15,
        "o oráculo não reconheceu as curtas: {known:?}"
    );
    assert!(
        mismatches.is_empty(),
        "curtas lidas de outro jeito (letra, leva valor no yt-dlp, Boladão permite -<letra>o): {mismatches:?}"
    );
}

#[test]
fn the_closed_options_are_real_ytdlp_options() {
    let Some(exe) = ytdlp() else {
        eprintln!("yt-dlp ausente em vendor/bin: oráculo pulado");
        return;
    };
    let accepted = |args: &[&str]| {
        let said = ytdlp_says(&exe, args);
        !said.contains("no such option") && said.contains("--help")
    };
    // Opções reais (o yt-dlp aceita e para no aviso de URL) que a lista agora fecha:
    // `-e` é a F11-9, corrigida pela F6.
    for args in [
        &["-e"][..],
        &["--print-traffic"],
        &["--remote-components", "ejs:github"],
    ] {
        assert!(blocked(&args.join(" ")), "{args:?}");
        assert!(accepted(args), "{args:?}");
    }
    // Uma opção que não existe é recusada pelo próprio yt-dlp: o oráculo distingue os casos.
    assert!(ytdlp_says(&exe, &["--no-ignore-config"]).contains("no such option"));
}

#[test]
fn the_equivalent_command_never_shows_a_secret() {
    const SECRET: &str = "s3cr3t";
    let cases: &[&[&str]] = &[
        &["--password", SECRET],
        &["--password=s3cr3t"],
        &["--pass", SECRET],
        &["--passw=s3cr3t"],
        &["-p", SECRET],
        &["-ps3cr3t"],
        &["-vp", SECRET],
        &["-vps3cr3t"],
        &["-u", SECRET],
        &["--username=s3cr3t"],
        &["--user", SECRET],
        &["--twofactor", SECRET],
        &["-2", SECRET],
        &["--video-password", SECRET],
        &["--ap-password=s3cr3t"],
        &["--ap-username", SECRET],
        &["--client-certificate-password", SECRET],
        &["--add-header", "Authorization: Bearer s3cr3t"],
        &["--add-headers=Cookie:SID=s3cr3t"],
        &["--extractor-args", "youtube:po_token=web+s3cr3t"],
        &["--cookies", "C:\\Users\\s3cr3t\\c.txt"],
        &["--proxy", "http://b_0011:s3cr3t@127.0.0.1:5000"],
        &["https://user:s3cr3t@www.youtube.com/watch?v=abc&token=s3cr3t#s3cr3t"],
        &["--referer", "https://x.example/?sig=s3cr3t"],
        &["--sponsorblock-api", "https://u:s3cr3t@sb.example/"],
    ];
    for case in cases {
        let args = case.iter().map(OsString::from).collect::<Vec<_>>();
        let shown = format_equivalent_command(Path::new("yt-dlp"), &args, true);
        assert!(!shown.contains(SECRET), "vazou {case:?}: {shown}");
    }
}
