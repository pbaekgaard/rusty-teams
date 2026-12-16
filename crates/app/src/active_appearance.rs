use std::time::Duration;

use gpui_kit::*;
use store::Store;

use crate::appearance::{self, AppIcon, AppearanceSettings, SystemTheme, ThemeChoice};
use crate::theme::{self, ColorScheme};
use crate::zoom;

#[derive(Default)]
pub struct ActiveAppearance {
    settings: AppearanceSettings,
    system: SystemTheme,
}

impl Global for ActiveAppearance {}

pub fn system_theme(appearance: WindowAppearance) -> SystemTheme {
    SystemTheme {
        dark: matches!(
            appearance,
            WindowAppearance::Dark | WindowAppearance::VibrantDark
        ),
        high_contrast: appearance::system_high_contrast(),
    }
}

/// How often the Omarchy theme and the user's theme files are checked for changes.
const THEME_FILE_POLL: Duration = Duration::from_secs(2);

pub fn install(store: &Store, cx: &mut App) {
    // Before the settings load: the saved scheme may be an Omarchy or custom one.
    theme::custom::apply_sources(theme::custom::read_sources());
    let settings = appearance::load(store);
    let system = system_theme(cx.window_appearance());
    theme::activate_scheme(settings.color_scheme);
    theme::set_active_shade(settings.theme.shade(system));
    zoom::set_factor(settings.zoom);
    cx.set_global(ActiveAppearance { settings, system });
}

pub fn current(cx: &App) -> AppearanceSettings {
    cx.try_global::<ActiveAppearance>()
        .map(|active| active.settings)
        .unwrap_or_default()
}

fn system(cx: &App) -> SystemTheme {
    cx.try_global::<ActiveAppearance>()
        .map(|active| active.system)
        .unwrap_or_default()
}

fn store_settings(settings: AppearanceSettings, store: &Store, cx: &mut App) {
    appearance::save(store, &settings);
    store_settings_in_memory(settings, cx);
}

fn store_settings_in_memory(settings: AppearanceSettings, cx: &mut App) {
    let system = system(cx);
    cx.set_global(ActiveAppearance { settings, system });
}

fn restyle(cx: &mut App) {
    let active = cx.global::<ActiveAppearance>();
    let shade = active.settings.theme.shade(active.system);
    theme::activate_scheme(active.settings.color_scheme);
    theme::set_active_shade(shade);
    theme::apply(cx);
    cx.refresh_windows();
}

/// Takes the Omarchy and custom themes just read. When they differ from the installed ones, the
/// chosen scheme is looked up again, so a changed theme restyles the app at once. A scheme whose
/// file is gone for a moment (Omarchy rewrites its theme folder when it switches) stays as it
/// was, and the saved choice is untouched.
fn apply_theme_files(sources: Vec<theme::custom::ThemeSource>, cx: &mut App) {
    if !theme::custom::apply_sources(sources) || cx.try_global::<ActiveAppearance>().is_none() {
        return;
    }
    let settings = current(cx);
    let settings = AppearanceSettings {
        color_scheme: theme::scheme_by_id(settings.color_scheme.id)
            .unwrap_or(settings.color_scheme),
        ..settings
    };
    store_settings_in_memory(settings, cx);
    restyle(cx);
}

/// Follows the Omarchy theme and the theme files for as long as the app runs, so switching the
/// desktop theme restyles Rusty Teams without a restart.
pub fn watch_theme_files(cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(THEME_FILE_POLL).await;
            let sources = cx
                .background_spawn(async { theme::custom::read_sources() })
                .await;
            cx.update(|cx| apply_theme_files(sources, cx));
        }
    })
    .detach();
}

pub fn set_color_scheme(scheme: &'static ColorScheme, store: &Store, cx: &mut App) {
    let settings = AppearanceSettings {
        color_scheme: scheme,
        ..current(cx)
    };
    store_settings(settings, store, cx);
    restyle(cx);
}

pub fn set_theme(choice: ThemeChoice, store: &Store, cx: &mut App) {
    let settings = AppearanceSettings {
        theme: choice,
        ..current(cx)
    };
    store_settings(settings, store, cx);
    restyle(cx);
}

pub fn system_appearance_changed(appearance: WindowAppearance, cx: &mut App) {
    let system = system_theme(appearance);
    if cx.try_global::<ActiveAppearance>().is_none() || self::system(cx) == system {
        return;
    }
    let settings = current(cx);
    cx.set_global(ActiveAppearance { settings, system });
    restyle(cx);
}

/// The dock and app grid show the `.desktop` icon; it follows the chosen app icon.
#[cfg(target_os = "linux")]
pub fn show_app_icon_on_desktop(cx: &App) {
    let icon = current(cx).app_icon;
    app_base::linux_desktop::show_app_icon(icon.png(), icon == AppIcon::default());
}

pub fn set_zoom(zoom: f32, store: &Store, cx: &mut App) -> bool {
    let current = current(cx);
    if (current.zoom - zoom).abs() < f32::EPSILON {
        return false;
    }
    let settings = AppearanceSettings { zoom, ..current };
    store_settings(settings, store, cx);
    zoom::set_factor(zoom);
    cx.refresh_windows();
    true
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, MutexGuard};

    use gpui_kit::{TestAppContext, WindowAppearance};
    use store::Store;

    use super::{
        apply_theme_files, current, install, set_color_scheme, set_theme, set_zoom,
        system_appearance_changed,
    };
    use crate::appearance::{self, AppearanceSettings, ThemeChoice};
    use crate::theme::{self, Shade};

    /// The active scheme and shade are process-wide (`theme::set_active_scheme` and
    /// friends), and every test here writes and reads them end to end. The harness
    /// runs tests in parallel threads, so without this lock a sibling `install()`
    /// resets the scheme to the default between one test's write and its assertion.
    static THEME_STATE: Mutex<()> = Mutex::new(());

    fn theme_state() -> MutexGuard<'static, ()> {
        THEME_STATE
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[gpui_kit::test]
    fn switching_saves_and_applies_live(cx: &mut TestAppContext) {
        let _theme_state = theme_state();
        let store = Store::open_in_memory().expect("in-memory store");
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            theme::set_thread_scheme(None);
            theme::set_thread_shade(None);
            assert_eq!(current(cx), AppearanceSettings::default());
            let teams = theme::scheme_by_id("teams").expect("teams scheme");
            set_color_scheme(teams, &store, cx);
            assert_eq!(theme::scheme().id, "teams");
            assert_eq!(theme::accent(), theme::color(teams.dark.accent));
            assert_eq!(appearance::load(&store), current(cx));
            set_theme(ThemeChoice::Light, &store, cx);
            assert_eq!(theme::shade(), Shade::Light);
            assert_eq!(theme::background(), theme::color(teams.light.background));
            assert_eq!(appearance::load(&store).theme, ThemeChoice::Light);
            set_color_scheme(theme::default_scheme(), &store, cx);
            set_theme(ThemeChoice::Dark, &store, cx);
            assert_eq!(theme::scheme().id, "rusty-teams");
            assert_eq!(theme::shade(), Shade::Dark);
        });
    }

    #[gpui_kit::test]
    fn a_changed_omarchy_theme_restyles_the_running_app(cx: &mut TestAppContext) {
        let _theme_state = theme_state();
        let store = Store::open_in_memory().expect("in-memory store");
        let omarchy = |text: &str| {
            vec![theme::custom::ThemeSource {
                id: theme::custom::OMARCHY_ID.to_owned(),
                name: "Omarchy".to_owned(),
                text: text.to_owned(),
            }]
        };
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            apply_theme_files(
                omarchy("background = \"#112233\"\nforeground = \"#e0e0e0\""),
                cx,
            );
            let scheme = theme::scheme_by_id("omarchy").expect("omarchy scheme");
            set_color_scheme(scheme, &store, cx);
            assert_eq!(theme::scheme().id, "omarchy");
            assert_eq!(theme::shade(), Shade::Dark);
            let dark_background = theme::background();

            apply_theme_files(
                omarchy("background = \"#f5f0e0\"\nforeground = \"#202020\""),
                cx,
            );
            assert_eq!(theme::scheme().id, "omarchy");
            assert_eq!(theme::shade(), Shade::Light);
            assert_ne!(theme::background(), dark_background);
            assert_eq!(current(cx).color_scheme.id, "omarchy");

            // Omarchy empties its theme folder while switching; the app keeps the last look.
            let light_background = theme::background();
            apply_theme_files(Vec::new(), cx);
            assert_eq!(theme::scheme().id, "omarchy");
            assert_eq!(theme::background(), light_background);

            set_color_scheme(theme::default_scheme(), &store, cx);
        });
    }

    #[gpui_kit::test]
    fn follow_os_tracks_the_window_appearance_at_runtime(cx: &mut TestAppContext) {
        let _theme_state = theme_state();
        let store = Store::open_in_memory().expect("in-memory store");
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            set_theme(ThemeChoice::FollowOperatingSystem, &store, cx);
            system_appearance_changed(WindowAppearance::Dark, cx);
            assert_eq!(theme::shade(), Shade::Dark);
            system_appearance_changed(WindowAppearance::Light, cx);
            assert_eq!(theme::shade(), Shade::Light);
            set_theme(ThemeChoice::Dark, &store, cx);
            system_appearance_changed(WindowAppearance::Light, cx);
            assert_eq!(theme::shade(), Shade::Dark);
        });
    }

    #[gpui_kit::test]
    fn zoom_is_saved_and_unchanged_steps_report_nothing(cx: &mut TestAppContext) {
        let _theme_state = theme_state();
        let store = Store::open_in_memory().expect("in-memory store");
        cx.update(|cx| {
            gpui_kit::init(cx);
            install(&store, cx);
            assert!(set_zoom(1.25, &store, cx));
            assert!(!set_zoom(1.25, &store, cx));
            assert_eq!(appearance::load(&store).zoom, 1.25);
            assert!(set_zoom(1., &store, cx));
        });
    }
}
