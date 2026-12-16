//! Color schemes read from theme files: the current Omarchy theme and the user's own.
//!
//! A theme file is the flat `key = "#rrggbb"` TOML that Omarchy writes to `colors.toml`, so an
//! Omarchy theme can be dropped into the themes folder as it is. Only `background` and
//! `foreground` are required; `accent` (or `blue`), `red`, `green`, `yellow`, `mode` ("dark" or
//! "light") and `name` are read when present. Every other palette role is derived from them and
//! checked for contrast, so a theme with only a handful of colors still renders every surface.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use super::schemes::{ColorScheme, Palette, Shade, set_extra_schemes};

pub const OMARCHY_ID: &str = "omarchy";
const USER_ID_PREFIX: &str = "custom-";
const THEMES_DIR_ENV: &str = "RUSTY_TEAMS_THEMES_DIR";
const WHITE: u32 = 0xffffff;
const BLACK: u32 = 0x000000;

/// A theme file as read from disk. Equal sources build equal schemes, so a poll that finds the
/// same sources changes nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeSource {
    pub id: String,
    pub name: String,
    pub text: String,
}

static INSTALLED: Mutex<Option<Vec<ThemeSource>>> = Mutex::new(None);

/// Where the user's own theme files live: `~/.config/rusty-teams/themes` on Linux.
pub fn themes_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(THEMES_DIR_ENV).filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    directories::BaseDirs::new().map(|base| base.config_dir().join("rusty-teams").join("themes"))
}

/// Omarchy keeps the applied theme at `$XDG_STATE_HOME/omarchy/current/theme`.
pub fn omarchy_theme_dir() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            directories::BaseDirs::new().map(|base| base.home_dir().join(".local").join("state"))
        })?;
    Some(state.join("omarchy").join("current"))
}

pub fn omarchy_available() -> bool {
    omarchy_theme_dir().is_some_and(|dir| dir.join("theme").join("colors.toml").is_file())
}

/// Reads the Omarchy theme and the user's theme files. Slow enough (file system) to keep off
/// the UI thread.
pub fn read_sources() -> Vec<ThemeSource> {
    let mut sources = Vec::new();
    sources.extend(omarchy_theme_dir().and_then(|dir| omarchy_source(&dir)));
    sources.extend(
        themes_dir()
            .map(|dir| user_sources(&dir))
            .unwrap_or_default(),
    );
    sources
}

/// Replaces the Omarchy and custom schemes when `sources` differ from the installed ones.
/// Returns whether anything changed.
pub fn apply_sources(sources: Vec<ThemeSource>) -> bool {
    install(sources)
}

fn install(sources: Vec<ThemeSource>) -> bool {
    let mut installed = INSTALLED.lock().unwrap_or_else(PoisonError::into_inner);
    if installed.as_deref().unwrap_or_default() == sources.as_slice() {
        return false;
    }
    // Schemes live for the whole run (`&'static`); a theme switch leaks a few hundred bytes.
    let schemes = sources
        .iter()
        .filter_map(scheme_from_source)
        .map(|scheme| &*Box::leak(Box::new(scheme)))
        .collect();
    set_extra_schemes(schemes);
    *installed = Some(sources);
    true
}

/// `current` is Omarchy's `current` state folder, holding `theme/colors.toml` and `theme.name`.
pub fn omarchy_source(current: &Path) -> Option<ThemeSource> {
    let text = std::fs::read_to_string(current.join("theme").join("colors.toml")).ok()?;
    let theme_name = std::fs::read_to_string(current.join("theme.name"))
        .ok()
        .map(|name| prettify(name.trim()))
        .filter(|name| !name.is_empty());
    let name = match theme_name {
        Some(theme) => format!("Omarchy ({theme})"),
        None => "Omarchy".to_owned(),
    };
    Some(ThemeSource {
        id: OMARCHY_ID.to_owned(),
        name,
        text,
    })
}

/// Every `*.toml` in `dir`, in file name order. A file that cannot be read is skipped.
pub fn user_sources(dir: &Path) -> Vec<ThemeSource> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .filter_map(|path| {
            let stem = path.file_stem()?.to_str()?;
            let slug = slug(stem);
            if slug.is_empty() {
                return None;
            }
            let text = std::fs::read_to_string(&path).ok()?;
            let name = parse_flat(&text)
                .remove("name")
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| prettify(stem));
            Some(ThemeSource {
                id: format!("{USER_ID_PREFIX}{slug}"),
                name,
                text,
            })
        })
        .collect()
}

fn slug(stem: &str) -> String {
    stem.chars()
        .map(|c| c.to_ascii_lowercase())
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_owned()
}

/// `tokyo-night` and `tokyo_night` become `Tokyo Night`.
fn prettify(stem: &str) -> String {
    stem.split(['-', '_', ' '])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn scheme_from_source(source: &ThemeSource) -> Option<ColorScheme> {
    let theme = Theme::parse(&source.text)?;
    let palette = theme.palette();
    let shade = palette.shade;
    Some(ColorScheme {
        id: leak(source.id.clone()),
        name: leak(source.name.clone()),
        dark: theme.palette(),
        light: palette,
        locked_shade: Some(shade),
    })
}

fn leak(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// `key = "value"` lines up to the first `[table]`. Unquoted and single-quoted values and
/// trailing `#` comments are accepted.
fn parse_flat(text: &str) -> HashMap<String, String> {
    let mut values = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            break;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() || key.starts_with('#') {
            continue;
        }
        values.insert(key.to_owned(), unquote(value.trim()));
    }
    values
}

fn unquote(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(quote @ ('"' | '\'')) => chars.take_while(|c| *c != quote).collect(),
        _ => value
            .split_once(" #")
            .map_or(value, |(value, _)| value)
            .trim()
            .to_owned(),
    }
}

fn parse_hex(value: &str) -> Option<u32> {
    let digits = value
        .trim()
        .trim_start_matches('#')
        .trim_start_matches("0x");
    match digits.len() {
        6 => u32::from_str_radix(digits, 16).ok(),
        3 => {
            let short = u32::from_str_radix(digits, 16).ok()?;
            let expand = |shift: u32| ((short >> shift) & 0xf) * 0x11;
            Some(expand(8) << 16 | expand(4) << 8 | expand(0))
        }
        _ => None,
    }
}

struct Theme {
    dark: bool,
    background: u32,
    foreground: u32,
    accent: Option<u32>,
    red: Option<u32>,
    green: Option<u32>,
    amber: Option<u32>,
}

impl Theme {
    fn parse(text: &str) -> Option<Theme> {
        let values = parse_flat(text);
        let color = |key: &str| values.get(key).and_then(|value| parse_hex(value));
        let background = color("background")?;
        let foreground = color("foreground")?;
        let dark = match values
            .get("mode")
            .map(|mode| mode.trim().to_ascii_lowercase())
        {
            Some(mode) if mode == "light" => false,
            Some(mode) if mode == "dark" => true,
            _ => luminance(background) < 0.4,
        };
        Some(Theme {
            dark,
            background,
            foreground,
            accent: color("accent").or_else(|| color("blue")),
            red: color("red"),
            green: color("green"),
            amber: color("yellow").or_else(|| color("orange")),
        })
    }

    fn palette(&self) -> Palette {
        let dark = self.dark;
        let (shade, extreme, base) = if dark {
            (Shade::Dark, WHITE, super::schemes::DARK_BASE)
        } else {
            (Shade::Light, BLACK, super::schemes::LIGHT_BASE)
        };
        let (background, foreground) = (self.background, self.foreground);
        let accent = self
            .accent
            .unwrap_or(if dark { 0xce6a3b } else { 0xb4501f });
        let toward_text = |t: f64| mix(background, foreground, t);
        let pick = |dark_value: f64, light_value: f64| if dark { dark_value } else { light_value };

        let ground = if dark {
            mix(background, BLACK, 0.35)
        } else {
            toward_text(0.07)
        };
        let surface = background;
        let reply_surface = if dark {
            toward_text(0.03)
        } else {
            mix(background, WHITE, 0.4)
        };
        let row_hover = toward_text(pick(0.05, 0.04));
        let surface_raised = if dark {
            toward_text(0.08)
        } else {
            mix(background, WHITE, 0.6)
        };
        let popup = if dark {
            toward_text(0.12)
        } else {
            surface_raised
        };
        let popup_hover = toward_text(pick(0.17, 0.06));
        let popup_nested = if dark {
            toward_text(0.16)
        } else {
            surface_raised
        };
        let popup_nested_hover = toward_text(pick(0.21, 0.09));
        let border = toward_text(pick(0.10, 0.12));
        let border_strong = toward_text(pick(0.20, 0.22));

        let tint = |t: f64| mix(background, accent, t);
        let bubble_own = tint(pick(0.28, 0.16));
        let bubble_other = surface_raised;
        let grounds = [
            ground,
            surface,
            reply_surface,
            row_hover,
            surface_raised,
            popup,
            bubble_other,
            bubble_own,
        ];
        let readable =
            |color: u32, minimum: f64| ensure_contrast(color, &grounds, extreme, minimum);

        let text = readable(foreground, 4.5);
        let accent_text = readable(accent, 3.);
        let red = self.red.unwrap_or(if dark { 0xef4444 } else { 0xc81e1e });
        let mention_background = tint(pick(0.2, 0.12));
        let on_accent = if contrast(WHITE, accent) >= contrast(BLACK, accent) {
            WHITE
        } else {
            BLACK
        };
        let alpha = |color: u32, alpha: u32| color << 8 | alpha;

        Palette {
            shade,
            background: ground,
            surface,
            surface_raised,
            row_hover,
            popup,
            popup_hover,
            popup_nested,
            popup_nested_hover,
            reply_surface,
            border,
            border_strong,
            foreground: text,
            text_strong: readable(mix(text, background, 0.05), 4.5),
            text_soft: readable(mix(text, background, 0.14), 4.5),
            text_muted: readable(mix(text, background, 0.35), 3.),
            text_faint: readable(mix(text, background, 0.48), 2.5),
            accent,
            accent_text,
            accent_soft: mix(accent, extreme, 0.5),
            accent_strong: mix(accent, BLACK, pick(0.3, 0.2)),
            on_accent,
            bubble_own,
            bubble_other,
            reaction_on_own: tint(pick(0.4, 0.28)),
            mention_background,
            mention_background_own: tint(pick(0.32, 0.24)),
            own_meta: ensure_contrast(mix(text, accent, 0.3), &[bubble_own], extreme, 3.),
            own_read: accent_text,
            drop_background: alpha(accent, 0x14),
            selection: alpha(accent, if dark { 0x66 } else { 0x40 }),
            rule_own: tint(pick(0.5, 0.35)),
            badge_muted: border_strong,
            toast_mention: mention_background,
            green: self.green.unwrap_or(if dark { 0x22c55e } else { 0x16a34a }),
            red,
            red_soft: readable(mix(red, extreme, 0.25), 3.),
            red_tint: readable(mix(red, extreme, 0.5), 3.),
            amber: self.amber.unwrap_or(if dark { 0xfbbf24 } else { 0xc27c0e }),
            close_button_hover: 0xc42b1c,
            close_button_pressed: 0xb5271a,
            ..base
        }
    }
}

fn channels(hex: u32) -> [f64; 3] {
    [16, 8, 0].map(|shift| f64::from((hex >> shift) & 0xff))
}

/// Linear blend in sRGB: `0.` is `from`, `1.` is `to`.
fn mix(from: u32, to: u32, t: f64) -> u32 {
    let [a, b] = [channels(from), channels(to)];
    (0..3).fold(0, |color, i| {
        let value = (a[i] + (b[i] - a[i]) * t).round().clamp(0., 255.) as u32;
        color << 8 | value
    })
}

fn luminance(hex: u32) -> f64 {
    let linear = |value: f64| {
        let value = value / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let [red, green, blue] = channels(hex).map(linear);
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}

fn contrast(first: u32, second: u32) -> f64 {
    let (first, second) = (luminance(first), luminance(second));
    (first.max(second) + 0.05) / (first.min(second) + 0.05)
}

/// Moves `color` toward `toward` until it reads on every ground, or reaches `toward`.
fn ensure_contrast(color: u32, grounds: &[u32], toward: u32, minimum: f64) -> u32 {
    const STEPS: u32 = 20;
    (0..=STEPS)
        .map(|step| mix(color, toward, f64::from(step) / f64::from(STEPS)))
        .find(|candidate| {
            grounds
                .iter()
                .all(|ground| contrast(*candidate, *ground) >= minimum)
        })
        .unwrap_or(toward)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE_DARK: &str = r##"
accent = "#61afef"
selection = "#3e4451"
background = "#282c34"
foreground = "#abb2bf"
red = "#e06c75"
yellow = "#e5c07b"
green = "#98c379"
blue = "#61afef"
mode = "dark"
hyprland_active_border = "rgba(61afefff) rgba(56b6c2ff) 90deg"
"##;
    const CATPPUCCIN_LATTE: &str = r##"
mode = "light"
accent = "#1e66f5"
background = "#eff1f5"
foreground = "#4c4f69"
red = "#d20f39"
yellow = "#df8e1d"
green = "#40a02b"
"##;
    const WHITE_THEME: &str = r##"
mode = "light"
accent = "#6e6e6e"
background = "#ffffff"
foreground = "#000000"
red = "#2a2a2a"
"##;
    const VANTABLACK: &str = r##"
mode = "dark"
accent = "#8d8d8d"
background = "#000000"
foreground = "#ffffff"
"##;
    const LOW_CONTRAST: &str = r##"
background = "#303030"
foreground = "#4a4a4a"
accent = "#404040"
"##;
    const SAMPLES: [&str; 5] = [
        ONE_DARK,
        CATPPUCCIN_LATTE,
        WHITE_THEME,
        VANTABLACK,
        LOW_CONTRAST,
    ];

    fn palette(text: &str) -> Palette {
        Theme::parse(text).expect("sample theme").palette()
    }

    #[test]
    fn flat_toml_ignores_comments_quotes_and_tables() {
        let values = parse_flat(
            "# a comment\nname = \"My Theme\"  # trailing\nbackground = '#101010'\nraw = #fff # c\n[extra]\nlate = \"x\"",
        );
        assert_eq!(values["name"], "My Theme");
        assert_eq!(values["background"], "#101010");
        assert_eq!(values["raw"], "#fff");
        assert!(!values.contains_key("late"));
    }

    #[test]
    fn hex_accepts_short_and_prefixed_forms() {
        assert_eq!(parse_hex("#1e66f5"), Some(0x1e66f5));
        assert_eq!(parse_hex("1e66f5"), Some(0x1e66f5));
        assert_eq!(parse_hex("0x1e66f5"), Some(0x1e66f5));
        assert_eq!(parse_hex("#fa0"), Some(0xffaa00));
        assert_eq!(parse_hex("#12345"), None);
        assert_eq!(parse_hex("red"), None);
    }

    #[test]
    fn a_theme_needs_a_background_and_a_foreground() {
        assert!(Theme::parse("foreground = \"#ffffff\"").is_none());
        assert!(Theme::parse("background = \"#000000\"").is_none());
        assert!(Theme::parse("background = \"nope\"\nforeground = \"#fff\"").is_none());
        assert!(Theme::parse("background = \"#000\"\nforeground = \"#fff\"").is_some());
    }

    #[test]
    fn mode_is_read_or_guessed_from_the_background() {
        assert_eq!(palette(ONE_DARK).shade, Shade::Dark);
        assert_eq!(palette(CATPPUCCIN_LATTE).shade, Shade::Light);
        let guessed = "background = \"#f0f0f0\"\nforeground = \"#101010\"";
        assert_eq!(palette(guessed).shade, Shade::Light);
        let forced = "mode = \"dark\"\nbackground = \"#f0f0f0\"\nforeground = \"#101010\"";
        assert_eq!(palette(forced).shade, Shade::Dark);
    }

    #[test]
    fn a_derived_scheme_is_locked_to_its_own_shade() {
        let source = ThemeSource {
            id: OMARCHY_ID.to_owned(),
            name: "Omarchy (One Dark Pro)".to_owned(),
            text: CATPPUCCIN_LATTE.to_owned(),
        };
        let scheme = scheme_from_source(&source).unwrap();
        assert_eq!(scheme.effective_shade(Shade::Dark), Shade::Light);
        assert_eq!(
            scheme.palette(Shade::Dark).background,
            scheme.light.background
        );
        assert_eq!(
            scheme.effective_shade(Shade::HighContrast),
            Shade::HighContrast
        );
    }

    #[test]
    fn text_stays_readable_on_every_surface_of_every_derived_palette() {
        for (index, sample) in SAMPLES.iter().enumerate() {
            let palette = palette(sample);
            let grounds = [
                palette.background,
                palette.surface,
                palette.reply_surface,
                palette.row_hover,
                palette.surface_raised,
                palette.popup,
                palette.bubble_other,
                palette.bubble_own,
            ];
            let checks = [
                ("foreground", palette.foreground, 4.5),
                ("text_soft", palette.text_soft, 4.5),
                ("text_muted", palette.text_muted, 3.),
                ("text_faint", palette.text_faint, 2.5),
                ("accent_text", palette.accent_text, 3.),
            ];
            for (name, text, minimum) in checks {
                for ground in grounds {
                    let ratio = contrast(text, ground);
                    assert!(
                        ratio >= minimum,
                        "sample {index}: {name} #{text:06x} on #{ground:06x} is {ratio:.2}"
                    );
                }
            }
            assert!(
                contrast(palette.on_accent, palette.accent) >= 4.5,
                "sample {index}: on_accent"
            );
            assert!(
                contrast(palette.own_meta, palette.bubble_own) >= 3.,
                "sample {index}: own_meta"
            );
        }
    }

    #[test]
    fn dark_surfaces_lift_toward_the_foreground() {
        let palette = palette(ONE_DARK);
        let layers = [
            palette.background,
            palette.surface,
            palette.reply_surface,
            palette.row_hover,
            palette.surface_raised,
            palette.popup,
            palette.popup_hover,
        ];
        assert!(
            layers.windows(2).all(|pair| pair[0] < pair[1]),
            "{layers:x?}"
        );
        assert!(palette.popup_nested_hover > palette.popup_nested);
    }

    #[test]
    fn missing_colors_fall_back_to_the_app_defaults() {
        let palette = palette(LOW_CONTRAST);
        assert_eq!(palette.green, 0x22c55e);
        assert_eq!(palette.red, 0xef4444);
        let omarchy_blue = palette_with("blue = \"#112233\"");
        assert_eq!(omarchy_blue.accent, 0x112233);
    }

    fn palette_with(extra: &str) -> Palette {
        palette(&format!(
            "background = \"#202020\"\nforeground = \"#e0e0e0\"\n{extra}"
        ))
    }

    #[test]
    fn user_themes_are_found_by_file_name_with_their_own_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("sunset_glow.toml"), ONE_DARK).unwrap();
        std::fs::write(
            dir.path().join("Named.toml"),
            format!("name = \"Fancy\"\n{CATPPUCCIN_LATTE}"),
        )
        .unwrap();
        std::fs::write(dir.path().join("notes.txt"), "ignored").unwrap();
        let sources = user_sources(dir.path());
        let found: Vec<_> = sources
            .iter()
            .map(|source| (source.id.as_str(), source.name.as_str()))
            .collect();
        assert_eq!(
            found,
            [
                ("custom-named", "Fancy"),
                ("custom-sunset-glow", "Sunset Glow")
            ]
        );
        assert!(user_sources(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn omarchy_source_names_the_applied_theme() {
        let current = tempfile::tempdir().unwrap();
        std::fs::create_dir(current.path().join("theme")).unwrap();
        assert!(omarchy_source(current.path()).is_none());
        std::fs::write(current.path().join("theme").join("colors.toml"), ONE_DARK).unwrap();
        assert_eq!(omarchy_source(current.path()).unwrap().name, "Omarchy");
        std::fs::write(current.path().join("theme.name"), "one-dark-pro\n").unwrap();
        let source = omarchy_source(current.path()).unwrap();
        assert_eq!(
            (source.id.as_str(), source.name.as_str()),
            ("omarchy", "Omarchy (One Dark Pro)")
        );
    }

    #[test]
    fn installing_the_same_sources_twice_changes_nothing_and_built_ins_stay_put() {
        let source = |text: &str| ThemeSource {
            id: "custom-install-test".to_owned(),
            name: "Install test".to_owned(),
            text: text.to_owned(),
        };
        install(vec![source(ONE_DARK)]);
        let first = super::super::scheme_by_id("custom-install-test").unwrap();
        assert!(!install(vec![source(ONE_DARK)]));
        assert!(std::ptr::eq(
            first,
            super::super::scheme_by_id("custom-install-test").unwrap()
        ));
        assert!(install(vec![source(CATPPUCCIN_LATTE)]));
        let second = super::super::scheme_by_id("custom-install-test").unwrap();
        assert_eq!(second.locked_shade, Some(Shade::Light));
        install(Vec::new());
        assert!(super::super::scheme_by_id("custom-install-test").is_none());

        let shadow = ThemeSource {
            id: "teams".to_owned(),
            name: "Fake".to_owned(),
            text: ONE_DARK.to_owned(),
        };
        install(vec![shadow]);
        assert_eq!(super::super::scheme_by_id("teams").unwrap().name, "Teams");
        install(Vec::new());
    }
}
