/// RGBA color with components in normalized `[0.0, 1.0]` sRGB space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbaColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl RgbaColor {
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Parses `#RRGGBB` or `#RRGGBBAA` hex strings into an [`RgbaColor`].
    pub fn from_hex(hex: &str, alpha_override: Option<f32>) -> Option<Self> {
        let hex = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        if !hex.is_ascii() {
            return None;
        }
        match hex.len() {
            6 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f32 / 255.0;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f32 / 255.0;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f32 / 255.0;
                let a = alpha_override.unwrap_or(1.0).clamp(0.0, 1.0);
                Some(Self { r, g, b, a })
            }
            8 => {
                let r = u8::from_str_radix(&hex[0..2], 16).ok()? as f32 / 255.0;
                let g = u8::from_str_radix(&hex[2..4], 16).ok()? as f32 / 255.0;
                let b = u8::from_str_radix(&hex[4..6], 16).ok()? as f32 / 255.0;
                let parsed_a = u8::from_str_radix(&hex[6..8], 16).ok()? as f32 / 255.0;
                let a = alpha_override.unwrap_or(parsed_a).clamp(0.0, 1.0);
                Some(Self { r, g, b, a })
            }
            _ => None,
        }
    }

    /// Converts this sRGB color into the float array expected by Vulkan `ClearColorValue`.
    pub(crate) fn to_clear_float32(
        self,
        is_srgb_surface: bool,
        premultiply_alpha: bool,
    ) -> [f32; 4] {
        let a = self.a.clamp(0.0, 1.0);
        let (mut r, mut g, mut b) = (
            self.r.clamp(0.0, 1.0),
            self.g.clamp(0.0, 1.0),
            self.b.clamp(0.0, 1.0),
        );

        if premultiply_alpha {
            r *= a;
            g *= a;
            b *= a;
        }

        if is_srgb_surface {
            r = srgb_to_linear(r);
            g = srgb_to_linear(g);
            b = srgb_to_linear(b);
        }

        [r, g, b, a]
    }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
