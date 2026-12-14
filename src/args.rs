use std::path::PathBuf;

use lexopt::prelude::*;

pub const HELP: &str = "\
Usage: pretty [--working-directory DIR] [-e COMMAND [ARGS...]]

Options:
      --working-directory DIR  Start the first tab in DIR
  -e COMMAND [ARGS...]         Run COMMAND in the first tab instead of the shell;
                               everything after -e belongs to the command
  -h, --help                   Show this help
      --version                Show the version";

#[derive(Debug, Default, PartialEq)]
pub struct Launch {
    /// Empty runs the user's shell.
    pub command: Vec<String>,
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
                "-e",
                "htop",
                "-d",
                "10",
                "--help"
            ]),
            Ok(Action::Run(Launch {
                command: vec!["htop".into(), "-d".into(), "10".into(), "--help".into()],
                working_directory: Some("/tmp".into()),
            }))
        );
        assert_eq!(
            run(&["--working-directory", "a b"]),
            Ok(Action::Run(Launch {
                command: Vec::new(),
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
        assert!(run(&["--bogus"]).is_err());
        assert!(run(&["extra"]).is_err());
    }
}
