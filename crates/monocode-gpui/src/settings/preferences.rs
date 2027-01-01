//! App-wide preferences the Settings pages edit. Defaults are the React
//! app's (`settings.ts`, `appearance.ts`, `displayPrefs.ts`, `sounds.ts`).
use monocode_core::provider::Kind;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use super::glass_themes::{GlassTheme, find as find_glass_theme};

/// What dark and light mode open with.
const DARK_THEME: &str = "grey";
const LIGHT_THEME: &str = "white";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Preferences {
    // General
    pub sounds: bool,
    pub notifications: bool,
    pub project_notifications: serde_json::Value,
    pub notification_projects: serde_json::Value,
    pub file_tabs: String,
    pub file_word_wrap: bool,
    pub file_view_mode: String,
    #[serde(default)]
    pub tab_animations: bool,
    pub notes: bool,
    pub quick_composer: bool,
    /// Global search floats as a command panel instead of opening a page.
    pub search_panel: bool,
    pub working_agents: bool,
    pub close_to_tray: bool,
    /// Running an action shows the terminal it runs in.
    pub action_opens_terminal: bool,
    /// Legacy: the new layout opens the terminal as a right panel tab, not a
    /// dock. Read when `terminal_placement` is unset, and kept in step with it.
    pub terminal_in_panel: bool,
    /// Where terminals open: "bottom" (the dock), "panel" (the right panel's
    /// Terminal tab) or "title" (their own title bar tabs). Empty falls back
    /// to `terminal_in_panel`.
    pub terminal_placement: String,
    // Appearance
    pub theme: String,
    /// The themes dark and light mode show: ids from `GLASS_THEMES`.
    pub glass_dark: String,
    pub glass_light: String,
    /// Zero is a solid window, `None` is glass. It was once a percentage, so
    /// any other number means glass too.
    pub glass_clear: Option<u32>,
    pub wayland_window_decorations: bool,
    // Retain the legacy inset-only key when reading and saving preferences.
    pub inset_glass: bool,
    pub accent_color: Option<String>,
    pub diff_palette: String,
    // Retain the saved value for compatibility; native window blur is fixed.
    pub sidebar_blur: u32,
    pub chat_background: Option<String>,
    pub chat_background_effect: String,
    pub chat_background_scope: String,
    pub chat_background_empty: u32,
    pub chat_background_session: u32,
    pub collapsed_project_rail: String,
    pub ui_scale: u32,
    pub show_excluded_files: bool,
    // Chat
    pub transcript_layout: String,
    pub anchor_prompts: bool,
    pub paced_reveal: bool,
    /// Tool groups stay closed, even while they run, until clicked open.
    pub collapse_tool_groups: bool,
    /// A finished reply folds its work under "worked for"; off keeps the
    /// text and tool groups inline.
    pub fold_finished_work: bool,
    pub follow_up: String,
    pub model_controls: String,
    pub autocorrect: bool,
    pub format_on_save: bool,
    pub autosave: bool,
    pub diff_view: String,
    pub composer_mascot: bool,
    /// What fills an empty session: "ink", "games" or "none".
    pub empty_session: String,
    // Preserve future permissions verbatim, including values we cannot interpret.
    #[serde(skip_serializing_if = "HashMap::is_empty")]
    pub tool_permissions: HashMap<String, serde_json::Value>,
    // Providers
    pub show_remaining_usage: bool,
    pub mask_emails: bool,
    pub idle_agents: u32,
    pub claude_hooks: bool,
    /// Experimental: report Monocode instead of `sdk-cli` as Claude's entrypoint.
    pub claude_entrypoint: bool,
    pub binary_paths: HashMap<String, String>,
    pub hstack_enabled: bool,
    pub disabled_skill_paths: Vec<String>,
    pub skill_source_paths: Vec<String>,
    pub default_provider: Option<String>,
    pub default_models: HashMap<String, String>,
    pub hidden_providers: Vec<String>,
    pub project_providers: HashMap<String, ProviderDefaults>,
    pub favorite_models: Vec<ModelChoice>,
    pub recent_models: Vec<ModelChoice>,
    pub model_picker_tab: Option<String>,
    /// The last access mode picked in a composer; new chats start with it.
    pub default_access: Option<String>,
    /// Last explicit effort choice for each provider, shared across projects.
    pub provider_efforts: HashMap<String, String>,
    /// The model for session titles, branch names, commit messages and pull
    /// requests; `None` lets each use its own harness's quick model.
    pub background_model: Option<ModelChoice>,
    // Monos
    pub monos: bool,
    pub rail_monos_pinned: bool,
    pub mono_menu_bar_icon: bool,
    // Archive
    pub show_archived: bool,
    // Keybindings: a changed shortcut, or `None` for a disabled one.
    pub keybindings: HashMap<String, Option<String>>,
}

pub(crate) const UI_SCALE_PERCENTS: [u32; 16] = [
    50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160, 170, 180, 190, 200,
];

impl Default for Preferences {
    fn default() -> Self {
        Self {
            sounds: true,
            notifications: false,
            project_notifications: serde_json::json!({}),
            notification_projects: serde_json::json!([]),
            file_tabs: "pane".into(),
            file_word_wrap: true,
            file_view_mode: "preview".into(),
            tab_animations: true,
            notes: true,
            quick_composer: true,
            search_panel: false,
            working_agents: true,
            close_to_tray: true,
            action_opens_terminal: true,
            terminal_in_panel: false,
            terminal_placement: String::new(),
            theme: "dark".into(),
            glass_dark: DARK_THEME.into(),
            glass_light: LIGHT_THEME.into(),
            glass_clear: None,
            wayland_window_decorations: true,
            inset_glass: true,
            accent_color: None,
            diff_palette: "default".into(),
            sidebar_blur: 24,
            chat_background: None,
            chat_background_effect: "none".into(),
            chat_background_scope: "all".into(),
            chat_background_empty: 24,
            chat_background_session: 24,
            collapsed_project_rail: "compact".into(),
            ui_scale: 100,
            show_excluded_files: false,
            transcript_layout: "chat".into(),
            anchor_prompts: true,
            paced_reveal: true,
            collapse_tool_groups: false,
            fold_finished_work: true,
            follow_up: "steer".into(),
            model_controls: "menu".into(),
            autocorrect: false,
            format_on_save: true,
            autosave: false,
            diff_view: "editor".into(),
            composer_mascot: true,
            empty_session: "ink".into(),
            tool_permissions: HashMap::new(),
            show_remaining_usage: false,
            mask_emails: true,
            idle_agents: 3,
            claude_hooks: true,
            claude_entrypoint: false,
            binary_paths: HashMap::new(),
            hstack_enabled: true,
            disabled_skill_paths: Vec::new(),
            skill_source_paths: Vec::new(),
            default_provider: None,
            default_models: HashMap::new(),
            hidden_providers: Vec::new(),
            project_providers: HashMap::new(),
            favorite_models: Vec::new(),
            recent_models: Vec::new(),
            model_picker_tab: None,
            default_access: None,
            provider_efforts: HashMap::new(),
            background_model: None,
            monos: true,
            rail_monos_pinned: false,
            mono_menu_bar_icon: true,
            show_archived: false,
            keybindings: HashMap::new(),
        }
    }
}

impl Preferences {
    /// Older workspaces may omit the entire preferences object.
    pub(crate) fn legacy_defaults() -> Self {
        Self {
            tab_animations: false,
            ..Self::default()
        }
    }

    pub(super) fn tool_permission(
        &self,
        tool: &monocode_core::toolbox::Tool,
    ) -> monocode_core::toolbox::Permission {
        self.tool_permissions
            .get(tool.name)
            .map_or(tool.first, |value| {
                monocode_core::toolbox::Permission::from_saved(value.as_str().unwrap_or("ask"))
            })
    }

    pub(crate) fn apply_tool_permissions(&self) {
        monocode_core::toolbox::PERMISSIONS.replace(
            self.tool_permissions
                .iter()
                .map(|(name, value)| (name.clone(), value.as_str().unwrap_or("ask").to_owned()))
                .collect(),
        );
    }

    /// "bottom", "panel" or "title".
    pub(crate) fn terminal_placement(&self) -> &str {
        match self.terminal_placement.as_str() {
            placement @ ("bottom" | "panel" | "title") => placement,
            _ if self.terminal_in_panel => "panel",
            _ => "bottom",
        }
    }

    pub(crate) fn set_terminal_placement(&mut self, placement: &str) {
        self.terminal_placement = placement.to_owned();
        self.terminal_in_panel = placement == "panel";
    }

    /// The theme on screen: the project's own, or the one saved for the mode.
    /// An id that is gone falls back to Grey or White.
    pub(crate) fn glass_theme(&self, project: Option<&str>, light: bool) -> GlassTheme {
        let theme = project
            .and_then(find_glass_theme)
            .or_else(|| find_glass_theme(self.saved_theme(light)))
            .expect("the fallback themes are built in");
        if self.glass_on() {
            theme
        } else {
            theme.see_through(0)
        }
    }
    /// Whether the desktop shows through the window.
    pub(crate) fn glass_on(&self) -> bool {
        self.glass_clear != Some(0)
    }
    pub(crate) fn set_glass(&mut self, on: bool) {
        self.glass_clear = (!on).then_some(0);
    }
    /// Follows the system's light and dark mode, or keeps what it shows now.
    pub(crate) fn follow_system(&mut self, on: bool, light: bool) {
        self.theme = match (on, light) {
            (true, _) => "system",
            (false, true) => "light",
            (false, false) => "dark",
        }
        .into();
    }

    /// Saves a theme id for dark or light mode, whichever it fits,
    /// and shows it. System keeps following the OS.
    pub(crate) fn pick_theme(&mut self, saved: String) {
        let Some(theme) = find_glass_theme(&saved) else {
            return;
        };
        let (slot, mode) = if theme.light {
            (&mut self.glass_light, "light")
        } else {
            (&mut self.glass_dark, "dark")
        };
        *slot = saved;
        if self.theme != "system" {
            self.theme = mode.into();
        }
    }
    /// Whether the app is in light mode, whatever the open project shows.
    pub(crate) fn light_mode(&self, cx: &gpui::App) -> bool {
        match self.theme.as_str() {
            "light" => true,
            "system" => matches!(
                cx.window_appearance(),
                gpui::WindowAppearance::Light | gpui::WindowAppearance::VibrantLight
            ),
            _ => false,
        }
    }
    /// The saved theme for a mode, or the one it falls back to.
    pub(crate) fn saved_theme(&self, light: bool) -> &str {
        let (saved, fallback) = if light {
            (&self.glass_light, LIGHT_THEME)
        } else {
            (&self.glass_dark, DARK_THEME)
        };
        if find_glass_theme(saved).is_some() {
            saved
        } else {
            fallback
        }
    }

    /// The color settings a project copies when it gets its own theme.
    pub(crate) fn project_theme(&self) -> monocode_core::project_appearance::ProjectTheme {
        monocode_core::project_appearance::ProjectTheme {
            // Until a project picks its own theme it follows the app's.
            glass: None,
            accent_color: self.accent_color.clone(),
        }
    }

    pub(crate) fn wayland_decorations(&self, compositor: &str) -> Option<gpui::WindowDecorations> {
        (compositor == "Wayland").then_some(if self.wayland_window_decorations {
            gpui::WindowDecorations::Server
        } else {
            gpui::WindowDecorations::Client
        })
    }

    /// SettingsView's Restore defaults: the Appearance page only.
    pub(crate) fn restore_appearance(&mut self) {
        let d = Self::default();
        self.tab_animations = d.tab_animations;
        self.theme = d.theme;
        self.glass_dark = d.glass_dark;
        self.glass_light = d.glass_light;
        self.glass_clear = d.glass_clear;
        self.wayland_window_decorations = d.wayland_window_decorations;
        self.accent_color = d.accent_color;
        self.sidebar_blur = d.sidebar_blur;
        self.inset_glass = d.inset_glass;
        self.show_excluded_files = d.show_excluded_files;
        self.chat_background_empty = d.chat_background_empty;
        self.chat_background_session = d.chat_background_session;
        self.chat_background_scope = d.chat_background_scope;
        self.diff_palette = d.diff_palette;
        self.chat_background_effect = d.chat_background_effect;
        self.chat_background = d.chat_background;
        self.ui_scale = d.ui_scale;
        self.collapsed_project_rail = d.collapsed_project_rail;
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct ProviderDefaults {
    pub provider: Option<String>,
    pub models: HashMap<String, String>,
    pub hidden: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ModelChoice {
    pub provider: String,
    pub model: Option<String>,
}

impl gpui::Global for Preferences {}
impl Preferences {
    /// The background model picked in Settings, if any.
    pub(crate) fn background_text_model(&self) -> Option<(Kind, Option<String>)> {
        let choice = self.background_model.as_ref()?;
        Some((Kind::parse(&choice.provider)?, choice.model.clone()))
    }
    pub(crate) fn hidden_for(&self, project: &str) -> Vec<String> {
        let mut hidden = self.hidden_providers.clone();
        if let Some(settings) = self.project_providers.get(project) {
            hidden.extend(settings.hidden.clone());
        }
        hidden.sort();
        hidden.dedup();
        hidden
    }
}

#[cfg(test)]
mod decoration_tests {
    use super::Preferences;

    #[test]
    fn decoration_requests_are_scoped_to_the_wayland_backend() {
        for enabled in [true, false] {
            let prefs = Preferences {
                wayland_window_decorations: enabled,
                ..Default::default()
            };
            for compositor in ["X11", "Headless", ""] {
                assert_eq!(prefs.wayland_decorations(compositor), None);
            }
            assert_eq!(
                prefs.wayland_decorations("Wayland"),
                Some(if enabled {
                    gpui::WindowDecorations::Server
                } else {
                    gpui::WindowDecorations::Client
                })
            );
        }
    }

    #[test]
    fn hstack_defaults_on_and_remembers_off() {
        assert!(Preferences::default().hstack_enabled);
        let mut old: Preferences = serde_json::from_str("{}").unwrap();
        assert!(old.hstack_enabled);
        old.hstack_enabled = false;
        assert!(
            !serde_json::from_value::<Preferences>(serde_json::to_value(old).unwrap())
                .unwrap()
                .hstack_enabled
        );
    }

    #[test]
    fn old_preferences_keep_tabs_still_until_reset() {
        let mut prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert!(!prefs.tab_animations);
        prefs.restore_appearance();
        assert!(prefs.tab_animations);
    }

    #[test]
    fn decorations_default_persist_and_restore() {
        let mut prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert!(prefs.wayland_window_decorations);
        prefs.wayland_window_decorations = false;
        let saved = serde_json::to_string(&prefs).unwrap();
        let mut restored: Preferences = serde_json::from_str(&saved).unwrap();
        assert!(!restored.wayland_window_decorations);
        restored.restore_appearance();
        assert!(restored.wayland_window_decorations);
    }
}

#[cfg(test)]
mod glass_tests {
    use super::*;

    fn built_in(id: &str) -> GlassTheme {
        find_glass_theme(id).unwrap()
    }

    #[test]
    fn settings_from_before_the_glass_themes_open_in_grey() {
        let saved = r##"{"theme":"dark","workspace_theme":"harbor","theme_hue":217,
            "theme_saturation":37,"sidebar_opacity":60,"accent_color":"#ffffff"}"##;
        let preferences: Preferences = serde_json::from_str(saved).unwrap();
        assert_eq!(preferences.glass_theme(None, false), built_in("grey"));
        assert_eq!(preferences.glass_theme(None, true), built_in("white"));
        assert_eq!(preferences.accent_color.as_deref(), Some("#ffffff"));
    }

    #[test]
    fn a_picked_theme_survives_a_restart_and_restore_defaults_clears_it() {
        let picked = Preferences {
            glass_dark: "black".into(),
            glass_clear: Some(0),
            ..Default::default()
        };
        let saved = serde_json::to_string(&picked).unwrap();
        let mut opened: Preferences = serde_json::from_str(&saved).unwrap();
        assert_eq!(opened, picked);
        assert_eq!(
            opened.glass_theme(None, false),
            built_in("black").see_through(0)
        );
        opened.restore_appearance();
        assert_eq!(opened, Preferences::default());
    }

    #[test]
    fn a_broken_choice_falls_back() {
        for broken in ["", "harbor", "purple", "#fff6b0"] {
            let preferences = Preferences {
                glass_dark: broken.into(),
                glass_light: broken.into(),
                ..Default::default()
            };
            assert_eq!(preferences.glass_theme(None, false), built_in("grey"));
            assert_eq!(preferences.glass_theme(None, true), built_in("white"));
        }
    }

    #[test]
    fn glass_is_on_or_off() {
        let mut preferences = Preferences::default();
        assert!(preferences.glass_on());
        preferences.set_glass(false);
        assert_eq!(preferences.glass_theme(None, false).tint, 1.);
        preferences.set_glass(true);
        assert_eq!(preferences.glass_theme(None, false), built_in("grey"));
        // Saved by the old slider.
        preferences.glass_clear = Some(25);
        assert_eq!(preferences.glass_theme(None, false), built_in("grey"));
    }

    #[test]
    fn a_project_theme_replaces_the_app_theme() {
        let preferences = Preferences::default();
        assert_eq!(
            preferences.glass_theme(Some("black"), false),
            built_in("black")
        );
        assert_eq!(
            preferences.glass_theme(Some("gone"), false),
            built_in("grey")
        );
    }
}

#[cfg(test)]
mod tool_tests {
    use super::Preferences;
    use monocode_core::toolbox::{Permission, TOOLS, find};
    use serde_json::json;

    #[test]
    fn old_and_future_choices_survive_other_edits() {
        let old = Preferences {
            sounds: false,
            default_access: Some("read-only".into()),
            ..Default::default()
        };
        let mut saved = serde_json::to_value(&old).unwrap();
        assert!(saved.get("tool_permissions").is_none());
        let prefs: Preferences = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(prefs, old);
        for tool in TOOLS {
            assert_eq!(prefs.tool_permission(tool), tool.first);
        }
        saved["tool_permissions"] = json!({"visual_show":"later", "future_tool":"never"});
        let mut prefs: Preferences = serde_json::from_value(saved.clone()).unwrap();
        assert_eq!(
            prefs.tool_permission(find("visual_show").unwrap()),
            Permission::Ask
        );
        prefs
            .tool_permissions
            .insert("send_file".into(), "ask".into());
        saved["tool_permissions"]["send_file"] = json!("ask");
        assert_eq!(serde_json::to_value(prefs).unwrap(), saved);
    }
}
