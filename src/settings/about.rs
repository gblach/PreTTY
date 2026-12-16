use std::sync::{Arc, LazyLock};

use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::{ActiveTheme, StyledExt, h_flex, v_flex};
use gpui_kit::*;

use super::panel::card;
use crate::terminal::{
    Copy, Paste, PastePrimary, ScrollLineDown, ScrollLineUp, ScrollPageDown, ScrollPageUp,
    ScrollToBottom, ScrollToTop,
};
use crate::workspace::{
    ActivateTab, CloseTab, MoveTabLeft, MoveTabRight, NewTab, NextTab, OpenSettings, PrevTab,
};

/// Key context of the terminal view; global bindings match it too, so looking
/// keys up here finds both kinds.
const CONTEXT: &str = "Terminal";
/// Pre-rendered at 2x the displayed 72px: the GPU downscales images without
/// smoothing, so the 512px icon would look jagged here. Built once, because a new
/// `Image` gets a new id, which gpui treats as a new image to decode.
static ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let bytes = include_bytes!("../../assets/pretty-about.png");
    Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec()))
});
pub(super) const VERSION: &str = concat!("Version ", env!("CARGO_PKG_VERSION"));

pub(super) fn icon(size: Pixels) -> Img {
    img(ICON.clone()).size(size)
}

/// Looks the keys up in the live keymap so this list cannot drift from the
/// bindings in `main.rs`.
fn keys(action: &dyn Action, window: &Window) -> AnyElement {
    match Kbd::binding_for_action(action, Some(CONTEXT), window) {
        Some(kbd) => kbd.appearance(false).into_any_element(),
        None => div().child("-").into_any_element(),
    }
}

fn shortcut(label: &'static str, keys: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .py_2()
        .justify_between()
        .child(div().text_sm().font_medium().child(label))
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(keys),
        )
}

pub(super) fn render_about(cx: &App) -> Div {
    // Cargo gives "Name <email>"; only the name is shown.
    let author = env!("CARGO_PKG_AUTHORS")
        .split(" <")
        .next()
        .unwrap_or_default();
    let details = [
        ("Author", author),
        ("License", env!("CARGO_PKG_LICENSE")),
        ("Built with", "alacritty_terminal, gpui-kit"),
    ];
    v_flex()
        .gap_6()
        .child(
            v_flex()
                .gap_2()
                .pt_2()
                .items_center()
                .child(icon(px(72.)))
                .child(
                    h_flex()
                        .items_baseline()
                        .gap_2()
                        .child(div().text_xl().font_semibold().child("PreTTY"))
                        .child(
                            div()
                                .text_xl()
                                .text_color(cx.theme().muted_foreground)
                                .child(env!("CARGO_PKG_VERSION")),
                        ),
                )
                .child(
                    div()
                        .max_w(px(380.))
                        .text_sm()
                        .text_center()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            "A pretty terminal emulator for Linux, clean, GPU-rendered and easy \
                             on the eyes, that always shows where your shell is: over SSH, as \
                             root or inside a container.",
                        ),
                ),
        )
        .child(card(
            details
                .into_iter()
                .map(|(label, value)| shortcut(label, value, cx)),
            cx,
        ))
}

pub(super) fn render_shortcuts(window: &Window, cx: &App) -> Div {
    let tab_keys = h_flex()
        .gap_1()
        .child(keys(&ActivateTab(0), window))
        .child("…")
        .child(keys(&ActivateTab(9), window));
    let shortcuts = [
        ("New tab", keys(&NewTab, window)),
        ("Close tab", keys(&CloseTab, window)),
        ("Next tab", keys(&NextTab, window)),
        ("Previous tab", keys(&PrevTab, window)),
        ("Move tab left", keys(&MoveTabLeft, window)),
        ("Move tab right", keys(&MoveTabRight, window)),
        ("Go to tab 1-10", tab_keys.into_any_element()),
        ("Copy selection", keys(&Copy, window)),
        ("Paste", keys(&Paste, window)),
        ("Paste selection", keys(&PastePrimary, window)),
        ("Scroll page up", keys(&ScrollPageUp, window)),
        ("Scroll page down", keys(&ScrollPageDown, window)),
        ("Scroll line up", keys(&ScrollLineUp, window)),
        ("Scroll line down", keys(&ScrollLineDown, window)),
        ("Scroll to top", keys(&ScrollToTop, window)),
        ("Scroll to bottom", keys(&ScrollToBottom, window)),
        ("Settings", keys(&OpenSettings, window)),
    ];
    card(
        shortcuts
            .into_iter()
            .map(|(label, keys)| shortcut(label, keys, cx)),
        cx,
    )
}

pub(super) fn render_mouse(cx: &App) -> Div {
    let mouse_actions = [
        ("Select text", "Drag"),
        ("Select word", "Double click"),
        ("Select line", "Triple click"),
        ("Copy selection", "Right click"),
        ("Paste selection", "Middle click"),
        ("Open link", "Ctrl+click"),
        ("Reorder tabs", "Drag tab"),
    ];
    card(
        mouse_actions
            .into_iter()
            .map(|(label, action)| shortcut(label, action, cx)),
        cx,
    )
}
