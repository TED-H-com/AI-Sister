//! Bounded local session JSONL readers for Codex and Claude.
//!
//! The caller supplies an explicit absolute directory. This module never expands
//! `~`, never searches `$HOME`, and never opens auth/credential files. Remaining
//! token quota is not inferred from spent tokens.

use crate::model::{
    LocalAdapterKind, LocalProductUsage, LocalUsageReport, Measured, ProductId, QuotaSnapshot,
    UsageAmount,
};
use crate::{Error, Result};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const MAX_JSONL_FILES: usize = 64;
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_LINE_BYTES: usize = 256 * 1024;
pub const MAX_WALK_DEPTH: u32 = 4;
pub const MAX_TOTAL_BYTES: u64 = 8 * 1024 * 1024;

const AUTH_NAMES: &[&str] = &[
    "auth.json",
    "auth.json.lock",
    "credentials.json",
    "credentials",
    "id_token",
    "access_token",
    "key.json",
    ".credentials.json",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalReadRequest<'a> {
    pub enabled: bool,
    pub root: Option<&'a Path>,
}

pub fn read_sessions(request: LocalReadRequest<'_>) -> LocalUsageReport {
    if !request.enabled {
        return LocalUsageReport::disabled();
    }
    let Some(root) = request.root.filter(|path| !path.as_os_str().is_empty()) else {
        return LocalUsageReport::error(true, "已開啟本機用量，但還沒指定 session JSONL 目錄。");
    };
    match read_configured_root(root) {
        Ok(report) => report,
        Err(error) => LocalUsageReport::error(true, &error.to_string()),
    }
}

fn read_configured_root(root: &Path) -> Result<LocalUsageReport> {
    if !root.is_absolute() {
        return Err(Error::LocalPathNotAbsolute);
    }
    let canonical = fs::canonicalize(root).map_err(|_| Error::LocalPathMissing)?;
    if !canonical.is_dir() {
        return Err(Error::LocalPathMissing);
    }
    let mut skips = WalkSkips::default();
    let mut files = BinaryHeap::new();
    collect_jsonl(&canonical, 0, &mut files, &mut skips)?;
    let files = files.into_sorted_vec();
    let files_found = (files.len() as u32).saturating_add(skips.capped);
    let files_capped = skips.capped;

    let mut bytes_budget = MAX_TOTAL_BYTES;
    let mut files_read = 0_u32;
    let mut files_skipped_large = 0_u32;
    let mut truncated_lines = 0_u32;
    let mut incomplete_file = false;
    let mut codex = ProductAcc::new(ProductId::Codex, "codex-session-jsonl");
    let mut claude = ProductAcc::new(ProductId::Claude, "claude-session-jsonl");

    for file in &files {
        let (opened, size) = open_jsonl_file(&file.path)?;
        if size > MAX_FILE_BYTES {
            files_skipped_large += 1;
            continue;
        }
        if bytes_budget == 0 {
            incomplete_file = true;
            break;
        }
        let scan = parse_jsonl_file(opened, &mut bytes_budget, &mut codex, &mut claude)?;
        truncated_lines += scan.truncated_lines;
        if scan.hit_file_cap || scan.malformed {
            incomplete_file = true;
        }
        files_read += 1;
        codex.flush_file();
        claude.flush_file();
    }

    let mut products = Vec::new();
    if let Some(row) = codex.finish() {
        products.push(row);
    }
    if let Some(row) = claude.finish() {
        products.push(row);
    }
    let unread = files.len().saturating_sub(files_read as usize) as u32;
    let files_capped = files_capped.saturating_add(unread.saturating_sub(files_skipped_large));
    // Auth files are refused on purpose. They stay out of `scan_complete` and
    // are reported on their own counter. Depth and symlink skips can hide a
    // session file, so those make the scan partial. Dot-prefixed names are
    // never opened. Only a dot-prefixed directory (not entered) or a
    // dot-prefixed `.jsonl` file can hide a session, so only those clear
    // `scan_complete`. Any other dot-prefixed file is still not read and still
    // counted, and does not by itself make the scan partial.
    let scan_complete = files_capped == 0
        && files_skipped_large == 0
        && truncated_lines == 0
        && !incomplete_file
        && skips.deep == 0
        && skips.symlink == 0
        && skips.hidden_maybe_session == 0;

    Ok(LocalUsageReport {
        enabled: true,
        configured: true,
        products,
        skipped_auth_files: skips.auth,
        files_skipped_deep: skips.deep,
        files_skipped_symlink: skips.symlink,
        files_skipped_hidden: skips.hidden,
        files_found,
        files_read,
        files_skipped_large,
        files_capped,
        truncated_lines,
        scan_complete,
        error: None,
        adapter: LocalAdapterKind::ConfiguredSessions,
    })
}

#[derive(Default)]
struct WalkSkips {
    capped: u32,
    auth: u32,
    deep: u32,
    symlink: u32,
    hidden: u32,
    /// Dot directories and dot `.jsonl` files. Other dot files stay in `hidden` only.
    hidden_maybe_session: u32,
}

// Heap root is the oldest candidate, with deterministic path order for ties.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct FoundFile {
    mtime: Reverse<Option<SystemTime>>,
    path: PathBuf,
}

fn collect_jsonl(
    dir: &Path,
    depth: u32,
    files: &mut BinaryHeap<FoundFile>,
    skips: &mut WalkSkips,
) -> Result<()> {
    if depth > MAX_WALK_DEPTH {
        skips.deep = skips.deep.saturating_add(1);
        return Ok(());
    }
    let entries = fs::read_dir(dir).map_err(|_| Error::LocalIo)?;
    for entry in entries {
        let entry = entry.map_err(|_| Error::LocalIo)?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            skips.hidden = skips.hidden.saturating_add(1);
            let might_hide_session = match entry.file_type() {
                Ok(kind) => kind.is_dir() || name.ends_with(".jsonl"),
                Err(_) => true,
            };
            if might_hide_session {
                skips.hidden_maybe_session = skips.hidden_maybe_session.saturating_add(1);
            }
            continue;
        }
        if is_auth_name(&name) {
            skips.auth = skips.auth.saturating_add(1);
            continue;
        }
        let file_type = entry.file_type().map_err(|_| Error::LocalIo)?;
        if file_type.is_symlink() {
            skips.symlink = skips.symlink.saturating_add(1);
            continue;
        }
        if file_type.is_dir() {
            collect_jsonl(&path, depth + 1, files, skips)?;
            continue;
        }
        if !file_type.is_file() || !name.ends_with(".jsonl") {
            continue;
        }
        let mtime = Reverse(entry.metadata().and_then(|m| m.modified()).ok());
        files.push(FoundFile { path, mtime });
        if files.len() > MAX_JSONL_FILES {
            files.pop();
            skips.capped = skips.capped.saturating_add(1);
        }
    }
    Ok(())
}

fn is_auth_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    AUTH_NAMES.iter().any(|denied| *denied == lower)
        || lower.contains("auth")
        || lower.contains("credential")
        || lower.ends_with(".token")
}

#[cfg(any(windows, test))]
fn is_reparse_point(attributes: u32) -> bool {
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

// 列舉後路徑可能已被替換。開檔時不跟隨連結，也不等 FIFO 的寫入端。
fn open_jsonl_file(path: &Path) -> Result<(File, u64)> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|_| Error::LocalIo)?;
    let meta = file.metadata().map_err(|_| Error::LocalIo)?;
    if !meta.is_file() {
        return Err(Error::LocalIo);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if is_reparse_point(meta.file_attributes()) {
            return Err(Error::LocalIo);
        }
    }
    Ok((file, meta.len()))
}

struct FileScan {
    truncated_lines: u32,
    hit_file_cap: bool,
    malformed: bool,
}

fn parse_jsonl_file(
    file: File,
    bytes_budget: &mut u64,
    codex: &mut ProductAcc,
    claude: &mut ProductAcc,
) -> Result<FileScan> {
    let limit = (*bytes_budget).min(MAX_FILE_BYTES);
    // Bound the underlying reads as well as the longest line allocation.
    let mut reader = BufReader::new((&file).take(limit));
    let mut line = Vec::new();
    let mut truncated_lines = 0;
    let mut malformed = false;
    loop {
        line.clear();
        let n = reader
            .by_ref()
            .take(MAX_LINE_BYTES as u64 + 2)
            .read_until(b'\n', &mut line)
            .map_err(|_| Error::LocalIo)?;
        if n == 0 {
            break;
        }
        if let Some(payload) = line.strip_suffix(b"\n") {
            let payload = payload.strip_suffix(b"\r").unwrap_or(payload);
            if payload.len() > MAX_LINE_BYTES {
                truncated_lines += 1;
            } else {
                malformed |= !ingest_bytes(payload, codex, claude);
            }
        } else if n > MAX_LINE_BYTES {
            truncated_lines += 1;
            reader.skip_until(b'\n').map_err(|_| Error::LocalIo)?;
        } else {
            // A JSON prefix can parse even if bytes after the cap invalidate it.
            break;
        }
    }
    let consumed = limit - reader.into_inner().limit();
    *bytes_budget -= consumed;
    let hit_file_cap =
        consumed == limit && file.metadata().map_err(|_| Error::LocalIo)?.len() > consumed;
    if !line.is_empty() && !hit_file_cap {
        malformed |= !ingest_bytes(&line, codex, claude);
    }
    Ok(FileScan {
        truncated_lines,
        hit_file_cap,
        malformed,
    })
}

// Only a decoding failure makes the scan partial. Providers also emit valid
// records unrelated to usage, and a later line may still carry a usable total.
fn ingest_bytes(line: &[u8], codex: &mut ProductAcc, claude: &mut ProductAcc) -> bool {
    let Ok(text) = std::str::from_utf8(line) else {
        return false;
    };
    let text = text.trim();
    if text.is_empty() {
        return true;
    }
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return false;
    };
    if !ingest_codex(&value, codex) {
        ingest_claude(&value, claude);
    }
    true
}

fn ingest_codex(value: &Value, acc: &mut ProductAcc) -> bool {
    let type_name = value.get("type").and_then(Value::as_str).unwrap_or("");
    let payload = if type_name == "event_msg" {
        value.get("payload")
    } else {
        Some(value)
    };
    let Some(payload) = payload else {
        return false;
    };
    if payload.get("type").and_then(Value::as_str) != Some("token_count") {
        return false;
    }
    let observed_at = parse_time(value.get("timestamp"));
    // Official TokenCountEvent: info is optional. Rate-only events re-emit
    // last_token_usage if info is present from a previous merge; we only trust
    // total_token_usage as the cumulative session total, and never add last.
    if let Some(info) = payload.get("info").filter(|info| !info.is_null()) {
        if let Some(total) = token_total(info.get("total_token_usage")) {
            acc.set_file_total(total, observed_at);
        } else if let Some(last) = token_total(info.get("last_token_usage")) {
            acc.set_file_last_fallback(last, observed_at);
        }
        // model_context_window is context size, not account remaining quota.
    }
    let limits = payload.get("rate_limits");
    if let Some(limits) = limits.filter(|value| !value.is_null())
        && let Some(primary) = limits.get("primary")
    {
        acc.set_quota(quota_from_window(
            primary,
            limits.get("plan_type").and_then(Value::as_str),
            observed_at,
            "codex-token_count.rate_limits.primary",
        ));
    }
    true
}

fn ingest_claude(value: &Value, acc: &mut ProductAcc) {
    let type_name = value.get("type").and_then(Value::as_str).unwrap_or("");
    let observed_at = parse_time(value.get("timestamp")).or_else(|| parse_time(value.get("ts")));
    if type_name == "assistant"
        && let Some(usage) = value
            .pointer("/message/usage")
            .or_else(|| value.get("usage"))
    {
        if let Some(id) = claude_message_id(value)
            && !acc.note_message_id(id)
        {
            return;
        }
        match claude_tokens(usage) {
            TokenSum::Complete(tokens) => acc.add_tokens(Some(tokens), observed_at),
            TokenSum::Incomplete => acc.mark_tokens_incomplete(),
        }
        return;
    }
    if type_name == "rate_limit_event"
        || value.get("subtype").and_then(Value::as_str) == Some("rate_limit_event")
    {
        let window = value
            .get("rate_limit")
            .or_else(|| value.get("payload"))
            .unwrap_or(value);
        acc.set_quota(quota_from_window(
            window,
            None,
            observed_at,
            "claude-rate_limit_event",
        ));
    }
}

fn token_total(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    // Official TokenUsage.total_tokens already includes the parts. Cache is a
    // subset of input and reasoning is a subset of output — never add them.
    as_nonneg_int(value.get("total_tokens"))
}

fn claude_message_id(value: &Value) -> Option<String> {
    value
        .pointer("/message/id")
        .or_else(|| value.get("uuid"))
        .or_else(|| value.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

enum TokenSum {
    /// Every summed field was present. Zero is a real measurement.
    Complete(u64),
    /// A usage field was missing or not a non-negative integer. Not a zero.
    Incomplete,
}

fn claude_tokens(usage: &Value) -> TokenSum {
    // Claude reports uncached input separately from cache_*; those are extra,
    // so a missing cache field is not a measured zero.
    let mut sum = 0_u64;
    for key in [
        "input_tokens",
        "output_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
    ] {
        match as_nonneg_int(usage.get(key)) {
            Some(value) => sum = sum.saturating_add(value),
            None => return TokenSum::Incomplete,
        }
    }
    TokenSum::Complete(sum)
}

fn as_nonneg_int(value: Option<&Value>) -> Option<u64> {
    let value = value?;
    if let Some(n) = value.as_u64() {
        return Some(n);
    }
    let n = value.as_i64()?;
    (n >= 0).then_some(n as u64)
}

fn quota_from_window(
    window: &Value,
    plan_type: Option<&str>,
    observed_at_unix_ms: Option<i64>,
    source: &'static str,
) -> Option<QuotaSnapshot> {
    let used = window.get("used_percent").and_then(Value::as_f64)?;
    // Official RateLimitWindow.used_percent is 0..=100. Do not scale 0..=1.
    if !used.is_finite() || !(0.0..=100.0).contains(&used) {
        return None;
    }
    let window_minutes = match window.get("window_minutes") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let minutes = value.as_i64()?;
            if minutes <= 0 {
                return None;
            }
            Some(minutes)
        }
    };
    Some(QuotaSnapshot {
        used_percent: used,
        window_minutes,
        resets_at_unix: window
            .get("resets_at")
            .and_then(Value::as_i64)
            .filter(|n| *n > 0),
        plan_type: plan_type.map(str::to_owned).or_else(|| {
            window
                .get("plan_type")
                .and_then(Value::as_str)
                .map(str::to_owned)
        }),
        observed_at_unix_ms,
        source,
    })
}

fn parse_time(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    if let Some(ms) = value.as_i64() {
        return Some(ms);
    }
    let text = value.as_str()?;
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|when| when.timestamp_millis())
}

struct ProductAcc {
    product: ProductId,
    provenance: &'static str,
    /// Sum of per-file cumulative totals. Never a sum of in-file snapshots.
    across_files: u64,
    file_total: Option<u64>,
    file_last_fallback: Option<u64>,
    observed_at: Option<i64>,
    quota: Option<QuotaSnapshot>,
    file_quota: Option<QuotaSnapshot>,
    single_file_tail: Option<QuotaSnapshot>,
    message_ids: HashSet<String>,
    saw_event: bool,
    /// A token total was present, including an explicit 0.
    saw_token_measurement: bool,
    /// At least one usage object omitted a field. The sum must not look finished.
    token_fields_incomplete: bool,
}

impl ProductAcc {
    fn new(product: ProductId, provenance: &'static str) -> Self {
        Self {
            product,
            provenance,
            across_files: 0,
            file_total: None,
            file_last_fallback: None,
            observed_at: None,
            quota: None,
            file_quota: None,
            single_file_tail: None,
            message_ids: HashSet::new(),
            saw_event: false,
            saw_token_measurement: false,
            token_fields_incomplete: false,
        }
    }

    fn touch_time(&mut self, at: Option<i64>) {
        self.observed_at = match (self.observed_at, at) {
            (Some(old), Some(new)) => Some(old.max(new)),
            (None, other) | (other, None) => other,
        };
    }

    fn note_message_id(&mut self, id: String) -> bool {
        self.message_ids.insert(id)
    }

    fn add_tokens(&mut self, tokens: Option<u64>, at: Option<i64>) {
        let Some(tokens) = tokens else {
            return;
        };
        self.saw_event = true;
        self.saw_token_measurement = true;
        self.across_files = self.across_files.saturating_add(tokens);
        self.touch_time(at);
    }

    fn mark_tokens_incomplete(&mut self) {
        self.saw_event = true;
        self.token_fields_incomplete = true;
    }

    fn set_file_total(&mut self, tokens: u64, at: Option<i64>) {
        self.saw_event = true;
        self.saw_token_measurement = true;
        self.file_total = Some(tokens);
        self.touch_time(at);
    }

    fn set_file_last_fallback(&mut self, tokens: u64, at: Option<i64>) {
        if self.file_total.is_some() {
            return;
        }
        self.saw_event = true;
        self.saw_token_measurement = true;
        self.file_last_fallback = Some(tokens);
        self.touch_time(at);
    }

    fn flush_file(&mut self) {
        if let Some(total) = self.file_total.or(self.file_last_fallback) {
            self.across_files = self.across_files.saturating_add(total);
        }
        self.file_total = None;
        self.file_last_fallback = None;
        // Files are newest first. Keep the first on ties, including two unknown dates.
        if let Some(snapshot) = self.file_quota.take()
            && self
                .quota
                .as_ref()
                .is_none_or(|old| snapshot.observed_at_unix_ms > old.observed_at_unix_ms)
        {
            self.quota = Some(snapshot);
        }
    }

    fn set_quota(&mut self, quota: Option<QuotaSnapshot>) {
        let Some(quota) = quota else { return };
        self.saw_event = true;
        self.touch_time(quota.observed_at_unix_ms);
        // 只有一份檔案提供快照時，仍可採用最後一筆無時間的更新。
        // 一旦要跨檔比較，就用各檔最新的有時間快照。
        self.single_file_tail = None;
        if self
            .file_quota
            .as_ref()
            .is_none_or(|old| quota.observed_at_unix_ms >= old.observed_at_unix_ms)
        {
            self.file_quota = Some(quota);
        } else if self.quota.is_none() && quota.observed_at_unix_ms.is_none() {
            self.single_file_tail = Some(quota);
        }
    }

    fn finish(mut self) -> Option<LocalProductUsage> {
        self.flush_file();
        if !self.saw_event {
            return None;
        }
        Some(LocalProductUsage {
            product: self.product,
            observed_tokens: if self.token_fields_incomplete {
                Measured::Unknown
            } else if self.saw_token_measurement {
                Measured::Observed(UsageAmount::new(self.across_files))
            } else {
                Measured::Unknown
            },
            remaining_tokens: Measured::Unknown,
            quota: match self.single_file_tail.or(self.quota) {
                Some(snapshot) => Measured::Observed(snapshot),
                None => Measured::Unknown,
            },
            observed_at_unix_ms: self.observed_at,
            adapter: LocalAdapterKind::ConfiguredSessions,
            provenance: self.provenance,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch() -> PathBuf {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "sister-usage-sessions-{}-{}-{}",
            std::process::id(),
            nanos,
            n
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(dir: &Path, name: &str, body: &str) {
        fs::write(dir.join(name), body).unwrap();
    }

    fn codex_event(total: u64, last: u64, percent: &str) -> String {
        format!(
            r#"{{"timestamp":"2026-09-12T03:20:36.000Z","type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":100,"cached_input_tokens":20,"output_tokens":5,"reasoning_output_tokens":0,"total_tokens":{total}}},"last_token_usage":{{"total_tokens":{last}}},"model_context_window":258400}},"rate_limits":{{"plan_type":"plus","primary":{{"used_percent":{percent},"window_minutes":300,"resets_at":1783800000}}}}}}}}"#
        )
    }

    const CLAUDE_ASSISTANT: &str = r#"{"type":"assistant","timestamp":"2026-09-12T04:00:00.000Z","message":{"usage":{"input_tokens":11,"output_tokens":7,"cache_read_input_tokens":2,"cache_creation_input_tokens":0}}}"#;
    const CLAUDE_LIMIT: &str = r#"{"type":"rate_limit_event","timestamp":"2026-09-12T04:00:01.000Z","used_percent":40,"window_minutes":300,"resets_at":1783800000}"#;

    #[test]
    fn disabled_and_missing_dir_are_unknown_not_zero() {
        let off = read_sessions(LocalReadRequest {
            enabled: false,
            root: None,
        });
        assert!(!off.enabled);
        assert!(off.products.is_empty());

        let missing = read_sessions(LocalReadRequest {
            enabled: true,
            root: None,
        });
        assert!(missing.error.is_some());
        assert!(missing.products.is_empty());
    }

    #[test]
    fn relative_path_is_rejected() {
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(Path::new("sessions")),
        });
        assert!(report.error.unwrap().contains("絕對"));
    }

    #[test]
    fn codex_jsonl_records_observed_tokens_and_quota_snapshot_without_inventing_remaining() {
        let dir = scratch();
        write(
            &dir,
            "rollout-2026-09-12T00-00-00-aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee.jsonl",
            &format!("{}\n", codex_event(125, 55, "12")),
        );
        write(&dir, "auth.json", r#"{"token":"secret-must-not-be-read"}"#);
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert_eq!(report.skipped_auth_files, 1);
        assert_eq!(report.files_read, 1);
        let row = report
            .products
            .iter()
            .find(|row| row.product == ProductId::Codex)
            .unwrap();
        assert_eq!(
            row.observed_tokens,
            Measured::Observed(UsageAmount::new(125)),
            "use cumulative total_tokens, not last and not a subset sum"
        );
        assert!(row.remaining_tokens.is_unknown());
        let quota = match &row.quota {
            Measured::Observed(snapshot) => snapshot,
            other => panic!("quota should be observed snapshot, got {other:?}"),
        };
        assert!((quota.used_percent - 12.0).abs() < f64::EPSILON);
        assert_eq!(quota.source, "codex-token_count.rate_limits.primary");
        let auth = fs::read_to_string(dir.join("auth.json")).unwrap();
        assert!(auth.contains("secret-must-not-be-read"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn spent_tokens_without_rate_limit_leave_quota_and_remaining_unknown() {
        let dir = scratch();
        write(
            &dir,
            "session.jsonl",
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":99}}}}
"#,
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        let row = &report.products[0];
        assert_eq!(
            row.observed_tokens,
            Measured::Observed(UsageAmount::new(99))
        );
        assert!(row.remaining_tokens.is_unknown());
        assert!(row.quota.is_unknown());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn claude_jsonl_sums_assistant_usage_and_keeps_quota_snapshot_separate() {
        let dir = scratch();
        write(
            &dir,
            "claude-session.jsonl",
            &format!("{CLAUDE_ASSISTANT}\n{CLAUDE_LIMIT}\n"),
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        let row = report
            .products
            .iter()
            .find(|row| row.product == ProductId::Claude)
            .unwrap();
        assert_eq!(
            row.observed_tokens,
            Measured::Observed(UsageAmount::new(20))
        );
        assert!(row.remaining_tokens.is_unknown());
        let quota = match &row.quota {
            Measured::Observed(snapshot) => snapshot,
            other => panic!("{other:?}"),
        };
        assert!((quota.used_percent - 40.0).abs() < f64::EPSILON);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn cumulative_updates_and_rate_only_events_do_not_double_count() {
        let dir = scratch();
        write(
            &dir,
            "one.jsonl",
            &format!(
                "{}\n{}\n{}\n",
                codex_event(100, 40, "10"),
                codex_event(180, 80, "11"),
                r#"{"type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{"primary":{"used_percent":15.5,"window_minutes":300,"resets_at":1783800000}}}}"#
            ),
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        let row = &report.products[0];
        assert_eq!(
            row.observed_tokens,
            Measured::Observed(UsageAmount::new(180))
        );
        let quota = match &row.quota {
            Measured::Observed(snapshot) => snapshot,
            other => panic!("{other:?}"),
        };
        assert!((quota.used_percent - 15.5).abs() < f64::EPSILON);
        assert!(row.remaining_tokens.is_unknown());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn multiple_session_files_sum_latest_totals_and_reread_is_not_a_double_count() {
        let dir = scratch();
        write(&dir, "a.jsonl", &format!("{}\n", codex_event(100, 10, "8")));
        write(&dir, "b.jsonl", &format!("{}\n", codex_event(40, 40, "9")));
        let first = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        let second = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert_eq!(
            first.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(140))
        );
        assert_eq!(
            second.products[0].observed_tokens,
            first.products[0].observed_tokens
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn partial_line_and_out_of_range_percent_are_ignored() {
        let dir = scratch();
        write(
            &dir,
            "partial.jsonl",
            &format!(
                "{}\n{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\"\n{}\n",
                codex_event(70, 10, "101"),
                r#"{"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":12,"window_minutes":300}}}}"#
            ),
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        let row = &report.products[0];
        assert_eq!(
            row.observed_tokens,
            Measured::Observed(UsageAmount::new(70))
        );
        let quota = match &row.quota {
            Measured::Observed(snapshot) => snapshot,
            other => panic!("{other:?}"),
        };
        assert!((quota.used_percent - 12.0).abs() < f64::EPSILON);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn context_window_and_elapsed_reset_do_not_fill_remaining() {
        let dir = scratch();
        write(
            &dir,
            "ctx.jsonl",
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":10},"last_token_usage":{"total_tokens":10},"model_context_window":258400},"rate_limits":{"primary":{"used_percent":3,"window_minutes":300,"resets_at":1}}}}
"#,
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        let row = &report.products[0];
        assert_eq!(
            row.observed_tokens,
            Measured::Observed(UsageAmount::new(10))
        );
        assert!(row.remaining_tokens.is_unknown());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn malformed_lines_leave_usage_unknown_and_the_scan_partial() {
        let dir = scratch();
        write(&dir, "broken.jsonl", "not-json\n{]\n");
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert_eq!(report.files_read, 1);
        assert!(report.products.is_empty());
        assert!(!report.scan_complete);
        assert_eq!(report.truncated_lines, 0);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn damaged_lines_preserve_valid_events_and_blank_lines_are_harmless() {
        let dir = scratch();
        let valid = format!("  \n{{}}\n{}\n", codex_event(17, 1, "12"));
        for tail in [b"".as_slice(), b"{", b"\xff\n", b"bad\n{}"] {
            fs::write(dir.join("mixed.jsonl"), [valid.as_bytes(), tail].concat()).unwrap();
            let report = read_configured_root(&dir).unwrap();
            assert_eq!(report.scan_complete, tail.is_empty());
            assert_eq!(report.truncated_lines, 0);
            assert_eq!(
                report.products[0].observed_tokens,
                Measured::Observed(UsageAmount::new(17))
            );
        }
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn auth_named_jsonl_is_not_opened() {
        let dir = scratch();
        write(
            &dir,
            "auth.jsonl",
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"total_tokens":1}}}}"#,
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert_eq!(report.skipped_auth_files, 1);
        assert_eq!(report.files_read, 0);
        assert!(report.products.is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn used_percent_0_half_1_and_100_are_not_rescaled() {
        for percent in ["0", "0.5", "1", "100"] {
            let dir = scratch();
            write(
                &dir,
                "p.jsonl",
                &format!("{}\n", codex_event(10, 10, percent)),
            );
            let report = read_sessions(LocalReadRequest {
                enabled: true,
                root: Some(&dir),
            });
            let quota = match &report.products[0].quota {
                Measured::Observed(snapshot) => snapshot.used_percent,
                other => panic!("{percent}: {other:?}"),
            };
            let expected: f64 = percent.parse().unwrap();
            assert!(
                (quota - expected).abs() < f64::EPSILON,
                "{percent} became {quota}"
            );
            fs::remove_dir_all(&dir).ok();
        }
    }

    #[test]
    fn duplicate_claude_message_ids_count_once() {
        let dir = scratch();
        let line = r#"{"type":"assistant","uuid":"msg-1","timestamp":"2026-09-12T04:00:00.000Z","message":{"id":"msg-1","usage":{"input_tokens":11,"output_tokens":7,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}"#;
        write(&dir, "dup.jsonl", &format!("{line}\n{line}\n"));
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert_eq!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(18))
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn undated_quota_only_fills_a_gap_and_does_not_replace_a_dated_snapshot() {
        let dir = scratch();
        let dated = codex_event(10, 1, "12");
        let undated = r#"{"type":"token_count","rate_limits":{"primary":{"used_percent":90}}}"#;
        for (first, second) in [(&dated[..], undated), (undated, &dated[..])] {
            write(&dir, "one.jsonl", first);
            write(&dir, "two.jsonl", second);
            let report = read_configured_root(&dir).unwrap();
            let Measured::Observed(quota) = &report.products[0].quota else {
                panic!("missing snapshot")
            };
            assert_eq!(quota.used_percent, 12.0);
            assert!(quota.observed_at_unix_ms.is_some());
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn trailing_undated_quota_keeps_the_newest_dated_snapshot_in_both_file_orders() {
        let dir = scratch();
        let mixed = concat!(
            r#"{"type":"token_count","timestamp":"2026-12-22T00:00:00Z","rate_limits":{"primary":{"used_percent":12}}}"#,
            "\n",
            r#"{"type":"token_count","rate_limits":{"primary":{"used_percent":90}}}"#,
        );
        let older = r#"{"type":"token_count","timestamp":"2026-12-21T00:00:00Z","rate_limits":{"primary":{"used_percent":70}}}"#;
        let snapshots = [(mixed, older), (older, mixed)].map(|(first, second)| {
            write(&dir, "first.jsonl", first);
            write(&dir, "second.jsonl", second);
            File::options()
                .write(true)
                .open(dir.join("second.jsonl"))
                .unwrap()
                .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000))
                .unwrap();
            let report = read_configured_root(&dir).unwrap();
            assert_eq!(report.files_read, 2);
            let Measured::Observed(quota) = &report.products[0].quota else {
                panic!("沒有額度快照")
            };
            (quota.used_percent, quota.observed_at_unix_ms)
        });
        fs::remove_dir_all(dir).unwrap();
        let newest = chrono::DateTime::parse_from_rfc3339("2026-12-22T00:00:00Z").unwrap();
        assert_eq!(snapshots, [(12.0, Some(newest.timestamp_millis())); 2]);
    }

    #[test]
    fn newer_quota_snapshot_wins_over_later_older_file() {
        let dir = scratch();
        write(
            &dir,
            "older.jsonl",
            r#"{"timestamp":"2026-09-12T01:00:00.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":10}},"rate_limits":{"primary":{"used_percent":90,"window_minutes":300}}}}
"#,
        );
        write(
            &dir,
            "newer.jsonl",
            r#"{"timestamp":"2026-09-12T05:00:00.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":11}},"rate_limits":{"primary":{"used_percent":12,"window_minutes":300}}}}
"#,
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        let quota = match &report.products[0].quota {
            Measured::Observed(snapshot) => snapshot,
            other => panic!("{other:?}"),
        };
        assert!((quota.used_percent - 12.0).abs() < f64::EPSILON);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn exact_budget_is_complete_but_a_valid_prefix_of_a_cut_line_is_not_an_event() {
        let dir = scratch();
        let path = dir.join("bounded.jsonl");
        let event = codex_event(17, 1, "12");
        for (suffix, partial) in [("", false), ("broken", true)] {
            fs::write(&path, format!("{event}{suffix}")).unwrap();
            let mut codex = ProductAcc::new(ProductId::Codex, "test");
            let mut claude = ProductAcc::new(ProductId::Claude, "test");
            let mut budget = event.len() as u64;
            let (file, _) = open_jsonl_file(&path).unwrap();
            let scan = parse_jsonl_file(file, &mut budget, &mut codex, &mut claude).unwrap();
            assert_eq!(budget, 0);
            assert_eq!(scan.hit_file_cap, partial);
            assert_eq!(codex.finish().is_none(), partial);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn line_limit_excludes_lf_and_crlf_and_keeps_the_next_event() {
        let dir = scratch();
        let event = codex_event(17, 1, "12");
        for ending in ["\n", "\r\n"] {
            for extra in [0, 1] {
                let padding = " ".repeat(MAX_LINE_BYTES + extra - event.len());
                write(
                    &dir,
                    "lines.jsonl",
                    &format!("{event}{padding}{ending}{CLAUDE_ASSISTANT}\n"),
                );
                let report = read_configured_root(&dir).unwrap();
                assert_eq!(report.truncated_lines, extra as u32, "{ending:?}");
                assert_eq!(report.scan_complete, extra == 0);
                let products: Vec<_> = report.products.iter().map(|row| row.product).collect();
                if extra == 0 {
                    assert_eq!(products, [ProductId::Codex, ProductId::Claude]);
                } else {
                    assert_eq!(products, [ProductId::Claude]);
                }
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_overlong_lines_are_discarded_and_reading_resumes_after_newline() {
        let dir = scratch();
        let first = codex_event(5, 5, "25");
        let exact = format!("{first}{}", " ".repeat(MAX_LINE_BYTES - first.len()));
        write(
            &dir,
            "lines.jsonl",
            &format!("{exact}\n{exact} \n{CLAUDE_ASSISTANT}"),
        );
        let report = read_configured_root(&dir).unwrap();
        assert_eq!(report.truncated_lines, 1);
        assert!(!report.scan_complete);
        assert_eq!(report.products.len(), 2);
        assert_eq!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(5))
        );
        assert_eq!(
            report.products[1].observed_tokens,
            Measured::Observed(UsageAmount::new(20))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn newest_sessions_win_even_within_a_single_second() {
        let dir = scratch();
        for i in 0..=MAX_JSONL_FILES {
            let file = dir.join(format!("{i:03}.jsonl"));
            fs::write(&file, codex_event(i as u64, 1, "5")).unwrap();
            File::options()
                .write(true)
                .open(file)
                .unwrap()
                .set_modified(
                    UNIX_EPOCH
                        + std::time::Duration::from_millis(1_700_000_000_000 + i as u64 * 10),
                )
                .unwrap();
        }
        let report = read_configured_root(&dir).unwrap();
        assert_eq!(report.files_found, 65);
        assert_eq!(report.files_capped, 1);
        assert_eq!(report.files_read, 64);
        assert!(!report.scan_complete);
        assert_eq!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new((1..=64).sum()))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn reparse_point_is_rejected_even_with_other_file_attributes() {
        assert!(!is_reparse_point(0x20));
        assert!(is_reparse_point(0x420));
    }

    #[cfg(unix)]
    fn accepted_session_path(dir: &Path) -> PathBuf {
        write(dir, "accepted.jsonl", "");
        let mut files = BinaryHeap::new();
        collect_jsonl(dir, 0, &mut files, &mut WalkSkips::default()).unwrap();
        let path = files.pop().unwrap().path;
        assert!(fs::symlink_metadata(&path).unwrap().is_file());
        fs::remove_file(&path).unwrap();
        path
    }

    #[cfg(unix)]
    fn read_replacement(path: &Path) -> Result<()> {
        let mut codex = ProductAcc::new(ProductId::Codex, "test");
        let mut claude = ProductAcc::new(ProductId::Claude, "test");
        let mut budget = MAX_TOTAL_BYTES;
        let result = open_jsonl_file(path)
            .and_then(|(file, _)| parse_jsonl_file(file, &mut budget, &mut codex, &mut claude));
        assert!(codex.finish().is_none());
        assert!(claude.finish().is_none());
        assert_eq!(budget, MAX_TOTAL_BYTES);
        result.map(|_| ())
    }

    #[cfg(unix)]
    #[test]
    fn accepted_session_replaced_by_fifo_fails_without_a_writer() {
        let dir = scratch();
        let path = accepted_session_path(&dir);
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        let (send, recv) = std::sync::mpsc::channel();
        let reader = std::thread::spawn(move || send.send(read_replacement(&path)).unwrap());
        let result = recv.recv_timeout(std::time::Duration::from_secs(3));
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(result.unwrap(), Err(Error::LocalIo));
        reader.join().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn accepted_session_replaced_by_symlink_does_not_read_target_events() {
        let dir = scratch();
        let path = accepted_session_path(&dir);
        write(&dir, "auth.json", &codex_event(77, 1, "4"));
        std::os::unix::fs::symlink(dir.join("auth.json"), &path).unwrap();
        let result = read_replacement(&path);
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(result, Err(Error::LocalIo));
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_named_like_a_session_is_never_a_read_candidate() {
        let dir = scratch();
        assert!(
            std::process::Command::new("mkfifo")
                .arg(dir.join("pipe.jsonl"))
                .status()
                .unwrap()
                .success()
        );
        let mut files = Default::default();
        collect_jsonl(&dir, 0, &mut files, &mut WalkSkips::default()).unwrap();
        assert!(files.is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn oversized_file_is_partial_not_a_total() {
        let dir = scratch();
        write(&dir, "ok.jsonl", &format!("{}\n", codex_event(7, 7, "4")));
        let huge = dir.join("huge.jsonl");
        fs::write(&huge, vec![b'x'; (MAX_FILE_BYTES as usize) + 8]).unwrap();
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert!(!report.scan_complete);
        assert_eq!(report.files_read, 1);
        assert!(report.files_skipped_large >= 1);
        assert_eq!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(7))
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn measured_zero_tokens_are_not_the_same_as_a_missing_token_field() {
        let zero_dir = scratch();
        write(
            &zero_dir,
            "zero.jsonl",
            r#"{"timestamp":"2026-09-12T03:20:36.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":0}}}}
"#,
        );
        let zero = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&zero_dir),
        });
        let absent_dir = scratch();
        write(
            &absent_dir,
            "rate-only.jsonl",
            r#"{"timestamp":"2026-09-12T03:20:36.000Z","type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":12,"window_minutes":300}}}}
"#,
        );
        let absent = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&absent_dir),
        });
        assert_eq!(
            zero.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(0))
        );
        assert!(absent.products[0].observed_tokens.is_unknown());
        assert_ne!(
            zero.products[0].observed_tokens,
            absent.products[0].observed_tokens
        );
        fs::remove_dir_all(&zero_dir).ok();
        fs::remove_dir_all(&absent_dir).ok();
    }

    #[test]
    fn claude_missing_usage_field_does_not_become_a_finished_total() {
        let dir = scratch();
        write(
            &dir,
            "partial-usage.jsonl",
            r#"{"type":"assistant","timestamp":"2026-09-12T04:00:00.000Z","message":{"usage":{"output_tokens":7,"cache_read_input_tokens":1,"cache_creation_input_tokens":1}}}
"#,
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        let row = report
            .products
            .iter()
            .find(|row| row.product == ProductId::Claude)
            .unwrap();
        assert_ne!(
            row.observed_tokens,
            Measured::Observed(UsageAmount::new(9)),
            "missing input_tokens must not be added as 0"
        );
        assert!(row.observed_tokens.is_unknown());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn deep_session_file_makes_the_scan_partial() {
        let dir = scratch();
        let mut nested = dir.clone();
        for name in ["a", "b", "c", "d", "e"] {
            nested.push(name);
        }
        fs::create_dir_all(&nested).unwrap();
        fs::write(
            nested.join("session.jsonl"),
            format!("{}\n", codex_event(77, 77, "4")),
        )
        .unwrap();
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert!(report.files_skipped_deep >= 1);
        assert!(!report.scan_complete);
        assert!(
            report.products.is_empty(),
            "a file past the walk depth is not part of the total"
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hidden_session_file_makes_the_scan_partial() {
        let dir = scratch();
        write(
            &dir,
            ".secret.jsonl",
            &format!("{}\n", codex_event(77, 77, "4")),
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert_eq!(report.files_skipped_hidden, 1);
        assert!(!report.scan_complete);
        assert!(report.products.is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn hidden_directory_makes_the_scan_partial() {
        let dir = scratch();
        write(
            &dir,
            "visible.jsonl",
            &format!("{}\n", codex_event(15, 15, "3")),
        );
        let hidden = dir.join(".cache");
        fs::create_dir(&hidden).unwrap();
        fs::write(
            hidden.join("session.jsonl"),
            format!("{}\n", codex_event(88, 88, "9")),
        )
        .unwrap();
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert!(!report.scan_complete);
        assert_eq!(report.files_skipped_hidden, 1);
        assert_eq!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(15))
        );
        assert_ne!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(88))
        );
        assert_ne!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(103))
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dot_jsonl_file_makes_the_scan_partial() {
        let dir = scratch();
        write(
            &dir,
            "visible.jsonl",
            &format!("{}\n", codex_event(15, 15, "3")),
        );
        write(
            &dir,
            ".hidden.jsonl",
            &format!("{}\n", codex_event(64, 64, "8")),
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert!(!report.scan_complete);
        assert_eq!(report.files_skipped_hidden, 1);
        assert_eq!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(15))
        );
        assert_ne!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(64))
        );
        assert_ne!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(79))
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn dot_credentials_file_stays_unread_without_making_the_scan_partial() {
        let dir = scratch();
        write(
            &dir,
            "session.jsonl",
            &format!("{}\n", codex_event(15, 15, "3")),
        );
        write(
            &dir,
            ".credentials.json",
            &format!("{}\n", codex_event(99999, 99999, "99")),
        );
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert!(report.scan_complete);
        assert_eq!(report.files_skipped_hidden, 1);
        assert_eq!(report.files_read, 1);
        assert_eq!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(15))
        );
        assert_ne!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(99999))
        );
        assert_ne!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(100014))
        );
        fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn symlink_session_file_makes_the_scan_partial() {
        let dir = scratch();
        let outside = scratch();
        write(
            &outside,
            "real.jsonl",
            &format!("{}\n", codex_event(77, 77, "4")),
        );
        std::os::unix::fs::symlink(outside.join("real.jsonl"), dir.join("link.jsonl")).unwrap();
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert_eq!(report.files_skipped_symlink, 1);
        assert!(!report.scan_complete);
        assert!(
            report.products.is_empty(),
            "a symlink is not followed, so its tokens are not a measured total"
        );
        fs::remove_dir_all(&dir).ok();
        fs::remove_dir_all(&outside).ok();
    }

    #[test]
    fn auth_file_is_counted_without_pretending_the_session_scan_stopped() {
        let dir = scratch();
        write(
            &dir,
            "session.jsonl",
            &format!("{}\n", codex_event(15, 15, "3")),
        );
        write(&dir, "auth.json", r#"{"token":"do-not-read"}"#);
        let report = read_sessions(LocalReadRequest {
            enabled: true,
            root: Some(&dir),
        });
        assert_eq!(report.skipped_auth_files, 1);
        assert!(report.scan_complete);
        assert_eq!(
            report.products[0].observed_tokens,
            Measured::Observed(UsageAmount::new(15))
        );
        fs::remove_dir_all(&dir).ok();
    }
}
