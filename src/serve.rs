//! The page, on this machine only. Four things can be asked for: the page's own files, the view, a
//! piece of a map file, and a change to the settings file. Live feeds are read from pipes another
//! program fills; nothing here can send to a feed or reach another machine.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use pidgin_core::Registry;
use serde_json::{Value, json};

use crate::maps::Maps;
use crate::read::{self, Event, Heard};
use crate::settings::{self, Settings};
use crate::tracks::Tracks;

const MAX_BODY: u64 = 64 * 1024;
const MAX_HEAD: u64 = 16 * 1024;
/// The longest a page waits for news. Its ages count seconds, so it needs an answer that often.
const HOLD: Duration = Duration::from_secs(1);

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

/// What is being heard, and the settings that shape the view of it.
pub struct Roost {
    path: PathBuf,
    maps: Maps,
    state: Mutex<State>,
    /// Told whenever `State::version` goes up.
    changed: Condvar,
}

/// Where the records come from.
enum Source {
    /// Played at the speed it was heard, from `started_ms`.
    Recording { events: Vec<Event>, played: usize, started_ms: u64 },
    /// One pipe for each running `pidgin-adapt`.
    Live(Vec<Pipe>),
}

struct Pipe {
    path: PathBuf,
    /// Pidgin's name for the feed, once it has said one.
    feed: Option<String>,
    /// The program filling the pipe has gone.
    stopped: bool,
}

struct State {
    source: Source,
    tracks: Tracks,
    /// Goes up with everything heard, stopped or saved, so a page can ask for what came after.
    version: u64,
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
    /// Play recordings, starting at `now_ms`. `events` may come from several, in any order.
    pub fn recording(mut events: Vec<Event>, settings: PathBuf, now_ms: u64) -> io::Result<Roost> {
        events.sort_by_key(|e| e.at_ms);
        Roost::new(Source::Recording { events, played: 0, started_ms: now_ms }, settings)
    }

    /// Show live feeds. [`Roost::follow`] reads each pipe.
    pub fn live(pipes: &[PathBuf], settings: PathBuf) -> io::Result<Roost> {
        let pipes = pipes.iter().map(|p| Pipe { path: p.clone(), feed: None, stopped: false }).collect();
        Roost::new(Source::Live(pipes), settings)
    }

    /// A settings file that is missing means the questions have not been answered; one that is
    /// refused is kept, and said.
    fn new(source: Source, path: PathBuf) -> io::Result<Roost> {
        let (settings, refused) = match fs::read(&path) {
            Ok(bytes) => match settings::parse(&bytes) {
                Ok(s) => (Some(s), Vec::new()),
                Err(problems) => (None, problems),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => (None, Vec::new()),
            Err(e) => return Err(e),
        };
        let state = State { source, tracks: Tracks::default(), version: 0, settings, refused };
        Ok(Roost { path, maps: Maps::new("maps".into()), state: Mutex::new(state), changed: Condvar::new() })
    }

    /// Look for street maps in `folder` instead of `maps`.
    pub fn maps_in(self, folder: PathBuf) -> Roost {
        Roost { maps: Maps::new(folder), ..self }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // A panic elsewhere must not take the display down with it.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Read live pipe `n` for as long as Roost runs. When the program filling it goes, opening it
    /// again waits for the next one.
    pub fn follow(&self, n: usize, registry: &Registry) -> io::Result<()> {
        let path = match &self.state().source {
            Source::Live(pipes) => pipes[n].path.clone(),
            Source::Recording { .. } => return Ok(()),
        };
        loop {
            let ended = self.until_closed(n, &path, registry);
            self.state().stop(n);
            self.changed.notify_all();
            ended?;
            // Opening a named pipe waits for a program to fill it; a shell's <(command) is over at once.
            thread::sleep(Duration::from_secs(1));
        }
    }

    fn until_closed(&self, n: usize, path: &Path, registry: &Registry) -> io::Result<()> {
        let mut pipe = BufReader::new(File::open(path)?);
        let mut line = Vec::new();
        while pipe.read_until(b'\n', &mut line)? > 0 {
            let events = read::live(&String::from_utf8_lossy(&line), registry, now_ms());
            self.state().hear(n, &events);
            self.changed.notify_all();
            line.clear();
        }
        Ok(())
    }

    /// Wait until there is something newer than `version`, or [`HOLD`] has passed. Others are
    /// answered meanwhile: waiting gives up the lock.
    fn wait(&self, version: u64) {
        let until = Instant::now() + HOLD;
        let mut state = self.state();
        loop {
            let next = state.play(now_ms());
            let left = until.saturating_duration_since(Instant::now());
            if state.version != version || left.is_zero() {
                return;
            }
            state = self.changed.wait_timeout(state, left.min(next)).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Answer one request at `now_ms`, in milliseconds since 1970.
    pub fn answer(&self, method: &str, path: &str, body: &[u8], now_ms: u64) -> Answer {
        if method == "GET" && path.starts_with("/maps/") {
            return match self.maps.piece(path) {
                Ok(Some(body)) => Answer { status: "200 OK", content_type: "application/octet-stream", body },
                Ok(None) => json("404 Not Found", &json!({"problems": ["no such map"]})),
                Err(e) => {
                    json("500 Internal Server Error", &json!({"problems": [format!("cannot read that map: {e}")]}))
                }
            };
        }
        let mut state = self.state();
        match (method, path) {
            ("GET", "/api/view") => {
                let settings = state.settings.clone().unwrap_or_default();
                state.view(&settings, &self.maps, now_ms)
            }
            // A view of settings not saved yet: what the questions show beside them.
            ("POST", "/api/view") => match settings::parse(body) {
                Ok(settings) => state.view(&settings, &self.maps, now_ms),
                Err(problems) => refused(problems),
            },
            ("PUT", "/api/settings") => match settings::parse(body) {
                Ok(settings) => match settings.save(&self.path) {
                    Ok(()) => {
                        state.settings = Some(settings.clone());
                        state.refused.clear();
                        state.version += 1;
                        self.changed.notify_all();
                        state.view(&settings, &self.maps, now_ms)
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
        let port = listener.local_addr()?.port();
        thread::scope(|scope| {
            for stream in listener.incoming() {
                match stream {
                    Ok(stream) => {
                        scope.spawn(move || {
                            // A browser that hangs up early is not a fault worth reporting.
                            let _ = self.connection(stream, port);
                        });
                    }
                    Err(e) => eprintln!("roost: a connection failed: {e}"),
                }
            }
        });
        Ok(())
    }

    fn connection(&self, stream: TcpStream, port: u16) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let answer = match request(&stream, port)? {
            Ok(r) => {
                // `/api/view?after=<version>` asks for the view once it is newer than that.
                let (path, after) = r.path.split_once("?after=").unwrap_or((&r.path, ""));
                if let ("/api/view", Ok(version)) = (path, after.parse()) {
                    self.wait(version);
                }
                self.answer(&r.method, path, &r.body, now_ms())
            }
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
    /// Play a recording up to `now_ms`. Returns how long until its next record.
    fn play(&mut self, now_ms: u64) -> Duration {
        let Source::Recording { events, played, started_ms } = &mut self.source else { return Duration::MAX };
        let at_ms = playing_ms(events, *started_ms, now_ms);
        while let Some(event) = events.get(*played) {
            if event.at_ms > at_ms {
                return Duration::from_millis(event.at_ms - at_ms);
            }
            self.tracks.hear(event.at_ms, &event.heard);
            *played += 1;
            self.version += 1;
        }
        Duration::MAX
    }

    fn hear(&mut self, n: usize, events: &[Event]) {
        self.version += 1;
        for event in events {
            self.tracks.hear(event.at_ms, &event.heard);
        }
        if let Source::Live(pipes) = &mut self.source {
            let feed = events.iter().find_map(|e| match &e.heard {
                Heard::Record(envelope) => Some(envelope.source.system.clone()),
                Heard::Rejected { feed, .. } => (feed != read::UNNAMED).then(|| feed.clone()),
            });
            pipes[n].feed = feed.or(pipes[n].feed.take());
            pipes[n].stopped = false;
        }
    }

    fn stop(&mut self, n: usize) {
        self.version += 1;
        if let Source::Live(pipes) = &mut self.source {
            pipes[n].stopped = true;
        }
    }

    fn view(&mut self, settings: &Settings, maps: &Maps, now_ms: u64) -> Answer {
        self.play(now_ms);
        let (now_ms, stopped, source) = match &self.source {
            Source::Recording { events, played, started_ms } => {
                let now_ms = playing_ms(events, *started_ms, now_ms);
                (now_ms, Vec::new(), json!({"recording": {"ended": *played == events.len()}}))
            }
            Source::Live(pipes) => {
                // Two receivers can share a feed; it has stopped when both have.
                let (gone, open): (Vec<&Pipe>, Vec<&Pipe>) = pipes.iter().partition(|p| p.stopped);
                let mut stopped: Vec<String> = gone
                    .iter()
                    .filter(|p| open.iter().all(|o| o.feed != p.feed))
                    .filter_map(|p| p.feed.clone())
                    .collect();
                stopped.sort();
                stopped.dedup();
                let never: Vec<_> =
                    gone.iter().filter(|p| p.feed.is_none()).map(|p| p.path.display().to_string()).collect();
                let source = json!({"live": {"stopped": stopped, "never_heard": never}});
                (now_ms, stopped, source)
            }
        };
        let (maps, maps_problem) = match maps.list() {
            Ok(files) => (files, None),
            Err(e) => (Vec::new(), Some(format!("cannot read the maps folder: {e}"))),
        };
        json(
            "200 OK",
            &json!({
                "version": self.version,
                "maps": maps,
                "maps_problem": maps_problem,
                "settings": settings.to_json(),
                "answered": self.settings.is_some(),
                "refused": self.refused,
                "source": source,
                "view": self.tracks.view(settings, now_ms, &stopped),
            }),
        )
    }
}

/// The time in a recording that began playing at `started_ms`.
fn playing_ms(events: &[Event], started_ms: u64, now_ms: u64) -> u64 {
    events.first().map_or(0, |e| e.at_ms) + now_ms.saturating_sub(started_ms)
}

/// This node's clock, the one Pidgin stamps arrivals with.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

/// Refuse a path that is not a pipe: a file would be read once and then look like a feed that stopped.
pub fn is_pipe(path: &Path) -> io::Result<()> {
    let kind = fs::metadata(path)?.file_type();
    if kind.is_file() || kind.is_dir() {
        return Err(io::Error::other("not a pipe; to play a recording, leave out --live"));
    }
    Ok(())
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
