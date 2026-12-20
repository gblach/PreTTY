use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event as TermEvent, Notify, WindowSize};
use alacritty_terminal::event_loop::{Msg, Notifier};
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::search::RegexSearch;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{ClipboardType, Term};
use alacritty_terminal::vte::ansi::Handler;
use futures::StreamExt;
use gpui_kit::*;

use crate::session::{self, SessionKind};
use crate::settings::Settings;

mod frame;
mod input;
mod keys;
mod links;
mod palette;
mod render;
mod shell;

use frame::bell_last_pulse;
use links::{Hover, Link, PATH_PATTERN, URL_PATTERN};
use palette::default_rgb;
use shell::Listener;

pub use frame::cell_size;
pub use palette::{ColorTheme, Palette};
pub use shell::Shell;

actions!(
    terminal,
    [
        Copy,
        Paste,
        PastePrimary,
        ScrollLineDown,
        ScrollLineUp,
        ScrollPageDown,
        ScrollPageUp,
        ScrollToBottom,
        ScrollToTop
    ]
);

const DEFAULT_TITLE: &str = "Terminal";
// GTK's default: a full blink takes 1200 ms.
const BLINK_INTERVAL: Duration = Duration::from_millis(600);
const BLINK_TIMEOUT: Duration = Duration::from_secs(10);
const SESSION_CHECK_DELAY: Duration = Duration::from_millis(250);
// Mutter's limits against photosensitive seizures: at most two flashes a second, and a
// double flash after a quiet spell so the first bell is not missed.
const BELL_MIN_GAP: Duration = Duration::from_millis(500);
const BELL_DOUBLE_AFTER: Duration = Duration::from_secs(3);

struct BellFlash {
    rang: Instant,
    /// Set by the first frame that draws the flash, so the frames fall on the same points of
    /// the curve every time, whenever between two frames the bell rang.
    start: Option<Instant>,
    flashes: u32,
}

pub enum TerminalEvent {
    TitleChanged,
    GridResized,
    Bell,
    Exited,
}

pub struct TerminalView {
    term: Arc<FairMutex<Term<Listener>>>,
    notifier: Notifier,
    focus_handle: FocusHandle,
    title: SharedString,
    /// What a program's title reset goes back to: `-T` for the first tab, otherwise "Terminal".
    default_title: SharedString,
    bounds: Bounds<Pixels>,
    cell: Size<Pixels>,
    columns: usize,
    lines: usize,
    scroll_remainder: f32,
    /// Runs while the left button drags a selection, scrolling when the pointer is past an edge.
    drag_scroll: Option<Task<()>>,
    drag_position: Point<Pixels>,
    pty: Arc<File>,
    shell_pid: u32,
    session: SessionKind,
    session_check_pending: bool,
    /// Blink phase; the cursor is drawn only while this is true.
    cursor_on: bool,
    _events: Task<()>,
    /// Runs only while this view is focused in an active window.
    blink: Option<Task<()>>,
    _focus: [Subscription; 3],
    /// The last flash, kept after it fades so the next bell knows how long ago it was.
    bell_flash: Option<BellFlash>,
    _settings: Subscription,
    /// Redraws when the desktop switches between light and dark, for the Auto theme.
    _appearance: Subscription,
    url_regex: RegexSearch,
    path_regex: RegexSearch,
    /// Links found by the last render, so hovering does not search the screen again.
    links: Vec<Link>,
    /// Display offset and grid size `links` were searched at; `None` after new output or a
    /// settings change. A render for anything else, such as a blink tick, reuses `links`.
    links_key: Option<(usize, usize, usize)>,
    /// Last pointer position, so the hover can follow text that scrolls under a still pointer.
    pointer: Option<Point<Pixels>>,
    hover: Hover,
    /// The URI bar moves to the bottom-right corner so it does not cover the pointer.
    uri_on_right: bool,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}

impl TerminalView {
    pub fn new(
        shell: Shell,
        title: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Shell {
            term,
            notifier,
            mut events,
            pty,
            shell_pid,
        } = shell;
        let events = cx.spawn(async move |this, cx| {
            while let Some(event) = events.next().await {
                if this
                    .update(cx, |this, cx| this.handle_event(event, cx))
                    .is_err()
                {
                    break;
                }
            }
        });
        let focus_handle = cx.focus_handle();
        let focus = [
            cx.on_focus(&focus_handle, window, Self::sync_blink),
            cx.on_blur(&focus_handle, window, Self::sync_blink),
            cx.observe_window_activation(window, Self::sync_blink),
        ];
        let settings = cx.observe_global::<Settings>(|this, cx| {
            this.term
                .lock()
                .set_options(cx.global::<Settings>().term_config());
            this.links_key = None;
            cx.notify();
        });
        let appearance = cx.observe_window_appearance(window, |_, _, cx| cx.notify());
        let default_title = SharedString::from(title.unwrap_or_else(|| DEFAULT_TITLE.into()));
        Self {
            term,
            notifier,
            focus_handle,
            title: default_title.clone(),
            default_title,
            bounds: Bounds::default(),
            cell: size(px(8.), px(16.)),
            columns: 0,
            lines: 0,
            scroll_remainder: 0.,
            drag_scroll: None,
            drag_position: Point::default(),
            pty,
            shell_pid,
            session: SessionKind::Local,
            session_check_pending: false,
            cursor_on: true,
            _events: events,
            blink: None,
            _focus: focus,
            bell_flash: None,
            _settings: settings,
            _appearance: appearance,
            url_regex: RegexSearch::new(URL_PATTERN).expect("URL pattern is valid"),
            path_regex: RegexSearch::new(PATH_PATTERN).expect("path pattern is valid"),
            links: Vec::new(),
            links_key: None,
            pointer: None,
            hover: Hover::default(),
            uri_on_right: false,
        }
    }

    pub fn title(&self) -> SharedString {
        self.title.clone()
    }

    pub fn working_directory(&self) -> Option<PathBuf> {
        session::working_directory(self.shell_pid)
    }

    /// A command runs in the foreground, so closing would stop it.
    pub fn busy(&self) -> bool {
        !session::shell_in_foreground(&self.pty, self.shell_pid)
    }

    /// Columns, lines and the pixel size of one cell, as of the last layout.
    pub fn grid(&self) -> (usize, usize, Size<Pixels>) {
        (self.columns, self.lines, self.cell)
    }

    fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.lines as u16,
            num_cols: self.columns as u16,
            cell_width: f32::from(self.cell.width) as u16,
            cell_height: f32::from(self.cell.height) as u16,
        }
    }

    fn blink(&mut self, cx: &mut Context<Self>) {
        let blinking = self.term.lock().cursor_style().blinking;
        let cursor_on = !blinking || !self.cursor_on;
        if cursor_on != self.cursor_on {
            self.cursor_on = cursor_on;
            cx.notify();
        }
    }

    /// Shows the cursor and counts a full interval before it is hidden again. Like GTK, blinking
    /// stops with the cursor shown after a while without input, so an idle app does not keep
    /// waking up.
    fn start_blink(&mut self, cx: &mut Context<Self>) {
        self.cursor_on = true;
        self.blink = Some(cx.spawn(async move |this, cx| {
            let started = Instant::now();
            while started.elapsed() < BLINK_TIMEOUT {
                cx.background_executor().timer(BLINK_INTERVAL).await;
                if this.update(cx, |this, cx| this.blink(cx)).is_err() {
                    return;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.cursor_on = true;
                cx.notify();
            });
        }));
    }

    fn sync_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_handle.is_focused(window) && window.is_window_active() {
            self.start_blink(cx);
        } else {
            self.blink = None;
            self.cursor_on = true;
        }
        cx.notify();
    }

    fn update_session(
        &mut self,
        shell_in_foreground: bool,
        session: SessionKind,
        cx: &mut Context<Self>,
    ) {
        self.session_check_pending = false;
        // A program may exit without restoring the cursor it set, e.g. a steady one in an editor.
        if shell_in_foreground {
            self.term.lock().set_cursor_style(None);
        }
        // A tint is only replaced by one of higher priority and otherwise stays until the shell
        // is back in the foreground, so it does not flicker while child processes come and go.
        if session > self.session || (session == SessionKind::Local && session != self.session) {
            self.session = session;
            cx.notify();
        }
    }

    /// Runs after a delay so a command started by this input (e.g. `ssh` after
    /// Enter) is already running, and at most once per delay while typing or
    /// while output arrives.
    fn schedule_session_check(&mut self, cx: &mut Context<Self>) {
        if self.session_check_pending {
            return;
        }
        self.session_check_pending = true;
        let pty = self.pty.clone();
        let shell_pid = self.shell_pid;
        cx.spawn(async move |this, cx| {
            let background = cx.background_executor().clone();
            background.timer(SESSION_CHECK_DELAY).await;
            let (shell_in_foreground, session) = background
                .spawn(async move {
                    (
                        session::shell_in_foreground(&pty, shell_pid),
                        session::detect(&pty, shell_pid),
                    )
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.update_session(shell_in_foreground, session, cx)
            });
        })
        .detach();
    }

    fn write(&self, bytes: Vec<u8>) {
        self.notifier.notify(bytes);
    }

    fn ring_bell(&mut self, cx: &mut Context<Self>) {
        if !cx.global::<Settings>().background.visual_bell {
            return;
        }
        let now = Instant::now();
        // Counted from the last pulse, so a double flash and the flashes after it read as a
        // pair followed by an even beat.
        let since_last = self.bell_flash.as_ref().map(|flash| {
            now.saturating_duration_since(flash.rang + bell_last_pulse(flash.flashes))
        });
        if since_last.is_none_or(|since| since >= BELL_MIN_GAP) {
            let flashes = if since_last.is_some_and(|since| since < BELL_DOUBLE_AFTER) {
                1
            } else {
                2
            };
            self.bell_flash = Some(BellFlash {
                rang: now,
                start: None,
                flashes,
            });
        }
        cx.emit(TerminalEvent::Bell);
        cx.notify();
    }

    fn handle_event(&mut self, event: TermEvent, cx: &mut Context<Self>) {
        match event {
            TermEvent::Wakeup => {
                // Output also means a command may have started or exited
                // without a key press, e.g. ssh failing to connect.
                self.schedule_session_check(cx);
                self.links_key = None;
                cx.notify();
            }
            TermEvent::Title(title) => {
                self.title = title.into();
                cx.emit(TerminalEvent::TitleChanged);
            }
            TermEvent::ResetTitle => {
                self.title = self.default_title.clone();
                cx.emit(TerminalEvent::TitleChanged);
            }
            TermEvent::ClipboardStore(ClipboardType::Clipboard, text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            TermEvent::ClipboardStore(ClipboardType::Selection, text) => {
                cx.write_to_primary(ClipboardItem::new_string(text));
            }
            TermEvent::ColorRequest(index, format) => {
                let palette = cx.global::<Settings>().palette(cx.window_appearance());
                let color =
                    self.term.lock().colors()[index].unwrap_or_else(|| default_rgb(palette, index));
                self.write(format(color).into_bytes());
            }
            TermEvent::PtyWrite(text) => self.write(text.into_bytes()),
            TermEvent::TextAreaSizeRequest(format) => {
                self.write(format(self.window_size()).into_bytes());
            }
            TermEvent::Bell => self.ring_bell(cx),
            TermEvent::ChildExit(_) | TermEvent::Exit => cx.emit(TerminalEvent::Exited),
            _ => {}
        }
    }

    fn layout(&mut self, bounds: Bounds<Pixels>, cell: Size<Pixels>, cx: &mut Context<Self>) {
        self.bounds = bounds;
        self.cell = cell;
        // `bounds` is already a whole number of cells (see `center_grid`); the
        // epsilon keeps float rounding from dropping the last column or row.
        let columns = (bounds.size.width / cell.width + 0.01).floor().max(2.) as usize;
        let lines = (bounds.size.height / cell.height + 0.01).floor().max(1.) as usize;
        if (columns, lines) == (self.columns, self.lines) {
            return;
        }
        self.columns = columns;
        self.lines = lines;
        self.term.lock().resize(TermSize::new(columns, lines));
        let _ = self.notifier.0.send(Msg::Resize(self.window_size()));
        cx.emit(TerminalEvent::GridResized);
    }

    fn input(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        {
            let mut term = self.term.lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        if self.blink.is_some() {
            self.start_blink(cx);
        }
        self.schedule_session_check(cx);
        self.write(bytes);
        cx.notify();
    }
}
