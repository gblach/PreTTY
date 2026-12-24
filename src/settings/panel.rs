use std::sync::OnceLock;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonGroup, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState, NumberInput};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme, Icon, IndexPath, Selectable, Sizable, StyledExt, h_flex, v_flex,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::about;
use super::{
    Appearance, CursorShape, MAX_COLUMNS, MAX_FONT_SIZE, MAX_OPACITY, MAX_ROWS, MIN_COLUMNS,
    MIN_FONT_SIZE, MIN_OPACITY, MIN_ROWS, Settings,
};
use crate::terminal::ColorTheme;

/// The lime of the app icon's prompt.
pub const ACCENT: u32 = 0xcbd96e;

/// Colors of the settings dialog, one set for the light and one for the dark mode.
pub struct Chrome {
    sidebar_top: u32,
    sidebar_bottom: u32,
    pub surface: u32,
    card: u32,
    nav_text: u32,
    group_label: u32,
    title: u32,
    /// The lime is too pale to read as text on a light surface, so light mode uses an olive.
    accent: u32,
    /// Marks the chosen theme card; a stronger lime on light surfaces.
    ring: u32,
    /// Lightness of the thin lines and hover shades: white on dark, black on light.
    ink: f32,
}

impl Chrome {
    pub fn line(&self, alpha: f32) -> Hsla {
        hsla(0., 0., self.ink, alpha)
    }
}

const DARK_CHROME: Chrome = Chrome {
    // The app icon's background gradient.
    sidebar_top: 0x393d46,
    sidebar_bottom: 0x2a2d34,
    surface: 0x26292f,
    card: 0x2e3138,
    nav_text: 0xc9ccd2,
    group_label: 0x7d828b,
    title: 0xffffff,
    accent: ACCENT,
    ring: ACCENT,
    ink: 1.,
};

const LIGHT_CHROME: Chrome = Chrome {
    sidebar_top: 0xf1f2f4,
    sidebar_bottom: 0xe6e8eb,
    surface: 0xfafafb,
    card: 0xffffff,
    nav_text: 0x3a3f47,
    group_label: 0x6b7078,
    title: 0x1d2025,
    accent: 0x5f6e12,
    ring: 0xa4bb1f,
    ink: 0.,
};

pub fn chrome(cx: &App) -> &'static Chrome {
    if cx.theme().is_dark() {
        &DARK_CHROME
    } else {
        &LIGHT_CHROME
    }
}

type FontList = SearchableVec<SharedString>;

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Font,
    Cursor,
    Window,
    Theme,
    Background,
    Links,
    Shortcuts,
    Mouse,
    About,
}

impl Page {
    const SETTINGS: [Self; 6] = [
        Self::Font,
        Self::Cursor,
        Self::Window,
        Self::Theme,
        Self::Background,
        Self::Links,
    ];
    const HELP: [Self; 3] = [Self::Shortcuts, Self::Mouse, Self::About];

    fn label(self) -> &'static str {
        match self {
            Self::Font => "Font",
            Self::Cursor => "Cursor",
            Self::Window => "Window",
            Self::Theme => "Theme",
            Self::Background => "Background",
            Self::Links => "Links",
            Self::Shortcuts => "Keyboard shortcuts",
            Self::Mouse => "Mouse",
            Self::About => "About",
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Shortcuts => "Keyboard shortcuts",
            page => page.label(),
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Font => "How text looks in the terminal",
            Self::Cursor => "Shape and blinking of the text cursor",
            Self::Window => "Size and frame of the window",
            Self::Theme => "One dark and one light theme for the terminal",
            Self::Background => "Opacity, stripes and the bell",
            Self::Links => "Which text opens with Ctrl+click",
            Self::Shortcuts => "Keys for tabs, the clipboard and scrolling",
            Self::Mouse => "Selecting, copying and pasting",
            Self::About => env!("CARGO_PKG_DESCRIPTION"),
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Font => IconName::Type,
            Self::Cursor => IconName::TextCursor,
            Self::Window => IconName::AppWindow,
            Self::Theme => IconName::Palette,
            Self::Background => IconName::Wallpaper,
            Self::Links => IconName::Link,
            Self::Shortcuts => IconName::Keyboard,
            Self::Mouse => IconName::Mouse,
            Self::About => IconName::Info,
        }
    }
}

/// Built on a background thread the first time the settings open, and kept for the rest of the
/// run, so a font installed meanwhile shows up only after a restart.
static MONOSPACE_FONTS: OnceLock<Vec<SharedString>> = OnceLock::new();

/// Some monospace fonts, such as Noto Sans Mono, do not set the fixed-pitch flag, so compare the
/// widths of a narrow, a wide and a medium glyph too. Fonts missing these glyphs (symbols, emoji)
/// are skipped.
fn has_equal_advances(data: &[u8], index: u32) -> bool {
    let Ok(face) = ttf_parser::Face::parse(data, index) else {
        return false;
    };
    let widths: Option<Vec<u16>> = ['i', 'W', 'm']
        .into_iter()
        .map(|ch| {
            face.glyph_index(ch)
                .and_then(|id| face.glyph_hor_advance(id))
        })
        .collect();
    widths.is_some_and(|widths| widths.iter().all(|width| *width == widths[0]))
}

/// Uses a font database of its own, which is dropped afterwards. Asking gpui's text system
/// instead would load every installed font into it for good.
fn monospace_fonts() -> Vec<SharedString> {
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let mut fonts: Vec<SharedString> = db
        .faces()
        .filter(|face| {
            face.monospaced
                || db
                    .with_face_data(face.id, has_equal_advances)
                    .unwrap_or(false)
        })
        .filter_map(|face| face.families.first())
        .map(|(family, _)| SharedString::from(family.clone()))
        .collect();
    fonts.sort();
    fonts.dedup();
    fonts
}

/// The input's value, if it is a number within `min..=max`. Typing produces
/// partial values like "1" on the way to "12", which are ignored.
fn number_value(state: &Entity<InputState>, min: f32, max: f32, cx: &App) -> Option<f32> {
    let value = state.read(cx).value().parse::<f32>().ok()?;
    (min..=max).contains(&value).then_some(value)
}

fn number_input(
    value: f32,
    min: f32,
    max: f32,
    step: f64,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(value.to_string())
            .min(min as f64)
            .max(max as f64)
            .step(step)
    })
}

pub struct SettingsPanel {
    focus_handle: FocusHandle,
    page: Page,
    font_family: Entity<SelectState<FontList>>,
    font_size: Entity<InputState>,
    window_columns: Entity<InputState>,
    window_rows: Entity<InputState>,
    opacity: Entity<SliderState>,
    _subscriptions: Vec<Subscription>,
}

impl SettingsPanel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = cx.global::<Settings>().clone();

        let fonts = MONOSPACE_FONTS.get().cloned().unwrap_or_default();
        let selected = fonts
            .iter()
            .position(|name| *name == settings.font.family)
            .map(IndexPath::new);
        let font_family = cx.new(|cx| {
            SelectState::new(SearchableVec::new(fonts), selected, window, cx).searchable(true)
        });
        if MONOSPACE_FONTS.get().is_none() {
            let fonts = cx
                .background_executor()
                .spawn(async { MONOSPACE_FONTS.get_or_init(monospace_fonts).clone() });
            let family = SharedString::from(settings.font.family.clone());
            cx.spawn_in(window, async move |this, cx| {
                let fonts = fonts.await;
                this.update_in(cx, |this, window, cx| {
                    this.font_family.update(cx, |state, cx| {
                        state.set_items(SearchableVec::new(fonts), window, cx);
                        state.set_selected_value(&family, window, cx);
                    });
                })
            })
            .detach();
        }

        let size = settings.font.size;
        let font_size = number_input(size, MIN_FONT_SIZE, MAX_FONT_SIZE, 1., window, cx);
        let columns = settings.window.columns as f32;
        let window_columns = number_input(columns, MIN_COLUMNS, MAX_COLUMNS, 1., window, cx);
        let rows = settings.window.rows as f32;
        let window_rows = number_input(rows, MIN_ROWS, MAX_ROWS, 1., window, cx);
        let percent = settings.background.opacity as f32;
        let opacity = cx.new(|_| {
            SliderState::new()
                .min(MIN_OPACITY)
                .max(MAX_OPACITY)
                .step(5.)
                .default_value(percent)
        });

        let subscriptions = vec![
            cx.subscribe(&font_family, |_, _, event: &SelectEvent<FontList>, cx| {
                if let SelectEvent::Confirm(Some(family)) = event {
                    Settings::update(cx, |settings| settings.font.family = family.to_string());
                }
            }),
            cx.subscribe(&font_size, |_, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(size) = number_value(&state, MIN_FONT_SIZE, MAX_FONT_SIZE, cx)
                {
                    Settings::update(cx, |settings| settings.font.size = size);
                }
            }),
            cx.subscribe(&window_columns, |_, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(columns) = number_value(&state, MIN_COLUMNS, MAX_COLUMNS, cx)
                {
                    Settings::update(cx, |settings| settings.window.columns = columns as u16);
                }
            }),
            cx.subscribe(&window_rows, |_, state, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(rows) = number_value(&state, MIN_ROWS, MAX_ROWS, cx)
                {
                    Settings::update(cx, |settings| settings.window.rows = rows as u16);
                }
            }),
            cx.subscribe(&opacity, |_, _, event: &SliderEvent, cx| {
                let SliderEvent::Change(value) = event else {
                    return;
                };
                let opacity = value.end() as u8;
                // A drag sends a change for every mouse move, and each update writes the file.
                if cx.global::<Settings>().background.opacity != opacity {
                    Settings::update(cx, |settings| settings.background.opacity = opacity);
                }
            }),
            cx.observe_global::<Settings>(|_, cx| cx.notify()),
        ];

        Self {
            focus_handle: cx.focus_handle(),
            page: Page::Font,
            font_family,
            font_size,
            window_columns,
            window_rows,
            opacity,
            _subscriptions: subscriptions,
        }
    }
}

/// A settings row: name and a short explanation on the left, the control
/// right-aligned, so every value lines up in one column.
fn row(title: &'static str, description: &'static str, control: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .gap_6()
        .py_3()
        .justify_between()
        .child(
            v_flex()
                .gap_1()
                .min_w_0()
                .child(div().text_sm().font_medium().child(title))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(description),
                ),
        )
        .child(h_flex().flex_shrink_0().justify_end().child(control))
}

/// Rows on one rounded surface, split by thin lines.
pub(super) fn card(rows: impl IntoIterator<Item = Div>, cx: &App) -> Div {
    let chrome = chrome(cx);
    v_flex()
        .px_4()
        .rounded(px(10.))
        .border_1()
        .border_color(chrome.line(0.06))
        .bg(rgb(chrome.card))
        .children(rows.into_iter().enumerate().map(|(index, row)| {
            row.when(index > 0, |row| {
                row.border_t_1().border_color(chrome.line(0.08))
            })
        }))
}

/// A clickable preview: the theme's name in its own colors over its 8 normal and 8 bright colors.
/// The selection ring sits outside the card with a gap, so it only touches the dialog surface
/// and stays visible whether the card itself is light or dark.
fn theme_card(theme: ColorTheme, selected: bool, cx: &App) -> Stateful<Div> {
    let chrome = chrome(cx);
    let palette = theme.palette();
    let swatches = |colors: &[u32]| {
        h_flex().gap(px(2.)).children(
            colors
                .iter()
                .map(|&color| div().size(px(14.)).rounded(px(3.)).bg(rgb(color))),
        )
    };
    let ink = if palette.light { 0. } else { 1. };
    let card = v_flex()
        .w(px(146.))
        .gap_2()
        .p(px(10.))
        .rounded(px(8.))
        .border_1()
        .border_color(hsla(0., 0., ink, 0.12))
        .bg(rgb(palette.background))
        .child(
            div()
                .text_sm()
                .font_medium()
                .text_color(rgb(palette.foreground))
                .child(theme.label()),
        )
        .child(swatches(&palette.ansi[..8]))
        .child(swatches(&palette.ansi[8..]));
    div()
        .id(theme.label())
        .p(px(2.))
        .rounded(px(11.))
        .border_2()
        .cursor_pointer()
        .map(|ring| {
            if selected {
                ring.border_color(rgb(chrome.ring))
            } else {
                ring.border_color(transparent_black())
                    .hover(|style| style.border_color(chrome.line(0.25)))
            }
        })
        .child(card)
        .on_click(move |_, _, cx| {
            Settings::update(cx, |settings| {
                if theme.palette().light {
                    settings.theme.light = theme;
                } else {
                    settings.theme.dark = theme;
                }
            });
        })
}

impl SettingsPanel {
    fn nav_item(&self, page: Page, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = page == self.page;
        let chrome = chrome(cx);
        let accent: Hsla = rgb(chrome.accent).into();
        let color = if selected {
            accent
        } else {
            rgb(chrome.nav_text).into()
        };
        h_flex()
            .id(page.label())
            .relative()
            .gap_3()
            .px_3()
            .py(px(7.))
            .rounded(px(7.))
            .text_sm()
            .text_color(color)
            .cursor_pointer()
            .map(|item| {
                if selected {
                    item.bg(accent.opacity(0.13)).font_semibold().child(
                        div()
                            .absolute()
                            .left_0()
                            .top(px(8.))
                            .bottom(px(8.))
                            .w(px(3.))
                            .rounded(px(1.5))
                            .bg(accent),
                    )
                } else {
                    item.hover(|style| style.bg(chrome.line(0.06)))
                }
            })
            .child(Icon::new(page.icon()).size_4().text_color(color))
            .child(page.label())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.page = page;
                cx.notify();
            }))
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> Div {
        let chrome = chrome(cx);
        let group = |label: &'static str| {
            div()
                .px_3()
                .pt_5()
                .pb_1()
                .text_xs()
                .font_bold()
                .text_color(rgb(chrome.group_label))
                .child(label)
        };
        let header = h_flex().gap_3().px_2().child(about::icon(px(40.))).child(
            v_flex()
                .child(
                    div()
                        .text_lg()
                        .font_bold()
                        .text_color(rgb(chrome.title))
                        .child("PreTTY"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(about::VERSION),
                ),
        );
        v_flex()
            .w(px(220.))
            .h_full()
            .flex_shrink_0()
            .px_3()
            .pt_5()
            .gap_0p5()
            // The dialog surface does not clip its children, so the sidebar rounds its own
            // corners to match the surface.
            .rounded_l(px(11.))
            .border_r_1()
            .border_color(chrome.line(0.07))
            .bg(linear_gradient(
                180.,
                linear_color_stop(rgb(chrome.sidebar_top), 0.),
                linear_color_stop(rgb(chrome.sidebar_bottom), 1.),
            ))
            .child(header)
            .child(group("SETTINGS"))
            .children(Page::SETTINGS.map(|page| self.nav_item(page, cx)))
            .child(group("HELP"))
            .children(Page::HELP.map(|page| self.nav_item(page, cx)))
    }

    fn render_font(&self, cx: &App) -> Div {
        let settings = cx.global::<Settings>();
        let font_family = div()
            .w(px(220.))
            .child(Select::new(&self.font_family).cursor_pointer());
        let font_size = div()
            .w(px(140.))
            .child(NumberInput::new(&self.font_size).cursor_pointer());
        let bright_bold = Switch::new("bright-bold")
            .cursor_pointer()
            .checked(settings.font.bright_bold)
            .on_click(|checked, _, cx| {
                Settings::update(cx, |settings| settings.font.bright_bold = *checked);
            });
        card(
            [
                row("Family", "Installed monospace fonts", font_family, cx),
                row("Size", "Text size in pixels", font_size, cx),
                row(
                    "Bright bold",
                    "Draw bold text in brighter colors",
                    bright_bold,
                    cx,
                ),
            ],
            cx,
        )
    }

    fn render_cursor(&self, cx: &App) -> Div {
        let settings = cx.global::<Settings>();
        let cursor_shape = ButtonGroup::new("cursor-shape")
            .small()
            .children(CursorShape::ALL.map(|shape| {
                let button = Button::new(shape.label())
                    .label(shape.label())
                    .cursor_pointer();
                if shape == settings.cursor.shape {
                    button.primary().selected(true)
                } else {
                    button.outline()
                }
            }))
            .on_click(|clicked, _, cx| {
                if let Some(&index) = clicked.first() {
                    Settings::update(cx, |settings| {
                        settings.cursor.shape = CursorShape::ALL[index]
                    });
                }
            });
        let cursor_blink = Switch::new("cursor-blink")
            .cursor_pointer()
            .checked(settings.cursor.blink)
            .on_click(|checked, _, cx| {
                Settings::update(cx, |settings| settings.cursor.blink = *checked);
            });
        card(
            [
                row(
                    "Shape",
                    "Programs like vim can still change it",
                    cursor_shape,
                    cx,
                ),
                row("Blinking", "Blink the cursor while idle", cursor_blink, cx),
            ],
            cx,
        )
    }

    fn render_window(&self, cx: &App) -> Div {
        let settings = cx.global::<Settings>();
        let window_size = h_flex()
            .gap_2()
            .child(
                div()
                    .w(px(120.))
                    .child(NumberInput::new(&self.window_columns).cursor_pointer()),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("×"),
            )
            .child(
                div()
                    .w(px(120.))
                    .child(NumberInput::new(&self.window_rows).cursor_pointer()),
            );
        let titlebar = Switch::new("titlebar")
            .cursor_pointer()
            .checked(settings.window.titlebar)
            .on_click(|checked, _, cx| {
                Settings::update(cx, |settings| settings.window.titlebar = *checked);
            });
        let maximized = Switch::new("maximized")
            .cursor_pointer()
            .checked(settings.window.maximized)
            .on_click(|checked, window, cx| {
                Settings::update(cx, |settings| settings.window.maximized = *checked);
                if window.is_maximized() != *checked {
                    window.zoom_window();
                }
            });
        card(
            [
                row("Size", "Columns × rows of the terminal", window_size, cx),
                row("Maximized", "Open the window maximized", maximized, cx),
                row(
                    "Title bar",
                    "When hidden, drag a tab to move the window",
                    titlebar,
                    cx,
                ),
            ],
            cx,
        )
    }

    fn render_theme(&self, cx: &App) -> Div {
        let chosen = &cx.global::<Settings>().theme;
        let appearance = ButtonGroup::new("appearance")
            .small()
            .children(Appearance::ALL.map(|appearance| {
                let button = Button::new(appearance.label())
                    .label(appearance.label())
                    .cursor_pointer();
                if appearance == chosen.appearance {
                    button.primary().selected(true)
                } else {
                    button.outline()
                }
            }))
            .on_click(|clicked, _, cx| {
                if let Some(&index) = clicked.first() {
                    Settings::update(cx, |settings| {
                        settings.theme.appearance = Appearance::ALL[index]
                    });
                }
            });
        let group = |label: &'static str, light: bool, chosen: ColorTheme| {
            v_flex()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .font_bold()
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .child(
                    h_flex().flex_wrap().gap_3().children(
                        ColorTheme::ALL
                            .into_iter()
                            .filter(|theme| theme.palette().light == light)
                            .map(|theme| theme_card(theme, theme == chosen, cx)),
                    ),
                )
        };
        v_flex()
            .gap_5()
            .child(card(
                [row(
                    "Mode",
                    "Auto follows the desktop's light or dark style",
                    appearance,
                    cx,
                )],
                cx,
            ))
            .child(group("DARK", false, chosen.dark))
            .child(group("LIGHT", true, chosen.light))
    }

    fn render_background(&self, cx: &App) -> Div {
        let settings = cx.global::<Settings>();
        let opacity = h_flex()
            .gap_3()
            .child(
                div()
                    .w(px(180.))
                    .cursor_pointer()
                    .child(Slider::new(&self.opacity)),
            )
            .child(
                div()
                    .w(px(40.))
                    .text_sm()
                    .text_right()
                    .child(format!("{}%", settings.background.opacity)),
            );
        let zebra = Switch::new("zebra")
            .cursor_pointer()
            .checked(settings.background.zebra)
            .on_click(|checked, _, cx| {
                Settings::update(cx, |settings| settings.background.zebra = *checked);
            });
        let bell = Switch::new("visual-bell")
            .cursor_pointer()
            .checked(settings.background.visual_bell)
            .on_click(|checked, _, cx| {
                Settings::update(cx, |settings| settings.background.visual_bell = *checked);
            });
        card(
            [
                row(
                    "Opacity",
                    "Terminal background; 100% is opaque",
                    opacity,
                    cx,
                ),
                row(
                    "Zebra stripes",
                    "Shade every other row for easier reading",
                    zebra,
                    cx,
                ),
                row(
                    "Visual bell",
                    "Flash the terminal and mark background tabs",
                    bell,
                    cx,
                ),
            ],
            cx,
        )
    }

    fn render_links(&self, cx: &App) -> Div {
        let links = &cx.global::<Settings>().links;
        let urls = Switch::new("link-urls")
            .cursor_pointer()
            .checked(links.urls)
            .on_click(|checked, _, cx| {
                Settings::update(cx, |settings| settings.links.urls = *checked);
            });
        let paths = Switch::new("link-paths")
            .cursor_pointer()
            .checked(links.paths)
            .on_click(|checked, _, cx| {
                Settings::update(cx, |settings| settings.links.paths = *checked);
            });
        let osc8 = Switch::new("link-osc8")
            .cursor_pointer()
            .checked(links.osc8)
            .on_click(|checked, _, cx| {
                Settings::update(cx, |settings| settings.links.osc8 = *checked);
            });
        card(
            [
                row("URLs", "Text like https://, ftp:// or mailto:", urls, cx),
                row(
                    "File paths",
                    "Paths to files that exist, like ~/notes.txt or ./src",
                    paths,
                    cx,
                ),
                row(
                    "OSC 8 links",
                    "Links that programs print, e.g. ls --hyperlink",
                    osc8,
                    cx,
                ),
            ],
            cx,
        )
    }
}

impl Focusable for SettingsPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SettingsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = match self.page {
            Page::Font => self.render_font(cx),
            Page::Cursor => self.render_cursor(cx),
            Page::Window => self.render_window(cx),
            Page::Theme => self.render_theme(cx),
            Page::Background => self.render_background(cx),
            Page::Links => self.render_links(cx),
            Page::Shortcuts => about::render_shortcuts(window, cx),
            Page::Mouse => about::render_mouse(cx),
            Page::About => about::render_about(cx),
        };
        // A fixed height keeps the dialog from jumping when pages of different length swap.
        let height = (window.viewport_size().height * 0.85).min(px(820.));

        h_flex()
            .track_focus(&self.focus_handle)
            .h(height)
            .items_start()
            .child(self.render_sidebar(cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pt_6()
                    .child(
                        div()
                            .px_8()
                            .text_2xl()
                            .font_bold()
                            .text_color(rgb(chrome(cx).title))
                            .child(self.page.title()),
                    )
                    .child(
                        div()
                            .px_8()
                            .pt_1()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.page.description()),
                    )
                    .child(
                        div()
                            .id("settings-page")
                            .flex_1()
                            .min_h_0()
                            .mt_5()
                            .px_8()
                            .pb_6()
                            .child(page)
                            .overflow_y_scrollbar(),
                    ),
            )
    }
}
