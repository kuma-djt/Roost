//! The settings file: the whole of what a person chose. Whoever writes it, it passes [`parse`].

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use serde_json::{Value, json};

pub const RANGE_KM: std::ops::RangeInclusive<f64> = 1.0..=500.0;
pub const FADE_AFTER_S: std::ops::RangeInclusive<u64> = 10..=3600;

/// Which feeds to draw, by Pidgin's `source.system` name.
#[derive(Debug, Clone, PartialEq)]
pub enum Show {
    All,
    Feeds(Vec<String>),
}

/// The middle of the map. Range and bearing are measured from it.
#[derive(Debug, Clone, PartialEq)]
pub enum Center {
    /// The middle of the tracks being shown.
    Middle,
    /// Where this node is.
    At { lat_deg: f64, lon_deg: f64 },
    /// One track, by Pidgin's `entity_id`.
    Follow(String),
}

/// How far out the map reaches.
#[derive(Debug, Clone, PartialEq)]
pub enum Range {
    Fit,
    Km(f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub show: Show,
    pub center: Center,
    pub range: Range,
    pub fade_after_s: u64,
}

impl Default for Settings {
    /// Everything heard: what the questions start from.
    fn default() -> Settings {
        Settings { show: Show::All, center: Center::Middle, range: Range::Fit, fade_after_s: 120 }
    }
}

const KEYS: [&str; 5] = ["roost", "show", "center", "range_km", "fade_after_s"];

/// Check a settings file. Every problem is named, each with the key and what is allowed.
pub fn parse(bytes: &[u8]) -> Result<Settings, Vec<String>> {
    let value: Value = serde_json::from_slice(bytes).map_err(|e| vec![format!("not JSON: {e}")])?;
    let Value::Object(file) = value else { return Err(vec!["not a JSON object".into()]) };
    let mut problems: Vec<String> = file
        .keys()
        .filter(|k| !KEYS.contains(&k.as_str()))
        .map(|k| format!("{k}: not a setting; the settings are {}", KEYS.join(", ")))
        .collect();
    let mut get = |key: &str, allowed: &str, ok: bool| {
        if !file.contains_key(key) {
            problems.push(format!("{key}: missing; it must be {allowed}"));
        } else if !ok {
            problems.push(format!("{key}: must be {allowed}"));
        }
    };
    get("roost", "1", file.get("roost") == Some(&json!(1)));
    let show = file.get("show").and_then(show);
    get("show", "\"all\" or a list of feed names", show.is_some());
    let center = file.get("center").and_then(center);
    get(
        "center",
        "\"middle\", a position {\"lat_deg\": -90 to 90, \"lon_deg\": -180 to 180} or {\"follow\": a track's ID}",
        center.is_some(),
    );
    let range = file.get("range_km").and_then(range);
    get("range_km", &format!("\"fit\" or {} to {}", RANGE_KM.start(), RANGE_KM.end()), range.is_some());
    let fade = file.get("fade_after_s").and_then(Value::as_u64).filter(|s| FADE_AFTER_S.contains(s));
    get(
        "fade_after_s",
        &format!("a whole number from {} to {}", FADE_AFTER_S.start(), FADE_AFTER_S.end()),
        fade.is_some(),
    );
    match (show, center, range, fade) {
        (Some(show), Some(center), Some(range), Some(fade_after_s)) if problems.is_empty() => {
            Ok(Settings { show, center, range, fade_after_s })
        }
        _ => Err(problems),
    }
}

fn show(v: &Value) -> Option<Show> {
    if v == "all" {
        return Some(Show::All);
    }
    let feeds: Option<Vec<String>> =
        v.as_array()?.iter().map(|f| f.as_str().filter(|s| !s.is_empty()).map(String::from)).collect();
    feeds.filter(|f| !f.is_empty()).map(Show::Feeds)
}

fn center(v: &Value) -> Option<Center> {
    if v == "middle" {
        return Some(Center::Middle);
    }
    let o = v.as_object()?;
    if let Some(id) = o.get("follow").and_then(Value::as_str) {
        return (o.len() == 1 && !id.is_empty()).then(|| Center::Follow(id.into()));
    }
    let (lat_deg, lon_deg) = (o.get("lat_deg")?.as_f64()?, o.get("lon_deg")?.as_f64()?);
    (o.len() == 2 && lat_deg.abs() <= 90.0 && lon_deg.abs() <= 180.0).then_some(Center::At { lat_deg, lon_deg })
}

fn range(v: &Value) -> Option<Range> {
    if v == "fit" {
        return Some(Range::Fit);
    }
    v.as_f64().filter(|km| RANGE_KM.contains(km)).map(Range::Km)
}

impl Settings {
    pub fn to_json(&self) -> Value {
        json!({
            "roost": 1,
            "show": match &self.show {
                Show::All => json!("all"),
                Show::Feeds(feeds) => json!(feeds),
            },
            "center": match &self.center {
                Center::Middle => json!("middle"),
                Center::At { lat_deg, lon_deg } => json!({"lat_deg": lat_deg, "lon_deg": lon_deg}),
                Center::Follow(id) => json!({"follow": id}),
            },
            "range_km": match self.range {
                Range::Fit => json!("fit"),
                Range::Km(km) => json!(km),
            },
            "fade_after_s": self.fade_after_s,
        })
    }

    /// Write the file whole beside the old one, then swap it in, so a power cut leaves one or the other.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut new = path.as_os_str().to_owned();
        new.push(".new");
        let mut file = File::create(&new)?;
        writeln!(file, "{:#}", self.to_json())?;
        file.sync_all()?;
        fs::rename(&new, path)
    }
}
