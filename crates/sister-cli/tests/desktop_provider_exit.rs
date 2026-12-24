//! 直接檢查桌面兩個退出入口與系統匣全停的實際接線，Linux 也能跑。
const MAIN: &str = include_str!("../../../apps/desktop/src-tauri/src/main.rs");

const USAGE: &str = include_str!("../../../apps/desktop/src-tauri/src/usage_status.rs");

const DESKTOP_LOCK: &str = include_str!("../../../apps/desktop/src-tauri/Cargo.lock");

/// 會等連線結束的兩支 usage 函式。
const WAITS_ON_TRANSPORT: [&str; 2] = [
    "usage_status::refresh_blocking(",
    "usage_status::wait_for_transport(",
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
///
/// 從檔案裡最早的那個 `fn {name}(`／`fn {name}<` 開始，到和那一行縮排相同的 `}`
/// 為止：`impl` 裡的方法只切到自己的結尾，不會連到同一個 `impl` 後面的方法。
fn body_in(source: &str, name: &str) -> String {
    let (at, start) = [format!("fn {name}("), format!("fn {name}<")]
        .into_iter()
        .filter_map(|start| source.find(&start).map(|at| (at, start)))
        .min_by_key(|(at, _)| *at)
        .unwrap_or_else(|| panic!("找不到 fn {name}"));
    let line = source[..at].rfind('\n').map_or(0, |newline| newline + 1);
    let indent: String = source[line..at]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let rest = &source[at + start.len()..];
    let (body, _) = rest.split_once(&format!("\n{indent}}}")).unwrap();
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
    let cancel = dispatch.find("shell.cli_status.cancel()").unwrap();
    assert!(send < cancel, "取消 CLI 查詢排在全停前面");
    // 系統匣這條路（主執行緒）對用量只做一件事：按下的那一刻讓世代前進。它不拿鎖，所以
    // 可以排在全停前面；排在後面的話，全停寫下之後那一次作廢可能先跑完，再被它作廢。
    // 讀畫面要讀檔，主執行緒送的事件又會插到佇列裡的舊畫面前面，等連線和存檔更不行。
    let void = dispatch
        .find("ifmatches!(action,MasterStopAction::Engage){usage_status::void_now(&shell.usage);}")
        .unwrap_or_else(|| panic!("{dispatch}"));
    assert!(void < send, "{dispatch}");
    assert_eq!(dispatch.matches("usage_status::").count(), 1, "{dispatch}");
    assert!(!dispatch.contains(".emit("));
    let now = usage_body("void_now");
    assert!(now.contains("crate::advance_generation(&runtime.generation,next_generation);"));
    for wait in [".lock()", ".commit", ".saving", ".transition", "publish"] {
        assert!(!now.contains(wait), "{wait}");
    }
    // 全停寫下之後（pending observer）才交全停的樣子：在全停的 worker 上、排乾之前交完，
    // 所以排在它後面的解除全停不會比它早。全停沒走到那一步就失敗的話，收尾時交一次。
    let job = body("run_master_stop_job");
    let (observer, after_observer) = job
        .split_once("set_master_stop_with_observer(job.data_dir.as_deref(),job.action,move||{")
        .map(|(_, rest)| rest.split_once("});").unwrap())
        .unwrap();
    assert!(
        observer.starts_with("observed_ref.set(true);"),
        "{observer}"
    );
    assert!(
        observer.ends_with("publish_usage_after_stop(&stopping_app);"),
        "{observer}"
    );
    assert!(!observer.contains(".spawn("), "{observer}");
    assert!(
        after_observer.starts_with(
            "ifmatches!(job.action,MasterStopAction::Engage)&&!observed.get(){publish_usage_after_stop(&job.app);}"
        ),
        "{after_observer}"
    );
    let after = body("publish_usage_after_stop");
    let steps = [
        after.find("letgeneration=usage_status::discard_in_flight(").unwrap(),
        after.find("usage_status::read_view(&shell.usage,shell.data_dir.as_deref(),usage_is_stopped(&shell),)").unwrap(),
        after.find("usage_status::publish_current(&shell.usage,generation,&view,publish_usage(app))").unwrap(),
    ];
    assert!(steps.is_sorted(), "{after}");
    // 作廢只排在「正在交出結果」那一段後面，不碰連線握著的那把，也不碰存檔和排隊的鎖；
    // 拿到鎖之後才讓世代前進。
    let discard = usage_body("discard_in_flight");
    assert!(
        usage_body("ordered_lock")
            .ends_with("lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner)")
    );
    assert!(!discard.contains(".lock()"));
    assert_eq!(discard.matches("ordered_lock(").count(), 1, "{discard}");
    let lock = discard
        .find("let_commit=ordered_lock(&runtime.commit)")
        .unwrap();
    assert!(
        lock < discard.find("advance_generation(").unwrap(),
        "{discard}"
    );
    let waiting = usage_body("wait_for_transport");
    assert!(waiting.contains("drop(ordered_lock(&runtime.transition))"));
}

/// 一趟查詢的結果（狀態檔、畫面、角色那一句）只在 commit 裡交出去，作廢也排同一把鎖。
/// 交出去那一段只存一個小檔、送兩個事件：不連線、不掃本機用量目錄，作廢才不會排在
/// 一次查詢後面。結果和鎖的先後由桌面 crate 自己的測試量；這裡守的是每一份用量畫面
/// 都從同一個出口送，而且那個出口真的在鎖裡、問過世代之後才被呼叫。
#[test]
fn a_usage_result_goes_out_only_inside_the_hand_over_lock() {
    let commit = usage_body("commit");
    let lock = commit.find("letcommit=runtime.commit.lock()").unwrap();
    // 世代在鎖裡讀：先讀再拿鎖，作廢就插得進兩步中間。
    let load = commit.find("runtime.generation.load(").unwrap();
    let check = commit.find("!=expected_generation{returnNone;}").unwrap();
    let boundary = commit
        .find("letboundary=self.held._admit.boundary()?;")
        .unwrap();
    let save = commit.find("store.save(dir)").unwrap();
    assert!([lock, load, check, boundary, save].is_sorted(), "{commit}");
    assert_eq!(
        commit.matches("!=expected_generation").count(),
        1,
        "{commit}"
    );
    for slow in [
        ".transition",
        "refresh_board(",
        "PublicStatusClient",
        "read_view(",
        "view_after_invalidation(",
        "scan_configured(",
        "ConfiguredSessionAdapter",
        "DedupStore::load(",
    ] {
        assert!(!commit.contains(slow), "{slow}");
    }
    // 交回去的結果帶著那把鎖；呼叫端在放掉它之前交給畫面。
    let normalized_usage = normalized(USAGE);
    let (_, committed) = normalized_usage
        .split_once("struct Committed<'a> {")
        .unwrap();
    let (committed, _) = committed.split_once("\n}").unwrap();
    for field in [
        "_boundary: sister_hands::master_stop::ActivityBoundary,",
        "_commit: MutexGuard<'a, ()>,",
        "_held: Held<'a>,",
    ] {
        assert!(committed.contains(field), "{committed}");
    }
    // 三條路各交一次：結果在 commit 交回來的鎖裡交，其他兩條走 `answer`，帶著這一趟的
    // 世代回去。交結果之前問的是這一趟開始時抄下的世代：換成交的時候重讀一次，作廢就
    // 擋不住它。
    let refresh = usage_body("refresh_blocking");
    for branch in [
        "Queried::Answered(view)=>returnanswer(runtime,expected_generation,view,publish),",
        "matchfetched.commit(runtime,stopped,expected_generation){",
        "Some(committed)=>{publish(&committed.view,committed.reaction.as_ref());committed.view}",
        "None=>{letview=view_after_invalidation(runtime,data_dir,stopped,expected_generation);answer(runtime,expected_generation,view,publish)}",
    ] {
        assert!(refresh.contains(branch), "{refresh}");
    }
    assert_eq!(refresh.matches("publish(").count(), 1, "{refresh}");
    let answer = usage_body("answer");
    let steps = [
        answer.find("view.generation=generation;").unwrap(),
        answer
            .find("publish_current(runtime,generation,&view,publish);")
            .unwrap(),
    ];
    assert!(steps.is_sorted() && answer.ends_with("view"), "{answer}");
    assert!(!refresh.contains(".commit.lock()"));
    assert!(!usage_body("query").contains(".commit"));
    let current = usage_body("publish_current");
    let steps = [
        current.find("let_commit=runtime.commit.lock()").unwrap(),
        current
            .find("ifruntime.generation.load(Ordering::Acquire)!=generation{returnfalse;}")
            .unwrap(),
        current.find("publish(view,None);").unwrap(),
    ];
    assert!(steps.is_sorted(), "{current}");

    // main.rs：用量事件只從 `publish_usage` 送，而每一次用到它，都是交給
    // refresh_blocking 或 publish_current。
    let publish = body("publish_usage");
    for event in ["\"usage-status-changed\"", "\"usage-reset-reaction\""] {
        assert!(publish.contains(event), "{event}");
        assert_eq!(MAIN.matches(event).count(), 1, "{event}");
    }
    let main = normalized(MAIN);
    let handed: Vec<_> = [
        "usage_status::refresh_blocking(",
        "usage_status::publish_current(",
        "usage_status::answer(",
    ]
    .into_iter()
    .flat_map(|call| main.split(call).skip(1))
    .map(|call| call.split_once(");").unwrap().0)
    .collect();
    let refreshes = main.matches("usage_status::refresh_blocking(").count();
    assert_eq!(refreshes, 3, "{handed:?}");
    // 真的掃到了：三個查詢、存檔的另一條、全停之後那一份。
    assert_eq!(handed.len(), 5, "{handed:?}");
    for call in &handed {
        assert_eq!(call.matches("publish_usage(").count(), 1, "{call}");
    }
    let uses = main.matches("publish_usage(").count() - main.matches("fn publish_usage(").count();
    assert_eq!(uses, handed.len());
}

/// `publish_usage` 在 commit 裡送事件。Tauri 從背景執行緒送事件只是丟進 event loop；
/// 開了 `tracing` feature，`eval` 改成等主執行緒回話：commit 會一路握到主執行緒有空，
/// 排在 commit 後面的作廢、全停寫下之後交畫面的那一步都跟著等主執行緒。要開它，先把
/// 事件移出鎖外。
#[test]
fn tauri_events_from_a_worker_do_not_wait_for_the_main_thread() {
    let lock = normalized(DESKTOP_LOCK);
    let runtimes: Vec<_> = lock
        .split("[[package]]")
        .filter(|package| package.contains("\nname = \"tauri-runtime-wry\"\n"))
        .collect();
    assert_eq!(runtimes.len(), 1, "前提：鎖檔裡恰好一份 tauri-runtime-wry");
    let (_, dependencies) = runtimes[0].split_once("dependencies = [").unwrap();
    let (dependencies, _) = dependencies.split_once(']').unwrap();
    assert!(dependencies.contains("\"wry\""), "前提：讀到的是依賴清單");
    assert!(!dependencies.contains("\"tracing\""), "{dependencies}");
}

/// 沒標 `(async)` 的 command 在主執行緒上跑；它一等連線，系統匣就整個不會動。它送的
/// 用量事件也會當場進畫面，插到背景執行緒排進佇列、還沒送到的舊畫面前面。
#[test]
fn every_usage_command_that_waits_on_a_transport_runs_off_the_main_thread() {
    let found = commands_calling(MAIN, &WAITS_ON_TRANSPORT);
    assert_eq!(found.len(), 2, "{found:?}");
    for (signature, attribute) in found {
        assert_eq!(attribute, "(async)]", "{signature}");
    }
    let publishing = commands_calling(MAIN, &["publish_usage("]);
    assert_eq!(publishing.len(), 2, "{publishing:?}");
    for (signature, attribute) in publishing {
        assert_eq!(attribute, "(async)]", "{signature}");
    }
}

/// 關掉看板之後不能再有查詢連出去，連續幾筆存檔也不能把對方的查詢作廢掉。這幾件事
/// 靠的都是先後次序。`save_in_order` 做了什麼由桌面 crate 自己的測試量；command 怎麼
/// 接它、鎖握到哪裡，那邊量不到，而且那一段只有 Windows CI 編得到。
#[test]
fn a_usage_settings_save_writes_in_order_then_waits_before_it_answers() {
    let once = |source: &str, call: &str| {
        assert_eq!(source.matches(call).count(), 1, "{call}");
        source.find(call).unwrap()
    };

    let save = body("usage_public_status_set");
    let ordered = once(&save, "usage_status::save_in_order(&shell.usage,ticket,||{");
    let write = once(&save, "usage_status::set_from_page(");
    let written = once(&save, "})?;");
    let superseded = once(
        &save,
        "usage_status::Saved::Superseded=>{returnOk(usage_status::read_view(",
    );
    let own = once(
        &save,
        "usage_status::Saved::Written(generation)=>generation,",
    );
    let wait = once(&save, "usage_status::wait_for_transport(");
    let stopped = once(&save, "letstopped=usage_is_stopped(&shell);");
    let branch = once(&save, "ifenabled.get()&&!stopped{");
    let refresh = once(&save, "usage_status::refresh_blocking(");
    let closed = once(
        &save,
        "letview=usage_status::read_view(&shell.usage,shell.data_dir.as_deref(),stopped);letview=usage_status::answer(&shell.usage,generation,view,publish_usage(&app));Ok(view)",
    );
    // 設定在排到之後才寫；沒寫的那一筆不等連線就回去；等完連線才問全停、才分「開著」
    // 和「關了」兩條路，所以關掉的那一條也等；關掉的那一條讀完畫面在鎖裡交。
    let steps = [
        ordered, write, written, superseded, own, wait, stopped, branch, refresh, closed,
    ];
    assert!(steps.is_sorted(), "{steps:?}");
    // 兩條路都用存檔自己拿到的那一代：等完連線再讀一次世代的話，讀到的可能是後來那一筆
    // 存檔或全停的，舊的這一筆就拿著別人的世代把舊畫面交出去。
    assert!(!save.contains(".generation.load("), "{save}");
    let (_, opened) = save.split_at(refresh);
    let (opened, _) = opened.split_once("));").unwrap();
    assert!(
        opened.contains(",reason,generation,publish_usage(&app),"),
        "{opened}"
    );
    // 作廢只從 `save_in_order` 走。command 在等完之後自己再作廢一次的話，被作廢的是
    // 下一筆存檔的查詢。
    assert!(!save.contains("discard_in_flight("));

    let queue = usage_body("save_in_order");
    let lock = once(&queue, "letmutsaving=runtime.saving.lock()");
    let refuse = once(
        &queue,
        "if!saving.admit(ticket){returnOk(Saved::Superseded);}",
    );
    let discards: Vec<_> = queue
        .match_indices("discard_in_flight(runtime)")
        .map(|(at, _)| at)
        .collect();
    assert_eq!(discards.len(), 2, "{queue}");
    let write = once(&queue, "write()?;");
    // 回去的世代是寫完那一次作廢拿到的。
    let answered = once(&queue, "Ok(Saved::Written(discard_in_flight(runtime)))");
    let steps = [lock, refuse, discards[0], write, answered, discards[1]];
    assert!(steps.is_sorted(), "{steps:?}");
    // 鎖握到函式結束：中途放掉的話，寫完那一次作廢就落在鎖外。也不在鎖裡等連線。
    for early in ["drop(", ".transition", "wait_for_transport("] {
        assert!(!queue.contains(early), "{early}");
    }

    // 查詢的開頭排在存檔後面：握著存檔的鎖問世代、讀設定，再放掉。存檔在兩次作廢中間
    // 寫設定，沒排在它後面的查詢會拿中間那一代、讀到還沒改的設定。
    let start = usage_body("start_after_saves");
    let steps = [
        once(&start, "let_saving=ordered_lock(&runtime.saving)"),
        once(
            &start,
            "ifruntime.generation.load(Ordering::Acquire)!=expected_generation{returnNone;}",
        ),
        once(&start, "Some(start())"),
    ];
    assert!(steps.is_sorted(), "{start}");
    let query = usage_body("query");
    let opening = once(
        &query,
        "letSome(loaded)=start_after_saves(runtime,expected_generation,||{",
    );
    for read in [
        "sister_core::config::Config::default_path()",
        "sister_core::config::Config::load(&path)",
    ] {
        let at = once(&query, read);
        assert!(opening < at && at < once(&query, "})else{"), "{read}");
    }
    assert!(!query.contains(".saving"), "{query}");

    // 排到自己才讀狀態檔，而且一路握到交完：前一趟存回去的結果才算得進來。
    assert!(
        once(&query, "let_admission=runtime.admission.lock()") < once(&query, "DedupStore::load(")
    );
    assert!(!query.contains("drop(_admission"));
    assert!(query.contains("held:Held{_admission,_admit}"), "{query}");
}

/// 被作廢的查詢交回畫面之前要重問全停：作廢它的可能正是全停，也可能只是設定頁存檔。
/// 開始時抄下的那一份和寫死的「已全停」都會畫錯。桌面 crate 自己的測試跑不到這一段，
/// 所以用數的：每一處世代檢查後面接的回傳，都是重問的那一支。
#[test]
fn an_invalidated_usage_query_asks_the_stop_state_again_before_it_answers() {
    let query = usage_body("query");
    // 進場那一次在 `start_after_saves` 裡問；它說世代已經前進，回去的也是重問的那一支。
    let (_, entry) = query.split_once("})else{").unwrap();
    assert!(
        entry.starts_with(
            "returnQueried::Answered(view_after_invalidation(runtime,data_dir,stopped,expected_generation"
        ),
        "{}",
        entry.chars().take(80).collect::<String>()
    );
    let checks: Vec<_> = query.match_indices("!=expected_generation").collect();
    // 真的掃到了：排到之後、連線前兩處、連線中的停止條件。
    assert_eq!(checks.len(), 4, "{query}");
    let mut answered = 0;
    for (at, _) in checks {
        let rest = &query[at..];
        // 連線中的停止條件只讓連線停下來；結果算不算數，由 commit 再問一次。
        if rest.starts_with("!=expected_generation});") {
            continue;
        }
        let (_, answer) = rest.split_once("returnQueried::Answered(").unwrap();
        // rustfmt 拆行時會補一個結尾逗號，所以只比到最後一個引數。
        assert!(
            answer.starts_with(
                "view_after_invalidation(runtime,data_dir,stopped,expected_generation"
            ),
            "{}",
            answer.chars().take(80).collect::<String>()
        );
        answered += 1;
    }
    assert_eq!(answered, 3, "{query}");
    // 連線後那一次在 commit 裡問；作廢了就什麼都不交，回去重問全停再畫。
    assert!(usage_body("commit").contains("!=expected_generation{returnNone;}"));
    let refresh = usage_body("refresh_blocking");
    let (_, invalidated) = refresh.split_once("None=>{").unwrap();
    assert!(
        invalidated.starts_with(
            "letview=view_after_invalidation(runtime,data_dir,stopped,expected_generation);"
        ),
        "{invalidated}"
    );
    let view = usage_body("view_after_invalidation");
    for step in [
        "stopped||data_dir.is_some_and(sister_hands::master_stop::is_stopped)",
        "voided(read_view(runtime,data_dir,stopped),expected_generation)",
    ] {
        assert!(view.contains(step), "{step}");
    }
}

/// 這個檔案在 Windows 上讀到的是 CRLF 的原始碼。行尾不同，掃出來的東西不能不同；
/// 上面那條曾經在 Linux 綠、在 Windows 紅。
#[test]
fn a_crlf_checkout_is_read_the_same_as_an_lf_one() {
    for (source, function) in [
        (MAIN, "dispatch_master_stop_menu"),
        (MAIN, "usage_public_status_set"),
        (USAGE, "save_in_order"),
        (USAGE, "wait_for_transport"),
        (USAGE, "query"),
        (USAGE, "commit"),
        (USAGE, "publish_current"),
        (MAIN, "publish_usage"),
        (USAGE, "void_now"),
        (USAGE, "start_after_saves"),
        (USAGE, "answer"),
        (MAIN, "publish_usage_after_stop"),
        (MAIN, "run_master_stop_job"),
    ] {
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

#[test]
fn tray_and_usage_scans_run_outside_the_ui_thread() {
    let reads = commands_calling(MAIN, &["usage_status::read_view("]);
    assert!(reads.iter().any(|(name, _)| name == "fn usage_status_read"));
    for (signature, attribute) in reads {
        assert_eq!(attribute, "(async)]", "{signature}");
    }
    let request = body("refresh_tray");
    assert!(request.contains(".try_send(())"));
    let worker = body("tray_worker");
    let (before, paint) = worker.split_once(".run_on_main_thread(").unwrap();
    for read in [
        "heartbeat::presence(",
        "pause::is_paused(",
        "kill_switch::tray_hands_labels(",
        "master_stop_phase(",
    ] {
        assert!(before.contains(read), "{read}");
        assert!(!request.contains(read) && !paint.contains(read), "{read}");
    }
    assert!(paint.contains("app.emit(MASTER_STOP_CHANGED_EVENT,phase)"));
    assert!(body("main").contains(".spawn(move||tray_worker(ticker,requests))"));
}
