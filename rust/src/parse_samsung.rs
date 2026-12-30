//! Samsung Health personal-data export: exercise GPS JSON + type CSV.

use std::collections::HashMap;
use std::io::Read;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
struct LocationPoint {
    latitude: Option<f64>,
    longitude: Option<f64>,
    start_time: Option<i64>,
}

pub fn is_exercise_csv_name(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    base.starts_with("com.samsung.shealth.exercise.")
        && base.ends_with(".csv")
        && !base.contains(".exercise.weather.")
        && !base.contains(".exercise.photo.")
}

pub fn is_location_json_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    if lower.contains("__macosx") {
        return false;
    }
    lower.ends_with(".com.samsung.health.exercise.location_data.json")
        || (lower.ends_with(".location_data.json")
            && !lower.ends_with("location_data_internal.json")
            && (lower.contains("samsung.health.exercise") || lower.contains("shealth.exercise")))
}

pub fn exercise_uuid_from_name(name: &str) -> Option<&str> {
    let base = name.rsplit('/').next().unwrap_or(name);
    let uuid = base.split('.').next()?.trim();
    if uuid.is_empty() {
        None
    } else {
        Some(uuid)
    }
}

pub fn samsung_activity(exercise_type: &str) -> String {
    match exercise_type.trim().to_ascii_lowercase().as_str() {
        "1001" | "walking" | "walk" => "Walk".into(),
        "1002" | "running" | "run" => "Run".into(),
        "11007" | "11008" | "cycling" | "biking" | "ride" => "Ride".into(),
        "13001" | "hiking" | "hike" => "Hike".into(),
        "14001" | "swimming" | "swim" => "Swim".into(),
        "16005" | "alpine skiing" | "alpineski" => "Alpine Ski".into(),
        "7003" | "elliptical" => "Elliptical".into(),
        "" => "Unknown".into(),
        other => other.to_string(),
    }
}

fn valid_coord(lat: f64, lon: f64) -> bool {
    lat.is_finite()
        && lon.is_finite()
        && (-90.0..=90.0).contains(&lat)
        && (-180.0..=180.0).contains(&lon)
}

/// Parse a Samsung `location_data.json` array into ordered `[lat, lon]` points.
pub fn parse_location_json(data: &[u8]) -> Vec<[f64; 2]> {
    let Ok(mut points) = serde_json::from_slice::<Vec<LocationPoint>>(data) else {
        return Vec::new();
    };
    if points.iter().all(|p| p.start_time.is_some()) {
        points.sort_by_key(|p| p.start_time.unwrap_or(0));
    }
    let mut out = Vec::with_capacity(points.len());
    for point in points {
        let (Some(lat), Some(lon)) = (point.latitude, point.longitude) else {
            continue;
        };
        if valid_coord(lat, lon) {
            out.push([lat, lon]);
        }
    }
    out
}

/// Read Samsung exercise CSV rows into uuid → activity name.
///
/// Personal-data exports start with a metadata line such as
/// `com.samsung.shealth.exercise,7014003,17`, then a header row.
pub fn read_exercise_csv(mut reader: impl Read, activities: &mut HashMap<String, String>) {
    let mut buf = String::new();
    if reader.read_to_string(&mut buf).is_err() {
        return;
    }
    let text = buf.strip_prefix('\u{feff}').unwrap_or(&buf);
    let body = match text.split_once('\n') {
        Some((first, rest))
            if first
                .trim()
                .to_ascii_lowercase()
                .starts_with("com.samsung.shealth.exercise") =>
        {
            rest
        }
        _ => text,
    };
    let mut csv = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(body.as_bytes());
    let Ok(headers) = csv.headers() else { return };
    let column = |key: &str| headers.iter().position(|h| h.trim() == key);
    let uuid_col = column("com.samsung.health.exercise.datauuid");
    let type_col =
        column("com.samsung.health.exercise.exercise_type").or_else(|| column("exercise_type"));
    let loc_col = column("com.samsung.health.exercise.location_data");
    let (Some(uuid_col), Some(type_col)) = (uuid_col, type_col) else {
        return;
    };
    for row in csv.records().flatten() {
        let Some(kind) = row.get(type_col).map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let activity = samsung_activity(kind);
        if let Some(uuid) = row.get(uuid_col).map(str::trim).filter(|s| !s.is_empty()) {
            activities.insert(uuid.to_string(), activity.clone());
        }
        if let Some(loc) = loc_col
            .and_then(|i| row.get(i))
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            activities.insert(loc.to_string(), activity.clone());
            if let Some(uuid) = exercise_uuid_from_name(loc) {
                activities.insert(uuid.to_string(), activity);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_location_points_and_skips_invalid() {
        let json = br#"[
            {"start_time": 2, "latitude": 40.1, "longitude": -74.1, "altitude": 10.0, "version": 2},
            {"start_time": 1, "latitude": 40.0, "longitude": -74.0},
            {"start_time": 3, "latitude": 999.0, "longitude": -74.2},
            {"start_time": 4, "longitude": -74.3}
        ]"#;
        let points = parse_location_json(json);
        assert_eq!(points, vec![[40.0, -74.0], [40.1, -74.1]]);
    }

    #[test]
    fn maps_samsung_exercise_types() {
        assert_eq!(samsung_activity("1001"), "Walk");
        assert_eq!(samsung_activity("1002"), "Run");
        assert_eq!(samsung_activity("11007"), "Ride");
        assert_eq!(samsung_activity("13001"), "Hike");
        assert_eq!(samsung_activity("99999"), "99999");
    }

    #[test]
    fn reads_samsung_csv_after_metadata_line() {
        let csv = "\
com.samsung.shealth.exercise,7014003,17
com.samsung.health.exercise.datauuid,com.samsung.health.exercise.exercise_type,com.samsung.health.exercise.location_data
aaa-111,1002,aaa-111.com.samsung.health.exercise.location_data.json
bbb-222,1001,
";
        let mut activities = HashMap::new();
        read_exercise_csv(csv.as_bytes(), &mut activities);
        assert_eq!(activities["aaa-111"], "Run");
        assert_eq!(activities["bbb-222"], "Walk");
        assert_eq!(
            activities["aaa-111.com.samsung.health.exercise.location_data.json"],
            "Run"
        );
    }

    #[test]
    fn recognizes_location_json_names() {
        assert!(is_location_json_name(
            "export/jsons/com.samsung.shealth.exercise/a/abc.com.samsung.health.exercise.location_data.json"
        ));
        assert!(!is_location_json_name(
            "export/jsons/com.samsung.shealth.exercise/a/abc.location_data_internal.json"
        ));
        assert!(is_exercise_csv_name(
            "samsunghealth_jack/com.samsung.shealth.exercise.20261230131852.csv"
        ));
        assert!(!is_exercise_csv_name(
            "samsunghealth_jack/com.samsung.shealth.exercise.weather.20261230131852.csv"
        ));
    }
}
