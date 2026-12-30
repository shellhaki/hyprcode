//! The project menu's Theme colors dialog: Appearance's color settings, kept
//! for one project and shown live while it is open.
use crate::{
    monos::color_picker::{ColorPicker, Picked},
    popover::AnchorSlot,
    project_settings::Event,
    settings::{ACCENTS, GLASS_THEMES, OWN_COLOR, Preferences, custom, parse_hex, theme_tile},
    theme::*,
};
use gpui::{
    AnyElement, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Role, Subscription,
    Window, div, prelude::*, px, rgb,
};
use monocode_core::project_appearance::{ProjectAppearance, ProjectTheme};

pub(crate) struct ThemeDialog {
    project: String,
    appearance: ProjectAppearance,
    /// The app's settings, where a project without its own theme starts.
    prefs: Preferences,
    focus: FocusHandle,
    /// The open picker for "Your color".
    picker: Option<(Entity<ColorPicker>, Subscription)>,
    bounds: AnchorSlot,
}
impl EventEmitter<Event> for ThemeDialog {}
impl Focusable for ThemeDialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl ThemeDialog {
    pub(crate) fn new(
        project: String,
        appearance: ProjectAppearance,
        prefs: Preferences,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            project,
            appearance,
            prefs,
            focus: cx.focus_handle(),
            picker: None,
            bounds: AnchorSlot::default(),
        }
    }
    pub(crate) fn measured_height(&self) -> Option<f32> {
        self.bounds.get().map(|bounds| bounds.size.height.as_f32())
    }
    fn shown(&self) -> ProjectTheme {
        self.appearance
            .theme
            .clone()
            .unwrap_or_else(|| self.prefs.project_theme())
    }
    /// The first change gives the project its own colors.
    fn change(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut ProjectTheme)) {
        let mut theme = self.shown();
        change(&mut theme);
        theme.normalize();
        if self.appearance.theme.as_ref() == Some(&theme) {
            return;
        }
        self.appearance.theme = Some(theme);
        cx.emit(Event::Changed(Box::new(self.appearance.clone())));
        cx.notify();
    }
    fn pick(&mut self, glass: String, cx: &mut Context<Self>) {
        self.change(cx, |theme| theme.glass = Some(glass));
    }
    fn same_as_app(&mut self, cx: &mut Context<Self>) {
        self.picker = None;
        self.appearance.theme = None;
        cx.emit(Event::Changed(Box::new(self.appearance.clone())));
        cx.notify();
    }
    fn heading(text: &'static str) -> gpui::Div {
        div()
            .text_size(px(13.))
            .line_height(px(19.5))
            .font_weight(gpui::FontWeight::MEDIUM)
            .child(text)
    }
    fn section() -> gpui::Div {
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2()
            .pt_4()
            .border_t_1()
            .border_color(content(0.07))
    }
    fn toggle_picker(&mut self, start: u32, cx: &mut Context<Self>) {
        cx.notify();
        if self.picker.take().is_some() {
            return;
        }
        self.pick(format!("#{start:06x}"), cx);
        let picker = cx.new(|cx| ColorPicker::new(start, cx));
        let picked = cx.subscribe(&picker, |this, _, event: &Picked, cx| {
            this.pick(format!("#{:06x}", event.0), cx)
        });
        self.picker = Some((picker, picked));
    }
    fn themes(&self, theme: &ProjectTheme, cx: &mut Context<Self>) -> AnyElement {
        let app = self.prefs.glass_theme(None, self.prefs.light_mode(cx));
        let saved = theme.glass.as_deref();
        let own = saved.and_then(parse_hex);
        let start = own.unwrap_or(OWN_COLOR);
        div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(Self::heading("Color theme"))
            .child(
                div()
                    .id("project-themes")
                    .role(Role::RadioGroup)
                    .aria_label("Color theme")
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    // Lines the previews up with the text above.
                    .ml(px(-5.))
                    .child(
                        theme_tile(
                            "project-theme-app".into(),
                            "Same as the app",
                            app,
                            *theme == self.prefs.project_theme(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.same_as_app(cx))),
                    )
                    .children(GLASS_THEMES.map(|(id, name, glass)| {
                        theme_tile(
                            format!("project-theme-{id}").into(),
                            name,
                            glass,
                            saved == Some(id),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.picker = None;
                            this.pick(id.into(), cx);
                        }))
                    }))
                    .child(
                        theme_tile(
                            "project-theme-custom".into(),
                            "Your color",
                            custom(start),
                            own.is_some(),
                        )
                        .aria_expanded(self.picker.is_some())
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_picker(start, cx))),
                    ),
            )
            .children(
                self.picker
                    .as_ref()
                    .map(|(picker, _)| div().w(px(248.)).child(picker.clone())),
            )
            .into_any_element()
    }
    fn accents(&self, theme: &ProjectTheme, cx: &mut Context<Self>) -> AnyElement {
        let current = theme
            .accent_color
            .as_deref()
            .and_then(|hex| u32::from_str_radix(hex.trim_start_matches('#'), 16).ok());
        let shown = self
            .prefs
            .glass_theme(theme.glass.as_deref(), self.prefs.light_mode(cx));
        let choices = std::iter::once((None, "Default"))
            .chain(ACCENTS.iter().map(|&(c, label)| (Some(c), label)));
        Self::section()
            .debug_selector(|| "project-theme-accent".into())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(Self::heading("Accent color"))
                    .child(
                        div()
                            .id("project-theme-accent-group")
                            .role(Role::RadioGroup)
                            .aria_label("Accent color")
                            .flex()
                            .items_center()
                            .gap_1()
                            .children(choices.enumerate().map(|(ix, (color, label))| {
                                let selected = current == color;
                                let fill = rgb(color.unwrap_or(shown.button));
                                div()
                                    .id(("project-theme-accent", ix))
                                    .debug_selector(move || format!("project-theme-accent-{ix}"))
                                    .role(Role::RadioButton)
                                    .aria_label(label)
                                    .aria_selected(selected)
                                    .size(px(22.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded_full()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(content(0.08)))
                                    .child(
                                        div()
                                            .size(px(14.))
                                            .rounded_full()
                                            .bg(fill)
                                            .when(selected, |d| {
                                                d.border_2().border_color(content(0.8))
                                            }),
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.change(cx, |theme| {
                                            theme.accent_color = color.map(|c| format!("#{c:06x}"))
                                        })
                                    }))
                            })),
                    ),
            )
            .into_any_element()
    }
}
impl Render for ThemeDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.shown();
        let custom = theme != self.prefs.project_theme();
        let label = self.appearance.label(&self.project);
        div()
            .id("project-theme-dialog")
            .debug_selector(|| "project-theme-dialog".into())
            .role(Role::Dialog)
            .aria_label("Theme Colors")
            .track_focus(&self.focus)
            .relative()
            .min_h_0()
            .max_h(px(window.viewport_size().height.as_f32() - 34.))
            .flex()
            .flex_col()
            .text_color(content(1.))
            .child(self.bounds.layout_probe())
            .on_key_down(cx.listener(|_, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(Event::Close);
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_start()
                    .gap_2()
                    .px_4()
                    .pt_3()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .pt(px(2.))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .line_height(px(20.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("Theme Colors"),
                            )
                            .child(
                                div()
                                    .mt(px(2.))
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .line_height(px(16.5))
                                    .text_color(content(0.5))
                                    .child(if custom {
                                        format!("Used while {label} is open")
                                    } else {
                                        format!("{label} looks the same as the app")
                                    }),
                            ),
                    )
                    .child(
                        icon_button("close-project-theme", "Close theme colors", "close")
                            .size(px(28.))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Close))),
                    ),
            )
            .child(
                div()
                    .id("project-theme-body")
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .p_4()
                    .child(self.themes(&theme, cx))
                    .child(self.accents(&theme, cx))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .line_height(px(17.875))
                            .text_color(content(0.45))
                            .child("See-through and diff colors follow Settings › Appearance."),
                    ),
            )
    }
}
