//! Reading Pidgin: the JSON lines `pidgin-adapt` prints, each record checked again by Pidgin's
//! own code before Roost believes it.

use pidgin_core::{Envelope, Registry, Tri};
use serde_json::Value;

/// Who a line is from when it does not name a feed.
pub const UNNAMED: &str = "pidgin";

/// One thing a line said.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    Record(Box<Envelope>),
    /// Something that did not become a record, and why. Shown to the person, never dropped quietly.
    Rejected {
        feed: String,
        code: String,
        detail: String,
    },
}

/// What was heard, and when the node received it, in milliseconds since 1970.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub at_ms: u64,
    pub heard: Heard,
}

/// Read one recording. Something with no arrival time of its own (a rejected message) takes the
/// time of the record before it in the file, or of the first record when it leads the file.
pub fn recording(text: &str, registry: &Registry) -> Vec<Event> {
    let heard: Vec<Heard> = text.lines().filter(|l| !l.trim().is_empty()).flat_map(|l| line(l, registry)).collect();
    let mut at_ms = heard.iter().find_map(received_ms).unwrap_or(0);
    heard
        .into_iter()
        .map(|heard| {
            at_ms = received_ms(&heard).unwrap_or(at_ms);
            Event { at_ms, heard }
        })
        .collect()
}

/// Read one line of a live feed. What has no arrival time of its own gets `now_ms`.
pub fn live(text: &str, registry: &Registry, now_ms: u64) -> Vec<Event> {
    line(text, registry)
        .into_iter()
        .map(|heard| Event { at_ms: received_ms(&heard).unwrap_or(now_ms), heard })
        .collect()
}

fn received_ms(heard: &Heard) -> Option<u64> {
    match heard {
        Heard::Record(envelope) => match envelope.time.received_at {
            Tri::Present(t) => Some(t.s * 1000 + u64::from(t.ns / 1_000_000)),
            Tri::Unknown | Tri::Absent => None,
        },
        Heard::Rejected { .. } => None,
    }
}

fn line(text: &str, registry: &Registry) -> Vec<Heard> {
    let reject = |feed: &str, code: &str, detail: String| Heard::Rejected {
        feed: feed.into(),
        code: code.into(),
        detail: detail.chars().take(200).collect(),
    };
    let report: Value = match serde_json::from_str(text) {
        Ok(v) => v,
        Err(e) => return vec![reject(UNNAMED, "not_json", e.to_string())],
    };
    let feed = report["adapter"].as_str().unwrap_or(UNNAMED);
    let Some(outcomes) = report["outcomes"].as_array() else {
        // A live pidgin-adapt says what it lost: {"input", "dropped": n, "reason"}, or "skipped_bytes".
        let lost = ["dropped", "skipped_bytes"].into_iter().find_map(|k| Some((k, report[k].as_u64()?)));
        let (code, detail) = match lost {
            Some((k, n)) => (k, format!("{n}: {}", report["reason"].as_str().unwrap_or("no reason given"))),
            None => ("no_outcomes", "a line with no outcomes".into()),
        };
        return vec![reject(feed, code, detail)];
    };
    outcomes
        .iter()
        .map(|outcome| match outcome["outcome"].as_str() {
            Some("accepted") => match Envelope::from_value(&outcome["envelope"], registry) {
                Ok(envelope) => Heard::Record(Box::new(envelope)),
                Err(reasons) => {
                    reject(feed, reasons[0].code.as_str(), format!("{} {}", reasons[0].path, reasons[0].detail))
                }
            },
            _ => {
                let reason = &outcome["reasons"][0];
                let text = |k: &str| reason[k].as_str().unwrap_or("not given").to_string();
                reject(feed, &text("code"), text("detail"))
            }
        })
        .collect()
}
