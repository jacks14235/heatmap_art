//! Background color for rendered maps.
//!
//! Accepts `#rrggbb` / `#rgb` hex, plus the names `black` and `white`.
//! Heatmap coloring and canvas fill both go through this type.

use crate::gradient::{parse_hex_color, Gradient};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Background {
    rgb: [u8; 3],
}

impl Background {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "black" => Some(Self { rgb: [0, 0, 0] }),
            "white" => Some(Self { rgb: [255, 255, 255] }),
            other => {
                let c = parse_hex_color(other)?;
                Some(Self {
                    rgb: [c[0].round() as u8, c[1].round() as u8, c[2].round() as u8],
                })
            }
        }
    }

    pub fn fill_rgb(self) -> [u8; 3] {
        self.rgb
    }

    /// Colorize a 0–255 density field the way the heatmap notebook does.
    ///
    /// Black: fifth-root weighting so empty pixels collapse to black.
    /// White: reversed gradient, inverted density, empty pixels stay white.
    /// Other colors: composite the gradient over the fill.
    pub fn colorize_heatmap(self, density_u8: &[u8], gradient: &Gradient) -> Vec<u8> {
        match self.rgb {
            [0, 0, 0] => colorize_black(density_u8, gradient),
            [255, 255, 255] => colorize_white(density_u8, gradient),
            rgb => colorize_on(
                density_u8,
                gradient,
                [rgb[0] as f64, rgb[1] as f64, rgb[2] as f64],
            ),
        }
    }
}

fn colorize_black(data: &[u8], gradient: &Gradient) -> Vec<u8> {
    let mut out = vec![0u8; data.len() * 3];
    for (i, &v) in data.iter().enumerate() {
        let t = v as f64 / 255.0;
        let w = t.powf(0.2);
        let c = gradient.eval_u8(t, w);
        let o = i * 3;
        out[o] = c[0];
        out[o + 1] = c[1];
        out[o + 2] = c[2];
    }
    out
}

fn colorize_white(data: &[u8], gradient: &Gradient) -> Vec<u8> {
    let g = gradient.reversed().with_endpoint(0.999, [255.0, 255.0, 255.0], true);
    let mut out = vec![0u8; data.len() * 3];
    for (i, &v) in data.iter().enumerate() {
        let t = (255.0 - v as f64) / 255.0;
        let w = if (t - 1.0).abs() < 1e-12 {
            1.0
        } else {
            (1.0 - t).powf(0.2)
        };
        let c = g.eval_u8(t, w);
        let o = i * 3;
        out[o] = c[0];
        out[o + 1] = c[1];
        out[o + 2] = c[2];
    }
    out
}

fn colorize_on(data: &[u8], gradient: &Gradient, bg: [f64; 3]) -> Vec<u8> {
    let mut out = vec![0u8; data.len() * 3];
    for (i, &v) in data.iter().enumerate() {
        let t = v as f64 / 255.0;
        let w = t.powf(0.2);
        let c = gradient.eval(t);
        let o = i * 3;
        out[o] = (bg[0] * (1.0 - w) + c[0] * w).round().clamp(0.0, 255.0) as u8;
        out[o + 1] = (bg[1] * (1.0 - w) + c[1] * w).round().clamp(0.0, 255.0) as u8;
        out[o + 2] = (bg[2] * (1.0 - w) + c[2] * w).round().clamp(0.0, 255.0) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names_and_hex() {
        assert_eq!(Background::parse("black").unwrap().fill_rgb(), [0, 0, 0]);
        assert_eq!(Background::parse("#fff").unwrap().fill_rgb(), [255, 255, 255]);
        assert_eq!(Background::parse("#1a2b3c").unwrap().fill_rgb(), [26, 43, 60]);
    }
}
