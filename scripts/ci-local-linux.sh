#!/usr/bin/env bash
# Linux half of scripts/ci-local.ps1, which calls it inside WSL. Runs the Linux steps of ci.yml
# (extracted by the .ps1, never copied here) on a copy of the tree in the WSL disk, and the Rust
# tests once more with TMPDIR behind a symbolic link, as on macOS.
#
# Contract with the .ps1, which starts this script in <folder>/passos:
#   ../linux/          the tree to check, exactly the files git would publish
#   linux.passos       one step per line: file, kind, job, id, conditions, name (separated by tabs)
#   ../logs/<part>.tsv the results: part, step, status, seconds, log, message
#
# Everything created here lives in ~/boladao-ci-local. Nothing is installed.
PASTA="$(dirname "$PWD")"
RAIZ="$HOME/boladao-ci-local"
ARVORE="$RAIZ/boladao"
CARGO_CASA="${CARGO_HOME:-$HOME/.cargo}"
RUSTUP_CASA="${RUSTUP_HOME:-$HOME/.rustup}"
PASSO=0

# A non-interactive shell does not load what rustup and nvm add to the profile.
[ -f "$CARGO_CASA/env" ] && . "$CARGO_CASA/env"
command -v node > /dev/null || { [ -s "$HOME/.nvm/nvm.sh" ] && . "$HOME/.nvm/nvm.sh"; }
# WSL appends the Windows PATH. A runner has no such thing, and node.exe would pass for node.
PATH="$(printf '%s' "$PATH" | tr ':' '\n' | grep -v '^/mnt/' | paste -sd: -)"
set -uo pipefail

# anotar <part> <step> <status> <seconds> <log> <message>
anotar() { printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$@" >> "$PASTA/logs/$1.tsv"; }

# exigir <part> <command>=<what to install>...: records what is missing and returns 1.
exigir() {
  local parte="$1" item faltou=0
  shift
  for item in "$@"; do
    command -v "${item%%=*}" > /dev/null && continue
    anotar "$parte" "falta ${item%%=*} no WSL" faltou 0 - "${item#*=}"
    faltou=1
  done
  return "$faltou"
}

exigir_rust() {
  local rust="Instale o Rust no WSL: https://rustup.rs"
  exigir "$1" "rustup=$rust" "cargo=$rust" || return 1
  if ! rustup toolchain list | grep -q '^stable'; then
    anotar "$1" "falta o Rust stable no WSL" faltou 0 - "Rode no WSL: rustup toolchain install stable"
    return 1
  fi
  # 1.97: older ones ignore CARGO_BUILD_WARNINGS, and warnings would pass in silence.
  if [ "$(cargo +stable -V | cut -d. -f2)" -ge 97 ]; then
    rustup check 2> /dev/null | grep -qi '^stable.*update available' &&
      echo "  aviso: há um Rust stable mais novo, que é o do CI. Rode no WSL: rustup update stable"
    return 0
  fi
  anotar "$1" "Rust antigo no WSL" faltou 0 - "O CI usa o Rust stable mais novo. Rode no WSL: rustup update stable"
  return 1
}

# Compares contents and leaves a file that changed with the current time: Cargo decides what to
# rebuild by date, and a tree older than the last build would otherwise look up to date.
sincronizar() {
  mkdir -p "$ARVORE" "$RAIZ/bin"
  rm -rf "$RAIZ/home" "$RAIZ/tmp"
  mkdir -p "$RAIZ/home" "$RAIZ/tmp"
  rsync -r --checksum --delete --chmod=D755,F644 \
    --exclude=/.git --exclude=/node_modules --exclude=/build-web --exclude=/build-mobile \
    --exclude=/vendor/bin --exclude=/vendor/cache --exclude=/src-tauri/target --exclude=/src-tauri/gen \
    "$PASTA/linux/" "$ARVORE/"
}

# rodar <part> <name> <command>...: runs it in the tree with a runner's environment. No display, no
# session bus, no GPU, no Windows interop, and an empty HOME, so no test reaches the real profile.
rodar() {
  local parte="$1" nome="$2" inicio=$SECONDS estado=ok log
  shift 2
  PASSO=$((PASSO + 1))
  log="$parte-$(printf '%02d' "$PASSO").log"
  printf '  %-8s %s\n' "$parte" "$nome"
  (
    cd "$ARVORE" && env -i \
      HOME="$RAIZ/home" PATH="$RAIZ/bin:$PATH" USER="${USER:-runner}" LANG=C.UTF-8 CI=true CUDA_VISIBLE_DEVICES=-1 \
      CARGO_HOME="$CARGO_CASA" RUSTUP_HOME="$RUSTUP_CASA" RUSTUP_TOOLCHAIN=stable \
      CARGO_BUILD_JOBS="${BOLADAO_CI_JOBS:-4}" CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 \
      npm_config_cache="$HOME/.npm" GITHUB_WORKSPACE="$ARVORE" RUNNER_TEMP="$RAIZ/tmp" \
      GITHUB_OUTPUT="$RAIZ/tmp/saida" \
      "$@"
  ) > "$RAIZ/passo.log" 2>&1 < /dev/null || estado=falhou
  cp "$RAIZ/passo.log" "$PASTA/logs/$log"
  anotar "$parte" "$nome" "$estado" "$((SECONDS - inicio))" "$log" ""
  [ "$estado" = ok ]
}

# ci-local-macos.sh sources this file for the functions above.
[ "${BASH_SOURCE[0]}" = "$0" ] || return 0

exigir linux "rsync=No WSL: sudo apt-get install -y rsync" \
  "python3=No WSL: sudo apt-get install -y python3" \
  "node=Instale o Node 22 no WSL: https://nodejs.org" \
  "npm=Instale o npm no WSL (vem com o Node)" || exit 1
exigir_rust linux || exit 1
sincronizar || { anotar linux "copiar a árvore para o WSL" falhou 0 - "rsync falhou"; exit 1; }

# The job installs its libraries with sudo. Here that only checks them and says what is missing.
cat > "$RAIZ/bin/sudo" <<'EOF'
#!/bin/sh
[ "$1" = apt-get ] || { echo "O CI local não roda sudo: $*"; exit 1; }
shift
case " $* " in *" install "*) ;; *) exit 0 ;; esac
faltam=""
for pacote in "$@"; do
  case "$pacote" in install | -* | *::*) continue ;; esac
  dpkg-query -W -f='${Status}' "$pacote" 2> /dev/null | grep -q 'ok installed' || faltam="$faltam $pacote"
done
[ -z "$faltam" ] && exit 0
echo "error: faltam bibliotecas no WSL. Rode lá: sudo apt-get install -y$faltam"
exit 1
EOF
chmod +x "$RAIZ/bin/sudo"

# macOS keeps TMPDIR in /var/folders/…/T/, and /var is a link to /private/var.
LONGO="var/folders/zz/zyxvpxvq6csfxvn_n0000000000000/T"
mkdir -p "$RAIZ/tmp/private/$LONGO"
ln -s private/var "$RAIZ/tmp/var"

# actionlint looks for the root of a repository, and the copy has no .git of its own. It also runs
# shellcheck when there is one, as on the runner, and says nothing when there is not.
mkdir -p "$ARVORE/.git"
grep -q actionlint linux-*.sh && exigir linux "shellcheck=No WSL: sudo apt-get install -y shellcheck"

# The conditions of a step, already reduced by the .ps1. Returns 1 when the CI would skip it.
pode() {
  local condicao
  for condicao in $1; do
    case "$condicao" in
      success) [ "$quebrou" = 0 ] || return 1 ;;
      step:*) [[ "$passaram" == *" ${condicao#step:} "* ]] || return 1 ;;
    esac
  done
}

anterior=""
while IFS=$'\t' read -r arquivo tipo job id condicoes nome <&3; do
  [ "$job" = "$anterior" ] || { anterior="$job"; quebrou=0; passaram=" "; }
  if ! pode "$condicoes"; then
    anotar linux "$nome" pulado 0 - ""
    continue
  fi
  marca="$ARVORE/node_modules/.ci-local"
  trava="$(node -v) $(sha256sum < "$ARVORE/package-lock.json")"
  if [ "$tipo" = npm-ci ] && [ "$(cat "$marca" 2> /dev/null)" = "$trava" ]; then
    anotar linux "$nome" ok 0 - "em dia"
  elif rodar linux "$nome" bash "$PWD/$arquivo"; then
    [ "$tipo" = npm-ci ] && printf '%s' "$trava" > "$marca"
  else
    quebrou=1
    id=-
  fi
  passaram="$passaram$id "
  if [ "$tipo" = cargo-test ]; then
    rodar linux "$nome (TMPDIR por link simbólico)" env TMPDIR="$RAIZ/tmp/$LONGO/" bash "$PWD/$arquivo" || quebrou=1
  fi
done 3< linux.passos
exit 0
