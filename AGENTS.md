after finish each task, rebuild and run or stop and restart  this wm at :11, it have xserver started there, when you need test gui, use xdotool at :11 too

#linux computer use
first get current screenshot then you can controll linux via xdotool, only use folowing xdotool to avoid misuse
## first get screen info
xdotool getdisplaygeometry

## do not put any other cmd after type, just put text it only accept text
xdotool type "text" 
# type keys same time
xdotool key ctrl+shift+a
#alway put keyup after keydown
xdotool keydown shift a keyup shift
## always put mouseup afte mousedown
xdotool mousemove 200 300
xdotool mousemove 200 220 click 1  # mv and click 
 # use this for mouse drag we need sleep 1 to drag correctly
xdotool mousedown 1 sleep 1 mousemove 300 100  mouseup 1
xdotool mousedown 3 mouseup 3 # right mouse
##  reset script if your keys get stuck,alway reset after finish a step:
xdotool keyup super keyup ctrl keyup alt keyup shift mouseup 1 mouseup 2


## Hardware and session verification

Read [agent/continue.md](agent/continue.md) for the running versions, backup paths and measured display results. Run nested checks on the isolated X display `:11` with the session's real panel values sampled independently. A physical check uses its own foreground seat, current brightness and actual hardware maximum. Preserve other desktop clients during a WM handoff and verify the running executable, Xorg process and client identities afterward.

Physical iPad tests share the existing `/run/lock/meakmcp-ipad-gpu-test.lock` on the device. Acquire it with `flock` for the complete bounded test, after checking current display ownership and input activity. A held lock leaves the active experiment in control.

## Files and Settings verification

- Run `cargo test --locked --all-targets` as the ordinary desktop account. Record elapsed time, CPU and RSS at one-second intervals. Build the native release with `cargo build --release --locked` and verify ELF machine and SHA-256 before each installation. The Files terminal uses the existing Rust/PTY implementation and dependency set. Keep the Cargo manifest and lockfile under review when changing it.
- Use an isolated HOME and XDG configuration for Files tests. Open the Files desktop entry and confirm it starts without a shell or a PTY. Open the terminal panel, resize the split, switch to full terminal, then hide and reopen it. Verify the shell and a running job survive. Test the separate terminal desktop entry and both regular and narrow geometries. Exercise selection and copying across wrapped and wide cells, bounded pastes, shell directory changes and inactive tab output. Confirm sidebar changes survive reopening, including legacy pins and paths containing non-UTF-8 bytes.
- On a private X server, exercise each Settings tab's Search control. Test duplicate unit names across user and system scopes, changed service state and listening ports, disappeared records, and no-change browsing. Supply multiple Wi-Fi adapters and a padded SSID in the fixture, then check the selected interface retains its exact name, address and SSID. Live service inspection uses read-only discovery.
- Before a live WM update, enumerate the actual X sockets and owner of each WM. Snapshot window IDs, process start ticks, Files descendant groups and TTYs. Copy the existing binaries to independent rollback files with their metadata, then atomically rename the verified replacements into their canonical locations. A live WM uses `--restart-wm` under its session owner's display environment. Existing Files processes and shell jobs continue using their original executable mappings. Open a separate disposable Files window to verify the new binary.

For Files media changes, verify the visible controls and seeking by pointer and touch. Check startup version dismissal at normal and narrow display sizes using the isolated session.

## Release workflow

Use a dedicated release branch; run locked tests and architecture-specific release builds, package verified binaries with the installer, and publish a new immutable release tag with SHA-256 assets.

### linuxonweb is a default build target

Every build and release covers x86-64, ARM64 and linuxonweb. Build linuxonweb
with `scripts/build-linuxonweb.sh`. It compiles Aurora WM and Aurora Files for
`wasm32-unknown-linux-musl`, the Linux guest that linuxonweb runs in a browser,
checks the guest ABI and writes the archive with its SHA-256. The modules need
that guest and an X server in it; a browser cannot run them on their own.

- The toolchain comes from the Nix flake in the linuxonweb checkout
  (`build/toolchain/tombl-distro`). The first build compiles LLVM and rustc and
  takes over an hour; later builds reuse it. Set `LINUXONWEB_DISTRO` for another
  checkout or `AURORA_GUEST_CARGO` for a ready toolchain. Adding a third-party
  binary cache or its signing key needs the user's approval.
- The guest has `posix_spawn` but no `fork`. Keep process and PTY code working
  there behind `cfg(target_arch = "wasm32")`.
- State whether a release was run in the guest or only built and checked.

## Keyboard and pointer controls

The Keyboard tab's pointer and scroll controls are session settings: starting Aurora resets pointer acceleration to `+0.25` and scroll factor to `0.60`. Verify both the values displayed and the actual supported XInput properties. Do not change touchscreen calibration or absolute tablet mappings when tuning relative pointers. Physical X server replacement requires a staged, separately tested server, a retained Xorg rollback path and verification of GPU rendering on the resulting session.

The `startxaurora` display argument must precede server flags so startx, xinit and Xauthority select the same display. Validate the installed default log path when testing an isolated XLibre build; an explicit test logfile can conceal a missing runtime directory. Native release archives include the launcher scripts used by `install.sh`. Keep proprietary host drivers and private session/network state out of release bundles.

For an ordinary local-console launch, `startxaurora` preserves an explicit VT and otherwise derives `vtN` from the real `/dev/ttyN`; it adds `-keeptty` so the explicitly selected XLibre server can use logind device access. PTY/SSH/service invocations retain their supplied arguments. The default server was verified as an unprivileged user in a real PAM/TTY session with Intel and NVIDIA direct rendering.

The published [v0.6.2 release](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.2) contains separate Aurora native x86-64 (glibc 2.43+), Aurora AArch64 (glibc 2.30+) and XLibre x86-64-v3 (glibc 2.42+) archives. Keep those runtime requirements distinct. The release tag remains on `18ecd997b52d133498425b59e750065098101276`; subsequent publication-status documentation does not change its tested artifacts.

Aurora Files v0.6.3 uses system FFmpeg and ffprobe for embedded video. Verify missing external players leave the viewer usable. Use a private audio monitor for PCM checks and an isolated XInput2 touchscreen for end-to-end pinch and seek tests. The [v0.6.3 handoff](agent/archive/continue-2026-12-01-v0.6.3.md) contains the immutable source, package requirements and verified desktop state.

For frameless viewer changes, verify held-second-press movement, active timeline scrubbing and source-pixel zoom on an isolated X display. Measure source rulers at 100% and 110% under different GDK scales. Verify the Start menu, About and a same-PID Restart WM with an existing client on a private display, including short geometry. Compare GPU, battery and listening-port labels with the desktop user's actual access on the target system.

The v0.6.4 `:11` preview shared the physical desktop’s systemd user manager. Check the current X sockets, authenticated window owners and server identities before a live reload. Preserve an existing shared preview or its verified absence. Exercise preview reloads on a fresh private X server with user-manager access isolated. The [v0.6.4 handoff](agent/archive/continue-2026-12-02-v0.6.4.md) records the physical `:0` reload and the retained preview.

When testing touchpad tapping, verify the saved on/off preference independently of session-only pointer speeds. Use private XInput properties for startup, restart, and device reconnect checks. Keep physical input inspection read-only during private testing.

For touchpad changes, exercise the saved preference and XInput hierarchy updates on a cookie-authenticated private X server. Check both the setting file and the device property. Physical finger recognition requires a physical gesture. For viewer overlays, sample known media pixels, repeat paused-video exposures, and check Fit and More with controls visible and hidden. For Power, compare current-frequency labels with active-clock sysfs or the vendor query. The [v0.6.5 handoff](agent/archive/continue-2026-12-02-v0.6.5.md) records the release.

For Power estimate labels, select glyphs present in both bundled proportional fonts and inspect the rendered label and legend with an observed idle engine counter. The [v0.6.5 verification report](agent/reports/gpt-6.2-astra-release_integrator-wtruby-v0.6.5.md) records the released source, physical session and public asset checks.

For current-frequency and Power layout changes, compare the sampled value with observed per-CPU or per-policy rates. Test mixed frequencies, one- and three-digit utilization, and wattage magnitudes for signed battery inputs under the bundled fonts. Run synthetic battery fixtures inside a private mount namespace.

The [v0.6.6 verification report](agent/reports/gpt-6.2-astra-tap_input-wtruby-v0.6.6-verification.md) records mixed-policy clocks, persistent numeric alignment, two-pack battery fixtures, narrow 2× Settings geometry and the published artifacts. On a pre-restart rollback, atomic restoration can leave the original WM inode mapped as deleted. Identify the exact rollback, mapped executable and restored metadata before a retry. Preserve every client in the fresh transaction snapshot.

For the iPad AArch64 XLibre port, keep the distribution Xorg and the
versioned XLibre module directory separate. Compile matching libinput
and iPad-specific DRI3 against the selected server SDK; verify ELF,
runtime libraries and isolated X server before switching the real seat.
Do not terminate existing X clients merely to install an update.

For physical iPad XLibre handoff, verify the target DRI driver path
(/usr/lib/dri) and all custom DRI3 module symbols before changing
greetd. Use a reversible seat restart transaction requiring working
panel, enabled touchscreen, WM, GLX and DRI3 registration. Preserve
the original session launcher and distribution Xorg for recovery.

After a reported iPad XLibre freeze, retain XLibre for diagnosis but restore
the verified distribution Xorg launcher and default iPad manual launcher.
Install current checksum-verified Aurora ARM64 release independently of
the X server. Preserve existing Files clients across a WM-only reload.

Before continuing from a named Aurora directory, reconcile `git worktree list`,
its clean source revision and installed binary provenance: an older checkout
may coexist with the newer release worktree. Aurora does not provide a safe
`--version` probe; that argument can try to connect to X. Read release/source
metadata and executable checksums instead.

For clipboard icon changes, retain truthful action symbols and existing
shortcuts. The first menu-row action is Copy; the topbar clipboard's long press
is the paste action. For zoom feedback, verify actual source-pixel percentages,
the one-second deadline after the last changed scale, idle images, paused video,
and hidden information controls. Keep video feedback below the input plane,
shape its visual child from rendered alpha so transparent corners preserve
underlying controls, release its small overlay resources, and restore the
retained frame at expiry.

The built-in `--image-viewer <image>` transient screenshot mode intentionally
closes after 60 seconds; this is production behavior, not a test wrapper.
Ordinary Files-opened image and video viewers have no such limit. Keep a
transient test's launch, mapped-window geometry check, timed input/capture and
postcheck in one bounded script; use a fresh normal Files process for longer
sessions and for the final user-facing window.
A crop from a stale or unmapped viewer is invalid evidence, even if its timing
was correct; preserve the discarded attempt separately and repeat the capture.

X window IDs may be reused after a client exits. Bind each protected client to
its process start identity and mapped executable at the current transaction,
and distinguish installation-time preservation from later user-active periods.
Retain an invalid assertion with a separate evidence-backed correction.

For the iPad A10, compare Power as the desktop user against the Apple CPU
policy's readable current rate and the PowerVR device's own devfreq current
rate. A driver-selected operating point is marked `Set` and may persist across
GPU sleep. Preserve independently reported engine usage or sleep state, the
fixed percentage column and the battery wattage column. Confirm that direct
hardware readings take priority whenever available.

For image and video zoom, exercise wheel, keyboard, on-screen controls and
pinch against the actual source-pixel magnification. Check both directions,
explicit Fit and original size, intervening resize, file changes and continued
input either side of the three-second deadline. Verify that held input renews
the one-second feedback while the image or paused video remains stationary.
Use disposable files and verify physical session identities before and after
each live handoff. A feature audit records the result per exercised action,
including unavailable hardware or commands intercepted on an isolated display.

Check Alt+Tab with an ordinary Files client and another app in both dock
layouts. Verify focused X window IDs, forward and reverse traversal, minimized
restoration, workspace/sticky eligibility and the separate dock's single
pinned Files icon. For XDND, test real source and recipient clients. A file's
URI must identify the same Unix pathname after one decoding step. Include
spaces, reserved characters, a literal percent escape, Unicode and arbitrary
Unix bytes. Compare destination name and contents, and verify a local recipient
skips malformed or nonlocal records in a multiline URI list.
