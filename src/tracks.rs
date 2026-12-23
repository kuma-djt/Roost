//! The latest of every track, and what one settings file shows of it.

use std::collections::{BTreeMap, BTreeSet};

use pidgin_core::envelope::{Detection, Position};
use pidgin_core::{Envelope, Tri};
use serde::Serialize;

use crate::read::Heard;
use crate::settings::{Center, Range, Settings, Show};

/// Mean Earth radius (IUGG). ui/map.js draws with the same one.
const EARTH_KM: f64 = 6371.0088;

/// The most detections kept for one sensor, newest first to stay. A busy radar gives every report a
/// new ID, so without a limit an hour of them would swamp a small computer.
const KEPT: usize = 500;

/// A track with no position for longer than this leaves the map and the list, and is only counted.
const GONE_MS: u64 = 60 * 60 * 1000;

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

/// Something that reports what it senses, and what it sensed lately.
#[derive(Debug)]
struct Sensor {
    feed: String,
    radar: bool,
    at: Option<Point>,
    heard_ms: u64,
    /// Oldest first, one for each ID.
    detections: Vec<Detected>,
}

#[derive(Debug, Clone)]
struct Detected {
    id: String,
    at_ms: u64,
    label: Option<Label>,
    place: Place,
}

/// What a source called a detection, in its own words.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Label {
    pub text: String,
    /// From 0 to 1; none when the source gave none.
    pub confidence: Option<f64>,
}

/// What a detection says about where the thing is.
#[derive(Debug, Clone, Copy)]
enum Place {
    At(Point),
    /// Only the way to it, from true north, from where its sensor was then.
    Toward {
        from: Point,
        azimuth_deg: f64,
        error_deg: f64,
    },
    /// Only how far it is from where its sensor was then.
    Away {
        from: Point,
        km: f64,
    },
    Nowhere,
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
    sensors: BTreeMap<String, Sensor>,
    /// IDs Pidgin calls something other than a track or a platform (a message, say), with no detection.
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

/// A place on the map, from its middle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Spot {
    pub range_km: f64,
    pub bearing_deg: f64,
}

/// A detection as the map draws it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    At(Spot),
    /// Off the map between the ends of two lines from where the sensor was, which are one line when
    /// the source gave no error.
    Between {
        from: Spot,
        ends: [Spot; 2],
    },
    /// Somewhere on a circle this far around where the sensor was.
    Away {
        from: Spot,
        km: f64,
    },
}

#[derive(Debug, Serialize)]
pub struct Drawn {
    pub label: Option<Label>,
    pub mark: Mark,
}

#[derive(Debug, Serialize)]
pub struct ShownSensor {
    pub id: String,
    pub feed: String,
    pub radar: bool,
    /// None when nothing says where the sensor is, or while the map has no middle.
    pub at: Option<Spot>,
    /// Seconds since its last detection.
    pub age_s: u64,
    pub quiet: bool,
    /// Detections not yet old enough to fade.
    pub count: usize,
    /// It is all [`KEPT`] allows, so there may have been more.
    pub more: bool,
    /// Those of them with nothing to draw them by.
    pub no_place: usize,
    /// Those of them with something to draw inside the map's reach, newest first.
    pub drawn: Vec<Drawn>,
}

#[derive(Debug, Serialize)]
pub struct Feed {
    pub feed: String,
    /// Tracks with a position, but for those gone.
    pub tracks: usize,
    pub sensors: usize,
    pub hearing: bool,
}

#[derive(Debug, Serialize)]
pub struct View {
    /// None when nothing gives the map a middle yet.
    pub center: Option<Point>,
    pub radius_km: f64,
    /// How far from the middle the farthest sensor or detection is, on the map or past its reach.
    pub sensed_km: f64,
    /// Nearest first.
    pub tracks: Vec<Shown>,
    pub sensors: Vec<ShownSensor>,
    /// Every feed heard, and every feed the settings ask for.
    pub feeds: Vec<Feed>,
    pub no_position: usize,
    /// Tracks left out because their last position is over an hour old.
    pub gone: usize,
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
        if let Tri::Present(detection) = &e.detection {
            return self.detection(at_ms, e, detection);
        }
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

    fn detection(&mut self, at_ms: u64, e: &Envelope, d: &Detection) {
        let feed = &e.source.system;
        let (id, at) = match &d.sensor {
            Tri::Present(s) => (present(&s.id), position(&s.position)),
            Tri::Unknown | Tri::Absent => (None, None),
        };
        let sensor = self.sensors.entry(id.unwrap_or(feed).into()).or_insert_with(|| Sensor {
            feed: feed.clone(),
            radar: false,
            at: None,
            heard_ms: at_ms,
            detections: Vec::new(),
        });
        sensor.radar |= present(&d.modality) == Some("radar");
        sensor.at = at.or(sensor.at);
        sensor.heard_ms = at_ms;
        sensor.detections.retain(|old| old.id != e.identity.entity_id);
        if sensor.detections.len() == KEPT {
            sensor.detections.remove(0);
        }
        let id = e.identity.entity_id.clone();
        sensor.detections.push(Detected { id, at_ms, label: label(d), place: place(e, d, sensor.at) });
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
        // The track the map follows stays, or the map would be around something it does not show.
        let followed = |id: &String| matches!(&settings.center, Center::Follow(f) if f == id);
        let (gone, kept): (Vec<_>, Vec<_>) = self
            .by_id
            .iter()
            .filter_map(|(id, t)| Some((id, t, t.fix.as_ref()?)))
            .partition(|(id, _, f)| now_ms.saturating_sub(f.at_ms) > GONE_MS && !followed(id));
        let shown: Vec<(&String, &Track, &Fix)> = kept.iter().filter(|(_, t, _)| asked(&t.feed)).copied().collect();
        let sensors: Vec<(&String, &Sensor, Vec<&Detected>)> = self
            .sensors
            .iter()
            .filter(|(_, s)| asked(&s.feed))
            .map(|(id, s)| {
                (id, s, s.detections.iter().rev().filter(|d| now_ms.saturating_sub(d.at_ms) <= fade_ms).collect())
            })
            .collect();
        // Each place a sensor gives, and how far around it there is something to see.
        let sensed: Vec<(Point, f64)> = sensors
            .iter()
            .flat_map(|(_, s, detections)| {
                let detected = detections.iter().filter_map(|d| match d.place {
                    Place::At(at) => Some((at, 0.0)),
                    Place::Away { from, km } => Some((from, km)),
                    Place::Toward { .. } | Place::Nowhere => None,
                });
                s.at.map(|at| (at, 0.0)).into_iter().chain(detected)
            })
            .collect();
        let sensed_km = |from: Point| sensed.iter().map(move |&(at, km)| range_bearing(from, at).0 + km);
        // The tracks the map is fitted to: those still heard. Once nothing is, where they all were.
        let mut fitted: Vec<Point> =
            shown.iter().filter(|(_, t, f)| !quiet(&t.feed, f.at_ms)).map(|(_, _, f)| f.at).collect();
        if fitted.is_empty() && sensors.iter().all(|(_, s, _)| quiet(&s.feed, s.heard_ms)) {
            fitted = shown.iter().map(|(_, _, f)| f.at).collect();
        }
        let center = match &settings.center {
            Center::At { lat_deg, lon_deg } => Some(Point { lat_deg: *lat_deg, lon_deg: *lon_deg }),
            Center::Follow(id) => self.by_id.get(id).and_then(|t| t.fix.as_ref()).map(|f| f.at),
            Center::Middle => {
                // A sensor stands for all it sensed, so a busy one neither drags the map nor shakes it.
                let sensing = sensors.iter().flat_map(|(_, s, detections)| {
                    let located = detections.iter().filter(|_| s.at.is_none()).filter_map(|d| match d.place {
                        Place::At(at) => Some(at),
                        _ => None,
                    });
                    s.at.into_iter().chain(located)
                });
                middle(fitted.iter().copied().chain(sensing)).map(|exact| {
                    let tracks_km = fitted.iter().map(|&at| range_bearing(exact, at).0);
                    steady(exact, reach_km(&settings.range, tracks_km.chain(sensed_km(exact))))
                })
            }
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
        let sensed_km = center.into_iter().flat_map(sensed_km).fold(0.0, f64::max);
        let fitted_km = center.into_iter().flat_map(|c| fitted.iter().map(move |&at| range_bearing(c, at).0));
        let radius_km = reach_km(&settings.range, fitted_km.chain([sensed_km]));
        let sensors = sensors
            .into_iter()
            .map(|(id, s, detections)| ShownSensor {
                id: id.clone(),
                feed: s.feed.clone(),
                radar: s.radar,
                at: center.zip(s.at).map(|(center, at)| spot(center, at)),
                age_s: now_ms.saturating_sub(s.heard_ms) / 1000,
                quiet: quiet(&s.feed, s.heard_ms),
                count: detections.len(),
                more: detections.len() == KEPT,
                no_place: detections.iter().filter(|d| matches!(d.place, Place::Nowhere)).count(),
                drawn: center.map_or(Vec::new(), |center| {
                    let drawn =
                        |d: &Detected| Some(Drawn { label: d.label.clone(), mark: mark(center, radius_km, d)? });
                    detections.into_iter().filter_map(drawn).collect()
                }),
            })
            .collect();
        let mut names: BTreeSet<&String> = self.feed_heard_ms.keys().collect();
        if let Show::Feeds(feeds) = &settings.show {
            names.extend(feeds);
        }
        let feeds = names
            .into_iter()
            .map(|feed| Feed {
                feed: feed.clone(),
                tracks: kept.iter().filter(|(_, t, _)| t.feed == *feed).count(),
                sensors: self.sensors.values().filter(|s| s.feed == *feed).count(),
                hearing: self.feed_heard_ms.get(feed).is_some_and(|&at| !quiet(feed, at)),
            })
            .collect();
        View {
            center,
            radius_km,
            sensed_km,
            tracks,
            sensors,
            feeds,
            no_position: self.by_id.values().filter(|t| asked(&t.feed) && t.fix.is_none()).count(),
            gone: gone.iter().filter(|(_, t, _)| asked(&t.feed)).count(),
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
    let at = position(&space.position)?;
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
    Some(Fix { at_ms, at, height, course_deg, speed_mps })
}

fn position(v: &Tri<Position>) -> Option<Point> {
    match v {
        Tri::Present(p) => Some(Point { lat_deg: p.lat_deg, lon_deg: p.lon_deg }),
        Tri::Unknown | Tri::Absent => None,
    }
}

/// The class the source was surest of; the first it named, when it gave no confidence.
fn label(d: &Detection) -> Option<Label> {
    let Tri::Present(classes) = &d.classes else { return None };
    let labels = classes.iter().map(|c| {
        let confidence = match c.confidence {
            Tri::Present(v) => Some(v),
            Tri::Unknown | Tri::Absent => None,
        };
        Label { text: c.label.clone(), confidence }
    });
    labels.reduce(|best, next| if next.confidence > best.confidence { next } else { best })
}

/// Where the target is, or the best the source said about it. A direction counts only from true
/// north: the map has no correction for any other. All but a position need the sensor's own, `from`.
fn place(e: &Envelope, d: &Detection, from: Option<Point>) -> Place {
    let target = match &e.space {
        Tri::Present(space) => position(&space.position),
        Tri::Unknown | Tri::Absent => None,
    };
    if let Some(at) = target {
        return Place::At(at);
    }
    let Some(from) = from else { return Place::Nowhere };
    match (&d.bearing, &d.range) {
        (Tri::Present(b), _) if present(&b.reference) == Some("true") => {
            let error_deg = match &b.error {
                Tri::Present(e) => e.value_deg,
                Tri::Unknown | Tri::Absent => 0.0,
            };
            Place::Toward { from, azimuth_deg: b.azimuth_deg, error_deg }
        }
        (_, Tri::Present(r)) => Place::Away { from, km: r.value_m / 1000.0 },
        _ => Place::Nowhere,
    }
}

fn mark(center: Point, radius_km: f64, d: &Detected) -> Option<Mark> {
    match d.place {
        Place::At(at) => Some(spot(center, at)).filter(|s| s.range_km <= radius_km).map(Mark::At),
        Place::Toward { from, azimuth_deg, error_deg } => {
            // Past every edge of the map, however wide the screen; never so far that it comes back round.
            let km = (range_bearing(center, from).0 + 4.0 * radius_km).min(8000.0);
            let end = |deg| spot(center, travel(from, deg, km));
            let ends = [end(azimuth_deg - error_deg), end(azimuth_deg + error_deg)];
            Some(Mark::Between { from: spot(center, from), ends })
        }
        Place::Away { from, km } => Some(Mark::Away { from: spot(center, from), km }),
        Place::Nowhere => None,
    }
}

fn spot(center: Point, at: Point) -> Spot {
    let (range_km, bearing_deg) = range_bearing(center, at);
    Spot { range_km, bearing_deg }
}

/// Where a great circle leaving `from` on a bearing is after `km`, on the sphere of [`range_bearing`].
fn travel(from: Point, bearing_deg: f64, km: f64) -> Point {
    let (lat, bearing, far) = (from.lat_deg.to_radians(), bearing_deg.to_radians(), km / EARTH_KM);
    let sin = lat.sin() * far.cos() + lat.cos() * far.sin() * bearing.cos();
    let east = (bearing.sin() * far.sin() * lat.cos()).atan2(far.cos() - lat.sin() * sin);
    Point { lat_deg: sin.asin().to_degrees(), lon_deg: from.lon_deg + east.to_degrees() }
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
