# Keyboard input controls and XLibre session

Task branch: `gpt-6.2-astra-project_intake-keyboard-pointer-xlibre`, based on v0.6.1 commit `7c707df`.

- Add adjustable pointer and scrolling speeds to Settings → Keyboard, with conservative scrolling and a modest pointer boost reset on each WM start.
- The keyboard sidebar icon should include a small pointer triangle.
- Stage the current XLibre X server and a `startxaurora` launcher; verify NVIDIA rendering before the coordinated physical display replacement.
- Baseline host display `:0`: user `a`, startx/xinit, `/usr/lib/Xorg`; XRandR modesetting provider; NVIDIA GeForce MX110 driver 580.173.02 present. Only `:0` existed at task intake.
- No physical X server restart has been performed for this task yet. Preserve current desktop clients during isolated WM testing.
- Previous release handoff: `agent/archive/continue-2026-12-01-keyboard-pointer-xlibre.md`.

Implementation and verification results will be recorded here as they complete.
