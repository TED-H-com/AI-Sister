//! Windows 上剛寫完或剛被放掉的檔案，可能還被別的行程握著一下子。
//!
//! 掃毒與索引服務會短暫打開新檔；被 Job Object 終止的行程也要一點時間才放掉它的
//! 工作目錄。這裡只重試那幾種「等一下就好」的錯誤，其他錯誤第一次就交回去。

use std::io;
use std::time::Duration;

/// 最多試幾次、每次之間停多久。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Budget {
    attempts: u32,
    pause: Duration,
}

impl Budget {
    /// 讀設定檔，以及存設定檔時打開原檔、換上新檔：每一步各自最多多等 0.2 秒。
    pub(crate) const REPLACE: Self = Self::new(11, Duration::from_millis(20));
    /// 行程剛被終止之後刪它的工作目錄：最多多等 1 秒。
    pub(crate) const REMOVE_WORKSPACE: Self = Self::new(41, Duration::from_millis(25));

    pub(crate) const fn new(attempts: u32, pause: Duration) -> Self {
        Self { attempts, pause }
    }
}

/// `ERROR_ACCESS_DENIED`、`ERROR_SHARING_VIOLATION`、`ERROR_DIR_NOT_EMPTY`。
pub(crate) fn held_by_another_process(error: &io::Error) -> bool {
    matches!(error.raw_os_error(), Some(5 | 32 | 145))
}

/// 只有 `ERROR_SHARING_VIOLATION`：打不開是因為別人開著，不是因為沒有權限。
pub(crate) fn sharing_violation(error: &io::Error) -> bool {
    error.raw_os_error() == Some(32)
}

pub(crate) fn briefly<T>(
    budget: Budget,
    transient: fn(&io::Error) -> bool,
    operation: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    briefly_pausing(budget, transient, operation, std::thread::sleep)
}

/// 同上，停頓交給呼叫端：測試用它記下實際停了幾次、各多久。
fn briefly_pausing<T>(
    budget: Budget,
    transient: fn(&io::Error) -> bool,
    mut operation: impl FnMut() -> io::Result<T>,
    mut pause: impl FnMut(Duration),
) -> io::Result<T> {
    let mut attempt = 1;
    loop {
        match operation() {
            Err(error) if attempt < budget.attempts && transient(&error) => {
                attempt += 1;
                pause(budget.pause);
            }
            result => return result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREE_TRIES: Budget = Budget::new(3, Duration::ZERO);

    /// 前 `failures` 次回 `code`，之後成功；回傳結果與實際呼叫次數。
    fn run(failures: u32, code: i32, transient: fn(&io::Error) -> bool) -> (io::Result<u32>, u32) {
        let mut calls = 0;
        let result = briefly(THREE_TRIES, transient, || {
            calls += 1;
            if calls <= failures {
                Err(io::Error::from_raw_os_error(code))
            } else {
                Ok(calls)
            }
        });
        (result, calls)
    }

    #[test]
    fn a_transient_failure_is_tried_again_until_it_succeeds() {
        let (result, calls) = run(2, 32, held_by_another_process);
        assert_eq!(result.unwrap(), 3);
        assert_eq!(calls, 3);
    }

    /// 三次各回不同的錯誤碼；交回來的是最後一次的那個，不是第一次的。
    #[test]
    fn the_last_error_comes_back_once_the_budget_is_spent() {
        let mut codes = [5, 32, 145].into_iter();
        let result: io::Result<()> = briefly(THREE_TRIES, held_by_another_process, || {
            Err(io::Error::from_raw_os_error(codes.next().unwrap()))
        });
        assert_eq!(result.unwrap_err().raw_os_error(), Some(145));
        assert_eq!(codes.next(), None);
    }

    #[test]
    fn any_other_error_comes_back_from_the_first_attempt() {
        let (result, calls) = run(9, 2, held_by_another_process);
        assert_eq!(result.unwrap_err().raw_os_error(), Some(2));
        assert_eq!(calls, 1);
    }

    #[test]
    fn only_the_named_codes_count_as_held_by_another_process() {
        let code = io::Error::from_raw_os_error;
        for held in [5, 32, 145] {
            assert!(held_by_another_process(&code(held)), "{held}");
        }
        for other in [2, 3, 17, 33, 183] {
            assert!(!held_by_another_process(&code(other)), "{other}");
        }
        assert!(!held_by_another_process(
            &io::ErrorKind::PermissionDenied.into()
        ));
        assert!(sharing_violation(&code(32)));
        for other in [5, 145, 2] {
            assert!(!sharing_violation(&code(other)), "{other}");
        }
    }

    /// 一直被別人握著：把正式的預算跑到底，記下每一次實際要求的停頓。
    #[test]
    fn a_spent_production_budget_has_waited_exactly_its_stated_limit() {
        for (budget, limit) in [
            (Budget::REPLACE, Duration::from_millis(200)),
            (Budget::REMOVE_WORKSPACE, Duration::from_secs(1)),
        ] {
            let mut calls = 0u32;
            let mut pauses = Vec::new();
            let result: io::Result<()> = briefly_pausing(
                budget,
                held_by_another_process,
                || {
                    calls += 1;
                    Err(io::Error::from_raw_os_error(32))
                },
                |pause| pauses.push(pause),
            );
            assert_eq!(result.unwrap_err().raw_os_error(), Some(32));
            assert!(calls > 1, "{budget:?}");
            // 最後一次失敗之後不再停。
            assert_eq!(pauses.len() as u32, calls - 1, "{budget:?}");
            assert_eq!(pauses.iter().sum::<Duration>(), limit, "{budget:?}");
        }
    }

    /// 停頓是真的睡，不是只數次數。只驗下界，而且兩次停頓只要求一次的長度：
    /// 慢的機器只會等更久，計時器粗的機器單次可能略短。
    #[test]
    fn the_pause_between_attempts_really_waits() {
        let pause = Duration::from_millis(40);
        let started = std::time::Instant::now();
        let result: io::Result<()> = briefly(Budget::new(3, pause), sharing_violation, || {
            Err(io::Error::from_raw_os_error(32))
        });
        assert!(result.is_err());
        assert!(started.elapsed() >= pause, "{:?}", started.elapsed());
    }
}
