# AGENTS.md — 給接手的 agent

一句話：**AI-Sister 是一個在 Windows 上安靜看著螢幕、事後答得出「我昨天在幹嘛」、
而且每一句話都點得開證據的本機記錄器。**「本機」指的是錄下的截圖、OCR 與記憶留在
這台機器**；腦（L2/L3）接的是使用者自己已經裝好的 CLI agent，不是內建的 HTTP
client。產品只有五條具名、窄化的內建 outbound：desktop 的 Persona 固定素材包使用者發起
GET；alpha.110 預設關閉、另行同意後只替最新新答案或手動重播送正文的 Azure TTS POST；
預設關閉的本機 BreezyVoice loopback（只連 127.0.0.1:8231 的 GET /health 與 POST /tts）；
預設關閉、設定頁明確開啟後對 LimitReset 固定 status／latest 的公開看板 GET；以及
`sister watch` 該次明確指定環境變數後，由 `sister-notify[discord]` 只向
`discord.com/api/webhooks/<id>/<token>` POST typed、去文字化的收尾報告。第五條不收
question／畫面文字／app／網址／路徑／memory id，webhook 不進參數、設定、log 或 DB；
全停 admission 必須活過 transport。這些能力不能擴散到 recorder／core／capture／brain／
hands 或 WebView。

先讀 `docs/PHASES.md`（路線圖，退場條件就是驗收條件）、`docs/SPEC.md`、`docs/PRODUCT.md`。
**接手先讀 `docs/HANDOFF-CODEX.md`**（交接紀錄，含目前狀態與下一步）。
更早的 living plan 在 `.handoff/PLAN.md`（刻意不進 git，只在工作目錄裡）。

## 零、全域交付與產品文案規則（所有功能、所有 surface）

這不是某一頁或某一項功能的例外規則。它套用到整個 repo：主視窗、設定、安裝／升級、
錯誤與空狀態、CLI、網站、文件、release note，以及之後新增的每一條能力。

- **一條能力要嘛端到端做好再露出，要嘛整條留在產品外。** 不把半成品、占位選項、
  暫時設定、temporary guard、未接完的按鈕或「之後會補」文字交給使用者。完整是指正常路、
  失敗路、停止／取消、重開後狀態與對應測試一起成立；不是畫面先出現再用說明補洞。
- **產品介面不講開發過程。** `defect`、`harness`、workaround、尚在更新、可能缺設定、
  尚未驗證、內部 guard、實作限制與 agent 的自我辯護都不是使用者下一步，不能塞進主流程。
  開發中的精確證據留在測試、commit 與必要的 handoff；只記會影響接手或驗收的事，短寫，
  不替未完成的 surface 寫一篇但書。
- **不把責任推回使用者。** 不用「請自行確認／自行承擔／可能是你的設定／你可以研究」替產品
  沒做完的部分收尾。能由程式判斷、修復、保留或拒絕的，就由程式做完；需要使用者決定時，
  只呈現真正會改變結果的選擇與直接後果。
- **主流程 concise，細節一處完整。** 每個 surface 優先只說「目前狀態、可做動作、動作結果」；
  短句、明確按鈕、沒有旁枝。法律條款、資料邊界、第三方條件與完整技術說明集中在安裝畫面
  最下方的單一連結或獨立最後一頁，不能沿途重複轟炸。隱私同意仍須在真正授權動作前完整、
  可讀且 fail-closed，但不要散落成每一頁的免責聲明。
- **錯誤訊息是修復入口，不是辯護稿。** 說清楚哪個動作沒完成、目前資料有沒有改變、唯一可用的
  下一步；不猜原因、不列一串使用者無法採取的內部可能性。診斷細節進可展開的詳細頁或 log。
- **完成後才寫對外說明。** 先把垂直切片推到底、跑完 gate、在正式 artifact 上驗收，再一次寫準
  文件與 release note。不得用大量 disclaimer 代替完成度，也不得為了寫說明停在半套狀態。

---

## 一、方針（負責人 Ted，2026-08-22 定案）

> 「我認為我們不要卡在一直驗證，我們照 milestone 推進，如果真的有問題再回頭修。」

2026-08-23 又把順序講得更明白：**先把要的功能做成功、把體驗做好，再研究怎麼
優化容量。** 容量仍照實量、錯帳仍要修，但不再擋功能 milestone；不要為了湊
`<300MB/天` 自己停工、改圖額度或重構 schema。等功能與體驗成形後再回來優化。

**預設＝照 `docs/PHASES.md` 的退場條件往前推，做完就切 tag 發 release。**
不要自己發明驗收標準、不要為了一個小地方開對抗式稽核、不要在已經量完的東西上再繞一圈。
（前一輪的教訓：對 `sister bench` 做了三回合稽核、20 個 agent、約 230 萬 token，
產品程式碼落地零行。那是 scope drift，不是嚴謹。）

**唯一的例外——同意書／隱私那條路，維持對抗式驗證。**
因為其他缺陷的失敗模式是「出問題再回頭修」，這條的失敗模式是
**「她開始寫使用者剛剛關掉的截圖」**——那不是 bug report，那是 README 第一句話破掉。
範圍很小（`ops.rs` 的 consent gate、`crates/sister-core/src/consent.rs`、
`scripts/check-consent-*.{py,mjs}`、`scripts/check-no-network.sh`、
`scripts/check-no-keylogging.py`），守它很便宜。

**節奏**：有執行檔他就下載測，沒有就繼續推。不要停下來等回覆；做完一段就切 tag。
一次多做一點再叫他測。

### Persona asset 網路邊界（alpha.102 起）

- alpha.110 起，四姊妹與 13 位閨密各有一套 bundled workplace 分層 rig；
  只選 402 張 PNG，合計 35,140,885 bytes，不把 5.2 GB 候選、其他服裝、
  reaction、raw receipt 或 debug 圖塞進 release。畫面只建當前人的 21–26 層；
  全層解碼成功才從 bundled WebP 切過去，任一檔壞掉就留在 WebP。alpha.114
  起這 17 張退路／設定選角圖是同一 workplace canvas 縮出的 640×640 透明全身
  WebP，合計 1,031,124 bytes，不再是方形半身圖。兩批素材的來源、bytes、
  SHA-256、owner grant 與 Apache-2.0
  圖像授權排除分別寫在 `apps/desktop/ui/personas/` 與
  `apps/desktop/ui/persona-reels/`。由 ChatGPT preview 衍生的五個 app icon 另由
  `apps/desktop/src-tauri/icons/{manifest.json,NOTICE.md}` 固定 exact 464,143 bytes、
  recipe 與 owner grant。預設 ChatGPT，沒有 Neutral，也沒有
  S/T/C/G/X glyph fallback。舊 `neutral` 設定只遷移成 ChatGPT 並關聲。

- alpha.119 起，17 位角色每位都有 bundled 基本語音 8 句＋擴充語音 24 句，恰好
  544 段 Ogg Opus、8,895,060 bytes；alpha.132 起另有每位 20 句、共 340 段閒話短句、
  2,249,872 bytes，那一包是唯一不必先點角色或朗讀開關就會出聲的（只有 idle-giggle
  與 answer-beat 兩個出口，其餘關卡照舊）；alpha.149 起同意書朗讀改成一顆開關，
  出廠關閉，使用者按開之後才逐張出聲。runtime 必須完整驗過 manifest 的 17×32 roster、
  line/pack/use/text/triggers/path/bytes/hash/duration 才啟用整庫；固定語音只由 trusted
  角色操作或 exact 日常短句啟動，不叫 CLI、不連網、不借 `localService`。一般問題照舊
  走記憶／CLI；動態答案只有另一顆本機朗讀按鈕能用 `localService`。WAV、reference、
  QC report 與 voice-lab 工作檔永遠不進 repo。

- `crates/sister-assets` 在 root workspace，預設 feature 集合**沒有** `download`；只有
  desktop 明確啟用。不要把 HTTP client 直接加進 `sister-desktop`，更不能加進
  recorder／core／capture／brain／hands。
- 唯一 request 是使用者看見 `cdn.ted-h.com`、73,261,088 bytes 與資料邊界後明確按下，
  對內嵌 allowlist 的 exact hash path 做至多一次 HTTPS `GET`。不 redirect／proxy／
  retry，不送 cookie／credentials／authorization／referrer／query／body，不先 `HEAD`
  或逐物件抓。切換 persona 不改 method／URL／headers／body。
- embedded authority 是舊 fixed-voice pack 的 descriptor + exact origin/path allowlist +
  四姊妹 selected public rights projection + 完整 manifest 的 canonical hash；**不是**約
  2.1 MB 的完整 11 人 manifest。73,261,088-byte pack 的 SHA-256 是
  `7d98e0d18c470f82818e8ada67208847c3cf4ff5c10cb5f99f9215191e981f30`，集體 pin
  946 entries；真正使用的 selected entries 再逐檔驗 size／hash／rights binding。
- cache 固定在 `Config::default_data_dir()/persona-assets-v1`，`--data-dir` 不搬；memory
  export／forget／prune 不碰，Persona 撤回才清 exact release。失敗或損毀只停用舊
  fixed voice，保留 bundled rig 與 WebP 退路，不得自動連線修復。
- HTTP 在 native Rust；所有 WebView CSP 繼續只准 IPC，**不要把 CDN 加進
  `connect-src`／`img-src`／`media-src`**。一般 CI 也不打真 CDN。
- 本機語音只接受 WebView 明確標成 `localService` 的中文 voice；找不到就靜音，不得
  自動換 remote voice。角色台詞與**本機**答案朗讀都要由 trusted click 開始，不 autoplay。

### Azure TTS 網路邊界（alpha.109 起）

- 本機 `localService` 語音仍是預設；Azure 預設關閉，而且兩條路**都不互相自動
  fallback**。只有設定明確啟用、region 與 voice 都是 typed allowlist、Windows
  Credential Manager 有 key、第四張 `azure-tts` 同意有效，最新一次使用者提問的
  答案完成時才自動建立一個請求；trusted 手動重播會再建立一個。開機、設定／狀態
  重讀、demo、舊答案重畫、角色、錄製或記憶事件都是 0 POST。alpha.109 的逐次點擊
  第四張不能授權自動送出，alpha.110 必須只重簽第四張；前三張繼續有效。
- `crates/sister-tts` 的預設 feature 沒有 Azure HTTP；只有 desktop 明確啟用。region
  嚴格只有 `eastasia`、`southeastasia`、`japaneast`，各自只准 native Rust 對
  `https://<region>.tts.speech.microsoft.com/cognitiveservices/v1` 做一個 HTTPS `POST`。
  不接受 renderer 傳 URL，不 redirect／proxy／retry，也不能把 TTS client 拿給 OCR、
  brain、hands 或 Persona 使用。
- POST 只含**當前答案正文原文**；它可能含姓名、電話與金額而且不先遮罩。不得夾帶
  截圖、來源連結／chip、memory id、整份資料庫或其他文字。第四張條文明講這個邊界；
  沒簽時一次都不呼叫 Azure，本機朗讀不受影響。
- subscription key 長期只存目前 Windows 使用者的 Credential Manager，fixed target 是
  `ted-h/AI-Sister/AzureSpeech/v1`；不進 `config.toml`、log、DB 或 export。使用者輸入時
  它會短暫存在 password 欄位與 Tauri IPC；保存後頁面立即清空，native 回條只准帶
  Present／Missing／Unreadable／Unsupported，不能把 secret 讀回 renderer。
- 不做文字或 MP3 cache；每份新答案與每次 trusted 手動重播都可能重新 POST。停止／換題立即讓 playback
  generation 失效，晚回來的音訊不得播放或快取；但 blocking native POST 不能中途 abort，
  最長仍可能跑到 45 秒 timeout，且 provider 可能已計入用量。UI 不得把「不再播放」寫成
  「網路請求已取消」。
- outbound helper 必須 by-value 吃掉跨行程 shared consent guard，並讓它活過完整 transport；
  最後一次 generation 檢查與 transport 也要握住和設定／key／consent mutation、native cancel
  共用的 fence。若 transport 先取得 fence，這些操作可能等到最長 45 秒；任何操作回覆成功後，
  舊 snapshot 絕不能才開始送。
- Microsoft 目前公開列 Azure Speech F0 neural TTS 每月 0.5 million characters；這是
  provider 方案，不是產品保證。是否可用、額度與費用以使用者 Azure 帳號、resource、
  方案及 Microsoft 當下規則為準。
- WebView CSP 繼續只准 IPC，**不要把 Azure host 加進 `connect-src` 或 `media-src`**。
  一般 CI 不打真 Azure。

### 本機台灣語音（BreezyVoice loopback）

- `crates/sister-tts` 的 `local` feature **沒有** ureq；desktop 才啟用。目的地釘死
  `127.0.0.1:8231` 的 GET `/health` 與 POST `/tts`。設定檔不准寫 endpoint／host／port。
  預設關閉；服務未就緒時設定頁不得畫成可用開關。失敗不得改走 `localService` 或 Azure。
- WebView CSP 繼續只准 IPC，**不要把 loopback 加進 `connect-src` 或 `media-src`**。

### 公開重置看板與本機用量（usage）

- `crates/sister-usage` 預設 feature **沒有** `public-status`；只有 desktop 明確啟用。
  唯一 GET 是 `https://limitreset.net/api/v1/status` 與 allowlist 的 `/api/v1/{product}/latest`。
  不 redirect／proxy／retry，不送 cookie／credentials／query／body。預設關閉；明確開啟或
  重新查詢才連線。全停與關閉立即讓 in-flight 結果作廢。
- LimitReset 是 CC BY 4.0 公開全球產品重置資料，不是帳號剩餘額度。預測不是確認。
  角色只在使用者選擇反應、且新確認的重置事件出現時說一句；開機舊事件不慶祝。
- 本機用量只讀使用者指定的絕對 session JSONL 目錄，不搜家目錄、不讀 auth。
  已觀察 token、額度快照、剩餘額度三格分開；剩餘不得由已用 token 或公開重置推算。
- WebView CSP 繼續只准 IPC，**不要把 limitreset.net 加進 `connect-src`**。

---

## 二、這個 repo 最常犯的那個錯（已落地 40 次）

**「每一行都是真的，湊起來在說謊」。** 典型長相：

- **兩種零長得一模一樣**：「我數過，是 0」和「我沒數過」印出同一個 `0`。
  → 用 `Option<T>`／明講「沒量到」，不要拿 `0`／`unwrap_or(0)` 兼差。
- **一句寫死的話宣布一件它沒查過的事**：錯誤訊息說「因為 X」，但程式從來沒檢查 X。
- **標籤和它描述的東西不同步**：表格那一列寫「縮到 1280」，實際抓的是原圖。
- **斷言斷在常數上**：測試綠了，但它斷的是自己寫死的那個值，不是程式算出來的。
- **一個計數變成假話**：改了資料來源，但那行「看過 N 次」數的還是舊集合。

**修這一類的時候特別容易再犯一次**（歷史上四十次裡有一大半是修法自己造出來的）：
為了消歧義加旗標，結果只釘了 `true` 那一面；或在同一份 diff 裡拿掉一個假計數，
又在另一個檔案寫一個新的。**改完問自己：這行字在「什麼都沒發生」那場會印成什麼？**

### 具名 struct 不夠，要 newtype

實測過兩次：把參數換成具名 struct 之後，「欄位名對、值填錯」照樣編得過、照樣全綠。
**要嘛用 newtype（`struct WantsImages(bool)`）讓接錯變成編譯錯誤，
要嘛把 getter 收進建構子（吃 `&Footprint` 而不是吃已經取出來的三個 `f64`）。**

---

## 三、地雷（每一條都是真的踩過的）

1. **`#[cfg(windows)]` 的接線層零執行覆蓋。** Linux 的 `cargo test` 連編都不編它；
   `scripts/check-windows.sh` 只有 `fmt`/`check`/`clippy`，**沒有 `cargo test`**；
   Windows CI 雖然跑 `cargo test --workspace`，但**沒有任何測試呼叫**
   `ops.rs` 的 `windows_record` 或 `bench::run`。
   **所以「四道閘門全綠」對那一層什麼都沒證明。** 動到那裡要自己做定點突變驗證。
   已知有效的解法：把純邏輯用 `#[cfg(any(windows, test))]` 搬進射程
   （`footprint_context`、`disk_footprint_report`、`ocr_table` 都這樣做，突變確實被抓到）。

2. **改到這幾個地方，commit 前一定要跑 `./scripts/check-windows.sh`**：
   任何 `#[cfg(windows)]`、`crates/sister-capture/src/windows/`、
   `crates/sister-capture/tests/windows_ocr.rs`、
   `apps/desktop/`。開發機的 `cargo` 編不到那半邊，只有這支腳本編得到。

3. **`apps/desktop/src-tauri/Cargo.lock` 會被 `check-windows.sh` 弄髒。**
   版本號是手改的（沒有腳本），所以每次 bump 版本都要記得重生鎖檔：
   `cargo metadata --manifest-path apps/desktop/src-tauri/Cargo.toml --format-version 1 --offline`。

4. **永遠不要用 `git checkout <file>` 還原被改過的檔案。**
   先 `cp file /tmp/bak`，改完 `cp /tmp/bak file`。（用 checkout 丟掉過未提交的工作。）

5. **CI runner 比開發機慢約 2.1 倍。** 不要拿本機實測的時間門檻當 CI gate，改測行為。

6. **Prettier 沒有在 CI 跑，而且已經有 11 個 UI 檔案過不了。不要順手重排版。**

7. **research/extracts/ 和 research/ted-repos-dna.md 是刻意不公開的**（`.gitignore` 裡，
   所以 clone 下來不會有——不要以為是誰刪掉了）。
   這是 public repo（`TED-H-com/AI-Sister`）。不要把它們推上去，也不要引用裡面的逐字內容。

8. **切完 tag 要確認 release job 真的把 exe 發出去了。**
   Linux job 一紅，release job 會被靜靜跳過。

9. **`check-pet-says-why.mjs` 裡，取樣的計時器和被取樣的計時器是兩支。**
   畫面上那個秒數是產品的 `setInterval(paintThinking, 1000)` 重畫出來的，
   **要連跳四次**才跨過四秒線；而測試用 `await tick(N)` 取樣，那是**只跳一次**的
   `setTimeout`。兩支排在同一個 event loop 上，機器一忙，跳四次的那支落後得多，
   取樣就讀到還沒重畫的舊字。餘裕算得出來：⑪ 那組上界 800 ms，上面那組只有 360 ms。
   2026-09-23 這個 race 讓**四輪派工白跑**，一族三條都中過。
   **不要用 `tick(N)` 去猜「它應該重畫幾次了」**——用 `awaitRepaint(p, 現況)` 等它
   真的變，期望值也不要寫死，拿測試自己的碼錶算（理由寫在那支函式上面）。
   同族的判準：**測試裡只要出現「等 N 毫秒然後斷言一個會隨時間變的值」，
   就先問那個值是誰重畫的、那支計時器要跳幾次。**

10. **一個旗標的不變式，要用原始碼結構守，不要只用情境守。**
    alpha.151 的 `showingProvisional` 要「為真當且僅當答案區裡只有那句承諾」。
    三個會替換答案區內容的函式裡，第三個（`showConsentCompletion`）沒有清掉它，
    而**拿掉那一行是 880 綠 0 紅**——因為那條路需要「同意書不是被問題打開的」，
    那個情境裡根本沒有 in-flight 的 `ask` 可以讓它失敗。**情境測不到。**
    會落到這一格的判準是：不變式講的是「**所有**寫入端都要做 X」，
    而其中某些寫入端走得到的情境，產品自己生不出來。
    改成數寫入端（`check-pet-says-why.mjs` 已有 `functionRanges()` 可以用）：
    掃出所有呼叫那個寫入動作的函式名，斷言每一支都做了 X、斷言設真的只有一處，
    **再加一條「真的抽到至少 N 個」的前提斷言**——否則掃描器空手的時候，
    前兩條會空轉著叫綠，而「掃到 0 個、每一個都合格」印出來和真的通過一模一樣。

---

## 四、閘門

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./scripts/check-windows.sh          # 動到 windows/ 或 apps/desktop/ 才需要，但很便宜
./scripts/check-no-network.sh       # 隱私：只准四條 desktop outbound 與 sister-notify 的 typed Discord watch POST；其餘無 client/socket，WebView 無遠端來源
```

CI（`.github/workflows/ci.yml`）另外還跑十幾支 `scripts/check-*.{py,mjs,sh}`，
每一支都在守一句**文件裡寫過的承諾**。加功能的時候順手看一眼有沒有哪支該跟著長。

---

## 五、實測到的數字與已定案取捨（不要再重新量，也不要推翻）

### 現況：alpha.46 的 CPU／RAM；alpha.47 的磁碟歸因（2026-08-23）

Ted 的真 Windows、1920×1080，錄 60 秒（71 拍）；當時在 Better Agent terminal
之間切換 workspace 寫程式：

| 項目 | 實測 | Phase 0 狀態 |
|---|---|---|
| CPU 平均 | **44.0%** | ✅ 已接受的活躍寫程式基準；仍照實量，但不再是 blocker |
| RAM 峰值 | **73.7 MB** | ✅ 通過 < 400 MB |

時間表仍幾乎全在 OCR：11 次 × 2407.6 ms = **26.48 秒，占 84%**；
抓圖 41 次 × 69.2 ms = 2.84 秒，OCR gate 41 次 × 26.4 ms = 1.08 秒。
changed-region 在這個正常寫程式情境裡 **10 次全部退回全幅，成功局部 0 張**，
OCR 嘗試像素 22,809,600 / 全幅候選 22,809,600（100%）。

**Ted 於 2026-08-23 選擇記憶密度優先**：保留現在的觀察頻率，CPU 44.0% 作為
Phase 0 已接受基準，不再用 `<3%` 擋 milestone，也不要發明 45% 之類的新門檻。
CPU 仍要每場照實印；SPEC §2.3 的 `<3%` 保留為長期產品目標，不是 Phase 0 gate。
不要再降 `OCR_LONG_EDGE`、重跑 changed-region 對抗稽核，或改做 DXGI 來追這一格。

alpha.47 的真 Windows 60 秒歸因已回收，不要再要求重跑診斷：

| 磁碟口徑 | 實測 |
|---|---|
| 畫面 | **2.7 MB** |
| 摘要所稱「其他」 | **2.9 MB** |
| 其中 `sister.db-wal` | **2.8 MB** |
| SQLite 邏輯配置增加 | **156 KB** |

收尾當時印出 **4.3GB/天，其中「其他」4.1GB/天**；這兩個數字把可重用 WAL
工作檔的短場淨變化當成每天永久增長，所以**不作 Phase 0 判決**。main 已把每日
計帳改成 SQLite 邏輯配置 + 畫面，WAL 只另列、不外推。按 156KB 邏輯配置粗算，
資料庫約 **219MB/天**；加上 **250MB/天**圖上限約 **469MB/天**，仍高於長期
目標。Ted 已定案先做功能與體驗，**容量優化延後且不再是目前 milestone blocker**。
保持現行圖額度，不要再算 75／250、不要為容量停下來問，也不要發一版只為重跑
相同診斷；直接進 Phase 2 功能。

### 歷史：alpha.44（保留來解釋走過的路，不是現在的 gate）

同一台真 Windows、1920×1080，錄 60 秒（82 拍）：CPU 38.8%、RAM 59.7MB、
磁碟 2.7GB/天。**當時**的 Phase 0 CPU 預算是 < 3%，所以報成超標 13 倍；
CPU 的 82% 是 OCR（8 次 × 2798.1 ms = 22.39 秒），抓圖只有 14%
（54 次 × 70.4 ms = 3.80 秒）。這組數字催生了縮圖 bench 與 changed-region，
不是叫下一個人再走一次。

- alpha.45 已實測排除縮圖：1568／1280 比原生更慢，1024 只快約 11% 且對兩次
  原生共同的 115 行完整字串命中 0 行。具體數字在 `docs/WINDOWS-CHECKLIST.md`。
- **擷取那條路已經結案，繼續不要動**：`sister bench` 量到建立 GDI 物件 0.0–0.1 ms
  （快取 bitmap 省不到東西）、CAPTUREBLT vs 純 SRCCOPY 兩組差值**正負號相反＝雜訊＝那個旗標不用錢**、
  BitBlt 42–48 ms 是全部。照 bench 自己的判準只有 DXGI 救得了——但抓圖不是
  alpha.46 的主成本，**不要做**。
- **磁碟「其他」已由 alpha.47 歸因為主要是 WAL；先前已排除的錯誤診斷仍不要再推一次：**
  `disk_at_start`（`ops.rs`）排在 `Db::open` 和 `Recorder::new` **之後**，所以建 schema
  那 ~176 KB 整包在基準線裡，從來沒被外推過。實測反而是全新資料庫第一場
  `disk_delta = 0`（schema 配出來的空頁吸收掉寫入），第一場**低報**。

---

## 六、寫給人看的字

這個產品的每一句 UI 文案都要能被驗證。文件和程式的用語跟著 repo 現有的走：
繁體中文、直述、不客套、**不要承諾程式沒有在做的事**。
`README.md:6`：「95% 的時間安靜，該說話的時候才說話，說的每一句都能點開證據。」

`docs/PHASES.md` 的 Phase 1 那節寫著**明確不做**：主動開口（她只回答，不先說話）、
interpreter、承諾表。有人拿「虛擬女友／會主動講話的數位人」當參考的時候，那是反方向。
