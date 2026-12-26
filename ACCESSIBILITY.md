# Accessibility Statement — Veyll Trace

**Veyll Trace** (`veyl-lang/trace`) is designed to conform to **WCAG 2.1 Level AA** across all user-facing interfaces: the `veyl-trace` CLI, the `trace-tui` Ratatui workbench, and the `trace-web` offline Web Inspector.

---

## 1. Non-Colour State Encoding (WCAG 1.4.1)

Trace never communicates timeline, constraint, or verification state by colour alone. Every status indicator pairs colour with a distinct geometric marker:

| Marker | Meaning |
| :--- | :--- |
| `●` | Verified / Satisfied / Active / Identical / Survives |
| `▲` | Branched / Converged / Diverged / Mutated |
| `✕` | Violated / Pruned / Tampered / Invalid |

---

## 2. Contrast, Themes & `NO_COLOR=1` (WCAG 1.4.3 / 1.4.11)

- **Dark Theme (Primary):** `#F1F3F7` primary text on `#0A0C10` / `#0F1219` / `#151923` surfaces (>13:1 contrast) with `#E5A93C` Constraint Amber accent (>9.2:1 contrast).
- **Light Theme:** `#0E1117` primary text on `#F8F9FB` / `#FFFFFF` surfaces (>16:1 contrast) with `#B57812` Ochre accent.
- **TUI `ThemeMode`:** Switch between `Dark`, `Light`, and `NoColor` via `t` or `:theme`.
- **`NO_COLOR=1` CLI Mode:** Setting `NO_COLOR=1` disables all ANSI escape sequences while retaining `●`, `▲`, and `✕` markers and structured alignment for screen readers and plain-text logs.

---

## 3. Keyboard Navigation & Screen Reader Support (WCAG 2.1.1 / 4.1.2)

- **Web Inspector (`veyl-trace serve`):**
  - `←` / `→` step backward/forward by tick; `↑` / `↓` switch timelines; `Space` toggles playback; `1`–`4` switch tabs (`Graph`, `Mutations`, `Diff`, `Explain`); `Ctrl+K` opens the Command Palette.
  - Tabs expose `role="tablist"`, `role="tab"`, and `aria-selected`; the bifurcation SVG (`#dagSvg`) carries `role="img"` and descriptive `aria-label`s; dynamic status regions (`#merkleBadge`, `#cursorLabel`, `#prunedCallout`) use `aria-live="polite"`.
- **Ratatui TUI (`veyl-trace tui`):**
  - Full keyboard-only operation (`h`/`l` or `←`/`→` for ticks, `j`/`k` or `↑`/`↓` for timelines, `Home`/`End`, `Tab` for views, `w` for watches, `m`/`'` for bookmarks, `/` for queries, `:` for commands, `?` for help overlay).

---

## 4. Reduced Motion (WCAG 2.3.3)

`trace-web` honours `@media (prefers-reduced-motion: reduce)` and provides a manual **Motion** toggle (`[data-reduced-motion="true"]`) to disable CSS transitions.

---

## 5. Audit & Feedback

- Detailed verification findings and automated test coverage are documented in [docs/WCAG_AUDIT.md](docs/WCAG_AUDIT.md).
- To report an accessibility barrier, please open an issue via [GitHub Issues](https://github.com/veyll-lang/trace/issues/new/choose).
