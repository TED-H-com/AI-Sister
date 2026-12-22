#![cfg(unix)]

use sister_core::brain::{Cancellation, not_stopped, spawn_cli_cancellable};
use sister_core::consent::{Consent, Sheet};
use sister_core::provider_cli::{BrainProvider, bridge_args};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

#[test]
fn cancelling_the_actual_grok_bridge_removes_the_prompt_and_private_workspace() {
    let root = std::env::temp_dir().join(format!("bridge-cleanup-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let provider = root.join("grok");
    std::fs::write(
        &provider,
        r#"#!/bin/sh
set -eu
test "$1" = --prompt-file
test "$(cat "$2")" = "synthetic private question"
printf '%s\n' "$2" "$PWD" > "$0.paths"
touch "$0.ready"
exec sleep 30
"#,
    )
    .unwrap();
    std::fs::set_permissions(&provider, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut consent = Consent::default();
    consent.grant(Sheet::CloudReading, 1);
    let cancel = Cancellation::default();
    let signal = cancel.clone();
    let ready = provider.with_extension("ready");
    let worker = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        signal.cancel();
        assert!(ready.exists());
    });
    let outcome = spawn_cli_cancellable(
        consent.cloud_permit().unwrap(),
        not_stopped(&root).unwrap(),
        "synthetic private question",
        env!("CARGO_BIN_EXE_sister"),
        &bridge_args(BrainProvider::Grok, &provider),
        &cancel,
    );
    worker.join().unwrap();
    assert!(outcome.spawn_error.unwrap().contains("取消"));
    let paths = std::fs::read_to_string(provider.with_extension("paths")).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(paths.lines().count(), 2);
    for path in paths.lines() {
        assert!(!Path::new(path).exists(), "survived cancellation: {path}");
    }
}
