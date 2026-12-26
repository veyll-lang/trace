use ratatui::style::Color;

/// Terminal color profile for `trace-tui`, aligned with `assets/veyll-tokens.css`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
    NoColor,
}

/// Resolved Ratatui color palette for a `ThemeMode`.
#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg_primary: Color,
    pub bg_secondary: Color,
    pub bg_surface: Color,
    pub border_hairline: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub accent: Color,
    pub success: Color,
    pub cyan: Color,
    pub error: Color,
}

impl ThemeMode {
    pub fn default_from_env() -> Self {
        if std::env::var_os("NO_COLOR").is_some() {
            ThemeMode::NoColor
        } else {
            ThemeMode::Dark
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
            ThemeMode::NoColor => ThemeMode::NoColor,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
            ThemeMode::NoColor => "no-color",
        }
    }

    pub fn palette(self) -> ThemePalette {
        match self {
            ThemeMode::Dark => ThemePalette {
                bg_primary: Color::Rgb(10, 12, 16),
                bg_secondary: Color::Rgb(15, 18, 25),
                bg_surface: Color::Rgb(21, 25, 35),
                border_hairline: Color::Rgb(35, 42, 59),
                text_primary: Color::Rgb(241, 243, 247),
                text_secondary: Color::Rgb(155, 163, 181),
                accent: Color::Rgb(229, 169, 60),
                success: Color::Rgb(52, 211, 153),
                cyan: Color::Rgb(44, 199, 208),
                error: Color::Rgb(244, 91, 105),
            },
            ThemeMode::Light => ThemePalette {
                bg_primary: Color::Rgb(248, 249, 251),
                bg_secondary: Color::Rgb(240, 242, 246),
                bg_surface: Color::Rgb(255, 255, 255),
                border_hairline: Color::Rgb(216, 221, 232),
                text_primary: Color::Rgb(14, 17, 23),
                text_secondary: Color::Rgb(74, 82, 100),
                accent: Color::Rgb(181, 120, 18),
                success: Color::Rgb(15, 138, 95),
                cyan: Color::Rgb(13, 138, 148),
                error: Color::Rgb(204, 41, 54),
            },
            ThemeMode::NoColor => ThemePalette {
                bg_primary: Color::Reset,
                bg_secondary: Color::Reset,
                bg_surface: Color::Reset,
                border_hairline: Color::Reset,
                text_primary: Color::Reset,
                text_secondary: Color::Reset,
                accent: Color::Reset,
                success: Color::Reset,
                cyan: Color::Reset,
                error: Color::Reset,
            },
        }
    }
}
