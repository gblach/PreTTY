use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use gpui_kit::{Hsla, Rgba};

const ANSI: [u32; 16] = [
    0x1d1f21, 0xcc6666, 0xb5bd68, 0xf0c674, 0x81a2be, 0xb294bb, 0x8abeb7, 0xc5c8c6, 0x666666,
    0xd54e53, 0xb9ca4a, 0xe7c547, 0x7aa6da, 0xc397d8, 0x70c0b1, 0xeaeaea,
];
pub(super) const FOREGROUND: u32 = 0xc5c8c6;
pub const BACKGROUND: u32 = 0x1d1f21;
const CURSOR: u32 = 0xc5c8c6;
pub(super) const SELECTION: u32 = 0x373b41;
/// Marks a link whose text names another host than the one it goes to.
pub(super) const WARNING: u32 = 0xcc6666;
pub(super) const ROOT_BACKGROUND: u32 = 0x3d0c0c;
pub(super) const SSH_BACKGROUND: u32 = 0x0c1a3d;
pub(super) const CONTAINER_BACKGROUND: u32 = 0x093015;

pub(super) fn rgb_from_u32(value: u32) -> Rgb {
    Rgb {
        r: (value >> 16) as u8,
        g: (value >> 8) as u8,
        b: value as u8,
    }
}

pub(super) fn dim(color: Rgb) -> Rgb {
    let scale = |c: u8| (c as f32 * 0.66) as u8;
    Rgb {
        r: scale(color.r),
        g: scale(color.g),
        b: scale(color.b),
    }
}

/// Palette entry for an index of alacritty's color table: 16 ANSI colors, the
/// 6x6x6 cube, the grayscale ramp, then the named special colors from 256 on.
pub(super) fn default_rgb(index: usize) -> Rgb {
    let cube_level = |level: usize| {
        if level == 0 {
            0
        } else {
            (55 + level * 40) as u8
        }
    };
    match index {
        0..16 => rgb_from_u32(ANSI[index]),
        16..232 => {
            let i = index - 16;
            Rgb {
                r: cube_level(i / 36),
                g: cube_level(i / 6 % 6),
                b: cube_level(i % 6),
            }
        }
        232..256 => {
            let level = (8 + (index - 232) * 10) as u8;
            Rgb {
                r: level,
                g: level,
                b: level,
            }
        }
        i if i == NamedColor::Background as usize => rgb_from_u32(BACKGROUND),
        i if i == NamedColor::Cursor as usize => rgb_from_u32(CURSOR),
        i if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&i) => {
            dim(rgb_from_u32(ANSI[i - NamedColor::DimBlack as usize]))
        }
        i if i == NamedColor::DimForeground as usize => dim(rgb_from_u32(FOREGROUND)),
        i if i == NamedColor::BrightForeground as usize => {
            rgb_from_u32(ANSI[NamedColor::BrightWhite as usize])
        }
        _ => rgb_from_u32(FOREGROUND),
    }
}

pub(super) fn resolve(color: Color, colors: &Colors) -> Rgb {
    let index = match color {
        Color::Spec(rgb) => return rgb,
        Color::Named(name) => name as usize,
        Color::Indexed(index) => index as usize,
    };
    colors[index].unwrap_or_else(|| default_rgb(index))
}

pub(super) fn to_hsla(color: Rgb) -> Hsla {
    Rgba {
        r: color.r as f32 / 255.,
        g: color.g as f32 / 255.,
        b: color.b as f32 / 255.,
        a: 1.,
    }
    .into()
}

/// The bright variant of the 8 basic colors; other colors have none.
pub(super) fn bright(color: Color) -> Color {
    match color {
        Color::Named(name) => Color::Named(name.to_bright()),
        Color::Indexed(index @ 0..8) => Color::Indexed(index + 8),
        color => color,
    }
}

pub(super) fn stripe_color(color: Rgb) -> Rgb {
    let lift = |c: u8| c.saturating_add(5);
    Rgb {
        r: lift(color.r),
        g: lift(color.g),
        b: lift(color.b),
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, NamedColor, Rgb, bright, default_rgb};

    #[test]
    fn only_basic_colors_have_a_bright_variant() {
        assert_eq!(
            bright(Color::Named(NamedColor::Red)),
            Color::Named(NamedColor::BrightRed)
        );
        assert_eq!(bright(Color::Indexed(4)), Color::Indexed(12));
        assert_eq!(bright(Color::Indexed(12)), Color::Indexed(12));
        assert_eq!(bright(Color::Indexed(100)), Color::Indexed(100));
        let rgb = Color::Spec(Rgb { r: 1, g: 2, b: 3 });
        assert_eq!(bright(rgb), rgb);
    }

    #[test]
    fn palette_covers_cube_and_grayscale() {
        assert_eq!(default_rgb(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(
            default_rgb(231),
            Rgb {
                r: 255,
                g: 255,
                b: 255
            }
        );
        assert_eq!(default_rgb(232), Rgb { r: 8, g: 8, b: 8 });
        assert_eq!(
            default_rgb(255),
            Rgb {
                r: 238,
                g: 238,
                b: 238
            }
        );
    }
}
