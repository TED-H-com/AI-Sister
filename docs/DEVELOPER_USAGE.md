# Run a local lookup and a usage scan

Both examples use synthetic data and the [workspace APIs](API_REFERENCE.md).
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

On Linux, release builds of the reader before buffering (`8d834642`) and after
the scan fixes (`c2dff805`) processed the same four synthetic Codex JSONL files
(7,602,320 bytes in total). Each timed batch scanned the directory eight times.
One warm-up pair was discarded. Eleven more pairs alternated which build ran first.
Every report matched, including unknown fields and scan counters.

| Median per scan before | Median per scan after | Time saved |
| ---: | ---: | ---: |
| 13.726 ms | 6.332 ms | 53.9% |

This measures parsing and discovery on a warm local filesystem. It excludes model latency,
screen capture and OCR. The [reader tests](../crates/sister-usage/src/sessions.rs) also cover
a cut JSON prefix, long lines, directory limits and quota timestamps.
