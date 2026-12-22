# Rust API reference

Use [the runnable examples](DEVELOPER_USAGE.md) to try the following interfaces with synthetic data.
The [core exports](../crates/sister-core/src/lib.rs) and [usage exports](../crates/sister-usage/src/lib.rs)
are local Rust interfaces. Running `cargo doc --no-deps -p sister-core -p sister-usage` builds their full signatures.

## From a signal to a cited answer

| Layer | Entry point | What to keep with the result |
| --- | --- | --- |
| L0, observations | [`Signal`, `FocusEvent`, `FrameCapture`](../crates/sister-core/src/model.rs) and [`Db`](../crates/sister-core/src/db.rs) | Keep the source and observation time. A repeated frame can belong to the same sighting. |
| L1, extracted facts | [`extract`](../crates/sister-core/src/facts.rs) and [`answer::answers_during`](../crates/sister-core/src/answer.rs) | Each answer has a `latest` fact and a `sightings` count in the same time range. Check `Answers::truncated` before treating the list as complete. |
| L2, interpretations | [`brain`](../crates/sister-core/src/brain.rs) and [`grounded_answer`](../crates/sister-core/src/grounded_answer.rs) | Preserve evidence references. The configured CLI can receive original screen text when cloud reading is authorized. |
| L3, reviewed state | [`reviewer::L3Write`](../crates/sister-core/src/reviewer.rs) | The reviewer checks evidence before approved state changes. Keep the source trail with derived records. |

`Db::open_in_memory()` gives a new test database. For existing data use
`Db::open_read_only(&path)` for inspection. `Db::open(&path)` can create or migrate a database.
`SCHEMA_VERSION` is an `i32`. `VERSION` is the crate version string.
Use [`Config::db_path`](../crates/sister-core/src/config.rs) with the selected data directory.
`Config::load` reads configuration and `Config::update` edits under the configuration lock.

## Recording and CLI access

[`Consent::allows_recording`](../crates/sister-core/src/consent.rs) checks the recording sheet.
Cloud reading has its own `Consent::cloud_permit()`. Both `brain::spawn_cli` and
`brain::spawn_cli_cancellable` require `CloudAllowed` and `NotStopped`. Use
`SpawnOutcome::completed_the_ask()` when deciding whether a response is usable.

The [provider table](../crates/sister-core/src/provider_cli.rs) defines login and runtime arguments
for Claude Code, Codex, Gemini and Grok. The desktop saves a connection after login and a successful
probe. The [bridge](../crates/sister-cli/src/provider_bridge.rs) passes prompts on stdin or in a
private Grok file. The supervising process owns the outer temporary directory so it can remove the
files even after forced termination. An independently detached Unix process may outlive cancellation.
The supervisor stops waiting for inherited pipes and rejects an incomplete reply. Cancellation cannot
recall data already delivered to a provider.

## Local usage

[`LocalUsageAdapter`](../crates/sister-usage/src/local.rs) is a trait.
`ConfiguredSessionAdapter::from_config(enabled, root)` constructs the session reader.
Use `report()` for every product and scan diagnostics. `read()` selects the primary usage view.

| Field | Interpretation |
| --- | --- |
| `error`, `scan_complete` | Check errors first. A partial scan can still contain usable observations. |
| `files_capped`, `files_skipped_large`, `truncated_lines` | Counts of unread files due to limits, oversized files and overlong lines respectively. A malformed line can make a report partial without increasing these counters. |
| `observed_tokens`, `remaining_tokens` | `Measured::Observed(UsageAmount)` exposes a count via `get()`. Preserve `Measured::Unknown` even when other counts are available. |
| `observed_at_unix_ms`, `quota` | The latest usage event and the quota snapshot can differ in age. An undated file cannot replace a dated snapshot from another file. |

The optional LimitReset board reports global product resets. Its events cannot establish
an individual's remaining tokens. See [the privacy boundaries](PRIVACY.md).
