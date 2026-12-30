//! Minimal GPX parser: ordered track/route polylines as (lat, lon) degrees.

fn attr_f64(tag: &str, key: &str) -> Option<f64> {
    let bytes = tag.as_bytes();
    let key_b = key.as_bytes();
    let mut i = 0;
    while i + key_b.len() < bytes.len() {
        if &bytes[i..i + key_b.len()] == key_b {
            let mut j = i + key_b.len();
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j >= bytes.len() || bytes[j] != b'=' {
                i += 1;
                continue;
            }
            j += 1;
            while j < bytes.len() && bytes[j] == b' ' {
                j += 1;
            }
            if j >= bytes.len() {
                return None;
            }
            let quote = bytes[j];
            if quote != b'"' && quote != b'\'' {
                i += 1;
                continue;
            }
            j += 1;
            let start = j;
            while j < bytes.len() && bytes[j] != quote {
                j += 1;
            }
            return tag.get(start..j)?.parse().ok();
        }
        i += 1;
    }
    None
}

fn point_from_start_tag(tag: &str) -> Option<[f64; 2]> {
    let lat = attr_f64(tag, "lat")?;
    let lon = attr_f64(tag, "lon")?;
    if lat.is_finite() && lon.is_finite() {
        Some([lat, lon])
    } else {
        None
    }
}

fn find_tag_name(xml: &str, from: usize) -> Option<(usize, usize, bool)> {
    let bytes = xml.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            let mut j = i + 1;
            if j < bytes.len() && (bytes[j] == b'?' || bytes[j] == b'!') {
                i += 1;
                continue;
            }
            let closing = j < bytes.len() && bytes[j] == b'/';
            if closing {
                j += 1;
            }
            let name_start = j;
            while j < bytes.len() && bytes[j] != b' ' && bytes[j] != b'>' && bytes[j] != b'/' {
                j += 1;
            }
            return Some((name_start, j, closing));
        }
        i += 1;
    }
    None
}

fn local_name(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

pub struct GpxTrack {
    pub points: Vec<[f64; 2]>,
    pub sport: String,
}

/// Parse GPX bytes into one polyline per track segment / route.
pub fn parse_gpx_bytes(bytes: &[u8]) -> Vec<GpxTrack> {
    let xml = String::from_utf8_lossy(bytes);
    parse_gpx_str(&xml)
}

pub fn parse_gpx_str(xml: &str) -> Vec<GpxTrack> {
    let mut tracks: Vec<GpxTrack> = Vec::new();
    let mut sport = String::new();
    let mut header = false;
    let mut current: Vec<[f64; 2]> = Vec::new();
    let bytes = xml.as_bytes();
    let mut i = 0;

    while let Some((name_start, name_end, closing)) = find_tag_name(xml, i) {
        let raw_name = &xml[name_start..name_end];
        let name = local_name(raw_name);
        let mut tag_end = name_end;
        while tag_end < bytes.len() && bytes[tag_end] != b'>' {
            tag_end += 1;
        }
        if tag_end >= bytes.len() {
            break;
        }
        let start_tag = &xml[name_start - 1..tag_end];

        if !closing && matches!(name, "trk" | "rte" | "route") {
            sport.clear();
            header = true;
        } else if !closing && header && name == "type" {
            sport = xml[tag_end + 1..]
                .split('<')
                .next()
                .unwrap_or_default()
                .trim()
                .to_owned();
        } else if matches!(name, "trkseg" | "trkpt" | "rtept" | "trk" | "rte" | "route") {
            header = false;
        }

        if !closing && (name.eq_ignore_ascii_case("trkpt") || name.eq_ignore_ascii_case("rtept")) {
            if let Some(pt) = point_from_start_tag(start_tag) {
                current.push(pt);
            }
        } else if closing
            && (name.eq_ignore_ascii_case("trkseg")
                || name.eq_ignore_ascii_case("trk")
                || name.eq_ignore_ascii_case("rte")
                || name.eq_ignore_ascii_case("route"))
        {
            if current.len() >= 2 {
                tracks.push(GpxTrack {
                    points: std::mem::take(&mut current),
                    sport: sport.clone(),
                });
            } else {
                current.clear();
            }
        }

        i = tag_end + 1;
    }

    if current.len() >= 2 {
        tracks.push(GpxTrack {
            points: current,
            sport,
        });
    }
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_track_segment() {
        let xml = r#"<?xml version="1.0"?>
<gpx>
  <trk>
    <trkseg>
      <trkpt lat="40.1" lon="-74.2"></trkpt>
      <trkpt lat="40.2" lon="-74.3"/>
    </trkseg>
  </trk>
</gpx>"#;
        let tracks = parse_gpx_str(xml);
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].points.len(), 2);
        assert!((tracks[0].points[0][0] - 40.1).abs() < 1e-9);
    }
}
