//! Token totals from Claude Code's session records, `<home>/projects/**/*.jsonl`.
//! Only ids, times and token counts are kept. Ported from
//! src/main/providers/claude-sessions.js.

use std::{
    collections::HashMap,
    fs::{self, File, Metadata},
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::de::IgnoredAny;
use serde_json::value::RawValue;
use time::{OffsetDateTime, UtcOffset, format_description::well_known::Rfc3339};

use super::{
    Stat, State,
    util::{DAY, MAX_SAFE_INTEGER, compact_number},
};

pub struct Sessions {
    pub state: State,
    pub stats: Option<Vec<Stat>>,
    pub updated_at: Option<i64>,
    pub message: &'static str,
}

impl Sessions {
    fn without_stats(state: State, message: &'static str) -> Self {
        Self {
            state,
            stats: None,
            updated_at: None,
            message,
        }
    }
}

/// The records of every file, so a refresh reads only the files that changed.
#[derive(Default)]
pub struct SessionCache {
    home: PathBuf,
    files: HashMap<PathBuf, SessionFile>,
}

struct SessionFile {
    signature: Signature,
    records: Vec<Record>,
    malformed: bool,
}

/// Electron also compares the file id and change time, which `std` does not offer.
#[derive(PartialEq)]
struct Signature {
    size: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
}

impl Signature {
    fn of(meta: &Metadata) -> Self {
        Self {
            size: meta.len(),
            modified: meta.modified().ok(),
            created: meta.created().ok(),
        }
    }
}

struct Record {
    /// Request id and message id: copies of one answer share both.
    id: (Box<str>, Box<str>),
    time: i64,
    tokens: u64,
}

enum Line {
    Usage(Record),
    /// Valid JSON that carries no usage.
    Other,
    Malformed,
}

/// A JSON object whose values are still text. The conversation in a record is
/// never decoded: it is not needed, and it can hold half an emoji, which
/// `JSON.parse` accepts and serde_json does not.
type Object<'a> = HashMap<String, &'a RawValue>;

fn object(raw: &RawValue) -> Option<Object<'_>> {
    serde_json::from_str(raw.get()).ok()
}

fn string(raw: Option<&&RawValue>) -> Option<Box<str>> {
    serde_json::from_str(raw?.get()).ok()
}

/// A missing count is 0; anything but a whole number from 0 up is `None`.
fn count(usage: &Object, key: &str) -> Option<u64> {
    let Some(raw) = usage.get(key) else {
        return Some(0);
    };
    let n: f64 = serde_json::from_str(raw.get()).ok()?;
    (n.fract() == 0.0 && (0.0..=MAX_SAFE_INTEGER).contains(&n)).then_some(n as u64)
}

fn record(entry: &Object, message: &Object, usage: &RawValue) -> Option<Record> {
    let id = string(message.get("id")).filter(|id| !id.is_empty())?;
    let time = OffsetDateTime::parse(&string(entry.get("timestamp"))?, &Rfc3339).ok()?;
    let usage = object(usage)?;
    let mut tokens = 0;
    for key in [
        "input_tokens",
        "output_tokens",
        "cache_creation_input_tokens",
        "cache_read_input_tokens",
    ] {
        tokens += count(&usage, key)?;
    }
    (tokens as f64 <= MAX_SAFE_INTEGER).then(|| Record {
        id: (string(entry.get("requestId")).unwrap_or_default(), id),
        time: ms(time),
        tokens,
    })
}

fn parse_line(line: &str) -> Line {
    let Ok(entry) = serde_json::from_str::<Object>(line) else {
        let valid = serde_json::from_str::<IgnoredAny>(line).is_ok();
        return if valid { Line::Other } else { Line::Malformed };
    };
    if string(entry.get("type")).as_deref() != Some("assistant") {
        return Line::Other;
    }
    let Some(message) = entry.get("message").and_then(|raw| object(raw)) else {
        return Line::Other;
    };
    let Some(usage) = message.get("usage") else {
        return Line::Other;
    };
    record(&entry, &message, usage).map_or(Line::Malformed, Line::Usage)
}

fn read_file(path: &Path, signature: Signature) -> io::Result<SessionFile> {
    let mut file = SessionFile {
        signature,
        records: Vec::new(),
        malformed: false,
    };
    let mut reader = BufReader::with_capacity(64 * 1024, File::open(path)?);
    let mut bytes = Vec::new();
    while reader.read_until(b'\n', &mut bytes)? > 0 {
        let text = String::from_utf8_lossy(&bytes);
        // Node's line reader also ends a line at a lone carriage return.
        for line in text.split('\r') {
            if line
                .trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
                .is_empty()
            {
                continue;
            }
            match parse_line(line) {
                Line::Usage(record) => file.records.push(record),
                Line::Other => {}
                Line::Malformed => file.malformed = true,
            }
        }
        bytes.clear();
    }
    file.records.shrink_to_fit();
    Ok(file)
}

fn files_in(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files_in(&entry.path(), files)?;
        } else if kind.is_file() && entry.file_name().to_string_lossy().ends_with(".jsonl") {
            files.push(entry.path());
        }
    }
    Ok(())
}

/// Every session file, in the order of JavaScript's string sort: of two copies
/// with the same time, the one read last counts.
fn session_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    if fs::symlink_metadata(root)?.is_symlink() {
        return Err(io::Error::other("Linked projects folder"));
    }
    let mut files = Vec::new();
    files_in(root, &mut files)?;
    files.sort_by_cached_key(|file| {
        let name = file.to_string_lossy();
        name.encode_utf16().collect::<Vec<_>>()
    });
    Ok(files)
}

fn ms(time: OffsetDateTime) -> i64 {
    (time.unix_timestamp_nanos() / 1_000_000) as i64
}

/// The local time zone's distance from UTC at this moment, in ms.
fn offset_at(ms: i64) -> i64 {
    OffsetDateTime::from_unix_timestamp(ms.div_euclid(1000))
        .ok()
        .and_then(|time| UtcOffset::local_offset_at(time).ok())
        .map_or(0, |offset| i64::from(offset.whole_seconds()) * 1000)
}

/// The start of the local day that `now` is in. When the clocks change at
/// midnight, this picks the same moment as JavaScript's `setHours(0, 0, 0, 0)`.
fn local_midnight(now: i64) -> i64 {
    // The day's midnight if local time were UTC.
    let day = (now + offset_at(now)).div_euclid(DAY) * DAY;
    let (before, after) = (offset_at(day - DAY), offset_at(day + DAY));
    if offset_at(day - before) != before && offset_at(day - after) == after {
        day - after
    } else {
        day - before
    }
}

pub fn read_sessions(home: &Path, cache: &mut SessionCache, now: i64) -> Sessions {
    let paths = match session_files(&home.join("projects")) {
        Ok(paths) => paths,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Sessions::without_stats(State::Missing, NO_RECORDS);
        }
        Err(_) => {
            return Sessions::without_stats(
                State::Error,
                "Could not read Claude session files. Press Refresh",
            );
        }
    };
    if cache.home != home {
        *cache = SessionCache {
            home: home.to_owned(),
            files: HashMap::new(),
        };
    }

    let found = !paths.is_empty();
    let mut previous = std::mem::take(&mut cache.files);
    let mut failed = false;
    let mut files = Vec::with_capacity(paths.len());
    for path in paths {
        // Not the folder listing's copy: Windows updates that one late.
        let Ok(meta) = fs::symlink_metadata(&path) else {
            failed = true;
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let signature = Signature::of(&meta);
        let known = previous
            .remove(&path)
            .filter(|file| file.signature == signature);
        match known.map_or_else(|| read_file(&path, signature), Ok) {
            Ok(file) => {
                failed |= file.malformed;
                files.push((path, file));
            }
            Err(_) => failed = true,
        }
    }
    let sessions = total(&files, found, failed, now);
    cache.files = files.into_iter().collect();
    sessions
}

const NO_RECORDS: &str = "No local token records yet. Run a Claude Code turn";

fn total(files: &[(PathBuf, SessionFile)], found: bool, failed: bool, now: i64) -> Sessions {
    let mut seen: HashMap<&(Box<str>, Box<str>), &Record> = HashMap::new();
    let records = files.iter().flat_map(|(_, file)| &file.records);
    for record in records.filter(|record| record.time <= now) {
        let latest = seen.entry(&record.id).or_insert(record);
        if record.time >= latest.time {
            *latest = record;
        }
    }
    if seen.is_empty() && failed {
        return Sessions::without_stats(
            State::Error,
            "Could not read Claude usage records. Press Refresh",
        );
    }
    if seen.is_empty() && !found {
        return Sessions::without_stats(State::Missing, NO_RECORDS);
    }

    let since = |start: i64| -> f64 {
        let records = seen.values().filter(|record| record.time >= start);
        records.map(|record| record.tokens as f64).sum()
    };
    let month = since(now - 30 * DAY);
    let stat = |label, tokens| Stat {
        label,
        value: compact_number(tokens),
    };
    Sessions {
        state: if failed { State::Stale } else { State::Ok },
        stats: Some(vec![
            stat("Today", since(local_midnight(now))),
            stat("7 days", since(now - 7 * DAY)),
            stat("30 days", month),
        ]),
        updated_at: seen
            .values()
            .map(|record| record.time)
            .max()
            .filter(|time| *time > 0),
        message: if failed {
            "Some local records could not be read. Press Refresh"
        } else if month > 0.0 {
            "Recorded tokens, including cache reads and writes"
        } else {
            "No activity in the last 30 days"
        },
    }
}
