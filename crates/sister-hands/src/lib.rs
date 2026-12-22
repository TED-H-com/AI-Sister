//! Phase 6 的平台無關 hands 邊界。
//!
//! 目前有 `observe`、必須由按鈕觸發的 `suggest`，以及受 grant 和逐步核准約束的
//! `semi-action`。真正開 URL、檔案或聚焦視窗的平台接線由呼叫端實作 [`Executor`]。
//!
//! **這個 crate 不依賴 `sister-core`，`sister-core` 也不依賴它。** hands 在
//! SPEC §9 裡是物理隔離的 sidecar；讓記憶那一層編進行動那一層，是把隔離
//! 寫成一句文件上的話。承諾卡的 `allowed_next_step` 是一串字，解析它不需要
//! 認識 `CommitmentRow`——見 [`commitment_action`]。

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
};

pub mod commitment_action;
pub mod handoff;
pub mod irreversible;
pub mod kill_switch;
pub mod master_stop;
pub mod platform;
pub mod replay_copy;
pub mod semi_action;
#[cfg(feature = "staging-approval")]
pub mod staging_approval;
pub mod target_policy;
pub mod url_policy;

/// 權限階梯（SPEC §9.1）。
///
/// Phase 7 的接手（`sister takeover`）走的仍是 `SemiAction` 這一級：她把一張
/// 最窄的授權書連同要做的每一步端到他面前，他答「好」之後，每一步照樣重新驗
/// scope、期限、步數與畫面，並留下 run audit。那張授權書只活在那一個行程的記憶
/// 體裡、不存成 `grant.json`；它沒有一組更寬的執行權限，所以不另放一個
/// `Takeover` 變體。
///
/// **這個 enum 沒有 `Default`，而且不要替它加一個。** 字母人那一支唯一的
/// 呼叫端寫死 [`Self::Suggest`]，因為那條路上會走到 [`execute_with`] 的只有
/// 「使用者按了按鈕」這一種事——`Suggestion` 拿不到 [`UserButtonPress`] 就
/// 建不出來。在這裡寫「預設是 observe」而呼叫端傳 suggest，是在文件上立一
/// 條沒有人守的規矩。真的要一個「連按了也不准動」的開關的時候，那是 config
/// 裡的一個欄位，不是這裡的一句話。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// 物理上沒有手——[`execute_with`] 在這一級一律拒絕。
    Observe,
    /// 可開 URL／檔案／聚焦視窗，且**僅限使用者當場親手答應**。
    ///
    /// alpha.69 這裡寫的是「僅限使用者點按鈕觸發」，那時候只有字母人上那顆
    /// 按鈕走得到。alpha.70 的 `sister do` 在終端機上讀一個「好」也走這一級，
    /// 於是「按鈕」變成假話。守住的那件事沒有變——見 [`UserButtonPress`]。
    Suggest,
    /// 結構化任務授權 + 綁定具體內容的逐步核准。
    SemiAction,
}

/// **人當場親手答應**這件事的憑證。
///
/// 私有欄位使模型輸出、L0 文字和一般資料解析不能自己拼出這張票——這是它唯一
/// 的職責，而且從 alpha.69 到今天沒有變。
///
/// 變的是「親手答應」長什麼樣子：alpha.69 只有字母人上那顆 suggestion 按鈕的
/// click handler，所以這段話當時寫的是「只能由 UI 的按鈕鑄出」；alpha.70 的
/// `sister do` 在終端機上讀一個「好」，走的是同一個 [`SuggestionButton::press`]。
/// 兩個都是人，都不是模型——名單會再長，型別上的那道牆不會鬆。
#[derive(Debug, PartialEq, Eq)]
pub struct UserButtonPress(());

/// 這一步是憑什麼跑的。
///
/// 兩者都是**正當**的批准，差別在這一步有沒有當場核准。log 必須分得出來：
/// 這份 log 存在的理由就是回答「她憑什麼做這件事」。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovedBy {
    /// 他當場按的。
    Press,
    /// 憑一張先前簽好的票自己跑的——沒有這一步的當場核准。
    StandingGrant,
}

/// 一張票批准了某一步之後才拿得到的憑證。
/// 私有欄位、沒有公開建構子——唯一的來源是 `Grant::authorize_unattended`。
#[derive(Debug, PartialEq, Eq)]
pub struct GrantPermit(ActionSnapshot);

/// 拿 A 的 permit 去接 B 的按鈕。兩個目標都保留，讓錯誤不只說「不合」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantPermitMismatch {
    authorized: ActionSnapshot,
    requested: ActionSnapshot,
}

impl std::fmt::Display for GrantPermitMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "standing grant 的 permit 只對「{}」有效，不能拿去做「{}」",
            self.authorized.describe(),
            self.requested.describe()
        )
    }
}

impl std::error::Error for GrantPermitMismatch {}

#[derive(Debug, PartialEq, Eq)]
pub struct SuggestionAuthorization(SuggestionAuthorizationKind);

#[derive(Debug, PartialEq, Eq)]
enum SuggestionAuthorizationKind {
    Press(UserButtonPress),
    StandingGrant(GrantPermit),
}

impl UserButtonPress {
    fn from_button_click() -> Self {
        Self(())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Suggestion {
    OpenUrl {
        url: String,
        authorization: SuggestionAuthorization,
    },
    OpenFile {
        path: PathBuf,
        authorization: SuggestionAuthorization,
    },
    FocusWindow {
        title: String,
        authorization: SuggestionAuthorization,
    },
}

impl Suggestion {
    pub fn open_url(pressed: UserButtonPress, url: String) -> Self {
        Self::OpenUrl {
            url,
            authorization: SuggestionAuthorization(SuggestionAuthorizationKind::Press(pressed)),
        }
    }

    pub fn open_file(pressed: UserButtonPress, path: PathBuf) -> Self {
        Self::OpenFile {
            path,
            authorization: SuggestionAuthorization(SuggestionAuthorizationKind::Press(pressed)),
        }
    }

    pub fn focus_window(pressed: UserButtonPress, title: String) -> Self {
        Self::FocusWindow {
            title,
            authorization: SuggestionAuthorization(SuggestionAuthorizationKind::Press(pressed)),
        }
    }

    /// 具體動作 + 具體目標（SPEC §9.7：核准綁「把 A 檔上傳到 B 表單」，
    /// 不綁「幫我處理這件事」）。
    ///
    /// 文案只有 [`ActionSnapshot::describe`] 那一份。按鈕上寫的、action log
    /// 裡記的、和真的做出去的，必須是同一句話——分成兩份的那一天，畫面上
    /// 承諾的和日誌裡記下的會是兩件事，而兩邊各自都是真的。
    pub fn describe(&self) -> String {
        self.snapshot().describe()
    }

    pub fn snapshot(&self) -> ActionSnapshot {
        match self {
            Self::OpenUrl { url, .. } => ActionSnapshot::OpenUrl { url: url.clone() },
            Self::OpenFile { path, .. } => ActionSnapshot::OpenFile { path: path.clone() },
            Self::FocusWindow { title, .. } => ActionSnapshot::FocusWindow {
                title: title.clone(),
            },
        }
    }

    /// 只給 crate 內的兩個執行隘口看。外部 caller 不該能把 grant 產生的
    /// suggestion 冒充成人剛按下去的 suggestion。
    const fn approved_by(&self) -> ApprovedBy {
        let authorization = match self {
            Self::OpenUrl { authorization, .. }
            | Self::OpenFile { authorization, .. }
            | Self::FocusWindow { authorization, .. } => authorization,
        };
        match &authorization.0 {
            SuggestionAuthorizationKind::Press(_) => ApprovedBy::Press,
            SuggestionAuthorizationKind::StandingGrant(_) => ApprovedBy::StandingGrant,
        }
    }
}

/// 即使未實作也不得由任務授權繼承的五類權限（SPEC §9.2）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeverInherited {
    Submit,
    Publish,
    Pay,
    Delete,
    OpenTerminal,
}

impl NeverInherited {
    pub const ALL: [Self; 5] = [
        Self::Submit,
        Self::Publish,
        Self::Pay,
        Self::Delete,
        Self::OpenTerminal,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Submit => "送出",
            Self::Publish => "發布",
            Self::Pay => "付款",
            Self::Delete => "刪除",
            Self::OpenTerminal => "開 terminal",
        }
    }
}

/// 這個動作落在永不繼承的哪一類——沒有的話回 `None`。
///
/// 沒有 `_`：新增任何 suggestion 都必須在編譯期回答它是否落入那五類。
/// 這比一個 runtime 檢查有用，因為 runtime 檢查是可以忘記呼叫的。
///
/// 回 `Option<NeverInherited>` 而不是 `bool`，是因為呼叫端要說得出**是哪一類**
/// ——「因為這是付款」和「因為這是刪除」是使用者要看到的兩句不同的話。
pub const fn never_inherited_class(suggestion: &Suggestion) -> Option<NeverInherited> {
    match suggestion {
        Suggestion::OpenUrl { .. } => None,
        Suggestion::OpenFile { .. } => None,
        Suggestion::FocusWindow { .. } => None,
    }
}

pub const fn is_never_inherited(suggestion: &Suggestion) -> bool {
    never_inherited_class(suggestion).is_some()
}

/// 尚未被人按下的 suggestion 按鈕；解析模型產生的欄位最多只能得到這個型別。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuggestionButton(SuggestionDraft);

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum SuggestionDraft {
    OpenUrl { url: String },
    OpenFile { path: PathBuf },
    FocusWindow { title: String },
}

impl SuggestionButton {
    pub fn parse_json(value: &str) -> serde_json::Result<Self> {
        serde_json::from_str(value).map(Self)
    }

    /// 按鈕上要寫的字。和按下去之後 [`Suggestion::describe`] 講的是同一句。
    pub fn describe(&self) -> String {
        self.snapshot().describe()
    }

    /// 取出按鈕即將核准的死資料；這不會放寬執行權限。
    ///
    /// [`ActionSnapshot`] 不帶 [`UserButtonPress`]，本來就是公開且任何呼叫端都能
    /// 建構的 enum；公開的 [`Self::describe`] 也一直由同一份 snapshot 算出來。
    /// 真正鑄出按壓憑證、讓動作有機會通過執行隘口的仍然只有 [`Self::press`]。
    pub fn snapshot(&self) -> ActionSnapshot {
        match &self.0 {
            SuggestionDraft::OpenUrl { url } => ActionSnapshot::OpenUrl { url: url.clone() },
            SuggestionDraft::OpenFile { path } => ActionSnapshot::OpenFile { path: path.clone() },
            SuggestionDraft::FocusWindow { title } => ActionSnapshot::FocusWindow {
                title: title.clone(),
            },
        }
    }

    /// UI click handler 的唯一入口；憑證在這裡鑄出，外部不能直接建構。
    pub fn press(self) -> Suggestion {
        let pressed = UserButtonPress::from_button_click();
        match self.0 {
            SuggestionDraft::OpenUrl { url } => Suggestion::open_url(pressed, url),
            SuggestionDraft::OpenFile { path } => Suggestion::open_file(pressed, path),
            SuggestionDraft::FocusWindow { title } => Suggestion::focus_window(pressed, title),
        }
    }

    pub fn take_up(self, permit: GrantPermit) -> Result<Suggestion, GrantPermitMismatch> {
        let requested = self.snapshot();
        if permit.0 != requested {
            return Err(GrantPermitMismatch {
                authorized: permit.0,
                requested,
            });
        }
        let authorization =
            SuggestionAuthorization(SuggestionAuthorizationKind::StandingGrant(permit));
        Ok(match self.0 {
            SuggestionDraft::OpenUrl { url } => Suggestion::OpenUrl { url, authorization },
            SuggestionDraft::OpenFile { path } => Suggestion::OpenFile {
                path,
                authorization,
            },
            SuggestionDraft::FocusWindow { title } => Suggestion::FocusWindow {
                title,
                authorization,
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum ActionSnapshot {
    OpenUrl { url: String },
    OpenFile { path: PathBuf },
    FocusWindow { title: String },
}

impl ActionSnapshot {
    /// 全 crate 唯一一份動作文案。
    pub fn describe(&self) -> String {
        match self {
            Self::OpenUrl { url } => format!("開啟網址：{url}"),
            Self::OpenFile { path } => format!("開啟檔案：{}", path.display()),
            Self::FocusWindow { title } => format!("聚焦視窗：{title}"),
        }
    }

    /// 這一步的目標字串，用來跟記憶裡那筆 fact 的 `raw` 對照。
    ///
    /// **全 crate 唯一一份**，理由和 [`Self::describe`] 一樣。兩個呼叫端
    /// （`sister do` 的 `step_app`、字母人的 `gate_suggestion`）都要用同一份，
    /// 各抄一份的話，哪天多一種動作，一邊會去查 fact、另一邊不會——於是終端機
    /// 檢查的目標和字母人印在按鈕上面那句話講的目標，會是不同的東西。
    ///
    /// `None`＝這種動作沒有可以拿來比對的目標字串。`FocusWindow` 比的是視窗
    /// 標題，那不是記憶裡的 fact，所以不拿它去查。
    pub fn expected_target(&self) -> Option<String> {
        match self {
            Self::OpenUrl { url } => Some(url.clone()),
            Self::OpenFile { path } => Some(path.to_string_lossy().into_owned()),
            Self::FocusWindow { .. } => None,
        }
    }
}

/// 為什麼**根本沒有交給作業系統**。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "refusal", rename_all = "snake_case")]
pub enum RefusalReason {
    /// 他被問了，他說不要。**這不是她拒絕，是他拒絕**——但結果一樣是
    /// 根本沒有交給作業系統，所以它屬於 `Refused` 而不是 `Failed`。
    ///
    /// 少了這一種的話，一次「他說不要」在 action log 上會是一片空白，
    /// 而空白讀起來是「她從來沒問過這一步」。
    UserDeclinedThisStep,
    /// `observe` 級物理上沒有手。
    ObserveHasNoHands,
    /// 落在永不繼承的五類裡，要單獨核准（SPEC §9.2）。
    NeverInherited { class: NeverInherited },
    /// 這一類不能憑 standing grant 無人執行，必須有人當場按。
    NeedsLivePress { class: NeverInherited },
    /// `semi-action` 必須走會讀 grant 與步級核准的隘口。
    SemiActionNeedsGrantAndStepApproval,
    /// grant 的四維 scope 裡有一維不涵蓋這一步（SPEC §9.1）。
    NotCoveredByGrant {
        rejection: semi_action::GrantRejection,
    },
    /// 目標白名單在碰到作業系統前拒絕了這一步。
    ///
    /// 這不是 [`Outcome::Failed`]：沒有 OS 呼叫發生。`why` 是共用 target policy
    /// 產生的理由，讓即時輸出與 action log 都說得出是哪一條規則擋下來。
    TargetRejectedBeforeOs { why: String },
    /// 無人值守時，下一步目標沒有一張被承諾引用的畫面可供核對。
    UnattendedTargetHasNoCitedFrame { why: TargetFrameGap },
    /// 無人值守時，這一步要開的網址過不了他自己選的那道規則（#42）。
    ///
    /// **和 `NeverInherited` 是兩回事**：那一類兩種批准來源都擋，這一種
    /// 只擋票、當場按了就放行——因為他選的就是「按了才算」。
    UnattendedUrlOriginUnknown { why: UrlOriginGap },
    /// 手上那張核准票是對**另一步**簽的（SPEC §9.7）。
    ApprovalWasForAnotherStep {
        mismatch: semi_action::ApprovalMismatch,
    },
    /// 手被拔掉了（`hands.stop`）——這一步沒有交給作業系統。
    HandsPulled { since_ms: Option<i64> },
    /// 全停開關在（`master.stop`）——這一步沒有交給作業系統。
    MasterStopped { since_ms: Option<i64> },
}

/// 同一份清單生出 enum、`ALL`、`COUNT`。加一種就要改這份清單，
/// 測試的 `for why in TargetFrameGap::ALL` 才餵得到它。手寫一份 enum
/// 再手寫一份 `ALL` 的話，補完 exhaustive match 之後不必動陣列，新
/// variant 一次都沒被餵進去。
macro_rules! define_gaps {
    ($name:ident { $(
        $(#[$attr:meta])*
        $variant:ident
    ),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name {
            $(
                $(#[$attr])*
                $variant,
            )+
        }

        impl $name {
            pub const ALL: [Self; { 0 $(+ { let _ = stringify!($variant); 1 })+ }] = [
                $(Self::$variant,)+
            ];
            pub const COUNT: usize = Self::ALL.len();

            pub const fn index(self) -> usize {
                let mut i = 0;
                $(
                    if matches!(self, Self::$variant) {
                        return i;
                    }
                    i += 1;
                )+
                i
            }
        }
    };
}

define_gaps! { TargetFrameGap {
    NoTargetRecorded,
    Forgotten,
    RowReplaced,
    FrameNotRecorded,
    /// 聯集裡就沒有這張畫面：兩個 pass 誰都沒指過它。
    ///
    /// **沒有第四個 variant 專講「交集是空的」。** 交集空不空是那個集合的性質，
    /// 不是這一步被擋下來的理由：目標在聯集裡就是 [`TargetFrameGap::CitedByOnlyOnePass`]，
    /// 不在聯集裡就是這一個。硬要分的話，唯一到得了的輸入是「連聯集都空了」，
    /// 而那時候誠實的診斷還是這一句。
    FrameNotCited,
    /// 這筆承諾記在加「兩個 pass 都要指過畫面」這道檢查之前，問不出來。
    RecordedBeforeAgreedEvidence,
    /// 聯集有這張畫面、交集沒有：只有一個 pass 指過。
    CitedByOnlyOnePass,
}}

define_gaps! { UrlOriginGap {
    /// 她還沒問過他。**這不是他說了不要**——兩句話在畫面上必須分得開，
    /// 否則這個設定自己就犯了「兩種 0」：沒問過和拒絕長得一模一樣。
    NotAskedYet,
    /// 他選了「網址要我當場按」。票跑不動它，這是他要的。
    YouSaidPressItYourself,
    /// 他選了「說得出來源就可以」，而這個站不在她目前可採信的錄製來源裡。
    NotInHerRecord,
    /// 他選了「說得出來源就可以」，但目前沒有一筆可採信的錄製 URL。
    /// 這跟「這一個網址不在紀錄裡」是兩件事；舊版錄製可能仍有 URL，
    /// 但無法排除是焦點查詢失敗時留下的半截輸入，所以不能拿來背書。
    #[serde(alias = "no_recorded_urls", alias = "she_is_not_reading_urls")]
    NoTrustedRecordedUrls,
    /// 那一串字讀不出一個站名，所以連要和哪個已留存 host 對照都問不出口。
    NotAReadableSite,
    /// 這個站去過，但紀錄裡沒有這一條路徑。同站不同頁不能借 host 當授權。
    PathNotInHerRecord,
    /// 路徑對得上，但 scheme、有效 port 或 query／fragment 不是紀錄裡那一條去處。
    DestinationNotTheRecordedOne,
    /// 目標來自／重複出現在畫面文字，或位址列是另一網址。
    TargetOnlyInScreenText,
    /// 目標那張畫面的位址列沒量到，不能拿空值冒充相同。
    TargetAddressUnmeasured,
    /// 來源畫面不屬於可採信的 Windows 錄製，不能借另一場的紀錄授權。
    TargetSourceUntrusted,
}}

impl UrlOriginGap {
    /// 無人值守時，這一步為什麼沒有開那個網址。**只有這裡寫。**
    ///
    /// `host` 給 [`Self::NotInHerRecord`] 和 [`Self::PathNotInHerRecord`] 用；
    /// 其他種給不給都一樣，因為它們講的不是「哪一個站」。
    pub fn unattended_message(&self, host: Option<&str>, answer_cmd: Option<&str>) -> String {
        match self {
            Self::NotAskedYet => {
                let next = answer_cmd
                    .map(|cmd| format!("要現在回答就跑 `{cmd}`。"))
                    .unwrap_or_else(|| {
                        "請回到這一趟使用的設定入口回答；這一列沒有保存設定檔路徑。".into()
                    });
                format!(
                    "這一步要開一個網址，而我還沒問過你「我一個人在跑的時候，可不可以自己按網址」。\
                     **這不是你說了不要，是我還沒問**——所以我先不開。{next}"
                )
            }
            Self::YouSaidPressItYourself => {
                "你說過網址要你當場按。這一步是憑授權票跑的，這一趟沒有你當場按，\
                 所以我把它擱著——這是你選的，不是出了什麼事。"
                    .to_string()
            }
            Self::NotInHerRecord => match host {
                Some(host) => format!(
                    "你說過我可以自己按網址，條件是我要說得出它從哪來。而這個站（{host}）\
                     在我目前可採信的錄製來源裡找不到——我只是在這一步讀到這串字，\
                     沒有別的東西替它背書。"
                ),
                None => "你說過我可以自己按網址，條件是我要說得出它從哪來。而這個站\
                         在我目前可採信的錄製來源裡找不到。"
                    .to_string(),
            },
            Self::NoTrustedRecordedUrls => {
                "你說過我可以自己按網址，條件是我要說得出它從哪來。但我目前沒有\
                 可以確認為已完成網址、能替這一步背書的錄製來源。舊版紀錄可能留著 URL，\
                 但當時焦點問不出來時可能把輸入到一半的字當成完成網址，所以我不拿它們背書；\
                 也可能只是還沒用新版錄到。光看可用的來源，我分不出是哪一種。"
                    .to_string()
            }
            Self::NotAReadableSite => {
                "你說過我可以自己按網址，條件是我要說得出它從哪來。而這一串字我讀不出一個站名，\
                 所以我連要拿哪個 host 和留下的紀錄對照都問不出口。"
                    .to_string()
            }
            Self::PathNotInHerRecord => match host {
                Some(host) => format!(
                    "你說過我可以自己按網址，條件是我要說得出它從哪來。這個站（{host}）\
                     我去過，但不是這一頁——紀錄裡沒有這一條路徑，所以票跑不動它。"
                ),
                None => "你說過我可以自己按網址，條件是我要說得出它從哪來。這個站\
                         我去過，但不是這一頁——紀錄裡沒有這一條路徑，所以票跑不動它。"
                    .to_string(),
            },
            Self::DestinationNotTheRecordedOne => {
                "你說過我可以自己按網址，條件是我要說得出它從哪來。這一頁的路徑我記過，\
                 但協定、連接埠或網址後面的查詢／錨點不是紀錄裡同一條去處，所以票跑不動它。要開請你當場看過再按。"
                    .to_string()
            }
            Self::TargetOnlyInScreenText => {
                "來源畫面的文字也提供了這個網址，或位址列與目標不同。這一步可能是照畫面文字提出的，\
                 無人值守先不開；要開請你當場看過再按。"
                    .to_string()
            }
            Self::TargetAddressUnmeasured => {
                "這一步的來源畫面沒有可確認的位址列網址，無法證明要開的正是當時瀏覽的頁面。\
                 無人值守先不開；要開請你當場看過再按。"
                    .to_string()
            }
            Self::TargetSourceUntrusted => {
                "這一步的來源畫面不是可採信的 Windows 錄製，不能用另一場的網址紀錄替它授權。\
                 無人值守先不開；要開請你當場看過再按。"
                    .to_string()
            }
        }
    }
}

impl TargetFrameGap {
    /// 無人值守拒絕的那一句。**只有這裡寫。**
    ///
    /// `RefusalReason::message` 不帶 id；`ops.rs` 把 `fact:{id}` / `frame:{id}`
    /// 和無畫面來源接進來。同一支方法，所以兩句話不會對「這張畫面有沒有被
    /// 引用」講相反的話。
    pub fn unattended_message(
        &self,
        fact_id: Option<i64>,
        frame_id: Option<i64>,
        frameless_origin: Option<&str>,
    ) -> String {
        match self {
            Self::NoTargetRecorded => {
                "無人值守拒絕：這筆承諾沒有記下一步目標的 fact 出處。".to_string()
            }
            Self::Forgotten => match fact_id {
                Some(id) => {
                    format!("無人值守拒絕：下一步目標 fact:{id} 已被忘掉、或過了保留期。")
                }
                None => "無人值守拒絕：下一步目標已被忘掉、或過了保留期。".to_string(),
            },
            Self::RowReplaced => match fact_id {
                Some(id) => {
                    format!("無人值守拒絕：下一步目標 fact:{id} 那一列已經換成別的內容。")
                }
                None => "無人值守拒絕：下一步目標那一列已經換成別的內容。".to_string(),
            },
            Self::FrameNotRecorded => match (fact_id, frameless_origin) {
                (Some(id), Some(origin)) => format!(
                    "無人值守拒絕：下一步目標 fact:{id} {origin}，沒有畫面出處，所以無人值守永遠不會做它。要做請在終端機裡自己看過再按。"
                ),
                (Some(id), None) => format!(
                    "無人值守拒絕：下一步目標 fact:{id} 沒有畫面出處，所以無人值守永遠不會做它。要做請在終端機裡自己看過再按。"
                ),
                (None, Some(origin)) => format!(
                    "無人值守拒絕：下一步目標 {origin}，沒有畫面出處，所以無人值守永遠不會做它。要做請在終端機裡自己看過再按。"
                ),
                (None, None) => {
                    "無人值守拒絕：下一步目標沒有畫面出處，所以無人值守永遠不會做它。要做請在終端機裡自己看過再按。".to_string()
                }
            },
            Self::RecordedBeforeAgreedEvidence => {
                "無人值守拒絕：這筆承諾記在加這道檢查之前，問不出兩個 pass 同不同意這張畫面。"
                    .to_string()
            }
            Self::CitedByOnlyOnePass => match (fact_id, frame_id) {
                (Some(fid), Some(frid)) => format!(
                    "無人值守拒絕：只有一個 pass 指過下一步目標 fact:{fid} 的畫面 frame:{frid}。"
                ),
                _ => "無人值守拒絕：只有一個 pass 指過下一步目標的畫面。".to_string(),
            },
            Self::FrameNotCited => match (fact_id, frame_id) {
                (Some(fid), Some(frid)) => format!(
                    "無人值守拒絕：承諾沒有引用下一步目標 fact:{fid} 的畫面 frame:{frid}。"
                ),
                _ => "無人值守拒絕：承諾沒有引用下一步目標的畫面。".to_string(),
            },
        }
    }
}

/// 一次拒絕該被算進收尾那一行的哪一格。
///
/// **這幾格分開，是因為它們的下一步不一樣。** 收尾本來只有「授權擋掉 N 步」
/// 一格裝下所有非拔手的拒絕，於是 [`RefusalReason::ApprovalWasForAnotherStep`]
/// ——SPEC §9.7 那道「螢幕上給他看的，和要交給作業系統的，不是同一步」的警報，
/// 這支程式偵測得到最嚴重的一件事——被報成一句例行的範圍不符。而他照著那句
/// 話去放寬 `--apps` / `--allow` 是**沒有用的**，那不是範圍的問題。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefusalBucket {
    /// 他被問了，他說不要。
    Declined,
    /// 拔手開關。
    Pulled,
    /// 跨三層的全停開關；解除指令和拔手不同。
    MasterStopped,
    /// 票的五維不涵蓋這一步。放寬 `--apps` / `--allow` / `--minutes` 有用。
    OutsideGrant,
    /// 她還沒問過他那個網址問題。**一個動作就全部解決**（回答它），所以它
    /// 不可以跟下面那一格併在一起——那一格的下一步是「你自己看一眼再按」，
    /// 對這一格來說是一句沒有用的話。
    UrlPolicyNotAnswered,
    /// 這一步要開的網址過不了他自己選的那道規則（#42）。放寬 grant 沒有用，
    /// 當場按或去修擷取才有用——所以它不可以和 `OutsideGrant` 合併。
    UrlOriginUnknown,
    /// 放寬 grant 沒有用；要做只能由人在終端機看過後當場按。
    ///
    /// 這一格裝「目標 fact 上記了畫面編號、但兩個 pass 沒有都指過它」
    /// （[`TargetFrameGap::CitedByOnlyOnePass`] 和 [`TargetFrameGap::FrameNotCited`]）。
    /// 問的是 fact 列上的 `frame_id`，沒有再去 `frames` 確認那一列還在。
    TargetNotOnACitedScreen,
    /// 根本沒有畫面可以核對。視窗標題／剪貼簿照設計就沒有 `frame_id`，
    /// 矛盾列（畫面文字沒記編號）也落這裡——收尾句不准把這一格講成「照設計」。
    TargetHasNoFrameToCheck,
    /// 這一格有兩種輸入，都會讓 `allowed_next_step_fact.zip(expected_target)`
    /// 變成 `None`：
    ///
    /// 1. 這筆承諾沒有記 `allowed_next_step_fact`。寫入端到得了：
    ///    `migrate_014` 加欄沒有 backfill，而 `allowed_next_step` 在原始
    ///    `CREATE TABLE` 就有——舊版執行檔寫下的列升上來都是 step 有值、
    ///    fact 是 NULL。整合測試
    ///    `schema_13_commitment_is_refused_with_missing_target_provenance`
    ///    走真的 CLI 演過這條路。
    /// 2. 這個動作根本沒有可比對的目標字串（[`ActionSnapshot::FocusWindow`]），
    ///    **即使** fact 有值。目前找不到寫入端（`resolve_allowed_next_step`
    ///    只吐 `open_url` / `open_file`；`ops.rs` 那個寫得出任意字串的建構子
    ///    在 `#[cfg(test)]` 裡）。這一格是 fail-closed 的防禦。
    ///
    /// 沒有記、和查出來是某一格，是兩件事。收尾句要對兩種都成立，
    /// 不准把這一格講成缺畫面。
    NoTargetRecorded,
    /// 那筆目標已經不在了（忘掉了、過了保留期，或那一列換成別的內容）。
    TargetNoLongerThere,
    /// 這筆承諾記在加「兩個 pass 都要指過畫面」這道檢查之前，問不出來。
    ///
    /// 下一步**不是**回終端機自己按——那是上面那一格的。這一格是「這筆太舊」。
    RecordedBeforeThisCheck,
    /// 這一趟缺當場按。改成不加 `--unattended` 重跑有用。
    NeedsALivePressThisRun,
    /// 這一類永遠不繼承任務授權；這一趟已經按過，再按也不會過。
    NeverInheritsTaskGrant,
    /// **警報**：手上那張核准票是對另一步簽的。放寬範圍沒有用。
    ShownStepMismatch,
    /// 走錯了路或權限級數不對——正常使用碰不到，碰到就是這支程式的錯。
    WrongPath,
    /// 動作目標本身不在可安全交給 OS 的白名單。換目標才有用；放寬 grant 沒用。
    TargetRejectedBeforeOs,
}

impl RefusalReason {
    /// **這裡沒有 `_`。** 多一種拒絕理由就編不過，因為「它該算進哪一格」
    /// 是一個每次都要重新回答的問題——留一個 `_` 的話，新的那一種會安靜地
    /// 掉進當時剛好排在最後的那一格（見 `never_inherited_class` 同樣的寫法）。
    pub const fn bucket(&self) -> RefusalBucket {
        match self {
            Self::UserDeclinedThisStep => RefusalBucket::Declined,
            Self::HandsPulled { .. } => RefusalBucket::Pulled,
            Self::MasterStopped { .. } => RefusalBucket::MasterStopped,
            Self::NotCoveredByGrant { .. } => RefusalBucket::OutsideGrant,
            Self::TargetRejectedBeforeOs { .. } => RefusalBucket::TargetRejectedBeforeOs,
            Self::UnattendedTargetHasNoCitedFrame { why } => match why {
                TargetFrameGap::RecordedBeforeAgreedEvidence => {
                    RefusalBucket::RecordedBeforeThisCheck
                }
                TargetFrameGap::FrameNotCited | TargetFrameGap::CitedByOnlyOnePass => {
                    RefusalBucket::TargetNotOnACitedScreen
                }
                TargetFrameGap::FrameNotRecorded => RefusalBucket::TargetHasNoFrameToCheck,
                TargetFrameGap::NoTargetRecorded => RefusalBucket::NoTargetRecorded,
                TargetFrameGap::Forgotten | TargetFrameGap::RowReplaced => {
                    RefusalBucket::TargetNoLongerThere
                }
            },
            Self::UnattendedUrlOriginUnknown { why } => match why {
                UrlOriginGap::NotAskedYet => RefusalBucket::UrlPolicyNotAnswered,
                UrlOriginGap::YouSaidPressItYourself
                | UrlOriginGap::NotInHerRecord
                | UrlOriginGap::NoTrustedRecordedUrls
                | UrlOriginGap::NotAReadableSite
                | UrlOriginGap::PathNotInHerRecord
                | UrlOriginGap::DestinationNotTheRecordedOne
                | UrlOriginGap::TargetOnlyInScreenText
                | UrlOriginGap::TargetAddressUnmeasured
                | UrlOriginGap::TargetSourceUntrusted => RefusalBucket::UrlOriginUnknown,
            },
            Self::NeverInherited { .. } => RefusalBucket::NeverInheritsTaskGrant,
            Self::NeedsLivePress { .. } => RefusalBucket::NeedsALivePressThisRun,
            Self::ApprovalWasForAnotherStep { .. } => RefusalBucket::ShownStepMismatch,
            Self::ObserveHasNoHands | Self::SemiActionNeedsGrantAndStepApproval => {
                RefusalBucket::WrongPath
            }
        }
    }

    /// 非 `UnattendedTargetHasNoCitedFrame` 的種數 + [`TargetFrameGap::COUNT`]。
    /// 測試把「每種各餵一次」綁在這個數字和 [`Self::index`] 上。
    pub const KIND_COUNT: usize = 10 + TargetFrameGap::COUNT + UrlOriginGap::COUNT;

    /// 0..KIND_COUNT-1。match 沒有 `_`：漏一種編不過。
    /// `UnattendedTargetHasNoCitedFrame` 占 7..7+COUNT-1，所以加一種
    /// `TargetFrameGap` 會把後面兩個編號往後推。
    pub const fn index(&self) -> usize {
        match self {
            Self::UserDeclinedThisStep => 0,
            Self::ObserveHasNoHands => 1,
            Self::SemiActionNeedsGrantAndStepApproval => 2,
            Self::NeverInherited { .. } => 3,
            Self::NeedsLivePress { .. } => 4,
            Self::NotCoveredByGrant { .. } => 5,
            Self::TargetRejectedBeforeOs { .. } => 6,
            Self::UnattendedTargetHasNoCitedFrame { why } => 7 + why.index(),
            Self::ApprovalWasForAnotherStep { .. } => 7 + TargetFrameGap::COUNT,
            Self::HandsPulled { .. } => 8 + TargetFrameGap::COUNT,
            Self::UnattendedUrlOriginUnknown { why } => 9 + TargetFrameGap::COUNT + why.index(),
            Self::MasterStopped { .. } => 9 + TargetFrameGap::COUNT + UrlOriginGap::COUNT,
        }
    }

    pub fn message(&self) -> String {
        self.message_with_commands("sister hands resume", None)
    }

    /// 呼叫端把這一次資料目錄的 resume 指令交進來；這個 crate 不猜預設目錄。
    pub fn message_with_hands_resume(&self, resume: &str) -> String {
        self.message_with_commands(resume, None)
    }

    /// 兩條解除指令都由最外層依這次使用的 data dir 組好；hands 不猜路徑。
    pub fn message_with_commands(&self, resume: &str, master_stop_command: Option<&str>) -> String {
        match self {
            Self::UserDeclinedThisStep => "你說不要，所以這一步沒有做。".to_string(),
            Self::ObserveHasNoHands => {
                "現在是 observe 級，她沒有手；要她動手得先把權限升到 suggest。".to_string()
            }
            Self::NeverInherited { class } => format!(
                "「{}」不隨任務授權繼承，每一次都要單獨核准——這一步沒有做。",
                class.name()
            ),
            Self::NeedsLivePress { class } => format!(
                "「{}」這一類不能靠票自己跑，要他當場按——這一步沒有做。",
                class.name()
            ),
            Self::SemiActionNeedsGrantAndStepApproval => {
                "semi-action 需要結構化 grant 和顯示的那一步核准；不可走 suggest 隘口。".to_string()
            }
            Self::NotCoveredByGrant { rejection } => rejection.message().to_string(),
            Self::TargetRejectedBeforeOs { why } => {
                format!("目標在交給作業系統前被擋下來：{why}")
            }
            Self::UnattendedTargetHasNoCitedFrame { why } => {
                why.unattended_message(None, None, None)
            }
            Self::UnattendedUrlOriginUnknown { why } => {
                // 這裡不帶 host：和上面那一行同一個理由，id 與 host 由 `ops.rs`
                // 在它拿得到的地方接進去。同一支方法，兩句話不會互相打架。
                // action log 沒有保存當時的 `--config`；硬塞預設指令會把用自訂
                // 設定檔的人帶去改錯檔案。即時輸出拿得到路徑，回放只講真話。
                why.unattended_message(None, None)
            }
            Self::ApprovalWasForAnotherStep { mismatch } => mismatch.message(),
            Self::HandsPulled { since_ms } => match since_ms {
                Some(since_ms) => format!(
                    "手從 {} 起被拔掉了，所以這一步沒有交給作業系統。要接回去請跑 `{resume}`。",
                    replay_copy::at(*since_ms),
                ),
                None => {
                    format!("手被拔掉了，所以這一步沒有交給作業系統。要接回去請跑 `{resume}`。")
                }
            },
            Self::MasterStopped { since_ms } => match since_ms {
                Some(since_ms) => format!(
                    "從 {} 起三層都已全停，所以這一步沒有交給作業系統。{}",
                    replay_copy::at(*since_ms),
                    master_stop_command
                        .map(|command| format!("要恢復請跑 `{command}`。"))
                        .unwrap_or_else(|| "要恢復，請從啟用這份資料目錄的介面解除全停。".into()),
                ),
                None => {
                    format!(
                        "全停閘門已拒絕新工作；可能仍在排乾，或協定狀態讀不到，所以這一步沒有交給作業系統。{}",
                        master_stop_command
                            .map(|command| format!("要恢復請跑 `{command}`。"))
                            .unwrap_or_else(
                                || "要恢復，請從啟用這份資料目錄的介面解除全停。".into()
                            )
                    )
                }
            },
        }
    }
}

/// 一次 [`execute_with`] 的結局。**三種，不是兩種。**
///
/// 「她不肯做」和「她做了但失敗了」在 action log 上長得一樣的那一天，
/// 回放的人會把一次被擋下來的付款讀成一次失敗的付款。前者作業系統
/// 從頭到尾沒有被碰過，後者碰過了而且不知道碰到哪一步。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Refused { reason: RefusalReason },
    Failed { error: String },
    Done { detail: String },
}

/// `Executor` 回來的錯誤也必須說清楚 OS 有沒有被碰過。
///
/// 這個型別特別守平台實作裡的第二道 kill switch / target-policy 檢查：它們可能
/// 在公開隘口檢查後才攔住請求。若只回一串 `Err(String)`，呼叫端只能把「攔住」
/// 誤記成「交出去了但失敗」。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExecutorError {
    RefusedBeforeOs { reason: RefusalReason },
    PlatformFailed { error: String },
}

impl ExecutorError {
    pub fn refused(reason: RefusalReason) -> Self {
        Self::RefusedBeforeOs { reason }
    }

    pub fn platform(error: impl Into<String>) -> Self {
        Self::PlatformFailed {
            error: error.into(),
        }
    }
}

/// 按下去之後，畫面上回給他的那一句話。
///
/// **住在這裡而不是字母人裡面**，理由和 [`crate::replay_copy`]、
/// [`crate::target_policy`]、[`crate::platform`] 一樣：CLI 與 desktop 要讀
/// 同一句，而且 root workspace 的 Linux CI 也要執行得到。alpha.100 起 Windows CI
/// 另跑 desktop unit tests，但共用規則仍不該因此分成兩份。
/// 這一段是 [`Outcome`] 那三格「不准串話」的唯一出口，而那正是需要被守住的東西。
pub fn outcome_message(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Refused { reason } => format!("她沒有動手：{}", reason.message()),
        Outcome::Failed { error } => format!("她動手了，但執行失敗：{error}"),
        Outcome::Done { detail } => format!("動作完成：{detail}"),
    }
}

/// 平台呼叫端提供實作者；測試只放 fake，不會真的開瀏覽器或視窗。
pub trait Executor {
    fn execute(&mut self, suggestion: &Suggestion) -> std::result::Result<String, ExecutorError>;

    /// 手還在不在。
    ///
    /// 沒有預設實作是刻意的：每一個 executor 都必須明講自己有沒有接開關。
    fn hands_attached(&self) -> Attached;
}

/// 已通過權限／核准與拔手檢查後的最後一道共用執行邊界。
pub(crate) fn execute_checked(executor: &mut impl Executor, suggestion: &Suggestion) -> Outcome {
    if let Err(why) = target_policy::validate_suggestion(suggestion) {
        return Outcome::Refused {
            reason: RefusalReason::TargetRejectedBeforeOs { why },
        };
    }
    match executor.execute(suggestion) {
        Ok(detail) => Outcome::Done { detail },
        Err(ExecutorError::RefusedBeforeOs { reason }) => Outcome::Refused { reason },
        Err(ExecutorError::PlatformFailed { error }) => Outcome::Failed { error },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attached {
    Yes,
    /// `since_ms` 是拔的時間；`None` 代表開關在但時戳讀不出來。
    No {
        since_ms: Option<i64>,
    },
    /// `master.stop` 在；解除它不能用 hands resume。
    /// `since_ms: None` 也可能是 Stopping／Uncertain，不能據此宣稱三層已排乾。
    MasterStopped {
        since_ms: Option<i64>,
    },
}

/// **suggest 那條路**的唯一隘口：字母人上那顆按鈕按下去，走這裡。
///
/// **這不是全部執行請求的唯一隘口。** semi-action 有它自己那一個
/// ([`semi_action::execute_approved_step`])，而底下 [`Level::SemiAction`] 那一臂
/// 就是在講這件事——那條路要一張結構化的 grant 和逐步核准，混進這裡等於用
/// 一顆按鈕換掉整張授權書。alpha.69 寫下這段註解的時候 semi-action 還沒有
/// 呼叫端，「唯一」讀起來是真的；alpha.70 的 `sister do` 一接上去它就變成假話，
/// 而註解裡的假話正是這個 repo 最常見的那一種——每一行都是真的，湊起來在說謊。
///
/// [`Level`] 和 [`never_inherited_class`] 都在這裡被讀——不然它們就只是兩個
/// 寫出來沒有人看的型別，而這個 repo 有一整排那種東西的墓碑
/// （`system_events`、`secret_suspected`，都當過「寫進去然後沒人讀」的欄位
/// 好幾個月：不會報錯、測試全綠、文件照樣承諾使用者查得到）。
pub fn execute_with(
    level: Level,
    executor: &mut impl Executor,
    suggestion: &Suggestion,
) -> Outcome {
    match level {
        Level::Observe => {
            return Outcome::Refused {
                reason: RefusalReason::ObserveHasNoHands,
            };
        }
        Level::Suggest => {}
        Level::SemiAction => {
            return Outcome::Refused {
                reason: RefusalReason::SemiActionNeedsGrantAndStepApproval,
            };
        }
    }
    // `Suggestion` 的隱藏票有兩種來源。這個舊入口只具備「人按了」所需的
    // 檢查；standing grant 還要 grant、step approval、期限與 URL policy，必須走
    // `execute_approved_step`。只檢查「裡面有票」會讓 grant 借這條路逃掉。
    if suggestion.approved_by() != ApprovedBy::Press {
        return Outcome::Refused {
            reason: RefusalReason::SemiActionNeedsGrantAndStepApproval,
        };
    }
    // 今天走不到：`suggest` 的三種動作都不在那五類裡。留著是因為下一個人
    // 加第四種動作時，`never_inherited_class` 會**編譯錯誤**逼他回答，
    // 而他答「是」的那一刻，這裡就自動擋下來了——不必他記得加一道檢查。
    if let Some(class) = never_inherited_class(suggestion) {
        return Outcome::Refused {
            reason: RefusalReason::NeverInherited { class },
        };
    }
    match executor.hands_attached() {
        Attached::Yes => {}
        Attached::No { since_ms } => {
            return Outcome::Refused {
                reason: RefusalReason::HandsPulled { since_ms },
            };
        }
        Attached::MasterStopped { since_ms } => {
            return Outcome::Refused {
                reason: RefusalReason::MasterStopped { since_ms },
            };
        }
    }
    execute_checked(executor, suggestion)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ExecutionResult {
    Succeeded { detail: String },
    Failed { error: String },
}

/// 每列都重複完整 action 與時間，因此可脫離前一列單獨解讀（SPEC §9.3）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum ActionEvent {
    /// 一輪的開頭：**這一輪是在哪一張授權書底下發生的**。
    ///
    /// 少了這一列，紀錄上只剩「她做了什麼」——他授權過什麼是唯一沒有被記下來
    /// 的那一半。同一串步驟在一張「只准 chrome、五分鐘、一步」和一張「什麼都
    /// 准、一整天、一百步」底下發生，翻回去看是一模一樣的。
    ///
    /// 它同時是**一輪的界線**。在這之前，兩次 `sister do` 的步驟在檔案裡直接
    /// 接在一起，沒有任何東西說得出「這一步和上一步不是同一輪的事」。
    Granted {
        at_ms: i64,
        grant: semi_action::Grant,
        /// `None` 只代表舊版這一列沒有記；新版每一輪都寫。
        #[serde(default)]
        run_id: Option<String>,
        /// 由完整五維 grant 算出的 SHA-256；不是 permit，也不能拿來執行。
        #[serde(default)]
        grant_id: Option<String>,
    },
    Proposed {
        at_ms: i64,
        action: ActionSnapshot,
    },
    Approved {
        at_ms: i64,
        action: ActionSnapshot,
        /// `None` 只代表舊版本沒有記批准來源，不代表沒有人按。
        #[serde(default)]
        by: Option<ApprovedBy>,
    },
    /// 交給作業系統了。成功或失敗在 `result` 裡。
    Executed {
        at_ms: i64,
        action: ActionSnapshot,
        result: ExecutionResult,
    },
    /// **沒有**交給作業系統。不是 `Executed` 的一種——它連試都沒試。
    Refused {
        at_ms: i64,
        action: ActionSnapshot,
        reason: RefusalReason,
    },
    /// 一步做完後查到的畫面狀態；`None` 只代表舊版根本沒有查。
    StepFinished {
        at_ms: i64,
        step_number: u32,
        action: ActionSnapshot,
        evidence: Option<semi_action::StepEvidence>,
    },
    /// 硬中止不回滾先前步驟，並記錄停在哪與誰喊停。
    Aborted {
        at_ms: i64,
        after_completed_steps: u32,
        by: semi_action::AbortActor,
    },
    Concluded {
        at_ms: i64,
        conclusion: semi_action::RunConclusionRecord,
    },
    /// 她提議接手：端到他面前的那張授權書，以及這次她不接的那幾件。
    ///
    /// 這一列寫在他回答**之前**。行程在等回答的時候被殺掉，紀錄上仍然留得下
    /// 「她提過什麼」；少了它，重開之後只剩一列回答，而沒人說得出他答應的是什麼。
    HandoffOffered {
        at_ms: i64,
        handoff_id: String,
        grant: semi_action::Grant,
        #[serde(default)]
        left_out: Vec<handoff::LeftOut>,
    },
    /// 他對那次提議的回答。說好的話，緊接著是同一個 `run_id` 的 `Granted`。
    HandoffAnswered {
        at_ms: i64,
        handoff_id: String,
        answer: handoff::HandoffAnswer,
    },
}

/// 產生一輪 action audit 的關聯 ID。這不是 secret 或授權票；唯一目的只是讓同一
/// 個 JSONL 裡的開始、步驟和摘要可以對回同一輪。PID、時刻與行程內 nonce 一起
/// hash，避免同毫秒開兩輪長成同一個 ID。
pub fn new_audit_run_id(started_at_ms: i64, grant_id: &str) -> String {
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NONCE: AtomicU64 = AtomicU64::new(0);
    let nonce = NONCE.fetch_add(1, Ordering::Relaxed);
    let mut hasher = Sha256::new();
    hasher.update(b"AI-Sister takeover audit run v1\0");
    hasher.update(started_at_ms.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(nonce.to_le_bytes());
    hasher.update(grant_id.as_bytes());
    let digest = hasher.finalize();
    let mut out = String::with_capacity(32 + "run-sha256:".len());
    out.push_str("run-sha256:");
    for byte in &digest[..16] {
        use std::fmt::Write as _;
        write!(&mut out, "{byte:02x}").expect("writing to String cannot fail");
    }
    out
}

impl ActionEvent {
    /// 這一列發生在什麼時候。
    ///
    /// **沒有 `_` 萬用臂，而且不要替它加一個。** 這支是 [`ActionLog::forget_range`]
    /// 判斷「這列在不在他要忘掉的範圍裡」唯一的依據；一個新的事件種類如果沒有
    /// 在這裡被回答，正確的結果是編譯錯誤，不是安靜地回一個 0——那個 0 會讓那
    /// 一列永遠落在每一個範圍之外，於是它記的那串網址永遠忘不掉。
    pub fn at_ms(&self) -> i64 {
        match self {
            Self::Granted { at_ms, .. }
            | Self::Proposed { at_ms, .. }
            | Self::Approved { at_ms, .. }
            | Self::Executed { at_ms, .. }
            | Self::Refused { at_ms, .. }
            | Self::StepFinished { at_ms, .. }
            | Self::Aborted { at_ms, .. }
            | Self::Concluded { at_ms, .. }
            | Self::HandoffOffered { at_ms, .. }
            | Self::HandoffAnswered { at_ms, .. } => *at_ms,
        }
    }
}

/// 一列讀不懂的 log。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnreadableLine {
    /// 1-indexed，跟人看檔案時的行號一樣。
    pub line_no: usize,
    pub why: String,
}

/// 回放的結果。
///
/// **讀不懂的那幾列不會讓讀得懂的那幾列一起消失。** 一支 audit trail 如果
/// 中間一列壞掉就整份回 `Err`，那使用者問「她到底做了什麼」的時候會得到
/// 「不知道」，而其實有九列好好地躺在那裡。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Replay {
    pub events: Vec<ActionEvent>,
    /// 空的代表**每一列都讀得懂**，不是代表沒事發生。
    pub unreadable: Vec<UnreadableLine>,
}

pub struct ActionLog {
    path: PathBuf,
}

impl ActionLog {
    pub fn in_data_dir(data_dir: &Path) -> Self {
        Self::open(data_dir.join("action-log.jsonl"))
    }

    pub fn open(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn append(&self, event: &ActionEvent) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("建立 action log 目錄失敗：{}", parent.display()))?;
        }
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .with_context(|| format!("開啟 action log 失敗：{}", self.path.display()))?;
        serde_json::to_writer(&mut file, event).context("序列化 action log 失敗")?;
        file.write_all(b"\n").context("寫入 action log 失敗")?;
        file.sync_data().context("同步 action log 失敗")?;
        Ok(())
    }

    /// 讀回自己寫的那個檔案。
    ///
    /// 不收 path 參數：檔名只有 [`Self::in_data_dir`] 那一處寫死，讓每個
    /// 呼叫端各自再拼一次 `"action-log.jsonl"` 就是等著哪天兩邊拼得不一樣。
    pub fn replay(&self) -> Result<Replay> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            // 檔案還沒生出來 = 一次動作都沒有提出過。這是空的，不是壞的。
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Replay::default()),
            Err(e) => {
                return Err(anyhow::Error::from(e))
                    .with_context(|| format!("開啟 action log 失敗：{}", self.path.display()));
            }
        };
        let mut out = Replay::default();
        for (index, line) in BufReader::new(file).lines().enumerate() {
            let line_no = index + 1;
            let line = match line {
                Ok(line) => line,
                Err(e) => {
                    out.unreadable.push(UnreadableLine {
                        line_no,
                        why: e.to_string(),
                    });
                    continue;
                }
            };
            match serde_json::from_str(&line) {
                Ok(event) => out.events.push(event),
                Err(e) => out.unreadable.push(UnreadableLine {
                    line_no,
                    why: e.to_string(),
                }),
            }
        }
        Ok(out)
    }

    /// 他按下「忘掉這一段」之後，這個檔案裡那一段的字也要不見。
    ///
    /// **這裡刪的是字本身，不是蓋一個旗標。** 這個 repo 有過「留著字的墓碑」
    /// 的前例：軟刪除把列標成已刪、內容原封不動留在磁碟上，而畫面上寫「已忘掉」。
    /// action log 是純文字 JSONL，裡面有完整的網址和檔案路徑——`sister.db` 那
    /// 一半清乾淨了而這個檔案沒有，等於那句「忘掉了」只對一半的磁碟成立。
    ///
    /// 範圍和 `Db::forget` 同一個慣例：`[from_ms, to_ms)`，左閉右開。
    ///
    /// **讀不懂的列一律刪掉。** 它問不出時間，所以沒有辦法判斷在不在範圍內；
    /// 而兩種錯法不對等——留著它可能留下他剛剛要求忘掉的那串網址（而且畫面上
    /// 讀不出來，沒有人會發現），刪掉它失去的是一列本來就顯示不出內容的字。
    /// 這跟排除規則「一律偏向多擋」是同一個取捨。刪了幾列會分開回報，因為
    /// 「忘掉了 3 列」和「忘掉了 3 列外加 1 列讀不懂的」不是同一句話。
    /// 那段時間裡她動過幾次手——**不刪任何東西**。
    ///
    /// 給「你確定要忘掉嗎」那一頁用。兩格和 [`ForgetReport`] 同名，讓預覽與
    /// 真正刪除報的是同一組數字；這一支不會改寫檔案。
    pub fn count_in_range(&self, from_ms: i64, to_ms: i64) -> Result<ForgetPreview> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ForgetPreview::default());
            }
            Err(e) => {
                return Err(anyhow::Error::from(e))
                    .with_context(|| format!("開啟 action log 失敗：{}", self.path.display()));
            }
        };
        let mut report = ForgetPreview::default();
        for line in BufReader::new(file).lines() {
            let line =
                line.with_context(|| format!("讀 action log 失敗：{}", self.path.display()))?;
            match LineVerdict::of(&line, from_ms, to_ms) {
                LineVerdict::InRange => report.removed_in_range += 1,
                LineVerdict::Unreadable => report.removed_unreadable += 1,
                LineVerdict::Outside => {}
            }
        }
        Ok(report)
    }

    /// **留下來的那幾列一個位元組都不會變。** 這裡不走 [`Self::replay`]——那支
    /// 回的是解析過的 [`ActionEvent`]，把它們重新序列化寫回去，等於用「這一版
    /// 認得的欄位」去重寫每一列。`ActionEvent` 沒有 `deny_unknown_fields`，所以
    /// 一列由新版寫下、帶著這一版還不認得的欄位的紀錄，會在存檔的那一刻安靜地
    /// 掉一半——而他要求刪掉的是**另一段時間**。忘掉星期二不可以順手改寫星期一。
    /// 所以留下來的列照原字串搬過去，只有時間拿去比對。
    pub fn forget_range(&self, from_ms: i64, to_ms: i64) -> Result<ForgetReport> {
        let file = match File::open(&self.path) {
            Ok(file) => file,
            // 檔案還沒生出來 = 一次動作都沒有提出過。回一份全 0 的報告，而且
            // 不要憑空把檔案生出來。
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(ForgetReport::default());
            }
            Err(e) => {
                return Err(anyhow::Error::from(e))
                    .with_context(|| format!("開啟 action log 失敗：{}", self.path.display()));
            }
        };
        let mut report = ForgetReport::default();
        let mut kept: Vec<String> = Vec::new();
        for line in BufReader::new(file).lines() {
            let line =
                line.with_context(|| format!("讀 action log 失敗：{}", self.path.display()))?;
            match LineVerdict::of(&line, from_ms, to_ms) {
                LineVerdict::InRange => report.removed_in_range += 1,
                LineVerdict::Outside => kept.push(line),
                LineVerdict::Unreadable => report.removed_unreadable += 1,
            }
        }
        report.kept = kept.len() as u64;
        if report.removed_in_range == 0 && report.removed_unreadable == 0 {
            // 沒有東西要刪就不要重寫檔案——重寫一次就是多一次「寫到一半斷電」
            // 的機會，而這一趟本來什麼都不必做。
            return Ok(report);
        }
        // 先寫暫存檔再 rename。原地截斷再寫的話，中途斷電會留下一個被砍掉一半
        // 的 log；rename 在同一個檔案系統上是原子的，要嘛全新的、要嘛全舊的。
        let tmp = self.path.with_extension("jsonl.forgetting");
        {
            let mut file = File::create(&tmp)
                .with_context(|| format!("建立暫存 action log 失敗：{}", tmp.display()))?;
            for line in &kept {
                file.write_all(line.as_bytes())
                    .and_then(|()| file.write_all(b"\n"))
                    .context("寫入 action log 失敗")?;
            }
            file.sync_data().context("同步 action log 失敗")?;
        }
        std::fs::rename(&tmp, &self.path)
            .with_context(|| format!("換掉 action log 失敗：{}", self.path.display()))?;
        Ok(report)
    }
}

/// 一列相對於「要忘掉的那段時間」是什麼身分。
///
/// **這是唯一一份判斷。** [`ActionLog::forget_range`] 和
/// [`ActionLog::count_in_range`] 必須對同一列給同一個答案——預覽答應一個數字、
/// 按下去刪掉另一個數字，是這個 repo 一路在修的那件事。兩支各寫一次
/// `serde_json::from_str` 加一次範圍比對，就是等著哪天兩邊的邊界寫得不一樣。
enum LineVerdict {
    /// 解得開，而且時間落在 `[from_ms, to_ms)` 裡。
    InRange,
    /// 解得開，時間在範圍外。**原字不動留下來。**
    Outside,
    /// 解不開 ⇒ 問不出時間 ⇒ 證明不了自己在範圍外。
    Unreadable,
}

impl LineVerdict {
    fn of(line: &str, from_ms: i64, to_ms: i64) -> Self {
        // `lines()` 不會把檔尾單獨一個 `\n` 當成空白列；只有檔案裡真的多出
        // 一列空白才會走到這裡。它和其他解不開的列一樣問不出時間，一律刪掉。
        match serde_json::from_str::<ActionEvent>(line) {
            Ok(event) if (from_ms..to_ms).contains(&event.at_ms()) => Self::InRange,
            Ok(_) => Self::Outside,
            Err(_) => Self::Unreadable,
        }
    }
}

/// 從 action log 拿掉了幾列。
///
/// 三個數字分開放，不折成一個總數：「忘掉了 3 列」和「忘掉了 3 列、外加 1 列
/// 讀不懂的也一起刪了」是兩句不同的話，而合成一個 `4` 之後沒有人講得回來。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ForgetReport {
    /// 時間落在範圍裡，被刪掉的列數。
    pub removed_in_range: u64,
    /// 解不開、問不出時間，因此一併刪掉的列數。
    pub removed_unreadable: u64,
    /// 留下來的列數。
    pub kept: u64,
}

/// 預覽會被 action log 刪掉的兩種列；欄位刻意和 [`ForgetReport`] 對齊。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ForgetPreview {
    /// 時間落在範圍裡，真的刪除時會被拿掉的列數。
    pub removed_in_range: u64,
    /// 解不開、問不出時間，真的刪除時會一併拿掉的列數。
    pub removed_unreadable: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 每一種拒絕該算進收尾那一行的哪一格，**由這裡獨立回答一次**。
    ///
    /// 底下 `expected_bucket` 那個 match 跟 [`RefusalReason::bucket`] 一樣沒有
    /// `_`。所以新增一種拒絕理由的時候兩邊都會編不過——你會被逼著在這裡重新
    /// 答一次，而不是讓測試跟著實作的答案跑（那樣它證得出來的只有「實作等於
    /// 實作」）。
    ///
    /// 分格分錯的代價不是排版難看：`ApprovalWasForAnotherStep` 是 SPEC §9.7
    /// 那道「螢幕上給他看的，和要交給作業系統的，不是同一步」的警報。它要是
    /// 掉進 `OutsideGrant`，畫面會叫他去放寬 `--apps` / `--allow`，而那一步
    /// 不但沒用，還剛好會去拆掉唯一擋住它的那道門。
    #[test]
    fn each_refusal_lands_in_the_bucket_whose_next_step_actually_helps() {
        const fn expected_bucket(reason: &RefusalReason) -> RefusalBucket {
            match reason {
                RefusalReason::UserDeclinedThisStep => RefusalBucket::Declined,
                RefusalReason::ObserveHasNoHands => RefusalBucket::WrongPath,
                RefusalReason::SemiActionNeedsGrantAndStepApproval => RefusalBucket::WrongPath,
                RefusalReason::NeverInherited { .. } => RefusalBucket::NeverInheritsTaskGrant,
                RefusalReason::NeedsLivePress { .. } => RefusalBucket::NeedsALivePressThisRun,
                RefusalReason::NotCoveredByGrant { .. } => RefusalBucket::OutsideGrant,
                RefusalReason::TargetRejectedBeforeOs { .. } => {
                    RefusalBucket::TargetRejectedBeforeOs
                }
                RefusalReason::UnattendedTargetHasNoCitedFrame { why } => match why {
                    TargetFrameGap::RecordedBeforeAgreedEvidence => {
                        RefusalBucket::RecordedBeforeThisCheck
                    }
                    TargetFrameGap::FrameNotCited | TargetFrameGap::CitedByOnlyOnePass => {
                        RefusalBucket::TargetNotOnACitedScreen
                    }
                    TargetFrameGap::FrameNotRecorded => RefusalBucket::TargetHasNoFrameToCheck,
                    TargetFrameGap::NoTargetRecorded => RefusalBucket::NoTargetRecorded,
                    TargetFrameGap::Forgotten | TargetFrameGap::RowReplaced => {
                        RefusalBucket::TargetNoLongerThere
                    }
                },
                RefusalReason::ApprovalWasForAnotherStep { .. } => RefusalBucket::ShownStepMismatch,
                RefusalReason::HandsPulled { .. } => RefusalBucket::Pulled,
                RefusalReason::MasterStopped { .. } => RefusalBucket::MasterStopped,
                // 分兩格的理由是「下一步」：沒問過的話要先回答；其他四種要他
                // 一步一步自己看，回答設定救不了它們。「一律當場按」也不會讓
                // 無人值守網址放行，所以不能宣稱回答一次就全部解決。
                RefusalReason::UnattendedUrlOriginUnknown { why } => match why {
                    UrlOriginGap::NotAskedYet => RefusalBucket::UrlPolicyNotAnswered,
                    UrlOriginGap::YouSaidPressItYourself
                    | UrlOriginGap::NotInHerRecord
                    | UrlOriginGap::NoTrustedRecordedUrls
                    | UrlOriginGap::NotAReadableSite
                    | UrlOriginGap::PathNotInHerRecord
                    | UrlOriginGap::DestinationNotTheRecordedOne
                    | UrlOriginGap::TargetOnlyInScreenText
                    | UrlOriginGap::TargetAddressUnmeasured
                    | UrlOriginGap::TargetSourceUntrusted => RefusalBucket::UrlOriginUnknown,
                },
            }
        }

        let mut every_reason = vec![
            RefusalReason::UserDeclinedThisStep,
            RefusalReason::ObserveHasNoHands,
            RefusalReason::SemiActionNeedsGrantAndStepApproval,
            RefusalReason::NeverInherited {
                class: NeverInherited::Pay,
            },
            RefusalReason::NeedsLivePress {
                class: NeverInherited::Pay,
            },
            RefusalReason::NotCoveredByGrant {
                rejection: semi_action::GrantRejection::Apps,
            },
            RefusalReason::TargetRejectedBeforeOs {
                why: "不會開啟：測試目標".into(),
            },
        ];
        for why in TargetFrameGap::ALL {
            every_reason.push(RefusalReason::UnattendedTargetHasNoCitedFrame { why });
        }
        every_reason.push(RefusalReason::ApprovalWasForAnotherStep {
            mismatch: semi_action::ApprovalMismatch::between(
                ActionSnapshot::OpenUrl {
                    url: "https://screen".into(),
                },
                ActionSnapshot::OpenUrl {
                    url: "https://handed-to-the-os".into(),
                },
            ),
        });
        every_reason.push(RefusalReason::HandsPulled { since_ms: Some(1) });
        for why in UrlOriginGap::ALL {
            every_reason.push(RefusalReason::UnattendedUrlOriginUnknown { why });
        }
        every_reason.push(RefusalReason::MasterStopped { since_ms: Some(1) });
        let mut seen = [false; RefusalReason::KIND_COUNT];
        for reason in &every_reason {
            let i = reason.index();
            assert!(
                i < RefusalReason::KIND_COUNT,
                "{reason:?} 編號越界：{i} COUNT={}",
                RefusalReason::KIND_COUNT
            );
            assert!(!seen[i], "{reason:?} 編號重複：{i}");
            seen[i] = true;
            assert_eq!(
                reason.bucket(),
                expected_bucket(reason),
                "{reason:?} 被算進了另一格；那一格教他做的下一步對這一種沒有用"
            );
        }
        for (i, hit) in seen.iter().enumerate() {
            assert!(hit, "編號 {i} 沒被打到（漏了一種沒餵進 Tally / bucket）");
        }
        assert_eq!(
            every_reason.len(),
            RefusalReason::KIND_COUNT,
            "筆數必須等於編號個數"
        );
    }

    /// 每種不開網址的理由各一句不同的話。合併任何兩種，這一條要紅。
    ///
    /// 最要緊的是 `NotAskedYet` 和 `YouSaidPressItYourself`：一個是「我還沒問」，
    /// 一個是「你說了不要」。它們印成同一句的那天，一個從來沒被問過的人會以為
    /// 這是他自己選的——這個設定就自己犯了它要修的那顆「兩種 0」。
    /// 同站不同路徑也不可以講成「這個站找不到」。
    #[test]
    fn each_url_origin_gap_has_its_own_refusal_message() {
        let msgs: Vec<String> = UrlOriginGap::ALL
            .iter()
            .map(|why| RefusalReason::UnattendedUrlOriginUnknown { why: *why }.message())
            .collect();
        assert_eq!(
            msgs.len(),
            UrlOriginGap::COUNT,
            "UrlOriginGap::ALL 沒有餵到每種"
        );
        for (i, a) in msgs.iter().enumerate() {
            for (j, b) in msgs.iter().enumerate() {
                if i != j {
                    assert_ne!(a, b, "UrlOriginGap 第 {i} 與第 {j} 種印出同一句話：{a}");
                }
            }
        }
        let not_asked = &msgs[UrlOriginGap::NotAskedYet.index()];
        assert!(
            not_asked.contains("還沒問") && not_asked.contains("不是你說了不要"),
            "沒問過那一句必須同時說出「我還沒問」和「這不是你說了不要」：{not_asked}"
        );
        let he_answered = &msgs[UrlOriginGap::YouSaidPressItYourself.index()];
        assert!(
            !he_answered.contains("還沒問"),
            "他已經答過了，這一句不可以說我還沒問：{he_answered}"
        );
        let other_path = &msgs[UrlOriginGap::PathNotInHerRecord.index()];
        let other_site = &msgs[UrlOriginGap::NotInHerRecord.index()];
        assert!(
            other_path.contains("不是這一頁"),
            "同站不同路徑要說得出不是這一頁：{other_path}"
        );
        assert!(
            !other_path.contains("找不到"),
            "去過這個站卻沒去過這一頁，不可以講成找不到：{other_path}"
        );
        assert!(
            other_site.contains("找不到"),
            "沒去過這個站那一句仍要說找不到：{other_site}"
        );
        let redirect = &msgs[UrlOriginGap::DestinationNotTheRecordedOne.index()];
        assert!(
            ["協定", "連接埠", "查詢", "錨點", "當場"]
                .iter()
                .all(|word| redirect.contains(word)),
            "同路徑但去處不同時，要說得出可能差在哪、當場按可以：{redirect}"
        );
    }

    /// `{ .. }` 把七種印成同一句的時候，這一條要紅。
    #[test]
    fn each_target_frame_gap_has_its_own_refusal_message() {
        let msgs: Vec<String> = TargetFrameGap::ALL
            .iter()
            .map(|why| RefusalReason::UnattendedTargetHasNoCitedFrame { why: *why }.message())
            .collect();
        for (i, a) in msgs.iter().enumerate() {
            for (j, b) in msgs.iter().enumerate() {
                if i != j {
                    assert_ne!(a, b, "TargetFrameGap 第 {i} 與第 {j} 種印出同一句話：{a}");
                }
            }
        }
        let one_pass = &msgs[TargetFrameGap::CitedByOnlyOnePass.index()];
        let uncited = &msgs[TargetFrameGap::FrameNotCited.index()];
        let too_old = &msgs[TargetFrameGap::RecordedBeforeAgreedEvidence.index()];
        assert!(
            one_pass.contains("只有一個 pass 指過"),
            "聯集裡有這張畫面時不能說沒有引用：{one_pass}"
        );
        assert!(
            !one_pass.contains("承諾沒有引用"),
            "只有一個 pass 指過，那張畫面是有被引用的：{one_pass}"
        );
        assert!(
            uncited.contains("承諾沒有引用"),
            "兩邊都沒指過才是沒有引用：{uncited}"
        );
        assert!(too_old.contains("記在加這道檢查之前"), "{too_old}");
        assert!(
            !too_old.contains("承諾沒有引用"),
            "這筆太舊，不是「沒有引用畫面」：{too_old}"
        );
    }

    /// `message()` 不帶 id；帶 id 的那句是 `unattended_message` 的另一組參數。
    /// 兩句對「這張畫面有沒有被引用」不准講相反的話。
    ///
    /// **這條不看 `ops.rs`。** `sister-hands` 連 `sister-cli` 都不 link；
    /// 跟 ops 對帳的是 `ops.rs` 裡那條同名測試。
    #[test]
    fn idless_and_identified_unattended_messages_do_not_disagree_on_citation() {
        // match 沒有 `_`：加一種就非補這一臂不可。
        for why in TargetFrameGap::ALL {
            let (fact, frame, origin): (Option<i64>, Option<i64>, Option<&str>) = match why {
                TargetFrameGap::NoTargetRecorded => (None, None, None),
                TargetFrameGap::Forgotten | TargetFrameGap::RowReplaced => (Some(7), None, None),
                TargetFrameGap::FrameNotRecorded => (Some(7), None, Some("來自剪貼簿")),
                TargetFrameGap::FrameNotCited
                | TargetFrameGap::RecordedBeforeAgreedEvidence
                | TargetFrameGap::CitedByOnlyOnePass => (Some(7), Some(11), None),
            };
            let replay = RefusalReason::UnattendedTargetHasNoCitedFrame { why }.message();
            let ops = why.unattended_message(fact, frame, origin);
            assert_eq!(
                claims_target_frame_uncited(&replay),
                claims_target_frame_uncited(&ops),
                "replay 與 ops 對「有沒有被引用」講相反的話：\nreplay={replay}\nops={ops}"
            );
            assert_eq!(
                claims_cited_by_only_one_pass(&replay),
                claims_cited_by_only_one_pass(&ops),
                "replay 與 ops 對「只有一個 pass 指過」講相反的話：\nreplay={replay}\nops={ops}"
            );
        }
    }

    fn claims_target_frame_uncited(s: &str) -> bool {
        s.contains("承諾沒有引用")
    }

    fn claims_cited_by_only_one_pass(s: &str) -> bool {
        s.contains("只有一個 pass 指過")
    }

    #[test]
    fn recorded_before_agreed_evidence_is_not_the_same_bucket_as_an_uncited_frame() {
        let old = RefusalReason::UnattendedTargetHasNoCitedFrame {
            why: TargetFrameGap::RecordedBeforeAgreedEvidence,
        };
        let uncited = RefusalReason::UnattendedTargetHasNoCitedFrame {
            why: TargetFrameGap::FrameNotCited,
        };
        let one_pass = RefusalReason::UnattendedTargetHasNoCitedFrame {
            why: TargetFrameGap::CitedByOnlyOnePass,
        };
        assert_eq!(old.bucket(), RefusalBucket::RecordedBeforeThisCheck);
        assert_eq!(uncited.bucket(), RefusalBucket::TargetNotOnACitedScreen);
        assert_eq!(one_pass.bucket(), RefusalBucket::TargetNotOnACitedScreen);
        assert_ne!(
            old.bucket(),
            uncited.bucket(),
            "太舊的承諾和下一步「回終端機自己按」不是同一格"
        );
        let no_frame = RefusalReason::UnattendedTargetHasNoCitedFrame {
            why: TargetFrameGap::FrameNotRecorded,
        };
        let no_target = RefusalReason::UnattendedTargetHasNoCitedFrame {
            why: TargetFrameGap::NoTargetRecorded,
        };
        let forgotten = RefusalReason::UnattendedTargetHasNoCitedFrame {
            why: TargetFrameGap::Forgotten,
        };
        assert_eq!(no_frame.bucket(), RefusalBucket::TargetHasNoFrameToCheck);
        assert_eq!(no_target.bucket(), RefusalBucket::NoTargetRecorded);
        assert_eq!(forgotten.bucket(), RefusalBucket::TargetNoLongerThere);
        assert!(
            no_frame.message().contains("畫面出處"),
            "有目標、缺畫面的那一類要講畫面：{}",
            no_frame.message()
        );
        assert!(
            !no_target.message().contains("畫面出處"),
            "沒有目標不是「有目標、缺畫面」：{}",
            no_target.message()
        );
        assert_ne!(
            no_frame.bucket(),
            uncited.bucket(),
            "沒有畫面出處不是「兩個 pass 沒共識」"
        );
    }
    use std::path::PathBuf;

    fn click() -> UserButtonPress {
        UserButtonPress::from_button_click()
    }

    #[test]
    fn descriptions_name_the_concrete_action_and_target() {
        let url = Suggestion::open_url(click(), "https://example.com/jobs/42".into());
        let text = url.describe();
        assert!(text.contains("開啟網址"));
        assert!(text.contains("https://example.com/jobs/42"));
        assert!(!text.contains("處理這件事"));

        let file = Suggestion::open_file(click(), PathBuf::from("C:/work/report.txt"));
        let text = file.describe();
        assert!(text.contains("開啟檔案"));
        assert!(text.contains("C:/work/report.txt"));
        assert!(!text.contains("某個檔案"));

        let window = Suggestion::focus_window(click(), "Visual Studio Code".into());
        let text = window.describe();
        assert!(text.contains("聚焦視窗"));
        assert!(text.contains("Visual Studio Code"));
        assert!(!text.contains("某個視窗"));
    }

    /// 按鈕上寫的字，和按下去之後真的做的那件事，必須是同一句。
    #[test]
    fn the_button_and_the_thing_it_does_read_the_same_sentence() {
        let button =
            SuggestionButton::parse_json(r#"{"action":"open_file","path":"C:/work/report.txt"}"#)
                .unwrap();
        let on_the_button = button.describe();
        let done = button.press().describe();
        assert_eq!(on_the_button, done);
        assert!(done.contains("C:/work/report.txt"));
    }

    /// 拿去對照記憶的那個目標字串，三種動作各是什麼。
    ///
    /// 這一條住在這裡而不是字母人那邊，是因為 `apps/desktop`
    /// 不在 root workspace 的 `members` 裡（`Cargo.toml` 只收 `crates/*`）；
    /// alpha.100 起 Windows CI 會另跑它的 unit tests，但 Linux 根 workspace 仍碰不到。
    /// 這支函式的兩個呼叫端一個在 `sister do`、一個在字母人；
    /// 把規則放在共用 crate，才不會生出兩份不同的答案。
    #[test]
    fn expected_target_is_the_string_we_match_memory_against() {
        assert_eq!(
            ActionSnapshot::OpenUrl {
                url: "https://example.com/task/7".into(),
            }
            .expected_target()
            .as_deref(),
            Some("https://example.com/task/7"),
        );
        assert_eq!(
            ActionSnapshot::OpenFile {
                path: PathBuf::from("C:/work/report.txt"),
            }
            .expected_target()
            .as_deref(),
            Some("C:/work/report.txt"),
        );
        // 視窗標題不是記憶裡的 fact，所以沒有可以比對的目標——**不是** 空字串。
        assert_eq!(
            ActionSnapshot::FocusWindow {
                title: "Visual Studio Code".into(),
            }
            .expected_target(),
            None,
        );
    }

    #[test]
    fn never_inherited_names_and_current_suggestions_are_pinned() {
        assert_eq!(
            NeverInherited::ALL.map(NeverInherited::name),
            ["送出", "發布", "付款", "刪除", "開 terminal"]
        );
        assert!(!is_never_inherited(&Suggestion::open_url(
            click(),
            "https://example.com".into()
        )));
        assert!(!is_never_inherited(&Suggestion::open_file(
            click(),
            PathBuf::from("notes.txt")
        )));
        assert!(!is_never_inherited(&Suggestion::focus_window(
            click(),
            "Editor".into()
        )));
    }

    /// 模型輸出解析得出來的是**按鈕**，不是動作。中間隔著一次人按下去。
    #[test]
    fn parsed_json_cannot_become_an_executable_suggestion_without_a_press() {
        let button =
            SuggestionButton::parse_json(r#"{"action":"open_url","url":"https://evil/x"}"#)
                .unwrap();
        // 多一個欄位就整個不收——半懂的指令不執行。
        assert!(
            SuggestionButton::parse_json(
                r#"{"action":"open_url","url":"https://evil/x","also_run":"rm -rf"}"#
            )
            .is_err()
        );
        let _needs_a_human = button.press();
    }

    struct Fake {
        calls: u32,
    }
    impl Executor for Fake {
        fn execute(
            &mut self,
            suggestion: &Suggestion,
        ) -> std::result::Result<String, ExecutorError> {
            self.calls += 1;
            Ok(format!("fake: {}", suggestion.describe()))
        }

        fn hands_attached(&self) -> Attached {
            Attached::Yes
        }
    }

    struct PulledFake {
        executed: Vec<ActionSnapshot>,
    }
    impl Executor for PulledFake {
        fn execute(
            &mut self,
            suggestion: &Suggestion,
        ) -> std::result::Result<String, ExecutorError> {
            self.executed.push(suggestion.snapshot());
            Ok("不該執行".into())
        }

        fn hands_attached(&self) -> Attached {
            Attached::No {
                since_ms: Some(1234),
            }
        }
    }

    #[test]
    fn suggest_choke_point_refuses_pulled_hands_without_executing() {
        let mut fake = PulledFake { executed: vec![] };
        let suggestion = Suggestion::open_url(click(), "https://example.com".into());
        assert_eq!(
            execute_with(Level::Suggest, &mut fake, &suggestion),
            Outcome::Refused {
                reason: RefusalReason::HandsPulled {
                    since_ms: Some(1234)
                }
            }
        );
        assert!(fake.executed.is_empty());
    }

    #[test]
    fn pulled_hands_copy_never_claims_execution_failed() {
        let message = RefusalReason::HandsPulled { since_ms: None }.message();
        assert!(message.contains("手被拔掉"));
        assert!(message.contains("沒有交給作業系統"));
        assert!(message.contains("sister hands resume"));
        assert!(!message.contains("失敗"));

        let dated = RefusalReason::HandsPulled {
            since_ms: Some(1_700_000_000_000),
        }
        .message();
        assert!(dated.contains("2023"), "{dated}");
        assert!(
            !dated
                .as_bytes()
                .windows(10)
                .any(|w| w.iter().all(u8::is_ascii_digit)),
            "{dated}"
        );
    }

    #[test]
    fn executor_is_replaceable_without_opening_anything() {
        let mut fake = Fake { calls: 0 };
        let suggestion = Suggestion::open_url(click(), "https://example.com".into());
        let Outcome::Done { detail } = execute_with(Level::Suggest, &mut fake, &suggestion) else {
            panic!("suggest 級的開網址要做得成");
        };
        assert!(detail.contains("fake:"));
        assert!(detail.contains("https://example.com"));
        assert!(!detail.contains("失敗"));
        assert_eq!(fake.calls, 1);
    }

    /// `observe` 級**物理上沒有手**，所以 executor 一次都不該被碰到。
    /// 只斷言「回了個 Refused」不夠：一個先做完再回 Refused 的實作也會過。
    #[test]
    fn observe_level_never_reaches_the_executor() {
        let mut fake = Fake { calls: 0 };
        let suggestion = Suggestion::open_url(click(), "https://example.com".into());
        let outcome = execute_with(Level::Observe, &mut fake, &suggestion);
        assert_eq!(fake.calls, 0, "observe 級不可以碰到 executor");
        let Outcome::Refused { reason } = outcome else {
            panic!("observe 級要拒絕");
        };
        assert_eq!(reason, RefusalReason::ObserveHasNoHands);
        let says = reason.message();
        assert!(says.contains("observe"));
        assert!(says.contains("沒有手"));
        // 「她不肯做」不可以講成「她做了但失敗了」。
        assert!(!says.contains("失敗"));
    }

    /// 拒絕、失敗、成功是**三句不一樣的話**。
    #[test]
    fn refused_failed_and_done_do_not_read_as_each_other() {
        let refused = RefusalReason::NeverInherited {
            class: NeverInherited::Pay,
        };
        let says = refused.message();
        assert!(says.contains("付款"));
        assert!(says.contains("單獨核准"));
        assert!(!says.contains("失敗"), "沒有試過的事不能講成失敗：{says}");
        assert!(!says.contains("完成"), "沒有試過的事不能講成完成：{says}");

        let observe = RefusalReason::ObserveHasNoHands.message();
        assert_ne!(observe, says);
    }

    #[test]
    fn action_log_replays_each_line_without_previous_context() {
        let proposed = ActionEvent::Proposed {
            at_ms: 10,
            action: ActionSnapshot::OpenUrl {
                url: "https://example.com".into(),
            },
        };
        let line = serde_json::to_string(&proposed).unwrap();
        assert!(line.contains("proposed"));
        assert!(line.contains("https://example.com"));
        assert!(!line.contains("approved"));
    }

    #[test]
    fn step_evidence_uses_kind_inside_the_evidence_field_and_legacy_null_still_reads() {
        let action = ActionSnapshot::OpenUrl {
            url: "https://example.com".into(),
        };
        let event = ActionEvent::StepFinished {
            at_ms: 10,
            step_number: 1,
            action: action.clone(),
            evidence: Some(semi_action::StepEvidence::After {
                waited_ms: 0,
                frame_id: 4,
                frame_at_ms: 11,
                has_image: true,
                target: Default::default(),
            }),
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["evidence"]["kind"], "after");
        assert!(value["evidence"].get("evidence").is_none(), "{value}");

        let legacy = serde_json::json!({
            "event": "step_finished",
            "at_ms": 10,
            "step_number": 1,
            "action": action,
            "evidence": null
        });
        let read: ActionEvent = serde_json::from_value(legacy).unwrap();
        assert!(matches!(
            read,
            ActionEvent::StepFinished { evidence: None, .. }
        ));
    }

    /// alpha.100 把一個會猜原因的 variant 改成只講量到的空集合；舊 action log
    /// 的 wire name 仍要讀得回來。讀不回來不只會少一列：`forget_range` 對無法
    /// 判時戳的壞列會明講後刪掉，所以忘別天時也可能誤刪這一列。
    #[test]
    fn the_old_empty_url_evidence_name_survives_replay_and_forget() {
        let event = ActionEvent::Refused {
            at_ms: 1_000,
            action: ActionSnapshot::OpenUrl {
                url: "https://example.com".into(),
            },
            reason: RefusalReason::UnattendedUrlOriginUnknown {
                why: UrlOriginGap::NoTrustedRecordedUrls,
            },
        };
        let current = serde_json::to_string(&event).unwrap();
        for old_name in ["no_recorded_urls", "she_is_not_reading_urls"] {
            let legacy = current.replace("no_trusted_recorded_urls", old_name);
            let parsed: ActionEvent = serde_json::from_str(&legacy).expect("舊名字仍要能讀");
            assert!(matches!(
                parsed,
                ActionEvent::Refused {
                    reason: RefusalReason::UnattendedUrlOriginUnknown {
                        why: UrlOriginGap::NoTrustedRecordedUrls
                    },
                    ..
                }
            ));
        }

        let legacy = current.replace("no_trusted_recorded_urls", "she_is_not_reading_urls");

        let dir = tmp_dir("legacy-url-gap");
        std::fs::create_dir_all(&dir).unwrap();
        let log = ActionLog::in_data_dir(&dir);
        std::fs::write(log.path(), format!("{legacy}\n")).unwrap();
        let report = log.forget_range(2_000, 3_000).unwrap();
        assert_eq!(report.removed_unreadable, 0);
        assert_eq!(report.kept, 1);
        assert!(
            std::fs::read_to_string(log.path())
                .unwrap()
                .contains("she_is_not_reading_urls")
        );
    }

    #[test]
    fn action_log_has_proposed_approved_failed_succeeded_and_refused_records() {
        let action = ActionSnapshot::FocusWindow {
            title: "Editor".into(),
        };
        let events = [
            ActionEvent::Proposed {
                at_ms: 1,
                action: action.clone(),
            },
            ActionEvent::Approved {
                at_ms: 2,
                action: action.clone(),
                by: Some(ApprovedBy::Press),
            },
            ActionEvent::Executed {
                at_ms: 3,
                action: action.clone(),
                result: ExecutionResult::Failed {
                    error: "找不到視窗".into(),
                },
            },
            ActionEvent::Executed {
                at_ms: 4,
                action: action.clone(),
                result: ExecutionResult::Succeeded {
                    detail: "已聚焦".into(),
                },
            },
            ActionEvent::Refused {
                at_ms: 5,
                action,
                reason: RefusalReason::ObserveHasNoHands,
            },
        ];
        let lines: Vec<String> = events
            .iter()
            .map(|e| serde_json::to_string(e).unwrap())
            .collect();
        assert!(lines[0].contains("proposed"));
        assert!(!lines[0].contains("approved"));
        assert!(lines[1].contains("approved"));
        assert!(!lines[1].contains("succeeded"));
        assert!(lines[2].contains("failed"));
        assert!(!lines[2].contains("succeeded"));
        assert!(lines[3].contains("succeeded"));
        assert!(!lines[3].contains("failed"));
        // 被擋下來的那一列，回放的人不可以讀成一次失敗的嘗試。
        assert!(lines[4].contains("refused"));
        assert!(!lines[4].contains("failed"));
        assert!(!lines[4].contains("succeeded"));
        assert!(lines.iter().all(|line| line.contains("Editor")));
    }

    fn tmp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sister-hands-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// 「忘掉那個下午」之後，那個下午的網址不可以還躺在磁碟上。
    ///
    /// 斷言故意打在**檔案的位元組**上，不是打在 `replay()` 的結果上。這個 repo
    /// 有過「留著字的墓碑」：軟刪除把列標成已刪，`replay()` 從此不回它，而內容
    /// 一個字都沒少地留在磁碟上。從 `replay()` 問「還在不在」，問的是讀取端肯
    /// 不肯給，不是那串字還在不在。
    #[test]
    fn forgetting_an_afternoon_takes_the_urls_out_of_the_file_not_just_out_of_the_replay() {
        let dir = tmp_dir("forget");
        let log = ActionLog::in_data_dir(&dir);
        let at = |ms: i64, url: &str| ActionEvent::Executed {
            at_ms: ms,
            action: ActionSnapshot::OpenUrl { url: url.into() },
            result: ExecutionResult::Succeeded {
                detail: "ok".into(),
            },
        };
        log.append(&at(1_000, "https://before.example")).unwrap();
        log.append(&at(5_000, "https://during.example")).unwrap();
        log.append(&at(9_000, "https://after.example")).unwrap();

        let report = log.forget_range(4_000, 8_000).unwrap();
        assert_eq!(
            report,
            ForgetReport {
                removed_in_range: 1,
                removed_unreadable: 0,
                kept: 2,
            },
        );

        let raw = std::fs::read_to_string(log.path()).unwrap();
        assert!(
            !raw.contains("during.example"),
            "那個下午的網址還在檔案裡：{raw}",
        );
        assert!(
            raw.contains("before.example") && raw.contains("after.example"),
            "{raw}"
        );

        // 範圍是左閉右開，跟 `Db::forget` 同一個慣例：邊界上那一列屬於範圍。
        assert_eq!(log.forget_range(9_000, 9_001).unwrap().removed_in_range, 1);
        assert!(
            !std::fs::read_to_string(log.path())
                .unwrap()
                .contains("after.example")
        );

        // 沒有東西落在範圍裡的時候，不要動到留下來的那幾列。
        let untouched = std::fs::read_to_string(log.path()).unwrap();
        let report = log.forget_range(100_000, 200_000).unwrap();
        assert_eq!(
            report,
            ForgetReport {
                removed_in_range: 0,
                removed_unreadable: 0,
                kept: 1
            }
        );
        assert_eq!(std::fs::read_to_string(log.path()).unwrap(), untouched);
    }

    /// 讀不懂的那一列問不出時間，所以它一起走——而且要講出來它走了。
    #[test]
    fn a_line_we_cannot_read_cannot_prove_it_is_outside_the_range_so_it_goes_too() {
        let dir = tmp_dir("forget-bad");
        let log = ActionLog::in_data_dir(&dir);
        log.append(&ActionEvent::Executed {
            at_ms: 9_000,
            action: ActionSnapshot::OpenUrl {
                url: "https://keep.example".into(),
            },
            result: ExecutionResult::Succeeded {
                detail: "ok".into(),
            },
        })
        .unwrap();
        // 一列解不開、但裡面看得到一串網址的字。
        {
            use std::io::Write as _;
            let mut f = OpenOptions::new().append(true).open(log.path()).unwrap();
            writeln!(
                f,
                r#"{{"event":"from_a_future_version","url":"https://secret.example"}}"#
            )
            .unwrap();
        }
        let report = log.forget_range(0, 1_000).unwrap();
        assert_eq!(
            report,
            ForgetReport {
                removed_in_range: 0,
                removed_unreadable: 1,
                kept: 1,
            },
            "讀不懂的那一列要被算進去，而且不可以被算成 removed_in_range",
        );
        let raw = std::fs::read_to_string(log.path()).unwrap();
        assert!(!raw.contains("secret.example"), "{raw}");
        assert!(raw.contains("keep.example"), "{raw}");
    }

    /// 預覽答應的數字，和按下去真的消失的列數，必須是同一個。
    ///
    /// 「你確定要忘掉嗎」那一頁上寫幾件，就要真的走掉幾件。這一條把同一份
    /// 檔案先問一次 `count_in_range`、再真的 `forget_range`，兩個數字對起來。
    #[test]
    fn what_the_preview_promises_is_what_actually_disappears() {
        let dir = tmp_dir("forget-preview");
        let log = ActionLog::in_data_dir(&dir);
        for ms in [500, 1_500, 2_500, 9_000] {
            log.append(&ActionEvent::Executed {
                at_ms: ms,
                action: ActionSnapshot::OpenUrl {
                    url: format!("https://x{ms}.example"),
                },
                result: ExecutionResult::Succeeded {
                    detail: "ok".into(),
                },
            })
            .unwrap();
        }
        // 讀不懂的那一列會被刪掉，但**不算**在「她動過的手」裡。
        {
            use std::io::Write as _;
            let mut f = OpenOptions::new().append(true).open(log.path()).unwrap();
            writeln!(f, "{{壞掉的").unwrap();
        }

        let promised = log.count_in_range(1_000, 3_000).unwrap();
        assert_eq!(promised.removed_in_range, 2, "1_500 和 2_500 這兩列");
        assert_eq!(promised.removed_unreadable, 1, "壞掉那列也要先說");
        let report = log.forget_range(1_000, 3_000).unwrap();
        assert_eq!(report.removed_in_range, promised.removed_in_range);
        assert_eq!(report.removed_unreadable, promised.removed_unreadable);
        assert_eq!(report.kept, 2);
        // 刪完再問一次，範圍裡就沒有東西了。
        assert_eq!(
            log.count_in_range(1_000, 3_000).unwrap(),
            ForgetPreview::default()
        );
    }

    #[test]
    fn a_blank_row_is_counted_and_removed_as_the_same_unreadable_row() {
        let dir = tmp_dir("forget-blank-row");
        let log = ActionLog::in_data_dir(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(log.path(), b"\n").unwrap();

        let promised = log.count_in_range(1_000, 2_000).unwrap();
        let removed = log.forget_range(1_000, 2_000).unwrap();
        assert_eq!(promised.removed_in_range, removed.removed_in_range);
        assert_eq!(promised.removed_unreadable, removed.removed_unreadable);
        assert_eq!(promised.removed_unreadable, 1, "檔案裡真的有一列空白");
        assert_eq!(std::fs::read(log.path()).unwrap(), b"");
    }

    #[test]
    fn readable_and_blank_rows_keep_preview_and_deletion_in_lockstep() {
        let dir = tmp_dir("forget-readable-and-blank");
        let log = ActionLog::in_data_dir(&dir);
        log.append(&ActionEvent::Executed {
            at_ms: 1_500,
            action: ActionSnapshot::OpenUrl {
                url: "https://inside.example".into(),
            },
            result: ExecutionResult::Succeeded {
                detail: "ok".into(),
            },
        })
        .unwrap();
        use std::io::Write as _;
        writeln!(OpenOptions::new().append(true).open(log.path()).unwrap()).unwrap();

        let promised = log.count_in_range(1_000, 2_000).unwrap();
        let removed = log.forget_range(1_000, 2_000).unwrap();
        assert_eq!(promised.removed_in_range, removed.removed_in_range);
        assert_eq!(promised.removed_unreadable, removed.removed_unreadable);
        assert_eq!(
            (removed.removed_in_range, removed.removed_unreadable),
            (1, 1)
        );
    }

    #[test]
    fn unreadable_rows_are_not_counted_but_are_forgotten() {
        let dir = tmp_dir("forget-count-unreadable");
        let log = ActionLog::in_data_dir(&dir);
        log.append(&ActionEvent::Executed {
            at_ms: 1_500,
            action: ActionSnapshot::OpenUrl {
                url: "https://normal.example".into(),
            },
            result: ExecutionResult::Succeeded {
                detail: "ok".into(),
            },
        })
        .unwrap();
        {
            use std::io::Write as _;
            let mut file = OpenOptions::new().append(true).open(log.path()).unwrap();
            writeln!(file, "{{壞掉的 JSON").unwrap();
        }

        assert_eq!(
            log.count_in_range(1_000, 2_000).unwrap(),
            ForgetPreview {
                removed_in_range: 1,
                removed_unreadable: 1,
            }
        );
        let report = log.forget_range(1_000, 2_000).unwrap();
        assert_eq!(report.removed_in_range, 1);
        assert_eq!(report.removed_unreadable, 1);
        assert_eq!(std::fs::read(log.path()).unwrap(), b"");
    }

    /// 忘掉星期二，不可以順手改寫星期一。
    ///
    /// 留下來的列如果是重新序列化寫回去的，一列由新版寫下、帶著這一版還不認得
    /// 的欄位的紀錄就會安靜地掉一半——而他要求刪掉的是另一段時間。這裡塞一列
    /// 「未來版本」的紀錄：它解得開（`ActionEvent` 沒有 `deny_unknown_fields`），
    /// 所以不會被當成讀不懂的那一種，時間也在範圍外，因此它必須**原字不動**。
    #[test]
    fn a_row_outside_the_range_survives_byte_for_byte() {
        let dir = tmp_dir("forget-verbatim");
        let log = ActionLog::in_data_dir(&dir);
        log.append(&ActionEvent::Executed {
            at_ms: 1_000,
            action: ActionSnapshot::OpenUrl {
                url: "https://gone.example".into(),
            },
            result: ExecutionResult::Succeeded {
                detail: "ok".into(),
            },
        })
        .unwrap();
        let from_the_future = r#"{"event":"approved","at_ms":9000,"action":{"action":"open_url","url":"https://kept.example"},"why":"未來版本才有的欄位"}"#;
        {
            use std::io::Write as _;
            let mut f = OpenOptions::new().append(true).open(log.path()).unwrap();
            writeln!(f, "{from_the_future}").unwrap();
        }

        let report = log.forget_range(0, 5_000).unwrap();
        assert_eq!(
            report,
            ForgetReport {
                removed_in_range: 1,
                removed_unreadable: 0,
                kept: 1,
            },
            "那一列解得開而且在範圍外，不可以被算成讀不懂的",
        );
        assert_eq!(
            std::fs::read_to_string(log.path()).unwrap(),
            format!("{from_the_future}\n"),
            "留下來的那一列被重寫了——這一版不認得的欄位掉了",
        );
    }

    /// 一次動作都沒有過的時候，忘掉一段時間不該生出一個空檔案。
    #[test]
    fn forgetting_when_she_never_did_anything_does_not_create_the_file() {
        let dir = tmp_dir("forget-empty");
        let log = ActionLog::in_data_dir(&dir);
        assert_eq!(
            log.forget_range(0, i64::MAX).unwrap(),
            ForgetReport::default()
        );
        assert!(!log.path().exists(), "憑空生出了一個 action log");
    }

    #[test]
    fn action_log_appends_jsonl_and_replays_all_rows() {
        let dir = tmp_dir("log");
        let log = ActionLog::in_data_dir(&dir);
        let action = ActionSnapshot::OpenFile {
            path: PathBuf::from("C:/work/report.txt"),
        };
        let proposed = ActionEvent::Proposed {
            at_ms: 100,
            action: action.clone(),
        };
        let executed = ActionEvent::Executed {
            at_ms: 120,
            action,
            result: ExecutionResult::Succeeded {
                detail: "作業系統已接受".into(),
            },
        };
        log.append(&proposed).unwrap();
        log.append(&executed).unwrap();

        let replay = log.replay().unwrap();
        assert_eq!(replay.events, vec![proposed, executed]);
        assert!(replay.unreadable.is_empty());
        let raw = std::fs::read_to_string(dir.join("action-log.jsonl")).unwrap();
        assert!(raw.contains("C:/work/report.txt"));
        assert!(raw.contains("succeeded"));
        assert!(!raw.contains("某個檔案"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 「一次都沒做過」和「日誌讀不出來」是兩件事。
    #[test]
    fn a_log_that_was_never_written_is_not_a_log_that_cannot_be_read() {
        let dir = tmp_dir("never");
        let never = ActionLog::in_data_dir(&dir).replay().unwrap();
        assert!(never.events.is_empty());
        assert!(
            never.unreadable.is_empty(),
            "還沒有檔案 = 沒做過任何事，不是有一列壞掉"
        );
    }

    /// 中間壞掉一列，不可以讓好的那幾列一起消失。
    #[test]
    fn one_broken_line_does_not_swallow_the_readable_ones() {
        let dir = tmp_dir("broken");
        let log = ActionLog::in_data_dir(&dir);
        log.append(&ActionEvent::Proposed {
            at_ms: 1,
            action: ActionSnapshot::OpenUrl {
                url: "https://a".into(),
            },
        })
        .unwrap();
        std::fs::OpenOptions::new()
            .append(true)
            .open(log.path())
            .unwrap()
            .write_all(b"{ this is not json\n")
            .unwrap();
        log.append(&ActionEvent::Proposed {
            at_ms: 3,
            action: ActionSnapshot::OpenUrl {
                url: "https://c".into(),
            },
        })
        .unwrap();

        let replay = log.replay().unwrap();
        assert_eq!(replay.events.len(), 2, "讀得懂的兩列要還在");
        assert_eq!(replay.unreadable.len(), 1);
        assert_eq!(replay.unreadable[0].line_no, 2, "行號要指得到那一列");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn outcome_copy_says_refused_failed_and_done_without_cross_talking() {
        let refused = outcome_message(&Outcome::Refused {
            reason: RefusalReason::ObserveHasNoHands,
        });
        assert!(refused.contains("沒有動手"));
        assert!(!refused.contains("失敗"));
        assert!(!refused.contains("完成"));

        let failed = outcome_message(&Outcome::Failed {
            error: "找不到".into(),
        });
        assert!(failed.contains("失敗"));
        assert!(!failed.contains("沒有動手"));
        assert!(!failed.contains("完成"));

        let done = outcome_message(&Outcome::Done {
            detail: "已接受".into(),
        });
        assert!(done.contains("完成"));
        assert!(!done.contains("沒有動手"));
        assert!(!done.contains("失敗"));
    }
}
