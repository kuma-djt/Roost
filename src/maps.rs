//! Street map files a person has copied into one folder. Roost hands the page pieces of them; the
//! page reads the format (PMTiles) and draws.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::path::PathBuf;

use serde::Serialize;

/// The most one request may ask for. A tile is well under it.
const MAX_PIECE: u64 = 8 * 1024 * 1024;

pub struct Maps {
    folder: PathBuf,
}

#[derive(Debug, Serialize)]
pub struct MapFile {
    pub name: String,
    /// Where the page asks for pieces of it: `<path>/<offset>/<length>`.
    pub path: String,
    /// The page opens a file again when this changes, so one still being copied is not misread for good.
    pub bytes: u64,
}

impl Maps {
    pub fn new(folder: PathBuf) -> Maps {
        Maps { folder }
    }

    /// The map files in the folder now. No folder means no files.
    pub fn list(&self) -> io::Result<Vec<MapFile>> {
        let entries = match fs::read_dir(&self.folder) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            entries => entries?,
        };
        let mut files = Vec::new();
        for entry in entries {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else { continue };
            if name.ends_with(".pmtiles") && !name.starts_with('.') {
                files.push(MapFile { path: path_of(&name), bytes: fs::metadata(entry.path())?.len(), name });
            }
        }
        files.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(files)
    }

    /// A piece of a listed file, shorter where the file ends first. None for anything not listed.
    pub fn piece(&self, path: &str) -> io::Result<Option<Vec<u8>>> {
        let mut parts = path.rsplitn(3, '/');
        let (Some(Ok(length)), Some(Ok(offset)), Some(file)) =
            (parts.next().map(str::parse::<u64>), parts.next().map(str::parse::<u64>), parts.next())
        else {
            return Ok(None);
        };
        let Some(found) = self.list()?.into_iter().find(|f| f.path == file) else { return Ok(None) };
        let mut open = File::open(self.folder.join(found.name))?;
        open.seek(SeekFrom::Start(offset))?;
        let mut piece = Vec::new();
        open.take(length.min(MAX_PIECE)).read_to_end(&mut piece)?;
        Ok(Some(piece))
    }
}

/// A file name as a web address, with everything but plain letters, digits, `.`, `-` and `_` escaped.
fn path_of(name: &str) -> String {
    name.bytes().fold("/maps/".to_string(), |path, b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => path + char::from(b).encode_utf8(&mut [0; 4]),
        _ => path + &format!("%{b:02X}"),
    })
}
