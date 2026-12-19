use std::time::Duration;

use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Column, Point as GridPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{TermMode, viewport_to_point};
use gpui_kit::*;

use super::keys::key_to_bytes;
use super::links::{Hover, Target, hyperlink_range, hyperlink_text, misleading};
use super::{
    Copy, Paste, PastePrimary, ScrollLineDown, ScrollLineUp, ScrollPageDown, ScrollPageUp,
    ScrollToBottom, ScrollToTop, TerminalView,
};
use crate::settings::Settings;

const DRAG_SCROLL_INTERVAL: Duration = Duration::from_millis(50);

fn paste_payload(text: &str, bracketed: bool) -> String {
    if bracketed {
        // Stripping ESC stops pasted text from ending the bracketed paste early, and some
        // shells treat ^C as a cancel that ends it too.
        format!("\x1b[200~{}\x1b[201~", text.replace(['\x1b', '\x03'], ""))
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r")
    }
}

impl TerminalView {
    fn grid_point(&self, position: Point<Pixels>) -> (GridPoint, Side) {
        let x = f32::from(position.x - self.bounds.origin.x).max(0.);
        let y = f32::from(position.y - self.bounds.origin.y).max(0.);
        let cell_width = f32::from(self.cell.width);
        let col = ((x / cell_width) as usize).min(self.columns.saturating_sub(1));
        let line = ((y / f32::from(self.cell.height)) as usize).min(self.lines.saturating_sub(1));
        let side = if x % cell_width > cell_width / 2. {
            Side::Right
        } else {
            Side::Left
        };
        let offset = self.term.lock().grid().display_offset();
        let point = viewport_to_point(
            offset,
            alacritty_terminal::index::Point::new(line, Column(col)),
        );
        (point, side)
    }

    pub(super) fn hover_at(&self, position: Point<Pixels>, cx: &App) -> Hover {
        let (point, _) = self.grid_point(position);
        let term = self.term.lock();
        let hyperlink = cx
            .global::<Settings>()
            .links
            .osc8
            .then(|| term.grid()[point].hyperlink())
            .flatten();
        if let Some(hyperlink) = hyperlink {
            // A click opens the OSC 8 link first, so the detected link under it is not shown.
            let misleading = misleading(&hyperlink_text(&term, point, &hyperlink), hyperlink.uri());
            return Hover {
                link: None,
                hyperlink_range: Some(hyperlink_range(&term, point, &hyperlink)),
                hyperlink: Some(hyperlink),
                misleading,
            };
        }
        let link = self
            .links
            .iter()
            .find(|link| link.range.contains(&point))
            .cloned();
        Hover {
            link,
            ..Hover::default()
        }
    }

    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mode = *self.term.lock().mode();
        if let Some(bytes) = key_to_bytes(&event.keystroke, mode) {
            cx.stop_propagation();
            self.input(bytes, cx);
        }
    }

    pub(super) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        let (point, side) = self.grid_point(event.position);
        let kind = match event.click_count {
            2 => SelectionType::Semantic,
            3.. => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        self.term.lock().selection = Some(Selection::new(kind, point, side));
        self.drag_position = event.position;
        self.drag_scroll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(DRAG_SCROLL_INTERVAL).await;
                if this
                    .update(cx, |this, cx| this.drag_scroll_tick(cx))
                    .is_err()
                {
                    break;
                }
            }
        }));
        cx.notify();
    }

    /// A Ctrl+click that did not drag out a selection opens the link under it.
    pub(super) fn mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.modifiers.control || event.click_count != 1 || self.selected_text().is_some() {
            return;
        }
        let hover = self.hover_at(event.position, cx);
        if let Some(hyperlink) = hover.hyperlink {
            cx.open_url(hyperlink.uri());
        } else if let Some(link) = hover.link {
            match link.target {
                Target::Url(url) => cx.open_url(&url),
                Target::Path(path) => cx.open_with_system(&path),
            }
        }
    }

    pub(super) fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pointer = Some(event.position);
        let hover = self.hover_at(event.position, cx);
        let uri_on_right = event.position.y > self.bounds.bottom() - self.cell.height * 2.
            && event.position.x < self.bounds.center().x;
        if hover != self.hover || uri_on_right != self.uri_on_right {
            self.hover = hover;
            self.uri_on_right = uri_on_right;
            cx.notify();
        }
    }

    fn extend_selection(&self, position: Point<Pixels>) {
        let (point, side) = self.grid_point(position);
        if let Some(selection) = self.term.lock().selection.as_mut() {
            selection.update(point, side);
        }
    }

    /// Lines to scroll per tick: positive above the grid, negative below it, and faster the
    /// further the pointer is from the edge.
    fn drag_scroll_lines(&self) -> i32 {
        let y = self.drag_position.y;
        let (beyond, direction) = if y < self.bounds.top() {
            (self.bounds.top() - y, 1)
        } else if y > self.bounds.bottom() {
            (y - self.bounds.bottom(), -1)
        } else {
            return 0;
        };
        direction * (1 + (beyond / self.cell.height) as i32)
    }

    fn drag_scroll_tick(&mut self, cx: &mut Context<Self>) {
        let lines = self.drag_scroll_lines();
        if lines == 0 {
            return;
        }
        self.term.lock().scroll_display(Scroll::Delta(lines));
        self.extend_selection(self.drag_position);
        cx.notify();
    }

    /// Called for moves anywhere in the window, so a drag keeps extending the selection
    /// after the pointer leaves the terminal.
    /// Like other X11 and Wayland apps, a finished selection becomes the primary selection
    /// that middle click and Shift+Insert paste.
    pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
        if self.drag_scroll.take().is_some()
            && let Some(text) = self.selected_text()
        {
            cx.write_to_primary(ClipboardItem::new_string(text));
        }
    }

    pub(super) fn drag_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.drag_scroll.is_none() || event.pressed_button != Some(MouseButton::Left) {
            return;
        }
        self.drag_position = event.position;
        self.extend_selection(event.position);
        cx.notify();
    }

    pub(super) fn scroll_wheel(
        &mut self,
        event: &ScrollEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let line_height = self.cell.height;
        let delta = f32::from(event.delta.pixel_delta(line_height).y) / f32::from(line_height);
        let delta = delta + self.scroll_remainder;
        let lines = delta.trunc() as i32;
        self.scroll_remainder = delta - lines as f32;
        if lines == 0 {
            return;
        }
        let mut term = self.term.lock();
        // Full-screen apps like less or vim get arrow keys instead of scrollback.
        if term
            .mode()
            .contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL)
        {
            drop(term);
            let key: &[u8] = if lines > 0 { b"\x1bOA" } else { b"\x1bOB" };
            self.write(key.repeat(lines.unsigned_abs() as usize));
        } else {
            term.scroll_display(Scroll::Delta(lines));
            drop(term);
            if self.drag_scroll.is_some() {
                self.extend_selection(event.position);
            }
        }
        cx.notify();
    }

    fn scroll_display(&mut self, scroll: Scroll, cx: &mut Context<Self>) {
        self.term.lock().scroll_display(scroll);
        cx.notify();
    }

    pub(super) fn scroll_line_down(
        &mut self,
        _: &ScrollLineDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_display(Scroll::Delta(-1), cx);
    }

    pub(super) fn scroll_line_up(
        &mut self,
        _: &ScrollLineUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_display(Scroll::Delta(1), cx);
    }

    pub(super) fn scroll_page_down(
        &mut self,
        _: &ScrollPageDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_display(Scroll::PageDown, cx);
    }

    pub(super) fn scroll_page_up(
        &mut self,
        _: &ScrollPageUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_display(Scroll::PageUp, cx);
    }

    pub(super) fn scroll_to_bottom(
        &mut self,
        _: &ScrollToBottom,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_display(Scroll::Bottom, cx);
    }

    pub(super) fn scroll_to_top(
        &mut self,
        _: &ScrollToTop,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.scroll_display(Scroll::Top, cx);
    }

    /// A plain click leaves an empty selection behind, which counts as none.
    fn selected_text(&self) -> Option<String> {
        self.term
            .lock()
            .selection_to_string()
            .filter(|text| !text.is_empty())
    }

    fn copy_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        self.term.lock().selection = None;
        cx.notify();
    }

    pub(super) fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(cx);
    }

    fn paste_text(&mut self, text: String, cx: &mut Context<Self>) {
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        self.input(paste_payload(&text, bracketed).into_bytes(), cx);
    }

    pub(super) fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.paste_text(text, cx);
        }
    }

    fn paste_primary_selection(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_primary().and_then(|item| item.text()) {
            self.paste_text(text, cx);
        }
    }

    pub(super) fn paste_primary(
        &mut self,
        _: &PastePrimary,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.paste_primary_selection(cx);
    }

    pub(super) fn middle_click(
        &mut self,
        _: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        self.paste_primary_selection(cx);
    }

    pub(super) fn right_click(
        &mut self,
        _: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_selection(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::paste_payload;

    #[test]
    fn plain_paste_turns_newlines_into_carriage_returns() {
        assert_eq!(paste_payload("a\nb\r\nc", false), "a\rb\rc");
        assert_eq!(paste_payload("\x1b\x03", false), "\x1b\x03");
    }

    #[test]
    fn bracketed_paste_strips_escape_and_interrupt() {
        assert_eq!(
            paste_payload("a\x1b[201~b\x03c\n", true),
            "\x1b[200~a[201~bc\n\x1b[201~"
        );
    }
}
