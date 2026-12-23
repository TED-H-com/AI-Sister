//! 設定與排除規則。
//!
//! 排除規則是隱私架構的第一道實體防線（SPEC §11.2）：它在 capture **當下**
//! 生效，被排除的東西從來沒有存在過，而不是「先存再刪」。
//!
//! 設定放在使用者看得到、改得動的 TOML；預設值就是安全的預設值。

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use fs4::FileExt;
use serde::{Deserialize, Serialize};

#[cfg(test)]
use crate::model::{BrowserUrlState, FocusSnapshot, PrivacyContext, SensitiveFieldState};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub capture: CaptureConfig,
    pub privacy: PrivacyConfig,
    pub retention: RetentionConfig,
    pub shell: ShellConfig,
    pub brain: BrainConfig,
    pub gatekeeper: GatekeeperConfig,
    pub hands: HandsConfig,
}

/// 她的手要遵守的規則裡，**由他選、而不是由產品決定**的那些。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HandsConfig {
    /// 「我一個人在跑的時候，可不可以自己按網址？」——他的答案（PHASES #42）。
    ///
    /// **`None` 是「還沒問過」，不是預設值。** 這一欄永遠不可以在 `Default`
    /// 裡被填成某個答案：填了就等於產品安靜地替他選了一邊，而「不要替他選」
    /// 正是這個設定存在的唯一理由。沒有這一欄的時候她**不開**網址，但她講的
    /// 是「我還沒問你」，不是「你說了不要」——兩句話在畫面上分得開。
    ///
    /// `skip_serializing_if`：沒答過就不要在設定檔裡留下一行 `url_open =`，
    /// 否則下一個讀設定檔的人會以為那是一個有預設值的開關。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_open: Option<sister_hands::url_policy::UrlOpenAnswer>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GatekeeperConfig {
    pub daily_budget_points: u32,
    pub cooldown_minutes: u32,
    /// `HH:MM-HH:MM`；空字串 = 不設安靜時段，是正當選擇，不是壞設定。
    pub quiet_hours: String,
    pub min_score: f64,
    pub cold_start_days: u32,
}

impl Default for GatekeeperConfig {
    fn default() -> Self {
        Self {
            daily_budget_points: 5,
            cooldown_minutes: 120,
            quiet_hours: "22:00-08:00".into(),
            min_score: 0.25,
            cold_start_days: 14,
        }
    }
}

impl GatekeeperConfig {
    pub fn check(&self) -> anyhow::Result<()> {
        if !self.min_score.is_finite() || !(0.0..=1.0).contains(&self.min_score) {
            anyhow::bail!(
                "gatekeeper.min_score 必須介於 0.0 到 1.0，實際是 {}。",
                self.min_score
            );
        }
        self.quiet_range()?;
        Ok(())
    }

    pub fn quiet_range(&self) -> anyhow::Result<Option<(u16, u16)>> {
        let raw = self.quiet_hours.trim();
        if raw.is_empty() {
            return Ok(None);
        }
        let Some((start, end)) = raw.split_once('-') else {
            anyhow::bail!(
                "gatekeeper.quiet_hours 必須是 HH:MM-HH:MM 或空字串，實際是 {:?}。",
                self.quiet_hours
            );
        };
        fn minute(value: &str) -> Option<u16> {
            let (h, m) = value.split_once(':')?;
            if h.len() != 2 || m.len() != 2 {
                return None;
            }
            let (h, m) = (h.parse::<u16>().ok()?, m.parse::<u16>().ok()?);
            (h < 24 && m < 60).then_some(h * 60 + m)
        }
        match (minute(start), minute(end)) {
            (Some(start), Some(end)) if start != end => Ok(Some((start, end))),
            _ => anyhow::bail!(
                "gatekeeper.quiet_hours 必須是兩個不同的有效時間，實際是 {:?}。",
                self.quiet_hours
            ),
        }
    }

    pub fn quiet_end_at(&self, local_minute: u16) -> anyhow::Result<Option<String>> {
        let Some((start, end)) = self.quiet_range()? else {
            return Ok(None);
        };
        let quiet = if start < end {
            local_minute >= start && local_minute < end
        } else {
            local_minute >= start || local_minute < end
        };
        Ok(quiet.then(|| format!("{:02}:{:02}", end / 60, end % 60)))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CaptureConfig {
    /// 總開關。false = 她閉著眼睛（tray 的「看別的地方」）。
    pub enabled: bool,
    /// 每隔多久探一次螢幕（毫秒）。
    pub min_interval_ms: u64,
    /// dHash 判定「同一畫面」的 Hamming 門檻。
    pub dedup_threshold: u32,
    /// **存檔用**畫面的長邊上限（像素）。
    ///
    /// 只影響寫到磁碟上的 PNG。OCR 看的是另一份工作幀（Windows 長邊 4096px
    /// 內為原生解析度）——這兩件事曾經共用同一個數字，結果是「為了省磁碟
    /// 而把字縮到讀不出來」，兩邊同時輸。
    pub max_long_edge: u32,
    /// 兩張**畫面檔**之間的最小間隔（毫秒）。文字完全不受影響。
    ///
    /// 磁碟預算幾乎全部花在 PNG 上，而 PNG 是這裡面唯一可以少存、卻不會
    /// 少記住東西的：文字仍然逐幀進索引，搜尋結果一筆都不會少，只是其中
    /// 一些點回不出一張圖。SPEC §2.3 給截圖層的設計點是 0.1–0.2 有效 fps，
    /// 5000ms 正是那個區間寬鬆的那一端。
    ///
    /// 實測沒有這道閘門時是 0.35 fps、11.4 GB/天，而預算是 300MB/天。
    pub image_min_interval_ms: u64,
    /// 每天畫面檔的**硬上限**（MB）。用完就只留文字，隔天自動歸零。
    ///
    /// 為什麼光有間隔節流不夠：間隔只管得住**速率**，管不住總量。5 秒一張
    /// 的最壞情況仍然是一天 17,280 張，乘上一張 500KB 就是 8.8 GB——比
    /// 沒節流的 11.4 GB 好不了多少。而「最壞情況」不是假想，是一台開著
    /// 影片、儀表板或編譯輸出的機器的日常。
    ///
    /// 所以要有一個直接盯著**那個預算數字本身**的閘門。它不管螢幕多忙，
    /// 都保證磁碟不會失控，而且用完的時候會在摘要上講出來——
    /// SPEC §2.3 講的「自動降級上限」就是這個。
    ///
    /// 額度在啟動時**從資料庫接回來**，不是從 0 開始：不然關掉再開就重新
    /// 拿一份，一天重開十次就是十倍額度，而那個「上限」等於不存在。
    ///
    /// 設 0 = 不設上限（那就要自己盯著磁碟）。
    pub max_image_mb_per_day: u64,
    /// 是否保留畫面檔案。false = text-only 模式（第三張同意書關閉）。
    pub store_images: bool,
    /// 是否對保留幀跑 OCR。
    pub ocr: bool,
    /// Windows UIA 補讀前景編輯區的可見文字，與 OCR 分開。
    /// 讀不到或平台未提供時不補字；仍受錄製同意、暫停與排除規則約束。
    pub assistive: bool,
    /// OCR 語言的偏好順序（BCP-47），第一個裝得起來的就用。
    ///
    /// 這個順序直接決定她讀不讀得懂你的螢幕。Windows 的 OCR 是**逐語言**
    /// 安裝的；沒裝中文的話引擎會安靜地退回英文，然後把滿螢幕的中文讀成
    /// 空白。`sister doctor` 會把實際選中的語言講出來，就是為了這件事。
    pub ocr_languages: Vec<String>,
    /// 輸入動態的聚合視窗（秒）。
    pub input_window_secs: u64,
}

impl Default for CaptureConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            min_interval_ms: 400,
            dedup_threshold: crate::dedup::DEFAULT_THRESHOLD,
            max_long_edge: 1568,
            image_min_interval_ms: 5_000,
            // Phase 0 的驗收是「磁碟 < 300MB/天」，那是**全部**加起來。
            // 文字與索引一天約幾 MB，剩下的留給畫面。
            max_image_mb_per_day: 250,
            store_images: true,
            ocr: true,
            assistive: true,
            // 繁體中文優先，英文墊底。中文的 OCR 引擎本來就讀得懂拉丁字母，
            // 反過來則完全不行——所以順序不能顛倒。
            ocr_languages: ["zh-Hant-TW", "zh-Hant", "en-US"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            input_window_secs: 10,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PrivacyConfig {
    /// app 識別字（小寫比對）。命中則整段不擷取。
    ///
    /// 裸字串 = 子字串比對，要精準比對再自己寫 `*`。理由見
    /// [`app_pattern_matches`]。
    pub excluded_apps: Vec<String>,
    /// URL glob。命中則不擷取。
    pub excluded_urls: Vec<String>,
    /// 視窗標題 glob（小寫比對）。命中則不擷取。
    pub excluded_titles: Vec<String>,
    /// 前景為螢幕分享/會議 app 時自動暫停（旁人畫面防線）。
    pub pause_on_screenshare: bool,
    /// 剪貼簿疑似秘密時不落地內容。
    pub redact_clipboard_secrets: bool,
    /// 把**你打進搜尋框的問題**記下來（本機，見 `Db::log_query`）。
    ///
    /// 預設開，因為 PHASES.md Phase 2 的退場條件直接吃它的產物（「題庫 ≥ 100
    /// 題，其中 ≥ 30 題來自真實 query log」），而那種東西補建不回來——沒有人
    /// 記得住自己上禮拜是用什麼字問的，偏偏真實的用詞正是它唯一的價值。
    ///
    /// 有這個開關，是因為這一欄和其他每一欄不一樣：其他的都是她**觀察**到的
    /// 東西，這一欄是他**主動打進去**的字。他有權利說不要。
    pub query_log: bool,
    /// 記下你告訴她的話；關閉只停止新寫入，既有內容依文字保留期與忘掉清除。
    pub remember_told: bool,
}

impl Default for PrivacyConfig {
    fn default() -> Self {
        Self {
            // 預設就把最敏感的擋掉；使用者可再加。
            // 寫成裸名字即可：比對是子字串，`keepassxc` 同時涵蓋
            // Windows 的 keepassxc.exe 與 macOS 的 org.keepassxc.keepassxc。
            excluded_apps: [
                "keepassxc",
                "keepass",
                "1password",
                "bitwarden",
                "dashlane",
                "lastpass",
                "enpass",
                "gnome-keyring",
                "seahorse",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            // 一律用「出現在網址任何位置」的子字串規則，不要寫成
            // `*://*.bank.com/*` 這種按結構對齊的樣式：只要少一個 www、
            // 或關鍵字落在網域而不是路徑，那種寫法就會整條失效——
            // 而使用者永遠不會知道自己的網銀畫面其實一直被錄著。
            excluded_urls: [
                "*onlinebanking*",
                "*netbank*",
                "*ebank*",
                "*/ib/*",
                "*cathaybk.com*",
                "*esunbank.com*",
                "*ctbcbank.com*",
                "*bot.com.tw*",
                "*taishinbank.com*",
                "*firstbank.com.tw*",
                "*megabank.com.tw*",
                "*accounts.google.com*",
                "*login.microsoftonline.com*",
                "*password*",
                "*/signin*",
                "*/login*",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
            excluded_titles: ["*password*", "*密碼*", "*private browsing*", "*無痕*"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            pause_on_screenshare: true,
            redact_clipboard_secrets: true,
            query_log: true,
            remember_told: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
/// 東西活多久。由 [`crate::retention`] 執行。
///
/// 這裡曾經還有 `thumbs_days` 和 `max_disk_gb_per_day` 兩個欄位。它們被
/// 拿掉了，因為**沒有縮圖、也沒有任何東西會在超過磁碟上限時降級**——
/// 一個什麼都不做的設定項比沒有這個設定項更糟：使用者會調它、會相信它，
/// 然後在需要它的那天發現它從來沒有存在過。要就實作，不然就刪掉。
///
/// `0` 代表**立刻刪除**，不是「永久保留」。理由見
/// [`crate::retention::cutoff`]。
pub struct RetentionConfig {
    /// 全解析度畫面保留天數。到期後刪掉 PNG，但**保留文字**。
    pub frames_days: u32,
    /// OCR 文字與 L1 事實保留天數。到期後整列消失。
    pub text_days: u32,
}

impl Default for RetentionConfig {
    fn default() -> Self {
        Self {
            frames_days: 30,
            text_days: 365,
        }
    }
}

/// 字母人那一邊的設定。核心的錄製迴圈一個欄位都不讀。
///
/// 放在**同一份 TOML** 而不是另開一個檔案：使用者只有一個「設定」的心智模型，
/// 而設定頁上這幾格是排在保留天數旁邊的。`deny_unknown_fields` 也讓「桌面自己
/// 偷偷塞一個欄位進去」這條路不存在——要加就加在這裡，看得到。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShellConfig {
    /// 全域暫停熱鍵，Tauri 的寫法（`Ctrl+Alt+P`、`CommandOrControl+Shift+空白`…）。
    ///
    /// **空字串 = 不註冊**，這是一個正當的選擇而不是壞掉的設定：熱鍵是全域的，
    /// 它會從所有程式手上把那個組合搶走，所以要留一條關掉它的路。
    ///
    /// 這裡刻意不驗格式。能不能註冊得起來只有作業系統知道（同一個組合在別台
    /// 機器上可能被佔走了），所以答案是**註冊當下**回報的，不是這裡猜的。
    pub pause_shortcut: String,
    /// 全域拔手熱鍵，Tauri 的寫法。**空字串 = 不註冊**。
    ///
    /// 這顆鍵刻意只會拔手，不會切換：使用者是在正在出事時按它，慌張連按兩下
    /// 不可以反而把手接回去。接回去是慢動作，只能走系統匣或
    /// `sister hands resume`。
    pub hands_stop_shortcut: String,
    /// 是否把只給開發者的評測指標頁放進桌面殼。
    ///
    /// 預設關閉：一般使用者不該在系統匣看到一扇要自己選 eval report JSON
    /// 的門。這個開關只決定頁面入口是否出現，不會讓記錄器多寫任何資料。
    pub developer_mode: bool,
    /// 常駐角色的本機設定。它只改桌面殼的外觀與「點一下」台詞；錄製、搜尋、
    /// 守門員、手與模型路徑一個欄位都不讀。
    pub persona: PersonaConfig,
    /// 可選的 Azure 雲端語音。這條路和 Persona 的本機聲音完全獨立；
    /// 開其中一邊不會順手打開另一邊。密鑰不放在 TOML，由 desktop 放進
    /// 作業系統的 credential store。
    pub azure_tts: AzureTtsConfig,
    /// 可選的本機 BreezyVoice 動態朗讀。沒有 endpoint／host／port 欄位：
    /// 目的地由 sister-tts 釘死在 127.0.0.1:8231。預設關閉；服務未就緒時
    /// desktop 不得把它畫成可用開關。
    pub local_tts: LocalTtsConfig,
    /// 本機 session 用量與公開重置看板。預設全關；開啟看板才准 desktop 的
    /// 固定 LimitReset GET。本機讀取只吃使用者指定的絕對目錄，不搜家目錄。
    pub usage: UsageConfig,
}

impl Default for ShellConfig {
    fn default() -> Self {
        Self {
            // Ctrl+Alt+P：Windows 上 Ctrl+Alt 這一組很少被應用程式自己吃掉，
            // 而 P 是 pause。這只是預設值——搶不到的時候設定頁會講，改得動。
            pause_shortcut: "Ctrl+Alt+P".to_string(),
            hands_stop_shortcut: "Ctrl+Alt+H".to_string(),
            developer_mode: false,
            persona: PersonaConfig::default(),
            azure_tts: AzureTtsConfig::default(),
            local_tts: LocalTtsConfig::default(),
            usage: UsageConfig::default(),
        }
    }
}

/// alpha.109 明確允許的 Azure Speech public-cloud region identifier。
///
/// 不收任意字串：這個值會直接決定文字送到哪一個 host，所以打錯、
/// allowlist 以外的其他 Azure 區域、未來值或自訂 endpoint 都必須讓設定讀取
/// 失敗，不能安靜退回某個區域或擴大網路目的地。
/// serde 名稱是 Azure 的 stable region identifier，不是 UI 顯示名。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AzureTtsRegion {
    EastAsia,
    SoutheastAsia,
    JapanEast,
}

impl AzureTtsRegion {
    /// Azure API 與 TOML 共用的 canonical identifier。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::EastAsia => "eastasia",
            Self::SoutheastAsia => "southeastasia",
            Self::JapanEast => "japaneast",
        }
    }

    /// 帳號密鑰所屬區域的唯一 TTS host。
    pub fn host(self) -> String {
        format!("{}.tts.speech.microsoft.com", self.as_str())
    }

    /// Real-time text-to-speech 的固定 public-cloud endpoint。
    pub fn endpoint(self) -> String {
        format!("https://{}/cognitiveservices/v1", self.host())
    }
}

/// alpha.109 允許的三支繁體中文 Azure Neural voice。
///
/// 存的是 Azure API 的 canonical short name，而不是可變的翻譯標籤。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AzureTtsVoice {
    #[default]
    #[serde(rename = "zh-TW-HsiaoChenNeural")]
    HsiaoChen,
    #[serde(rename = "zh-TW-HsiaoYuNeural")]
    HsiaoYu,
    #[serde(rename = "zh-TW-YunJheNeural")]
    YunJhe,
}

impl AzureTtsVoice {
    /// Azure SSML `voice name` 與 TOML 共用的 canonical short name。
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HsiaoChen => "zh-TW-HsiaoChenNeural",
            Self::HsiaoYu => "zh-TW-HsiaoYuNeural",
            Self::YunJhe => "zh-TW-YunJheNeural",
        }
    }
}

/// 可選 Azure 雲端 TTS 的非密密設定。
///
/// `enabled = true` 只是使用者的偏好，不是出境許可；真正 request 仍必須同時
/// 持有 [`crate::consent::AzureTtsAllowed`]。`region = None` 是「還沒設好」，
/// 不可以由呼叫端猜一個預設區域。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AzureTtsConfig {
    pub enabled: bool,
    pub region: Option<AzureTtsRegion>,
    pub voice: AzureTtsVoice,
}

impl Default for AzureTtsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            region: None,
            voice: AzureTtsVoice::HsiaoChen,
        }
    }
}

/// 本機用量與公開重置看板。兩個開關彼此獨立；開看板不會打開本機讀取。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UsageConfig {
    pub public_status_enabled: bool,
    pub reset_reaction: bool,
    pub local_sessions_enabled: bool,
    /// 空字串 = 還沒指定。必須是絕對路徑才會讀；程式不補 `~` 或家目錄。
    pub local_sessions_dir: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UsagePublicStatusEnabled(bool);

impl UsagePublicStatusEnabled {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UsageResetReactionEnabled(bool);

impl UsageResetReactionEnabled {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct UsageLocalSessionsEnabled(bool);

impl UsageLocalSessionsEnabled {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

/// 設定頁的 Azure 開關和 Persona 本機聲音開關都是 bool，但接反的後果
/// 是「本機播放」和「允許一條雲端路徑」的差別，所以 IPC 邊界不傳裸 bool。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AzureTtsEnabled(bool);

impl AzureTtsEnabled {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

/// 可選本機 BreezyVoice 動態朗讀的非密密設定。
///
/// `enabled = true` 只是使用者的偏好。真正朗讀還要 loopback 健康檢查為
/// ready，而且不得改走 Azure 或系統 `localService`。目的地不進設定檔。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LocalTtsConfig {
    pub enabled: bool,
}

/// 設定頁的本機台灣語音開關。和 Azure／Persona 聲音開關同型別但接反後果
/// 完全不同，所以 IPC 不傳裸 bool。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LocalTtsEnabled(bool);

impl LocalTtsEnabled {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

/// Persona catalog 的穩定 ID。
///
/// 這 17 個值直接沿用 AI-Sister 素材庫的 canonical ID。設定檔、畫面與素材用同一個
/// 名字，避免再維護一張 alias 翻譯表，也讓選到的人和實際載入的素材不會接反。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PersonaId {
    #[default]
    Chatgpt,
    Claude,
    Gemini,
    Grok,
    Deepseek,
    Qwen,
    Mistral,
    Venice,
    Sakana,
    Perplexity,
    Glm,
    Kimi,
    Hunyuan,
    Minimax,
    Nemotron,
    Cohere,
    Mimo,
}

impl PersonaId {
    pub const ALL: [Self; 17] = [
        Self::Chatgpt,
        Self::Claude,
        Self::Gemini,
        Self::Grok,
        Self::Deepseek,
        Self::Qwen,
        Self::Mistral,
        Self::Venice,
        Self::Sakana,
        Self::Perplexity,
        Self::Glm,
        Self::Kimi,
        Self::Hunyuan,
        Self::Minimax,
        Self::Nemotron,
        Self::Cohere,
        Self::Mimo,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Chatgpt => "chatgpt",
            Self::Claude => "claude",
            Self::Gemini => "gemini",
            Self::Grok => "grok",
            Self::Deepseek => "deepseek",
            Self::Qwen => "qwen",
            Self::Mistral => "mistral",
            Self::Venice => "venice",
            Self::Sakana => "sakana",
            Self::Perplexity => "perplexity",
            Self::Glm => "glm",
            Self::Kimi => "kimi",
            Self::Hunyuan => "hunyuan",
            Self::Minimax => "minimax",
            Self::Nemotron => "nemotron",
            Self::Cohere => "cohere",
            Self::Mimo => "mimo",
        }
    }
}

/// 設定頁的三個 bool 長得一樣，但接反會改變完全不同的事。用不同 newtype 讓
/// `visible / motion / tap-lines` 的順序錯誤在編譯時就停下來，而不是靠欄位名祈禱。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonaVisible(bool);

impl PersonaVisible {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonaMotionEnabled(bool);

impl PersonaMotionEnabled {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonaTapLinesEnabled(bool);

impl PersonaTapLinesEnabled {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonaConsentReadAloud(bool);

impl PersonaConsentReadAloud {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }
    pub const fn get(self) -> bool {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonaVoiceEnabled(bool);

impl PersonaVoiceEnabled {
    pub const fn new(value: bool) -> Self {
        Self(value)
    }

    pub const fn get(self) -> bool {
        self.0
    }
}

/// 只屬於桌面表達層的 Persona 設定。
///
/// `voice_enabled` 是本機聲音的 fail-closed 開關。設定頁明確打開後，桌面才會在
/// trusted click 之下播放已驗證 fixed-pack 錄音，或明確標成 localService 的系統語音。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct PersonaConfig {
    pub enabled: bool,
    pub id: PersonaId,
    pub motion: bool,
    pub tap_lines: bool,
    pub voice_enabled: bool,
    pub consent_read_aloud: bool,
}

impl PersonaConfig {
    pub const fn consent_read_aloud(self) -> PersonaConsentReadAloud {
        PersonaConsentReadAloud::new(self.consent_read_aloud)
    }

    /// UI 邊界不要各自從同型別欄位拔裸 bool；getter 直接產生不同 newtype，
    /// 把「欄位名對、值拿錯」也變成編譯錯誤。
    pub const fn visible(self) -> PersonaVisible {
        PersonaVisible::new(self.enabled)
    }

    pub const fn motion_enabled(self) -> PersonaMotionEnabled {
        PersonaMotionEnabled::new(self.motion)
    }

    pub const fn tap_lines_enabled(self) -> PersonaTapLinesEnabled {
        PersonaTapLinesEnabled::new(self.tap_lines)
    }

    pub const fn voice_enabled(self) -> PersonaVoiceEnabled {
        PersonaVoiceEnabled::new(self.voice_enabled)
    }
}

impl Default for PersonaConfig {
    fn default() -> Self {
        Self {
            // 出廠就顯示素材庫裡的第一位角色；台詞只會在他明確點下角色
            // （原生 button 的 Enter／Space 也會產生 click）後出現。
            enabled: true,
            id: PersonaId::Chatgpt,
            motion: true,
            tap_lines: true,
            // 有本機 voice 不等於同意播放；使用者仍要在設定頁另外打開聲音。
            voice_enabled: false,
            consent_read_aloud: false,
        }
    }
}

/// 讀舊設定時先保留 `id` 的原始字串，才能分清楚「本來就是 ChatGPT」和
/// 「從已刪除的 neutral 遷移過來」。後者以前沒有語音，所以就算舊檔裡殘留
/// `voice_enabled = true`，也不能在換成真人物後突然開始播放。
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PersonaConfigOnDisk {
    enabled: bool,
    id: String,
    motion: bool,
    tap_lines: bool,
    voice_enabled: bool,
    consent_read_aloud: bool,
}

impl Default for PersonaConfigOnDisk {
    fn default() -> Self {
        let current = PersonaConfig::default();
        Self {
            enabled: current.enabled,
            id: "chatgpt".to_string(),
            motion: current.motion,
            tap_lines: current.tap_lines,
            voice_enabled: current.voice_enabled,
            consent_read_aloud: current.consent_read_aloud,
        }
    }
}

impl<'de> Deserialize<'de> for PersonaConfig {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        const CURRENT_IDS: &[&str] = &[
            "chatgpt",
            "claude",
            "gemini",
            "grok",
            "deepseek",
            "qwen",
            "mistral",
            "venice",
            "sakana",
            "perplexity",
            "glm",
            "kimi",
            "hunyuan",
            "minimax",
            "nemotron",
            "cohere",
            "mimo",
        ];

        let on_disk = PersonaConfigOnDisk::deserialize(deserializer)?;
        let migrated_from_neutral = on_disk.id == "neutral";
        let id = match on_disk.id.as_str() {
            "neutral" | "chatgpt" => PersonaId::Chatgpt,
            "claude" => PersonaId::Claude,
            "gemini" => PersonaId::Gemini,
            "grok" => PersonaId::Grok,
            "deepseek" => PersonaId::Deepseek,
            "qwen" => PersonaId::Qwen,
            "mistral" => PersonaId::Mistral,
            "venice" => PersonaId::Venice,
            "sakana" => PersonaId::Sakana,
            "perplexity" => PersonaId::Perplexity,
            "glm" => PersonaId::Glm,
            "kimi" => PersonaId::Kimi,
            "hunyuan" => PersonaId::Hunyuan,
            "minimax" => PersonaId::Minimax,
            "nemotron" => PersonaId::Nemotron,
            "cohere" => PersonaId::Cohere,
            "mimo" => PersonaId::Mimo,
            unknown => {
                return Err(serde::de::Error::unknown_variant(unknown, CURRENT_IDS));
            }
        };

        Ok(Self {
            enabled: on_disk.enabled,
            id,
            motion: on_disk.motion,
            tap_lines: on_disk.tap_lines,
            consent_read_aloud: on_disk.consent_read_aloud,
            voice_enabled: !migrated_from_neutral && on_disk.voice_enabled,
        })
    }
}

/// L2 解釋層。沒設定命令就一次都不呼叫。
///
/// 模型接法是 2026-08-21 定案：spawn 使用者已經裝好、已經登入的那支 CLI，
/// 不是 HTTP client，也不是本機推論引擎。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BrainConfig {
    /// CLI 可執行檔。空字串 = 沒設定 = 一次都不 spawn。
    pub command: String,
    /// 傳給那支 CLI 的參數。prompt 走 stdin，不在這裡。
    pub args: Vec<String>,
    /// 每日解釋預算。SPEC §5.1 預設 80。超過即靜默降級。
    ///
    /// `0` 的意思是「今天一張都不解釋」，不是「不限制」。
    pub daily_budget: u32,
    /// 併發槽數。SPEC §5.3 預設 4、上限 8。
    pub concurrency: u32,
    /// 審閱層每日呼叫預算。和解釋層的 80 次分開計。超過即靜默降級。
    ///
    /// `0` 的意思是「今天一輪都不審」，不是「不限制」。
    pub reviewer_daily_budget: u32,
}

impl Default for BrainConfig {
    fn default() -> Self {
        Self {
            command: String::new(),
            args: Vec::new(),
            daily_budget: 80,
            concurrency: 4,
            reviewer_daily_budget: 40,
        }
    }
}

impl BrainConfig {
    /// 有設定可執行檔才回 `Some`。空白不算設定。
    pub fn cli(&self) -> Option<(&str, &[String])> {
        let cmd = self.command.trim();
        if cmd.is_empty() {
            None
        } else {
            Some((cmd, &self.args))
        }
    }

    pub fn concurrency_slots(&self) -> u32 {
        self.concurrency
    }

    pub fn check(&self) -> anyhow::Result<()> {
        if !(1..=8).contains(&self.concurrency) {
            anyhow::bail!(
                "brain.concurrency 必須是 1 到 8（SPEC §5.3），實際是 {}。",
                self.concurrency
            );
        }
        Ok(())
    }
}

/// 螢幕分享/會議 app 的識別字（旁人畫面防線）。
///
/// 只收「開著就等於畫面在被分享或正在看別人畫面」的 app。
/// Slack 與 Discord 刻意不在此列：它們也能分享畫面，但那是偶爾的模式，
/// 而它們平時是主要的工作與對話場所。光憑 app 名稱分不出模式，
/// 把它們列進來等於讓整個工作日最重要的對話永遠不被記得——
/// 那個代價比防到的風險大得多。
/// 有兩條寫成 `xxx.exe` 而不是裸字根，那不是手滑：比對是子字串，而
/// `obs` 會命中 **Obsidian**、`teams` 會命中 **TeamSpeak**。兩個都是
/// 有人整天開著的程式，而命中的後果是「她在那個程式裡什麼都記不住」——
/// 一個沒有人選過的暫停。帶著 `.exe` 就把字根釘在檔名結尾上了。
/// 同一個形狀的另一半見 `sister-capture` 的 `browsers.rs`。
const SCREENSHARE_APPS: &[&str] = &[
    "zoom",
    "teams.exe",
    "ms-teams",
    "webex",
    "gotomeeting",
    "bluejeans",
    "obs.exe",
    "obs32",
    "obs64",
    "obs-studio",
    "streamlabs",
    "google meet",
    "skype",
    "anydesk",
    "teamviewer",
];

/// 需要網址來源證據的瀏覽器 app 字根。這份清單同時供 Windows UIA 與
/// clipboard source gate 使用；兩邊各抄一份會讓「畫面認得、剪貼簿不認得」
/// 變成一個安靜的漏擋。
pub const BROWSER_APP_ROOTS: &[&str] = &[
    "safari",
    "chrome",
    "msedge",
    "firefox",
    "brave",
    "vivaldi",
    "opera",
    "chromium",
    "arc",
    "zen",
    "librewolf",
    "waterfox",
    "floorp",
    "thorium",
    "iexplore",
];

pub fn app_is_browser(app_key: &str) -> bool {
    let app_key = app_key.to_ascii_lowercase();
    BROWSER_APP_ROOTS.iter().any(|root| {
        app_key.match_indices(root).any(|(at, _)| {
            app_key[..at]
                .chars()
                .next_back()
                .is_none_or(|c| !c.is_alphanumeric())
        })
    })
}

/// 她自己的桌面程式在三個平台上的 `app_key()`。整串相等才算。
pub const OWN_APP_KEYS: [&str; 3] = [
    "sister-desktop.exe",
    "sister-desktop",
    "com.ted-h.ai-sister",
];

/// `Exclusion::OwnWindow` 的 `reason()`。
pub const OWN_WINDOW_REASON: &str = "own window";

fn is_own_app_key(app_key: &str) -> bool {
    OWN_APP_KEYS.contains(&app_key)
}

/// 排除判定結果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exclusion {
    /// 可以擷取。
    Allowed,
    /// 不可擷取，附上人類看得懂的理由（會寫進 system_events 供稽核）。
    Blocked(String),
    /// 她自己的視窗在前景。不擷取，但這不是設定檔裡的規則。
    OwnWindow,
}

impl Exclusion {
    pub fn is_blocked(&self) -> bool {
        match self {
            Exclusion::Blocked(_) | Exclusion::OwnWindow => true,
            Exclusion::Allowed => false,
        }
    }

    pub fn reason(&self) -> Option<&str> {
        match self {
            Exclusion::Blocked(r) => Some(r),
            Exclusion::OwnWindow => Some(OWN_WINDOW_REASON),
            Exclusion::Allowed => None,
        }
    }
}

impl PrivacyConfig {
    /// 剪貼簿事件的來源 app 是獨立 privacy 前提。
    ///
    /// 使用者可能在 KeePass 複製後先切回 editor，recorder 下拍才看到
    /// sequence 變化。當前前景的 permit 不能代替「這份 bytes 從哪裡來」。
    pub fn check_clipboard_source(&self, source_app: Option<&str>) -> Exclusion {
        let Some(source_app) = source_app
            .map(str::trim)
            .filter(|source| !source.is_empty())
        else {
            return Exclusion::Blocked("clipboard source app unknown".to_string());
        };
        let app = source_app.to_ascii_lowercase();
        if is_own_app_key(&app) {
            return Exclusion::OwnWindow;
        }
        if self.pause_on_screenshare
            && SCREENSHARE_APPS
                .iter()
                .any(|candidate| app.contains(candidate))
        {
            return Exclusion::Blocked(format!("clipboard screenshare source: {app}"));
        }
        if self
            .excluded_apps
            .iter()
            .any(|pattern| app_pattern_matches(&pattern.to_ascii_lowercase(), &app))
        {
            return Exclusion::Blocked(format!("clipboard excluded source: {app}"));
        }
        // Win32 clipboard owner 只能證明 app，沒有 origin tab 的 URL/title。
        // 使用者可能在銀行頁複製後於下一拍前切回 editor；拿 editor 的當前
        // permit 替那份 bytes 背書會漏掉 URL 規則。能取得 origin URL 前，
        // 有任何 URL 規則時就保守丟棄 browser clipboard。
        if !self.excluded_urls.is_empty() && app_is_browser(&app) {
            return Exclusion::Blocked(format!("clipboard browser source URL unknown: {app}"));
        }
        Exclusion::Allowed
    }

    /// 依前景脈絡判斷這一刻能不能擷取。
    ///
    /// 這個函式是 capture 迴圈裡最先被呼叫的東西——它回 `Blocked` 或
    /// `OwnWindow` 時，連截圖都不會發生。
    pub fn check(&self, context: &crate::model::PrivacyContext) -> Exclusion {
        use crate::model::{BrowserUrlState, PrivacyContext, SensitiveFieldState};

        let (focus, sensitive_field, browser_url) = match context {
            PrivacyContext::Known {
                focus,
                sensitive_field,
                browser_url,
                ..
            } => (focus, *sensitive_field, browser_url),
            PrivacyContext::Unknown => {
                return Exclusion::Blocked("privacy context unavailable".to_string());
            }
        };

        // 她自己的視窗排在敏感欄前面：答案裡的電話不該再被記成一次新的
        // 「看到」。這條不進設定檔，`excluded_apps` 清空也擋。
        let app = focus.app_key();
        if is_own_app_key(&app) {
            return Exclusion::OwnWindow;
        }

        // 「問不出來」和「確定沒有」的後果不對稱：前者若被當成 clear，被寫下的
        // 秘密不會有任何症狀。因此 Unknown 要有自己的穩定稽核理由。
        match sensitive_field {
            SensitiveFieldState::Focused => {
                return Exclusion::Blocked("sensitive field focused".to_string());
            }
            SensitiveFieldState::Unknown => {
                return Exclusion::Blocked("sensitive field state unknown".to_string());
            }
            SensitiveFieldState::Clear => {}
        }

        // 只有真的量到位址列，才能聲稱 URL 排除規則已比對。
        // `NotApplicable` 不能只靠 backend 自律：即將加入的 Linux/macOS
        // backend 若把 Chrome 誤標成非瀏覽器，所有 URL 規則會安靜失效。
        // 中央 gate 再用同一份 browser classifier 核對：Unknown 一律擋；
        // 已知瀏覽器即使收到 NotApplicable 也擋。
        let url_unavailable = matches!(browser_url, BrowserUrlState::Unknown)
            || (matches!(browser_url, BrowserUrlState::NotApplicable) && app_is_browser(&app));
        if url_unavailable && !self.excluded_urls.is_empty() {
            return Exclusion::Blocked("browser URL state unknown".to_string());
        }

        if self.pause_on_screenshare && !app.is_empty() {
            for s in SCREENSHARE_APPS {
                if app.contains(s) {
                    return Exclusion::Blocked(format!("screenshare app: {app}"));
                }
            }
        }

        if !app.is_empty() {
            for pat in &self.excluded_apps {
                if app_pattern_matches(&pat.to_ascii_lowercase(), &app) {
                    return Exclusion::Blocked(format!("excluded app: {app}"));
                }
            }
        }

        // **講出是哪一條規則。** 上面兩個分支都把 app 名字寫進理由裡，這兩個
        // 以前只寫 `excluded url` / `excluded window title`——於是 `sister stats`
        // 事後只答得出「excluded url 擋了 812 段」，答不出那 812 段裡有 780 段
        // 是 `*password*` 吃掉的技術文件。
        //
        // 這正是那條規則的代價可以隱形這麼久的原因：稽核紀錄的工作就是讓排除
        // 看得見（DATA_INVENTORY 的原話是「沒有它，使用者無法驗證排除真的生效
        // 了」），而它漏掉了唯一能讓人採取行動的那個欄位。
        //
        // 寫進去的是**他自己設定檔裡的那一行**，不是網址、也不是標題——規則是
        // 他寫的，網址才是螢幕上的東西。這條界線就是這裡可以寫、上面不能寫
        // 整串網址的理由。
        if let Some(url) = focus.url.as_deref() {
            let url_lc = url.to_ascii_lowercase();
            for pat in &self.excluded_urls {
                if glob_match(&pat.to_ascii_lowercase(), &url_lc) {
                    return Exclusion::Blocked(format!("excluded url: {pat}"));
                }
            }
        }

        if let Some(title) = focus.window_title.as_deref() {
            let title_lc = title.to_ascii_lowercase();
            for pat in &self.excluded_titles {
                if glob_match(&pat.to_ascii_lowercase(), &title_lc) {
                    return Exclusion::Blocked(format!("excluded window title: {pat}"));
                }
            }
        }

        Exclusion::Allowed
    }
}

/// 讀起來正確、但**在真實輸入上不會命中**的網址規則。
///
/// 這條 lint 的存在是因為我們拿得到的網址不是使用者以為的那一個。
/// Windows 上唯一讀得到網址的地方是瀏覽器的網址列，而 Chromium 交出來的是
/// **給人看的縮寫版**：`kFormatUrlOmitHTTPS | kFormatUrlOmitTrivialSubdomains`
/// 會把 scheme 和 `www.` 拿掉。使用者看到網址列寫著 `mybank.com/login`，
/// 她照抄進設定檔的 `https://mybank.com/login` 就永遠不會命中。
///
/// 這正是本專案已經踩過三次的那個形狀：規則讀起來完全正確，但什麼都沒比對到，
/// 而且**少擋了不會有任何症狀**。所以寧可在 `doctor` 上吵一句。
///
/// 回傳 `(規則, 為什麼不會命中)`。
pub fn suspicious_url_rules(rules: &[String]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for rule in rules {
        let lc = rule.to_ascii_lowercase();
        // 去掉開頭的 `*` 再看，`*https://...*` 一樣有問題
        let bare = lc.trim_start_matches('*');
        if bare.starts_with("http://") || bare.starts_with("https://") {
            out.push((
                rule.clone(),
                "含 scheme：瀏覽器網址列交出來的字串已經把 `https://` 拿掉了，\
                 這條規則不會命中。把 scheme 刪掉即可"
                    .to_string(),
            ));
        } else if bare.starts_with("www.") {
            out.push((
                rule.clone(),
                "以 `www.` 開頭：網址列會省略 `www.`，這條規則不會命中。\
                 改成 `*` 開頭的子字串即可"
                    .to_string(),
            ));
        } else if !rule.contains('*') && !rule.is_empty() {
            out.push((
                rule.clone(),
                "沒有 `*`：網址規則是全字比對，整條網址要一字不差才會命中。\
                 多半應該寫成 `*關鍵字*`"
                    .to_string(),
            ));
        }
    }
    out
}

/// app 排除規則的比對。**不含 `*` 的樣式一律視為子字串。**
///
/// 因為使用者寫下 `keepassxc` 時，她的意思是「這個程式不要錄」，
/// 而不是「app 識別碼要恰好等於這九個字」。平台給的識別碼長什麼樣
/// 她不知道也不該知道：Windows 是 `keepassxc.exe`、macOS 是
/// `org.keepassxc.keepassxc`、Linux 是 `keepassxc`。用全字比對的話，
/// 同一條規則只在三個平台的其中一個生效——而且是靜默地不生效。
///
/// 副作用是可能多擋（`code` 會連 `vscode.exe` 一起擋掉）。這個方向的錯
/// 是「你以為會記的沒記到」，使用者看得見也改得掉；反過來的錯是
/// 「你以為擋住的其實一直在錄」，她永遠不會發現。兩者不對等。
pub fn app_pattern_matches(pattern: &str, app: &str) -> bool {
    if pattern.is_empty() {
        return false;
    }
    if pattern.contains('*') {
        glob_match(pattern, app)
    } else {
        app.contains(pattern)
    }
}

/// 極簡 glob：只支援 `*`（比對任意長度，含空字串）。
///
/// 刻意不引入 glob crate——規則是使用者手寫的，語法越小越不會寫錯。
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();

    // 標準的雙指標回溯法，O(n·m) 最壞但輸入都很短
    let (mut p, mut t) = (0usize, 0usize);
    let (mut star, mut backtrack) = (usize::MAX, 0usize);

    while t < txt.len() {
        if p < pat.len() && (pat[p] == txt[t]) {
            p += 1;
            t += 1;
        } else if p < pat.len() && pat[p] == '*' {
            star = p;
            backtrack = t;
            p += 1;
        } else if star != usize::MAX {
            p = star + 1;
            backtrack += 1;
            t = backtrack;
        } else {
            return false;
        }
    }

    while p < pat.len() && pat[p] == '*' {
        p += 1;
    }
    p == pat.len()
}

impl Config {
    /// 預設設定檔路徑。
    pub fn default_path() -> Option<PathBuf> {
        directories::ProjectDirs::from("com", "ted-h", "AI-Sister")
            .map(|d| d.config_dir().join("config.toml"))
    }

    /// 預設資料目錄（DB 與畫面檔）。
    pub fn default_data_dir() -> Option<PathBuf> {
        directories::ProjectDirs::from("com", "ted-h", "AI-Sister")
            .map(|d| d.data_dir().to_path_buf())
    }

    /// 資料庫檔案的位置。整份記憶就這一顆檔案——備份、加密、刪除都只有
    /// 一個對象。
    ///
    /// 這個決定本來寫在 `sister-cli` 的 `main.rs` 上。那時候只有一個執行檔，
    /// 「檔名叫什麼」由誰決定無所謂。桌面視窗出現之後就不是了：兩個執行檔
    /// 各自拼一次 `data_dir.join(...)`，哪天有人改了其中一個，症狀會是
    /// **她突然什麼都不記得**——而且兩邊各自都沒錯，只是打開了不同的檔案。
    pub fn db_path(data_dir: &Path) -> PathBuf {
        data_dir.join("sister.db")
    }

    /// 畫面檔的根目錄。
    ///
    /// 和上面那一則是同一個教訓的第二次。這個算式本來只寫在 `sister-cli` 的
    /// `prune` 裡，而現在桌面那邊也要刪畫面檔了（時間軸的「忘掉這一段」）。
    /// 兩邊各自 `join` 一次的話，症狀是**資料庫清乾淨了、截圖還躺在磁碟上**
    /// ——而且畫面會顯示成功，因為那幾列確實不見了。一個宣稱刪除卻沒刪的
    /// 功能，比沒有那個功能危險得多。
    pub fn frames_dir(data_dir: &Path) -> PathBuf {
        data_dir.join("frames")
    }

    /// 讀取設定；檔案不存在則回傳預設值（不自動寫檔）。
    pub fn load(path: &Path) -> anyhow::Result<Config> {
        Self::load_unlocked(path)
    }

    fn load_unlocked(path: &Path) -> anyhow::Result<Config> {
        if !path.exists() {
            return Ok(Config::default());
        }
        let read = || std::fs::read_to_string(path);
        // 掃毒、索引或編輯器可能不共用讀取、短暫開著設定檔。存檔的第一步就是這次讀取，
        // 和後面打開原檔那一步一樣，只對「別人開著」再等一下。
        #[cfg(windows)]
        let text = crate::retry::briefly(
            crate::retry::Budget::REPLACE,
            crate::retry::sharing_violation,
            read,
        )?;
        #[cfg(not(windows))]
        let text = read()?;
        Self::parse(&text)
    }

    /// 解開並檢查一份設定檔的內容。`load` 和 `reload` 共用這一段；檔案不在時
    /// 各自怎麼答，不在這裡。
    fn parse(text: &str) -> anyhow::Result<Config> {
        let cfg: Config = toml::from_str(text)?;
        cfg.retention.check()?;
        cfg.brain.check()?;
        cfg.gatekeeper.check()?;
        Ok(cfg)
    }

    /// **錄製中**重新讀設定檔。和 [`load`](Self::load) 回答的不是同一個問題。
    ///
    /// `load` 對「檔案不存在」回傳預設值，而那在**開機**時是對的：沒有設定檔
    /// 本來就跑預設。錄製途中照做就是一次隱私事故——
    ///
    /// 一個「先刪再寫」的編輯器（vim 的 `backupcopy=no`、VS Code 的原子存檔、
    /// 以及每一個 `mv new old`）只要被輪詢夾中一次，使用者整份 blocklist 就
    /// 被換成比它寬鬆的預設值，而畫面上只印一行「排除 0 個 app」。她會繼續
    /// 錄，錄的是他明確講過不要錄的那些東西。
    ///
    /// 所以這一支有三種答案，其中兩種都是「別動」。要回到預設值請寫一個空的
    /// 設定檔——那是一個看得見的動作。
    ///
    /// 規則放在 core 而不是留在 `windows_record` 那個迴圈裡，因為那個迴圈只
    /// 在 Windows 上編譯，開發機和 CI 都跑不到它。一條沒有人驗得到的隱私
    /// 規則，和沒有那條規則差別不大。
    pub fn reload(path: &Path) -> Reload {
        Self::reload_reading(path, |path| std::fs::read_to_string(path))
    }

    fn reload_reading(path: &Path, read: impl FnOnce(&Path) -> io::Result<String>) -> Reload {
        // 存在性和讀取分兩步，因為它們該講的話不一樣：「檔案不見了」要提醒他
        // 真想回預設值就放一個空檔，「讀不出來」要把 TOML 的錯印出來。
        if !path.exists() {
            return Reload::Missing;
        }
        // 兩步之間檔案可能被拿走，那時讀取回報的是「不在」。這裡自己讀、自己答，
        // 不繞回 `load`：它對不在的檔案回預設值。
        match read(path) {
            Ok(text) => match Self::parse(&text) {
                Ok(fresh) => Reload::Fresh(Box::new(fresh)),
                Err(e) => Reload::Broken(format!("{e:#}")),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => Reload::Missing,
            Err(error) => Reload::Broken(error.to_string()),
        }
    }

    /// 寫回設定檔。
    ///
    /// 出門也檢查一次，用的是 `load` 那同一條規則：設定頁存下一份自己讀不
    /// 回來的檔案，症狀會是**下一次開機她整個起不來**，而使用者手上只有一句
    /// 「我剛剛改了保留天數」。擋在寫入之前，錯誤訊息還指得到那個輸入框。
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let _lock = ConfigWriteLock::acquire(path)?;
        self.save_unlocked(path)
    }

    /// 在同一把跨行程鎖裡重讀、修改、驗證與寫回。設定頁有多個各自只改一格的
    /// command；少了這條 transaction，兩個同時到達的「先讀再改再寫」會各自
    /// 把另一個較新的欄位蓋回舊值。
    pub fn update<T>(
        path: &Path,
        change: impl FnOnce(&mut Config) -> anyhow::Result<T>,
    ) -> anyhow::Result<(Config, T)> {
        Self::update_inner(path, false, change)
    }

    /// 同上，但呼叫者明確要求「不存在」是錯誤，不可以拿 defaults 建一份。
    pub fn update_existing<T>(
        path: &Path,
        change: impl FnOnce(&mut Config) -> anyhow::Result<T>,
    ) -> anyhow::Result<(Config, T)> {
        Self::update_inner(path, true, change)
    }

    fn update_inner<T>(
        path: &Path,
        must_exist: bool,
        change: impl FnOnce(&mut Config) -> anyhow::Result<T>,
    ) -> anyhow::Result<(Config, T)> {
        let _lock = ConfigWriteLock::acquire(path)?;
        if must_exist && !path.exists() {
            anyhow::bail!("找不到設定檔：{}", path.display());
        }
        let mut config = Self::load_unlocked(path)?;
        let value = change(&mut config)?;
        config.save_unlocked(path)?;
        Ok((config, value))
    }

    fn save_unlocked(&self, path: &Path) -> anyhow::Result<()> {
        self.retention.check()?;
        self.brain.check()?;
        self.gatekeeper.check()?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self)?;
        write_config(path, |file| file.write_all(body.as_bytes())).map_err(Unsaved::into_error)
    }

    /// 設定頁只改 `[brain] command` / `args`。沒畫出來的欄位原封不動。
    ///
    /// 每日預算、併發、審閱預算有 [`BrainConfig::check`] 在守（concurrency
    /// 1..=8），而且改錯了的後果是悄悄降級，不是看得見的東西——所以那一頁
    /// 故意沒畫。從頭組一份 `BrainConfig { command, args, ..Default::default() }`
    /// 會把它們重設成 80 / 4 / 40；這支函式存在的理由就是讓那件事編得出來
    /// 也跑不過測試。
    pub fn set_brain_cli_from_page(&mut self, command: String, args: Vec<String>) {
        self.brain.command = command;
        self.brain.args = args;
    }

    /// 設定頁能改的 Persona 四格。未露出的 `voice_enabled` 原封不動。
    ///
    /// 聲音需要另一道素材權利／同意邊界；只是換字母或關動畫，不能順手把那道
    /// 選擇打開或重設。收成一個函式，讓 desktop 不必重建整份 `PersonaConfig`。
    pub fn set_persona_from_page(
        &mut self,
        visible: PersonaVisible,
        id: PersonaId,
        motion: PersonaMotionEnabled,
        tap_lines: PersonaTapLinesEnabled,
    ) {
        self.shell.persona.enabled = visible.get();
        self.shell.persona.id = id;
        self.shell.persona.motion = motion.get();
        self.shell.persona.tap_lines = tap_lines.get();
    }

    /// 素材管理卡上的聲音選擇獨立立即存檔。它不能混進設定頁那份長 payload：
    /// 一扇開很久的設定頁若拿舊值一起送回來，會把剛關掉的聲音重新打開。
    pub fn set_persona_voice_from_page(&mut self, enabled: PersonaVoiceEnabled) {
        self.shell.persona.voice_enabled = enabled.get();
    }

    pub fn set_consent_read_aloud(&mut self, enabled: PersonaConsentReadAloud) {
        self.shell.persona.consent_read_aloud = enabled.get();
    }

    /// Azure TTS 設定頁的三格一起存，但不重建 `ShellConfig`，所以當下
    /// 沒畫在這張卡上的 Persona／熱鍵／developer mode 都不會被舊頁面重設。
    pub fn set_azure_tts_from_page(
        &mut self,
        enabled: AzureTtsEnabled,
        region: Option<AzureTtsRegion>,
        voice: AzureTtsVoice,
    ) {
        self.shell.azure_tts = AzureTtsConfig {
            enabled: enabled.get(),
            region,
            voice,
        };
    }

    /// 本機台灣語音開關立即存檔；不重建 `ShellConfig`，所以 Persona／Azure／熱鍵
    /// 不會被一扇開很久的設定頁蓋掉。
    pub fn set_local_tts_from_page(&mut self, enabled: LocalTtsEnabled) {
        self.shell.local_tts = LocalTtsConfig {
            enabled: enabled.get(),
        };
    }

    /// 用量卡獨立立即存檔，不重建整份 `ShellConfig`。
    pub fn set_usage_from_page(
        &mut self,
        public_status: UsagePublicStatusEnabled,
        reset_reaction: UsageResetReactionEnabled,
        local_sessions: UsageLocalSessionsEnabled,
        local_sessions_dir: String,
    ) {
        self.shell.usage = UsageConfig {
            public_status_enabled: public_status.get(),
            reset_reaction: reset_reaction.get(),
            local_sessions_enabled: local_sessions.get(),
            local_sessions_dir,
        };
    }
}

/// 沿用原本 `std::fs::write` 的行為：跟到連結指向的檔案，目標還不存在也能建立。
/// 直接 rename 到連結上會把連結本身換掉。寫鎖仍留在呼叫端指定的路徑旁。
fn config_destination(path: &Path) -> io::Result<(PathBuf, Option<File>)> {
    let mut path = path.to_owned();
    for _ in 0..=40 {
        match path.symlink_metadata() {
            Ok(meta) if meta.is_symlink() => path = path.with_file_name(path.read_link()?),
            Ok(meta) if meta.is_file() => {
                // 即使目錄可寫，也不能靠換檔繞過原設定檔的寫入權限。
                let open = || OpenOptions::new().write(true).open(&path);
                #[cfg(windows)]
                let original = crate::retry::briefly(
                    crate::retry::Budget::REPLACE,
                    crate::retry::sharing_violation,
                    open,
                )?;
                #[cfg(not(windows))]
                let original = open()?;
                return Ok((path, Some(original)));
            }
            Ok(_) => return Err(io::ErrorKind::InvalidInput.into()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((path, None)),
            Err(error) => return Err(error),
        }
    }
    Err(io::ErrorKind::InvalidInput.into())
}

/// 存檔沒有完成時，設定檔現在的樣子。
#[derive(Debug)]
enum Unsaved {
    /// 原檔沒有被動到。
    Untouched(io::Error),
    /// 就地改寫到一半；檔案可能不完整。
    #[cfg_attr(not(unix), allow(dead_code))]
    Interrupted(io::Error),
}

impl Unsaved {
    fn into_error(self) -> anyhow::Error {
        match self {
            Self::Untouched(error) => {
                anyhow::Error::new(error).context("設定沒有儲存，原設定沒有改變")
            }
            Self::Interrupted(error) => {
                anyhow::Error::new(error).context("設定沒有存完，設定檔已經被改寫")
            }
        }
    }
}

/// 存檔用的暫存檔：和設定檔同一個目錄，`.config-` 接 32 個小寫十六進位字，`.tmp` 結尾。
fn temp_path(destination: &Path, nonce: u128) -> PathBuf {
    destination.with_file_name(format!(".config-{nonce:032x}.tmp"))
}

/// 這個名字是不是 [`temp_path`] 取的。
fn is_temp_name(name: &std::ffi::OsStr) -> bool {
    name.to_str()
        .and_then(|name| name.strip_prefix(".config-"))
        .and_then(|rest| rest.strip_suffix(".tmp"))
        .is_some_and(|hex| {
            hex.len() == 32 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// 一次存檔連重試在內不到一秒；放了這麼久的暫存檔不會是哪一次還在進行的存檔。
const ABANDONED_TEMP_AGE: std::time::Duration = std::time::Duration::from_secs(60);

/// 清掉之前的存檔沒清掉的暫存檔。只認 [`temp_path`] 取的名字；刪不掉就留著，
/// 不擋這次存檔。
fn sweep_abandoned_temps(destination: &Path) {
    let dir = match destination.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !is_temp_name(&entry.file_name()) {
            continue;
        }
        let abandoned = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age >= ABANDONED_TEMP_AGE);
        if abandoned {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// 存檔沒有完成時刪掉這次的暫存檔。回報的是寫入為什麼沒完成，刪不掉不蓋過那個原因。
/// Windows 上剛寫完的檔案可能還被掃毒或索引握著，和換檔一樣等它一下；還是刪不掉的，
/// 之後的存檔會清（[`sweep_abandoned_temps`]）。
fn discard_temp(temp: &Path) {
    let remove = || std::fs::remove_file(temp);
    #[cfg(windows)]
    let _ = crate::retry::briefly(
        crate::retry::Budget::REPLACE,
        crate::retry::held_by_another_process,
        remove,
    );
    #[cfg(not(windows))]
    let _ = remove();
}

fn write_config(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), Unsaved> {
    let (destination, original) = config_destination(path).map_err(Unsaved::Untouched)?;
    sweep_abandoned_temps(&destination);
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce)
        .map_err(|error| Unsaved::Untouched(io::Error::other(error.to_string())))?;
    let temp = temp_path(&destination, u128::from_ne_bytes(nonce));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if original.is_some() {
        use std::os::unix::fs::OpenOptionsExt;
        // 內容寫進去之前先收到只有自己能讀，再照原檔的權限放開。
        options.mode(0o600);
    }
    let opened = options.open(&temp);
    #[cfg(unix)]
    let (opened, original) = match (opened, original) {
        // 這個目錄不讓我們放新檔，原檔卻寫得進去：改寫原檔。
        (Err(error), Some(original)) if error.kind() == io::ErrorKind::PermissionDenied => {
            return rewrite_in_place(original, write);
        }
        other => other,
    };
    let mut file = opened.map_err(Unsaved::Untouched)?;
    #[cfg(unix)]
    let original = match original {
        Some(original) => match carried_by_replacement(&original, &file) {
            Ok(true) => Some(original),
            // 換檔帶不走的東西留在原檔上，所以改寫原檔。
            Ok(false) => {
                drop(file);
                discard_temp(&temp);
                return rewrite_in_place(original, write);
            }
            Err(error) => {
                drop(file);
                discard_temp(&temp);
                return Err(Unsaved::Untouched(error));
            }
        },
        None => None,
    };
    let result = (|| {
        #[cfg(unix)]
        if let Some(original) = &original {
            file.set_permissions(original.metadata()?.permissions())?;
        }
        // 換檔之前放掉原檔的 handle。
        drop(original);
        write(&mut file)?;
        file.flush()?;
        file.sync_all()?;
        drop(file);
        // 換檔是最後一步。成功後不能再回報「原設定沒有改變」。
        let replace = || std::fs::rename(&temp, &destination);
        // 掃毒與索引服務會短暫打開剛寫完的檔案。
        #[cfg(windows)]
        return crate::retry::briefly(
            crate::retry::Budget::REPLACE,
            crate::retry::held_by_another_process,
            replace,
        );
        #[cfg(not(windows))]
        replace()
    })();
    if result.is_err() {
        discard_temp(&temp);
    }
    result.map_err(Unsaved::Untouched)
}

/// 誰擁有這個檔案。
#[cfg(unix)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Owner {
    uid: u32,
    gid: u32,
}

#[cfg(unix)]
impl Owner {
    fn of(metadata: &std::fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self {
            uid: metadata.uid(),
            gid: metadata.gid(),
        }
    }
}

/// 換上去的新檔只帶得走權限位元。原檔另有名字、擁有者或群組不同、或掛著 ACL 時，
/// 換檔會讓能讀寫它的人跟著變。新檔從目錄的預設 ACL 繼承到一份時也一樣：
/// 原檔沒有的那幾筆，換上去就多了。
#[cfg(unix)]
fn carried_by_replacement(original: &File, replacement: &File) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let metadata = original.metadata()?;
    Ok(replacement_carries(
        metadata.nlink(),
        Owner::of(&metadata),
        Owner::of(&replacement.metadata()?),
        has_acl(original) || has_acl(replacement),
    ))
}

#[cfg(unix)]
fn replacement_carries(
    links: u64,
    original: Owner,
    replacement: Owner,
    either_has_acl: bool,
) -> bool {
    links == 1 && original == replacement && !either_has_acl
}

/// 問不出來就當成有：寧可改寫原檔，也不要換掉一份可能掛著 ACL 的檔案。
#[cfg(target_os = "linux")]
fn has_acl(file: &File) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: 只問長度，沒有交出緩衝區；名稱是以 NUL 結尾的常數。
    let size = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            c"system.posix_acl_access".as_ptr(),
            std::ptr::null_mut(),
            0,
        )
    };
    let error = (size < 0).then(|| io::Error::last_os_error().raw_os_error());
    acl_answer(error)
}

/// `None` 是查到了；`Some(errno)` 是查詢失敗的原因。只有「沒有這個屬性」和
/// 「這個檔案系統沒有 ACL」算沒有。
#[cfg(target_os = "linux")]
fn acl_answer(error: Option<Option<i32>>) -> bool {
    !matches!(error, Some(Some(libc::ENODATA | libc::ENOTSUP)))
}

#[cfg(all(unix, not(target_os = "linux")))]
fn has_acl(_file: &File) -> bool {
    false
}

/// alpha.171 以前的寫法：同一個 inode，擁有者、ACL 與其他名字都留著。
///
/// 從頭蓋過去，寫完才把舊檔多出來的尾巴切掉；不先清空。空檔是合法的設定，
/// 錄製中重讀到它，排除清單會整份換成預設值。這條路仍然不是一次換上：寫到一半時
/// 讀的人可能讀到新舊接在一起的一份。
/// 一個位元組都還沒寫就失敗，原設定沒有動；寫進去之後才出的錯不能再這樣說。
#[cfg(unix)]
fn rewrite_in_place(
    mut file: File,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), Unsaved> {
    use std::io::Seek;
    if let Err(error) = write(&mut file) {
        // 位置還在開頭就是什麼都沒寫進去；問不到位置時不能這樣說。
        return Err(match file.stream_position() {
            Ok(0) => Unsaved::Untouched(error),
            _ => Unsaved::Interrupted(error),
        });
    }
    file.stream_position()
        .and_then(|end| file.set_len(end))
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
        .map_err(Unsaved::Interrupted)
}

/// 寫鎖放在 config 的 sibling；檔案本身可被 truncate/recreate，鎖不能跟著 inode
/// 換掉。handle drop 會由作業系統釋放鎖，crash 不會留下永遠卡住的 owner。
struct ConfigWriteLock {
    _file: File,
}

impl ConfigWriteLock {
    fn acquire(path: &Path) -> anyhow::Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| anyhow::anyhow!("設定檔沒有 parent：{}", path.display()))?;
        std::fs::create_dir_all(parent)?;
        let mut name = path
            .file_name()
            .map(OsString::from)
            .ok_or_else(|| anyhow::anyhow!("設定檔沒有檔名：{}", path.display()))?;
        name.push(".write-lock");
        let lock_path = parent.join(name);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = match options.open(&lock_path) {
            Ok(file) => file,
            // 這個目錄放不了鎖檔：鎖設定檔本身。放不了新檔的目錄裡也換不了檔，
            // 被鎖住的就是接下來原地改寫的那一份。
            #[cfg(unix)]
            Err(error)
                if error.kind() == io::ErrorKind::PermissionDenied && !lock_path.exists() =>
            {
                match OpenOptions::new().read(true).write(true).open(path) {
                    Ok(file) => file,
                    Err(_) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        };
        FileExt::lock(&file)?;
        Ok(Self { _file: file })
    }
}

/// [`Config::reload`] 的三種答案。**兩種都是「別動」**。
///
/// 沒有第四種「回到預設值」。預設值比任何一份使用者自訂的 blocklist 都寬鬆，
/// 所以任何「我看不懂，那就用預設吧」的路徑，都是一條把保護悄悄拿掉的路徑。
#[derive(Debug)]
pub enum Reload {
    /// 讀到了新的一份，換上去。
    ///
    /// `Box` 是因為 `Config` 比另外兩個變體大得多，不裝箱的話整個 enum 都得
    /// 跟著它變大（clippy 的 `large_enum_variant` 會念）。
    Fresh(Box<Config>),
    /// 檔案不在。**不是**「請用預設值」——多半是編輯器正在先刪再寫。
    Missing,
    /// 讀得到但解不開（TOML 壞了、或保留天數是 0）。維持原樣，把錯講出來。
    Broken(String),
}

impl RetentionConfig {
    /// 保留天數不可以是 0，而且畫面不可以想活得比文字久。
    ///
    /// 0 在很多工具裡是「不限制」（logrotate、journald 的 `MaxRetentionSec`、
    /// docker 的 log opts 都是這個意思），而在這裡它代表的正好相反：**下一次
    /// 整理就把那些東西全部刪掉**。整理在每次 `sister record` 開始時自動跑一
    /// 次，所以打錯這個數字的代價是「她開始錄的那一刻，之前記得的全部消失」
    /// ——沒有確認、沒有回收桶、沒有任何一行輸出說發生過這件事。
    ///
    /// 兩種讀法都很合理，所以不猜。擋下來，把兩種都講出來，讓他自己選。
    pub fn check(&self) -> anyhow::Result<()> {
        for (days, field, what) in [
            (self.text_days, "text_days", "文字、事實、事件和題庫"),
            (self.frames_days, "frames_days", "畫面檔"),
        ] {
            if days == 0 {
                anyhow::bail!(
                    "retention.{field} 不能是 0。\n\
                     0 在有些工具裡是「不限制」，但在這裡它的意思是「下一次整理就把{what}全部刪掉」\
                     ——而整理在每次 `sister record` 開始時會自動跑一次。\n\
                     想留久一點就寫一個大的數字（36500 大約是 100 年）；\
                     真的想每天清空就寫 1。"
                );
            }
        }
        // 「圖留久一點、字早點清掉」是一個很合理的願望，而且設定頁把這兩格
        // 畫成互相獨立的——但它在這個資料結構裡**表達不出來**。
        //
        // `frames` 那一列就是指向 PNG 的唯一一根指標。整理的第一段（見
        // `retention.rs` 的「整列消失」）按 `text_days` 把整列刪掉，而刪列
        // 之前一定要先刪檔，否則磁碟上會留下一張沒有任何東西指得到的螢幕
        // 截圖——那正是這個專案最不能接受的東西。
        //
        // 所以 `frames_days > text_days` 的實際壽命是 `min(兩者)`：PNG 在第
        // 30 天消失，而設定頁上那一格寫著 3650、旁邊的說明還寫著「天後刪掉
        // PNG，但上面的字留著」。三個地方講三件事，只有磁碟是對的。
        //
        // 擋下來，而不是默默照 min 跑：他要的東西這裡給不了，那就要說。
        if self.frames_days > self.text_days {
            anyhow::bail!(
                "retention.frames_days（{}）不能大於 text_days（{}）。\n\
                 畫面檔沒有辦法活得比它自己那一列久——那一列就是指向 PNG 的唯一一根指標，\
                 它被刪掉的時候 PNG 一定得跟著走，不然磁碟上會留下一張沒有任何東西指得到的截圖。\n\
                 所以這組數字實際上的意思是「兩個都只留 {} 天」。\n\
                 想讓畫面留 {} 天，就把 text_days 也調到至少 {}；\
                 想讓字留久、圖早點清掉，那才是 frames_days 要調小。",
                self.frames_days,
                self.text_days,
                self.text_days,
                self.frames_days,
                self.frames_days,
            );
        }
        Ok(())
    }
}

#[cfg(test)]
mod url_rule_lint_tests {
    use super::*;

    /// 使用者從網址列抄下來的東西會長這樣，而她抄的時候會補上 scheme。
    #[test]
    fn a_rule_with_a_scheme_is_flagged() {
        let bad = vec!["https://mybank.com/login".to_string()];
        let found = suspicious_url_rules(&bad);
        assert_eq!(found.len(), 1, "含 scheme 的規則沒被抓出來");
        assert!(found[0].1.contains("scheme"));
    }

    #[test]
    fn a_wildcarded_scheme_is_still_flagged() {
        let found = suspicious_url_rules(&["*https://mybank.com*".to_string()]);
        assert_eq!(found.len(), 1, "前面加了 * 就漏掉了");
    }

    #[test]
    fn a_www_prefix_is_flagged() {
        let found = suspicious_url_rules(&["www.mybank.com".to_string()]);
        assert_eq!(found.len(), 1);
        assert!(found[0].1.contains("www."));
    }

    /// 沒有 `*` 的網址規則是全字比對，幾乎不可能命中一整條真實網址。
    #[test]
    fn a_bare_substring_without_wildcards_is_flagged() {
        let found = suspicious_url_rules(&["mybank.com".to_string()]);
        assert_eq!(found.len(), 1);
        assert!(found[0].1.contains('*'));
    }

    /// 反面對照：這條 lint 不可以對正確的規則亂叫，否則使用者會學會無視它。
    #[test]
    fn well_formed_rules_are_left_alone() {
        let good = vec![
            "*cathaybk.com*".to_string(),
            "*/login*".to_string(),
            "*accounts.google.com*".to_string(),
        ];
        assert!(
            suspicious_url_rules(&good).is_empty(),
            "對正確的規則誤報：{:?}",
            suspicious_url_rules(&good)
        );
    }

    /// **我們自己的預設值必須通過這條 lint。**
    ///
    /// 這一條比上面所有測試都重要：預設清單是絕大多數使用者唯一會用到的
    /// 保護，而它出錯的方式是安靜的。如果哪天有人往預設值裡加了一條
    /// `https://...`，這裡會立刻紅。
    #[test]
    fn our_own_defaults_would_actually_match_something() {
        let defaults = PrivacyConfig::default().excluded_urls;
        assert!(!defaults.is_empty(), "預設清單空了，這個測試就沒有意義");
        let bad = suspicious_url_rules(&defaults);
        assert!(
            bad.is_empty(),
            "預設的網址規則裡有寫了也不會生效的：{bad:#?}"
        );
    }

    /// THREAT_MODEL 說「每一條規則都必須有測試證明它在真實的識別碼形狀下
    /// 會命中」。在這條測試之前，那句話沒有任何東西在執行。
    ///
    /// 既有的測試各自舉了幾個網址當例子，加起來大概碰到 16 條裡的一半；
    /// `our_own_defaults_would_actually_match_something` 只擋得住**語法上**
    /// 就註定不會命中的規則（帶 scheme、帶 www.）。兩個都攔不住這一種：
    ///
    ///     "*cathybk.com*"      ← 少一個 a
    ///
    /// 它語法完全正確、`suspicious_url_rules` 一聲不吭、沒有任何既有測試
    /// 舉的例子會碰到它。使用者看到的是「✓ 17 條規則」。
    /// **規則的數量從來不是問題，規則會不會命中才是**——而數量是唯一被
    /// 印出來的那個數字。
    ///
    /// 所以這裡強制一條規則配一個證人，而且兩邊都不准有多的：加規則不補
    /// 證人會紅，刪規則忘了刪證人也會紅。
    #[test]
    fn every_default_url_rule_is_demonstrated_by_a_real_url() {
        // 證人一律寫成**縮寫版**——那是 Chromium 位址列真正交出來的形狀
        // （見 `uia.rs` 模組說明）。拿完整網址當證人會讓這張表在一個
        // 我們實際上拿不到的字串上通過。
        const WITNESSES: &[(&str, &str)] = &[
            ("*onlinebanking*", "hsbc.com.tw/onlinebanking/logon"),
            ("*netbank*", "netbank.example.com/transfer"),
            ("*ebank*", "ebank.megabank.com.tw/"),
            ("*/ib/*", "cathaybk.com.tw/ib/login"),
            ("*cathaybk.com*", "cathaybk.com.tw/mybank"),
            ("*esunbank.com*", "esunbank.com.tw/ib/home"),
            ("*ctbcbank.com*", "ctbcbank.com/twrbo/zh_tw"),
            ("*bot.com.tw*", "bot.com.tw/tw/personal-banking"),
            ("*taishinbank.com*", "taishinbank.com.tw/TSB/personal"),
            ("*firstbank.com.tw*", "firstbank.com.tw/sites/fcb/index"),
            ("*megabank.com.tw*", "megabank.com.tw/personal/deposit"),
            ("*accounts.google.com*", "accounts.google.com/signin/v2"),
            (
                "*login.microsoftonline.com*",
                "login.microsoftonline.com/common/oauth2",
            ),
            ("*password*", "github.com/settings/password"),
            ("*/signin*", "example.com/signin?next=/"),
            ("*/login*", "app.example.com/login?next=/"),
        ];

        let rules = PrivacyConfig::default().excluded_urls;

        // 兩邊必須完全對得起來。少了證人代表有規則沒有被證明過；
        // 多了證人代表這張表在替一條已經不存在的規則作證。
        let named: std::collections::BTreeSet<&str> =
            WITNESSES.iter().map(|(rule, _)| *rule).collect();
        let actual: std::collections::BTreeSet<&str> = rules.iter().map(String::as_str).collect();
        assert_eq!(
            actual, named,
            "預設規則和證人對不起來。新增一條規則就要補一個\
             「真的長這樣的網址」證明它會命中，不然它可能是個錯字"
        );

        for (rule, witness) in WITNESSES {
            // 關鍵是**指名道姓**：不能只問「這個網址有沒有被擋下來」。
            // `*password*` 幾乎什麼登入頁都吃得到，所以一個給 `*/login*`
            // 寫的證人很可能是被別條順手擋掉的——那樣的話這條規則就算
            // 拼錯了，測試照樣是綠的。
            assert!(
                glob_match(&rule.to_ascii_lowercase(), witness),
                "規則 {rule} 擋不下 {witness}——它自己舉的例子它都碰不到"
            );
        }
    }

    /// 另外三份預設清單，同一個要求。
    ///
    /// 網址那條寫完之後回頭看，其他三份清單的破口一模一樣，而且更大：
    /// 既有測試碰過的是 app 9 條裡的 7 條、標題 4 條裡的 3 條、會議 app
    /// **13 條裡的 5 條**。沒被碰到的那些之中包括 `gnome-keyring`、
    /// `seahorse`、`*private browsing*`、`anydesk`、`skype`——每一條都
    /// 可能已經是錯的，而 `doctor` 照樣把它們算進「N 條規則」裡。
    #[test]
    fn every_other_default_rule_is_demonstrated_too() {
        // app 是子字串比對（見 `app_pattern_matches`），所以證人寫成
        // 真實的執行檔名／bundle id，不是規則自己。
        const APPS: &[(&str, &str)] = &[
            ("keepassxc", "keepassxc.exe"),
            ("keepass", "KeePass.exe"),
            ("1password", "1Password.exe"),
            ("bitwarden", "Bitwarden.exe"),
            ("dashlane", "dashlane.exe"),
            ("lastpass", "LastPass.exe"),
            ("enpass", "Enpass.exe"),
            ("gnome-keyring", "gnome-keyring-daemon"),
            ("seahorse", "org.gnome.seahorse.Application"),
        ];
        const TITLES: &[(&str, &str)] = &[
            ("*password*", "change password — github"),
            ("*密碼*", "變更密碼"),
            ("*private browsing*", "private browsing — mozilla firefox"),
            ("*無痕*", "無痕視窗"),
        ];
        const MEETINGS: &[(&str, &str)] = &[
            ("zoom", "Zoom.exe"),
            ("teams.exe", "Teams.exe"),
            ("ms-teams", "ms-teams.exe"),
            ("webex", "webexmta.exe"),
            ("gotomeeting", "gotomeeting.exe"),
            ("bluejeans", "bluejeans.exe"),
            ("obs.exe", "obs.exe"),
            ("obs32", "obs32.exe"),
            ("obs64", "obs64.exe"),
            ("obs-studio", "obs-studio.exe"),
            ("streamlabs", "streamlabs obs.exe"),
            ("google meet", "google meet.exe"),
            ("skype", "Skype.exe"),
            ("anydesk", "AnyDesk.exe"),
            ("teamviewer", "TeamViewer.exe"),
        ];

        let cfg = PrivacyConfig::default();
        let same = |label: &str, rules: Vec<String>, table: &[(&str, &str)]| {
            let named: std::collections::BTreeSet<String> =
                table.iter().map(|(r, _)| (*r).to_string()).collect();
            let actual: std::collections::BTreeSet<String> = rules.into_iter().collect();
            assert_eq!(
                actual, named,
                "{label} 的預設清單和證人對不起來——加了規則就要補一個證人"
            );
        };

        same("excluded_apps", cfg.excluded_apps.clone(), APPS);
        same("excluded_titles", cfg.excluded_titles.clone(), TITLES);
        same(
            "SCREENSHARE_APPS",
            SCREENSHARE_APPS.iter().map(|s| s.to_string()).collect(),
            MEETINGS,
        );

        // app 與會議 app 都走小寫子字串，證人要先降成小寫再比——
        // `check()` 就是這樣做的（`focus.app_key()`）。
        for (rule, witness) in APPS {
            assert!(
                app_pattern_matches(rule, &witness.to_ascii_lowercase()),
                "app 規則 {rule} 碰不到它自己舉的例子 {witness}"
            );
        }
        for (rule, witness) in MEETINGS {
            assert!(
                witness.to_ascii_lowercase().contains(rule),
                "會議 app 規則 {rule} 碰不到它自己舉的例子 {witness}"
            );
        }
        for (rule, witness) in TITLES {
            assert!(
                glob_match(&rule.to_ascii_lowercase(), &witness.to_ascii_lowercase()),
                "標題規則 {rule} 碰不到它自己舉的例子 {witness}"
            );
        }
    }

    /// 證人只證明規則「碰得到該碰的」，證明不了它「不碰不該碰的」。
    ///
    /// 這條補的就是另外那一半。實際踩到的：`obs` 是子字串，於是
    /// **Obsidian** 每次跳到前景都被當成在分享螢幕，整段時間一個字都不記；
    /// `teams` 同理命中 **TeamSpeak**。兩個都是會開一整天的程式，而症狀是
    /// 「她在那裡面什麼都記不住」——一個沒有人選過的暫停，而且畫面上
    /// 只會顯示成一個沒有解釋的排除次數。
    ///
    /// 螢幕分享這份清單的取捨跟別的不一樣：漏掉一個會錄到**別人的畫面**，
    /// 所以預設要寬。但「寬」必須是選出來的，不是某個字根剛好短。
    #[test]
    fn everyday_apps_are_not_mistaken_for_screen_sharing() {
        let cfg = PrivacyConfig::default();
        for innocent in [
            "obsidian.exe",  // `obs` 的受害者
            "teamspeak.exe", // `teams` 的受害者
            "code.exe",
            "explorer.exe",
            "slack.exe", // 能分享螢幕，但刻意不列（見 SCREENSHARE_APPS 說明）
            "discord.exe",
        ] {
            let verdict = cfg.check(&PrivacyContext::known(
                FocusSnapshot {
                    app_id: Some(innocent.into()),
                    ..Default::default()
                },
                SensitiveFieldState::Clear,
                BrowserUrlState::NotApplicable,
            ));
            assert!(
                !verdict.is_blocked(),
                "{innocent} 被擋掉了（{:?}）——等於在它前景時什麼都不記",
                verdict.reason()
            );
        }
    }

    /// Chromium 交出來的是縮寫版網址。預設規則必須在**那個**形狀上命中，
    /// 不是在我們想像中的完整網址上命中。
    #[test]
    fn defaults_match_the_elided_url_the_browser_actually_gives_us() {
        let privacy = PrivacyConfig::default();
        // 網址列實際顯示的樣子：沒有 scheme、沒有 www.
        for elided in [
            "cathaybk.com.tw/ib/login",
            "accounts.google.com/signin/v2",
            "esunbank.com.tw/ib/home",
        ] {
            let hit = privacy
                .excluded_urls
                .iter()
                .any(|p| glob_match(&p.to_ascii_lowercase(), elided));
            assert!(hit, "縮寫版網址「{elided}」沒有被任何一條預設規則擋下來");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_clipboard_without_origin_url_proof_fails_closed() {
        let mut privacy = PrivacyConfig::default();
        let blocked = privacy.check_clipboard_source(Some("chrome.exe"));
        assert_eq!(
            blocked.reason(),
            Some("clipboard browser source URL unknown: chrome.exe")
        );

        // 沒有任何 URL policy 時不假裝是因 URL 規則擋的；app/screenshare
        // gates 仍照常獨立運作。
        privacy.excluded_urls.clear();
        assert_eq!(
            privacy.check_clipboard_source(Some("chrome.exe")),
            Exclusion::Allowed
        );
        assert_eq!(
            privacy.check_clipboard_source(Some("notepad.exe")),
            Exclusion::Allowed
        );
    }

    #[test]
    fn browser_identity_uses_word_boundaries_for_both_content_paths() {
        assert!(app_is_browser("google chrome"));
        assert!(app_is_browser("ungoogled-chromium.exe"));
        assert!(!app_is_browser("searchapp.exe"));
        assert!(!app_is_browser("monarch.exe"));
    }

    #[test]
    fn a_browser_cannot_call_its_url_not_applicable_to_bypass_url_rules() {
        let mut privacy = PrivacyConfig::default();
        let context = PrivacyContext::known(
            FocusSnapshot {
                app_id: Some("chrome.exe".into()),
                app_name: Some("Google Chrome".into()),
                window_title: Some("普通分頁".into()),
                ..Default::default()
            },
            SensitiveFieldState::Clear,
            BrowserUrlState::NotApplicable,
        );

        assert_eq!(
            privacy.check(&context).reason(),
            Some("browser URL state unknown"),
            "backend 無權用 NotApplicable 把瀏覽器降成非瀏覽器"
        );
        privacy.excluded_urls.clear();
        assert_eq!(
            privacy.check(&context),
            Exclusion::Allowed,
            "沒有 URL 規則時不要捏造一個 URL policy 拒絕"
        );
    }

    fn app(id: &str) -> PrivacyContext {
        let browser_url = if app_is_browser(id) {
            BrowserUrlState::Known("example.test/ordinary".to_string())
        } else {
            BrowserUrlState::NotApplicable
        };
        PrivacyContext::known(
            FocusSnapshot {
                app_id: Some(id.into()),
                ..Default::default()
            },
            SensitiveFieldState::Clear,
            browser_url,
        )
    }

    fn config_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "sister-config-{name}-{}-{}",
            std::process::id(),
            crate::now_ms()
        ));
        std::fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn config_partial_write_keeps_original_bytes_and_removes_temp() {
        let dir = config_test_dir("partial");
        let path = dir.join("config.toml");
        let original = "# 保留原註解\n[brain]\ncommand = 'old'\n".as_bytes();
        std::fs::write(&path, original).unwrap();

        let error = write_config(&path, |file| {
            file.write_all(b"[brain]\ncommand = 'ne")?;
            Err(io::ErrorKind::StorageFull.into())
        })
        .unwrap_err();
        assert!(
            matches!(&error, Unsaved::Untouched(error) if error.kind() == io::ErrorKind::StorageFull),
            "{error:?}"
        );
        // 訊息說原設定沒有改變，檔案也真的還是原來那一份。
        assert!(error.into_error().to_string().contains("原設定沒有改變"));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 原檔還有別的名字時換檔會把兩個名字拆開，所以改寫同一個 inode。
    #[cfg(unix)]
    #[test]
    fn config_with_another_name_is_rewritten_in_place_and_keeps_both_names() {
        use std::os::unix::fs::MetadataExt;

        let dir = config_test_dir("hardlink");
        let other = config_test_dir("hardlink-other");
        let path = dir.join("config.toml");
        let alias = other.join("alias.toml");
        std::fs::write(&path, b"[brain]\ncommand = 'old'\n").unwrap();
        std::fs::hard_link(&path, &alias).unwrap();
        let inode = path.metadata().unwrap().ino();

        Config::update(&path, |config| {
            config.set_brain_cli_from_page("new".into(), vec![]);
            Ok(())
        })
        .unwrap();
        assert_eq!(path.metadata().unwrap().ino(), inode);
        assert_eq!(alias.metadata().unwrap().nlink(), 2);
        assert_eq!(Config::load(&alias).unwrap().brain.command, "new");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    /// 就地改寫到一半就失敗：檔案已經不是原來那一份，訊息不能說沒有改變。
    #[cfg(unix)]
    #[test]
    fn an_interrupted_in_place_rewrite_is_not_reported_as_untouched() {
        let dir = config_test_dir("interrupted");
        let other = config_test_dir("interrupted-other");
        let path = dir.join("config.toml");
        let original = b"[brain]\ncommand = 'old'\n";
        std::fs::write(&path, original).unwrap();
        std::fs::hard_link(&path, other.join("alias.toml")).unwrap();

        let error = write_config(&path, |file| {
            file.write_all(b"[brain]\ncommand = 'ne")?;
            Err(io::ErrorKind::StorageFull.into())
        })
        .unwrap_err();
        assert!(matches!(error, Unsaved::Interrupted(_)), "{error:?}");
        let message = error.into_error().to_string();
        assert!(message.contains("設定檔已經被改寫"), "{message}");
        assert!(!message.contains("沒有改變"), "{message}");
        assert_ne!(std::fs::read(&path).unwrap(), original);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    /// 就地改寫的任何一刻都不能是空檔：空檔是合法的設定，讀到的人會拿到預設值。
    #[cfg(unix)]
    #[test]
    fn an_in_place_rewrite_never_shows_an_empty_file_and_cuts_the_old_tail() {
        use std::os::unix::fs::MetadataExt;

        let dir = config_test_dir("no-empty");
        let other = config_test_dir("no-empty-other");
        let path = dir.join("config.toml");
        let original: &[u8] = b"[privacy]\nexcluded_apps = ['keep-me-out', 'and-me']\n";
        std::fs::write(&path, original).unwrap();
        std::fs::hard_link(&path, other.join("alias.toml")).unwrap();
        let inode = path.metadata().unwrap().ino();

        let shorter: &[u8] = b"[privacy]\nexcluded_apps = ['keep-me-out']\n";
        let mut seen_before_writing = None;
        write_config(&path, |file| {
            seen_before_writing = Some(std::fs::read(&path)?);
            file.write_all(shorter)
        })
        .unwrap();
        assert_eq!(seen_before_writing.as_deref(), Some(original));
        assert_eq!(std::fs::read(&path).unwrap(), shorter);
        // 前提：這一趟走的是就地改寫，不是換檔。
        let metadata = path.metadata().unwrap();
        assert_eq!((metadata.ino(), metadata.nlink()), (inode, 2));
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    /// 就地改寫一個位元組都還沒寫就失敗：原設定真的沒有動，訊息也這樣說。
    #[cfg(unix)]
    #[test]
    fn an_in_place_rewrite_that_fails_before_writing_reports_the_original_untouched() {
        let dir = config_test_dir("unwritten");
        let other = config_test_dir("unwritten-other");
        let path = dir.join("config.toml");
        let original = b"[brain]\ncommand = 'old'\n";
        std::fs::write(&path, original).unwrap();
        std::fs::hard_link(&path, other.join("alias.toml")).unwrap();

        let error = write_config(&path, |_| Err(io::ErrorKind::StorageFull.into())).unwrap_err();
        assert!(matches!(error, Unsaved::Untouched(_)), "{error:?}");
        assert!(error.into_error().to_string().contains("原設定沒有改變"));
        assert_eq!(std::fs::read(&path).unwrap(), original);
        std::fs::remove_dir_all(dir).unwrap();
        std::fs::remove_dir_all(other).unwrap();
    }

    /// 設定檔所在的目錄不讓我們放新檔，檔案本身卻寫得進去：alpha.171 存得了，現在也要。
    #[cfg(unix)]
    #[test]
    fn config_in_a_directory_that_refuses_new_files_is_rewritten_in_place() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};

        let dir = config_test_dir("sealed");
        let sealed = dir.join("sealed");
        std::fs::create_dir(&sealed).unwrap();
        let target = sealed.join("config.toml");
        std::fs::write(&target, b"[brain]\ncommand = 'old'\n").unwrap();
        let path = dir.join("config.toml");
        symlink("sealed/config.toml", &path).unwrap();
        let seal = |mode| std::fs::set_permissions(&sealed, std::fs::Permissions::from_mode(mode));
        seal(0o500).unwrap();
        if File::create(sealed.join("probe")).is_ok() {
            // root 不受目錄權限管，這個情境在它身上不存在。
            seal(0o700).unwrap();
            std::fs::remove_dir_all(dir).unwrap();
            return;
        }
        let inode = target.metadata().unwrap().ino();

        let saved = Config::update(&path, |config| {
            config.set_brain_cli_from_page("new".into(), vec![]);
            Ok(())
        });
        seal(0o700).unwrap();
        saved.unwrap();
        assert!(path.is_symlink());
        assert_eq!(Config::load(&target).unwrap().brain.command, "new");
        assert_eq!(target.metadata().unwrap().ino(), inode);
        assert_eq!(std::fs::read_dir(&sealed).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 這個檔案現在有沒有被別的 handle 鎖著。
    #[cfg(unix)]
    fn held_by_someone(file: &File) -> io::Result<bool> {
        match FileExt::try_lock(file) {
            Ok(()) => Ok(false),
            Err(fs4::TryLockError::WouldBlock) => Ok(true),
            Err(fs4::TryLockError::Error(error)) => Err(error),
        }
    }

    /// 同一個情境，路徑直接指進那個目錄：連鎖檔都放不進去。存得進去，目錄裡沒有多出檔案，
    /// 而且存檔期間鎖是掛在設定檔自己身上的。
    #[cfg(unix)]
    #[test]
    fn config_in_a_directory_that_refuses_new_files_is_saved_without_a_lock_file() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let dir = config_test_dir("sealed-direct");
        let path = dir.join("config.toml");
        std::fs::write(&path, b"[brain]\ncommand = 'old'\n").unwrap();
        let seal = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode));
        seal(0o500).unwrap();
        if File::create(dir.join("probe")).is_ok() {
            // root 不受目錄權限管，這個情境在它身上不存在。
            seal(0o700).unwrap();
            std::fs::remove_dir_all(dir).unwrap();
            return;
        }
        let inode = path.metadata().unwrap().ino();

        let mut locked_while_saving = None;
        let saved = Config::update(&path, |config| {
            let probe = File::open(&path)?;
            locked_while_saving = Some(held_by_someone(&probe)?);
            config.set_brain_cli_from_page("new".into(), vec![]);
            Ok(())
        });
        let entries = std::fs::read_dir(&dir).unwrap().count();
        seal(0o700).unwrap();
        saved.unwrap();
        assert_eq!(locked_while_saving, Some(true));
        assert_eq!(Config::load(&path).unwrap().brain.command, "new");
        assert_eq!(path.metadata().unwrap().ino(), inode);
        assert_eq!(entries, 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 鎖檔放得進去的目錄照舊用鎖檔：設定檔自己身上沒有鎖。
    #[cfg(unix)]
    #[test]
    fn config_in_an_ordinary_directory_is_locked_through_the_sibling_lock_file() {
        let dir = config_test_dir("sibling-lock");
        let path = dir.join("config.toml");
        std::fs::write(&path, b"[brain]\ncommand = 'old'\n").unwrap();

        let mut locked_while_saving = None;
        Config::update(&path, |_| {
            let probe = File::open(&path)?;
            locked_while_saving = Some(held_by_someone(&probe)?);
            Ok(())
        })
        .unwrap();
        assert_eq!(locked_while_saving, Some(false));
        assert!(dir.join("config.toml.write-lock").is_file());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 別的程式不共用讀取、短暫開著設定檔（掃毒、索引、編輯器）：存檔等它放手再讀，
    /// 不會在第一次讀檔就失敗。
    #[cfg(windows)]
    #[test]
    fn a_save_waits_for_a_brief_holder_that_shares_nothing() {
        use std::os::windows::fs::OpenOptionsExt;
        use std::time::{Duration, Instant};

        let dir = config_test_dir("held-briefly");
        let path = dir.join("config.toml");
        std::fs::write(&path, b"[brain]\ncommand = 'old'\n").unwrap();
        let holder = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .unwrap();
        // 這個 handle 真的擋得住一般的讀取；擋不住的話，下面通過什麼也證明不了。
        assert_eq!(
            std::fs::read_to_string(&path).unwrap_err().raw_os_error(),
            Some(32)
        );

        let writer = {
            let path = path.clone();
            std::thread::spawn(move || {
                let started = Instant::now();
                let saved = Config::update(&path, |config| {
                    config.set_brain_cli_from_page("new".into(), vec![]);
                    Ok(())
                })
                .map(|_| ());
                (saved, started.elapsed())
            })
        };
        // 存檔拿到寫鎖之後的下一步就是讀檔。讓它撞上幾次，才放手。
        let lock = dir.join("config.toml.write-lock");
        while !lock.exists() && !writer.is_finished() {
            std::thread::yield_now();
        }
        std::thread::sleep(Duration::from_millis(30));
        drop(holder);
        let (saved, waited) = writer.join().unwrap();
        match saved {
            Ok(()) => assert_eq!(Config::load(&path).unwrap().brain.command, "new"),
            // 機器忙到這邊來不及在重試用完前放手：那它至少把整段等待用完了，
            // 不是第一次讀不到就放棄。
            Err(error) => assert!(waited >= Duration::from_millis(200), "{waited:?} {error:#}"),
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 換檔沒完成時，剛寫完的暫存檔被別人短暫握著：等它放手再刪，不留在設定檔旁邊。
    #[cfg(windows)]
    #[test]
    fn a_temp_file_held_for_a_moment_is_still_discarded() {
        use std::os::windows::fs::OpenOptionsExt;
        use std::time::{Duration, Instant};

        let dir = config_test_dir("temp-held-briefly");
        let temp = temp_path(&dir.join("config.toml"), 1);
        std::fs::write(&temp, b"[brain]\ncommand = 'new'\n").unwrap();
        let holder = OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&temp)
            .unwrap();
        // 這個 handle 真的擋得住刪檔；擋不住的話，下面通過什麼也證明不了。
        assert!(std::fs::remove_file(&temp).is_err());

        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            drop(holder);
        });
        let started = Instant::now();
        discard_temp(&temp);
        let waited = started.elapsed();
        release.join().unwrap();
        if temp.exists() {
            // 機器忙到來不及在重試用完前放手：至少整段等待用完了。
            assert!(waited >= Duration::from_millis(200), "{waited:?}");
            std::fs::remove_file(&temp).unwrap();
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 之前的存檔沒清掉的暫存檔，下一次存檔清掉；可能屬於正在進行的存檔的、
    /// 名字不是暫存檔取法的，都不碰。
    #[test]
    fn a_save_clears_temp_files_that_earlier_saves_left_behind() {
        use std::time::{Duration, SystemTime};

        let dir = config_test_dir("abandoned-temps");
        let path = dir.join("config.toml");
        std::fs::write(&path, b"[brain]\ncommand = 'old'\n").unwrap();
        let hour = Duration::from_secs(3600);
        let leave = |name: &Path, age: Duration| {
            let file = File::create(name).unwrap();
            file.set_modified(SystemTime::now() - age).unwrap();
        };
        let abandoned = temp_path(&path, 7);
        leave(&abandoned, hour);
        let in_progress = temp_path(&path, 8);
        leave(&in_progress, Duration::ZERO);
        let unrelated: Vec<PathBuf> = [
            ".config-7.tmp".to_owned(),
            format!(".config-{:032X}.tmp", 0xabcu128),
            format!("config-{:032x}.tmp", 9u128),
            format!(".config-{:032x}.tmp.keep", 9u128),
            "notes.tmp".to_owned(),
        ]
        .iter()
        .map(|name| dir.join(name))
        .collect();
        for name in &unrelated {
            leave(name, hour);
        }
        let old_directory = temp_path(&path, 10);
        std::fs::create_dir(&old_directory).unwrap();

        Config::update(&path, |config| {
            config.set_brain_cli_from_page("new".into(), vec![]);
            Ok(())
        })
        .unwrap();

        assert!(!abandoned.exists());
        assert!(in_progress.exists());
        for name in &unrelated {
            assert!(name.exists(), "{}", name.display());
        }
        assert!(old_directory.is_dir());
        assert_eq!(Config::load(&path).unwrap().brain.command, "new");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 暫存檔取名和清理認名字是同一個規則；兩邊各改各的，清理就會悄悄停掉。
    #[test]
    fn every_temp_name_the_writer_picks_is_one_the_sweep_recognises() {
        let path = Path::new("dir").join("config.toml");
        for nonce in [0, 1, 0xabc, u128::MAX / 3, u128::MAX] {
            let temp = temp_path(&path, nonce);
            assert_eq!(temp.parent(), path.parent());
            assert!(
                is_temp_name(temp.file_name().unwrap()),
                "{}",
                temp.display()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_replacement_is_used_only_when_it_carries_everything_the_original_has() {
        let me = Owner {
            uid: 1000,
            gid: 1000,
        };
        assert!(replacement_carries(1, me, me, false));
        assert!(!replacement_carries(2, me, me, false));
        assert!(!replacement_carries(
            1,
            Owner { uid: 0, gid: 1000 },
            me,
            false
        ));
        assert!(!replacement_carries(
            1,
            Owner { uid: 1000, gid: 50 },
            me,
            false
        ));
        assert!(!replacement_carries(1, me, me, true));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_acl_query_that_fails_for_any_other_reason_counts_as_an_acl() {
        assert!(acl_answer(None));
        assert!(!acl_answer(Some(Some(libc::ENODATA))));
        assert!(!acl_answer(Some(Some(libc::ENOTSUP))));
        assert!(acl_answer(Some(Some(libc::EACCES))));
        assert!(acl_answer(Some(None)));
    }

    #[cfg(target_os = "linux")]
    const ACCESS_ACL: &std::ffi::CStr = c"system.posix_acl_access";
    #[cfg(target_os = "linux")]
    const DEFAULT_ACL: &std::ffi::CStr = c"system.posix_acl_default";

    /// version 2；每筆是 tag、權限、id：owner rw-、擁有群組 ---、具名群組 r--、
    /// mask r--、其他人 ---。
    #[cfg(target_os = "linux")]
    fn acl_with_a_named_group(gid: u32) -> Vec<u8> {
        let mut acl = 2u32.to_le_bytes().to_vec();
        for (tag, permissions, id) in [
            (0x01u16, 6u16, u32::MAX),
            (0x04, 0, u32::MAX),
            (0x08, 4, gid),
            (0x10, 4, u32::MAX),
            (0x20, 0, u32::MAX),
        ] {
            acl.extend(tag.to_le_bytes());
            acl.extend(permissions.to_le_bytes());
            acl.extend(id.to_le_bytes());
        }
        acl
    }

    /// 存進去了回 `true`；這個檔案系統存不了 ACL 回 `false`。
    #[cfg(target_os = "linux")]
    fn store_acl(on: &File, name: &std::ffi::CStr, acl: &[u8]) -> bool {
        use std::os::fd::AsRawFd;
        // SAFETY: 名稱以 NUL 結尾，緩衝區與長度來自同一個 slice。
        let set = unsafe {
            libc::fsetxattr(
                on.as_raw_fd(),
                name.as_ptr(),
                acl.as_ptr().cast(),
                acl.len(),
                0,
            )
        };
        let error = io::Error::last_os_error();
        if set != 0 && error.raw_os_error() == Some(libc::ENOTSUP) {
            return false;
        }
        assert_eq!(set, 0, "{error}");
        true
    }

    /// 檔案上那份 ACL 的原始位元組；沒有就是 `None`。
    #[cfg(target_os = "linux")]
    fn stored_acl(on: &File, name: &std::ffi::CStr) -> Option<Vec<u8>> {
        use std::os::fd::AsRawFd;
        let mut buffer = vec![0u8; 256];
        // SAFETY: 名稱以 NUL 結尾，緩衝區與長度來自同一個 Vec。
        let size = unsafe {
            libc::fgetxattr(
                on.as_raw_fd(),
                name.as_ptr(),
                buffer.as_mut_ptr().cast(),
                buffer.len(),
            )
        };
        if size < 0 {
            let error = io::Error::last_os_error();
            assert_eq!(error.raw_os_error(), Some(libc::ENODATA), "{error}");
            return None;
        }
        buffer.truncate(size as usize);
        Some(buffer)
    }

    /// 掛著 ACL 的設定檔：存檔之後還是同一個 inode，那份 ACL 一個位元組都沒變。
    #[cfg(target_os = "linux")]
    #[test]
    fn config_with_an_acl_is_rewritten_in_place_and_keeps_the_acl() {
        use std::os::unix::fs::MetadataExt;

        let dir = config_test_dir("acl");
        let path = dir.join("config.toml");
        std::fs::write(&path, b"[brain]\ncommand = 'old'\n").unwrap();
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        assert!(!has_acl(&file));
        let acl = acl_with_a_named_group(file.metadata().unwrap().gid());
        if !store_acl(&file, ACCESS_ACL, &acl) {
            // 這個暫存檔案系統存不了 ACL；那就沒有 ACL 可以弄丟。
            assert!(!has_acl(&file));
            std::fs::remove_dir_all(dir).unwrap();
            return;
        }
        assert!(has_acl(&file));
        let before = stored_acl(&file, ACCESS_ACL);
        assert!(before.is_some());
        let inode = file.metadata().unwrap().ino();
        drop(file);

        Config::update(&path, |config| {
            config.set_brain_cli_from_page("new".into(), vec![]);
            Ok(())
        })
        .unwrap();
        assert_eq!(Config::load(&path).unwrap().brain.command, "new");
        assert_eq!(path.metadata().unwrap().ino(), inode);
        assert_eq!(stored_acl(&File::open(&path).unwrap(), ACCESS_ACL), before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// 原檔沒有 ACL，目錄卻有預設 ACL：新檔一建立就繼承一份，換上去會讓那個
    /// 具名群組讀得到原本讀不到的設定檔。
    #[cfg(target_os = "linux")]
    #[test]
    fn config_is_rewritten_in_place_when_a_new_file_would_inherit_an_acl() {
        use std::os::unix::fs::MetadataExt;

        let dir = config_test_dir("inherited-acl");
        let path = dir.join("config.toml");
        std::fs::write(&path, b"[brain]\ncommand = 'old'\n").unwrap();
        let folder = File::open(&dir).unwrap();
        let acl = acl_with_a_named_group(folder.metadata().unwrap().gid());
        if !store_acl(&folder, DEFAULT_ACL, &acl) {
            // 這個暫存檔案系統存不了 ACL；新檔也就繼承不到。
            std::fs::remove_dir_all(dir).unwrap();
            return;
        }
        // 前提：在這個目錄新建的檔案真的會帶著 ACL，而原檔沒有。
        let probe = dir.join("probe");
        assert!(has_acl(&File::create(&probe).unwrap()));
        std::fs::remove_file(probe).unwrap();
        assert_eq!(stored_acl(&File::open(&path).unwrap(), ACCESS_ACL), None);
        let inode = path.metadata().unwrap().ino();

        Config::update(&path, |config| {
            config.set_brain_cli_from_page("new".into(), vec![]);
            Ok(())
        })
        .unwrap();
        assert_eq!(Config::load(&path).unwrap().brain.command, "new");
        assert_eq!(path.metadata().unwrap().ino(), inode);
        assert_eq!(stored_acl(&File::open(&path).unwrap(), ACCESS_ACL), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn config_failed_rename_removes_temp() {
        let dir = config_test_dir("rename");
        let path = dir.join("config.toml");
        let result = write_config(&path, |file| {
            file.write_all(b"[brain]\ncommand = 'new'\n")?;
            // 寫完才讓目標變成目錄，讓最後的換檔失敗。
            std::fs::create_dir(&path)
        });
        assert!(result.is_err());
        assert!(path.is_dir());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn config_update_replaces_file_and_leaves_only_config_and_lock() {
        let dir = config_test_dir("update");
        let path = dir.join("config.toml");
        let original = b"[brain]\ncommand = 'old'\n";
        std::fs::write(&path, original).unwrap();
        #[cfg(unix)]
        let previous = {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
            File::open(&path).unwrap()
        };

        Config::update(&path, |config| {
            config.set_brain_cli_from_page("new".into(), vec!["bridge".into()]);
            Ok(())
        })
        .unwrap();
        let saved = Config::load(&path).unwrap();
        assert_eq!(saved.brain.command, "new");
        assert_eq!(saved.brain.args, ["bridge"]);
        assert!(dir.join("config.toml.write-lock").is_file());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(io::read_to_string(previous).unwrap().as_bytes(), original);
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o640);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn config_save_follows_relative_links_even_when_the_target_is_missing() {
        use std::os::unix::fs::symlink;

        let dir = config_test_dir("link");
        let path = dir.join("config.toml");
        let target = dir.join("saved/brain.toml");
        std::fs::create_dir(dir.join("saved")).unwrap();
        symlink("saved/brain.toml", &path).unwrap();
        for command in ["first", "second"] {
            let mut config = Config::default();
            config.brain.command = command.into();
            config.save(&path).unwrap();
            assert!(path.is_symlink());
            assert_eq!(Config::load(&target).unwrap().brain.command, command);
            assert_eq!(std::fs::read_dir(dir.join("saved")).unwrap().count(), 1);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn concurrent_field_updates_do_not_restore_each_others_stale_config() {
        use std::sync::mpsc;
        use std::time::{Duration, SystemTime, UNIX_EPOCH};

        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "ai-sister-config-lock-test-{}-{unique}",
            std::process::id()
        ));
        let path = dir.join("config.toml");
        Config::default().save(&path).expect("seed config");
        let first_path = path.clone();
        let second_path = path.clone();
        let (inside_tx, inside_rx) = mpsc::channel();

        let first = std::thread::spawn(move || {
            Config::update(&first_path, |config| {
                config.retention.text_days = 777;
                inside_tx.send(()).expect("announce held transaction");
                // 沒有跨行程鎖時，第二支會在這裡讀到舊的 text_days 並先寫回；
                // 第一支醒來再把它的 brain.command 蓋掉。這不是靠排程碰運氣。
                std::thread::sleep(Duration::from_millis(150));
                Ok(())
            })
            .expect("first update");
        });
        inside_rx.recv().expect("first transaction entered");
        let second = std::thread::spawn(move || {
            Config::update(&second_path, |config| {
                config.brain.command = "keep-this-command".into();
                Ok(())
            })
            .expect("second update");
        });

        first.join().expect("first thread");
        second.join().expect("second thread");
        let saved = Config::load(&path).expect("read merged config");
        assert_eq!(saved.retention.text_days, 777);
        assert_eq!(saved.brain.command, "keep-this-command");
        std::fs::remove_dir_all(dir).expect("test cleanup");
    }

    /// `0` 在 logrotate、journald、docker 那邊是「不限制」，在這裡是「下一次
    /// 整理就全部刪掉」。而整理在每次 `sister record` 開始時自動跑——所以照
    /// 那個習慣寫下去的人，會在她開始錄的那一刻失去全部記憶，畫面上不會有
    /// 任何一行字提到這件事。兩種讀法都合理，所以擋下來讓他自己選。
    #[test]
    fn brain_concurrency_outside_one_to_eight_is_refused() {
        let mut cfg = Config::default();
        cfg.brain.concurrency = 0;
        assert!(cfg.brain.check().is_err());
        cfg.brain.concurrency = 9;
        assert!(cfg.brain.check().is_err());
        cfg.brain.concurrency = 4;
        assert!(cfg.brain.check().is_ok());
        assert!(Config::default().brain.cli().is_none(), "預設沒有 CLI");
    }

    /// 設定頁寫回 `[brain] command` / `args` 時，沒畫出來的三個欄位必須原封不動。
    ///
    /// 這是 desktop `settings_write`「先讀再改再寫」對 `[brain]` 的契約。從頭
    /// 組一份 `BrainConfig { command, args, ..Default::default() }` 會把
    /// `daily_budget` / `concurrency` / `reviewer_daily_budget` 重設成預設值
    /// ——使用者只是填了命令，每日額度卻被悄悄換掉了。
    #[test]
    fn a_settings_page_write_must_not_reset_unexposed_brain_fields() {
        // 不引 `tempfile`：這個 crate 的相依樹是 `check-no-network.sh` 盯著的。
        let path = std::env::temp_dir().join(format!(
            "sister-brain-page-{}-{}.toml",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        let _ = std::fs::remove_file(&path);

        // 這三個數字**不能**是預設值，否則「被重設」和「沒被碰」印成同一個數。
        let mut original = Config::default();
        original.brain.daily_budget = 17;
        original.brain.concurrency = 3;
        original.brain.reviewer_daily_budget = 9;
        original.gatekeeper.daily_budget_points = 3;
        original.gatekeeper.cooldown_minutes = 77;
        original.brain.command.clear();
        original.save(&path).expect("存得進去");

        assert_ne!(
            BrainConfig::default().daily_budget,
            17,
            "對照組失效：17 碰巧是預設值的話，這個測試守不到「被重設」"
        );
        assert_ne!(BrainConfig::default().concurrency, 3);
        assert_ne!(BrainConfig::default().reviewer_daily_budget, 9);

        // 這就是 settings_write 對 [brain] 做的事：先讀、只動這兩格、再寫。
        let mut page = Config::load(&path).expect("讀得回來");
        page.set_brain_cli_from_page("claude".into(), vec!["-p".into()]);
        page.save(&path).expect("寫得回去");

        let back = Config::load(&path).expect("再讀一次");
        assert_eq!(back.brain.command, "claude");
        assert_eq!(back.brain.args, ["-p"]);
        assert_eq!(
            back.brain.daily_budget, 17,
            "daily_budget 被重設了——settings_write 從頭組了一份 BrainConfig"
        );
        assert_eq!(
            back.brain.concurrency, 3,
            "concurrency 被重設了——settings_write 從頭組了一份 BrainConfig"
        );
        assert_eq!(
            back.brain.reviewer_daily_budget, 9,
            "reviewer_daily_budget 被重設了——settings_write 從頭組了一份 BrainConfig"
        );
        assert_eq!(
            back.gatekeeper.daily_budget_points, 3,
            "設定頁沒有畫 gatekeeper，不能把點數預算重設成 5"
        );
        assert_eq!(
            back.gatekeeper.cooldown_minutes, 77,
            "設定頁沒有畫 gatekeeper，不能把冷卻重設成 120"
        );

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn zero_days_is_refused_because_it_could_mean_either_forever_or_nothing() {
        for bad in [
            RetentionConfig {
                text_days: 0,
                frames_days: 30,
            },
            RetentionConfig {
                text_days: 365,
                frames_days: 0,
            },
            RetentionConfig {
                text_days: 0,
                frames_days: 0,
            },
        ] {
            let err = bad.check().expect_err("0 天要被擋下來").to_string();
            assert!(err.contains("不限制"), "要講出另一種讀法：{err}");
            assert!(err.contains("36500"), "要給一個真的能寫的替代值：{err}");
        }

        // 1 天是合法的——真的有人只想留今天。預設值當然也要過。
        assert!(
            RetentionConfig {
                text_days: 1,
                frames_days: 1
            }
            .check()
            .is_ok()
        );
        assert!(RetentionConfig::default().check().is_ok());
    }

    /// 讀進來和寫出去用的是同一條規則。少了任何一邊，設定頁都能存下一份
    /// 自己讀不回來的檔案——而症狀會出現在下一次開機，不是在按下儲存的時候。
    #[test]
    fn the_same_rule_guards_both_doors() {
        // 不引 `tempfile`：這個 crate 的相依樹是 `check-no-network.sh` 盯著的
        // 資產，和 retention.rs 那邊同一個理由。
        let path = std::env::temp_dir().join(format!("sister-cfg-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);

        let mut cfg = Config::default();
        cfg.retention.text_days = 0;
        assert!(cfg.save(&path).is_err(), "存不進去");
        assert!(!path.exists(), "擋下來的時候不該留下半份檔案");

        // 手改檔案那條路也一樣。
        std::fs::write(&path, "[retention]\ntext_days = 0\nframes_days = 30\n").expect("write");
        assert!(Config::load(&path).is_err(), "讀不回來");

        // 合法的值兩道門都過得去，而且存進去的讀得回來。
        cfg.retention.text_days = 36500;
        cfg.save(&path).expect("存得進去");
        assert_eq!(
            Config::load(&path).expect("讀得回來").retention.text_days,
            36500
        );
        let _ = std::fs::remove_file(&path);
    }

    /// 錄製途中設定檔不見了，**不等於**「請用預設值」。
    ///
    /// 這是每一個原子存檔編輯器的正常寫法（vim 的 `backupcopy=no`、VS Code、
    /// 每一個 `mv new old`）：舊檔先消失，新檔隔幾毫秒才出現。5 秒輪詢一次的
    /// 迴圈總有一天會夾中那個縫。如果那一刻回的是預設值，使用者親手排除的
    /// 那幾個 app 就在他不知情的狀況下解除封鎖——而畫面上只會多印一行
    /// 「排除 0 個 app」，看起來像是他自己剛剛改的。
    ///
    /// 所以這裡不驗「回傳了什麼設定」，而是驗**它根本沒有交出任何一份設定**：
    /// `Missing` 和 `Broken` 都不帶 `Config`，呼叫端想拿也拿不到。
    #[test]
    fn a_config_file_that_vanished_mid_write_must_not_hand_back_the_permissive_defaults() {
        let path = std::env::temp_dir().join(format!("sister-reload-{}.toml", std::process::id()));
        let _ = std::fs::remove_file(&path);

        // 他排除了一個預設名單上沒有的 app——這正是會被預設值洗掉的那種規則。
        let mut mine = Config::default();
        mine.privacy.excluded_apps.push("thunderbird".into());
        mine.save(&path).expect("存得進去");
        let Reload::Fresh(fresh) = Config::reload(&path) else {
            panic!("好好的一份檔案要讀得回來");
        };
        assert!(
            fresh
                .privacy
                .excluded_apps
                .iter()
                .any(|a| a == "thunderbird")
        );

        // 編輯器把它刪掉了，新的還沒寫出來。
        std::fs::remove_file(&path).expect("remove");
        assert!(
            matches!(Config::reload(&path), Reload::Missing),
            "檔案不見了要說不見了，不能當成「請用預設值」"
        );
        // 對照組：同一條路徑走 `load` 會拿到預設值——那在開機時是對的，
        // 在這裡就是把 thunderbird 那條規則悄悄拿掉。
        assert!(
            Config::load(&path)
                .expect("load 不當作錯")
                .privacy
                .excluded_apps
                != mine.privacy.excluded_apps,
            "如果 load 也不回預設值了，這條規則就沒有存在的必要，刪掉這個測試"
        );

        let _ = std::fs::remove_file(&path);
    }

    /// 編輯器先刪再寫，而且正好夾在「還在嗎」和讀取之間：答案仍然是「不在」。
    /// 繞回 `load` 的話，這一刻拿到的是預設值，排除清單整份不見。
    #[test]
    fn a_file_removed_between_the_check_and_the_read_is_missing_not_defaults() {
        let path =
            std::env::temp_dir().join(format!("sister-reload-vanish-{}.toml", std::process::id()));
        std::fs::write(&path, "[privacy]\nexcluded_apps = [\"thunderbird\"]\n").expect("write");

        let mut read_ran = false;
        let answer = Config::reload_reading(&path, |path| {
            read_ran = true;
            std::fs::remove_file(path)?;
            std::fs::read_to_string(path)
        });
        // 前提：真的走到讀取那一步，檔案是在那之後才不見的。
        assert!(read_ran);
        assert!(matches!(answer, Reload::Missing), "{answer:?}");

        // 對照組：讀得到的時候，同一支交出的是檔案裡那一份。
        std::fs::write(&path, "[privacy]\nexcluded_apps = [\"thunderbird\"]\n").expect("write");
        let Reload::Fresh(fresh) =
            Config::reload_reading(&path, |path| std::fs::read_to_string(path))
        else {
            panic!("讀得到的設定檔要交出來");
        };
        assert_eq!(fresh.privacy.excluded_apps, ["thunderbird"]);
        let _ = std::fs::remove_file(&path);
    }

    /// TOML 打錯字、或保留天數寫成 0，一樣是「別動」。
    ///
    /// 後面那個特別要緊：`retention.text_days = 0` 的意思是「下一次整理就全部
    /// 刪掉」。它過不了 [`RetentionConfig::check`]，所以連 `Fresh` 都拿不到——
    /// 一個打錯的數字不該在錄製途中被靜靜換上去。
    #[test]
    fn a_broken_config_keeps_the_old_one_and_says_why() {
        let path =
            std::env::temp_dir().join(format!("sister-reload-bad-{}.toml", std::process::id()));

        for (bad, want) in [
            ("[privacy\nexcluded_apps = []\n", "TOML 解不開"),
            ("[retention]\ntext_days = 0\nframes_days = 30\n", "0 天"),
        ] {
            std::fs::write(&path, bad).expect("write");
            let Reload::Broken(why) = Config::reload(&path) else {
                panic!("{want}的時候不該交出一份設定：{bad:?}");
            };
            assert!(
                !why.trim().is_empty(),
                "「別動」要附上原因，不然畫面上是一行空白"
            );
        }

        let _ = std::fs::remove_file(&path);
    }

    /// 這條規則的預設值是裸名字，但三個平台給的識別碼長得都不一樣。
    /// 曾經只有剛好寫成 `1password.exe` 的那一條在 Windows 上生效，
    /// 其餘密碼管理員全部靜默漏接。
    #[test]
    fn password_managers_are_blocked_in_every_platform_naming_style() {
        let c = Config::default();
        for id in [
            "keepassxc",               // Linux
            "keepassxc.exe",           // Windows
            "KeePassXC.exe",           // Windows，大小寫不一
            "org.keepassxc.keepassxc", // macOS bundle id
            "1Password.exe",
            "com.1password.1password",
            "bitwarden.exe",
            "Bitwarden.exe",
            "dashlane.exe",
            "lastpass.exe",
            "enpass.exe",
        ] {
            assert!(
                c.privacy.check(&app(id)).is_blocked(),
                "{id} 沒有被擋下來——使用者會以為它被擋住了"
            );
        }
    }

    /// 一整天會開的程式，一個都不准被擋。
    ///
    /// 這份名單本來只有五個，而**兩個真的 bug 就從那個缺口走過去**：
    /// `obs` 命中 Obsidian、`teams` 命中 TeamSpeak，兩個都是子字串比對
    /// 太寬，兩個都讓她在那些程式前景時完全不記東西，而且都不報錯。
    ///
    /// 排除規則的測試天生偏心：寫規則的人會測「它擋得住目標嗎」，
    /// 不會測「它擋掉了誰」。前者失敗看得見（密碼管理員被錄到），
    /// 後者失敗只是一段查不到的空白，而使用者會當成那段時間沒事發生。
    /// 所以這份名單要夠雜、夠像真的一天。
    #[test]
    fn ordinary_apps_still_get_recorded() {
        let c = Config::default();
        for id in [
            // 瀏覽器與終端機
            "chrome.exe",
            "msedge.exe",
            "firefox",
            "windowsterminal.exe",
            "powershell.exe",
            "cmd.exe",
            // 編輯器／IDE
            "code.exe",
            "devenv.exe",
            "idea64.exe",
            "pycharm64.exe",
            "sublime_text.exe",
            // 筆記與文書——`obs` 那個 bug 的受害區
            "obsidian.exe",
            "logseq.exe",
            "notion.exe",
            "onenote.exe",
            "typora.exe",
            "winword.exe",
            "excel.exe",
            "notepad.exe",
            "notepad++.exe",
            // 通訊——`teams` 那個 bug 的受害區
            "slack.exe",
            "discord.exe",
            "teamspeak.exe",
            "line.exe",
            "telegram.exe",
            "outlook.exe",
            // 系統自己的東西
            "explorer.exe",
            "searchapp.exe",
            "searchhost.exe",
            "taskmgr.exe",
            "snippingtool.exe",
            // 其他整天開著的
            "spotify.exe",
            "vlc.exe",
            "figma.exe",
            "photoshop.exe",
            "docker desktop.exe",
            "Terminal",
        ] {
            let verdict = c.privacy.check(&app(id));
            assert!(
                !verdict.is_blocked(),
                "{id} 被擋掉了（{:?}）——她在這個程式前景時會什麼都記不住",
                verdict.reason()
            );
        }
    }

    #[test]
    fn star_patterns_still_mean_glob_not_substring() {
        // 有寫 `*` 的人是刻意的，要照 glob 語意走
        assert!(app_pattern_matches("*pass*", "keepassxc.exe"));
        assert!(!app_pattern_matches("keepass", "kee-pass.exe"));
        assert!(!app_pattern_matches("*.exe", "keepassxc"));
        assert!(app_pattern_matches("*.exe", "keepassxc.exe"));
        // 空樣式不該變成「擋掉全部」
        assert!(!app_pattern_matches("", "chrome.exe"));
    }

    fn focus(app: &str, title: &str, url: Option<&str>) -> PrivacyContext {
        let browser_url = url.map_or(BrowserUrlState::NotApplicable, |url| {
            BrowserUrlState::Known(url.to_string())
        });
        PrivacyContext::known(
            FocusSnapshot {
                app_id: Some(app.into()),
                app_name: Some(app.into()),
                window_title: Some(title.into()),
                url: url.map(|u| u.into()),
                pid: Some(1),
            },
            SensitiveFieldState::Clear,
            browser_url,
        )
    }

    /// 焦點在密碼欄上時，**什麼規則都不必命中**這一幀就該被丟掉。
    ///
    /// 這條測試的價值在於它用的是一個**完全無害**的脈絡：記事本、無趣的
    /// 標題、沒有網址。所有排除規則都不會命中它。如果密碼欄那一條被刪掉
    /// 或搬到規則後面，這裡就會紅——而在真實世界裡，同一個錯誤的症狀是
    /// 「她把使用者打密碼的那個畫面錄下來了」，永遠不會有人回報。
    #[test]
    fn a_focused_password_field_blocks_even_a_completely_innocent_window() {
        let privacy = PrivacyConfig::default();
        let clear = focus("notepad.exe", "未命名 - 記事本", None);
        assert!(
            !privacy.check(&clear).is_blocked(),
            "這個脈絡本身應該是可以錄的，否則這條測試證明不了任何事"
        );

        let focused = PrivacyContext::known(
            FocusSnapshot {
                app_id: Some("notepad.exe".into()),
                app_name: Some("notepad.exe".into()),
                window_title: Some("未命名 - 記事本".into()),
                pid: Some(1),
                ..Default::default()
            },
            SensitiveFieldState::Focused,
            BrowserUrlState::NotApplicable,
        );
        let reason = privacy.check(&focused);
        assert!(reason.is_blocked(), "焦點在密碼欄上還照錄");
        assert!(
            reason.reason().unwrap().contains("sensitive"),
            "理由要看得出是密碼欄，不然稽核紀錄講不清楚：{reason:?}"
        );

        let unknown = PrivacyContext::known(
            FocusSnapshot::default(),
            SensitiveFieldState::Unknown,
            BrowserUrlState::NotApplicable,
        );
        assert!(
            privacy.check(&unknown).is_blocked(),
            "敏感欄沒量到不能當成 clear"
        );
        assert!(
            privacy.check(&PrivacyContext::Unknown).is_blocked(),
            "整個 privacy context 沒量到也必須擋住"
        );
    }

    #[test]
    fn glob_basics() {
        assert!(glob_match("*", ""));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("abc", "abc"));
        assert!(!glob_match("abc", "abd"));
        assert!(glob_match("*password*", "my password manager"));
        assert!(glob_match("keepass*", "keepassxc"));
        assert!(glob_match("*.exe", "chrome.exe"));
        assert!(!glob_match("*.exe", "chrome.dll"));
        assert!(glob_match(
            "*://*.cathaybk.com.tw/*",
            "https://www.cathaybk.com.tw/net/login"
        ));
        assert!(!glob_match(
            "*://*.cathaybk.com.tw/*",
            "https://example.com/"
        ));
        // 多個星號不能爆炸
        assert!(glob_match("*a*b*c*", "xxaxxbxxcxx"));
        assert!(!glob_match("*a*b*c*", "xxaxxcxxbxx"));
    }

    #[test]
    fn password_manager_is_blocked_by_default() {
        let p = PrivacyConfig::default();
        let v = p.check(&focus("KeePassXC", "Database", None));
        assert!(
            v.is_blocked(),
            "password manager must be excluded at capture time"
        );
        assert!(v.reason().unwrap().contains("excluded app"));
    }

    #[test]
    fn screenshare_app_pauses_capture() {
        let p = PrivacyConfig::default();
        let v = p.check(&focus("Zoom", "Meeting", None));
        assert!(v.is_blocked(), "bystanders' screens must not be recorded");
        assert!(v.reason().unwrap().contains("screenshare"));
    }

    #[test]
    fn banking_url_is_blocked() {
        let p = PrivacyConfig::default();
        let v = p.check(&focus(
            "chrome.exe",
            "Bank",
            Some("https://www.cathaybk.com.tw/net/transfer"),
        ));
        assert!(v.is_blocked());
        // 是哪一條規則擋的要寫進理由裡。少了它，`sister stats` 事後只答得出
        // 「excluded url 擋了 N 段」——而使用者要採取行動需要的正是這一格。
        assert_eq!(v.reason(), Some("excluded url: *cathaybk.com*"));
    }

    /// 稽核理由裡可以有他自己寫的規則，**不可以**有螢幕上的東西。
    #[test]
    fn the_audit_reason_names_the_rule_not_the_page() {
        let p = PrivacyConfig::default();
        let v = p.check(&focus(
            "chrome.exe",
            "Cathay Bank — 轉帳 NT$50,000 給 王小明",
            Some("https://www.cathaybk.com.tw/net/transfer?acct=1234567890"),
        ));
        let reason = v.reason().expect("要被擋下來");
        assert!(reason.contains("*cathaybk.com*"), "要講出規則：{reason}");
        for secret in ["transfer", "1234567890", "王小明", "50,000"] {
            assert!(
                !reason.contains(secret),
                "理由裡出現了螢幕上的東西「{secret}」：{reason}——\
                 這一列是稽核紀錄，它躲得過所有排除規則，不能拿來夾帶內容"
            );
        }
    }

    #[test]
    fn sensitive_title_is_blocked_in_both_languages() {
        let p = PrivacyConfig::default();
        assert!(
            p.check(&focus("chrome.exe", "Change Password", None))
                .is_blocked()
        );
        assert!(p.check(&focus("chrome.exe", "變更密碼", None)).is_blocked());
        assert!(p.check(&focus("chrome.exe", "無痕視窗", None)).is_blocked());
    }

    #[test]
    fn ordinary_work_is_allowed() {
        let p = PrivacyConfig::default();
        assert_eq!(
            p.check(&focus("code.exe", "SPEC.md - AI-Sister", None)),
            Exclusion::Allowed
        );
        assert_eq!(
            p.check(&focus(
                "chrome.exe",
                "Cloudflare Dashboard",
                Some("https://dash.cloudflare.com/dns")
            )),
            Exclusion::Allowed
        );
        // 空的 focus 不該被誤擋
        assert_eq!(
            p.check(&PrivacyContext::known(
                FocusSnapshot::default(),
                SensitiveFieldState::Clear,
                BrowserUrlState::NotApplicable,
            )),
            Exclusion::Allowed
        );
    }

    #[test]
    fn screenshare_pause_can_be_disabled() {
        let p = PrivacyConfig {
            pause_on_screenshare: false,
            ..Default::default()
        };
        assert_eq!(p.check(&focus("Zoom", "Meeting", None)), Exclusion::Allowed);
    }

    #[test]
    fn config_roundtrips_through_toml() {
        let cfg = Config::default();
        let text = toml::to_string_pretty(&cfg).expect("serialize");
        let back: Config = toml::from_str(&text).expect("deserialize");
        assert_eq!(back.capture.dedup_threshold, cfg.capture.dedup_threshold);
        assert_eq!(
            back.privacy.excluded_apps.len(),
            cfg.privacy.excluded_apps.len()
        );
        assert_eq!(back.retention.text_days, 365);
    }

    #[test]
    fn old_shell_config_gets_the_new_hands_hotkey_default() {
        let old: Config =
            toml::from_str("[shell]\npause_shortcut = \"Ctrl+Alt+S\"\ndeveloper_mode = true\n")
                .expect("old shell config");
        assert_eq!(old.shell.hands_stop_shortcut, "Ctrl+Alt+H");
        assert_eq!(old.shell.pause_shortcut, "Ctrl+Alt+S");
        assert!(old.shell.developer_mode);
    }

    #[test]
    fn partial_config_fills_defaults() {
        // 使用者只寫一兩行也要能讀，其餘用安全預設
        let cfg: Config = toml::from_str("[capture]\nstore_images = false\n").expect("parse");
        assert!(!cfg.capture.store_images);
        assert!(
            cfg.capture.enabled,
            "unspecified fields must fall back to defaults"
        );
        assert!(cfg.privacy.redact_clipboard_secrets);
        assert_eq!(cfg.retention.frames_days, 30);
    }

    /// `[shell]` 是後來才加的一節，所以每一份已經躺在使用者硬碟上的設定檔都
    /// 沒有它。少了 `#[serde(default)]`，那些檔案會在升級後整份讀不進來——
    /// 而讀不進來的後果不是少一個熱鍵，是他所有的排除規則一起失效。
    #[test]
    fn a_config_written_before_the_shortcut_existed_still_loads() {
        let cfg: Config =
            toml::from_str("[privacy]\nexcluded_apps = [\"keepassxc\"]\n").expect("parse");
        assert_eq!(cfg.privacy.excluded_apps, ["keepassxc"]);
        assert_eq!(cfg.shell.pause_shortcut, "Ctrl+Alt+P");
        assert!(!cfg.shell.developer_mode);
    }

    #[test]
    fn developer_mode_is_explicit_and_survives_a_round_trip() {
        let old: Config =
            toml::from_str("[shell]\npause_shortcut = \"Ctrl+Alt+P\"\n").expect("old shell config");
        assert!(!old.shell.developer_mode);

        let mut enabled = Config::default();
        enabled.shell.developer_mode = true;
        let text = toml::to_string_pretty(&enabled).expect("serialize");
        let back: Config = toml::from_str(&text).expect("deserialize");
        assert!(back.shell.developer_mode);
    }

    #[test]
    fn old_shell_config_gets_chatgpt_as_the_persona_default() {
        let old: Config =
            toml::from_str("[shell]\npause_shortcut = \"Ctrl+Alt+P\"\n").expect("old shell config");
        assert_eq!(old.shell.persona, PersonaConfig::default());
        assert!(old.shell.persona.enabled);
        assert_eq!(old.shell.persona.id, PersonaId::Chatgpt);
        assert!(old.shell.persona.motion);
        assert!(old.shell.persona.tap_lines);
        assert!(!old.shell.persona.voice_enabled, "舊設定不能自己得到語音");
    }

    #[test]
    fn old_shell_config_gets_a_disabled_unconfigured_azure_tts() {
        let old: Config =
            toml::from_str("[shell]\npause_shortcut = \"Ctrl+Alt+P\"\n").expect("old shell config");

        assert_eq!(old.shell.azure_tts, AzureTtsConfig::default());
        assert!(!old.shell.azure_tts.enabled);
        assert_eq!(old.shell.azure_tts.region, None);
        assert_eq!(old.shell.azure_tts.voice, AzureTtsVoice::HsiaoChen);
        assert_eq!(old.shell.local_tts, LocalTtsConfig::default());
        assert!(!old.shell.local_tts.enabled);
        assert!(!old.shell.persona.voice_enabled);
        assert_eq!(old.shell.usage, UsageConfig::default());
        assert!(!old.shell.usage.public_status_enabled);
        assert!(!old.shell.usage.reset_reaction);
        assert!(!old.shell.usage.local_sessions_enabled);
        assert!(old.shell.usage.local_sessions_dir.is_empty());
    }

    #[test]
    fn usage_config_round_trips_and_stays_off_by_default() {
        let mut config = Config::default();
        config.set_usage_from_page(
            UsagePublicStatusEnabled::new(true),
            UsageResetReactionEnabled::new(true),
            UsageLocalSessionsEnabled::new(true),
            "/tmp/synthetic-sessions".to_owned(),
        );
        let text = toml::to_string_pretty(&config).expect("serialize usage");
        let back: Config = toml::from_str(&text).expect("deserialize usage");
        assert!(back.shell.usage.public_status_enabled);
        assert!(back.shell.usage.reset_reaction);
        assert_eq!(
            back.shell.usage.local_sessions_dir,
            "/tmp/synthetic-sessions"
        );
        assert!(
            toml::from_str::<Config>("[shell.usage]\npublic_status_enabled = true\nunknown = 1\n")
                .is_err()
        );
    }

    #[test]
    fn azure_regions_have_stable_names_and_only_build_the_fixed_tts_endpoint() {
        let regions = [
            (AzureTtsRegion::EastAsia, "eastasia"),
            (AzureTtsRegion::SoutheastAsia, "southeastasia"),
            (AzureTtsRegion::JapanEast, "japaneast"),
        ];

        for (region, name) in regions {
            assert_eq!(region.as_str(), name);
            assert_eq!(
                serde_json::to_value(region).expect("serialize region"),
                serde_json::Value::String(name.to_string())
            );
            assert_eq!(
                serde_json::from_value::<AzureTtsRegion>(serde_json::Value::String(
                    name.to_string()
                ))
                .expect("deserialize region"),
                region
            );
            assert_eq!(region.host(), format!("{name}.tts.speech.microsoft.com"));
            assert_eq!(
                region.endpoint(),
                format!("https://{name}.tts.speech.microsoft.com/cognitiveservices/v1")
            );
        }
    }

    #[test]
    fn azure_zh_tw_voices_have_stable_api_names() {
        for (voice, name) in [
            (AzureTtsVoice::HsiaoChen, "zh-TW-HsiaoChenNeural"),
            (AzureTtsVoice::HsiaoYu, "zh-TW-HsiaoYuNeural"),
            (AzureTtsVoice::YunJhe, "zh-TW-YunJheNeural"),
        ] {
            assert_eq!(voice.as_str(), name);
            assert_eq!(
                serde_json::to_value(voice).expect("serialize voice"),
                serde_json::Value::String(name.to_string())
            );
            assert_eq!(
                serde_json::from_value::<AzureTtsVoice>(serde_json::Value::String(
                    name.to_string()
                ))
                .expect("deserialize voice"),
                voice
            );
        }
    }

    #[test]
    fn azure_tts_round_trips_without_changing_the_local_voice_gate() {
        let mut config = Config::default();
        config.shell.persona.voice_enabled = true;
        let persona_before = config.shell.persona;
        let shortcut_before = config.shell.pause_shortcut.clone();

        config.set_azure_tts_from_page(
            AzureTtsEnabled::new(true),
            Some(AzureTtsRegion::EastAsia),
            AzureTtsVoice::HsiaoYu,
        );

        assert_eq!(config.shell.persona, persona_before);
        assert_eq!(config.shell.pause_shortcut, shortcut_before);
        assert_eq!(
            config.shell.azure_tts,
            AzureTtsConfig {
                enabled: true,
                region: Some(AzureTtsRegion::EastAsia),
                voice: AzureTtsVoice::HsiaoYu,
            }
        );

        let text = toml::to_string_pretty(&config).expect("serialize Azure TTS");
        assert!(text.contains("region = \"eastasia\""), "{text}");
        assert!(text.contains("voice = \"zh-TW-HsiaoYuNeural\""), "{text}");
        let back: Config = toml::from_str(&text).expect("deserialize Azure TTS");
        assert_eq!(back.shell.azure_tts, config.shell.azure_tts);
        assert!(back.shell.persona.voice_enabled);
    }

    #[test]
    fn local_tts_round_trips_without_an_endpoint_field_or_touching_azure() {
        let mut config = Config::default();
        config.shell.persona.voice_enabled = true;
        let azure_before = config.shell.azure_tts;
        config.set_local_tts_from_page(LocalTtsEnabled::new(true));
        assert!(config.shell.local_tts.enabled);
        assert_eq!(config.shell.azure_tts, azure_before);
        let text = toml::to_string_pretty(&config).expect("serialize local TTS");
        assert!(text.contains("[shell.local_tts]"), "{text}");
        assert!(text.contains("enabled = true"), "{text}");
        assert!(!text.contains("endpoint"), "{text}");
        assert!(!text.contains("8231"), "{text}");
        assert!(!text.contains("127.0.0.1"), "{text}");
        let back: Config = toml::from_str(&text).expect("deserialize local TTS");
        assert_eq!(back.shell.local_tts, config.shell.local_tts);
        assert!(back.shell.persona.voice_enabled);
    }

    #[test]
    fn unknown_local_tts_endpoint_host_or_port_is_rejected() {
        for (text, offending) in [
            (
                "[shell.local_tts]\nendpoint = \"http://127.0.0.1:8231/tts\"\n",
                "endpoint",
            ),
            ("[shell.local_tts]\nhost = \"127.0.0.1\"\n", "host"),
            ("[shell.local_tts]\nport = 8231\n", "port"),
        ] {
            let error = toml::from_str::<Config>(text)
                .expect_err("local TTS must not accept destination fields");
            assert!(error.to_string().contains(offending), "{error:#}");
        }
    }

    #[test]
    fn unknown_azure_region_voice_or_key_is_rejected() {
        for (text, offending) in [
            ("[shell.azure_tts]\nregion = \"westus\"\n", "westus"),
            (
                "[shell.azure_tts]\nvoice = \"zh-TW-SomeoneElseNeural\"\n",
                "SomeoneElse",
            ),
            (
                "[shell.azure_tts]\nsubscription_key = \"must-not-live-in-toml\"\n",
                "subscription_key",
            ),
        ] {
            let error = toml::from_str::<Config>(text)
                .expect_err("unknown Azure TTS values must fail closed");
            assert!(error.to_string().contains(offending), "{error:#}");
        }
    }

    #[test]
    fn legacy_neutral_migrates_to_chatgpt_without_enabling_voice() {
        let old: Config = toml::from_str(
            "[shell.persona]\nenabled = false\nid = \"neutral\"\nmotion = false\ntap_lines = false\nvoice_enabled = true\n",
        )
        .expect("legacy neutral persona");

        assert_eq!(old.shell.persona.id, PersonaId::Chatgpt);
        assert!(!old.shell.persona.enabled);
        assert!(!old.shell.persona.motion);
        assert!(!old.shell.persona.tap_lines);
        assert!(
            !old.shell.persona.voice_enabled,
            "移除 neutral 不得把舊檔裡無效的語音值變成新同意"
        );

        let migrated = toml::to_string_pretty(&old).expect("serialize migrated persona");
        assert!(migrated.contains("id = \"chatgpt\""), "{migrated}");
        assert!(migrated.contains("voice_enabled = false"), "{migrated}");
    }

    #[test]
    fn every_persona_id_and_local_switch_survives_a_round_trip() {
        for id in [
            PersonaId::Chatgpt,
            PersonaId::Claude,
            PersonaId::Gemini,
            PersonaId::Grok,
            PersonaId::Deepseek,
            PersonaId::Qwen,
            PersonaId::Mistral,
            PersonaId::Venice,
            PersonaId::Sakana,
            PersonaId::Perplexity,
            PersonaId::Glm,
            PersonaId::Kimi,
            PersonaId::Hunyuan,
            PersonaId::Minimax,
            PersonaId::Nemotron,
            PersonaId::Cohere,
            PersonaId::Mimo,
        ] {
            let mut config = Config::default();
            config.shell.persona = PersonaConfig {
                enabled: false,
                id,
                motion: false,
                tap_lines: false,
                voice_enabled: true,
                consent_read_aloud: true,
            };
            let text = toml::to_string_pretty(&config).expect("serialize persona");
            let back: Config = toml::from_str(&text).expect("deserialize persona");
            assert_eq!(back.shell.persona, config.shell.persona, "{id:?}");
        }
    }

    #[test]
    fn settings_page_persona_write_cannot_change_the_unexposed_voice_gate() {
        let mut config = Config::default();
        config.shell.persona.voice_enabled = true;
        config.set_persona_from_page(
            PersonaVisible::new(false),
            PersonaId::Grok,
            PersonaMotionEnabled::new(true),
            PersonaTapLinesEnabled::new(false),
        );

        assert_eq!(config.shell.persona.id, PersonaId::Grok);
        assert!(!config.shell.persona.enabled);
        assert!(config.shell.persona.motion);
        assert!(!config.shell.persona.tap_lines);
        assert!(
            config.shell.persona.voice_enabled,
            "換外觀的設定頁沒有畫聲音同意，不能重設那道 gate"
        );

        assert_eq!(
            serde_json::to_value(PersonaVisible::new(false)).expect("visible JSON"),
            serde_json::Value::Bool(false)
        );
        assert_eq!(
            serde_json::to_value(PersonaMotionEnabled::new(true)).expect("motion JSON"),
            serde_json::Value::Bool(true)
        );
    }

    #[test]
    fn consent_read_aloud_defaults_off_and_round_trips_both_choices_on_disk() {
        let legacy: Config = toml::from_str("[shell.persona]\nvoice_enabled = true\n").unwrap();
        assert!(!legacy.shell.persona.consent_read_aloud().get());
        let dir = std::env::temp_dir().join(format!(
            "sister-consent-read-aloud-{}-{}",
            std::process::id(),
            crate::now_ms()
        ));
        let path = dir.join("config.toml");
        for enabled in [true, false] {
            Config::update(&path, |config| {
                config.shell.persona.voice_enabled = !enabled;
                config.set_consent_read_aloud(PersonaConsentReadAloud::new(enabled));
                Ok(())
            })
            .unwrap();
            let loaded = Config::load(&path).unwrap();
            assert_eq!(loaded.shell.persona.consent_read_aloud, enabled);
            assert_eq!(loaded.shell.persona.consent_read_aloud().get(), enabled);
            assert_eq!(
                serde_json::to_value(loaded.shell.persona.consent_read_aloud()).unwrap(),
                serde_json::json!(enabled)
            );
            assert_eq!(loaded.shell.persona.voice_enabled, !enabled);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn persona_voice_has_one_typed_immediate_setter() {
        let mut config = Config::default();
        assert!(!config.shell.persona.voice_enabled);
        config.set_persona_voice_from_page(PersonaVoiceEnabled::new(true));
        assert!(config.shell.persona.voice_enabled);
        config.set_persona_voice_from_page(PersonaVoiceEnabled::new(false));
        assert!(!config.shell.persona.voice_enabled);
    }

    #[test]
    fn persona_ui_getters_keep_four_asymmetric_switches_apart() {
        let persona = PersonaConfig {
            enabled: false,
            id: PersonaId::Gemini,
            motion: true,
            tap_lines: false,
            voice_enabled: true,
            consent_read_aloud: false,
        };

        assert!(!persona.visible().get());
        assert!(persona.motion_enabled().get());
        assert!(!persona.tap_lines_enabled().get());
        assert!(persona.voice_enabled().get());
        assert_eq!(persona.id, PersonaId::Gemini);
    }

    #[test]
    fn an_unknown_persona_id_is_rejected_instead_of_becoming_someone_else() {
        let err = toml::from_str::<Config>("[shell.persona]\nid = \"astor\"\n")
            .expect_err("a misspelled persona must not silently fall back");
        assert!(err.to_string().contains("astor"), "{err:#}");
    }

    /// 空字串是「使用者關掉了熱鍵」，不是「還沒設定」——所以它要能存進去、
    /// 讀回來還是空的。用 `Option<String>` 或把空字串當成沒填的話，關掉的那
    /// 個人下次開機會發現熱鍵自己回來了。
    #[test]
    fn turning_the_shortcut_off_survives_a_round_trip() {
        let mut cfg = Config::default();
        cfg.shell.pause_shortcut = String::new();
        let text = toml::to_string_pretty(&cfg).expect("serialize");
        let back: Config = toml::from_str(&text).expect("deserialize");
        assert_eq!(back.shell.pause_shortcut, "");
    }

    #[test]
    fn a_misspelled_key_is_rejected_instead_of_silently_ignored() {
        // 這裡真正保護的不是「已經刪掉的欄位」，而是**打錯字的隱私規則**。
        // 少了 `deny_unknown_fields`，`excluded_app` 會被 serde 安靜地丟掉，
        // 於是使用者手上有一條讀起來完全正確、卻永遠不會命中的排除規則——
        // 他以為銀行網頁沒被錄，其實從第一天就在錄。
        //
        // 寧可開不起來。開不起來會被看見，而一條不命中的規則不會。
        let typos = [
            (
                "[privacy]\nexcluded_app = [\"1password\"]\n",
                "excluded_app",
            ),
            ("[capture]\nstore_image = false\n", "store_image"),
            // 曾經存在、後來刪掉的欄位（理由見 `RetentionConfig` 的說明）。
            // 舊設定檔會被指名擋下，而不是繼續調一個沒人在讀的數字。
            ("[retention]\nthumbs_days = 7\n", "thumbs_days"),
            (
                "[retention]\nmax_disk_gb_per_day = 5\n",
                "max_disk_gb_per_day",
            ),
            ("[shell]\ndeveloper_mod = true\n", "developer_mod"),
            // 連區塊名稱打錯都要擋——那是 `Config` 自己那一層。
            ("[privacyy]\nexcluded_apps = []\n", "privacyy"),
        ];
        for (text, offending) in typos {
            let Err(err) = toml::from_str::<Config>(text) else {
                panic!("`{offending}` 應該要讓設定檔開不起來，而不是被安靜忽略");
            };
            let msg = err.to_string();
            assert!(
                msg.contains(offending),
                "錯誤訊息必須指名是哪個 key 出問題，否則使用者第一個念頭\
                 就是把 deny_unknown_fields 拿掉：{msg}"
            );
        }
    }

    #[test]
    fn banking_urls_are_blocked_whatever_shape_the_host_takes() {
        // 迴歸測試：原本的規則寫成 `*://*/*netbank*`，把關鍵字綁在路徑上，
        // 於是 https://netbank.example.com/transfer 一路被錄了下來。
        // 規則必須是「出現在網址任何位置」，不能依賴網址的結構。
        let p = PrivacyConfig::default();
        for url in [
            "https://netbank.example.com/transfer",
            "https://www.netbank.example.com/transfer",
            "https://example.com/netbank/transfer",
            "https://cathaybk.com.tw/transfer",
            "https://www.cathaybk.com.tw/net/transfer",
            "https://ebank.megabank.com.tw/",
            "https://accounts.google.com/signin/v2",
            "https://app.example.com/login?next=/",
        ] {
            assert!(
                p.check(&focus("chrome.exe", "Bank", Some(url)))
                    .is_blocked(),
                "must block {url}"
            );
        }
    }

    #[test]
    fn ordinary_urls_still_get_through() {
        // 排除規則太寬會讓她變成瞎子，一樣是 bug
        let p = PrivacyConfig::default();
        for url in [
            "https://github.com/TED-H-com/AI-Sister",
            "https://bill.cht.com.tw/query",
            "https://docs.rs/rusqlite/latest/rusqlite/",
            "https://news.ycombinator.com/item?id=1",
            // 底下這幾條是照著 `ordinary_apps_still_get_recorded` 的教訓補的：
            // 那份名單本來只有五個，兩個真的 bug 就從缺口走過去。網址這邊
            // 本來也只有上面四條，而它們一條都沒碰到 `*password*` / `*/login*`
            // ——也就是預設規則裡最寬的那兩條，從來沒有人量過它們掃到誰。
            "https://developer.mozilla.org/en-US/docs/Web/HTTP/Headers",
            "https://crates.io/crates/rusqlite",
            "https://mail.google.com/mail/u/0/#inbox",
            "https://calendar.google.com/calendar/u/0/r",
            "https://docs.google.com/document/d/abc/edit",
            "https://en.wikipedia.org/wiki/Online_banking",
            "https://zh.wikipedia.org/wiki/密碼學",
        ] {
            assert!(
                !p.check(&focus("chrome.exe", "ok", Some(url))).is_blocked(),
                "must allow {url}"
            );
        }
    }

    /// 量過之後，這四個是**現在真的擋掉了**的，而它們一個秘密都沒有。
    ///
    /// 寫成斷言而不是註解，因為「知道它會這樣」和「它改了會有人發現」是兩件
    /// 事。`*password*` 是一條字串比對，它掃過的是他一整天讀過的每一個網址
    /// ——而他正在寫的就是一個跟登入、憑證有關的產品，這幾頁是他的日常。
    ///
    /// 症狀和 `obs` 命中 Obsidian 一模一樣：那一頁上她什麼都記不住，而畫面上
    /// 只有一行沒有解釋的 `excluded url`。
    ///
    /// **沒有直接把規則改窄。** 這是公開文件裡寫過的隱私預設值，而漏擋的方向
    /// 是把密碼錄進去——要動它得先講清楚換來什麼，那是產品決定，不是修 bug。
    /// 這個測試在的意義是：那個決定做出來的時候，這裡會紅，而不是沒有人發現。
    #[test]
    fn the_price_the_default_url_rules_currently_charge() {
        let p = PrivacyConfig::default();
        for url in [
            "https://docs.djangoproject.com/en/5.0/topics/auth/passwords/",
            "https://stackoverflow.com/questions/12345/how-to-hash-a-password",
            "https://nextjs.org/docs/app/building-your-application/authentication/login",
            // 密碼管理員的**官網**。金庫是桌面程式，`excluded_apps` 早就擋了；
            // 這裡擋掉的只是它的定價頁。
            "https://1password.com/pricing",
        ] {
            assert!(
                p.check(&focus("chrome.exe", "ok", Some(url))).is_blocked(),
                "{url} 現在擋不住了——規則改窄是好事，但這張現況照片要跟著更新"
            );
        }
    }

    #[test]
    fn chat_apps_are_not_treated_as_screen_sharing() {
        // 迴歸測試：slack 曾在螢幕分享清單裡，於是整個工作日最重要的
        // 對話永遠不會被記得。分不出「正在分享」就不該整個 app 封殺。
        let p = PrivacyConfig::default();
        for app in ["slack.exe", "discord.exe", "Slack"] {
            assert!(
                !p.check(&focus(app, "#general", None)).is_blocked(),
                "{app} must be recorded"
            );
        }
    }

    #[test]
    fn real_meeting_apps_still_pause_capture() {
        let p = PrivacyConfig::default();
        for app in [
            "Zoom.exe",
            "ms-teams.exe",
            "webex",
            "obs64.exe",
            "TeamViewer",
        ] {
            let v = p.check(&focus(app, "Meeting", None));
            assert!(v.is_blocked(), "{app} must pause capture");
            assert!(v.reason().unwrap_or_default().contains("screenshare"));
        }
    }

    fn rules_off() -> PrivacyConfig {
        PrivacyConfig {
            excluded_apps: Vec::new(),
            excluded_titles: Vec::new(),
            excluded_urls: Vec::new(),
            ..PrivacyConfig::default()
        }
    }

    /// 三個平台的身分都擋，而且空的排除清單關不掉。
    #[test]
    fn her_own_window_is_blocked_with_no_exclusion_rules() {
        let privacy = rules_off();
        assert!(
            privacy.excluded_apps.is_empty()
                && privacy.excluded_titles.is_empty()
                && privacy.excluded_urls.is_empty()
        );
        for key in OWN_APP_KEYS {
            assert_eq!(
                privacy.check(&app(key)),
                Exclusion::OwnWindow,
                "{key} 應該是她自己的視窗"
            );
        }
    }

    #[test]
    fn her_window_match_uses_the_lowercased_app_key() {
        let privacy = rules_off();
        assert_eq!(
            privacy.check(&app("Sister-Desktop.EXE")),
            Exclusion::OwnWindow
        );
    }

    #[test]
    fn names_that_only_look_like_hers_stay_allowed() {
        let privacy = rules_off();
        for id in [
            "sister.exe",
            "my-sister-desktop.exe",
            "sister-desktop-helper.exe",
            "ai-sister",
            "com.ted-h.ai-sister.helper",
        ] {
            assert_eq!(privacy.check(&app(id)), Exclusion::Allowed, "{id} 不是她");
        }
    }

    /// 她的判定在敏感欄之前。焦點在密碼欄上仍回 OwnWindow，不改寫成
    /// sensitive field 那條稽核理由。
    #[test]
    fn her_window_wins_over_a_focused_sensitive_field() {
        let context = PrivacyContext::known(
            FocusSnapshot {
                app_id: Some("sister-desktop.exe".into()),
                ..Default::default()
            },
            SensitiveFieldState::Focused,
            BrowserUrlState::NotApplicable,
        );
        assert_eq!(rules_off().check(&context), Exclusion::OwnWindow);
    }

    #[test]
    fn unknown_privacy_context_stays_blocked_when_her_window_exists() {
        assert_eq!(
            rules_off().check(&PrivacyContext::Unknown),
            Exclusion::Blocked("privacy context unavailable".to_string())
        );
    }

    #[test]
    fn own_window_is_blocked_and_names_its_reason() {
        assert!(Exclusion::OwnWindow.is_blocked());
        assert_eq!(Exclusion::OwnWindow.reason(), Some(OWN_WINDOW_REASON));
    }

    #[test]
    fn clipboard_copied_from_her_window_is_own_window_not_an_exclusion_rule() {
        let privacy = rules_off();
        assert_eq!(
            privacy.check_clipboard_source(Some("sister-desktop.exe")),
            Exclusion::OwnWindow
        );
        assert_eq!(
            privacy.check_clipboard_source(Some("  SISTER-DESKTOP  ")),
            Exclusion::OwnWindow
        );
        // 子字串規則會命中她的檔名；整串相等仍然先回 OwnWindow。
        let mut substring = privacy;
        substring.excluded_apps = vec!["sister".into()];
        assert_eq!(
            substring.check_clipboard_source(Some("sister-desktop.exe")),
            Exclusion::OwnWindow
        );
        assert_eq!(
            substring.check(&app("sister-desktop.exe")),
            Exclusion::OwnWindow
        );
    }
}
