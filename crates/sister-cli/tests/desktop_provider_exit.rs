//! 直接檢查桌面兩個退出入口與系統匣全停的實際接線，Linux 也能跑。
const MAIN: &str = include_str!("../../../apps/desktop/src-tauri/src/main.rs");

const USAGE: &str = include_str!("../../../apps/desktop/src-tauri/src/usage_status.rs");

/// 會等連線結束的兩支 usage 函式。
const WAITS_ON_TRANSPORT: [&str; 2] = [
    "usage_status::refresh_blocking(",
    "usage_status::stop_intent(",
];

/// `include_str!` 讀的是磁碟上的位元組，而 Windows 的 checkout 是 CRLF。
fn normalized(source: &str) -> String {
    source.replace("\r\n", "\n")
}

fn body(name: &str) -> String {
    body_in(MAIN, name)
}

fn usage_body(name: &str) -> String {
    body_in(USAGE, name)
}

/// 逐行去掉註解、再去掉所有空白，所以行尾是 LF 還是 CRLF 都得到同一串。
fn body_in(source: &str, name: &str) -> String {
    let start = format!("fn {name}(");
    let (_, rest) = source.split_once(&start).unwrap();
    let (body, _) = rest.split_once("\n}").unwrap();
    body.lines()
        .map(|line| line.split("//").next().unwrap())
        .flat_map(str::split_whitespace)
        .collect()
}

/// 函式本體呼叫了 `waits` 任一支的 `#[tauri::command]`：函式簽名的開頭，以及
/// `#[tauri::command` 之後到行尾的那一段 attribute。
///
/// attribute 是整行拿來比的，所以先把行尾換成 LF：少了這一步，CRLF 的 checkout
/// 會讓每一段 attribute 尾巴多一個 `\r`。
fn commands_calling(source: &str, waits: &[&str]) -> Vec<(String, String)> {
    let source = normalized(source);
    let mut found = Vec::new();
    for command in source.split("\n#[tauri::command").skip(1) {
        let (attribute, rest) = command.split_once('\n').unwrap();
        let (signature, rest) = rest.split_once('(').unwrap();
        let (body, _) = rest.split_once("\n}").unwrap();
        if waits.iter().any(|call| body.contains(call)) {
            found.push((signature.trim().to_owned(), attribute.to_owned()));
        }
    }
    found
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
    let found = commands_calling(MAIN, &WAITS_ON_TRANSPORT);
    assert_eq!(found.len(), 2, "{found:?}");
    for (signature, attribute) in found {
        assert_eq!(attribute, "(async)]", "{signature}");
    }
}

/// 關掉看板之後不能再有查詢連出去，被作廢的查詢也不能把結果存下來。這幾件事靠的
/// 都是先後次序，而桌面 crate 自己的測試只在 Windows CI 上執行。
#[test]
fn a_usage_settings_save_invalidates_before_and_after_it_writes() {
    let save = body("usage_public_status_set");
    let once = |source: &str, call: &str| {
        assert_eq!(source.matches(call).count(), 1, "{call}");
        source.find(call).unwrap()
    };
    let discard = once(&save, "usage_status::discard_in_flight(");
    let write = once(&save, "usage_status::set_from_page(");
    let wait = once(&save, "usage_status::stop_intent(");
    let capture = once(&save, "shell.usage.generation.load(");
    // 寫之前先作廢；寫完再作廢一次並等連線；之後才抄下自己那一趟的世代。
    assert!(discard < write && write < wait && wait < capture);

    // 先作廢再等：等完才作廢的話，剛結束的那一趟會被當成有效的。
    let stop = usage_body("stop_intent");
    assert!(once(&stop, "discard_in_flight(runtime)") < once(&stop, ".transition"));

    // 排到自己才讀狀態檔，前一趟存回去的結果才算得進來。
    let refresh = usage_body("refresh_blocking");
    assert!(once(&refresh, "runtime.admission.lock()") < once(&refresh, "DedupStore::load("));
}

/// 被作廢的查詢交回畫面之前要重問全停：作廢它的可能正是全停，也可能只是設定頁存檔。
/// 開始時抄下的那一份和寫死的「已全停」都會畫錯。桌面 crate 自己的測試跑不到這一段，
/// 所以用數的：每一處世代檢查後面接的回傳，都是重問的那一支。
#[test]
fn an_invalidated_usage_query_asks_the_stop_state_again_before_it_answers() {
    let refresh = usage_body("refresh_blocking");
    let checks: Vec<_> = refresh.match_indices("!=expected_generation").collect();
    // 真的掃到了：進場、排到之後、連線前兩處、連線中的停止條件、連線後。
    assert_eq!(checks.len(), 6, "{refresh}");
    for (at, _) in checks {
        let (_, answer) = refresh[at..].split_once("returnOk((").unwrap();
        assert!(
            answer.starts_with("view_after_invalidation(runtime,data_dir,stopped)"),
            "{}",
            answer.chars().take(80).collect::<String>()
        );
    }
    let view = usage_body("view_after_invalidation");
    for step in [
        "stopped||data_dir.is_some_and(sister_hands::master_stop::is_stopped)",
        "read_view(runtime,data_dir,stopped)",
    ] {
        assert!(view.contains(step), "{step}");
    }
}

/// 這個檔案在 Windows 上讀到的是 CRLF 的原始碼。行尾不同，掃出來的東西不能不同；
/// 上面那條曾經在 Linux 綠、在 Windows 紅。
#[test]
fn a_crlf_checkout_is_read_the_same_as_an_lf_one() {
    for (source, function) in [(MAIN, "dispatch_master_stop_menu"), (USAGE, "stop_intent")] {
        let lf = normalized(source);
        let crlf = lf.replace('\n', "\r\n");
        assert!(crlf.contains("\r\n") && !lf.contains('\r'));
        let body = body_in(&lf, function);
        assert!(!body.is_empty(), "{function}");
        assert_eq!(body_in(&crlf, function), body, "{function}");
    }
    let lf = normalized(MAIN);
    let found = commands_calling(&lf, &WAITS_ON_TRANSPORT);
    assert_eq!(found.len(), 2, "{found:?}");
    assert_eq!(
        commands_calling(&lf.replace('\n', "\r\n"), &WAITS_ON_TRANSPORT),
        found
    );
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
