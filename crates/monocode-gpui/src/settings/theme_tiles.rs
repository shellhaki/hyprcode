//! The tiles that show a glass theme in Settings and in a project's Theme Colors.
use super::glass_themes::GlassTheme;
use crate::theme::*;
use gpui::{
    Div, FontWeight, Role, SharedString, Stateful, div, linear_color_stop, linear_gradient,
    prelude::*, px, rgb,
};

/// The color "Your color" starts with.
pub(crate) const OWN_COLOR: u32 = 0x2f9e6e;

/// A small window in `theme` over a colorful desktop, with its name below.
/// The caller adds the click.
pub(crate) fn theme_tile(
    id: SharedString,
    name: &'static str,
    theme: GlassTheme,
    selected: bool,
) -> Stateful<Div> {
    let mut glass: gpui::Hsla = rgb(theme.glass).into();
    glass.a = theme.tint;
    let preview = div()
        .h(px(56.))
        .w_full()
        .rounded(px(7.))
        .overflow_hidden()
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(0x2f6fd0), 0.),
            linear_color_stop(rgb(0xe08a5a), 1.),
        ))
        .child(
            div()
                .size_full()
                .rounded(px(7.))
                .bg(glass)
                .px(px(10.))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme.text))
                        .child("Aa"),
                )
                .child(div().size(px(12.)).rounded_full().bg(rgb(theme.button))),
        );
    div()
        .id(id.clone())
        .debug_selector(move || id.to_string())
        .role(Role::RadioButton)
        .aria_label(name)
        .aria_selected(selected)
        .tab_index(0)
        .w(px(104.))
        .p(px(3.))
        .rounded(px(10.))
        .border_2()
        .border_color(if selected {
            accent_color()
        } else {
            gpui::transparent_black()
        })
        .cursor_pointer()
        .hover(|s| s.bg(content(0.06)))
        .focus_visible(|s| s.border_color(content(0.6)))
        .child(preview)
        .child(
            div()
                .pt(px(5.))
                .pb(px(2.))
                // Keeps "Same as the app" on one line.
                .mx(px(-4.))
                .whitespace_nowrap()
                .text_center()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(content(if selected { 1. } else { 0.5 }))
                .child(name),
        )
}
