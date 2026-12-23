# Run a local lookup and a usage scan

The examples use synthetic data and the two [workspace crates](API_REFERENCE.md) built from this repository.
Run the shell commands from the repository root with the default Cargo target directory.
Save the two Rust blocks as `lookup.rs` and `usage.rs` in a scratch directory.

## Look up a phone number

The window title contains a service number. The question uses a different word.
This example checks the normalized answer, number of sightings and source timestamp.

```rust
use sister_core::{Db, FocusEvent, FocusKind, FocusSnapshot, SCHEMA_VERSION, VERSION};
use sister_core::answer::answers;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut db = Db::open_in_memory()?;
    let session = db.start_session("fixture", VERSION)?;
    db.insert_focus(session, &FocusEvent {
        ts: 1_700_000_000_000,
        kind: FocusKind::Focus,
        snapshot: FocusSnapshot {
            window_title: Some("客服 0800-080-123".into()),
            ..Default::default()
        },
    })?;
    let found = answers(&db, "電話", 5)?;
    assert_eq!(found.items.len(), 1);
    let item = &found.items[0];
    assert_eq!(item.latest.normalized, "+886800080123");
    assert_eq!(item.sightings, 1);
    assert!(!found.truncated);
    println!("Schema {SCHEMA_VERSION}, source time {}", item.latest.ts);
    Ok(())
}
```

## Read one session directory

Supply an absolute path. A missing count stays unknown. A damaged line marks the scan
as partial, while the previous readable count remains available.

```rust
use sister_usage::{ConfiguredSessionAdapter, LocalUsageAdapter, Measured};

fn main() -> Result<(), String> {
    let dir = std::env::args().nth(1).ok_or("Expected a session directory")?;
    let report = ConfiguredSessionAdapter::from_config(true, &dir).report();
    if let Some(reason) = report.error {
        return Err(reason);
    }
    if !report.scan_complete {
        println!("Partial scan");
    }
    for row in report.products {
        let count = match row.observed_tokens {
            Measured::Observed(value) => value.get().to_string(),
            Measured::Unknown => "unknown".to_owned(),
        };
        println!("{:?} observed {count}", row.product);
    }
    Ok(())
}
```

## Build and run

Set `sample` to the directory containing the two example files. The fixture directory
is new on each run. Neither example reads personal sessions or calls a model.

```bash
sample=/absolute/path/to/examples
cargo build --locked -p sister-core -p sister-usage
for example in lookup usage; do
  rustc --edition 2024 -L dependency=target/debug/deps \
    --extern sister_core=target/debug/libsister_core.rlib \
    --extern sister_usage=target/debug/libsister_usage.rlib \
    "$sample/$example.rs" -o "$sample/$example"
done
"$sample/lookup"
sessions=$(mktemp -d)
echo '{"type":"token_count","info":{"total_token_usage":{"total_tokens":17}}}' > "$sessions/a.jsonl"
"$sample/usage" "$sessions"
echo '{' >> "$sessions/a.jsonl"
"$sample/usage" "$sessions"
```

The lookup prints a schema number and the source time `1700000000000`.
The first scan prints `Codex observed 17`. The second also prints `Partial scan`.

## Scan timing

[`scan_timing`](../crates/sister-usage/examples/scan_timing.rs) times the session reader on a
fixture it generates. It writes four synthetic Codex session files (6,995,208 bytes in total)
to a new temporary directory, scans the directory once untimed and eight times timed, prints the
median time per scan and the report, then removes the directory.

```bash
cargo run --release -p sister-usage --example scan_timing
```

The table compares two release builds of that example: the reader in `v0.1.0-alpha.171` and the
reader at `254eb999`. They ran on one x86-64 Linux machine that was also running other jobs. One
warm-up pair of runs was discarded. Eleven more pairs alternated which build ran first. Each time
is the median of the eleven per-run medians. Every run printed the same report.

| Median per scan in `v0.1.0-alpha.171` | Median per scan at `254eb999` | Time saved |
| ---: | ---: | ---: |
| 22.286 ms | 16.037 ms | 28.0% |

The comparison was run three times in a row. The table shows the first run; the other two saved
29.2% and 28.5%.

The earlier figure comes from the same example file, built in a worktree of that tag:

```bash
git worktree add ../sister-before v0.1.0-alpha.171
mkdir ../sister-before/crates/sister-usage/examples
cp crates/sister-usage/examples/scan_timing.rs ../sister-before/crates/sister-usage/examples/
cargo run --release --manifest-path ../sister-before/Cargo.toml -p sister-usage --example scan_timing
git worktree remove --force ../sister-before
```

Each scan finds the four files and parses every line as JSON. The example scans the files straight
after writing them and does not clear the operating system's file cache. The fixture has no
damaged line, overlong line or skipped file, and the example stops if a scan is partial. The
[reader tests](../crates/sister-usage/src/sessions.rs) cover a cut JSON prefix, long lines,
directory limits and quota timestamps.
