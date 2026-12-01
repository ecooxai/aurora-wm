# Aurora Files v0.6.3 release candidate

The Files media and running-app changes are on branch `gpt-6.2-astra-files_intake_plan-files-media-integration`, started from `d73c0dfe3e81afe9da910c018eeb2b20ae379cf8`. Remote and local main already contained the earlier Files work through `d6389a0`. The previous release handoff is [archived](archive/continue-2026-12-01-files-media-integration.md).

## Candidate behavior

New Files windows use a 500-logical-pixel default height, bounded on short displays. The WM lists Files with other running apps. The WM and Files each show their version for three seconds at startup. Image and video viewers own their overlay controls, use integer 10-percentage-point zoom levels, and accept two-finger input. Video seeking remains available below the image with controls hidden.

The video backend runs system `ffprobe` and `ffmpeg` on a worker. It keeps the newest decoded frame, paces it by the normalized output timebase, and coalesces seek requests. The worker sends audio to an available PulseAudio-compatible server or ALSA device and can continue with video if the sink fails. The renderer raises detail once when the physical viewport or manual zoom needs it. Runtime requirements are included in [the release notes](../dist/RELEASE_NOTES_v0.6.3.md).

## Verification before release builds

- Final debug Files candidate SHA-256 `88b15e570a27975c707212a0fb6960449419bad233064266fd9035d0dd604135` passed the private Xorg touchscreen test. A separate raw-only XI2 observer saw 10 touch starts, 52 updates and 10 touch ends. A 100-pixel image ruler measured 50 then 40 pixels after pinching. A 40-pixel video ruler measured 72 pixels at 180%. With the overlay hidden and video paused, a 70% touch and 35% drag showed seconds 16 and 8 of a 24-second clip. The test took 11.257s with 18.6% peak sampled CPU and 160.6 MiB peak test-tree RSS.
- A private PipeWire/Pulse monitor captured a 200 Hz fixture tone, silence through pause and seeking, and the expected 340 Hz tone after resuming in the eighth second. The isolated test took 4.114s and had no access to a physical sound device.
- A 1080p/30 input produced 59 frames in two seconds at the default 720p tier. A paused detail upgrade returned a full-HD frame in 145 ms at exactly 1250 ms media time. Ten repeated hints left the paused frame stable. Resuming yielded 42 full-HD frames during a 1.5-second observation, with one owned decoder.
- Raw sample logs are in `.git/aurora-files-touch-qa/`, `.git/aurora-ffmpeg-backend-qa/`, `.git/gpt-6.2-astra-media_input-v0.6.3/` and `.git/gpt-6.2-astra-wm_chrome-v0.6.3/`. The early experimental backend preceded the final FFmpeg candidate. Use the final named/hash-matched receipts for release claims.

## Release operations

Run the locked all-target test suite and both architecture-specific release builds from the candidate commit as the desktop account. Keep one-second process-tree CPU/RSS records in `.git/aurora-release-v0.6.3/`. Package verified native and ARM64 binaries with the installer and audited per-binary ELF/build metadata. Publish only after final QA, provenance checks and checksum verification.

At task intake, the main XLibre server on display `:0` was PID 479502, Aurora WM PID 479947, Files PID 480321 and Hiddify PID 480015. Recheck identities before a live update. Use the same-PID WM restart and atomic executable installation described in AGENTS.md. The isolated preview on `:11` had Xvfb PID 411386 and WM PID 411394.
