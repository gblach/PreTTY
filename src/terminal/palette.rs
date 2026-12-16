use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use gpui_kit::{Hsla, Rgba};
use serde::{Deserialize, Serialize};

/// On light themes "white" and the bright colors are darker, not lighter, so text in them, and
/// bold text drawn bright, stays readable on the light background.
pub struct Palette {
    pub light: bool,
    pub ansi: [u32; 16],
    pub foreground: u32,
    pub background: u32,
    cursor: u32,
    selection: u32,
    root_background: u32,
    ssh_background: u32,
    container_background: u32,
}

const TOMORROW_NIGHT: Palette = Palette {
    light: false,
    ansi: [
        0x1d1f21, 0xcc6666, 0xb5bd68, 0xf0c674, 0x81a2be, 0xb294bb, 0x8abeb7, 0xc5c8c6, 0x666666,
        0xd54e53, 0xb9ca4a, 0xe7c547, 0x7aa6da, 0xc397d8, 0x70c0b1, 0xeaeaea,
    ],
    foreground: 0xc5c8c6,
    background: 0x1d1f21,
    cursor: 0xc5c8c6,
    selection: 0x373b41,
    root_background: 0x3d0c0c,
    ssh_background: 0x0c1a3d,
    container_background: 0x093015,
};

const ABYSS: Palette = Palette {
    light: false,
    ansi: [
        0x1a2533, 0xe0697a, 0x7cc79a, 0xe3c27a, 0x5f9fe8, 0xa98ae6, 0x52c4d1, 0xc3cfdc, 0x51627a,
        0xf2879a, 0x99deb4, 0xf2d698, 0x84baf5, 0xc4a9f2, 0x7dd9e3, 0xeef3f8,
    ],
    foreground: 0xc3cfdc,
    background: 0x0f1722,
    cursor: 0x5fd0e0,
    selection: 0x22334a,
    root_background: 0x3a0f1c,
    ssh_background: 0x0b2a55,
    container_background: 0x0a3226,
};

const MOSS: Palette = Palette {
    light: false,
    ansi: [
        0x252b26, 0xd27264, 0x9cc46a, 0xd8b65c, 0x7a9fb8, 0xb58aa8, 0x76b8a0, 0xc9d1c3, 0x5e6a5f,
        0xe68a7c, 0xb4da84, 0xead07a, 0x96b9d0, 0xcda4c1, 0x92d0b8, 0xeef2ea,
    ],
    foreground: 0xc9d1c3,
    background: 0x1b201c,
    cursor: 0xb5d36b,
    selection: 0x313a32,
    root_background: 0x3f1512,
    ssh_background: 0x13213d,
    container_background: 0x0b3d24,
};

const PAPER: Palette = Palette {
    light: true,
    ansi: [
        0x3b3530, 0xb2402f, 0x4f7a28, 0x9a6a00, 0x2f62a8, 0x9a3f86, 0x1f7a78, 0x6f665d, 0x8a8076,
        0x8f2f22, 0x3c5f1c, 0x7a5200, 0x224c86, 0x7a2f6a, 0x145e5c, 0x1f1a16,
    ],
    foreground: 0x3b3530,
    background: 0xf7f3ea,
    cursor: 0x3b3530,
    selection: 0xe2d9c6,
    root_background: 0xf8dcd7,
    ssh_background: 0xdbe6f6,
    container_background: 0xdcefd9,
};

const FROST: Palette = Palette {
    light: true,
    ansi: [
        0x2a3440, 0xc0392b, 0x2e8540, 0x9c7400, 0x2563b8, 0x8a44b0, 0x1a8090, 0x5f6b78, 0x7d8896,
        0x962a1f, 0x21662f, 0x785900, 0x1a4a8c, 0x6a3088, 0x11616e, 0x141b24,
    ],
    foreground: 0x2a3440,
    background: 0xeef2f6,
    cursor: 0x2f6fb5,
    selection: 0xcdd9e6,
    root_background: 0xf6d9dc,
    ssh_background: 0xd2e1f7,
    container_background: 0xd8eedb,
};

const SAGE: Palette = Palette {
    light: true,
    ansi: [
        0x2f3a30, 0xb0433a, 0x3f7a2e, 0x8f6c00, 0x2f6496, 0x8c4a8a, 0x1f7570, 0x637060, 0x84907f,
        0x8a3029, 0x2d5d20, 0x6e5200, 0x204b75, 0x6c356a, 0x135955, 0x18201a,
    ],
    foreground: 0x2f3a30,
    background: 0xf0f3ec,
    cursor: 0x4f7a3a,
    selection: 0xd5ddcc,
    root_background: 0xf5dad6,
    ssh_background: 0xd8e3f2,
    container_background: 0xcfe9c8,
};

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColorTheme {
    #[default]
    TomorrowNight,
    Abyss,
    Moss,
    Paper,
    Frost,
    Sage,
}

impl ColorTheme {
    pub const ALL: [Self; 6] = [
        Self::TomorrowNight,
        Self::Abyss,
        Self::Moss,
        Self::Paper,
        Self::Frost,
        Self::Sage,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::TomorrowNight => "Tomorrow Night",
            Self::Abyss => "Abyss",
            Self::Moss => "Moss",
            Self::Paper => "Paper",
            Self::Frost => "Frost",
            Self::Sage => "Sage",
        }
    }

    pub fn palette(self) -> &'static Palette {
        match self {
            Self::TomorrowNight => &TOMORROW_NIGHT,
            Self::Abyss => &ABYSS,
            Self::Moss => &MOSS,
            Self::Paper => &PAPER,
            Self::Frost => &FROST,
            Self::Sage => &SAGE,
        }
    }
}

impl Palette {
    pub(super) fn selection(&self) -> Rgb {
        rgb_from_u32(self.selection)
    }

    /// Marks a link whose text names another host than the one it goes to.
    pub(super) fn warning(&self) -> Rgb {
        rgb_from_u32(self.ansi[NamedColor::Red as usize])
    }

    pub(super) fn root_background(&self) -> Rgb {
        rgb_from_u32(self.root_background)
    }

    pub(super) fn ssh_background(&self) -> Rgb {
        rgb_from_u32(self.ssh_background)
    }

    pub(super) fn container_background(&self) -> Rgb {
        rgb_from_u32(self.container_background)
    }
}

pub(super) fn rgb_from_u32(value: u32) -> Rgb {
    Rgb {
        r: (value >> 16) as u8,
        g: (value >> 8) as u8,
        b: value as u8,
    }
}

/// Moves the color a third of the way to the background, so dim text is fainter on light themes
/// too, where darkening it would make it stand out more.
pub(super) fn dim(color: Rgb, background: Rgb) -> Rgb {
    let mix = |c: u8, b: u8| (c as f32 * 0.66 + b as f32 * 0.34) as u8;
    Rgb {
        r: mix(color.r, background.r),
        g: mix(color.g, background.g),
        b: mix(color.b, background.b),
    }
}

/// Palette entry for an index of alacritty's color table: 16 ANSI colors, the
/// 6x6x6 cube, the grayscale ramp, then the named special colors from 256 on.
pub(super) fn default_rgb(palette: &Palette, index: usize) -> Rgb {
    let cube_level = |level: usize| {
        if level == 0 {
            0
        } else {
            (55 + level * 40) as u8
        }
    };
    let foreground = rgb_from_u32(palette.foreground);
    let background = rgb_from_u32(palette.background);
    match index {
        0..16 => rgb_from_u32(palette.ansi[index]),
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
        i if i == NamedColor::Background as usize => background,
        i if i == NamedColor::Cursor as usize => rgb_from_u32(palette.cursor),
        i if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&i) => dim(
            rgb_from_u32(palette.ansi[i - NamedColor::DimBlack as usize]),
            background,
        ),
        i if i == NamedColor::DimForeground as usize => dim(foreground, background),
        i if i == NamedColor::BrightForeground as usize => {
            rgb_from_u32(palette.ansi[NamedColor::BrightWhite as usize])
        }
        _ => foreground,
    }
}

pub(super) fn resolve(color: Color, colors: &Colors, palette: &Palette) -> Rgb {
    let index = match color {
        Color::Spec(rgb) => return rgb,
        Color::Named(name) => name as usize,
        Color::Indexed(index) => index as usize,
    };
    colors[index].unwrap_or_else(|| default_rgb(palette, index))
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

pub(super) fn stripe_color(color: Rgb, light: bool) -> Rgb {
    let shift = |c: u8| {
        if light {
            c.saturating_sub(8)
        } else {
            c.saturating_add(5)
        }
    };
    Rgb {
        r: shift(color.r),
        g: shift(color.g),
        b: shift(color.b),
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, ColorTheme, NamedColor, Rgb, bright, default_rgb};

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
        let default_rgb = |index| default_rgb(ColorTheme::default().palette(), index);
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
