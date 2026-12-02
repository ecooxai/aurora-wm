# Aurora WM and Files v0.6.6 release candidate

Work starts from the published [v0.6.5 handoff](archive/continue-2026-12-02-v0.6.5.md) at documentation commit `41efcfc`. The new Power work covers current CPU frequency in MHz, stable clock and utilization columns, right-aligned battery wattage and reduced Settings right padding.

## Verification

Compare the displayed current frequency with per-policy or per-CPU observations. Record a no-added-load sample and a bounded single-thread load. Use a mixed-frequency fixture to distinguish a package-wide average from the fastest sampled policy. Check the one-to-three-digit percent transition and charging/discharging values in a narrow Settings window. The current test host has no system battery. Label controlled battery measurements as fixtures.

Keep the physical desktop and user clients in place during private tests. The v0.6.5 release used Xorg 21.1.23 on :0 with both Intel and NVIDIA direct rendering. Reconfirm actual owners before reloading a live WM. The retained :11 preview was absent at the start of this task.
