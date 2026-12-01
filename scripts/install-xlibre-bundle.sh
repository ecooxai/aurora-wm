#!/bin/sh
# Install the separately distributed, pinned Aurora XLibre runtime.
# Never stops an X server, replaces system Xorg, or installs NVIDIA binaries.
set -eu
version=25.1.11
prefix=/opt/aurora-xlibre/$version
parent=/opt/aurora-xlibre
bundle=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
payload=$bundle/prefix
mode=install
case "${1:-}" in
    --check) mode=check; shift ;;
    --help|-h)
        echo "Usage: $0 [--check]"
        echo "Requires Linux x86-64-v3, glibc >= 2.42 and the documented shared libraries."
        echo "NVIDIA_XORG_DRIVER and NVIDIA_GLX_DIR may select existing distro driver paths."
        exit 0 ;;
    '') ;;
    *) echo "Unknown option: $1" >&2; exit 2 ;;
esac
[ "$#" -eq 0 ] || { echo 'Unexpected arguments.' >&2; exit 2; }
for command in uname getconf sort sha256sum ldd find readlink install awk head grep stat mktemp; do
    command -v "$command" >/dev/null || { echo "Missing command: $command" >&2; exit 1; }
done
[ "$(uname -m)" = x86_64 ] || { echo 'This bundle requires x86_64.' >&2; exit 1; }
glibc=$(getconf GNU_LIBC_VERSION | awk '{print $2}')
[ "$(printf '2.42\n%s\n' "$glibc" | sort -V | head -n 1)" = 2.42 ] ||
    { echo "glibc >= 2.42 is required; found $glibc." >&2; exit 1; }
/lib64/ld-linux-x86-64.so.2 --help 2>/dev/null | grep -q 'x86-64-v3 (supported' ||
    { echo 'This native build requires an x86-64-v3 CPU and OS support.' >&2; exit 1; }
[ -d "$payload" ] && [ -f "$bundle/SHA256SUMS" ] ||
    { echo 'Run this installer from the extracted XLibre release bundle.' >&2; exit 1; }
(cd "$bundle" && sha256sum --check --quiet SHA256SUMS)
# Package links are deliberately limited to the standard X -> Xorg alias.
find "$payload" -type l -print | while IFS= read -r link; do
    [ "$link" = "$payload/bin/X" ] && [ "$(readlink "$link")" = Xorg ] ||
        { echo "Unexpected payload symlink: $link" >&2; exit 1; }
done
find "$payload/bin" "$payload/lib/xorg/modules/xlibre-25" -type f -print |
while IFS= read -r binary; do
    output=$(ldd "$binary" 2>&1) || { printf '%s\n' "$output" >&2; exit 1; }
    case "$output" in
        *'not found'*) printf '%s\n%s\n' "$binary" "$output" >&2; exit 1 ;;
    esac
done
nvidia=${NVIDIA_XORG_DRIVER:-}
if [ -z "$nvidia" ]; then
    for path in /usr/lib/xorg/modules/drivers/nvidia_drv.so \
                /usr/lib64/xorg/modules/drivers/nvidia_drv.so \
                /usr/lib/x86_64-linux-gnu/xorg/modules/drivers/nvidia_drv.so; do
        if [ -f "$path" ]; then nvidia=$path; break; fi
    done
fi
if [ -n "$nvidia" ]; then
    case "$nvidia" in /*) ;; *) echo 'NVIDIA_XORG_DRIVER must be absolute.' >&2; exit 1;; esac
    [ -f "$nvidia" ] || { echo 'Selected NVIDIA Xorg driver does not exist.' >&2; exit 1; }
    nvidia=$(readlink -f "$nvidia")
elif [ -d /sys/module/nvidia ]; then
    echo 'NVIDIA is loaded, but its existing Xorg driver was not found. Set NVIDIA_XORG_DRIVER.' >&2
    exit 1
fi
nvidia_glx=${NVIDIA_GLX_DIR:-}
if [ -z "$nvidia_glx" ] && [ -n "$nvidia" ]; then
    for path in /usr/lib/nvidia/xorg /usr/lib64/nvidia/xorg \
                /usr/lib/x86_64-linux-gnu/nvidia/xorg /usr/lib/xorg/modules/extensions \
                /usr/lib64/xorg/modules/extensions; do
        if [ -f "$path/libglxserver_nvidia.so" ]; then nvidia_glx=$path; break; fi
    done
fi
if [ -n "$nvidia" ] && [ -z "$nvidia_glx" ]; then
    echo "NVIDIA driver found but its GLX server directory is missing; set NVIDIA_GLX_DIR." >&2
    exit 1
fi
if [ -n "$nvidia_glx" ]; then
    case "$nvidia_glx" in /*) ;; *) echo 'NVIDIA_GLX_DIR must be absolute.' >&2; exit 1;; esac
    [ -f "$nvidia_glx/libglxserver_nvidia.so" ] ||
        { echo 'Selected NVIDIA_GLX_DIR lacks libglxserver_nvidia.so.' >&2; exit 1; }
fi
printf 'Verified XLibre %s; x86-64-v3; glibc %s; shared libraries resolved.\n' "$version" "$glibc"
if [ -n "$nvidia" ]; then printf 'Existing NVIDIA Xorg module: %s\n' "$nvidia"; fi
if [ "$mode" = check ]; then exit 0; fi
[ "$(id -u)" = 0 ] || { echo 'Install with sudo; --check does not require root.' >&2; exit 1; }
[ ! -e "$prefix" ] && [ ! -L "$prefix" ] ||
    { echo "$prefix already exists; refusing to overwrite a possibly running server." >&2; exit 1; }
[ ! -e "$parent/current" ] || [ -L "$parent/current" ] ||
    { echo "$parent/current is not a symlink; refusing to replace it." >&2; exit 1; }
install -d -m 0755 "$parent"
[ ! -L "$parent" ] && [ "$(stat -c %u "$parent")" = 0 ] ||
    { echo "$parent must be a root-owned directory." >&2; exit 1; }
[ -z "$(find "$parent" -maxdepth 0 -perm /022 -print)" ] ||
    { echo "$parent must not be writable by other users." >&2; exit 1; }
lock=$parent/.installer-lock
mkdir "$lock" || { echo 'Another XLibre installation is in progress.' >&2; exit 1; }
stage=
cleanup() {
    [ -z "$stage" ] || rm -rf -- "$stage"
    rmdir "$lock" 2>/dev/null || :
}
trap cleanup EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
stage=$(mktemp -d "$parent/.install-$version.XXXXXX")
cp -a "$payload/." "$stage/"
chown -R root:root "$stage"
chmod -R go-w "$stage"
chmod 0755 "$stage"
# Xorg's compiled default log path must exist before a root-started session.
install -d -m 0755 "$stage/var/log" "$stage/etc/X11/xorg.conf.d"
if [ -n "$nvidia" ]; then
    ln -s "$nvidia" "$stage/lib/xorg/modules/xlibre-25/drivers/nvidia_drv.so"
    {
        printf 'Section "OutputClass"\n    Identifier "aurora-nvidia"\n'
        printf '    MatchDriver "nvidia-drm"\n    Driver "nvidia"\n'
        printf '    Option "AllowEmptyInitialConfiguration"\n'
        if [ -n "$nvidia_glx" ]; then printf '    ModulePath "%s"\n' "$nvidia_glx"; fi
        printf '    ModulePath "%s/lib/xorg/modules/xlibre-25"\nEndSection\n' "$prefix"
    } > "$stage/share/X11/xorg.conf.d/15-aurora-nvidia.conf"
    chmod 0644 "$stage/share/X11/xorg.conf.d/15-aurora-nvidia.conf"
    if [ -n "$nvidia_glx" ]; then
        install -d -m 0755 "$stage/lib/nvidia"
        ln -s "$nvidia_glx" "$stage/lib/nvidia/xorg"
    fi
fi
mv "$stage" "$prefix"
stage=
ln -s "$version" "$parent/.current.$$"
mv -Tf "$parent/.current.$$" "$parent/current"
install -d -m 0755 /usr/local/bin /usr/local/libexec
install -m 0755 "$bundle/startxaurora" "/usr/local/bin/.startxaurora.$$"
mv -f "/usr/local/bin/.startxaurora.$$" /usr/local/bin/startxaurora
install -m 0755 "$bundle/aurora-xinitrc" "/usr/local/libexec/.aurora-xinitrc.$$"
mv -f "/usr/local/libexec/.aurora-xinitrc.$$" /usr/local/libexec/aurora-xinitrc
printf 'Installed %s. Existing desktop sessions are unchanged.\n' "$prefix"
printf 'Install Aurora WM and xorg-xinit/xauth, then run startxaurora from a local login TTY.\n'
printf 'Explicit original-server recovery: startxaurora --xorg -- :0 vt2\n'
