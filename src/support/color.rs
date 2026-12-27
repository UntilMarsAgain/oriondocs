//! A hex color and the few values that go with it on a page.
//!
//! `theme_color` in `oriondocs.toml` fills the **entire top-bar background**, so
//! two things must be decided on the spot:
//!
//! - **Text on top of it**: light backgrounds get near-black, dark backgrounds
//!   get white. CSS has no reliable luminance function — waiting for the browser
//!   to compute it is too late, and it would also ask every browser a different
//!   question;
//! - **The dark-mode variant**: bright blocks glare on dark pages.
//!   `--orionml-accent` in dark mode is a light blue like `#6ea8ff` (it is a
//!   **foreground color** and looks wrong as a background), so in dark mode we
//!   uniformly mix it with black one step; mkdocs-material does the same thing
//!   for primary.
//!
//! Both are computed at **build time**, leaving only a few hex strings in the
//! output — no arithmetic anywhere in the page.

/// An sRGB color
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    r: u8,
    g: u8,
    b: u8,
}

/// White: the `#ffffff` of `--orionml-bg`
const WHITE: Color = Color {
    r: 0xff,
    g: 0xff,
    b: 0xff,
};

/// Near-black: the `#1a1c1f` of `--orionml-text`. Not pure black — pure black
/// on a colored background looks harsher than the body text black
const NEAR_BLACK: Color = Color {
    r: 0x1a,
    g: 0x1c,
    b: 0x1f,
};

/// How much the dark variant is mixed toward black. 0.78 is "one step darker":
/// the hue stays put, only the lightness drops
const DARKEN: f64 = 0.78;

/// WCAG's threshold for whether white or black text has higher contrast
/// (√(1.05×0.05) − 0.05 ≈ 0.179)
const BLACK_TEXT_BELOW: f64 = 0.179;

impl Color {
    /// Parse `#rgb` and `#rrggbb` (case-insensitive, surrounding whitespace
    /// ignored). Anything else is `None` — no names (`red`) or functions
    /// (`rgb(…)`): they can smuggle more than a color into a string, and this
    /// value goes into `<style>` and `<meta>`, so narrower is better
    pub fn parse(value: &str) -> Option<Self> {
        let hex = value.trim().strip_prefix('#')?;
        // Reject things like `#+ff` first: `from_str_radix` accepts signs, and
        // checking length alone would treat it as three digits
        if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let digits = u32::from_str_radix(hex, 16).ok()?;
        // `#rgb` duplicates each digit (`a` → `aa`)
        let doubled = |part: u32| (part * 0x11) as u8;
        Some(match hex.len() {
            3 => Color {
                r: doubled((digits >> 8) & 0xf),
                g: doubled((digits >> 4) & 0xf),
                b: doubled(digits & 0xf),
            },
            6 => Color {
                r: (digits >> 16) as u8,
                g: (digits >> 8) as u8,
                b: digits as u8,
            },
            _ => return None,
        })
    }

    /// `#rrggbb`, lowercase. Used for both CSS and `<meta name="theme-color">`
    pub fn css(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }

    /// The dark-page variant: the same color mixed with black one step
    pub fn darkened(&self) -> Self {
        let down = |channel: u8| (f64::from(channel) * DARKEN) as u8;
        Color {
            r: down(self.r),
            g: down(self.g),
            b: down(self.b),
        }
    }

    /// Text placed on this background: white or near-black. Decided by relative
    /// luminance — whichever has higher contrast
    pub fn on_color(&self) -> Self {
        if self.luminance() > BLACK_TEXT_BELOW {
            NEAR_BLACK
        } else {
            WHITE
        }
    }

    /// WCAG relative luminance: linearize each sRGB channel, then weight them by
    /// the three human-vision coefficients
    fn luminance(&self) -> f64 {
        fn linear(channel: u8) -> f64 {
            let c = f64::from(channel) / 255.0;
            if c <= 0.03928 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        }
        0.2126 * linear(self.r) + 0.7152 * linear(self.g) + 0.0722 * linear(self.b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only the two hex forms are accepted — this value goes into `<style>` and
    /// `<meta>`, and names or function syntax can smuggle in more than a color
    #[test]
    fn only_hex_colors_get_through() {
        assert_eq!(
            Color::parse("#2f6fd0").map(|c| c.css()),
            Some("#2f6fd0".into())
        );
        assert_eq!(
            Color::parse("#F0C").map(|c| c.css()),
            Some("#ff00cc".into())
        );
        assert_eq!(
            Color::parse("  #2F6FD0 ").map(|c| c.css()),
            Some("#2f6fd0".into())
        );
        for bad in [
            "red",
            "rgb(1,2,3)",
            "2f6fd0",
            "#12345",
            "#1234567",
            "#",
            "#fg0",
            "#+ff",
            "#12 34",
        ] {
            assert!(Color::parse(bad).is_none(), "\"{bad}\" should be rejected");
        }
    }

    /// Text on a background is picked by **luminance**: dark backgrounds get
    /// white, light backgrounds get near-black. White on a bright yellow
    /// background is unreadable, the flip side of "looks good in dark mode,
    /// turns into a blob in light mode"
    #[test]
    fn the_text_on_a_color_is_picked_by_luminance() {
        for dark in ["#123456", "#2f6fd0", "#000000"] {
            let color = Color::parse(dark).expect("valid hex color");
            assert_eq!(
                color.on_color().css(),
                "#ffffff",
                "should use white text on {dark}"
            );
        }
        for light in ["#ffd166", "#ffffff", "#e9f6ee"] {
            let color = Color::parse(light).expect("valid hex color");
            assert_eq!(
                color.on_color().css(),
                "#1a1c1f",
                "should use near-black text on {light}"
            );
        }
    }

    /// The dark variant is the same color mixed with black one step — not a hue
    /// shift, and not a blanket desaturation to gray
    #[test]
    fn the_dark_variant_is_the_same_color_a_shade_darker() {
        assert_eq!(
            Color::parse("#2f6fd0").expect("valid").darkened().css(),
            "#2456a2"
        );
        // Black cannot get darker and white darkens to gray — the two ends prove
        // that "mixing with black" does not invent color out of nowhere
        assert_eq!(
            Color::parse("#000000").expect("valid").darkened().css(),
            "#000000"
        );
        assert_eq!(
            Color::parse("#ffffff").expect("valid").darkened().css(),
            "#c6c6c6"
        );
    }
}
