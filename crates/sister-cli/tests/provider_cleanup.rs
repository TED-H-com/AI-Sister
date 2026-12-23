#![cfg(unix)]

use sister_core::brain::{Cancellation, not_stopped, spawn_cli_cancellable};
use sister_core::consent::{Consent, Sheet};
use sister_core::provider_cli::{BrainProvider, PrivateWorkspace, bridge_args};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

#[test]
fn cancelling_the_actual_grok_bridge_removes_the_prompt_and_private_workspace() {
    check_cancellation("grok");
}

#[test]
fn cancellation_repairs_locked_directories_without_following_links() {
    check_cancellation("locked");
}

fn check_cancellation(name: &str) {
    let root = std::env::temp_dir().join(format!("bridge-cleanup-{name}-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let provider = root.join(name);
    let outside = root.join("outside");
    std::fs::create_dir(&outside).unwrap();
    std::fs::write(outside.join("keep"), "outside").unwrap();
    std::fs::set_permissions(&outside, std::fs::Permissions::from_mode(0o750)).unwrap();
    std::fs::write(
        &provider,
        r#"#!/bin/sh
set -eu
test "$1" = --prompt-file
test "$(cat "$2")" = "synthetic private question"
if [ "${0##*/}" = locked ]; then
  dir=${2%/*}
  mkdir "$dir/nested"
  ln -s "${0%/*}/outside" "$dir/nested/link"
  touch "$dir/nested/child"
  chmod 0000 "$dir/nested"
  chmod 0500 "$dir"
fi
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
    assert_eq!(
        std::fs::read_to_string(outside.join("keep")).unwrap(),
        "outside"
    );
    assert_eq!(
        std::fs::metadata(&outside).unwrap().permissions().mode() & 0o777,
        0o750
    );
    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(paths.lines().count(), 2);
    for path in paths.lines() {
        assert!(
            !Path::new(path).try_exists().unwrap(),
            "survived cancellation: {path}"
        );
    }
    if name == "locked" {
        assert!(
            !Path::new(paths.lines().next().unwrap())
                .parent()
                .unwrap()
                .try_exists()
                .unwrap()
        );
    }
}

#[test]
fn bridge_uses_the_supervised_root_even_when_temp_dir_differs() {
    use std::process::{Command, Stdio};
    let fixture = PrivateWorkspace::create().unwrap();
    let provider = fixture.path().join("grok");
    std::fs::write(
        &provider,
        "#!/bin/sh\nset -eu\nchmod 0500 \"${2%/*}\"\nprintf '%s\\n' \"$2\" \"$PWD\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&provider, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_sister"));
    command.args(bridge_args(BrainProvider::Grok, &provider));
    let root = PrivateWorkspace::supervise_bridge(&mut command)
        .unwrap()
        .unwrap();
    let mut child = command
        .env("TMPDIR", fixture.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"private").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let paths = String::from_utf8(output.stdout).unwrap();
    assert_eq!(paths.lines().count(), 2);
    let canonical = std::fs::canonicalize(root.path()).unwrap();
    for path in paths.lines().map(Path::new) {
        assert!(
            path.starts_with(root.path()) || path.starts_with(&canonical),
            "{path:?}"
        );
        assert!(!path.try_exists().unwrap());
    }
}
