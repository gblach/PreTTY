use std::path::PathBuf;

use lexopt::prelude::*;

pub const HELP: &str = "\
Usage: pretty [--working-directory DIR] [-T TITLE] [-e COMMAND [ARGS...]]

Options:
      --working-directory DIR  Start the first tab in DIR
  -T TITLE                     Title the first tab TITLE until a program sets its own
  -e COMMAND [ARGS...]         Run COMMAND in the first tab instead of the shell;
                               everything after -e belongs to the command
  -h, --help                   Show this help
      --version                Show the version";

#[derive(Debug, Default, PartialEq)]
pub struct Launch {
    /// Empty runs the user's shell.
    pub command: Vec<String>,
    pub title: Option<String>,
    pub working_directory: Option<PathBuf>,
}

#[derive(Debug, PartialEq)]
pub enum Action {
    Run(Launch),
    Help,
    Version,
}

pub fn parse(mut parser: lexopt::Parser) -> Result<Action, lexopt::Error> {
    let mut launch = Launch::default();
    while let Some(arg) = parser.next()? {
        match arg {
            Short('e') => {
                // The PTY library takes the command as UTF-8 strings.
                launch.command = parser
                    .raw_args()?
                    .map(|arg| arg.string())
                    .collect::<Result<_, _>>()?;
                if launch.command.is_empty() {
                    return Err("-e needs a command".into());
                }
            }
            Short('T') => launch.title = Some(parser.value()?.string()?),
            Long("working-directory") => launch.working_directory = Some(parser.value()?.into()),
            Short('h') | Long("help") => return Ok(Action::Help),
            Long("version") => return Ok(Action::Version),
            _ => return Err(arg.unexpected()),
        }
    }
    Ok(Action::Run(launch))
}

#[cfg(test)]
mod tests {
    use super::{Action, Launch, parse};

    fn run(args: &[&str]) -> Result<Action, String> {
        parse(lexopt::Parser::from_args(args)).map_err(|err| err.to_string())
    }

    #[test]
    fn passes_everything_after_e_to_the_command() {
        assert_eq!(
            run(&[
                "--working-directory=/tmp",
                "-T",
                "Monitor",
                "-e",
                "htop",
                "-d",
                "10",
                "--help"
            ]),
            Ok(Action::Run(Launch {
                command: vec!["htop".into(), "-d".into(), "10".into(), "--help".into()],
                title: Some("Monitor".into()),
                working_directory: Some("/tmp".into()),
            }))
        );
        assert_eq!(
            run(&["--working-directory", "a b"]),
            Ok(Action::Run(Launch {
                command: Vec::new(),
                title: None,
                working_directory: Some("a b".into()),
            }))
        );
    }

    #[test]
    fn handles_help_version_and_errors() {
        assert_eq!(run(&[]), Ok(Action::Run(Launch::default())));
        assert_eq!(run(&["-h"]), Ok(Action::Help));
        assert_eq!(run(&["--version"]), Ok(Action::Version));
        assert_eq!(run(&["-e"]), Err("-e needs a command".into()));
        assert!(run(&["--working-directory"]).is_err());
        assert!(run(&["-T"]).is_err());
        assert!(run(&["--bogus"]).is_err());
        assert!(run(&["extra"]).is_err());
    }
}
