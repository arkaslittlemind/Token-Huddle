//! Claude Code's `settings.json`. It is the user's file, so a change to its
//! status line leaves everything else as Electron's `JSON.parse` and
//! `JSON.stringify` do: the same order and the same indent. `serde_json`'s own
//! map sorts the keys, so the text is taken apart and written again here.

use std::{
    collections::hash_map::RandomState,
    fmt,
    fs::{self, File},
    hash::BuildHasher,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{
    Deserialize, Deserializer, Serialize,
    de::{MapAccess, Visitor},
};
use serde_json::{Map, Value, value::RawValue};

const STATUS_LINE: &str = "statusLine";

/// What Connect adds, in the order in which it is written.
#[derive(Serialize)]
pub struct Additions {
    #[serde(rename = "statusLine")]
    pub status_line: StatusLine,
}

#[derive(Serialize)]
pub struct StatusLine {
    pub r#type: &'static str,
    pub command: String,
}

/// Windows separators, as Electron shows the path.
pub fn path(home: &Path) -> PathBuf {
    home.join("settings.json").components().collect()
}

pub fn backup_path(home: &Path) -> PathBuf {
    path(home).with_file_name("settings.json.token-huddle-backup")
}

/// The file as it was read.
pub struct Settings {
    home: PathBuf,
    /// `None` when there is no file yet.
    original: Option<Vec<u8>>,
    /// The JSON in it, without a byte order mark.
    text: String,
    values: Map<String, Value>,
}

impl Settings {
    /// A missing file is an empty object.
    pub fn load(home: &Path) -> io::Result<Self> {
        let original = match fs::read(path(home)) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let text = String::from_utf8_lossy(original.as_deref().unwrap_or(b"{}"));
        let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned();
        Ok(Self {
            home: home.into(),
            original,
            values: serde_json::from_str(&text)?,
            text,
        })
    }

    pub fn status_line(&self) -> Option<&Value> {
        self.values.get(STATUS_LINE)
    }

    /// Keeps the file as it is now, if there is one.
    pub fn back_up(&self) -> io::Result<()> {
        match &self.original {
            Some(bytes) => fs::write(backup_path(&self.home), bytes),
            None => Ok(()),
        }
    }

    /// Writes the file again with this status line, or without one. It is
    /// replaced only once the new one is complete.
    pub fn save(&self, status_line: Option<&StatusLine>) -> io::Result<()> {
        let text = self.with_status_line(status_line)?;
        let file = path(&self.home);
        // Each RandomState has new random keys.
        let random = RandomState::new().hash_one(&file);
        let temporary = file.with_file_name(format!("settings.json.{random:016x}.tmp"));
        let mut new = File::create_new(&temporary)?;
        let written = new.write_all(text.as_bytes());
        drop(new);
        let saved = written.and_then(|()| fs::rename(&temporary, &file));
        if saved.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        saved
    }

    fn with_status_line(&self, status_line: Option<&StatusLine>) -> serde_json::Result<String> {
        let mut fields = fields(&self.text)?;
        let key = serde_json::to_string(STATUS_LINE)?;
        match status_line {
            Some(line) => set(
                &mut fields,
                key,
                Json::parse(&serde_json::to_string(line)?)?,
            ),
            None => fields.retain(|(name, _)| *name != key),
        }
        let mut out = String::new();
        Json::Object(fields).write(&mut out, "\n", &indent(&self.text));
        out.push('\n');
        Ok(out)
    }
}

/// The indent of the first line that starts with a key or a text, or two
/// spaces. `JSON.stringify` uses at most ten characters.
fn indent(text: &str) -> String {
    let lines = text.split(['\n', '\r', '\u{2028}', '\u{2029}']);
    let mut indents = lines.filter_map(|line| {
        let rest = line.trim_start_matches([' ', '\t']);
        let indent = &line[..line.len() - rest.len()];
        (rest.starts_with('"') && !indent.is_empty()).then_some(indent)
    });
    indents.next().unwrap_or("  ").chars().take(10).collect()
}

/// JSON in its original order. Keys and scalars are kept as JSON text.
enum Json {
    Scalar(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    /// `text` has been read as a `Value` before, so its depth is limited.
    fn parse(text: &str) -> serde_json::Result<Self> {
        Ok(match text.as_bytes().first() {
            Some(b'{') => Self::Object(fields(text)?),
            Some(b'[') => {
                let items: Vec<&RawValue> = serde_json::from_str(text)?;
                let items = items.into_iter().map(|item| Self::parse(item.get()));
                Self::Array(items.collect::<Result<_, _>>()?)
            }
            Some(b'"') => {
                let text: String = serde_json::from_str(text)?;
                Self::Scalar(serde_json::to_string(&text)?)
            }
            Some(b'-' | b'0'..=b'9') => Self::Scalar(number(text)),
            _ => Self::Scalar(text.into()),
        })
    }

    /// `line` is a new line with the indent of the line this value starts on.
    fn write(&self, out: &mut String, line: &str, indent: &str) {
        let inner = format!("{line}{indent}");
        match self {
            Self::Scalar(text) => out.push_str(text),
            Self::Array(items) if items.is_empty() => out.push_str("[]"),
            Self::Object(fields) if fields.is_empty() => out.push_str("{}"),
            Self::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    out.push(if i == 0 { '[' } else { ',' });
                    out.push_str(&inner);
                    item.write(out, &inner, indent);
                }
                out.push_str(line);
                out.push(']');
            }
            Self::Object(fields) => {
                for (i, (key, value)) in fields.iter().enumerate() {
                    out.push(if i == 0 { '{' } else { ',' });
                    out.push_str(&inner);
                    out.push_str(key);
                    out.push_str(": ");
                    value.write(out, &inner, indent);
                }
                out.push_str(line);
                out.push('}');
            }
        }
    }
}

/// As in a JavaScript object, a key that is there already keeps its place.
fn set(fields: &mut Vec<(String, Json)>, key: String, value: Json) {
    match fields.iter_mut().find(|(name, _)| *name == key) {
        Some(field) => field.1 = value,
        None => fields.push((key, value)),
    }
}

fn fields(object: &str) -> serde_json::Result<Vec<(String, Json)>> {
    struct Entries<'a>(Vec<(String, &'a RawValue)>);

    impl<'de> Deserialize<'de> for Entries<'de> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct InOrder;
            impl<'de> Visitor<'de> for InOrder {
                type Value = Entries<'de>;
                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("an object")
                }
                fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                    let mut entries = Vec::new();
                    while let Some(entry) = map.next_entry()? {
                        entries.push(entry);
                    }
                    Ok(Entries(entries))
                }
            }
            deserializer.deserialize_map(InOrder)
        }
    }

    let Entries(entries) = serde_json::from_str(object)?;
    let mut fields = Vec::new();
    for (key, value) in entries {
        let value = Json::parse(value.get())?;
        set(&mut fields, serde_json::to_string(&key)?, value);
    }
    Ok(fields)
}

/// A number as JavaScript writes it, for example `1.0` as `1`. One that
/// JavaScript would change, such as an integer with 20 digits, stays as it is.
fn number(text: &str) -> String {
    let parsed = text.parse::<f64>().ok();
    match parsed.and_then(|n| decimal(&format!("{n:e}"))) {
        Some(ours) if decimal(text).as_ref() == Some(&ours) => ours.to_string(),
        _ => text.into(),
    }
}

/// The value 0.`digits` × 10^`point`, with no zeros around the digits.
#[derive(PartialEq)]
struct Decimal {
    negative: bool,
    digits: String,
    point: i64,
}

fn decimal(text: &str) -> Option<Decimal> {
    let (mantissa, exponent) = text.split_once(['e', 'E']).unwrap_or((text, "0"));
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let unsigned = whole.trim_start_matches('-');
    let all = format!("{unsigned}{fraction}");
    let digits = all.trim_start_matches('0');
    if digits.is_empty() {
        // JavaScript has no text for a negative zero.
        return Some(Decimal {
            negative: false,
            digits: "0".into(),
            point: 1,
        });
    }
    let point = unsigned.len() as i64 - (all.len() - digits.len()) as i64;
    Some(Decimal {
        negative: whole.starts_with('-'),
        digits: digits.trim_end_matches('0').into(),
        point: point.checked_add(exponent.parse().ok()?)?,
    })
}

/// `Number.prototype.toString`.
impl fmt::Display for Decimal {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self { digits, point, .. } = self;
        let zeros = |n: i64| "0".repeat(n as usize);
        let count = digits.len() as i64;
        if self.negative {
            f.write_str("-")?;
        }
        match *point {
            n if n > 21 || n <= -6 => {
                let (first, rest) = digits.split_at(1);
                let dot = if rest.is_empty() { "" } else { "." };
                write!(f, "{first}{dot}{rest}e{:+}", n - 1)
            }
            n if n >= count => write!(f, "{digits}{}", zeros(n - count)),
            n if n > 0 => {
                let (whole, fraction) = digits.split_at(n as usize);
                write!(f, "{whole}.{fraction}")
            }
            n => write!(f, "0.{}{digits}", zeros(-n)),
        }
    }
}
