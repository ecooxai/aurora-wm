# Aurora XLibre companion runtime

This companion contains the exact XLibre build verified with Aurora on the Ruby
host. The server, matching modesetting modules, GLX/glamor modules, Xvfb, Xephyr,
SDK and XLibre libinput driver are packaged together. The server binary is named
Xorg by upstream; its version and the pinned source revision identify XLibre.

## Platform and runtime requirements

The native asset is named
**aurora-xlibre-25.1.11-linux-x86_64-v3-glibc2.42.tar.gz**.

It requires Linux, an **x86-64-v3 CPU**, and **glibc 2.42 or newer**. The native
CachyOS GCC 16.1.1 toolchain produced that ISA requirement even though no explicit
architecture flag was added. This is not a binary for older glibc distributions
or baseline-only x86-64 processors. Rebuild from the pinned sources on the target
distribution to support a different CPU, C library or architecture. The ELF
kernel ABI note is Linux 6.1.0; the supplied upstream automatic NVIDIA
OutputClass configuration requires Linux 6.12 or newer with CONFIG_DRM.

The bundle's manifest.json records ELF hashes, required SONAMEs, GLIBC symbols,
ISA properties, source commits and Meson build options. runtime-libraries.tsv
lists every resolved shared library and its observed build-host package. Those
package versions are provenance, not a promise that every older version works.
System shared libraries are supplied by the target distribution.

The direct shared-library requirements span pixman, libpciaccess, libmd, libbsd,
libXau, libXdmcp, libXfont2, libxshmfence, libselinux, audit, D-Bus, udev, libdrm,
GLVND/OpenGL, libxcvt, libepoxy, GBM, libinput and the XCB libraries (including
icccm, image, keysyms, render-util and util). Their transitive dependencies are
also listed in runtime-libraries.tsv. The installer checks actual resolution
with ldd before copying files. A working kernel DRM driver, Mesa or the matching
vendor GL implementation, XKB keyboard data/xkbcomp, and fonts remain system
requirements. Starting the desktop additionally requires startx/xinit, xauth,
Aurora WM and its normal session dependencies.

## Sources and licenses

| Component | Stable tag | Exact commit |
| --- | --- | --- |
| [XLibre server](https://github.com/X11Libre/xserver/releases/tag/xlibre-xserver-25.1.11) | xlibre-xserver-25.1.11 | ec1f2d37daa1450d8452abb547de4546321d7bb9 |
| [XLibre libinput driver](https://github.com/X11Libre/xf86-input-libinput/releases/tag/xlibre-xf86-input-libinput-25.0.1) | xlibre-xf86-input-libinput-25.0.1 | 4eb6691efeef4969a05b1d6b77d980943fb9760e |

These were the latest stable releases queried for this build on 2026-12-01.
The archive includes each upstream COPYING file in licenses/. The driver
provides the native libinput Scrolling Factor property that Aurora uses to
scale both mouse-wheel and touchpad scrolling.

## Installation

Extract the companion archive, enter its directory, and verify it before
installation:

~~~sh
sha256sum --check SHA256SUMS
./install.sh --check
sudo ./install.sh
~~~

The compiled prefix is **/opt/aurora-xlibre/25.1.11**. It cannot be relocated
without rebuilding. The installer stages a new version directory, creates the
root-owned var/log directory needed by default Xorg logging, installs the
launcher and session script, then selects the version with
/opt/aurora-xlibre/current. It refuses to overwrite an existing version
directory, including a running server's installation. It never replaces the
distribution's Xorg or startx and never closes an existing desktop.

The archive contains no host log contents, authentication cookies, local
keyboard/touchpad configuration, VPN settings, or private recovery data.
Distribution configuration in /etc/X11 remains separate. Aurora sets relative
pointer acceleration to +0.25 and scroll factor to 0.60 at each WM start.

### NVIDIA

Install the distribution's matching NVIDIA kernel driver, user libraries and
Xorg module first. The bundle does not redistribute proprietary NVIDIA files.
The installer links its own ABI module directory to that existing nvidia_drv.so
and writes an OutputClass snippet in the version-local share/X11/xorg.conf.d
system configuration directory. The existing vendor GLX directory is also linked;
installation stops with a clear error if the NVIDIA module exists but its GLX
directory cannot be found. The standard module locations on Arch and Debian
families are checked; unusual installations can provide explicit paths:

~~~sh
sudo NVIDIA_XORG_DRIVER=/path/to/nvidia_drv.so \
     NVIDIA_GLX_DIR=/path/to/nvidia/xorg ./install.sh
~~~

NVIDIA_XORG_DRIVER must name an existing absolute file; NVIDIA_GLX_DIR must
contain libglxserver_nvidia.so. The loaded kernel driver, server module and GL
libraries must match. No global IgnoreABI flag is installed.

The verified host uses Intel UHD 620 for display scanout and NVIDIA GeForce
MX110 for explicit PRIME rendering with driver 580.173.02. Both renderers
reported direct rendering on XLibre :0. This result does not certify every
NVIDIA generation or driver release.

## Starting Aurora

Install the matching Aurora release, log in as the ordinary desktop user on a
local TTY, and run:

~~~sh
startxaurora --check
startxaurora -- :0 vt2
~~~

The launcher defaults to :0 if a display is omitted. It passes the display
first to startx, which is necessary for xinit's client display and Xauthority
cookie to agree. On a real numeric /dev/ttyN login console, it also supplies
that VT and -keeptty for logind, preserving an explicit VT and avoiding duplicate
options. PTY/SSH/service callers do not receive an inferred console VT. It refuses
an occupied display. Use --dry-run to see one argument per line without starting
anything.

The default server is /opt/aurora-xlibre/current/bin/Xorg. The server was built
with systemd-logind support for normal local login sessions; the binary is not
setuid. Its default server selection and TTY handling were verified in an
ordinary UID 1000 local PAM/login session on seat0/VT8, using a disposable X client
and no server override. Both Intel and explicit NVIDIA rendering passed there.
A detached service without a login seat needs deliberate seat/VT and privilege
setup. The live host transition used a root-owned, bounded helper
for that service context. The distributed launcher does not install that
one-time helper or elevate privileges automatically.

aurora-xinitrc runs the distribution's xinit hooks with their usual shell
semantics, then execs the Aurora session. Aurora's --restart-wm re-execs the
same process, preserving xinit's lifetime client. The main Aurora installer
uses that mechanism for an in-place WM update.

### Original Xorg recovery

Keep the distribution's server installed. After exiting a session, select it
explicitly:

~~~sh
startxaurora --xorg -- :0 vt2
~~~

This path does not inherit XLibre module-directory overrides. Do not kill a
working X server merely to try the command: closing the server also closes its
X clients. The live deployment used a separate, bounded recovery supervisor
and restored the original Xorg after an initial default-log-directory failure;
the corrected installed launcher chain then passed on a separate display
before the successful :0 transition.

## Rebuilding from the pinned sources

The upstream [build guide](https://github.com/X11Libre/xserver/wiki/Building-XLibre)
describes distribution build dependencies. The native build used Meson, Ninja,
pkg-config and GCC 16.1.1. The complete effective options are in manifest.json.
The principal commands were:

~~~sh
git clone --branch xlibre-xserver-25.1.11 --depth 1 \
  https://github.com/X11Libre/xserver.git
git clone --branch xlibre-xf86-input-libinput-25.0.1 --depth 1 \
  https://github.com/X11Libre/xf86-input-libinput.git
git -C xserver rev-parse HEAD
git -C xf86-input-libinput rev-parse HEAD

meson setup build-server xserver \
  --prefix=/opt/aurora-xlibre/25.1.11 --libdir=lib --buildtype=release \
  -Dxorg=true -Dxephyr=true -Dxvfb=true -Dxnest=false \
  -Dxwin=false -Dxquartz=false -Dglamor=true \
  -Dsystemd_logind=true -Dseatd_libseat=false \
  -Ddocs=false -Ddevel-docs=false -Ddocs-pdf=false
ninja -C build-server -j6
meson test -C build-server --print-errorlogs

# Install the new versioned server SDK; this does not replace system Xorg.
# Use a fresh prefix. Do not overwrite files used by a running server.
sudo meson install -C build-server
PKG_CONFIG_PATH=/opt/aurora-xlibre/25.1.11/lib/pkgconfig:/opt/aurora-xlibre/25.1.11/share/pkgconfig \
  meson setup build-input xf86-input-libinput \
  --prefix=/opt/aurora-xlibre/25.1.11 --libdir=lib --buildtype=release
ninja -C build-input -j4
meson test -C build-input --print-errorlogs
sudo meson install -C build-input
sudo install -d -m0755 /opt/aurora-xlibre/25.1.11/var/log
~~~

Check the commits against the table before building. Change architecture flags
and the release/installer ABI requirements together for a different target;
the packaging script rejects a different glibc/ISA profile until
that naming and compatibility review is done.

From the Aurora repository, scripts/package-xlibre.py accepts the clean
upstream checkout directory, both build directories, and an output directory.
It copies only an explicit runtime/SDK allowlist from the versioned prefix.
No live configuration directory or log directory is read into the archive.

~~~sh
python scripts/package-xlibre.py \
  --sources /path/containing/both/checkouts \
  --server-build /path/to/build-server \
  --input-build /path/to/build-input \
  --output target/release-assets
~~~

## Verification recorded for this build

Server tests: 17 passed, no failures, four skipped because the external XTS
suite was unavailable; 6.251 seconds. The production-prefix server build took
71.917 seconds with six Ninja jobs, sampled peak process RSS about 458 MiB.
The companion input build took 2.125 seconds with sampled peak RSS about 93 MiB.
CPU/RAM were sampled at one-second intervals during builds and tests.

A separate hardware-backed XLibre display verified both Intel and explicit
NVIDIA renderers. A temporary kernel input device sent 50 wheel ticks: factor
0.60 produced 30 scroll presses, and factor 1.00 produced 50. The virtual
device and test window were removed afterward. The corrected installed
startxaurora/session chain also passed on display :12 with default logging
before the live :0 transition. On :0, both physical relative pointer devices
read back factor 0.60 and acceleration +0.25, while the desktop and tunnel
continued in their own services after the cutover supervisor completed.

The final default-server console proof completed in 3.224 seconds. A real local
PAM session started the installed launcher on display :12 without an explicit
VT or privilege helper; the launcher inferred vt8 and -keeptty, and XLibre ran
as UID 1000. The disposable client kept the main user activation environment
unchanged. Cleanup restored VT2 and the exact prior tty8 ownership/mode; the
main XLibre server, Aurora process, tunnel and activation values were preserved.
