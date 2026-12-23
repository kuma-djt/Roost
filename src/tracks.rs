//! The latest of every track, and what one settings file shows of it.

use std::collections::{BTreeMap, BTreeSet};

use pidgin_core::{Envelope, Tri};
use serde::Serialize;

use crate::read::Heard;
use crate::settings::{Center, Range, Settings, Show};

/// Mean Earth radius (IUGG). ui/map.js draws with the same one.
const EARTH_KM: f64 = 6371.0088;

/// A value as the screen must tell it: Pidgin's three states, and "sent, but held back from this node".
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reading<T> {
    Known(T),
    Unknown,
    Absent,
    Withheld,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Height {
    pub value_m: f64,
    /// `HAE`, `MSL` or `AGL`; none when the source does not know.
    pub reference: Option<String>,
}

/// A position and what came with it, all from one record.
#[derive(Debug, Clone)]
struct Fix {
    at_ms: u64,
    at: Point,
    height: Reading<Height>,
    course_deg: Option<f64>,
    speed_mps: Option<f64>,
}

#[derive(Debug, Clone)]
struct Track {
    feed: String,
    name: Option<String>,
    native_id: String,
    fix: Option<Fix>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rejected {
    pub feed: String,
    pub code: String,
    /// The latest one's detail.
    pub detail: String,
    pub count: u64,
}

#[derive(Debug, Default)]
pub struct Tracks {
    by_id: BTreeMap<String, Track>,
    feed_heard_ms: BTreeMap<String, u64>,
    rejected: BTreeMap<(String, String), Rejected>,
    /// IDs Pidgin calls something other than a track or a platform (a message, a sensor).
    not_tracks: BTreeSet<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Point {
    pub lat_deg: f64,
    pub lon_deg: f64,
}

#[derive(Debug, Serialize)]
pub struct Shown {
    pub id: String,
    /// None when the source gave none; `native_id` is then all there is to call it.
    pub name: Option<String>,
    pub native_id: String,
    pub feed: String,
    /// Seconds since a record with a position. A later record without one does not refresh it.
    pub age_s: u64,
    pub quiet: bool,
    /// None only while the map has no middle.
    pub range_km: Option<f64>,
    pub bearing_deg: Option<f64>,
    pub inside: bool,
    pub height: Reading<Height>,
    /// Only a course from true north; the map has no magnetic correction.
    pub course_deg: Option<f64>,
    pub speed_mps: Option<f64>,
}

#[derive(Debug, Serialize)]
pub struct Feed {
    pub feed: String,
    /// Tracks with a position.
    pub tracks: usize,
    pub hearing: bool,
}

#[derive(Debug, Serialize)]
pub struct View {
    /// None when nothing gives the map a middle yet.
    pub center: Option<Point>,
    pub radius_km: f64,
    /// Nearest first.
    pub tracks: Vec<Shown>,
    /// Every feed heard, and every feed the settings ask for.
    pub feeds: Vec<Feed>,
    pub no_position: usize,
    pub not_tracks: usize,
    pub rejected: Vec<Rejected>,
}

impl Tracks {
    pub fn hear(&mut self, at_ms: u64, heard: &Heard) {
        match heard {
            Heard::Record(envelope) => self.record(at_ms, envelope),
            Heard::Rejected { feed, code, detail } => {
                let r = self.rejected.entry((feed.clone(), code.clone())).or_insert_with(|| Rejected {
                    feed: feed.clone(),
                    code: code.clone(),
                    detail: String::new(),
                    count: 0,
                });
                r.count += 1;
                r.detail.clone_from(detail);
            }
        }
    }

    fn record(&mut self, at_ms: u64, e: &Envelope) {
        self.feed_heard_ms.insert(e.source.system.clone(), at_ms);
        let id = &e.identity.entity_id;
        if !matches!(e.identity.kind.as_str(), "track" | "platform") {
            self.not_tracks.insert(id.clone());
            return;
        }
        let track = self.by_id.entry(id.clone()).or_insert_with(|| Track {
            feed: e.source.system.clone(),
            name: None,
            native_id: e.identity.crosswalk[0].native_id.clone(),
            fix: None,
        });
        // The name may come in a record of its own (AIS sends it apart from the position).
        track.name = name(e).or(track.name.take());
        if let Some(fix) = fix(at_ms, e) {
            track.feed.clone_from(&e.source.system);
            track.fix = Some(fix);
        }
    }

    /// What `settings` shows at `now_ms`. Nothing more is coming from the feeds in `stopped`, so
    /// they are quiet at once.
    pub fn view(&self, settings: &Settings, now_ms: u64, stopped: &[String]) -> View {
        let fade_ms = settings.fade_after_s * 1000;
        let quiet = |feed: &String, at_ms: u64| now_ms.saturating_sub(at_ms) > fade_ms || stopped.contains(feed);
        let asked = |feed: &String| match &settings.show {
            Show::All => true,
            Show::Feeds(feeds) => feeds.contains(feed),
        };
        let shown: Vec<(&String, &Track, &Fix)> = self
            .by_id
            .iter()
            .filter(|(_, t)| asked(&t.feed))
            .filter_map(|(id, t)| Some((id, t, t.fix.as_ref()?)))
            .collect();
        let center = match &settings.center {
            Center::At { lat_deg, lon_deg } => Some(Point { lat_deg: *lat_deg, lon_deg: *lon_deg }),
            Center::Follow(id) => self.by_id.get(id).and_then(|t| t.fix.as_ref()).map(|f| f.at),
            Center::Middle => middle(shown.iter().filter(|(_, t, f)| !quiet(&t.feed, f.at_ms)).map(|(_, _, f)| f.at))
                .or_else(|| middle(shown.iter().map(|(_, _, f)| f.at)))
                .map(|exact| {
                    steady(exact, reach_km(&settings.range, shown.iter().map(|(_, _, f)| range_bearing(exact, f.at).0)))
                }),
        };
        let mut tracks: Vec<Shown> = shown
            .into_iter()
            .map(|(id, t, f)| {
                let (range_km, bearing_deg) = center.map(|c| range_bearing(c, f.at)).unzip();
                Shown {
                    id: id.clone(),
                    name: t.name.clone(),
                    native_id: t.native_id.clone(),
                    feed: t.feed.clone(),
                    age_s: now_ms.saturating_sub(f.at_ms) / 1000,
                    quiet: quiet(&t.feed, f.at_ms),
                    range_km,
                    bearing_deg,
                    inside: match settings.range {
                        Range::Fit => true,
                        Range::Km(km) => range_km.is_none_or(|r| r <= km),
                    },
                    height: f.height.clone(),
                    course_deg: f.course_deg,
                    speed_mps: f.speed_mps,
                }
            })
            .collect();
        tracks.sort_by(|a, b| a.range_km.unwrap_or(0.0).total_cmp(&b.range_km.unwrap_or(0.0)));
        let radius_km = reach_km(&settings.range, tracks.iter().filter_map(|t| t.range_km));
        let mut names: BTreeSet<&String> = self.feed_heard_ms.keys().collect();
        if let Show::Feeds(feeds) = &settings.show {
            names.extend(feeds);
        }
        let feeds = names
            .into_iter()
            .map(|feed| Feed {
                feed: feed.clone(),
                tracks: self.by_id.values().filter(|t| t.feed == *feed && t.fix.is_some()).count(),
                hearing: self.feed_heard_ms.get(feed).is_some_and(|&at| !quiet(feed, at)),
            })
            .collect();
        View {
            center,
            radius_km,
            tracks,
            feeds,
            no_position: self.by_id.values().filter(|t| asked(&t.feed) && t.fix.is_none()).count(),
            not_tracks: self.not_tracks.len(),
            rejected: self.rejected.values().cloned().collect(),
        }
    }
}

/// The name a source gave, from the fields it sent that Pidgin does not map. Pidgin declares no
/// name yet, so this goes by what public formats call it. AIS pads its names with `@`.
fn name(e: &Envelope) -> Option<String> {
    ["shipname", "name", "flight", "callsign"].iter().find_map(|key| {
        e.payload
            .extensions
            .iter()
            .filter(|(pointer, _)| pointer.rsplit('/').next() == Some(key))
            .find_map(|(_, v)| Some(v.as_str()?.trim_matches(['@', ' '])).filter(|s| !s.is_empty()))
            .map(String::from)
    })
}

fn fix(at_ms: u64, e: &Envelope) -> Option<Fix> {
    let Tri::Present(space) = &e.space else { return None };
    let Tri::Present(at) = &space.position else { return None };
    let height = match &space.altitude {
        Tri::Present(a) => {
            Reading::Known(Height { value_m: a.value_m, reference: present(&a.reference).map(String::from) })
        }
        Tri::Unknown => Reading::Unknown,
        Tri::Absent if e.withheld.iter().any(|w| w == "/space/altitude") => Reading::Withheld,
        Tri::Absent => Reading::Absent,
    };
    let course_deg = match &space.course {
        Tri::Present(c) if present(&c.reference) == Some("true") => Some(c.value_deg),
        _ => None,
    };
    let speed_mps = match space.speed_mps {
        Tri::Present(v) => Some(v),
        Tri::Unknown | Tri::Absent => None,
    };
    Some(Fix { at_ms, at: Point { lat_deg: at.lat_deg, lon_deg: at.lon_deg }, height, course_deg, speed_mps })
}

fn present(v: &Tri<String>) -> Option<&str> {
    match v {
        Tri::Present(s) => Some(s),
        Tri::Unknown | Tri::Absent => None,
    }
}

/// Great-circle distance and first bearing from true north, on a sphere: within 0.6% of the ellipsoid.
fn range_bearing(from: Point, to: Point) -> (f64, f64) {
    let (a, b) = (from.lat_deg.to_radians(), to.lat_deg.to_radians());
    let d = (to.lon_deg - from.lon_deg).to_radians();
    let h = ((b - a) / 2.0).sin().powi(2) + a.cos() * b.cos() * (d / 2.0).sin().powi(2);
    let bearing = (d.sin() * b.cos()).atan2(a.cos() * b.sin() - a.sin() * b.cos() * d.cos());
    (2.0 * EARTH_KM * h.sqrt().min(1.0).asin(), bearing.to_degrees().rem_euclid(360.0))
}

/// How far out the map reaches. Fitting goes up in steps, so the map keeps its scale while tracks move.
fn reach_km(range: &Range, ranges_km: impl Iterator<Item = f64>) -> f64 {
    match range {
        Range::Km(km) => *km,
        Range::Fit => {
            let farthest = ranges_km.fold(1.0, f64::max);
            let unit = 10f64.powf(farthest.log10().floor());
            [1.0, 1.5, 2.0, 3.0, 5.0, 7.0].map(|s| s * unit).into_iter().find(|&s| s >= farthest).unwrap_or(10.0 * unit)
        }
    }
}

/// The nearest point of a grid an eighth of the map's reach apart, so the map under moving tracks
/// holds still and then steps, instead of sliding.
fn steady(at: Point, reach_km: f64) -> Point {
    let step = (reach_km / 8.0 / EARTH_KM).to_degrees();
    let snap = |deg: f64, step: f64| (deg / step).round() * step;
    let lat_deg = snap(at.lat_deg, step).clamp(-90.0, 90.0);
    let lon_deg = snap(at.lon_deg, step / lat_deg.to_radians().cos().max(0.01));
    Point { lat_deg, lon_deg: (lon_deg + 180.0).rem_euclid(360.0) - 180.0 }
}

/// The middle of some points, taken on the sphere so the 180th meridian needs no special case.
fn middle(points: impl Iterator<Item = Point>) -> Option<Point> {
    let (x, y, z) = points.fold((0.0, 0.0, 0.0), |(x, y, z), p| {
        let (lat, lon) = (p.lat_deg.to_radians(), p.lon_deg.to_radians());
        (x + lat.cos() * lon.cos(), y + lat.cos() * lon.sin(), z + lat.sin())
    });
    (x.hypot(y).hypot(z) > 1e-9)
        .then(|| Point { lat_deg: z.atan2(x.hypot(y)).to_degrees(), lon_deg: y.atan2(x).to_degrees() })
}
