# Veyll Trace WCAG 2.1 AA & `NO_COLOR=1` Accessibility Audit (`v0.9.0`)

**Scope:** `veyl-trace` CLI, `trace-tui`, `trace-web`

## 1. Non-Colour State Encoding (WCAG 1.4.1)
Every timeline, constraint, verification, diff, and audit status pairs colour with an unambiguous geometric marker:
- `●` — Verified / Satisfied / Active / Identical / Survives
- `▲` — Branched / Converged / Diverged / Mutated
- `✕` — Violated / Pruned / Tampered / Invalid

## 2. Contrast & Theme Tokens (WCAG 1.4.3 / 1.4.11)
- **Dark-first palette (`[data-theme="dark"]`):** `#F1F3F7` primary text on `#0A0C10` / `#0F1219` / `#151923` surfaces (>13:1 contrast); `#E5A93C` Constraint Amber accent on `#0A0C10` (>9.2:1 contrast).
- **Light palette (`[data-theme="light"]`):** `#0E1117` primary text on `#F8F9FB` / `#FFFFFF` surfaces (>16:1 contrast); `#B57812` Ochre accent.
- **TUI `ThemeMode`:** `Dark`, `Light`, and `NoColor` (`t` key or `:theme` command).

## 3. Keyboard Navigation & Screen Reader Landmarks (WCAG 2.1.1 / 4.1.2)
- **`trace-web`:**
  - `←` / `→` steps backward/forward by tick; `↑` / `↓` switches active timeline; `1`/`2`/`3`/`4` switches inspector tabs (`role="tablist"`, `role="tab"`, `aria-selected`).
  - Toolbar controls, tick slider, and `#dagSvg` (`role="img"`) carry descriptive `aria-label` attributes; live status regions (`#merkleBadge`, `#cursorLabel`, `#prunedCallout`) use `aria-live="polite"`.
- **`trace-tui`:**
  - Full keyboard control (`h`/`l`/`←`/`→`, `j`/`k`/`↑`/`↓`, `Home`/`End`, `Tab`, `:`, `?` help overlay).

## 4. Motion & `NO_COLOR=1` Compliance (WCAG 2.3.3)
- `trace-web` honours `@media (prefers-reduced-motion: reduce)` and provides a manual `Motion` toggle (`[data-reduced-motion="true"]`) disabling all CSS transitions.
- `veyl-trace` CLI commands emit plain, ANSI-free text under `NO_COLOR=1` while preserving `●`, `▲`, and `✕` markers (`test_cli_v090_completions_manpage_and_no_color_wcag`).
