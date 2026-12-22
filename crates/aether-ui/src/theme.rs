use iced::widget::{button, container, slider};
use iced::{Background, Border, Color, Shadow, Vector};

/// Liquid Glass visual design tokens (dark refractive glass + adaptive accent).
#[derive(Debug, Clone, Copy)]
pub struct LiquidGlassPalette {
    pub backdrop_tint: Color,
    pub surface_tint: Color,
    pub surface_hover: Color,
    pub specular_highlight: Color,
    pub accent: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub warning_boost: Color,
    pub danger: Color,
}

impl Default for LiquidGlassPalette {
    fn default() -> Self {
        Self::from_ambient([0.35, 0.58, 0.96])
    }
}

impl LiquidGlassPalette {
    pub fn from_ambient(rgb: [f32; 3]) -> Self {
        Self {
            backdrop_tint: Color::from_rgba(0.04, 0.05, 0.07, 0.82),
            surface_tint: Color::from_rgba(0.08, 0.08, 0.11, 0.42),
            surface_hover: Color::from_rgba(1.0, 1.0, 1.0, 0.14),
            specular_highlight: Color::from_rgba(1.0, 1.0, 1.0, 0.19),
            accent: Color::from_rgb(rgb[0], rgb[1], rgb[2]),
            text_primary: Color::from_rgba(0.97, 0.98, 1.0, 0.96),
            text_secondary: Color::from_rgba(0.76, 0.80, 0.88, 0.78),
            warning_boost: Color::from_rgb(1.0, 0.56, 0.24),
            danger: Color::from_rgb(0.96, 0.32, 0.36),
        }
    }

    pub fn glass_panel_style(&self, radius: f32, opacity: f32) -> container::Style {
        let mut bg = self.surface_tint;
        bg.a *= opacity;
        let mut border = self.specular_highlight;
        border.a *= opacity;
        container::Style {
            text_color: Some(self.text_primary),
            background: Some(Background::Color(bg)),
            border: Border {
                color: border,
                width: 1.0,
                radius: radius.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.38 * opacity),
                offset: Vector::new(0.0, 10.0),
                blur_radius: 28.0,
            },
        }
    }

    pub fn toast_style(&self, is_error: bool) -> container::Style {
        let tint = if is_error {
            Color::from_rgba(0.32, 0.08, 0.10, 0.82)
        } else {
            Color::from_rgba(0.08, 0.10, 0.14, 0.82)
        };
        let border = if is_error {
            Color::from_rgba(1.0, 0.42, 0.45, 0.55)
        } else {
            self.specular_highlight
        };
        container::Style {
            text_color: Some(self.text_primary),
            background: Some(Background::Color(tint)),
            border: Border {
                color: border,
                width: 1.0,
                radius: 14.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.45),
                offset: Vector::new(0.0, 8.0),
                blur_radius: 24.0,
            },
        }
    }

    pub fn glass_button_style(
        &self,
        status: button::Status,
        active: bool,
    ) -> button::Style {
        let bg = match status {
            button::Status::Hovered => self.surface_hover,
            button::Status::Pressed => Color::from_rgba(1.0, 1.0, 1.0, 0.22),
            _ if active => Color::from_rgba(self.accent.r, self.accent.g, self.accent.b, 0.34),
            _ => Color::from_rgba(1.0, 1.0, 1.0, 0.07),
        };
        let border_col = if active {
            Color::from_rgba(self.accent.r, self.accent.g, self.accent.b, 0.72)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.15)
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: self.text_primary,
            border: Border {
                color: border_col,
                width: 1.0,
                radius: 10.0.into(),
            },
            shadow: Shadow::default(),
        }
    }

    pub fn accent_button_style(&self, status: button::Status) -> button::Style {
        let alpha = match status {
            button::Status::Hovered => 0.95,
            button::Status::Pressed => 0.72,
            _ => 0.84,
        };
        button::Style {
            background: Some(Background::Color(Color::from_rgba(
                self.accent.r,
                self.accent.g,
                self.accent.b,
                alpha,
            ))),
            text_color: Color::WHITE,
            border: Border {
                color: Color::from_rgba(1.0, 1.0, 1.0, 0.28),
                width: 1.0,
                radius: 12.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(self.accent.r, self.accent.g, self.accent.b, 0.35),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 14.0,
            },
        }
    }

    pub fn slider_style(&self, warning: bool) -> slider::Style {
        let fill = if warning {
            self.warning_boost
        } else {
            self.accent
        };
        slider::Style {
            rail: slider::Rail {
                backgrounds: (
                    Background::Color(fill),
                    Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.18)),
                ),
                width: 5.0,
                border: Border {
                    radius: 3.0.into(),
                    ..Default::default()
                },
            },
            handle: slider::Handle {
                shape: slider::HandleShape::Circle { radius: 7.0 },
                background: Background::Color(Color::WHITE),
                border_width: 1.5,
                border_color: fill,
            },
        }
    }
}
