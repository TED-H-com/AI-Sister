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
    Arc, Mutex, MutexGuard,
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
    /// 用量的事件全部在這把鎖裡送出去：一趟查詢交結果（最後一次問世代、存狀態檔、
    /// 交給畫面和角色那一句），以及其他每一份畫面（[`publish_current`]）。作廢也拿它
    /// （[`discard_in_flight`]），所以事件出去的順序就是世代的順序：作廢一回來，比它
    /// 舊的畫面和那一句一份都不會再出去。裡面沒有連線，也不掃本機用量目錄。
    commit: Mutex<()>,
    /// 設定頁的存檔一次只寫一筆；裡面記著已經排到的最後一筆。存檔握著它寫
    /// （[`save_in_order`]），查詢的開頭排在它後面（[`start_after_saves`]）。
    saving: Mutex<sister_usage::SaveOrder>,
}

impl Runtime {
    pub fn new() -> Self {
        Self {
            in_flight: Arc::new(AtomicBool::new(false)),
            generation: Arc::new(AtomicU64::new(0)),
            active_generation: Arc::new(AtomicU64::new(NO_ACTIVE_GENERATION)),
            admission: Arc::new(Mutex::new(())),
            transition: Arc::new(Mutex::new(())),
            commit: Mutex::new(()),
            saving: Mutex::new(sister_usage::SaveOrder::default()),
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

/// 設定頁送來的一筆存檔排到之後怎麼了。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Saved {
    /// 寫下去了。帶著寫完之後那一次作廢拿到的世代：這一筆接著要開的查詢、要交的畫面
    /// 都用這一代。之後別的存檔或全停一作廢，這一筆就交不出去，也搶不到別人的世代。
    Written(u64),
    /// 同一頁後來送出的已經排到過，這一筆是舊值，沒有寫。
    Superseded,
}

/// 設定頁的一筆存檔：排到自己、讓進行中的查詢作廢、寫、再作廢一次。
///
/// 設定頁每一筆都立刻送過來，排到的順序不一定是送出的順序，所以先問這一筆該不該寫。
/// 兩次作廢都握著存檔的鎖做：寫之前那一次讓讀到舊設定的查詢不算數，寫之後那一次
/// 收掉夾在中間開始的查詢。第二次放到鎖外的話，它會把下一筆存檔自己的查詢也作廢掉。
///
/// 這裡不等連線。握著鎖等的話，接著按下的「關閉」要等一趟最長 20 秒的查詢結束才
/// 寫得進去；呼叫端在這一支回來之後才等（[`wait_for_transport`]）。
pub fn save_in_order(
    runtime: &Runtime,
    ticket: sister_usage::SaveTicket,
    write: impl FnOnce() -> Result<(), String>,
) -> Result<Saved, String> {
    let mut saving = runtime
        .saving
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !saving.admit(ticket) {
        return Ok(Saved::Superseded);
    }
    discard_in_flight(runtime);
    write()?;
    Ok(Saved::Written(discard_in_flight(runtime)))
}

/// 等進行中那一趟查詢的連線結束才回來。設定頁存檔在回答之前走這一支。
///
/// 呼叫之前要先讓那一趟作廢（[`discard_in_flight`]）。反過來的話，連線結束的那一刻
/// 世代還沒前進，那一趟的結果會被當成有效的存下來。
pub fn wait_for_transport(runtime: &Runtime) {
    drop(
        runtime
            .transition
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    );
}

/// 系統匣按下全停的那一刻：只讓世代前進。不拿任何鎖，主執行緒什麼都不等。
///
/// 已經在 [`Runtime::commit`] 裡問過世代、正在交的那一趟照樣交完；其他還沒交的，之後
/// 問世代就對不上，不存、不畫、角色也不說。全停的樣子由全停寫下之後的那一方交：它用
/// [`discard_in_flight`] 排在正在交的那一趟後面，再讀現在的樣子。
pub fn void_now(runtime: &Runtime) {
    crate::advance_generation(&runtime.generation, next_generation);
}

/// 讓進行中的查詢作廢，不等它的連線：連線由全停自己的 activity drain 等完，設定頁
/// 存檔則在回答之前另外等（[`wait_for_transport`]）。
///
/// 它排在「正在送事件」的那一段後面（[`Runtime::commit`]）：最長是寫一個小狀態檔
/// 加上送兩個事件。主執行緒不等這一段，系統匣按下全停走 [`void_now`]。排過去之後才讓
/// 世代前進，所以這支一回來，舊的那一趟就不會再存檔、不會再畫、角色也不會再說。回傳
/// 前進之後的世代：作廢的一方拿它交現在的樣子。
pub fn discard_in_flight(runtime: &Runtime) -> u64 {
    let _commit = runtime
        .commit
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    crate::advance_generation(&runtime.generation, next_generation);
    runtime.generation.load(Ordering::Acquire)
}

/// 一份畫面交給畫面：握著 [`Runtime::commit`] 再問一次世代，還是 `generation` 才交。
/// 交結果以外的每一份用量畫面都從這裡出去，所以作廢一回來，比它舊的畫面就不會插到
/// 作廢那一方交的畫面後面。交了回 `true`。
///
/// `publish` 在鎖裡跑：只能送事件，不能等主執行緒，也不能再碰這個 `Runtime`。
pub fn publish_current(
    runtime: &Runtime,
    generation: u64,
    view: &UsageStatusView,
    publish: impl FnOnce(&UsageStatusView, Option<&UsageResetReactionView>),
) -> bool {
    let _commit = runtime
        .commit
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if runtime.generation.load(Ordering::Acquire) != generation {
        return false;
    }
    publish(view, None);
    true
}

/// 不是一趟結果的那一份畫面：標上它屬於的世代，還是那一代才交給畫面（[`publish_current`]），
/// 然後回給呼叫的人。交不出去的那一份比已經交出去的舊：它帶著舊世代回去，畫面認得出來，
/// 不會拿它蓋掉新的。
pub fn answer(
    runtime: &Runtime,
    generation: u64,
    mut view: UsageStatusView,
    publish: impl FnOnce(&UsageStatusView, Option<&UsageResetReactionView>),
) -> UsageStatusView {
    view.generation = generation;
    publish_current(runtime, generation, &view, publish);
    view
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
    expected_generation: u64,
) -> UsageStatusView {
    let stopped = stopped || data_dir.is_some_and(sister_hands::master_stop::is_stopped);
    voided(read_view(runtime, data_dir, stopped), expected_generation)
}

/// 被作廢的那一趟交回的畫面標上它開始時的世代：畫面已經畫過更新世代的樣子，就認得出
/// 這一份比較舊。看板還開著、也沒停的話，畫面說這一趟作廢了：底下列的是存著的上一份，
/// 不是這一趟查到的，也不能被說成「這次沒有連線」。關閉或全停中的畫面照原樣。
fn voided(mut view: UsageStatusView, expected_generation: u64) -> UsageStatusView {
    view.generation = expected_generation;
    if view.enabled == Some(true) && !view.stopped {
        view.fetch_error = Some(QUERY_VOIDED.to_owned());
    }
    view
}

/// 被作廢的那一趟在畫面上的說法。設定頁印成「公開看板這次沒查到：……」。
const QUERY_VOIDED: &str = "查詢在全停或設定變更時作廢，結果沒有留下";

/// 查一次公開看板，回這一趟的畫面。還算數的畫面交給 `publish` 恰好一次；被作廢的
/// 不交，作廢的那一方自己交現在的樣子。
///
/// 連線做完之後，結果在 [`Runtime::commit`] 裡交出去：握著鎖再問一次世代、拿到全停的
/// 邊界，都還算數才存狀態檔、才把畫面和角色那一句交給 `publish`。作廢也拿同一把鎖，
/// 所以全停或設定頁存檔一作廢，被作廢的那一趟就不會再存、不會再畫、角色也不會再說。
/// 沒有結果的那幾條路也在同一把鎖裡交，而且帶著這一趟的世代回去（[`answer`]）。
///
/// `publish` 都在鎖裡跑，作廢會排在它後面：它只能送事件，不能等主執行緒，也不能再碰
/// 這個 `Runtime`。
pub fn refresh_blocking(
    runtime: &Runtime,
    data_dir: Option<&Path>,
    stopped: bool,
    reason: RefreshReason,
    expected_generation: u64,
    publish: impl FnOnce(&UsageStatusView, Option<&UsageResetReactionView>),
) -> UsageStatusView {
    let fetched = match query(runtime, data_dir, stopped, reason, expected_generation) {
        Queried::Answered(view) => return answer(runtime, expected_generation, view, publish),
        Queried::Fetched(fetched) => fetched,
    };
    match fetched.commit(runtime, stopped, expected_generation) {
        Some(committed) => {
            publish(&committed.view, committed.reaction.as_ref());
            committed.view
        }
        None => {
            // 沒有交：什麼都沒存。重問全停再畫。世代沒變的話（別的行程發出的全停）
            // 這一份照樣交；作廢它的若是這個行程，那一方自己會交。
            let view = view_after_invalidation(runtime, data_dir, stopped, expected_generation);
            answer(runtime, expected_generation, view, publish)
        }
    }
}

/// 查詢停在哪裡。一趟查詢只產生一個、只搬一次，兩個 variant 差多大都不值得配置堆積。
#[allow(clippy::large_enum_variant)]
enum Queried<'a> {
    /// 沒有結果要交：讀不到設定、被作廢、被全停擋下。這一份畫面還算數才交出去。
    Answered(UsageStatusView),
    /// 連線做完了，結果還沒交出去。
    Fetched(Fetched<'a>),
}

/// 交完之前一直握著的兩樣：全停的那一格（全停的收尾排在交完之後），和排隊的鎖
/// （下一趟讀狀態檔時讀得到這一趟存回去的）。
struct Held<'a> {
    _admission: MutexGuard<'a, ()>,
    _admit: sister_hands::master_stop::ActivityGuard,
}

/// 連線做完、還沒交出去的一趟查詢。
struct Fetched<'a> {
    dir: &'a Path,
    settings: UsageSettings,
    store: DedupStore,
    outcome: sister_usage::RefreshOutcome,
    held: Held<'a>,
}

/// 算數而且存過的結果。還握著 commit 和全停的邊界：放掉之前，作廢和全停的發出都排在
/// 後面。
struct Committed<'a> {
    view: UsageStatusView,
    reaction: Option<UsageResetReactionView>,
    _boundary: sister_hands::master_stop::ActivityBoundary,
    _commit: MutexGuard<'a, ()>,
    _held: Held<'a>,
}

impl<'a> Fetched<'a> {
    /// 握著 commit 再問一次世代，再拿全停的邊界。都還算數才存狀態檔，算出畫面和角色
    /// 那一句，連同鎖和邊界一起交回去；已經作廢、或全停已經發出（系統匣或別的行程的
    /// `sister stop-all`）就什麼都不存，回 `None`。
    fn commit(
        self,
        runtime: &'a Runtime,
        stopped: bool,
        expected_generation: u64,
    ) -> Option<Committed<'a>> {
        let commit = runtime
            .commit
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if runtime.generation.load(Ordering::Acquire) != expected_generation {
            return None;
        }
        // 別的行程發出全停不會讓這裡的世代前進；這一格擋得住它。
        let boundary = self.held._admit.boundary()?;
        let Fetched {
            dir,
            settings,
            store,
            outcome,
            held,
        } = self;
        if store.save(dir).is_err() {
            // 沒記下這次看過哪個重置：角色不說，下一趟才不會把同一次再說一遍。
            return Some(Committed {
                view: project(
                    runtime.generation.load(Ordering::Acquire),
                    true,
                    Some(sister_usage::usage_store_unwritable_message().to_owned()),
                    stopped,
                    &settings,
                    &store,
                    outcome.view.local_report,
                    outcome.view.served_from,
                    outcome.view.fetch_error,
                    outcome.view.board,
                    outcome.view.board_is_live,
                ),
                reaction: None,
                _boundary: boundary,
                _commit: commit,
                _held: held,
            });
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
        Some(Committed {
            view: project(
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
            _boundary: boundary,
            _commit: commit,
            _held: held,
        })
    }
}

/// 一趟查詢的開頭：排在設定頁的存檔後面，世代還是 `expected_generation` 才做 `start`
/// （讀設定）。存檔從寫之前那一次作廢、寫、到寫完再作廢一次都握著同一把鎖，所以查詢
/// 不會在中間抄到兩次作廢之間的世代、讀到還沒改的設定，又在第二次作廢之前把結果交出去。
/// 世代已經前進就不做 `start`，回 `None`。鎖只握到讀完設定，連線不在裡面。
fn start_after_saves<T>(
    runtime: &Runtime,
    expected_generation: u64,
    start: impl FnOnce() -> T,
) -> Option<T> {
    let _saving = runtime
        .saving
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if runtime.generation.load(Ordering::Acquire) != expected_generation {
        return None;
    }
    Some(start())
}

/// 一趟查詢走到連線結束為止。結果怎麼交出去看 [`Fetched::commit`]。
fn query<'a>(
    runtime: &'a Runtime,
    data_dir: Option<&'a Path>,
    stopped: bool,
    reason: RefreshReason,
    expected_generation: u64,
) -> Queried<'a> {
    let Some(loaded) = start_after_saves(runtime, expected_generation, || {
        let path = sister_core::config::Config::default_path()
            .ok_or_else(|| sister_usage::usage_config_missing_message().to_owned())?;
        sister_core::config::Config::load(&path)
            .map_err(|error| sister_usage::usage_config_parse_message(&format!("{error:#}")))
    }) else {
        return Queried::Answered(view_after_invalidation(
            runtime,
            data_dir,
            stopped,
            expected_generation,
        ));
    };
    let config = match loaded {
        Ok(config) => config,
        Err(message) => {
            return Queried::Answered(unreadable(
                runtime.generation.load(Ordering::Acquire),
                stopped,
                &message,
            ));
        }
    };
    let usage = config.shell.usage;
    let settings = usage_settings(&usage);
    let Some(dir) = data_dir else {
        return Queried::Answered(board_file_unreadable(
            runtime.generation.load(Ordering::Acquire),
            stopped,
            &settings,
            scan_configured(&usage),
            sister_usage::usage_data_dir_missing_message(),
        ));
    };
    let Some(_admit) = sister_hands::master_stop::admit(dir) else {
        return Queried::Answered(read_view(runtime, data_dir, true));
    };
    let _admission = runtime
        .admission
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if runtime.generation.load(Ordering::Acquire) != expected_generation {
        return Queried::Answered(view_after_invalidation(
            runtime,
            data_dir,
            stopped,
            expected_generation,
        ));
    }
    // 排到自己才讀狀態檔。前一趟查詢存回去的結果要算進來：拿它存檔之前的那一份
    // 往下做，會把它的結果蓋掉，同一次重置也會再說一次。
    let mut store = match DedupStore::load(dir) {
        Ok(store) => store,
        Err(_) => {
            return Queried::Answered(board_file_unreadable(
                runtime.generation.load(Ordering::Acquire),
                stopped,
                &settings,
                scan_configured(&usage),
                sister_usage::usage_store_unreadable_message(),
            ));
        }
    };
    if runtime
        .in_flight
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Queried::Answered(read_view(runtime, data_dir, stopped));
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
            return Queried::Answered(view_after_invalidation(
                runtime,
                data_dir,
                stopped,
                expected_generation,
            ));
        }
        if sister_hands::master_stop::is_stopped(dir)
            || runtime.generation.load(Ordering::Acquire) != expected_generation
        {
            runtime.in_flight.store(false, Ordering::Release);
            runtime
                .active_generation
                .store(NO_ACTIVE_GENERATION, Ordering::Release);
            return Queried::Answered(view_after_invalidation(
                runtime,
                data_dir,
                stopped,
                expected_generation,
            ));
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
    Queried::Fetched(Fetched {
        dir,
        settings,
        store,
        outcome,
        held: Held { _admission, _admit },
    })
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

    /// 系統匣按下的那一下（[`void_now`]）和全停寫下之後那一次作廢都不等連線。
    #[test]
    fn voiding_for_a_stop_does_not_wait_for_a_transport() {
        type Void = fn(&Runtime);
        let calls: [(&str, Void); 2] = [
            ("void_now", void_now),
            ("discard_in_flight", |runtime| {
                discard_in_flight(runtime);
            }),
        ];
        for (name, call) in calls {
            let seen = while_a_transport_is_running(call, Duration::from_secs(10));
            assert!(seen.invalidated, "{name}");
            assert!(seen.returned_early, "連線還沒結束時，{name} 沒有回來");
        }
    }

    /// 系統匣在主執行緒上作廢：結果正在交（握著 commit），它也不等，世代當場前進。
    /// 正在交的那一趟已經問過世代，照樣交完；全停的樣子由之後排在它後面的那一方交。
    #[test]
    fn the_tray_voids_at_once_while_a_result_is_being_handed_over() {
        let dir = scratch_dir("tray-void");
        let runtime = Arc::new(Runtime::new());
        let committed = fetched_with_a_new_reset(&runtime, &dir)
            .commit(&runtime, false, 0)
            .expect("世代沒變，結果應該算數");
        let (done, waited) = mpsc::channel();
        let voiding = Arc::clone(&runtime);
        let worker = std::thread::spawn(move || {
            void_now(&voiding);
            let _ = done.send(());
        });
        let returned = waited.recv_timeout(Duration::from_secs(10)).is_ok();
        let generation_while_handing_over = generation(&runtime);
        let still_handing_over = commit_is_held(&runtime);
        drop(committed);
        worker.join().expect("voiding thread");
        assert!(still_handing_over, "前提：結果還在交");
        assert!(returned, "結果還在交，系統匣的作廢就等在它後面");
        assert_eq!(generation_while_handing_over, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 設定頁存檔做的兩步：先作廢，再等連線。
    #[test]
    fn a_settings_save_invalidates_at_once_and_still_waits_for_the_transport() {
        let seen = while_a_transport_is_running(
            |runtime| {
                discard_in_flight(runtime);
                wait_for_transport(runtime);
            },
            Duration::from_millis(300),
        );
        assert!(seen.invalidated, "連線還在跑，設定頁的存檔沒有先讓它作廢");
        assert!(!seen.returned_early, "連線還沒結束，設定頁的存檔就往下走了");
        assert!(seen.returned, "連線結束之後，設定頁的存檔沒有回來");
    }

    /// 設定頁送來的編號長這樣；正式路徑也是從這幾個欄位解出來的。
    fn ticket(page: u64, sequence: u64) -> sister_usage::SaveTicket {
        serde_json::from_value(serde_json::json!({ "page": page, "sequence": sequence }))
            .expect("save ticket")
    }

    fn generation(runtime: &Runtime) -> u64 {
        runtime.generation.load(Ordering::Acquire)
    }

    /// 存檔的鎖現在有沒有人握著。
    fn queue_is_held(runtime: &Runtime) -> bool {
        matches!(
            runtime.saving.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        )
    }

    #[test]
    fn a_save_invalidates_before_and_after_its_write_and_writes_inside_the_queue() {
        let runtime = Runtime::new();
        let mut during_write = None;
        let saved = save_in_order(&runtime, ticket(7, 1), || {
            during_write = Some((generation(&runtime), queue_is_held(&runtime)));
            Ok(())
        });
        // 回來的世代是寫完那一次作廢之後的。
        assert_eq!(saved, Ok(Saved::Written(generation(&runtime))));
        // 寫的那一刻：前一次作廢已經做了，鎖還握著。
        assert_eq!(during_write, Some((1, true)));
        // 回來之後：又作廢了一次，鎖放掉了。
        assert_eq!(generation(&runtime), 2);
        assert!(!queue_is_held(&runtime));
    }

    #[test]
    fn a_save_that_arrives_after_a_later_one_from_its_page_is_not_written() {
        let runtime = Runtime::new();
        let later = save_in_order(&runtime, ticket(7, 2), || Ok(()));
        let after_the_later_one = generation(&runtime);
        assert_eq!(later, Ok(Saved::Written(after_the_later_one)));
        let mut wrote = false;
        let saved = save_in_order(&runtime, ticket(7, 1), || {
            wrote = true;
            Ok(())
        });
        assert_eq!(saved, Ok(Saved::Superseded));
        assert!(!wrote, "比它晚送出的已經寫過，這一筆舊值還是寫下去了");
        // 沒寫的那一筆也不能把後來那一筆的查詢作廢掉。
        assert_eq!(generation(&runtime), after_the_later_one);
        assert!(!queue_is_held(&runtime));
    }

    #[test]
    fn a_save_that_cannot_write_says_so_and_lets_the_next_one_in() {
        let runtime = Runtime::new();
        let failed = save_in_order(&runtime, ticket(7, 1), || Err("寫不進去".to_owned()));
        assert_eq!(failed, Err("寫不進去".to_owned()));
        // 寫之前那一次作廢已經做了；失敗之後鎖要放掉。
        assert_eq!(generation(&runtime), 1);
        assert!(!queue_is_held(&runtime));
        let next = save_in_order(&runtime, ticket(7, 2), || Ok(()));
        assert_eq!(next, Ok(Saved::Written(generation(&runtime))));
    }

    /// 等連線的那一步在存檔的鎖外面，下一筆存檔可能已經抄下自己那一趟的世代。
    /// 它要是再讓世代前進，被作廢的就是下一筆自己的查詢。
    #[test]
    fn waiting_for_the_transport_does_not_invalidate_anything() {
        let runtime = Runtime::new();
        discard_in_flight(&runtime);
        let before = generation(&runtime);
        wait_for_transport(&runtime);
        assert_eq!(generation(&runtime), before);
    }

    /// 存檔的鎖握到寫完為止，但不握到連線結束：連線還在跑的時候，下一筆存檔
    /// 照樣排得進去、寫得下去。
    #[test]
    fn a_save_is_written_while_an_earlier_query_is_still_on_the_wire() {
        let runtime = Arc::new(Runtime::new());
        let transport = runtime.transition.lock().expect("transport fence");
        let (done, waited) = mpsc::channel();
        let caller = Arc::clone(&runtime);
        let worker = std::thread::spawn(move || {
            let saved = save_in_order(&caller, ticket(7, 1), || Ok(()));
            let _ = done.send(saved);
        });
        let saved = waited.recv_timeout(Duration::from_secs(10));
        drop(transport);
        assert_eq!(
            saved,
            Ok(Ok(Saved::Written(generation(&runtime)))),
            "連線沒結束，存檔就寫不下去"
        );
        worker.join().expect("caller thread");
    }

    /// 存檔正在寫設定的時候開始的查詢：排在存檔後面。存檔寫完、又作廢一次之後才問世代，
    /// 拿著兩次作廢中間那一代的查詢對不上，不往下做。
    #[test]
    fn a_query_that_starts_during_a_save_waits_for_it_and_then_does_not_start() {
        let runtime = Arc::new(Runtime::new());
        let (writing, in_write) = mpsc::channel();
        let (finish, finishing) = mpsc::channel::<()>();
        let saver = Arc::clone(&runtime);
        let save = std::thread::spawn(move || {
            save_in_order(&saver, ticket(7, 1), || {
                let _ = writing.send(());
                let _ = finishing.recv_timeout(Duration::from_secs(10));
                Ok(())
            })
        });
        in_write
            .recv_timeout(Duration::from_secs(10))
            .expect("前提：存檔正在寫");
        // 寫之前那一次作廢之後才抄下的世代。
        let between = generation(&runtime);
        let (started, answered) = mpsc::channel();
        let ready = Arc::new(std::sync::Barrier::new(2));
        let querying = Arc::clone(&runtime);
        let entering = Arc::clone(&ready);
        let query = std::thread::spawn(move || {
            entering.wait();
            let _ = started.send(start_after_saves(&querying, between, || ()).is_some());
        });
        ready.wait();
        let answered_during_write = answered.recv_timeout(Duration::from_millis(300)).ok();
        finish.send(()).expect("save thread is waiting");
        let saved = save.join().expect("save thread");
        let answered_after =
            answered_during_write.or_else(|| answered.recv_timeout(Duration::from_secs(10)).ok());
        query.join().expect("query thread");
        assert_eq!(answered_during_write, None, "存檔還在寫，查詢就開始了");
        assert_eq!(
            answered_after,
            Some(false),
            "存檔寫完又作廢之後，查詢還是拿兩次作廢中間的世代開始了"
        );
        assert_eq!(saved, Ok(Saved::Written(generation(&runtime))));
        assert!(between < generation(&runtime), "前提：存檔寫完又作廢了一次");
    }

    /// 沒有存檔在寫、世代也還是那一代：查詢讀設定、往下做。世代已經前進就不讀。
    #[test]
    fn a_query_starts_only_while_its_generation_is_current() {
        let runtime = Runtime::new();
        assert_eq!(
            start_after_saves(&runtime, generation(&runtime), || "讀了設定"),
            Some("讀了設定")
        );
        let stale = generation(&runtime);
        discard_in_flight(&runtime);
        let mut read = false;
        assert_eq!(start_after_saves(&runtime, stale, || read = true), None);
        assert!(!read, "世代已經前進，設定還是讀了");
        assert!(!queue_is_held(&runtime));
    }

    /// 不出門的連線：回一份固定的看板。
    struct Board(Vec<u8>);

    impl sister_usage::Transport for Board {
        fn get(
            &self,
            endpoint: sister_usage::PublicEndpoint,
        ) -> sister_usage::Result<sister_usage::TransportResponse> {
            Ok(sister_usage::TransportResponse {
                status: 200,
                final_url: endpoint.url().to_owned(),
                content_type: Some("application/json".to_owned()),
                content_encoding: None,
                content_length: Some(self.0.len() as u64),
                body: self.0.clone(),
            })
        }
    }

    /// 只有 codex 有一次已驗證重置的看板。
    fn board(event_id: &str, announced_at: &str) -> Board {
        let codex = format!(
            r#"{{"id":"{event_id}","productId":"codex","kind":"reset","announcedAt":"{announced_at}","verified":true}}"#
        );
        let quiet = r#"{"latestEvent":null,"forecast":null,"total":0}"#;
        Board(
            format!(
                r#"{{"updatedAt":"2026-09-21T01:00:22.000Z","products":{{"codex":{{"latestEvent":{codex},"forecast":null,"total":1}},"claude":{quiet},"chatgpt":{quiet},"cursor":{quiet},"gemini":{quiet},"copilot":{quiet},"grok":{quiet}}}}}"#
            )
            .into_bytes(),
        )
    }

    fn scratch_dir(label: &str) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "sister-desktop-usage-{}-{label}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("create usage scratch dir");
        dir
    }

    /// 狀態檔裡記著的那一次 codex 重置。
    fn stored_codex_reset(dir: &Path) -> Option<String> {
        DedupStore::load(dir)
            .expect("usage store")
            .seen
            .get("codex")
            .map(|seen| seen.id.clone())
    }

    /// 連線剛做完、帶著一次新確認重置的一趟查詢（世代 0 開始的）。磁碟上的狀態檔
    /// 還是基準那一份。
    fn fetched_with_a_new_reset<'a>(runtime: &'a Runtime, dir: &'a Path) -> Fetched<'a> {
        let request = |reason, now_unix_ms| sister_usage::RefreshRequest {
            enabled: true,
            reaction_enabled: true,
            stopped: false,
            now_unix_ms,
            reason,
        };
        let mut store = DedupStore::empty();
        sister_usage::refresh_board(
            &board("codex:2026-09-12", "2026-09-12T03:20:36.000Z"),
            &mut store,
            &sister_usage::UnavailableLocalUsage,
            request(RefreshReason::Enable, 1_000),
            || false,
        );
        store.save(dir).expect("baseline store");
        let outcome = sister_usage::refresh_board(
            &board("codex:2026-09-21", "2026-09-21T04:00:00.000Z"),
            &mut store,
            &sister_usage::UnavailableLocalUsage,
            request(
                RefreshReason::Poll,
                1_000 + sister_usage::MIN_GET_INTERVAL_MS,
            ),
            || false,
        );
        assert!(
            matches!(outcome.reaction, ResetReaction::NewlyConfirmed { .. }),
            "前提：這一趟帶著一次新確認的重置"
        );
        assert_eq!(
            stored_codex_reset(dir).as_deref(),
            Some("codex:2026-09-12"),
            "前提：磁碟上還是基準那一份"
        );
        Fetched {
            dir,
            settings: UsageSettings {
                public_status_enabled: true,
                reset_reaction: true,
                local_sessions_enabled: false,
                local_sessions_dir: String::new(),
            },
            store,
            outcome,
            held: Held {
                _admission: runtime.admission.lock().expect("admission"),
                _admit: sister_hands::master_stop::admit(dir).expect("activity admission"),
            },
        }
    }

    fn commit_is_held(runtime: &Runtime) -> bool {
        matches!(
            runtime.commit.try_lock(),
            Err(std::sync::TryLockError::WouldBlock)
        )
    }

    /// 連線做完之後、交出去之前被作廢：不存、不畫、不說。
    #[test]
    fn a_result_invalidated_before_it_is_handed_over_is_neither_saved_nor_said() {
        let dir = scratch_dir("invalidated");
        let runtime = Runtime::new();
        let fetched = fetched_with_a_new_reset(&runtime, &dir);
        discard_in_flight(&runtime);
        assert!(
            fetched.commit(&runtime, false, 0).is_none(),
            "作廢之後，結果還是交出去了"
        );
        assert_eq!(
            stored_codex_reset(&dir).as_deref(),
            Some("codex:2026-09-12"),
            "作廢之後，結果還是存進狀態檔了"
        );
        assert!(!commit_is_held(&runtime));
    }

    /// 還算數的結果：先存，畫面和那一句連同鎖一起交回來。
    #[test]
    fn a_current_result_is_saved_and_comes_back_holding_the_hand_over_lock() {
        let dir = scratch_dir("current");
        let runtime = Runtime::new();
        let committed = fetched_with_a_new_reset(&runtime, &dir)
            .commit(&runtime, false, 0)
            .expect("世代沒變，結果應該算數");
        assert_eq!(
            stored_codex_reset(&dir).as_deref(),
            Some("codex:2026-09-21"),
            "交出去之前沒有先存"
        );
        assert_eq!(
            committed
                .reaction
                .as_ref()
                .map(|reaction| reaction.event_id.as_str()),
            Some("codex:2026-09-21")
        );
        assert!(commit_is_held(&runtime), "結果交回來時已經放掉鎖了");
        drop(committed);
        assert!(!commit_is_held(&runtime));
    }

    /// 結果還在交的時候按下全停：作廢排在交完之後才回來，世代也在那之後才前進。
    #[test]
    fn a_discard_waits_until_the_result_being_handed_over_is_out() {
        let dir = scratch_dir("handing-over");
        let runtime = Arc::new(Runtime::new());
        let committed = fetched_with_a_new_reset(&runtime, &dir)
            .commit(&runtime, false, 0)
            .expect("世代沒變，結果應該算數");
        let (done, waited) = mpsc::channel();
        let discarding = Arc::clone(&runtime);
        // 作廢那條執行緒真的開始跑了才算時間：不然「還沒回來、世代沒動」可能只是它還沒
        // 排到，先讓世代前進、後拿鎖的寫法也會通過。
        let started = Arc::new(std::sync::Barrier::new(2));
        let starting = Arc::clone(&started);
        let worker = std::thread::spawn(move || {
            starting.wait();
            discard_in_flight(&discarding);
            let _ = done.send(());
        });
        started.wait();
        let returned_early = waited.recv_timeout(Duration::from_millis(300)).is_ok();
        let generation_while_handing_over = generation(&runtime);
        drop(committed);
        let returned = returned_early || waited.recv_timeout(Duration::from_secs(10)).is_ok();
        if returned {
            worker.join().expect("discarding thread");
        }
        assert!(!returned_early, "結果還在交，作廢就回來了");
        assert_eq!(generation_while_handing_over, 0, "結果還在交，世代就前進了");
        assert!(returned, "交完之後，作廢沒有回來");
        assert_eq!(generation(&runtime), 1);
    }

    /// 存不進狀態檔：畫面說存不進去，角色不說——沒記下看過哪一次，下一趟會再說一遍。
    #[test]
    fn a_result_that_cannot_be_saved_is_shown_without_a_line() {
        let dir = scratch_dir("unwritable");
        let blocked = dir.join("not-a-directory");
        std::fs::write(&blocked, b"").expect("plain file");
        let runtime = Runtime::new();
        let mut fetched = fetched_with_a_new_reset(&runtime, &dir);
        fetched.dir = blocked.as_path();
        let committed = fetched
            .commit(&runtime, false, 0)
            .expect("世代沒變，結果應該算數");
        assert!(committed.reaction.is_none(), "沒存進去，角色還是說了");
        assert_eq!(
            committed.view.config_error.as_deref(),
            Some(sister_usage::usage_store_unwritable_message())
        );
    }

    /// 結果正在交（握著全停的邊界）的時候，別的行程按下全停：全停要等這一份交完才發得
    /// 出去，所以畫面和角色那一句不會在全停發出之後才送。
    #[test]
    fn a_stop_is_not_requested_while_a_result_is_being_handed_over() {
        let dir = scratch_dir("stop-after-hand-over");
        let runtime = Runtime::new();
        let committed = fetched_with_a_new_reset(&runtime, &dir)
            .commit(&runtime, false, 0)
            .expect("世代沒變，結果應該算數");
        let (pending, published) = mpsc::channel();
        let stopping = {
            let dir = dir.clone();
            std::thread::spawn(move || {
                sister_hands::master_stop::engage_with_pending_observer(&dir, 1, move || {
                    let _ = pending.send(());
                })
            })
        };
        let requested_while_handing_over =
            published.recv_timeout(Duration::from_millis(300)).is_ok();
        drop(committed);
        let requested =
            requested_while_handing_over || published.recv_timeout(Duration::from_secs(10)).is_ok();
        let finished = stopping.join().expect("stop thread");
        assert!(!requested_while_handing_over, "結果還在交，全停就發出了");
        assert!(requested, "交完之後，全停沒有發出");
        finished.expect("交完之後，全停走完");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 別的行程（`sister stop-all`）發出全停，這裡的世代不會前進。連線做完之後才發出的，
    /// 結果一樣不存、不說；全停的收尾等這一趟放手才走完。
    #[test]
    fn a_stop_requested_by_another_process_keeps_the_result_from_being_handed_over() {
        let dir = scratch_dir("stop-elsewhere");
        let runtime = Runtime::new();
        let fetched = fetched_with_a_new_reset(&runtime, &dir);
        let (pending, published) = mpsc::channel();
        let stopping = {
            let dir = dir.clone();
            std::thread::spawn(move || {
                sister_hands::master_stop::engage_with_pending_observer(&dir, 1, move || {
                    let _ = pending.send(());
                })
            })
        };
        published
            .recv_timeout(Duration::from_secs(10))
            .expect("前提：全停已經發出");
        assert!(
            fetched.commit(&runtime, false, 0).is_none(),
            "全停已經發出，結果還是交出去了"
        );
        assert_eq!(
            stored_codex_reset(&dir).as_deref(),
            Some("codex:2026-09-12"),
            "全停已經發出，結果還是存進狀態檔了"
        );
        assert!(!commit_is_held(&runtime));
        stopping
            .join()
            .expect("stop thread")
            .expect("這一趟放手之後，全停走完");
        assert_eq!(generation(&runtime), 0, "前提：擋下它的是全停，不是世代");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 結果以外的畫面：世代還是那一代才交，而且是握著 commit 交的；作廢之後舊的那一份
    /// 不交，作廢那一方拿到的新世代照樣交得出去。
    #[test]
    fn a_view_goes_out_only_inside_the_lock_and_only_while_its_generation_is_current() {
        let runtime = Runtime::new();
        let view = unreadable(0, false, "讀不到");
        let mut seen = Vec::new();
        assert!(publish_current(&runtime, 0, &view, |_, reaction| {
            seen.push((commit_is_held(&runtime), reaction.is_none()));
        }));
        assert_eq!(seen, [(true, true)]);
        let current = discard_in_flight(&runtime);
        assert_eq!(current, generation(&runtime));
        assert!(!publish_current(&runtime, 0, &view, |_, _| {
            seen.push((false, false));
        }));
        assert_eq!(seen.len(), 1, "作廢之後，舊世代的畫面還是交出去了");
        assert!(publish_current(&runtime, current, &view, |_, _| {
            seen.push((true, true));
        }));
        assert_eq!(seen.len(), 2);
        assert!(!commit_is_held(&runtime));
    }

    /// 不是結果的那一份畫面帶著它屬於的世代回去。讀的時候世代已經前進的話，讀到的那一份
    /// 交不出去，回去的也是舊世代：畫面認得出它比已經畫上的舊，不拿它蓋掉新的。
    #[test]
    fn an_answer_carries_its_own_generation_whether_or_not_it_goes_out() {
        let runtime = Runtime::new();
        let stale = generation(&runtime);
        let current = discard_in_flight(&runtime);
        let mut sent = Vec::new();
        let late = answer(
            &runtime,
            stale,
            unreadable(current, false, "讀不到"),
            |view, _| sent.push(view.generation),
        );
        assert_eq!(
            late.generation, stale,
            "交不出去的那一份帶著讀的時候的世代回去"
        );
        assert!(sent.is_empty(), "作廢之後，舊世代的畫面還是交出去了");
        let fresh = answer(
            &runtime,
            current,
            unreadable(current, false, "讀不到"),
            |view, _| sent.push(view.generation),
        );
        assert_eq!(fresh.generation, current);
        assert_eq!(sent, [current]);
    }

    /// 被作廢的那一趟：看板開著、沒停，畫面說作廢了；關閉或全停中的畫面照原樣。三種都
    /// 帶它開始時的世代，不是讀畫面那時的：作廢它的那一方交的畫面比較新，畫面拿世代
    /// 認得出來。
    #[test]
    fn a_voided_query_says_so_only_while_the_board_is_on_and_running() {
        let view = |enabled, stopped| {
            project(
                5,
                true,
                None,
                stopped,
                &UsageSettings {
                    public_status_enabled: enabled,
                    reset_reaction: false,
                    local_sessions_enabled: false,
                    local_sessions_dir: String::new(),
                },
                &DedupStore::empty(),
                sister_usage::UnavailableLocalUsage.report(),
                sister_usage::ServedFrom::CooldownCache,
                None,
                None,
                true,
            )
        };
        assert_eq!(
            voided(view(true, false), 2).fetch_error.as_deref(),
            Some(QUERY_VOIDED)
        );
        assert_eq!(voided(view(false, false), 2).fetch_error, None);
        assert_eq!(voided(view(true, true), 2).fetch_error, None);
        for (enabled, stopped) in [(true, false), (false, false), (true, true)] {
            assert_eq!(
                view(enabled, stopped).generation,
                5,
                "前提：讀到的是現在的世代"
            );
            assert_eq!(voided(view(enabled, stopped), 2).generation, 2);
        }
    }
}
