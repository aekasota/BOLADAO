#!/usr/bin/env bash
# Checks the macOS packages the way a person uses them: mounts the .dmg, copies the app out of it,
# opens it on each processor it claims to support and asks each engine it carries for its version.
#
#   test-macos-package.sh <Boladao-macos.dmg> <Boladao-macos.app.tar.gz>
#
# What it proves, in this order:
#   1. the .dmg mounts and has the app and the shortcut to Applications;
#   2. the app is universal and its ad-hoc signature is valid, in the .dmg and in the archive the
#      automatic update installs, and both carry the same program;
#   3. on Apple Silicon and, through Rosetta, on Intel: the app opens, its window appears, and
#      yt-dlp, Deno and FFmpeg are extracted for that processor and answer.
#
# It opens the app with the profile of whoever runs it, so it refuses a Mac that already has one.
# Written for the bash 3.2 of macOS.
#
# Environment: OUT_DIR   where the screenshots and logs go (default: package-test/macos)
#              WAIT      seconds to wait for the process, the window and the engines (default: 180)
set -euo pipefail

[ $# = 2 ] || { sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2; }
DMG="$1"
ARCHIVE="$2"
WAIT="${WAIT:-180}"
OUT="${OUT_DIR:-package-test/macos}"
PROFILE="$HOME/Library/Application Support/Boladao"
WEBKIT="$HOME/Library/WebKit/br.boladao.desktop"
WORK="$(mktemp -d)"
mkdir -p "$OUT" "$WORK/dmg" "$WORK/app" "$WORK/update"
OUT="$(cd "$OUT" && pwd)" # `open` starts the app from another folder

if [ -e "$PROFILE" ] || [ -e "$WEBKIT" ]; then
  echo "This Mac already has a Boladão profile ($PROFILE); the test would change it." >&2
  exit 2
fi

step() { printf '\n== %s\n' "$1"; }
ok() { printf '   ok: %s\n' "$1"; }
# Shown on the page of the run when it is GitHub's.
warn() { printf '%s%s\n' "${GITHUB_ACTIONS:+::warning::}" "$1"; }
fail() {
  printf '%sFAILED: %s\n' "${GITHUB_ACTIONS:+::error::}" "$1"
  screencapture -x "$OUT/failure.png" 2>/dev/null || true
  tail -n 40 "$OUT"/app-*.log 2>/dev/null || true
  cp "$HOME"/Library/Logs/DiagnosticReports/boladao* "$OUT/" 2>/dev/null || true
  exit 1
}
# Every second until the command works, up to WAIT seconds.
wait_for() {
  local left="$WAIT"
  until "$@"; do
    left=$((left - 1))
    [ "$left" -gt 0 ] || return 1
    sleep 1
  done
}
app_pid() { pgrep -x boladao | head -n 1; }
running() { [ -n "$(app_pid)" ]; }
gone() { ! running; }
finish() {
  pkill -KILL -x boladao 2>/dev/null || true
  hdiutil detach "$WORK/dmg" -force >/dev/null 2>&1 || true
  rm -rf "$WORK"
}
trap finish EXIT

step "Disk image"
mount_dmg() { hdiutil attach -nobrowse -readonly -mountpoint "$WORK/dmg" "$DMG" >"$OUT/hdiutil.log" 2>&1; }
# "Resource busy" now and then, as when it is made.
mount_dmg || { sleep 10; mount_dmg; } || { cat "$OUT/hdiutil.log"; fail "the .dmg does not mount"; }
[ -L "$WORK/dmg/Applications" ] || fail "no shortcut to Applications to drag the app to"
ditto "$WORK/dmg/"*.app "$WORK/app/Boladão.app" || fail "no app in the .dmg"
tar -xzf "$ARCHIVE" -C "$WORK/update"
APP="$WORK/app/Boladão.app"
PROGRAM="$APP/Contents/MacOS/boladao"
ok "mounted, app copied"

step "Universal and signed"
for app in "$APP" "$WORK/update/"*.app; do
  program="$app/Contents/MacOS/boladao"
  lipo "$program" -verify_arch arm64 x86_64 || fail "not universal: $(lipo -archs "$program")"
  codesign --verify --deep --strict --verbose=2 "$app" || fail "invalid signature"
  codesign --display --verbose=2 "$app" 2>&1 | grep -q '^Signature=adhoc$' || fail "not signed ad hoc"
done
cmp "$PROGRAM" "$WORK/update/"*.app/Contents/MacOS/boladao || fail "the .dmg and the update carry different programs"
ok "$(lipo -archs "$PROGRAM"), ad-hoc signature valid in both packages"

# One line per window of a process on the screen (id, width, height), and the total of all of them.
cat >"$WORK/windows.swift" <<'SWIFT'
import CoreGraphics
let pid = Int(CommandLine.arguments[1])!
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for window in all where window[kCGWindowOwnerPID as String] as? Int == pid {
  guard window[kCGWindowLayer as String] as? Int == 0,
    let bounds = window[kCGWindowBounds as String] as? [String: Any],
    let id = window[kCGWindowNumber as String] as? Int,
    let width = bounds["Width"] as? Int, let height = bounds["Height"] as? Int
  else { continue }
  print("window", id, width, height)
}
print("screen", all.count)
SWIFT
swiftc "$WORK/windows.swift" -o "$WORK/windows"

ENGINES="$PROFILE/bin"
YTDLP=
engines() {
  YTDLP="$(find "$ENGINES/ytdlp/versions" -maxdepth 2 -type f -name 'yt-dlp*' -perm -100 2>/dev/null | head -n 1)"
  [ -n "$YTDLP" ] && [ -x "$ENGINES/deno/deno" ] && [ -x "$ENGINES/ffmpeg/ffmpeg" ] && [ -x "$ENGINES/ffmpeg/ffprobe" ]
}
window() {
  WINDOW="$("$WORK/windows" "$(app_pid)" | sed -n 's/^window //p' | head -n 1)"
  [ -n "$WINDOW" ]
}

test_on() {
  local arch="$1" log="$OUT/app-$1.log" pid id width height engine answer
  step "Open on $arch"
  open -n --arch "$arch" --stdout "$log" --stderr "$log" "$APP" || fail "macOS refused to open it"
  wait_for running || fail "the process never started"
  pid="$(app_pid)"
  if wait_for window; then
    read -r id width height <<<"$WINDOW"
    if [ "$width" -lt 600 ] || [ "$height" -lt 400 ]; then fail "window of $width x $height"; fi
    ok "window of $width x $height"
  elif running && [ "$("$WORK/windows" "$pid" | sed -n 's/^screen //p')" = 0 ]; then
    # Nothing at all on the screen: this session has none, and that says nothing about the app.
    id=
    warn "This machine has no screen session: on $arch only the process and the engines were checked."
  else
    fail "no window after $WAIT s"
  fi

  wait_for engines || fail "engines not extracted: $(ls "$ENGINES" 2>&1)"
  for engine in "$YTDLP" "$ENGINES/deno/deno" "$ENGINES/ffmpeg/ffmpeg" "$ENGINES/ffmpeg/ffprobe"; do
    lipo "$engine" -verify_arch "$arch" || fail "$(basename "$engine") is $(lipo -archs "$engine"), not $arch"
    case "$engine" in *ffmpeg/*) answer=-version ;; *) answer=--version ;; esac
    answer="$("$engine" "$answer" 2>&1)" || fail "$(basename "$engine"): $answer"
    ok "$(basename "$engine"): $(printf '%s\n' "$answer" | head -n 1)"
  done

  # The interface writes this once the page ran and the app answered it.
  if [ -n "$id" ]; then
    if WAIT=60 wait_for grep -raqs 'boladao\.notifications\.1\.initialized' "$WEBKIT"; then
      ok "interface loaded"
    else
      warn "On $arch the interface left no sign of having loaded; check window-$arch.png."
    fi
    screencapture -x -o -l "$id" "$OUT/window-$arch.png" || screencapture -x "$OUT/window-$arch.png" || true
  fi
  sleep 10
  [ "$(app_pid)" = "$pid" ] || fail "it closed by itself"
  ok "still running"

  kill -TERM "$pid"
  WAIT=30 wait_for gone || fail "it does not end"
  # Created by this test: neither existed when it started, and the next processor starts clean.
  rm -rf "$PROFILE" "$WEBKIT"
}

test_on arm64
if arch -x86_64 /usr/bin/true 2>/dev/null; then
  test_on x86_64
else
  warn "No Rosetta on this machine: the Intel half was not opened."
fi
step "All good"
