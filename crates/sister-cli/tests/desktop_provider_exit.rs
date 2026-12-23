//! 直接檢查桌面兩個退出入口與系統匣全停的實際接線，Linux 也能跑。
const MAIN: &str = include_str!("../../../apps/desktop/src-tauri/src/main.rs");

fn body(name: &str) -> String {
    let start = format!("fn {name}(");
    let (_, rest) = MAIN.split_once(&start).unwrap();
    let (body, _) = rest.split_once("\n}").unwrap();
    body.lines()
        .map(|line| line.split("//").next().unwrap())
        .flat_map(str::split_whitespace)
        .collect()
}

#[test]
fn tray_enqueues_stop_before_every_usage_read() {
    let dispatch = body("dispatch_master_stop_menu");
    let sends: Vec<_> = dispatch
        .match_indices("master_stop_queue().send(")
        .collect();
    let reads: Vec<_> = dispatch.match_indices("usage_status::read_view(").collect();
    assert_eq!(sends.len(), 1);
    assert!(!reads.is_empty());
    let send = sends[0].0;
    for intent in ["shell.cli_status.cancel()", "usage_status::stop_intent("] {
        assert!(dispatch.find(intent).unwrap() < send);
    }
    for (read, _) in reads {
        assert!(send < read);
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
