use std::time::Duration;

use alacritty_terminal::grid::Indexed;
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::{Flags, Hyperlink};
use alacritty_terminal::term::search::Match;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use gpui_kit::*;

use super::Listener;
use super::palette::{Palette, bright, dim, resolve, stripe_color, to_hsla};
use crate::settings::Settings;

const LINE_HEIGHT: f32 = 1.3;
const SCROLLBAR_WIDTH: Pixels = px(4.);
/// Each flash fades in and out over this time, like Mutter's visual alert.
const BELL_FADE: f32 = 0.05;
/// About one frame at 60 Hz at full strength, so a frame that comes late still shows the peak.
const BELL_HOLD: f32 = 0.02;
/// Between the pulses of a double flash, so they read as two flashes and not one flicker.
const BELL_GAP: f32 = 0.15;
const BELL_ALPHA: f32 = 0.15;
const SCROLLBAR_MIN_HEIGHT: Pixels = px(16.);
struct BackgroundRect {
    line: usize,
    col: usize,
    cols: usize,
    color: Hsla,
}

/// A run of cells on one line, shaped and painted as a single text line.
struct TextChunk {
    line: usize,
    col: usize,
    text: String,
    runs: Vec<TextRun>,
}

pub(super) struct Frame {
    rects: Vec<BackgroundRect>,
    chunks: Vec<TextChunk>,
    /// Painted on odd screen rows; fixed to the screen, not to the text, so it never moves.
    stripes: Option<Hsla>,
    cursor: Option<(usize, usize, CursorShape, Hsla)>,
}

fn push_rect(rects: &mut Vec<BackgroundRect>, line: usize, col: usize, cols: usize, color: Hsla) {
    if let Some(last) = rects.last_mut()
        && last.line == line
        && last.col + last.cols == col
        && last.color == color
    {
        last.cols += cols;
        return;
    }
    rects.push(BackgroundRect {
        line,
        col,
        cols,
        color,
    });
}

fn push_char(
    chunk: &mut TextChunk,
    c: char,
    zerowidth: &[char],
    font: &Font,
    color: Hsla,
    underline: Option<UnderlineStyle>,
    strikethrough: Option<StrikethroughStyle>,
) {
    let len = c.len_utf8() + zerowidth.iter().map(|c| c.len_utf8()).sum::<usize>();
    chunk.text.push(c);
    chunk.text.extend(zerowidth);
    if let Some(last) = chunk.runs.last_mut()
        && last.font == *font
        && last.color == color
        && last.underline == underline
        && last.strikethrough == strikethrough
    {
        last.len += len;
        return;
    }
    chunk.runs.push(TextRun {
        len,
        font: font.clone(),
        color,
        background_color: None,
        underline,
        strikethrough,
    });
}

/// Indexed by `font_variant`.
fn font_variants(base: &Font) -> [Font; 4] {
    [(false, false), (true, false), (false, true), (true, true)].map(|(bold, italic)| {
        let mut font = base.clone();
        if bold {
            font.weight = FontWeight::BOLD;
        }
        if italic {
            font.style = FontStyle::Italic;
        }
        font
    })
}

fn font_variant(flags: Flags) -> usize {
    usize::from(flags.contains(Flags::BOLD)) | usize::from(flags.contains(Flags::ITALIC)) << 1
}

/// When the last pulse of a run of `flashes` flashes starts, counted from the first.
pub(super) fn bell_last_pulse(flashes: u32) -> Duration {
    let cycle = 2. * BELL_FADE + BELL_HOLD + BELL_GAP;
    Duration::from_secs_f32(cycle * flashes.saturating_sub(1) as f32)
}

/// The strength of the bell overlay `elapsed` seconds into a run of `flashes` flashes, or `None`
/// once they are over. The ease-in curve matches Mutter's.
pub(super) fn bell_flash_alpha(elapsed: f32, flashes: u32) -> Option<f32> {
    let pulse = 2. * BELL_FADE + BELL_HOLD;
    let cycle = pulse + BELL_GAP;
    if elapsed >= pulse * flashes as f32 + BELL_GAP * flashes.saturating_sub(1) as f32 {
        return None;
    }
    let t = elapsed % cycle;
    let progress = if t < BELL_FADE {
        t / BELL_FADE
    } else if t < BELL_FADE + BELL_HOLD {
        1.
    } else if t < pulse {
        (pulse - t) / BELL_FADE
    } else {
        0.
    };
    Some(BELL_ALPHA * progress * progress)
}

pub(super) struct RenderOptions {
    pub(super) font: Font,
    pub(super) bright_bold: bool,
    pub(super) focused: bool,
    pub(super) cursor_on: bool,
    pub(super) background_override: Option<Rgb>,
    pub(super) opacity: f32,
    pub(super) zebra: bool,
    pub(super) palette: &'static Palette,
}

pub(super) fn build_frame(
    term: &Term<Listener>,
    hovered_link: Option<&Match>,
    hovered_hyperlink: Option<&Hyperlink>,
    options: &RenderOptions,
) -> Frame {
    let &RenderOptions {
        ref font,
        bright_bold,
        focused,
        cursor_on,
        background_override,
        opacity,
        zebra,
        palette,
    } = options;
    let content = term.renderable_content();
    let colors = content.colors;
    let offset = content.display_offset;
    let resolve_cell = |color: Color| match (color, background_override) {
        (Color::Named(NamedColor::Background), Some(background)) => background,
        _ => resolve(color, colors, palette),
    };
    let background = resolve_cell(Color::Named(NamedColor::Background));
    let cursor_color = to_hsla(resolve(Color::Named(NamedColor::Cursor), colors, palette));
    let cursor = content.cursor;
    let block_cursor = focused && cursor_on && cursor.shape == CursorShape::Block;
    let fonts = font_variants(font);

    let mut rects = Vec::new();
    let mut chunks: Vec<TextChunk> = Vec::new();
    let mut chunk_end = None;

    for indexed in content.display_iter {
        let Indexed { point, cell } = indexed;
        let line = (point.line.0 + offset as i32) as usize;
        let col = point.column.0;
        let flags = cell.flags;
        if flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }

        let fg = if bright_bold && flags.contains(Flags::BOLD) {
            bright(cell.fg)
        } else {
            cell.fg
        };
        let mut fg = resolve_cell(fg);
        let mut bg = resolve_cell(cell.bg);
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        if flags.contains(Flags::DIM) {
            fg = dim(fg, background);
        }
        let (mut fg, mut bg) = (to_hsla(fg), to_hsla(bg));
        let selected = content
            .selection
            .is_some_and(|s| s.contains_cell(&indexed, cursor.point, cursor.shape));
        if selected {
            bg = to_hsla(palette.selection());
        }
        if block_cursor && point == cursor.point {
            bg = cursor_color;
            fg = to_hsla(background);
        }

        let cols = if flags.contains(Flags::WIDE_CHAR) {
            2
        } else {
            1
        };
        if bg != to_hsla(background) {
            push_rect(&mut rects, line, col, cols, bg);
        }

        // Each chunk is shaped with a fixed per-glyph advance, so a chunk must
        // restart after a wide character to keep later cells on the grid.
        if chunk_end != Some((line, col)) {
            chunks.push(TextChunk {
                line,
                col,
                text: String::new(),
                runs: Vec::new(),
            });
        }
        chunk_end = Some((line, col + cols));
        if cols == 2 {
            chunk_end = None;
        }

        let (c, zerowidth) = if flags.contains(Flags::HIDDEN) {
            (' ', &[][..])
        } else {
            (cell.c, cell.zerowidth().unwrap_or_default())
        };
        let decoration_color = Some(fg);
        let underline_color = cell
            .underline_color()
            .map_or(fg, |color| to_hsla(resolve_cell(color)));
        // Links are underlined only on hover, so e.g. `ls --hyperlink` output does not turn
        // into a wall of underlines.
        let link = hovered_link.is_some_and(|link| link.contains(&point))
            || hovered_hyperlink.is_some_and(|hovered| cell.hyperlink().as_ref() == Some(hovered));
        let underline =
            (link || flags.intersects(Flags::ALL_UNDERLINES)).then_some(UnderlineStyle {
                thickness: px(1.),
                color: Some(underline_color),
                wavy: flags.contains(Flags::UNDERCURL),
            });
        let strikethrough = flags
            .contains(Flags::STRIKEOUT)
            .then_some(StrikethroughStyle {
                thickness: px(1.),
                color: decoration_color,
            });
        let chunk = chunks.last_mut().expect("a chunk was pushed above");
        let font = &fonts[font_variant(flags)];
        push_char(chunk, c, zerowidth, font, fg, underline, strikethrough);
    }

    let cursor_line = cursor.point.line.0 + offset as i32;
    let draw_cursor =
        cursor_on && cursor.shape != CursorShape::Hidden && !block_cursor && cursor_line >= 0;
    let cursor = draw_cursor.then_some((
        cursor_line as usize,
        cursor.point.column.0,
        cursor.shape,
        cursor_color,
    ));

    Frame {
        rects,
        chunks,
        stripes: zebra.then(|| to_hsla(stripe_color(background, palette.light)).alpha(opacity)),
        cursor,
    }
}

pub(super) fn paint_frame(
    frame: Frame,
    bounds: Bounds<Pixels>,
    cell: Size<Pixels>,
    font_size: Pixels,
    focused: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let cell_origin = |line: usize, col: usize| {
        point(
            bounds.origin.x + cell.width * col as f32,
            bounds.origin.y + cell.height * line as f32,
        )
    };

    if let Some(color) = frame.stripes {
        let rows = (bounds.size.height / cell.height).ceil() as usize;
        for row in (0..rows).filter(|row| row % 2 == 1) {
            let stripe_size = size(bounds.size.width, cell.height);
            window.paint_quad(fill(Bounds::new(cell_origin(row, 0), stripe_size), color));
        }
    }
    for rect in frame.rects {
        let rect_size = size(cell.width * rect.cols as f32, cell.height);
        window.paint_quad(fill(
            Bounds::new(cell_origin(rect.line, rect.col), rect_size),
            rect.color,
        ));
    }

    for chunk in frame.chunks {
        let line = window.text_system().shape_line(
            chunk.text.into(),
            font_size,
            &chunk.runs,
            Some(cell.width),
        );
        let origin = cell_origin(chunk.line, chunk.col);
        let _ = line.paint(origin, cell.height, TextAlign::Left, None, window, cx);
    }

    if let Some((line, col, shape, color)) = frame.cursor {
        let origin = cell_origin(line, col);
        let quad = match shape {
            CursorShape::Beam => fill(Bounds::new(origin, size(px(2.), cell.height)), color),
            CursorShape::Underline => {
                let origin = point(origin.x, origin.y + cell.height - px(2.));
                fill(Bounds::new(origin, size(cell.width, px(2.))), color)
            }
            _ if focused && shape == CursorShape::Block => return,
            _ => outline(Bounds::new(origin, cell), color, BorderStyle::Solid),
        };
        window.paint_quad(quad);
    }
}

/// The thumb sits at the top of `track` when scrolled to the oldest line and at the bottom when
/// showing the newest; nothing is drawn while the view is at the bottom.
pub(super) fn scrollbar_thumb(
    track: Bounds<Pixels>,
    display_offset: usize,
    history: usize,
    screen_lines: usize,
) -> Option<Bounds<Pixels>> {
    if display_offset == 0 || history == 0 {
        return None;
    }
    let visible = screen_lines as f32 / (history + screen_lines) as f32;
    let height = (track.size.height * visible)
        .max(SCROLLBAR_MIN_HEIGHT)
        .min(track.size.height);
    let top = (track.size.height - height) * ((history - display_offset) as f32 / history as f32);
    Some(Bounds::new(
        point(track.right() - SCROLLBAR_WIDTH, track.top() + top),
        size(SCROLLBAR_WIDTH, height),
    ))
}

pub fn cell_size(text_system: &TextSystem, settings: &Settings) -> Size<Pixels> {
    let font_size = px(settings.font.size);
    let font_id = text_system.resolve_font(&font(settings.font.family.clone()));
    let cell_width = text_system
        .advance(font_id, font_size, 'm')
        .map(|advance| advance.width)
        .unwrap_or(font_size * 0.6);
    size(cell_width, (font_size * LINE_HEIGHT).round())
}

/// Shrinks `bounds` to whole cells and centers them, so the leftover space is
/// split evenly around the grid instead of ending up below and right of it.
pub(super) fn center_grid(bounds: Bounds<Pixels>, cell: Size<Pixels>) -> Bounds<Pixels> {
    let columns = (bounds.size.width / cell.width).floor().max(2.);
    let rows = (bounds.size.height / cell.height).floor().max(1.);
    let extra = size(
        (bounds.size.width - cell.width * columns).max(px(0.)),
        (bounds.size.height - cell.height * rows).max(px(0.)),
    );
    Bounds::new(
        point(
            bounds.origin.x + extra.width / 2.,
            bounds.origin.y + extra.height / 2.,
        ),
        size(
            bounds.size.width - extra.width,
            bounds.size.height - extra.height,
        ),
    )
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::index::{Column, Line, Point as GridPoint};
    use alacritty_terminal::term::search::RegexSearch;
    use alacritty_terminal::term::test::TermSize;
    use alacritty_terminal::term::{Config, Term};
    use alacritty_terminal::vte::ansi::Processor;

    use super::super::links::{URL_PATTERN, visible_urls};
    use super::super::palette::ColorTheme;
    use super::{
        BELL_ALPHA, Bounds, Duration, Listener, RenderOptions, Rgb, bell_flash_alpha,
        bell_last_pulse, build_frame, center_grid, font, point, px, scrollbar_thumb, size, to_hsla,
    };

    fn plain_options() -> RenderOptions {
        RenderOptions {
            font: font("monospace"),
            bright_bold: false,
            focused: false,
            cursor_on: false,
            background_override: None,
            opacity: 1.,
            zebra: false,
            palette: ColorTheme::default().palette(),
        }
    }

    #[test]
    fn bell_flash_fades_in_and_out() {
        let alpha = |ms: f32, flashes| bell_flash_alpha(ms / 1000., flashes);
        let close = |a: Option<f32>, b: f32| (a.unwrap() - b).abs() < 1e-6;
        assert_eq!(alpha(0., 1), Some(0.));
        assert!(close(alpha(25., 1), BELL_ALPHA / 4.));
        assert!(close(alpha(50., 1), BELL_ALPHA));
        assert!(close(alpha(66., 1), BELL_ALPHA));
        assert!(close(alpha(95., 1), BELL_ALPHA / 4.));
        assert_eq!(alpha(121., 1), None);
        assert_eq!(alpha(200., 2), Some(0.));
        assert!(close(alpha(330., 2), BELL_ALPHA));
        assert_eq!(alpha(391., 2), None);
        assert_eq!(bell_last_pulse(1), Duration::ZERO);
        assert_eq!(bell_last_pulse(2).as_millis(), 270);
    }

    #[test]
    fn keeps_combining_characters() {
        let mut term = Term::new(
            Config::default(),
            &TermSize::new(80, 5),
            Listener(futures::channel::mpsc::unbounded().0),
        );
        let text = "e\u{301}x \u{2764}\u{fe0f} \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}!";
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
            .advance(&mut term, text.as_bytes());
        let frame = build_frame(&term, None, None, &plain_options());
        let text: String = frame
            .chunks
            .iter()
            .map(|chunk| chunk.text.as_str())
            .collect();
        assert!(text.starts_with(
            "e\u{301}x \u{2764}\u{fe0f} \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}!"
        ));
        for chunk in &frame.chunks {
            let len: usize = chunk.runs.iter().map(|run| run.len).sum();
            assert_eq!(len, chunk.text.len());
        }
    }

    #[test]
    fn underlines_only_the_hovered_link() {
        let mut term = Term::new(
            Config::default(),
            &TermSize::new(80, 5),
            Listener(futures::channel::mpsc::unbounded().0),
        );
        let text = concat!(
            "a \x1b]8;;https://x.org\x1b\\one\x1b]8;;\x1b\\ ",
            "\x1b]8;;file:///y\x1b\\two\x1b]8;;\x1b\\ https://z.org",
        );
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
            .advance(&mut term, text.as_bytes());
        let hovered = term.grid()[GridPoint::new(Line(0), Column(3))].hyperlink();
        assert_eq!(
            hovered.as_ref().map(|link| link.uri()),
            Some("https://x.org")
        );
        let mut regex = RegexSearch::new(URL_PATTERN).expect("URL pattern is valid");
        let regex_link = visible_urls(&term, &mut regex).pop().map(|link| link.range);
        let underlined = |hovered_link, hovered_hyperlink| {
            let frame = build_frame(&term, hovered_link, hovered_hyperlink, &plain_options());
            let chunk = frame.chunks.first().expect("text on the first row");
            let mut start = 0;
            let mut underlined = String::new();
            for run in &chunk.runs {
                if run.underline.is_some() {
                    underlined.push_str(&chunk.text[start..start + run.len]);
                }
                start += run.len;
            }
            underlined
        };
        assert_eq!(underlined(None, None), "");
        assert_eq!(underlined(None, hovered.as_ref()), "one");
        assert_eq!(underlined(regex_link.as_ref(), None), "https://z.org");
    }

    #[test]
    fn underline_takes_its_own_color() {
        let mut term = Term::new(
            Config::default(),
            &TermSize::new(80, 5),
            Listener(futures::channel::mpsc::unbounded().0),
        );
        Processor::<alacritty_terminal::vte::ansi::StdSyncHandler>::new()
            .advance(&mut term, b"\x1b[4;58;2;255;0;0mred\x1b[59mtext\x1b[0m");
        let frame = build_frame(&term, None, None, &plain_options());
        let runs = &frame.chunks.first().expect("text on the first row").runs;
        let colors: Vec<_> = runs
            .iter()
            .map(|run| (run.len, run.underline.and_then(|underline| underline.color)))
            .collect();
        let red = to_hsla(Rgb { r: 255, g: 0, b: 0 });
        assert_eq!(colors[0], (3, Some(red)));
        assert_eq!(colors[1], (4, Some(runs[1].color)));
    }

    #[test]
    fn scrollbar_thumb_follows_display_offset() {
        let track = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(100.)));
        assert_eq!(scrollbar_thumb(track, 0, 75, 25), None);
        let top = scrollbar_thumb(track, 75, 75, 25).expect("scrolled to the top");
        assert_eq!(
            top,
            Bounds::new(point(px(96.), px(0.)), size(px(4.), px(25.)))
        );
        let middle = scrollbar_thumb(track, 25, 75, 25).expect("scrolled up");
        assert_eq!(middle.origin.y, px(50.));
        let tiny = scrollbar_thumb(track, 1, 100_000, 25).expect("scrolled up");
        assert_eq!(tiny.size.height, px(16.));
    }

    #[test]
    fn center_grid_splits_leftover_space_evenly() {
        let cell = size(px(10.), px(20.));
        let grid = center_grid(
            Bounds::new(point(px(5.), px(5.)), size(px(105.), px(50.))),
            cell,
        );
        assert_eq!(grid.origin, point(px(7.5), px(10.)));
        assert_eq!(grid.size, size(px(100.), px(40.)));
        let exact = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(40.)));
        assert_eq!(center_grid(exact, cell), exact);
    }

    #[test]
    fn center_grid_keeps_at_least_two_columns_and_one_row() {
        let cell = size(px(10.), px(20.));
        let grid = center_grid(
            Bounds::new(point(px(0.), px(0.)), size(px(5.), px(5.))),
            cell,
        );
        assert_eq!(grid.origin, point(px(0.), px(0.)));
        assert_eq!(grid.size, size(px(5.), px(5.)));
    }
}
