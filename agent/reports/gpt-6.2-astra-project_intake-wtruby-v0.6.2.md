# Aurora v0.6.2 release and deployment receipt

Date: 2026-12-01. Agent: gpt-6.2-astra project_intake, with wtruby. Independent review/QA: input_design_review, librex11_research and fresh_input_gpu_qa. Final assessed quality: 97/100; native deployment and requested release are complete. No new physical ARM installation was performed.

## Source and release

- Public/latest release: [https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.2](https://github.com/ecooxai/aurora-wm/releases/tag/v0.6.2). Published `2026-12-01T11:46:49Z`, GitHub release ID `464690702`.
- Immutable release source: `18ecd997b52d133498425b59e750065098101276`; tag `v0.6.2`. The source includes the tested input code, launcher/installer, ordinary-TTY correction and both package builders.
- Branch: `gpt-6.2-astra-project_intake-keyboard-pointer-xlibre`; `main` fast-forwarded safely. No existing tag was replaced and no force push was used.
- This report and final handoff follow publication as a documentation-only commit. The release tag and binaries remain unchanged.

## Delivered behavior

Keyboard settings expose pointer speed and scroll factor with a small pointer in the keyboard icon. The UI uses a familiar slow/fast scale for acceleration, while the driver receives +0.25 by default; this appears as 63% on the UI scale. Scrolling starts at 0.60×. The values reset at each WM start, remain adjustable during the session, and propagate to newly connected supported relative pointers.

Native XI property validation/readback and device-change handling avoid shell calls per motion. XLibre's scrolling factor covers wheel and continuous input. Legacy Xorg reports its limited continuous-scroll fallback and any effective clamp. Other device configuration and absolute-device mappings remain unchanged. Normal and narrow layouts, final release coordinates, search/capture and reset behavior passed.

The live `:0` server is XLibre 25.1.11 with xf86-input-libinput 25.0.1. The release WM re-exec preserved its PID and start ticks, the server identity and six application windows. Intel UHD620 and NVIDIA MX110 hardware rendering passed. The final launcher also passed a real ordinary-user PAM/VT test using its default server without a server override; cleanup restored the original desktop and environment. The earlier missing default-log-directory failure was rolled back, corrected and retested before the successful live transition.

## Package integrity

| Archive | Bytes | SHA-256 |
|---|---:|---|
| `aurora-wm-v0.6.2-linux-aarch64.tar.gz` | 10,979,528 | `da05e6bf4d50d4d38505768a75e67163f6bcbd621f41f0ebc8f93426e778761b` |
| `aurora-wm-v0.6.2-linux-x86_64.tar.gz` | 11,167,658 | `498bb903308b9624d99bffbe402e36482e276519932a00eb685290dd839e7120` |
| `aurora-xlibre-25.1.11-linux-x86_64-v3-glibc 2.42.tar.gz` | 5,362,210 | `7b269d933ffbe5534292821c26e4bb6911849f61d0e96fb1274d16da546f81e5` |

All three archives' internal checksums, ELF identities, source manifests, runtime requirements and launcher parity passed independent QA. The 22 packaged application/server/module ELFs match the tested binaries. All seven uploaded assets, including checksum files, matched GitHub's per-asset SHA-256 fields before publication. The release was then verified public, non-prerelease and latest. An independent final API check reconfirmed the exact tag plus all seven asset names, sizes and digests without redundant downloads.

The native Aurora archive requires **glibc 2.43+**, and its ELF ABI note is Linux 6.1.0. The AArch64 cross-build requires **glibc 2.30+**. The separate XLibre bundle requires **x86-64-v3 and glibc 2.42+**, installs at its compiled `/opt/aurora-xlibre/25.1.11` prefix and includes matching open-source modules. The packages exclude proprietary NVIDIA drivers and private host state. Manifests document loader/shared-library requirements and source pins.

## Validation and timing

| Gate | Result | Elapsed | Peak sampled process-tree RSS |
|---|---|---:|---:|
| `cargo test --locked --all-targets` | 94 passed | 8.220s | 699.30MiB |
| Native locked release build | Passed | 63.466s | 1190.63MiB |
| AArch64 locked zigbuild, glibc 2.30 | Passed | 80.811s | 1289.39MiB |
| Final-source native incremental build | Passed, unchanged ELF | 1.035s | 18.30MiB |
| Final-source AArch64 incremental build | Passed, unchanged ELF | 1.035s | 15.70MiB |
| Atomic native install and same-PID reload | Passed | 1.038s | 15.60MiB |
| Real PAM/local-TTY default-server proof | Passed, both GPUs | 3.224s | See server probe receipt |
| Final XLibre packaging | Passed | 9.354s | See server packaging receipt |
| Independent final package parity | Passed | 2.054s | 42.32MiB |
| GitHub draft asset upload | Passed | 29.516s | 52.90MiB |
| Remote digest verification/publication | Passed | 7.132s | 73.00MiB |
| Independent public/latest/tag/digest API check | Passed | 2.048s | 72.29MiB |

Process-tree CPU/RSS were sampled at one-second intervals for build/test gates. Full native and ARM builds used approximately 1.5 and 1.4 CPU cores on average. The isolated WM runtime sample averaged about 0.43% CPU and peaked near 32 MiB RSS. No listed test or build exceeded five minutes. Existing dead-code warnings remain; they did not affect these gates.

Additional independent checks covered immediate slider release, drag cancellation after changing context, search labels/reveal geometry, shortcut capture, reset, normal/480×800 layout and scroll bounds, session retention, hotplug, driver readback and the legacy fallback. A kernel-input wheel probe produced 30 core scroll events for 50 ticks at factor 0.60 versus 50 at 1.00. Final live checks confirmed real device defaults and unchanged non-speed properties. The isolated `:11` preview also re-execed in the same PID to the final release WM binary; its synthetic input test properties were removed.

The first remote metadata lookup used the public tag endpoint while the release was still a draft and returned 404 before any publication. It was corrected to the observed draft release ID; every asset digest then matched. No failed or unverified asset was published.

## Reproduce and recover

Build from the tag with the locked Cargo commands above. Native package generation is in `scripts/package-native-release.py`; XLibre packaging/install instructions are in `scripts/package-xlibre.py`, `scripts/install-xlibre-bundle.sh` and `docs/xlibre.md`. Native archives include the installer, both session-launcher scripts, application/portal files and three executables.

For a new local text-console session, use `startxaurora`; use `startxaurora --check` or `--dry-run` to inspect it. Existing displays are not replaced automatically. The original distribution server remains available through explicit `startxaurora --xorg`. For a running Aurora update, install atomically and use `--restart-wm` as that session owner; the X server and clients remain alive. Private rollback details remain on the host and are excluded from source and archives.
