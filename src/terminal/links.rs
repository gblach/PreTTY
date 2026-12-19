use std::path::{Path, PathBuf};

use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Direction, Line, Point as GridPoint};
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::{Flags, Hyperlink};
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};

// The last character may not be punctuation, so a link at the end of a sentence like
// "see https://example.com." does not take the full stop with it.
pub(super) const URL_PATTERN: &str =
    r#"(?:[a-zA-Z][a-zA-Z0-9+.-]*://|mailto:)[^\s<>"'`{}|\\^]*[^\s<>"'`{}|\\^.,;:!?)\]]"#;
pub(super) const PATH_PATTERN: &str = r#"(?:~|\.\.?)?/[^\s<>"'`{}|\\^]*[^\s<>"'`{}|\\^.,;:!?)\]]"#;

#[derive(Clone, PartialEq)]
pub(super) enum Target {
    Url(String),
    Path(PathBuf),
}

#[derive(Clone, PartialEq)]
pub(super) struct Link {
    pub(super) range: Match,
    pub(super) target: Target,
}

/// What is under the pointer.
#[derive(Default, PartialEq)]
pub(super) struct Hover {
    pub(super) link: Option<Link>,
    pub(super) hyperlink: Option<Hyperlink>,
    pub(super) hyperlink_range: Option<Match>,
    /// The OSC 8 text names another host than the one the link goes to.
    pub(super) misleading: bool,
}

fn screen_matches<T>(term: &Term<T>, regex: &mut RegexSearch) -> Vec<Match> {
    let offset = term.grid().display_offset() as i32;
    let start = GridPoint::new(Line(-offset), Column(0));
    let end = GridPoint::new(
        Line(term.screen_lines() as i32 - 1 - offset),
        term.last_column(),
    );
    RegexIter::new(start, end, Direction::Right, term, regex).collect()
}

pub(super) fn visible_urls<T>(term: &Term<T>, regex: &mut RegexSearch) -> Vec<Link> {
    screen_matches(term, regex)
        .into_iter()
        .map(|range| {
            let url = term.bounds_to_string(*range.start(), *range.end());
            Link {
                range,
                target: Target::Url(url),
            }
        })
        .collect()
}

/// The pattern cannot look behind, so a path is checked here to start a word. Without that,
/// "and/or" or the "//host" of a URL would turn into paths.
fn starts_word<T>(term: &Term<T>, point: GridPoint) -> bool {
    point.column.0 == 0
        || matches!(
            term.grid()[point.line][point.column - 1].c,
            ' ' | '\t' | '"' | '\'' | '(' | '<' | '[' | '='
        )
}

fn resolve(text: &str, cwd: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let path = match text.strip_prefix("~/") {
        Some(rest) => home?.join(rest),
        None => cwd.join(text),
    };
    path.exists().then_some(path)
}

/// Only paths to files that exist are links, so text that merely looks like a path is not.
pub(super) fn visible_paths<T>(
    term: &Term<T>,
    regex: &mut RegexSearch,
    cwd: &Path,
    home: Option<&Path>,
) -> Vec<Link> {
    screen_matches(term, regex)
        .into_iter()
        .filter(|range| starts_word(term, *range.start()))
        .filter_map(|range| {
            let text = term.bounds_to_string(*range.start(), *range.end());
            let path = resolve(&text, cwd, home)?;
            Some(Link {
                range,
                target: Target::Path(path),
            })
        })
        .collect()
}

/// The text of an OSC 8 link on the row of `point`.
pub(super) fn hyperlink_text<T>(term: &Term<T>, point: GridPoint, hyperlink: &Hyperlink) -> String {
    let row = &term.grid()[point.line];
    let same = |col: usize| row[Column(col)].hyperlink().as_ref() == Some(hyperlink);
    let mut start = point.column.0;
    while start > 0 && same(start - 1) {
        start -= 1;
    }
    let mut end = point.column.0;
    while end + 1 < term.columns() && same(end + 1) {
        end += 1;
    }
    (start..=end)
        .map(|col| &row[Column(col)])
        .filter(|cell| !cell.flags.contains(Flags::WIDE_CHAR_SPACER))
        .map(|cell| cell.c)
        .collect()
}

/// Programs may give the same OSC 8 id to every copy of a URL, so the cells of a link are found
/// by walking from the pointer, not by comparing every cell with it.
pub(super) fn hyperlink_range<T>(term: &Term<T>, point: GridPoint, hyperlink: &Hyperlink) -> Match {
    let grid = term.grid();
    let last = term.last_column();
    let wraps = |line: Line| grid[line][last].flags.contains(Flags::WRAPLINE);
    let same = |p: &GridPoint| grid[*p].hyperlink().as_ref() == Some(hyperlink);
    let prev = |p: GridPoint| {
        if p.column.0 > 0 {
            Some(GridPoint::new(p.line, p.column - 1))
        } else if p.line > term.topmost_line() && wraps(p.line - 1) {
            Some(GridPoint::new(p.line - 1, last))
        } else {
            None
        }
    };
    let next = |p: GridPoint| {
        if p.column < last {
            Some(GridPoint::new(p.line, p.column + 1))
        } else if p.line < term.bottommost_line() && wraps(p.line) {
            Some(GridPoint::new(p.line + 1, Column(0)))
        } else {
            None
        }
    };
    let mut start = point;
    while let Some(p) = prev(start).filter(same) {
        start = p;
    }
    let mut end = point;
    while let Some(p) = next(end).filter(same) {
        end = p;
    }
    start..=end
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    // In "https://bank.com@evil.com" the host is evil.com.
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    host.split(':').next().unwrap_or_default()
}

fn looks_like_domain(text: &str) -> bool {
    text.contains('.')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        && text
            .rsplit('.')
            .next()
            .is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()))
}

/// Text without a scheme is compared only for web links, because e.g. `ls --hyperlink` links
/// file names like "notes.txt" that look like domains.
pub(super) fn misleading(text: &str, uri: &str) -> bool {
    let text = text.trim();
    let web = ["http://", "https://"].iter().any(|scheme| {
        uri.get(..scheme.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
    });
    if !text.contains("://") && !web {
        return false;
    }
    let shown = host(text).to_ascii_lowercase();
    if !looks_like_domain(&shown) {
        return false;
    }
    let real = host(uri).to_ascii_lowercase();
    // A subdomain belongs to the same owner, so "bank.com" may go to www.bank.com.
    real != shown && !real.ends_with(&format!(".{shown}"))
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::test::TermSize;
    use alacritty_terminal::term::{Config, Term};
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;

    fn term(text: &str) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &TermSize::new(80, 5), VoidListener);
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
            .advance(&mut term, text.as_bytes());
        term
    }

    fn urls(text: &str) -> Vec<String> {
        let mut regex = RegexSearch::new(URL_PATTERN).expect("URL pattern is valid");
        visible_urls(&term(text), &mut regex)
            .into_iter()
            .map(|link| match link.target {
                Target::Url(url) => url,
                Target::Path(_) => unreachable!(),
            })
            .collect()
    }

    #[test]
    fn detects_urls() {
        assert_eq!(
            urls("see https://example.com/a?b=1. or (http://x.org)\r\nftp://a file:///b/c"),
            [
                "https://example.com/a?b=1",
                "http://x.org",
                "ftp://a",
                "file:///b/c"
            ]
        );
        assert_eq!(
            urls("write to mailto:me@x.org, or git+ssh://host/repo.git"),
            ["mailto:me@x.org", "git+ssh://host/repo.git"]
        );
        assert_eq!(
            urls("cd /home/user/dir ~/src ./a/b ../c\r\nls /etc localhost:80 12:30 mailto:"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn detects_only_existing_paths_that_start_a_word() {
        let dir = std::env::temp_dir().join(format!("pretty-links-{}", std::process::id()));
        let cwd = dir.join("cwd");
        let home = dir.join("home");
        std::fs::create_dir_all(cwd.join("a")).unwrap();
        std::fs::create_dir_all(home.join("src")).unwrap();
        std::fs::write(dir.join("up"), "").unwrap();
        let abs = cwd.join("a");
        let text = format!(
            "{} ./a ../up ~/src ./missing and/or x=./a.\r\nhttps://x.org/a file:///a",
            abs.display()
        );
        let mut regex = RegexSearch::new(PATH_PATTERN).expect("path pattern is valid");
        let paths: Vec<_> = visible_paths(&term(&text), &mut regex, &cwd, Some(&home))
            .into_iter()
            .map(|link| match link.target {
                Target::Path(path) => path,
                Target::Url(_) => unreachable!(),
            })
            .collect();
        assert_eq!(
            paths,
            [
                abs,
                cwd.join("./a"),
                cwd.join("../up"),
                home.join("src"),
                cwd.join("./a")
            ]
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reads_hyperlink_text() {
        let term = term("a \x1b]8;;https://x.org\x1b\\one two\x1b]8;;\x1b\\ b");
        let point = GridPoint::new(Line(0), Column(4));
        let hyperlink = term.grid()[point].hyperlink().unwrap();
        assert_eq!(hyperlink_text(&term, point, &hyperlink), "one two");
    }

    #[test]
    fn hyperlink_range_stops_at_other_copies_of_the_link() {
        let link = "\x1b]8;id=1;https://x.org\x1b\\one\x1b]8;;\x1b\\";
        let term = term(&format!("{link} {link}"));
        let point = GridPoint::new(Line(0), Column(5));
        let hyperlink = term.grid()[point].hyperlink().unwrap();
        assert_eq!(
            hyperlink_range(&term, point, &hyperlink),
            GridPoint::new(Line(0), Column(4))..=GridPoint::new(Line(0), Column(6))
        );
    }

    #[test]
    fn hyperlink_range_follows_wrapped_lines() {
        let text = format!(
            "{}\x1b]8;;https://x.org\x1b\\one\x1b]8;;\x1b\\",
            " ".repeat(78)
        );
        let term = term(&text);
        let point = GridPoint::new(Line(1), Column(0));
        let hyperlink = term.grid()[point].hyperlink().unwrap();
        assert_eq!(
            hyperlink_range(&term, point, &hyperlink),
            GridPoint::new(Line(0), Column(78))..=GridPoint::new(Line(1), Column(0))
        );
    }

    #[test]
    fn flags_text_naming_another_host() {
        assert!(misleading("bank.com", "https://evil.com/login"));
        assert!(misleading("https://bank.com", "https://bank.com@evil.com"));
        assert!(misleading("https://bank.com/x", "ftp://evil.com"));
        assert!(!misleading("bank.com", "https://www.bank.com/login"));
        assert!(!misleading("https://Bank.com", "https://bank.com:8080/"));
        assert!(!misleading("Click here", "https://evil.com"));
        assert!(!misleading("notes.txt", "file://host/home/notes.txt"));
    }
}
