use std::time::Instant;

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::vte::ansi::NamedColor;
use gpui_kit::*;

use super::TerminalView;
use super::frame::{
    RenderOptions, bell_flash_alpha, build_frame, cell_size, center_grid, paint_frame,
    scrollbar_thumb,
};
use super::links::{Target, visible_paths, visible_urls};
use super::palette::{rgb_from_u32, to_hsla};
use crate::session::{self, SessionKind};
use crate::settings::Settings;

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>();
        let font_family = settings.font.family.clone();
        let font = font(font_family.clone());
        let font_size = px(settings.font.size);
        let cell = cell_size(window.text_system(), settings);
        let focused = self.focus_handle.is_focused(window);
        let cursor_on = self.cursor_on;
        let flash = self.bell_flash.as_mut().and_then(|flash| {
            let start = *flash.start.get_or_insert_with(Instant::now);
            bell_flash_alpha(start.elapsed().as_secs_f32(), flash.flashes)
        });
        if flash.is_some() {
            window.request_animation_frame();
        }
        let opacity = settings.opacity();
        let zebra = settings.background.zebra;
        let bright_bold = settings.font.bright_bold;
        let link_settings = settings.links.clone();
        let palette = settings.palette(window.appearance());
        let foreground = rgb_from_u32(palette.foreground);
        let background_override = match self.session {
            SessionKind::Local => None,
            SessionKind::Container => Some(palette.container_background()),
            SessionKind::Root => Some(palette.root_background()),
            SessionKind::Ssh => Some(palette.ssh_background()),
        };
        // A program may have changed the default background (OSC 11).
        let program_background = self.term.lock().colors()[NamedColor::Background as usize];
        let background = background_override
            .or(program_background)
            .unwrap_or(rgb_from_u32(palette.background));
        let view = cx.entity();
        let paint_view = view.clone();
        let term = self.term.clone();
        {
            let term = term.lock();
            let key = (
                term.grid().display_offset(),
                term.columns(),
                term.screen_lines(),
            );
            if self.links_key != Some(key) {
                self.links.clear();
                if link_settings.urls {
                    self.links = visible_urls(&term, &mut self.url_regex);
                }
                if link_settings.paths
                    && let Some(cwd) = session::working_directory(self.shell_pid)
                {
                    let home = dirs::home_dir();
                    let paths = visible_paths(&term, &mut self.path_regex, &cwd, home.as_deref());
                    self.links.extend(paths);
                }
                self.links_key = Some(key);
            }
        }
        // New output or scrolling moves text under a still pointer, so look again at what is there.
        if let Some(pointer) = self.pointer {
            self.hover = self.hover_at(pointer, cx);
        }
        let hovered_link = self.hover.link.as_ref().map(|link| link.range.clone());
        let hovered_hyperlink = self.hover.hyperlink.clone();
        // OSC 8 text may differ from where the link really goes, so show the real target.
        let uri = match (&self.hover.hyperlink, &self.hover.link) {
            (Some(hyperlink), _) => Some(hyperlink.uri().to_owned()),
            (None, Some(link)) => Some(match &link.target {
                Target::Url(url) => url.clone(),
                Target::Path(path) => path.display().to_string(),
            }),
            (None, None) => None,
        };
        let bar_color = if self.hover.misleading {
            palette.warning()
        } else {
            foreground
        };
        let uri_bar = uri.map(|uri| {
            let bar = div()
                .absolute()
                .bottom_1()
                .max_w(relative(0.8))
                .px_1()
                .border_1()
                .border_color(to_hsla(bar_color).alpha(0.4))
                .bg(to_hsla(background))
                .text_color(to_hsla(bar_color))
                .font_family(font_family)
                .text_size(font_size)
                .child(format!("{uri} - Ctrl+click to open"));
            if self.uri_on_right {
                bar.right_1()
            } else {
                bar.left_1()
            }
        });
        let cursor = if hovered_link.is_some() || hovered_hyperlink.is_some() {
            CursorStyle::PointingHand
        } else {
            CursorStyle::IBeam
        };
        let options = RenderOptions {
            font,
            bright_bold,
            focused,
            cursor_on,
            background_override,
            opacity,
            zebra,
            palette,
        };

        div()
            .id("terminal")
            .key_context("Terminal")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::paste_primary))
            .on_action(cx.listener(Self::scroll_line_down))
            .on_action(cx.listener(Self::scroll_line_up))
            .on_action(cx.listener(Self::scroll_page_down))
            .on_action(cx.listener(Self::scroll_page_up))
            .on_action(cx.listener(Self::scroll_to_bottom))
            .on_action(cx.listener(Self::scroll_to_top))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::middle_click))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_click))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_scroll(cx.listener(Self::scroll_wheel))
            .cursor(cursor)
            .relative()
            .flex_1()
            .size_full()
            .p_1()
            .bg(to_hsla(background).alpha(opacity))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let grid = center_grid(bounds, cell);
                        view.update(cx, |this, cx| this.layout(grid, cell, cx));
                        grid
                    },
                    move |bounds, grid, window, cx| {
                        let term = term.lock();
                        let frame = build_frame(
                            &term,
                            hovered_link.as_ref(),
                            hovered_hyperlink.as_ref(),
                            &options,
                        );
                        let thumb = scrollbar_thumb(
                            bounds,
                            term.grid().display_offset(),
                            term.grid().history_size(),
                            term.screen_lines(),
                        );
                        drop(term);
                        paint_frame(frame, grid, cell, font_size, focused, window, cx);
                        if let Some(thumb) = thumb {
                            window.paint_quad(fill(thumb, to_hsla(foreground).alpha(0.4)));
                        }
                        if let Some(alpha) = flash {
                            // White barely shows on a light background, so flash black there.
                            let lightness = if palette.light { 0. } else { 1. };
                            window.paint_quad(fill(bounds, hsla(0., 0., lightness, alpha)));
                        }
                        let move_view = paint_view.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                move_view.update(cx, |this, cx| this.drag_move(event, cx));
                            }
                        });
                        let up_view = paint_view.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                                up_view.update(cx, |this, cx| this.end_drag(cx));
                            }
                        });
                    },
                )
                .size_full(),
            )
            .children(uri_bar)
    }
}
