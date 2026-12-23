//! Optional LimitReset public status GET and local session usage projection.
//!
//! Renderer only receives IPC snapshots. HTTP is sister-usage's exact GET.

use serde::Serialize;
use sister_core::config::{
    UsageLocalSessionsEnabled, UsagePublicStatusEnabled, UsageResetReactionEnabled,
};
use sister_usage::view::{UsageSettings, board_file_unreadable, project, unreadable};
use sister_usage::{
    AUTO_POLL_INTERVAL_MS, ConfiguredSessionAdapter, DedupStore, LocalUsageAdapter, RefreshReason,
    ResetReaction, SOURCE_ATTRIBUTION,
};

pub use sister_usage::view::UsageStatusView;
use std::path::Path;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::Duration;

pub const NO_ACTIVE_GENERATION: u64 = u64::MAX;

pub struct Runtime {
    pub in_flight: Arc<AtomicBool>,
    pub generation: Arc<AtomicU64>,
    pub active_generation: Arc<AtomicU64>,
    pub admission: Arc<Mutex<()>>,
    pub transition: Arc<Mutex<()>>,
    /// 設定頁的存檔一次只做一筆。
    pub saving: Mutex<()>,
}

impl Runtime {
    pub fn new() -> Self {
        Self {
            in_flight: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            active_generation: Arc::new(AtomicU64::new(NO_ACTIVE_GENERATION)),
            admission: Arc::new(Mutex::new(())),
            transition: Arc::new(Mutex::new(())),
            saving: Mutex::new(()),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct UsageResetReactionView {
    pub product: &'static str,
    pub product_name: &'static str,
    pub event_id: String,
    pub announced_at: String,
    pub attribution: &'static str,
    pub line: String,
}

pub fn next_generation(current: u64) -> u64 {
    current.saturating_add(1)
}

/// 讓進行中的查詢作廢，並等它的連線結束才回來。設定頁存檔走這一支。
///
/// 先作廢再等。反過來的話，連線結束的那一刻世代還沒前進，那一趟的結果會被當成
/// 有效的存下來。
pub fn stop_intent(runtime: &Runtime) {
    discard_in_flight(runtime);
    drop(
        runtime
            .transition
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
}

/// 只讓進行中的查詢作廢，不等它的連線。系統匣全停走這一支：連線由全停自己的
/// activity drain 等完，按鍵不能卡在一次最長 20 秒的查詢後面。
pub fn discard_in_flight(runtime: &Runtime) {
    crate::advance_generation(&runtime.generation, next_generation);
}

pub fn read_view(runtime: &Runtime, data_dir: Option<&Path>, stopped: bool) -> UsageStatusView {
    let generation = runtime.generation.load(Ordering::Acquire);
    let path = match sister_core::config::Config::default_path() {
        Some(path) => path,
        None => {
            return unreadable(
                generation,
                stopped,
                sister_usage::usage_config_missing_message(),
            );
        }
    };
    let config = match sister_core::config::Config::load(&path) {
        Ok(config) => config,
        Err(error) => {
            return unreadable(
                generation,
                stopped,
                &sister_usage::usage_config_parse_message(&format!("{error:#}")),
            );
        }
    };
    let usage = config.shell.usage;
    let settings = usage_settings(&usage);
    let local = ConfiguredSessionAdapter::from_config(
        usage.local_sessions_enabled,
        &usage.local_sessions_dir,
    )
    .report();
    let Some(dir) = data_dir else {
        return board_file_unreadable(
            generation,
            stopped,
            &settings,
            local,
            sister_usage::usage_data_dir_missing_message(),
        );
    };
    let store = match DedupStore::load(dir) {
        Ok(store) => store,
        Err(_) => {
            return board_file_unreadable(
                generation,
                stopped,
                &settings,
                local,
                sister_usage::usage_store_unreadable_message(),
            );
        }
    };
    let recalled = sister_usage::recall_stored_board(&store, usage.public_status_enabled, stopped);
    project(
        generation,
        true,
        None,
        stopped,
        &settings,
        &store,
        local,
        recalled.served_from,
        recalled.fetch_error,
        recalled.board,
        recalled.board_is_live,
    )
}

/// 被作廢的查詢交回的畫面。全停狀態現在重問一次：作廢它的可能正是全停，拿開始時
/// 抄下的那一份會把已經停下來的看板畫回運作中。
fn view_after_invalidation(
    runtime: &Runtime,
    data_dir: Option<&Path>,
    stopped: bool,
) -> UsageStatusView {
    let stopped = stopped || data_dir.is_some_and(sister_hands::master_stop::is_stopped);
    read_view(runtime, data_dir, stopped)
}

pub fn refresh_blocking(
    runtime: &Runtime,
    data_dir: Option<&Path>,
    stopped: bool,
    reason: RefreshReason,
    expected_generation: u64,
) -> Result<(UsageStatusView, Option<UsageResetReactionView>), String> {
    if runtime.generation.load(Ordering::Acquire) != expected_generation {
        return Ok((view_after_invalidation(runtime, data_dir, stopped), None));
    }
    let path = match sister_core::config::Config::default_path() {
        Some(path) => path,
        None => {
            return Ok((
                unreadable(
                    runtime.generation.load(Ordering::Acquire),
                    stopped,
                    sister_usage::usage_config_missing_message(),
                ),
                None,
            ));
        }
    };
    let config = match sister_core::config::Config::load(&path) {
        Ok(config) => config,
        Err(error) => {
            return Ok((
                unreadable(
                    runtime.generation.load(Ordering::Acquire),
                    stopped,
                    &sister_usage::usage_config_parse_message(&format!("{error:#}")),
                ),
                None,
            ));
        }
    };
    let usage = config.shell.usage;
    let settings = usage_settings(&usage);
    let Some(dir) = data_dir else {
        return Ok((
            board_file_unreadable(
                runtime.generation.load(Ordering::Acquire),
                stopped,
                &settings,
                scan_configured(&usage),
                sister_usage::usage_data_dir_missing_message(),
            ),
            None,
        ));
    };
    let Some(_admit) = sister_hands::master_stop::admit(dir) else {
        return Ok((read_view(runtime, data_dir, true), None));
    };
    let _admission = runtime
        .admission
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if runtime.generation.load(Ordering::Acquire) != expected_generation {
        return Ok((view_after_invalidation(runtime, data_dir, stopped), None));
    }
    // 排到自己才讀狀態檔。前一趟查詢存回去的結果要算進來：拿它存檔之前的那一份
    // 往下做，會把它的結果蓋掉，同一次重置也會再說一次。
    let mut store = match DedupStore::load(dir) {
        Ok(store) => store,
        Err(_) => {
            return Ok((
                board_file_unreadable(
                    runtime.generation.load(Ordering::Acquire),
                    stopped,
                    &settings,
                    scan_configured(&usage),
                    sister_usage::usage_store_unreadable_message(),
                ),
                None,
            ));
        }
    };
    if runtime
        .in_flight
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Ok((read_view(runtime, data_dir, stopped), None));
    }
    runtime
        .active_generation
        .store(expected_generation, Ordering::Release);

    let adapter = ConfiguredSessionAdapter::from_config(
        usage.local_sessions_enabled,
        &usage.local_sessions_dir,
    );
    let request = sister_usage::RefreshRequest {
        enabled: usage.public_status_enabled,
        reaction_enabled: usage.reset_reaction,
        stopped,
        now_unix_ms: sister_core::now_ms(),
        reason,
    };
    let outcome = {
        let _transition = runtime
            .transition
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if runtime.generation.load(Ordering::Acquire) != expected_generation {
            runtime.in_flight.store(false, Ordering::Release);
            runtime
                .active_generation
                .store(NO_ACTIVE_GENERATION, Ordering::Release);
            return Ok((view_after_invalidation(runtime, data_dir, stopped), None));
        }
        if sister_hands::master_stop::is_stopped(dir)
            || runtime.generation.load(Ordering::Acquire) != expected_generation
        {
            runtime.in_flight.store(false, Ordering::Release);
            runtime
                .active_generation
                .store(NO_ACTIVE_GENERATION, Ordering::Release);
            return Ok((view_after_invalidation(runtime, data_dir, stopped), None));
        }
        let client = sister_usage::PublicStatusClient::new();
        let outcome = sister_usage::refresh_board(&client, &mut store, &adapter, request, || {
            sister_hands::master_stop::is_stopped(dir)
                || runtime.generation.load(Ordering::Acquire) != expected_generation
        });
        runtime.in_flight.store(false, Ordering::Release);
        runtime
            .active_generation
            .store(NO_ACTIVE_GENERATION, Ordering::Release);
        outcome
    };
    if runtime.generation.load(Ordering::Acquire) != expected_generation {
        return Ok((view_after_invalidation(runtime, data_dir, stopped), None));
    }
    if store.save(dir).is_err() {
        return Ok((
            project(
                runtime.generation.load(Ordering::Acquire),
                true,
                Some(sister_usage::usage_store_unwritable_message().to_owned()),
                stopped,
                &settings,
                &store,
                outcome.view.local_report.clone(),
                outcome.view.served_from,
                outcome.view.fetch_error.clone(),
                outcome.view.board.clone(),
                outcome.view.board_is_live,
            ),
            None,
        ));
    }
    let reaction = match outcome.reaction {
        ResetReaction::NewlyConfirmed { product, event } => Some(UsageResetReactionView {
            product: product.as_str(),
            product_name: product.display_name(),
            event_id: event.event_id.clone(),
            announced_at: event.announced_at.clone(),
            attribution: SOURCE_ATTRIBUTION,
            line: format!(
                "公開看板剛確認一次 {} 重置。這是全球產品公告，不是你的帳號額度。",
                product.display_name()
            ),
        }),
        ResetReaction::None => None,
    };
    Ok((
        project(
            runtime.generation.load(Ordering::Acquire),
            true,
            None,
            stopped,
            &settings,
            &store,
            outcome.view.local_report,
            outcome.view.served_from,
            outcome.view.fetch_error,
            outcome.view.board,
            outcome.view.board_is_live,
        ),
        reaction,
    ))
}

pub fn due_for_poll(data_dir: Option<&Path>, now_unix_ms: i64) -> bool {
    let Some(dir) = data_dir else {
        return false;
    };
    let Ok(store) = DedupStore::load(dir) else {
        return false;
    };
    match store.last_attempt_unix_ms {
        None => true,
        Some(last) => now_unix_ms.saturating_sub(last) >= AUTO_POLL_INTERVAL_MS,
    }
}

pub fn poll_interval() -> Duration {
    Duration::from_secs(30)
}

pub fn set_from_page(
    public_status: UsagePublicStatusEnabled,
    reset_reaction: UsageResetReactionEnabled,
    local_sessions: UsageLocalSessionsEnabled,
    local_sessions_dir: String,
) -> Result<(), String> {
    let path = sister_core::config::Config::default_path()
        .ok_or_else(|| "找不到設定檔路徑".to_string())?;
    sister_core::config::Config::update(&path, |config| {
        config.set_usage_from_page(
            public_status,
            reset_reaction,
            local_sessions,
            local_sessions_dir,
        );
        Ok(())
    })
    .map(|_| ())
    .map_err(|error| format!("{error:#}"))
}

fn usage_settings(usage: &sister_core::config::UsageConfig) -> UsageSettings {
    UsageSettings {
        public_status_enabled: usage.public_status_enabled,
        reset_reaction: usage.reset_reaction,
        local_sessions_enabled: usage.local_sessions_enabled,
        local_sessions_dir: usage.local_sessions_dir.clone(),
    }
}

fn scan_configured(usage: &sister_core::config::UsageConfig) -> sister_usage::LocalUsageReport {
    ConfiguredSessionAdapter::from_config(usage.local_sessions_enabled, &usage.local_sessions_dir)
        .report()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// 連線還在跑的那段時間裡看到了什麼。
    struct Seen {
        /// 世代有沒有在連線結束之前就前進。
        invalidated: bool,
        /// 呼叫有沒有在連線結束之前回來。
        returned_early: bool,
        /// 連線結束之後呼叫有沒有回來。
        returned: bool,
    }

    /// 握著 `transition` 代表一次查詢的連線還沒結束。先等到世代真的前進，才開始算
    /// `patience`：這樣「還沒回來」不會只是因為那條執行緒還沒排到。
    fn while_a_transport_is_running(call: fn(&Runtime), patience: Duration) -> Seen {
        let runtime = Arc::new(Runtime::new());
        let transport = runtime.transition.lock().expect("transport fence");
        let (done, waited) = mpsc::channel();
        let caller = Arc::clone(&runtime);
        let worker = std::thread::spawn(move || {
            call(&caller);
            let _ = done.send(());
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while runtime.generation.load(Ordering::Acquire) == 0
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        let invalidated = runtime.generation.load(Ordering::Acquire) == 1;
        let returned_early = waited.recv_timeout(patience).is_ok();
        drop(transport);
        let returned = returned_early || waited.recv_timeout(Duration::from_secs(10)).is_ok();
        if returned {
            worker.join().expect("caller thread");
        }
        Seen {
            invalidated,
            returned_early,
            returned,
        }
    }

    #[test]
    fn the_tray_discards_in_flight_work_without_waiting_for_its_transport() {
        let seen = while_a_transport_is_running(discard_in_flight, Duration::from_secs(10));
        assert!(seen.invalidated);
        assert!(
            seen.returned_early,
            "連線還沒結束時，全停的作廢動作沒有回來"
        );
    }

    #[test]
    fn a_settings_save_invalidates_at_once_and_still_waits_for_the_transport() {
        let seen = while_a_transport_is_running(stop_intent, Duration::from_millis(300));
        assert!(seen.invalidated, "連線還在跑，設定頁的存檔沒有先讓它作廢");
        assert!(!seen.returned_early, "連線還沒結束，設定頁的存檔就往下走了");
        assert!(seen.returned, "連線結束之後，設定頁的存檔沒有回來");
    }
}
