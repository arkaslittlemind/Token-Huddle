//! The memory that the readers need for a large history. Both readers run for
//! every card at the same time, so what one card holds counts more than once.
//! The limits come from the release gate (GitHub issues 15 and 51).

use std::{
    alloc::{GlobalAlloc, Layout, System},
    fmt::Write,
    fs,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering::Relaxed},
    },
};

use huddle_core::providers::{
    Account, Cache, Context, Options, Provider, claude::Claude, opencode::OpenCode,
};
use serde_json::{Value, json};

struct Counting;

static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
/// The counters see every thread, so the tests take turns.
static TURN: Mutex<()> = Mutex::new(());

// SAFETY: passes every call on to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let now = NOW.fetch_add(layout.size(), Relaxed) + layout.size();
        PEAK.fetch_max(now, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        NOW.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

const MESSAGES: usize = 20_000;
const AT: i64 = 1_795_000_000_000;

fn read(provider: &dyn Provider, home: &Path, cache: &mut Cache) -> Value {
    let options = Options::from_iter([("home".to_owned(), json!(home))]);
    let context = Context {
        account: Account {
            options: &options,
            key: "card",
            data_dir: home,
            platform: "windows",
        },
        local_only: true,
        force: false,
        now: AT + 1000,
    };
    provider.read(&context, cache).unwrap()
}

/// The most bytes in use during `work`, and the bytes it leaves in use, for each message.
fn per_message<T>(work: impl FnOnce() -> T) -> (T, usize, usize) {
    let before = NOW.load(Relaxed);
    PEAK.store(before, Relaxed);
    let result = work();
    let each = |bytes: usize| bytes.saturating_sub(before) / MESSAGES;
    (result, each(PEAK.load(Relaxed)), each(NOW.load(Relaxed)))
}

#[test]
fn a_large_opencode_database_is_not_held_in_memory() {
    let _turn = TURN.lock();
    let home = tempfile::tempdir().unwrap();
    let db = rusqlite::Connection::open(home.path().join("opencode.db")).unwrap();
    db.execute_batch(&format!(
        "create table message (id text primary key, time_created integer, data text);
         create table session_message (id text primary key, time_created integer, type text, data text);
         with recursive n(i) as (select 1 union all select i + 1 from n where i < {MESSAGES})
         insert into message select printf('msg_%026d', i), {AT},
             '{{\"role\":\"assistant\",\"modelID\":\"claude-opus-5-6\",\"tokens\":{{\"input\":10,\"output\":5}}}}' from n;
         insert into session_message select id, time_created, 'assistant', data from message;"
    ))
    .unwrap();
    drop(db);

    let mut cache = Cache::default();
    let (reading, peak, _) = per_message(|| read(&OpenCode::LOCAL, home.path(), &mut cache));

    // 20,000 messages of 15 tokens, each in both tables.
    assert_eq!(reading["stats"][2]["value"], "300k");
    assert!(peak <= 160, "{peak} bytes for each message");
}

#[test]
fn the_records_of_a_large_claude_history_stay_small() {
    let _turn = TURN.lock();
    let home = tempfile::tempdir().unwrap();
    let mut lines = String::new();
    for i in 0..MESSAGES {
        writeln!(
            lines,
            r#"{{"type":"assistant","timestamp":"2026-11-18T09:00:00Z","requestId":"req_{i:024}","message":{{"id":"msg_{i:024}","usage":{{"input_tokens":10,"output_tokens":5}}}}}}"#
        )
        .unwrap();
    }
    fs::create_dir(home.path().join("projects")).unwrap();
    fs::write(home.path().join("projects/session.jsonl"), lines).unwrap();

    let mut cache = Cache::default();
    let (reading, peak, kept) = per_message(|| read(&Claude, home.path(), &mut cache));

    assert_eq!(reading["stats"][2]["value"], "300k");
    assert!(kept <= 40, "{kept} bytes kept for each record");
    assert!(peak <= 130, "{peak} bytes for each record");
}
