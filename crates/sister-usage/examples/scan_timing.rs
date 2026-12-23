//! Times the local session reader on a synthetic fixture.
//!
//! ```text
//! cargo run --release -p sister-usage --example scan_timing
//! ```
//!
//! Writes four Codex-style session files to a new temporary directory, scans it
//! once untimed and then eight times timed (or as many times as the first
//! argument says) through `ConfiguredSessionAdapter`, prints the median time per
//! scan and the report, and removes the directory. The fixture is the same on
//! every run and every platform, so two builds of the reader can be compared:
//! their `report:` lines must be equal before their `median:` lines describe
//! the same work.

use sister_usage::{ConfiguredSessionAdapter, LocalUsageAdapter};
use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const FILES: u32 = 4;
const TURNS_PER_FILE: u32 = 880;
const DEFAULT_SCANS: usize = 8;
const SENTENCE: &str = "Synthetic assistant text for timing only; it stands in for a reply.\\n";

/// Removes the fixture directory when the run ends, including on an error.
struct Fixture {
    dir: PathBuf,
    bytes: usize,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// One session: per turn an assistant message the reader parses and ignores,
/// then a `token_count` event it counts. Every event has its own timestamp.
fn session(file: u32) -> String {
    let day = file + 1;
    let mut out = String::new();
    for turn in 0..TURNS_PER_FILE {
        let (hour, minute, second) = (turn / 3600, turn / 60 % 60, turn % 60);
        let stamp = format!("2026-01-{day:02}T{hour:02}:{minute:02}:{second:02}.000Z");
        let text = SENTENCE.repeat(1 + (turn % 40) as usize);
        let total = (turn + 1) * 1_000 + file;
        let percent = turn % 100;
        writeln!(
            out,
            r#"{{"timestamp":"{stamp}","type":"response_item","payload":{{"type":"message","role":"assistant","content":[{{"type":"output_text","text":"{text}"}}]}}}}"#
        )
        .unwrap();
        writeln!(
            out,
            r#"{{"timestamp":"{stamp}","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":100,"cached_input_tokens":20,"output_tokens":5,"reasoning_output_tokens":0,"total_tokens":{total}}},"last_token_usage":{{"total_tokens":1000}},"model_context_window":258400}},"rate_limits":{{"plan_type":"plus","primary":{{"used_percent":{percent},"window_minutes":300,"resets_at":1783800000}}}}}}}}"#
        )
        .unwrap();
    }
    out
}

fn write_fixture() -> std::io::Result<Fixture> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos());
    let unique = format!("sister-usage-scan-timing-{}-{nanos}", std::process::id());
    let dir = std::env::temp_dir().join(unique);
    fs::create_dir(&dir)?;
    let mut fixture = Fixture { dir, bytes: 0 };
    for file in 0..FILES {
        let day = file + 1;
        let name =
            format!("rollout-2026-01-{day:02}T00-00-00-00000000-0000-4000-8000-{file:012}.jsonl");
        let body = session(file);
        fs::write(fixture.dir.join(name), &body)?;
        fixture.bytes += body.len();
    }
    Ok(fixture)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scans = match std::env::args().nth(1) {
        Some(count) => count.parse().ok().filter(|count| *count > 0),
        None => Some(DEFAULT_SCANS),
    }
    .ok_or("The scan count must be a positive integer")?;

    let fixture = write_fixture()?;
    let root = fixture
        .dir
        .to_str()
        .ok_or("The temporary path is not UTF-8")?;
    let adapter = ConfiguredSessionAdapter::from_config(true, root);

    // A partial scan would time less work than the fixture holds.
    let expected = adapter.report();
    if !expected.scan_complete || expected.files_read != FILES {
        return Err(format!("The fixture was not read in full: {expected:?}").into());
    }
    let mut times = Vec::with_capacity(scans);
    for _ in 0..scans {
        let started = Instant::now();
        let report = adapter.report();
        times.push(started.elapsed());
        if report != expected {
            return Err(format!("Two scans disagree: {report:?} and {expected:?}").into());
        }
    }
    times.sort_unstable();
    let middle = scans / 2;
    let median = if scans.is_multiple_of(2) {
        (times[middle - 1] + times[middle]) / 2
    } else {
        times[middle]
    };

    println!("fixture: {FILES} files, {} bytes", fixture.bytes);
    println!(
        "median: {} us per scan over {scans} scans",
        median.as_micros()
    );
    println!("report: {expected:?}");
    Ok(())
}
