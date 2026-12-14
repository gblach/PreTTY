use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::{Event as TermEvent, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Notifier};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::test::TermSize;
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::tty;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};

#[derive(Clone)]
pub(super) struct Listener(pub(super) UnboundedSender<TermEvent>);

impl EventListener for Listener {
    fn send_event(&self, event: TermEvent) {
        let _ = self.0.unbounded_send(event);
    }
}

/// A running shell: the PTY event loop thread plus the terminal state it feeds.
pub struct Shell {
    pub(super) term: Arc<FairMutex<Term<Listener>>>,
    pub(super) notifier: Notifier,
    pub(super) events: UnboundedReceiver<TermEvent>,
    /// Shared so the session check can query it on a background thread.
    pub(super) pty: Arc<File>,
    pub(super) shell_pid: u32,
}

impl Shell {
    /// An empty `command` runs the user's shell.
    pub fn spawn(
        config: Config,
        working_directory: Option<PathBuf>,
        command: Vec<String>,
    ) -> io::Result<Self> {
        let (tx, events) = unbounded();
        let listener = Listener(tx);
        let mut command = command.into_iter();
        let options = tty::Options {
            shell: command
                .next()
                .map(|program| tty::Shell::new(program, command.collect())),
            working_directory,
            env: HashMap::from([
                ("TERM".into(), "xterm-256color".into()),
                ("COLORTERM".into(), "truecolor".into()),
            ]),
            ..Default::default()
        };
        let window_size = WindowSize {
            num_lines: 24,
            num_cols: 80,
            cell_width: 8,
            cell_height: 16,
        };
        let pty = tty::new(&options, window_size, 0)?;
        let pty_file = pty.file().try_clone()?;
        let shell_pid = pty.child().id();
        let term = Term::new(config, &TermSize::new(80, 24), listener.clone());
        let term = Arc::new(FairMutex::new(term));
        let event_loop = EventLoop::new(term.clone(), listener, pty, false, false)?;
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();
        Ok(Self {
            term,
            notifier,
            events,
            pty: Arc::new(pty_file),
            shell_pid,
        })
    }
}
