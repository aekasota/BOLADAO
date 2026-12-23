use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct VendorEntry {
    version: String,
    sha256: String,
}

fn collect_files_sorted(root: &Path, cur: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(cur)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let p = entry.path();
        if p.is_dir() {
            collect_files_sorted(root, &p, out)?;
        } else if p.is_file() {
            out.push(p.strip_prefix(root).unwrap().to_path_buf());
        }
    }
    Ok(())
}

fn pack_component(
    key: &str,
    src_dir: &Path,
    entry: &VendorEntry,
    out_dir: &Path,
    threads: u32,
) -> (usize, u64, String, PathBuf) {
    if !src_dir.exists() {
        panic!(
            "Motor {key} não encontrado em {}. Prepare os motores antes de compilar: \
             `powershell -File scripts/fetch-binaries.ps1` no Windows, \
             `python3 scripts/fetch-binaries.py` no Linux e no macOS.",
            src_dir.display()
        );
    }

    // Never label a stale local engine with a newer manifest version.
    let installed = fs::read_to_string(src_dir.join(".version")).unwrap_or_default();
    assert_eq!(
        installed.trim_start_matches('\u{feff}').trim(),
        entry.version,
        "Motor {key} desatualizado. Execute scripts/fetch-binaries.ps1 ou scripts/fetch-binaries.py antes de compilar."
    );
    let mut rel_files = Vec::new();
    collect_files_sorted(src_dir, src_dir, &mut rel_files)
        .unwrap_or_else(|e| panic!("Falha ao listar {}: {e}", src_dir.display()));

    let mut total_bytes = 0u64;
    for rel in &rel_files {
        let meta = fs::metadata(src_dir.join(rel)).unwrap();
        total_bytes += meta.len();
    }
    let file_count = rel_files.len();

    let archive_path = out_dir.join(format!("{key}.tar.zst"));
    let stamp_path = out_dir.join(format!("{key}.stamp"));
    // Level 19 takes minutes and only pays off in what is shipped; debug builds and tests use a
    // fast one. The level is in the stamp, so no build reuses an archive made at the other.
    let level = if env::var("PROFILE").as_deref() == Ok("release") {
        19
    } else {
        3
    };
    let expected_stamp = format!(
        "{}:{}:{}:{}:zstd{level}",
        entry.version, entry.sha256, file_count, total_bytes
    );

    let up_to_date = archive_path.exists()
        && stamp_path.exists()
        && fs::read_to_string(&stamp_path)
            .map(|s| s.trim() == expected_stamp)
            .unwrap_or(false);

    if !up_to_date {
        let tmp_archive = out_dir.join(format!("{key}.tar.zst.tmp"));
        {
            let file = File::create(&tmp_archive)
                .unwrap_or_else(|e| panic!("Erro criando {}: {e}", tmp_archive.display()));
            let buf = BufWriter::with_capacity(1024 * 1024, file);
            let mut zstd_enc = zstd::stream::write::Encoder::new(buf, level)
                .expect("Falha iniciando encoder zstd");
            let _ = zstd_enc.multithread(threads);
            {
                let mut tar_builder = tar::Builder::new(zstd_enc);
                for rel in &rel_files {
                    let full = src_dir.join(rel);
                    // Normalize tar internal paths to forward slashes
                    let tar_rel = rel
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().into_owned())
                        .collect::<Vec<_>>()
                        .join("/");
                    tar_builder
                        .append_path_with_name(&full, &tar_rel)
                        .unwrap_or_else(|e| panic!("Erro adicionando {tar_rel} ao tar: {e}"));
                }
                let zstd_enc = tar_builder.into_inner().expect("Erro finalizando tar");
                let mut buf = zstd_enc.finish().expect("Erro finalizando compressão zstd");
                buf.flush().unwrap();
            }
        }
        if archive_path.exists() {
            let _ = fs::remove_file(&archive_path);
        }
        fs::rename(&tmp_archive, &archive_path).expect("Erro movendo arquivo tar.zst final");
        fs::write(&stamp_path, &expected_stamp).expect("Erro gravando stamp");
    }

    // Compute SHA-256 of the compressed archive (cached in .sha256 alongside stamp)
    let sha_cache_path = out_dir.join(format!("{key}.archive_sha256"));
    let archive_sha = if up_to_date && sha_cache_path.exists() {
        fs::read_to_string(&sha_cache_path)
            .unwrap_or_default()
            .trim()
            .to_string()
    } else {
        let mut hasher = Sha256::new();
        let mut f = File::open(&archive_path).unwrap();
        let mut chunk = vec![0u8; 256 * 1024];
        loop {
            let n = f.read(&mut chunk).unwrap();
            if n == 0 {
                break;
            }
            hasher.update(&chunk[..n]);
        }
        let hex_digest = hex::encode(hasher.finalize());
        let _ = fs::write(&sha_cache_path, &hex_digest);
        hex_digest
    };

    (file_count, total_bytes, archive_sha, archive_path)
}

/// The phone page is embedded from `build-mobile` (`npm run build:mobile`). A release without it
/// would serve the phone an empty page, so it does not build; debug builds and tests go on with an
/// empty folder.
fn require_mobile_page(dir: &Path, profile: &str) {
    if profile == "release" && !dir.join("index.html").is_file() {
        panic!(
            "Página do celular ausente: {} não existe. Rode `npm run build:mobile` (ou \
             `npm run build`) antes do build de release.",
            dir.join("index.html").display()
        );
    }
    fs::create_dir_all(dir).unwrap_or_else(|e| panic!("Erro criando {}: {e}", dir.display()));
}

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let repo_root = manifest_dir.parent().unwrap();
    let mobile_page = repo_root.join("build-mobile");
    println!("cargo:rerun-if-changed={}", mobile_page.display());
    require_mobile_page(&mobile_page, &env::var("PROFILE").unwrap_or_default());

    // When this build was made: the updater refuses packages signed before it, since the version
    // in latest.json is not signed (F11-3). A reproducible build passes SOURCE_DATE_EPOCH.
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    let built = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0)
        });
    println!("cargo:rustc-env=BOLADAO_BUILD_UNIX={built}");
    // Windows keeps its engines in vendor/bin (scripts/fetch-binaries.ps1); Linux and macOS in
    // vendor/bin/<target>, described by vendor/<target>.json (scripts/fetch-binaries.py).
    let vendor = repo_root.join("vendor");
    let target = env::var("TARGET").unwrap();
    let (vendor_manifest_path, vendor_bin_dir) = if target.contains("windows") {
        (vendor.join("manifest.json"), vendor.join("bin"))
    } else {
        (
            vendor.join(format!("{target}.json")),
            vendor.join("bin").join(&target),
        )
    };

    println!("cargo:rerun-if-changed={}", vendor_manifest_path.display());
    println!(
        "cargo:rerun-if-changed={}",
        vendor_bin_dir.join("ytdlp").join(".version").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        vendor_bin_dir.join("deno").join(".version").display()
    );
    println!(
        "cargo:rerun-if-changed={}",
        vendor_bin_dir.join("ffmpeg").join(".version").display()
    );

    let raw_manifest = fs::read_to_string(&vendor_manifest_path).unwrap_or_else(|e| {
        panic!(
            "Não foi possível ler {}: {e}",
            vendor_manifest_path.display()
        )
    });
    let entries: BTreeMap<String, VendorEntry> = serde_json::from_str(&raw_manifest)
        .unwrap_or_else(|e| panic!("{} inválido: {e}", vendor_manifest_path.display()));

    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let threads = std::thread::available_parallelism()
        .map(|n| n.get() as u32)
        .unwrap_or(4);

    let mut generated = String::new();
    generated.push_str("// Auto-generated by build.rs — do not edit.\n");
    generated.push_str("#[derive(Debug, Clone, Copy, serde::Serialize)]\n");
    generated.push_str("pub struct EmbeddedComponentMeta {\n");
    generated.push_str("    pub key: &'static str,\n");
    generated.push_str("    pub version: &'static str,\n");
    generated.push_str("    pub source_sha256: &'static str,\n");
    generated.push_str("    pub archive_sha256: &'static str,\n");
    generated.push_str("    pub file_count: usize,\n");
    generated.push_str("    pub total_bytes: u64,\n");
    generated.push_str("    pub compressed_bytes: u64,\n");
    generated.push_str("}\n\n");

    let mut const_list = Vec::new();
    for key in ["ytdlp", "deno", "ffmpeg"] {
        let entry = entries.get(key).unwrap_or_else(|| {
            panic!(
                "Componente {key} ausente em {}",
                vendor_manifest_path.display()
            )
        });
        let src_dir = vendor_bin_dir.join(key);
        let (file_count, total_bytes, archive_sha, archive_path) =
            pack_component(key, &src_dir, entry, &out_dir, threads);
        let compressed_bytes = fs::metadata(&archive_path).unwrap().len();
        let upper = key.to_uppercase();
        generated.push_str(&format!(
            "pub const EMBEDDED_{upper}_META: EmbeddedComponentMeta = EmbeddedComponentMeta {{\n    key: \"{key}\",\n    version: \"{}\",\n    source_sha256: \"{}\",\n    archive_sha256: \"{archive_sha}\",\n    file_count: {file_count},\n    total_bytes: {total_bytes},\n    compressed_bytes: {compressed_bytes},\n}};\n\n",
            entry.version, entry.sha256
        ));
        const_list.push(format!("EMBEDDED_{upper}_META"));
    }

    generated.push_str(&format!(
        "pub const EMBEDDED_MANIFEST: [EmbeddedComponentMeta; 3] = [{}];\n",
        const_list.join(", ")
    ));

    fs::write(out_dir.join("embedded_manifest.rs"), generated)
        .expect("Falha escrevendo embedded_manifest.rs");

    // Tauri embeds the Common Controls v6 manifest only in the binaries. Integration tests that
    // reach Tauri code import `TaskDialogIndirect` too, and without the manifest Windows refuses
    // to start them (STATUS_ENTRYPOINT_NOT_FOUND).
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let test_manifest = out_dir.join("tests.manifest");
        fs::write(&test_manifest, COMMON_CONTROLS_MANIFEST)
            .expect("Falha escrevendo tests.manifest");
        println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
        println!(
            "cargo:rustc-link-arg-tests=/MANIFESTINPUT:{}",
            test_manifest.display()
        );
        // The lib's own unit tests take no `-tests` link argument, and whether they import
        // `TaskDialogIndirect` depends on which parts of the dialog plugin the linker pulls in, so
        // any change elsewhere could stop them from starting. Loading comctl32 on first use instead
        // lets every debug binary start; the dialogs of the app, which carries Tauri's manifest,
        // still get Common Controls v6. Release binaries are left as they are.
        // Cargo has no link argument for the lib's unit tests alone, so this reaches every debug
        // target; the ones that never call comctl32 (the empty test harness of `main.rs`) would
        // warn LNK4199, which only says the delay-load had nothing to do there.
        if env::var("PROFILE").as_deref() == Ok("debug") {
            println!("cargo:rustc-link-arg=/DELAYLOAD:comctl32.dll");
            println!("cargo:rustc-link-arg=/IGNORE:4199");
            println!("cargo:rustc-link-lib=delayimp");
        }
    }

    tauri_build::build();
}

const COMMON_CONTROLS_MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*" />
    </dependentAssembly>
  </dependency>
</assembly>
"#;
