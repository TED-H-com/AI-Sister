//! 直接檢查桌面兩個退出入口與系統匣全停的實際接線，Linux 也能跑。
const MAIN: &str = include_str!("../../../apps/desktop/src-tauri/src/main.rs");

const USAGE: &str = include_str!("../../../apps/desktop/src-tauri/src/usage_status.rs");

fn body(name: &str) -> String {
    body_in(MAIN, name)
}

fn usage_body(name: &str) -> String {
    body_in(USAGE, name)
}

fn body_in(source: &str, name: &str) -> String {
    let start = format!("fn {name}(");
    let (_, rest) = source.split_once(&start).unwrap();
    let (body, _) = rest.split_once("\n}").unwrap();
    body.lines()
        .map(|line| line.split("//").next().unwrap())
        .flat_map(str::split_whitespace)
        .collect()
}

#[test]
fn tray_enqueues_stop_before_anything_that_can_wait() {
    let dispatch = body("dispatch_master_stop_menu");
    let sends: Vec<_> = dispatch
        .match_indices("master_stop_queue().send(")
        .collect();
    assert_eq!(sends.len(), 1);
    let send = sends[0].0;
    let later: Vec<_> = ["usage_status::", "shell.cli_status."]
        .into_iter()
        .flat_map(|call| dispatch.match_indices(call))
        .collect();
    assert!(later.len() >= 3, "{later:?}");
    for (at, call) in later {
        assert!(send < at, "{call} 排在全停前面");
    }
    // 會等連線結束的那一支不能出現在系統匣這條路上。
    assert!(!dispatch.contains("usage_status::stop_intent("));
    for call in [
        "shell.cli_status.cancel()",
        "usage_status::discard_in_flight(",
        "usage_status::read_view(",
    ] {
        assert!(dispatch.contains(call), "{call}");
    }
    assert!(!usage_body("discard_in_flight").contains(".lock()"));
    let waiting = usage_body("stop_intent");
    assert!(waiting.contains(".transition") && waiting.contains(".lock()"));
}

/// 沒標 `(async)` 的 command 在主執行緒上跑；它一等連線，系統匣就整個不會動。
#[test]
fn every_usage_command_that_waits_on_a_transport_runs_off_the_main_thread() {
    let waits = [
        "usage_status::refresh_blocking(",
        "usage_status::stop_intent(",
    ];
    let mut found = Vec::new();
    for command in MAIN.split("\n#[tauri::command").skip(1) {
        let (attribute, rest) = command.split_once('\n').unwrap();
        let (signature, rest) = rest.split_once('(').unwrap();
        let (body, _) = rest.split_once("\n}").unwrap();
        if waits.iter().any(|call| body.contains(call)) {
            found.push((signature.trim().to_owned(), attribute.to_owned()));
        }
    }
    assert_eq!(found.len(), 2, "{found:?}");
    for (signature, attribute) in found {
        assert_eq!(attribute, "(async)]", "{signature}");
    }
}

#[test]
fn both_desktop_exit_paths_drain_cli_workers() {
    let exit = body("quit_recorder");
    assert_eq!(MAIN.matches("quit_recorder(shell.inner())").count(), 2);
    for (entry, end) in [
        ("\"quit\" => {", "app.exit(0)"),
        (
            "tauri::RunEvent::ExitRequested { api, .. }",
            "clear_presentations()",
        ),
    ] {
        let branch = MAIN.split_once(entry).unwrap().1.split_once(end).unwrap().0;
        assert!(branch.contains("quit_recorder(shell.inner())"));
    }
    assert!(exit.contains("shell.cli_workers.shutdown("));
    for signal in [
        "cancel_answer_cli(",
        "brain_cli::cancel(",
        "shell.cli_status.cancel()",
    ] {
        assert!(exit.contains(signal), "{signal}");
    }
    for worker in [
        "ask",
        "brain_cli_read",
        "brain_cli_connect",
        "brain_cli_test",
        "cli_status_read",
    ] {
        assert!(body(worker).contains("cli_workers.begin("), "{worker}");
    }
}
