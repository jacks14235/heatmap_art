//! Color gradients ported from `gradient.py`.

use serde::Deserialize;

#[derive(Clone, Debug)]
pub struct Gradient {
    colors: Vec<[f64; 3]>,
    stops: Vec<f64>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ColorStop {
    pub t: f64,
    pub color: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum TaggedGradient {
    Preset { name: String },
    Custom { stops: Vec<ColorStop> },
}

/// Preset name string or `{ type: "preset" | "custom", ... }` from the UI.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum GradientSpec {
    Name(String),
    Tagged(TaggedGradient),
}

impl GradientSpec {
    pub fn to_gradient(&self) -> Result<Gradient, String> {
        match self {
            GradientSpec::Name(name) => Gradient::preset(name)
                .ok_or_else(|| format!("Unknown gradient '{name}'")),
            GradientSpec::Tagged(TaggedGradient::Preset { name }) => Gradient::preset(name)
                .ok_or_else(|| format!("Unknown gradient '{name}'")),
            GradientSpec::Tagged(TaggedGradient::Custom { stops }) => {
                let parsed = stops
                    .iter()
                    .map(|s| {
                        let rgb = parse_hex_color(&s.color)
                            .ok_or_else(|| format!("Invalid color '{}'", s.color))?;
                        Ok((s.t, rgb))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                Gradient::from_color_stops(parsed)
            }
        }
    }
}

pub fn parse_hex_color(s: &str) -> Option<[f64; 3]> {
    let h = s.trim().trim_start_matches('#');
    let full = if h.len() == 3 {
        let b = h.as_bytes();
        format!(
            "{0}{0}{1}{1}{2}{2}",
            b[0] as char, b[1] as char, b[2] as char
        )
    } else if h.len() == 6 {
        h.to_string()
    } else {
        return None;
    };
    let r = u8::from_str_radix(&full[0..2], 16).ok()?;
    let g = u8::from_str_radix(&full[2..4], 16).ok()?;
    let b = u8::from_str_radix(&full[4..6], 16).ok()?;
    Some([r as f64, g as f64, b as f64])
}

impl Gradient {
    pub fn new(colors: Vec<[f64; 3]>, mid_stops: Vec<f64>) -> Self {
        let mut stops = Vec::with_capacity(colors.len());
        stops.push(0.0);
        if mid_stops.is_empty() && colors.len() > 2 {
            for i in 1..colors.len() - 1 {
                stops.push(i as f64 / (colors.len() - 1) as f64);
            }
        } else {
            stops.extend(mid_stops);
        }
        stops.push(1.0);
        Self { colors, stops }
    }

    pub fn from_color_stops(mut stops: Vec<(f64, [f64; 3])>) -> Result<Self, String> {
        if stops.len() < 2 {
            return Err("Custom gradient needs at least two stops".into());
        }
        stops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let colors: Vec<[f64; 3]> = stops.iter().map(|s| s.1).collect();
        let positions: Vec<f64> = stops.iter().map(|s| s.0.clamp(0.0, 1.0)).collect();
        Ok(Self {
            colors,
            stops: positions,
        })
    }

    pub fn reversed(&self) -> Self {
        let colors: Vec<[f64; 3]> = self.colors.iter().copied().rev().collect();
        let mid: Vec<f64> = self
            .stops
            .iter()
            .rev()
            .skip(1)
            .take(self.stops.len().saturating_sub(2))
            .map(|s| 1.0 - s)
            .collect();
        Self::new(colors, mid)
    }

    pub fn with_endpoint(&self, t: f64, color: [f64; 3], at_end: bool) -> Self {
        let mut colors = self.colors.clone();
        let mut stops = self.stops.clone();
        if at_end {
            let insert_at = stops.len().saturating_sub(1);
            stops.insert(insert_at, t.clamp(0.0, 1.0));
            colors.push(color);
        } else {
            stops.insert(1, t.clamp(0.0, 1.0));
            colors.insert(0, color);
        }
        Self { colors, stops }
    }

    pub fn eval(&self, t: f64) -> [f64; 3] {
        let t = t.clamp(0.0, 1.0);
        if t <= 0.0 {
            return self.colors[0];
        }
        if t >= 1.0 {
            return *self.colors.last().unwrap_or(&[0.0, 0.0, 0.0]);
        }
        let mut i = 1;
        while i < self.stops.len() && self.stops[i] <= t {
            i += 1;
        }
        let i = i.min(self.stops.len() - 1).max(1);
        let start = self.stops[i - 1];
        let end = self.stops[i];
        let rat = if (end - start).abs() < 1e-12 {
            0.0
        } else {
            (t - start) / (end - start)
        };
        let a = self.colors[(i - 1).min(self.colors.len() - 1)];
        let b = self.colors[i.min(self.colors.len() - 1)];
        [
            (b[0] - a[0]) * rat + a[0],
            (b[1] - a[1]) * rat + a[1],
            (b[2] - a[2]) * rat + a[2],
        ]
    }

    pub fn eval_u8(&self, t: f64, weight: f64) -> [u8; 3] {
        let c = self.eval(t);
        let w = weight.clamp(0.0, 1.0);
        [
            (c[0] * w).round().clamp(0.0, 255.0) as u8,
            (c[1] * w).round().clamp(0.0, 255.0) as u8,
            (c[2] * w).round().clamp(0.0, 255.0) as u8,
        ]
    }

    pub fn preset(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "temp" => Some(Self::temp()),
            "heat" => Some(Self::heat()),
            "heat2" => Some(Self::heat2()),
            "cool" => Some(Self::cool()),
            "rainbow" => Some(Self::rainbow()),
            "rainbow_no_wrap" | "rainbownowrap" => Some(Self::rainbow_no_wrap()),
            _ => None,
        }
    }

    pub fn preset_names() -> &'static [&'static str] {
        &["temp", "heat", "heat2", "cool", "rainbow", "rainbow_no_wrap"]
    }

    pub fn heat() -> Self {
        Self::new(vec![[255.0, 0.0, 0.0], [255.0, 255.0, 0.0]], vec![])
    }

    pub fn heat2() -> Self {
        Self::new(
            vec![[255.0, 0.0, 0.0], [255.0, 127.0, 0.0], [255.0, 255.0, 0.0]],
            vec![0.66],
        )
    }

    pub fn cool() -> Self {
        Self::new(
            vec![[0.0, 0.0, 255.0], [0.0, 255.0, 255.0], [0.0, 255.0, 0.0]],
            vec![],
        )
    }

    pub fn temp() -> Self {
        Self::new(
            vec![
                [0.0, 255.0, 255.0],
                [0.0, 255.0, 0.0],
                [255.0, 255.0, 0.0],
                [255.0, 0.0, 0.0],
            ],
            vec![],
        )
    }

    pub fn rainbow() -> Self {
        Self::new(
            vec![
                [255.0, 0.0, 0.0],
                [255.0, 255.0, 0.0],
                [0.0, 255.0, 0.0],
                [0.0, 255.0, 255.0],
                [0.0, 0.0, 255.0],
                [255.0, 0.0, 255.0],
                [255.0, 0.0, 0.0],
            ],
            vec![],
        )
    }

    pub fn rainbow_no_wrap() -> Self {
        Self::new(
            vec![
                [255.0, 0.0, 0.0],
                [255.0, 255.0, 0.0],
                [0.0, 255.0, 0.0],
                [0.0, 255.0, 255.0],
                [0.0, 0.0, 255.0],
                [255.0, 0.0, 255.0],
            ],
            vec![],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_endpoints() {
        let g = Gradient::temp();
        let a = g.eval(0.0);
        let b = g.eval(1.0);
        assert!((a[2] - 255.0).abs() < 1.0);
        assert!((b[0] - 255.0).abs() < 1.0);
    }

    #[test]
    fn custom_stops_eval() {
        let g = Gradient::from_color_stops(vec![
            (0.0, [0.0, 0.0, 0.0]),
            (1.0, [255.0, 0.0, 0.0]),
        ])
        .unwrap();
        let mid = g.eval(0.5);
        assert!((mid[0] - 127.5).abs() < 1.0);
    }

    #[test]
    fn spec_parses_preset_and_custom() {
        let named: GradientSpec = serde_json::from_str(r#""temp""#).unwrap();
        assert!(named.to_gradient().is_ok());
        let custom: GradientSpec = serde_json::from_str(
            r##"{"type":"custom","stops":[{"t":0,"color":"#00ffff"},{"t":1,"color":"#ff0000"}]}"##,
        )
        .unwrap();
        let g = custom.to_gradient().unwrap();
        assert!((g.eval(0.0)[2] - 255.0).abs() < 1.0);
        assert!((g.eval(1.0)[0] - 255.0).abs() < 1.0);
    }
}
