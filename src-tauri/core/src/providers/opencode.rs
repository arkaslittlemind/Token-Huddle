//! OpenCode usage. Ported from src/main/providers/opencode.js.
//!
//! OpenCode is a harness over many model providers, so there is no single quota
//! to report. What it does keep is a local SQLite database with the tokens and
//! cost of every assistant message. This reads that database (read only) and
//! reports token use for today, the last 7 days and the last 30 days.

use std::{
    collections::{HashMap, hash_map::Entry},
    env,
    path::{Path, PathBuf},
    time::Duration,
};

use rusqlite::{Connection, OpenFlags, Statement, types::ValueRef};
use serde_json::{Value, json};

use super::{
    Cache, Context, Options, Provider, Stat, State,
    util::{
        DAY, MAX_SAFE_INTEGER, compact_number, fingerprint, number, start_of_day, to_fixed,
        utc_offset,
    },
};

/// Old (v1) and current (v2) message tables, with what makes a row an
/// assistant message. Both are read, de-duplicated by id.
const TABLES: [(&str, &str); 2] = [
    ("message", "json_extract(data,'$.role') = 'assistant'"),
    ("session_message", "type = 'assistant'"),
];

pub struct OpenCode {
    /// The local time zone's distance from UTC at a moment, both in ms. It
    /// decides where a day starts.
    pub utc_offset: fn(i64) -> i64,
}

impl OpenCode {
    /// With this machine's time zone.
    pub const LOCAL: Self = Self { utc_offset };
}

impl Provider for OpenCode {
    fn id(&self) -> &str {
        "opencode"
    }

    fn name(&self) -> &str {
        "OpenCode"
    }

    fn accent(&self) -> &str {
        "#3d9bd1"
    }

    fn about(&self) -> &str {
        "Read from OpenCode's local database."
    }

    fn detect(&self, options: &Options) -> bool {
        db_path(options).exists()
    }

    fn read(&self, context: &Context, _cache: &mut Cache) -> Result<Value, String> {
        let options = context.account.options;
        let file = db_path(options);
        if !file.exists() {
            let message = if home(options).is_some() {
                "No OpenCode data was found in this account's folder. Remove this card in Settings, or add the folder again"
            } else {
                "OpenCode not found. Install OpenCode, or hide this card in Settings"
            };
            return Ok(without_numbers(State::Missing, message));
        }
        Ok(match read_messages(&file, context.now - 30 * DAY) {
            Ok(messages) => self.reading(&messages, context.now),
            Err(_) => without_numbers(
                State::Error,
                "Could not read the OpenCode database. Press Refresh, or restart OpenCode if it keeps failing",
            ),
        })
    }
}

fn home(options: &Options) -> Option<&str> {
    let home = options.get("home").and_then(Value::as_str);
    home.filter(|home| !home.is_empty())
}

fn db_path(options: &Options) -> PathBuf {
    if let Some(home) = home(options) {
        return Path::new(home).join("opencode.db");
    }
    env::var_os("XDG_DATA_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = env::home_dir().unwrap_or_default();
            home.join(".local").join("share")
        })
        .join("opencode")
        .join("opencode.db")
}

fn without_numbers(state: State, message: &str) -> Value {
    json!({ "state": state, "message": message, "windows": [] })
}

// ----------------------------------------------------------- the database

/// A value as JavaScript gets it from the database. The totals are added as
/// JavaScript adds them, where a count written as text joins on as text.
#[derive(Debug, Clone, PartialEq)]
enum Cell {
    Null,
    Number(f64),
    /// Rare, and behind one thin pointer: a `String` or `Box<str>` here would
    /// make every number half as large again.
    #[allow(clippy::box_collection)]
    Text(Box<String>),
}

impl Cell {
    /// Fails for a whole number that JavaScript cannot hold, as Node does.
    fn read(value: ValueRef) -> Result<Self, String> {
        Ok(match value {
            ValueRef::Integer(n) if n.unsigned_abs() > MAX_SAFE_INTEGER as u64 => {
                return Err(format!("{n} is too large"));
            }
            ValueRef::Integer(n) => Self::Number(n as f64),
            ValueRef::Real(n) => Self::Number(n),
            ValueRef::Text(text) => {
                Self::Text(Box::new(String::from_utf8_lossy(text).into_owned()))
            }
            ValueRef::Null | ValueRef::Blob(_) => Self::Null,
        })
    }

    /// `value || 0`
    fn or_zero(&self) -> Self {
        match self {
            Self::Text(text) if !text.is_empty() => self.clone(),
            Self::Number(n) if !n.is_nan() => self.clone(),
            _ => Self::Number(0.0),
        }
    }

    /// `this + other`
    fn plus(&self, other: &Self) -> Self {
        match (self, other) {
            (Self::Number(a), Self::Number(b)) => Self::Number(a + b),
            _ => Self::Text(Box::new(format!("{}{}", self.text(), other.text()))),
        }
    }

    fn text(&self) -> String {
        match self {
            Self::Null => String::new(),
            Self::Number(n) => n.to_string(),
            Self::Text(text) => text.to_string(),
        }
    }

    fn number(&self) -> f64 {
        match self {
            Self::Null => 0.0,
            Self::Number(n) => *n,
            Self::Text(text) => text.trim().parse().unwrap_or(f64::NAN),
        }
    }
}

struct Message {
    at: f64,
    tokens: Cell,
    cost: f64,
    /// The place in [`Messages::models`].
    model: usize,
}

/// The assistant messages in the order they were found.
#[derive(Default)]
struct Messages {
    list: Vec<Message>,
    /// The place in `list` of each id.
    places: HashMap<u64, usize>,
    /// Without the repeats: messages in a row mostly have the same model.
    models: Vec<Cell>,
}

impl Messages {
    /// A later copy of a message takes the place of the earlier one.
    fn add(&mut self, id: &str, message: Message) {
        match self.places.entry(fingerprint(id)) {
            Entry::Occupied(place) => self.list[*place.get()] = message,
            Entry::Vacant(place) => {
                place.insert(self.list.len());
                self.list.push(message);
            }
        }
    }

    fn model(&mut self, model: Cell) -> usize {
        if self.models.last() != Some(&model) {
            self.models.push(model);
        }
        self.models.len() - 1
    }
}

/// The assistant messages since a moment. The current table's copy of a
/// message takes the place of the old table's.
fn read_messages(file: &Path, since: i64) -> rusqlite::Result<Messages> {
    // Without `SQLITE_OPEN_URI`: a `?` or `#` in a folder name is just a name.
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(file, flags)?;
    // A refresh never waits for a locked database; rusqlite's default is 5 s per table.
    db.busy_timeout(Duration::ZERO)?;
    let mut messages = Messages::default();
    let mut read = Vec::new();
    for (table, is_assistant) in TABLES {
        // Missing in this OpenCode version: skip the table.
        let Ok(mut table) = db.prepare(&query(table, is_assistant)) else {
            continue;
        };
        if add_table(&mut table, since, &mut messages).is_ok() {
            read.push(table);
            continue;
        }
        // Half a table is never counted. Reading the others again is rare, and
        // holding every table on its own would need far more memory.
        messages = Messages::default();
        for table in &mut read {
            if add_table(table, since, &mut messages).is_err() {
                return Ok(Messages::default());
            }
        }
    }
    Ok(messages)
}

fn query(table: &str, is_assistant: &str) -> String {
    format!(
        "select id, time_created,
                json_extract(data,'$.tokens.input'),
                json_extract(data,'$.tokens.output'),
                json_extract(data,'$.tokens.reasoning'),
                json_extract(data,'$.cost'),
                coalesce(json_extract(data,'$.modelID'), json_extract(data,'$.model.id'))
           from {table}
          where time_created >= ? and {is_assistant}"
    )
}

/// Fails at a row that cannot be read, after adding the rows before it.
fn add_table(table: &mut Statement, since: i64, messages: &mut Messages) -> Result<(), String> {
    let text = |error: rusqlite::Error| error.to_string();
    let mut rows = table.query([since]).map_err(text)?;
    while let Some(row) = rows.next().map_err(text)? {
        let cell = |index| Cell::read(row.get_ref(index).map_err(text)?);
        let (input, output, reasoning) = (cell(2)?, cell(3)?, cell(4)?);
        let message = Message {
            at: cell(1)?.number(),
            tokens: (input.or_zero())
                .plus(&output.or_zero())
                .plus(&reasoning.or_zero()),
            cost: cell(5)?.or_zero().number(),
            model: messages.model(cell(6)?),
        };
        messages.add(&cell(0)?.text(), message);
    }
    Ok(())
}

// ------------------------------------------------------------- the reading

impl OpenCode {
    fn reading(&self, messages: &Messages, now: i64) -> Value {
        let midnight = |at| start_of_day(at, self.utc_offset);
        let today = midnight(now) as f64;
        let week = (now - 7 * DAY) as f64;
        let spark_start = midnight(now - 6 * DAY);

        let zero = || Cell::Number(0.0);
        let [mut in_today, mut in_week, mut in_month] = [zero(), zero(), zero()];
        let mut spark: [Cell; 7] = std::array::from_fn(|_| zero());
        let mut cost = 0.0;
        let mut latest: Option<&Message> = None;

        for message in &messages.list {
            let add = |total: &mut Cell| *total = total.plus(&message.tokens);
            let at = message.at;
            add(&mut in_month);
            cost += message.cost;
            if at >= week {
                add(&mut in_week);
            }
            if at >= today {
                add(&mut in_today);
            }
            if at >= spark_start as f64 {
                // Rounded, because a day is 23 or 25 hours when the clocks change.
                let days = (midnight(at as i64) - spark_start) as f64 / DAY as f64;
                add(&mut spark[(days + 0.5).min(6.0) as usize]);
            }
            if latest.is_none_or(|latest| at > latest.at) {
                latest = Some(message);
            }
        }

        let stat = |label, total: &Cell| Stat {
            label,
            value: compact_number(total.number()),
        };
        let mut stats = vec![
            stat("Today", &in_today),
            stat("7 days", &in_week),
            stat("30 days", &in_month),
        ];
        if cost > 0.0 {
            stats.push(Stat {
                label: "30d cost",
                value: format!("${}", to_fixed(cost, 2)),
            });
        }
        let bars = spark.iter().map(|bar| match bar {
            Cell::Number(n) => number(*n),
            // As in Electron, the bar of a day with a count in text stays empty.
            _ => json!(0),
        });
        let model = latest.map_or(Cell::Null, |latest| messages.models[latest.model].clone());
        json!({
            "state": State::Ok,
            "source": "local",
            "via": "OpenCode database",
            "updatedAt": latest.map(|latest| number(latest.at)),
            "windows": [],
            "stats": stats,
            "spark": bars.collect::<Vec<_>>(),
            "message": match model.or_zero() {
                Cell::Number(0.0) => "No activity in the last 30 days".into(),
                model => format!("{} · tokens used, no quota to read", model.text()),
            },
        })
    }
}
