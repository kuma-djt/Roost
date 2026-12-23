//! The page, on this machine only. Four things can be asked for: the page's own files, the view, a
//! piece of a map file, and a change to the settings file. Nothing here can reach a feed or another machine.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::maps::Maps;
use crate::read::Event;
use crate::settings::{self, Settings};
use crate::tracks::Tracks;

const MAX_BODY: u64 = 64 * 1024;
const MAX_HEAD: u64 = 16 * 1024;

const FILES: &[(&str, &str, &[u8])] = &[
    ("/", "text/html; charset=utf-8", include_bytes!("../ui/index.html")),
    ("/app.js", "text/javascript; charset=utf-8", include_bytes!("../ui/app.js")),
    ("/map.js", "text/javascript; charset=utf-8", include_bytes!("../ui/map.js")),
    ("/pmtiles.js", "text/javascript; charset=utf-8", include_bytes!("../ui/pmtiles.js")),
    ("/outline.pmtiles", "application/octet-stream", include_bytes!("../ui/outline.pmtiles")),
    ("/style.css", "text/css; charset=utf-8", include_bytes!("../ui/style.css")),
    ("/atkinson-400.woff2", "font/woff2", include_bytes!("../ui/atkinson-400.woff2")),
    ("/atkinson-700.woff2", "font/woff2", include_bytes!("../ui/atkinson-700.woff2")),
    ("/atkinson-800.woff2", "font/woff2", include_bytes!("../ui/atkinson-800.woff2")),
];

/// A recording being played at the speed it was heard, and the settings that shape the view.
pub struct Roost {
    path: PathBuf,
    maps: Maps,
    state: Mutex<State>,
}

struct State {
    events: Vec<Event>,
    /// How many of `events` have been played.
    played: usize,
    tracks: Tracks,
    settings: Option<Settings>,
    /// Why the settings file on disk was refused, until a good one replaces it.
    refused: Vec<String>,
}

pub struct Answer {
    pub status: &'static str,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Roost {
    /// `events` may come from several recordings, in any order. A settings file that is missing
    /// means the questions have not been answered; one that is refused is kept, and said.
    pub fn new(mut events: Vec<Event>, path: PathBuf) -> io::Result<Roost> {
        events.sort_by_key(|e| e.at_ms);
        let (settings, refused) = match std::fs::read(&path) {
            Ok(bytes) => match settings::parse(&bytes) {
                Ok(s) => (Some(s), Vec::new()),
                Err(problems) => (None, problems),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => (None, Vec::new()),
            Err(e) => return Err(e),
        };
        Ok(Roost {
            path,
            maps: Maps::new("maps".into()),
            state: Mutex::new(State { events, played: 0, tracks: Tracks::default(), settings, refused }),
        })
    }

    /// Look for street maps in `folder` instead of `maps`.
    pub fn maps_in(self, folder: PathBuf) -> Roost {
        Roost { maps: Maps::new(folder), ..self }
    }

    /// Answer one request, `elapsed` after the recording started playing.
    pub fn answer(&self, method: &str, path: &str, body: &[u8], elapsed: Duration) -> Answer {
        if method == "GET" && path.starts_with("/maps/") {
            return match self.maps.piece(path) {
                Ok(Some(body)) => Answer { status: "200 OK", content_type: "application/octet-stream", body },
                Ok(None) => json("404 Not Found", &json!({"problems": ["no such map"]})),
                Err(e) => {
                    json("500 Internal Server Error", &json!({"problems": [format!("cannot read that map: {e}")]}))
                }
            };
        }
        // A panic elsewhere must not take the display down with it.
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        match (method, path) {
            ("GET", "/api/view") => {
                let settings = state.settings.clone().unwrap_or_default();
                state.view(&settings, &self.maps, elapsed)
            }
            // A view of settings not saved yet: what the questions show beside them.
            ("POST", "/api/view") => match settings::parse(body) {
                Ok(settings) => state.view(&settings, &self.maps, elapsed),
                Err(problems) => refused(problems),
            },
            ("PUT", "/api/settings") => match settings::parse(body) {
                Ok(settings) => match settings.save(&self.path) {
                    Ok(()) => {
                        state.settings = Some(settings.clone());
                        state.refused.clear();
                        state.view(&settings, &self.maps, elapsed)
                    }
                    Err(e) => json(
                        "500 Internal Server Error",
                        &json!({"problems": [
                            format!("could not write {}: {e}. The view you had is unchanged.", self.path.display())
                        ]}),
                    ),
                },
                Err(problems) => refused(problems),
            },
            ("GET", _) => match FILES.iter().find(|(p, _, _)| *p == path) {
                Some((_, content_type, body)) => Answer { status: "200 OK", content_type, body: body.to_vec() },
                None => json("404 Not Found", &json!({"problems": ["no such page"]})),
            },
            _ => json("405 Method Not Allowed", &json!({"problems": ["not something Roost does"]})),
        }
    }

    /// Serve this machine until the process stops.
    pub fn serve(&self, listener: &TcpListener) -> io::Result<()> {
        let started = Instant::now();
        let port = listener.local_addr()?.port();
        thread::scope(|scope| {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        scope.spawn(move || {
                            // A browser that hangs up early is not a fault worth reporting.
                            let _ = self.connection(stream, port, started);
                        });
                    }
                    Err(e) => eprintln!("roost: a connection failed: {e}"),
                }
            }
        });
        Ok(())
    }

    fn connection(&self, stream: TcpStream, port: u16, started: Instant) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let answer = match request(&stream, port)? {
            Ok(r) => self.answer(&r.method, &r.path, &r.body, started.elapsed()),
            Err(why) => json("400 Bad Request", &json!({"problems": [why]})),
        };
        let mut out = &stream;
        write!(
            out,
            "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\
             Content-Security-Policy: default-src 'self'; frame-ancestors 'none'\r\nX-Content-Type-Options: nosniff\r\n\r\n",
            answer.status,
            answer.content_type,
            answer.body.len()
        )?;
        out.write_all(&answer.body)
    }
}

impl State {
    fn view(&mut self, settings: &Settings, maps: &Maps, elapsed: Duration) -> Answer {
        let first_ms = self.events.first().map_or(0, |e| e.at_ms);
        let now_ms = first_ms + elapsed.as_millis() as u64;
        while let Some(event) = self.events.get(self.played).filter(|e| e.at_ms <= now_ms) {
            self.tracks.hear(event.at_ms, &event.heard);
            self.played += 1;
        }
        let (maps, maps_problem) = match maps.list() {
            Ok(files) => (files, None),
            Err(e) => (Vec::new(), Some(format!("cannot read the maps folder: {e}"))),
        };
        json(
            "200 OK",
            &json!({
                "maps": maps,
                "maps_problem": maps_problem,
                "settings": settings.to_json(),
                "answered": self.settings.is_some(),
                "refused": self.refused,
                "ended": self.played == self.events.len(),
                "view": self.tracks.view(settings, now_ms),
            }),
        )
    }
}

fn json(status: &'static str, body: &Value) -> Answer {
    Answer { status, content_type: "application/json", body: body.to_string().into_bytes() }
}

fn refused(problems: Vec<String>) -> Answer {
    json("422 Unprocessable Content", &json!({"problems": problems}))
}

/// Listen on this machine's own address, which no other machine can reach.
pub fn listen(port: u16) -> io::Result<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port))
}

struct Request {
    method: String,
    path: String,
    body: Vec<u8>,
}

/// Read one request. The inner error is what to tell whoever sent it.
fn request(stream: &TcpStream, port: u16) -> io::Result<Result<Request, &'static str>> {
    let mut reader = BufReader::new(stream);
    let mut head = Vec::new();
    let mut limited = (&mut reader).take(MAX_HEAD);
    while !head.ends_with(b"\r\n\r\n") {
        if limited.read_until(b'\n', &mut head)? == 0 {
            return Ok(Err("not a whole request"));
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or_default().split(' ');
    let (Some(method), Some(path)) = (first.next(), first.next()) else { return Ok(Err("not a request")) };
    let header = |name: &str| {
        lines
            .clone()
            .filter_map(|l| l.split_once(':'))
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
    };
    // Another site open in the same browser can aim requests here. It cannot fake the Host, and
    // cannot send JSON without asking first, which Roost never grants.
    if ![format!("127.0.0.1:{port}"), format!("localhost:{port}")].iter().any(|h| header("host") == Some(h)) {
        return Ok(Err("Roost only answers this machine"));
    }
    if method != "GET" && header("content-type") != Some("application/json") {
        return Ok(Err("settings are sent as application/json"));
    }
    let length = match header("content-length").map(str::parse::<u64>) {
        None => 0,
        Some(Ok(n)) if n <= MAX_BODY => n,
        Some(_) => return Ok(Err("too long for a settings file")),
    };
    let mut body = vec![0; length as usize];
    reader.read_exact(&mut body)?;
    Ok(Ok(Request { method: method.into(), path: path.into(), body }))
}
