# ADR 0043: Theme files and an Omarchy scheme that follows the desktop

## Context

Rusty Teams ships a fixed list of color schemes. People who run Omarchy (a Hyprland-based Linux distribution) change their desktop theme often, and expect every app to follow. Omarchy writes the applied theme to `~/.local/state/omarchy/current/theme/colors.toml` (flat `key = "#rrggbb"` TOML) and its name to `current/theme.name`. The options were to add more hard-coded schemes, to read Omarchy's files at runtime, or to wait for a portal color-scheme API, which carries only light/dark and no palette.

## Decision

- A color scheme can come from a theme file. The file is the same flat TOML Omarchy writes, so an Omarchy theme can be copied into `~/.config/rusty-teams/themes/` as it is (`RUSTY_TEAMS_THEMES_DIR` overrides the folder). Only `background` and `foreground` are required. `accent` (or `blue`), `red`, `green`, `yellow`, `mode` and `name` are read when present. Every other palette role is derived from those and checked for text contrast, so a short theme still renders every surface.
- On Linux, when Omarchy's applied theme exists, an "Omarchy" scheme is offered. It is built from that file and is always just called "Omarchy", whichever theme is applied.
- Theme files are polled every two seconds off the UI thread. A change rebuilds the schemes and restyles the running app, so switching the Omarchy theme needs no restart. A scheme whose file is briefly missing (Omarchy rewrites the folder when it switches) keeps its last look, and the saved choice is never overwritten.
- A scheme from a file is locked to its own light or dark shade (`mode`, or guessed from the background). The Light/Dark/Follow setting does not apply to it, High contrast still does, and the Theme row says so.

## Consequences

- Omarchy users get a scheme that follows their desktop, and anyone can add themes without a rebuild.
- Derived palettes will not match a hand-tuned scheme on every surface. A theme file only sets the base colors.
- Polling is cheap but not instant, up to two seconds. A file watcher could replace it later.
- Each theme change leaks one small scheme for the life of the process, because schemes are `&'static`.
- Not done: themes for macOS or Windows desktops, a theme editor, and per-theme light/dark pairs.
