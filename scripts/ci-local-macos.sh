#!/usr/bin/env bash
# macOS half of scripts/ci-local.ps1, which calls it inside WSL: type-checks both Mac targets, every
# target of the crate, with warnings as errors. It neither links nor runs anything, so the tests
# themselves only run on the CI's Mac.
#
# `cargo check` needs no Apple SDK. The C code of two dependencies (SQLite and objc2's exception
# helper) goes through stand-ins that only create the output file, and the engines are empty folders
# with the version build.rs expects.
. ./ci-local-linux.sh

exigir macos "rsync=No WSL: sudo apt-get install -y rsync" \
  "python3=No WSL: sudo apt-get install -y python3" || exit 1
exigir_rust macos || exit 1
sincronizar || { anotar macos "copiar a árvore para o WSL" falhou 0 - "rsync falhou"; exit 1; }

cat > "$RAIZ/bin/cc-de-mentira" <<'EOF'
#!/bin/sh
while [ $# -gt 0 ]; do
  case "$1" in -o) shift; : > "$1" ;; -o*) : > "${1#-o}" ;; esac
  shift
done
EOF
cat > "$RAIZ/bin/ar-de-mentira" <<'EOF'
#!/bin/sh
for arg in "$@"; do case "$arg" in *.a) : > "$arg" ;; esac; done
EOF
chmod +x "$RAIZ/bin/cc-de-mentira" "$RAIZ/bin/ar-de-mentira"
mkdir -p "$RAIZ/sdk"
# Tauri embeds the frontend at compile time. The type check only needs the folder to exist.
[ -f "$ARVORE/build-web/index.html" ] || { mkdir -p "$ARVORE/build-web"; echo '<!doctype html>' > "$ARVORE/build-web/index.html"; }

for alvo in aarch64-apple-darwin x86_64-apple-darwin; do
  if ! rustup target list --installed --toolchain stable | grep -qx "$alvo"; then
    anotar macos "falta o alvo $alvo" faltou 0 - "Rode no WSL: rustup target add --toolchain stable $alvo"
    continue
  fi
  for motor in ytdlp deno ffmpeg; do
    versao="$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1], encoding="utf-8"))[sys.argv[2]]["version"])' \
      "$ARVORE/vendor/$alvo.json" "$motor")"
    pasta="$ARVORE/vendor/bin/$alvo/$motor"
    mkdir -p "$pasta"
    [ "$(cat "$pasta/.version" 2> /dev/null)" = "$versao" ] || printf '%s' "$versao" > "$pasta/.version"
  done
  sufixo="${alvo//-/_}"
  rodar macos "Tipos de $alvo" env SDKROOT="$RAIZ/sdk" CARGO_BUILD_WARNINGS=deny \
    "CC_$sufixo=$RAIZ/bin/cc-de-mentira" "AR_$sufixo=$RAIZ/bin/ar-de-mentira" \
    cargo check --locked --manifest-path src-tauri/Cargo.toml --target "$alvo" --all-targets --keep-going
done
exit 0
