#!/usr/bin/env bash
# Installs a Linux package on a clean distribution, opens the app, checks it and uninstalls it.
#
#   test-linux-package.sh <distro> <folder>   on a machine with Docker: every package in <folder>
#                                             that fits the distro, each in its own clean container
#   test-linux-package.sh <package>           inside a clean distribution, as root (the call above
#                                             runs this one in the container)
#
# Distros: debian12 debian13 ubuntu22.04 ubuntu24.04 ubuntu26.04 mint22 fedora fedora-previous
#          opensuse opensuse-leap arch
#
# What it proves, in this order (the order matters: the tools of the test bring libraries that
# would hide what the package forgot to ask for):
#   1. the distro's own package manager installs it, and nothing else is needed;
#   2. no library is missing, neither to the program nor to the ones it only loads while running;
#   3. the menu entry and its icons are in place;
#   4. as an ordinary user with an empty home, the window opens, the interface loads and paints;
#   5. the engines are extracted and yt-dlp, Deno and FFmpeg answer, and a video plays;
#   6. closing the window ends every process, and uninstalling leaves no file behind.
#
# Environment: OUT_DIR   where the screenshot and the logs go (default: package-test/<distro>-<kind>)
#              ONLY      with a distro: "native" (.deb or .rpm) or "appimage"; default: both
#              ARCH      with a distro: x86_64 or aarch64, to test the other one under emulation
#              WAIT      seconds to wait for the window, the interface and the engines (default: 180)
set -euo pipefail

WAIT="${WAIT:-180}"

# ------------------------------------------------------------------- on a machine with Docker

# Each project's own registry, or Docker's copy of the official images outside Docker Hub, which
# limits how many a machine may download.
image_of() {
  local library=public.ecr.aws/docker/library
  case "$1" in
    debian12 | debian13) echo "$library/debian:${1#debian}" ;;
    ubuntu22.04 | ubuntu24.04 | ubuntu26.04) echo "$library/ubuntu:${1#ubuntu}" ;;
    mint22) echo linuxmintd/mint22-amd64 ;; # by the Linux Mint team, x86_64 only
    fedora) echo registry.fedoraproject.org/fedora:latest ;;
    fedora-previous) echo registry.fedoraproject.org/fedora:44 ;;
    opensuse) echo registry.opensuse.org/opensuse/tumbleweed:latest ;;
    opensuse-leap) echo registry.opensuse.org/opensuse/leap:16.1 ;;
    arch) echo "$library/archlinux:latest" ;; # x86_64 only
    *) return 1 ;;
  esac
}

test_distro() {
  local distro="$1" folder="$2" image arch deb rpm had_image=yes failed=0
  image="$(image_of "$distro")" || { echo "Unknown distro: $distro" >&2; exit 2; }
  case "${ARCH:-$(uname -m)}" in
    aarch64 | arm64) arch=arm64 deb=arm64 rpm=aarch64 ;;
    *) arch=amd64 deb=amd64 rpm=x86_64 ;;
  esac
  local kinds="native appimage"
  case "$distro" in arch) kinds="appimage" ;; esac
  [ -z "${ONLY:-}" ] || kinds="$ONLY"

  docker image inspect "$image" >/dev/null 2>&1 || had_image=no
  local try
  for try in 1 2 3; do # a registry fails now and then
    docker pull -q --platform "linux/$arch" "$image" >/dev/null && break
    sleep $((try * 15))
  done

  local kind pattern file out code
  trap '[ -z "$id" ] || docker rm -f "$id" >/dev/null' EXIT
  for kind in $kinds; do
    case "$kind:$distro" in
      appimage:*) pattern="*$rpm.AppImage" ;;
      native:fedora* | native:opensuse*) pattern="*$rpm.rpm" ;;
      native:*) pattern="*$deb.deb" ;;
    esac
    file="$(find "$folder" -maxdepth 1 -name "$pattern" | head -n 1)"
    [ -n "$file" ] || { echo "No $pattern in $folder" >&2; exit 2; }
    out="${OUT_DIR:-package-test}/$distro-$kind"
    printf '\n######## %s: %s\n' "$distro" "$(basename "$file")"
    # Copied in, not mounted: works the same with Docker Desktop, and leaves nothing of root's here.
    # MSYS_NO_PATHCONV: Git Bash on Windows would turn /test.sh into a Windows path.
    id="$(MSYS_NO_PATHCONV=1 docker create --platform "linux/$arch" --init --shm-size=512m \
      -e WAIT="$WAIT" -e OUT_DIR=/out "$image" bash /test.sh "/$(basename "$file")")"
    docker cp -q "${BASH_SOURCE[0]}" "$id:/test.sh"
    docker cp -q "$file" "$id:/"
    code=0
    docker start -a "$id" || code=$?
    mkdir -p "$out"
    docker cp -q "$id:/out/." "$out/" || true
    docker rm -f "$id" >/dev/null
    id=""
    if [ "$code" = 0 ]; then
      printf '######## %s, %s: PASSED\n' "$distro" "$kind"
    else
      printf '######## %s, %s: FAILED (screenshot and logs in %s)\n' "$distro" "$kind" "$out"
      failed=1
    fi
  done
  [ "$had_image" = yes ] || docker rmi "$image" >/dev/null || true
  return "$failed"
}

id="" # the running container
if [ $# = 2 ]; then
  test_distro "$1" "$2"
  exit
fi
[ $# = 1 ] || { sed -n '2,24p' "${BASH_SOURCE[0]}"; exit 2; }

# --------------------------------------------------------------- inside the clean distribution

PACKAGE="$(readlink -f "$1")"
OUT="${OUT_DIR:-package-test}"
mkdir -p "$OUT"
OUT="$(readlink -f "$OUT")"
export DISPLAY=:99 LANG=C.UTF-8 LC_ALL=C.UTF-8
TESTER=tester
TESTER_HOME=/home/$TESTER
WORK="$(mktemp -d)"
FILES="$WORK/files" # every file the package installs
STEP=start
APP_ENV=()

step() { STEP="$*"; printf '\n== %s\n' "$*"; }
ok() { printf '   ok    %s\n' "$*"; }
fail() {
  trap - ERR
  printf '\nFAILED at "%s": %s\n' "$STEP" "$*" >&2
  import -window root "$OUT/failure.png" 2>/dev/null && echo "Screenshot in failure.png" >&2
  if [ -s "$OUT/app.log" ]; then
    echo "--- the app's last lines" >&2
    tail -n 40 "$OUT/app.log" >&2
  fi
  exit 1
}
# Output goes to a log and is only shown when the command fails: quiet <log> <command...>
quiet() {
  local log="$OUT/$1.log"
  shift
  "$@" >>"$log" 2>&1 || { tail -n 30 "$log" >&2; fail "$*"; }
}
set -E
trap 'fail "unexpected error on line $LINENO"' ERR
trap 'jobs -p | xargs -r kill 2>/dev/null || true' EXIT

# pkg_install <packages, or files with a path>
if command -v apt-get >/dev/null; then
  FAMILY=apt
  export DEBIAN_FRONTEND=noninteractive
  pkg_refresh() { apt-get update; }
  pkg_install() { apt-get install -y --no-install-recommends "$@"; }
  pkg_remove() { apt-get purge -y "$@"; }
elif command -v dnf >/dev/null; then
  FAMILY=dnf
  pkg_refresh() { dnf makecache; }
  pkg_install() { dnf install -y --setopt=install_weak_deps=False "$@"; }
  pkg_remove() { dnf remove -y "$@"; }
elif command -v zypper >/dev/null; then
  FAMILY=zypper
  pkg_refresh() { zypper --non-interactive refresh; }
  pkg_install() { zypper --non-interactive install --no-recommends --allow-unsigned-rpm "$@"; }
  pkg_remove() { zypper --non-interactive remove "$@"; }
elif command -v pacman >/dev/null; then
  FAMILY=pacman
  pkg_refresh() { pacman -Syu --noconfirm; }
  pkg_install() { pacman -S --noconfirm --needed "$@"; }
else
  fail "no known package manager here"
fi

# A mirror that fails or stalls is not the package's fault: three tries.
retry() { "$@" || { sleep 10; "$@"; } || { sleep 30; "$@"; }; }

is_elf() { [ "$(head -c 4 "$1" 2>/dev/null | tr -d '\0')" = $'\x7fELF' ]; }

# Every program and library in a list of files finds all the libraries it is linked to:
# check_libraries <list> [folders searched first]
# GStreamer skips a plugin that does not load, and JACK's only makes sense with the JACK of the
# system: AppImages leave its library out on purpose.
check_libraries() {
  local file lines missing="" count=0
  while IFS= read -r file; do
    case "$file" in */libgstjack.so) continue ;; esac
    if [ -L "$file" ] || [ ! -f "$file" ] || ! is_elf "$file"; then continue; fi
    count=$((count + 1))
    lines="$(LD_LIBRARY_PATH="${2:-}" ldd "$file" 2>/dev/null | grep 'not found' || true)"
    [ -z "$lines" ] || missing+="$file"$'\n'"$lines"$'\n'
  done <"$1"
  [ "$count" -gt 0 ] || fail "no program or library in the list"
  [ -z "$missing" ] || { printf '%s' "$missing" >&2; fail "libraries missing"; }
  ok "$count programs and libraries, all of their libraries found"
}

# As an ordinary user, with nothing of root's environment. With chroot because every image has it
# (Fedora's has no runuser), and because it becomes the program instead of waiting for it.
as_tester() {
  chroot --userspec="$TESTER:" --skip-chdir / env -i HOME="$TESTER_HOME" USER="$TESTER" LOGNAME="$TESTER" \
    SHELL=/bin/bash PATH=/usr/local/bin:/usr/bin:/bin LANG=C.UTF-8 DISPLAY="$DISPLAY" \
    XDG_RUNTIME_DIR="$RUNTIME" "${APP_ENV[@]}" "$@"
}

# Processes of the test user, one per line. From /proc: some images have no `ps`.
tester_processes() {
  local dir uid
  uid="$(id -u "$TESTER")"
  for dir in /proc/[0-9]*; do
    [ "$(stat -c %u "$dir" 2>/dev/null)" = "$uid" ] || continue
    printf '%s %s\n' "${dir#/proc/}" "$( (tr '\0' ' ' <"$dir/cmdline") 2>/dev/null || true)"
  done
}

# Waits up to $WAIT seconds for a command to succeed, while the app stays open.
wait_for() {
  local what="$1" start=$SECONDS
  shift
  until "$@"; do
    kill -0 "$APP" 2>/dev/null || fail "the app closed by itself while waiting: $what"
    [ $((SECONDS - start)) -lt "$WAIT" ] || fail "not in $WAIT s: $what"
    sleep 1
  done
  ok "$what ($((SECONDS - start)) s)"
}

# shellcheck disable=SC1091
. /etc/os-release
printf '%s, %s, %s\n' "$PRETTY_NAME" "$(uname -m)" "$(basename "$PACKAGE")"

step "Install"
quiet install retry pkg_refresh
case "$PACKAGE" in
  *.deb)
    NAME="$(dpkg-deb -f "$PACKAGE" Package)"
    quiet install retry pkg_install "$PACKAGE"
    dpkg -L "$NAME" >"$FILES"
    ;;
  *.rpm)
    NAME="$(rpm -qp --qf '%{NAME}' "$PACKAGE" 2>/dev/null)"
    quiet install retry pkg_install "$PACKAGE"
    rpm -ql "$NAME" >"$FILES"
    ;;
  *.AppImage)
    # It carries everything except what every desktop already has: the graphics driver, X11, ALSA,
    # fonts and a few basic libraries (the AppImage project's exclude list).
    NAME=Boladao.AppImage
    case "$FAMILY" in
      apt) set -- libgl1 libegl1 libgles2 libgbm1 libx11-6 libx11-xcb1 libxcb1 libfontconfig1 libfreetype6 \
        libharfbuzz0b libfribidi0 libexpat1 libgmp10 zlib1g libstdc++6 libcom-err2 libgpg-error0 \
        "$(apt-cache show libasound2t64 >/dev/null 2>&1 && echo libasound2t64 || echo libasound2)" ;;
      dnf) set -- libglvnd-glx libglvnd-egl libglvnd-gles mesa-libgbm libX11 libX11-xcb libxcb fontconfig \
        freetype harfbuzz fribidi expat gmp zlib-ng-compat libstdc++ libcom_err libgpg-error alsa-lib ;;
      zypper) set -- Mesa-libGL1 Mesa-libEGL1 libglvnd libgbm1 libX11-6 libX11-xcb1 libxcb1 fontconfig \
        libfreetype6 libharfbuzz0 libfribidi0 libexpat1 libgmp10 libz1 libstdc++6 libcom_err2 libgpg-error0 libasound2 ;;
      pacman) set -- libglvnd mesa libx11 libxcb fontconfig freetype2 harfbuzz fribidi expat gmp \
        zlib gcc-libs e2fsprogs libgpg-error alsa-lib ;;
    esac
    quiet install retry pkg_install "$@"
    ;;
  *) fail "not a .deb, .rpm or .AppImage" ;;
esac
command -v find >/dev/null || quiet install retry pkg_install findutils # not in openSUSE's image
useradd -m "$TESTER"
RUNTIME="/run/user/$(id -u "$TESTER")"
mkdir -p "$RUNTIME" "$WORK/app"
chown "$TESTER" "$RUNTIME" "$WORK" "$WORK/app"
chmod 700 "$RUNTIME"
if [ "$NAME" = Boladao.AppImage ]; then
  cp "$PACKAGE" "$TESTER_HOME/$NAME"
  chown "$TESTER" "$TESTER_HOME/$NAME"
  chmod 755 "$TESTER_HOME/$NAME"
  PROGRAM="$TESTER_HOME/$NAME"
  # No FUSE inside a container: it unpacks itself to run, instead of mounting itself.
  APP_ENV=(APPIMAGE_EXTRACT_AND_RUN=1)
  (cd "$WORK/app" && quiet install as_tester "$PROGRAM" --appimage-extract)
  APPDIR="$WORK/app/squashfs-root"
  find "$APPDIR" \( -type f -o -type l \) >"$FILES"
else
  PROGRAM="$(grep '/bin/' "$FILES" | head -n 1)"
fi
[ -x "$PROGRAM" ] || fail "no program in the package"
ok "$NAME, with $PROGRAM"

step "Libraries"
# AppRun, which starts an AppImage, puts these two folders first.
check_libraries "$FILES" "${APPDIR:+$APPDIR/usr/lib:$APPDIR/usr/lib/$(uname -m)-linux-gnu}"
# The tray icon's library is only looked for while the app runs, so ldd says nothing about it.
if [ "$NAME" = Boladao.AppImage ]; then
  grep -E 'lib(ayatana-)?appindicator3\.so\.1$' "$FILES" >/dev/null || fail "no appindicator library for the tray icon"
else
  ldconfig -p | grep -E 'lib(ayatana-)?appindicator3\.so\.1 ' >/dev/null || fail "no appindicator library for the tray icon"
fi
ok "tray icon library"
# WebKit plays videos and sounds through GStreamer. Without one of these plugins, opening one kills
# the page: the window stays there, empty.
PLUGINS="$(if [ "$NAME" = Boladao.AppImage ]; then cat "$FILES"; else find /usr/lib* -name 'libgst*.so'; fi)"
for plugin in app audioconvert audioparsers audioresample autodetect isomp4 matroska playback typefindfunctions; do
  grep "/gstreamer-1.0/libgst$plugin\.so\$" <<<"$PLUGINS" >/dev/null || fail "GStreamer plugin missing: $plugin"
done
ok "GStreamer plugins for video and sound"

step "Tools of the test"
case "$FAMILY" in
  apt) quiet tools retry pkg_install xvfb openbox wmctrl xdotool imagemagick dbus desktop-file-utils libgl1-mesa-dri ;;
  dnf) quiet tools retry pkg_install xorg-x11-server-Xvfb openbox wmctrl xdotool ImageMagick dbus-daemon desktop-file-utils mesa-dri-drivers ;;
  zypper) quiet tools retry pkg_install xorg-x11-server-Xvfb openbox wmctrl xdotool ImageMagick dbus-1-daemon desktop-file-utils Mesa-dri ;;
  pacman) quiet tools retry pkg_install xorg-server-xvfb openbox wmctrl xdotool imagemagick dbus desktop-file-utils ;;
esac
ok "installed"

# The libraries were checked with the bare minimum. People also get what the package and WebKit
# recommend (the codecs are there), so the rest runs with it. The names are not the same in every
# distro: the ones that do not exist here are skipped, as they are there.
WEBKIT='libwebkit2gtk-4.1.so.0()(64bit)'
case "$PACKAGE" in
  *.deb) RECOMMENDED="$(dpkg-query -W -f '${Recommends} ' "$NAME" libwebkit2gtk-4.1-0 | sed 's/([^)]*)//g; s/[,|]/ /g')" ;;
  *.rpm) RECOMMENDED="$( (rpm -q --recommends "$NAME"; rpm -q --recommends --whatprovides "$WEBKIT") | grep -v '^(' || true)" ;;
  *) RECOMMENDED="" ;;
esac
for name in $RECOMMENDED; do
  if pkg_install "$name" >>"$OUT/tools.log" 2>&1; then ok "recommended: $name"; else ok "recommended, but not in this distro: $name"; fi
done

step "Menu entry"
ENTRY="$(grep '/share/applications/.*\.desktop$' "$FILES" | head -n 1)" || fail "no menu entry"
desktop-file-validate "$ENTRY" || fail "invalid menu entry"
EXEC="$(sed -n 's/^Exec=\([^ ]*\).*/\1/p' "$ENTRY")"
ICON="$(sed -n 's/^Icon=//p' "$ENTRY")"
grep "/bin/$EXEC\$" "$FILES" >/dev/null || fail "it runs \"$EXEC\", which the package does not have"
SIZES="$(sed -n "s|.*/icons/hicolor/\([^/]*\)/apps/$ICON\.png\$|\1|p" "$FILES" | sort -V | tr '\n' ' ')"
[ -n "$SIZES" ] || fail "no icon called \"$ICON\""
ok "$(basename "$ENTRY"): $(sed -n 's/^Name=//p' "$ENTRY"), runs $EXEC, icons $SIZES"

step "Open"
Xvfb "$DISPLAY" -screen 0 1280x900x24 -ac -nolisten tcp >"$OUT/xvfb.log" 2>&1 &
for _ in $(seq 30); do [ -S "/tmp/.X11-unix/X${DISPLAY#:}" ] && break; sleep 0.5; done
openbox >"$OUT/openbox.log" 2>&1 &
as_tester dbus-run-session -- "$PROGRAM" >"$OUT/app.log" 2>&1 &
APP=$!
# wmctrl -lGx: id, desktop, x, y, width, height, class, machine, title
window() { WINDOW="$(wmctrl -lGx 2>/dev/null | grep -i ' boladao\.boladao ' | head -n 1)" && [ -n "$WINDOW" ]; }
wait_for "window open" window
read -r ID _ _ _ WIDTH HEIGHT _ <<<"$WINDOW"
[ "$WIDTH" -ge 900 ] && [ "$HEIGHT" -ge 600 ] || fail "window of $WIDTH x $HEIGHT"
ok "$WIDTH x $HEIGHT"
if [ "$NAME" = Boladao.AppImage ]; then
  # The automatic update replaces the file in APPIMAGE, and only from a program inside APPDIR.
  # Asked as the same user: root in a container may not look into other users' processes.
  running_from_appimage() {
    # shellcheck disable=SC2016 # expands in the inner shell
    as_tester bash -c 'for dir in /proc/[0-9]*; do
        [ -O "$dir" ] || continue
        env="$(tr "\0" "\n" <"$dir/environ")"
        case "$(readlink "$dir/exe")" in
          "$(sed -n "s/^APPDIR=//p" <<<"$env")"/usr/bin/*)
            [ "$(sed -n "s/^APPIMAGE=//p" <<<"$env")" = "$1" ] && exit 0 ;;
        esac
      done
      exit 1' _ "$PROGRAM" 2>/dev/null
  }
  running_from_appimage || fail "APPIMAGE and APPDIR do not describe the running program"
  ok "it knows its own AppImage (automatic update)"
fi
# The interface writes this once it has the queue: the page ran and the app answered it.
interface() { grep -raqs 'boladao\.notifications\.1\.initialized' "$TESTER_HOME/.local/share"; }
wait_for "interface loaded" interface
# A window that never paints has only its background color.
painted() {
  import -window "$ID" "$OUT/window.png" 2>/dev/null || return 1
  COLORS="$(identify -format '%k' "$OUT/window.png")"
  [ "$COLORS" -ge 200 ]
}
wait_for "interface painted" painted
ok "$COLORS colors on screen (window.png)"

step "Engines"
BIN="$TESTER_HOME/.local/share/boladao/bin"
engines() { compgen -G "$BIN/ytdlp/versions/*/yt-dlp*" >/dev/null && [ -x "$BIN/deno/deno" ] && [ -x "$BIN/ffmpeg/bin/ffmpeg" ] && [ -x "$BIN/ffmpeg/bin/ffprobe" ]; }
wait_for "engines extracted" engines
find "$BIN/ffmpeg" "$BIN/deno" -type f >"$WORK/engines"
# FFmpeg's libraries leave it to the program that loads them to find each other.
check_libraries "$WORK/engines" "$BIN/ffmpeg/lib"
YTDLP="$(compgen -G "$BIN/ytdlp/versions/*/yt-dlp*" | head -n 1)"
for command in "$YTDLP --version" "$BIN/deno/deno --version" "$BIN/ffmpeg/bin/ffmpeg -version" "$BIN/ffmpeg/bin/ffprobe -version"; do
  # shellcheck disable=SC2086 # program and argument
  ANSWER="$(as_tester $command 2>&1)" || fail "$command: $ANSWER"
  ok "$(basename "${command%% *}"): ${ANSWER%%$'\n'*}"
done
import -window "$ID" "$OUT/window.png"

step "Play a video"
# Two seconds of blue, then two of green, H.264 and AAC, opened in the Workshop with the keyboard
# alone. The page plays through GStreamer: a green picture means the whole path works, and a plugin
# that is missing or does not fit kills the page instead.
base64 -d <<'CLIP' | gzip -d >"$WORK/clip.mp4"
H4sIAAAAAAACA+2Wf0wbZRjH37uWUmgpdWMMtzJqB24aREBGQGHpGCoahiFsOBPM1vbKD9dra+9AndF1NRKim0Mz/jAmhhHj1Ji4
OP7ARN0kRl2iYzP+2KYuo865xCXuD41DXfB77d3Lcbwl+If/eeHTe+/5Pvf+eN73eQ5CiLtbfiLaJ0VEQnii3EG1byBQJUZrqgjJ
qRQjkQFCSEgc6BXIvMt0mZD8UcIR5W/u4uZ7GZ+9ZNHLhL+35JhvF9pd8q7UmKaFvWFcsvg4rHE55Wc89VgaFGQJd1cwJMlzb6j9
pt41eUShz4eGWxSMa18PRsm2j1MPt/UKoZimDPQJQb1nJ54jLb6wEAoqPvwXYl+4G42CATHVqX6apUJacwmxYLduGfb+WMidbvP7
JdkfQvusJEuCzueEsmkZQqEsfJy0oNGiGfJb4e/ura6t2REeCIYDC8JZNDuL3wZ4bea2eG2z06SsB/eR4YIbZ64WjrrdCEGJl/CP
ZhOy7DjJPlR2vr3E5WnhiLn3lwPKbJcHIqFYOBB6HPPh0nNyRn1SVJ2gQoFfjqnRt76gDSzJqZ3RFoJxzEq7AAvW2xVcsAUMNo1x
aLsNW9al9L8EVjFg+bUvsb+lckSSA5G5+eb0gx/AdUJyi0EjeBg8BQ6Bj8A0ITas17YW3A16wH7wDpgCv+L85IPbQQd4G3wOrhCS
ZwfloBVgX/KGwRFwClwlxOEENWArwD45DgLkj+Mr8Bv25etFMpVnZCrH/fsKsUimmtV3zVsyZ2qnh3BdQ6xMlSL9Yb1nB56FuUw1
XVMz1SmJ8zpdQpaa3lez9GlDloZRVn0Lls0RpzpV5aoNSkLqoJvi8XgZ4mjGfaV3RUrcGEdkz2bBkrV8qPMnYkGL4+enUtpHCYcu
lRSfB9VUUkYeAhO69HEY0odXt5NT77zatursOTp7vs7u1NlX6OyFOrtLZy/W2T06+1qd/ZY5OycbUnu7Oo75f/4zxnWlCXuRsxOc
Br+jBCH2uRvANoCSlTsC3gM4g7kzKEGrAUqXbQfYCw6DT8HPSBp8PuzrwL3gNYBEtV9E+cGYeaWgGSCD8nBe894AnwH84+HAOXSg
RDpQuhzINMc+gNLmQGlzoLTl25WyLfVEBeXwxCKhkHaWUt81l+TvUT5EmsKpp0i5N/YLspKjG8SgrOXqTfrCgWIT80WjIX3xsPal
q5O1OxbE9z/ruCj45PM8UT6ztdUV1fUVVZVVhK/0Knlms5DsBP9XvL7OG1fesXBYrdWptBuDE+bZ64nH9t43O/Hq5jtO/vnioK2h
+tK5TW0Hd2OpIzsHky9bE3+c4grvihPLyWe3rwk469u+PTq1ctM3HwxzRe5sDa1jPt2x1XehHisvHzXqZqpv3cPSLVQPMN+3Uv0Z
pp5L9THohVGjbqf6JM6H3cpag4P6JOf5aLpT06d5rCHre6O+jOoepl6Q1nN9003rMEkT97zRo5B6+DN4FFGPRAaPVdRjzOCh93JR
r8kM/ayhq0kyV+PW9CQ7Gh6qs6NRSvUmpn4z1f3zdL3P+rTPJl8ysefvMfFCf93hmuauvpeuFH345Izlhi+/u/bupTcvi57nHjjT
fnT1sanBY8Pk9Bly4twrxYmHurOaS7IPdHzyOvdI3NjxrXTwMebkyqk+ydQrqM4OXqWm/8gOXjXV2cGroXpTxuDUUh8/s486qieY
+p1UZ8eggersGGykOjsGXk2/yGdcQxP1YcehmersQ3QP1dkxaKE6Owb3U50dg1aqs2PQRvXkgjX+A/QQ+bYYDwAA
CLIP
chmod 644 "$WORK/clip.mp4"
IMAGEMAGICK="$(command -v magick || command -v convert)"
# How much of the screen has a color, in thousandths.
share() {
  import -window root "$OUT/play.png"
  "$IMAGEMAGICK" "$OUT/play.png" -fuzz 25% -fill black +opaque "$1" -fuzz 0 -fill white +opaque black \
    -format '%[fx:int(mean*1000)]' info:
}
windows() { [ "$(wmctrl -lx | grep -ic ' boladao\.boladao ')" = "$1" ]; }
xdotool key ctrl+o
wait_for "file picker open" windows 2
sleep 1
# The slash opens the field for the path; what comes before the field is ready would be lost.
xdotool key slash
sleep 3
xdotool type --delay 80 "${WORK#/}/clip.mp4"
sleep 2
xdotool key Return
wait_for "file picker closed" windows 1
# No click: while the Workshop reads the file it is a short dialog, and a click beside it closes it.
# The space bar does nothing until the file is ready, and then plays, with nothing else in focus.
playing() {
  xdotool key space
  sleep 3
  windows 1 && [ "$(share '#00ff00')" -ge 40 ]
}
wait_for "the video plays, with picture (play.png)" playing
xdotool key Escape

step "Close"
wmctrl -i -c "$ID"
for _ in $(seq 60); do kill -0 "$APP" 2>/dev/null || break; sleep 0.5; done
if kill -0 "$APP" 2>/dev/null; then tester_processes >&2; fail "still open 30 s after closing the window"; fi
CODE=0
wait "$APP" || CODE=$?
[ "$CODE" = 0 ] || fail "the app ended with code $CODE"
for _ in $(seq 20); do
  LEFT="$(tester_processes)"
  [ -n "$LEFT" ] || break
  sleep 1
done
[ -z "$LEFT" ] || { printf '%s\n' "$LEFT" >&2; fail "processes left behind"; }
ok "closed, no process left"

step "Uninstall"
if [ "$NAME" = Boladao.AppImage ]; then
  # Nothing else to undo. (Run without FUSE, the AppImage runtime keeps what it unpacked in /tmp.)
  rm "$PROGRAM"
  LEFT=""
else
  quiet uninstall pkg_remove "$NAME"
  LEFT="$(while IFS= read -r file; do if [ -f "$file" ] || [ -L "$file" ]; then echo "$file"; fi; done <"$FILES")"
fi
[ -z "$LEFT" ] || { printf '%s\n' "$LEFT" >&2; fail "files left behind"; }
ok "no file of the package left"

printf '\nPASSED: %s on %s\n' "$(basename "$PACKAGE")" "$PRETTY_NAME"
