#!/bin/sh
set -eu

cd "$(dirname "$0")"

BIN_NAME="${BIN_NAME:-aurora-wm}"
PREFIX="${PREFIX:-/usr/local}"
BIN_PATH="${BIN_PATH:-$PREFIX/bin/$BIN_NAME}"
SESSION_WRAPPER="${SESSION_WRAPPER:-/usr/bin/aurora-wm-session}"
XSESSION_FILE="${XSESSION_FILE:-/usr/share/xsessions/aurora-wm.desktop}"
RESTART_DISPLAY="${RESTART_DISPLAY:-:11}"
NO_RESTART="${NO_RESTART:-0}"

as_root() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    else
        sudo "$@"
    fi
}

# Replace executable files without truncating mappings used by running clients.
atomic_install_executable() {
    source_file="$1"
    destination="$2"
    as_root install -d -m755 "$(dirname "$destination")"
    replacement=$(as_root mktemp "${destination}.new.XXXXXX")
    if as_root install -m755 "$source_file" "$replacement" &&
       as_root mv -f "$replacement" "$destination"; then
        return 0
    fi
    as_root rm -f "$replacement"
    return 1
}

need_cmd() {
    if ! command -v "$1" >/dev/null 2>&1; then
        echo "install.sh: missing required command: $1" >&2
        exit 1
    fi
}

# Match both the process name and its X server; :0 and :0.0 are the same
# server, while :11 must never be stopped when restarting :0.
wm_processes_for_display() {
    as_root sh -s -- "$BIN_NAME" "$RESTART_DISPLAY" "$1" <<'SELECT_WM'
set -eu
wm_name="$1"
target_display="$(printf '%s\n' "$2" | sed 's/\.[0-9][0-9]*$//')"
action="$3"
for proc_dir in /proc/[0-9]*; do
    [ -r "$proc_dir/comm" ] && [ -r "$proc_dir/environ" ] || continue
    IFS= read -r proc_name < "$proc_dir/comm" 2>/dev/null || continue
    [ "$proc_name" = "$wm_name" ] || continue
    proc_display="$(tr '\000' '\n' < "$proc_dir/environ" 2>/dev/null |
        sed -n 's/^DISPLAY=//p' | sed 's/\.[0-9][0-9]*$//')"
    [ "$proc_display" = "$target_display" ] || continue
    proc_pid="${proc_dir##*/}"
    case "$action" in
        list) printf '%s\n' "$proc_pid" ;;
        *) exit 1 ;;
    esac
done
SELECT_WM
}

if [ "$(id -u)" -ne 0 ]; then
    need_cmd sudo
fi

if [ -x "./$BIN_NAME" ] && [ -x "./aurora-files" ]; then
    wm_source="./$BIN_NAME"
    files_source="./aurora-files"
    renice_source="./aurora-renice"
    echo "Using bundled release binaries."
else
    need_cmd cargo
    echo "Building $BIN_NAME and aurora-files release binaries..."
    cargo build --release --bins
    wm_source="target/release/$BIN_NAME"
    files_source="target/release/aurora-files"
    renice_source="target/release/aurora-renice"
fi

tmp_wrapper="$(mktemp)"
tmp_desktop="$(mktemp)"
trap 'rm -f "$tmp_wrapper" "$tmp_desktop"' EXIT

echo "Installing $BIN_PATH..."
atomic_install_executable "$wm_source" "$BIN_PATH"

echo "Installing aurora-files..."
atomic_install_executable "$files_source" "$PREFIX/bin/aurora-files"
as_root install -Dm644 assets/aurora-files.desktop /usr/share/applications/aurora-files.desktop
as_root install -Dm644 assets/aurora-files-terminal.desktop /usr/share/applications/aurora-files-terminal.desktop
if command -v update-desktop-database >/dev/null 2>&1; then
    as_root update-desktop-database /usr/share/applications || true
fi
# Japanese text in browsers and other apps; Aurora itself has the font built in.
if [ -f fonts/NotoSansJP-Regular.otf ]; then
    echo "Installing the Japanese font..."
    for font_file in NotoSansJP-Regular.otf NotoSansJP-Bold.otf NotoSansJP-OFL.txt; do
        as_root install -Dm644 "fonts/$font_file" "/usr/local/share/fonts/aurora/$font_file"
    done
    as_root install -Dm644 assets/64-aurora-japanese.conf /etc/fonts/conf.d/64-aurora-japanese.conf
    if command -v fc-cache >/dev/null 2>&1; then
        as_root fc-cache /usr/local/share/fonts/aurora || true
    fi
fi
# Priority helper for the app long-press menu (High needs CAP_SYS_NICE).
if [ -x "$renice_source" ]; then
    echo "Installing $PREFIX/libexec/aurora-renice..."
    atomic_install_executable "$renice_source" "$PREFIX/libexec/aurora-renice"
    if command -v setcap >/dev/null 2>&1; then
        as_root setcap cap_sys_nice+ep "$PREFIX/libexec/aurora-renice" ||
            echo "setcap failed; High priority will not apply." >&2
    else
        echo "setcap not found; High priority will not apply." >&2
    fi
fi
# Register Aurora Files as the default file manager for the current user.
if command -v xdg-mime >/dev/null 2>&1; then
    xdg-mime default aurora-files.desktop inode/directory || true
fi

cat >"$tmp_wrapper" <<EOF
#!/bin/sh

if test -n "\$1"; then
    echo "Syntax: aurora-wm-session"
    echo
    echo "See the aurora-wm-session(1) manpage for help."
    exit 1
fi

# Clean up after display managers that may leave desktop metadata on root.
xprop -root -remove _NET_NUMBER_OF_DESKTOPS \\
      -remove _NET_DESKTOP_NAMES \\
      -remove _NET_CURRENT_DESKTOP 2>/dev/null

# Set up the environment.
A="/etc/xdg/aurora-wm/environment"
test -r "\$A" && . "\$A"
A="\${XDG_CONFIG_HOME:-"\$HOME/.config"}/aurora-wm/environment"
test -r "\$A" && . "\$A"

exec "$BIN_PATH" "\$@"
EOF

echo "Installing $SESSION_WRAPPER..."
atomic_install_executable "$tmp_wrapper" "$SESSION_WRAPPER"

cat >"$tmp_desktop" <<EOF
[Desktop Entry]
Name=Aurora WM
Comment=Log in using the Aurora window manager
Exec=$SESSION_WRAPPER
TryExec=$SESSION_WRAPPER
Icon=window-manager
Type=Application
EOF

# The launcher uses startx and leaves the distribution Xorg untouched.
# Release archives predating the launcher remain installable.
if [ -f scripts/startxaurora ] && [ -f scripts/aurora-xinitrc ]; then
    echo "Installing startxaurora..."
    atomic_install_executable scripts/aurora-xinitrc "$PREFIX/libexec/aurora-xinitrc"
    sed "s|/usr/local/libexec/aurora-xinitrc|$PREFIX/libexec/aurora-xinitrc|g" \
        scripts/startxaurora > "$tmp_wrapper"
    atomic_install_executable "$tmp_wrapper" "$PREFIX/bin/startxaurora"
fi

echo "Installing $XSESSION_FILE..."
as_root install -Dm644 "$tmp_desktop" "$XSESSION_FILE"

if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$XSESSION_FILE"
fi

if [ "$NO_RESTART" = "1" ]; then
    echo "Skipping restart because NO_RESTART=1."
    exit 0
fi

if ! command -v xdotool >/dev/null 2>&1; then
    echo "xdotool not found; installed files, but skipped restart on $RESTART_DISPLAY."
    exit 0
fi

if command -v import >/dev/null 2>&1; then
    DISPLAY="$RESTART_DISPLAY" import -window root "/tmp/aurora-before-install.png" 2>/dev/null || true
fi

if ! DISPLAY="$RESTART_DISPLAY" xdotool getdisplaygeometry >/dev/null 2>&1; then
    echo "No reachable X server on $RESTART_DISPLAY; installed files, but skipped restart."
    exit 0
fi

if [ -n "$(wm_processes_for_display list)" ]; then
    echo "Reloading Aurora WM in place on $RESTART_DISPLAY..."
    # The WM re-execs in the same PID, preserving xinit's session client and
    # every other X client. Never kill a live session client to update it.
    if ! DISPLAY="$RESTART_DISPLAY" "$BIN_PATH" --restart-wm; then
        echo "Installed files, but the live WM did not accept the reload request; session left running." >&2
        exit 1
    fi
else
    echo "Starting Aurora WM on $RESTART_DISPLAY..."
    setsid -f env DISPLAY="$RESTART_DISPLAY" "$SESSION_WRAPPER" >"/tmp/aurora-wm-${RESTART_DISPLAY#:}.log" 2>&1
fi
sleep 2
DISPLAY="$RESTART_DISPLAY" xdotool getdisplaygeometry
DISPLAY="$RESTART_DISPLAY" xdotool keyup super keyup ctrl keyup alt keyup shift mouseup 1 mouseup 2 || true
