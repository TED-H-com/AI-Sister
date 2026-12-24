// 設定頁。和桌面姊妹一樣沒有打包步驟——這個檔案就是瀏覽器讀到的那個檔案。

const invoke = globalThis.__TAURI__?.core?.invoke ?? null;

const el = {
  path: document.querySelector("[data-path]"),
  brainSay: document.querySelector("[data-brain-say]"),
  brainTest: document.querySelector("[data-brain-test]"),
  brainCancel: document.querySelector("[data-brain-cancel]"),
  brainProviders: Object.freeze({
    claude: Object.freeze({
      card: document.querySelector("[data-brain-claude-card]"),
      status: document.querySelector("[data-brain-claude-status]"),
      action: document.querySelector("[data-brain-claude-action]"),
    }),
    codex: Object.freeze({
      card: document.querySelector("[data-brain-codex-card]"),
      status: document.querySelector("[data-brain-codex-status]"),
      action: document.querySelector("[data-brain-codex-action]"),
    }),
    gemini: Object.freeze({
      card: document.querySelector("[data-brain-gemini-card]"),
      status: document.querySelector("[data-brain-gemini-status]"),
      action: document.querySelector("[data-brain-gemini-action]"),
    }),
    grok: Object.freeze({
      card: document.querySelector("[data-brain-grok-card]"),
      status: document.querySelector("[data-brain-grok-status]"),
      action: document.querySelector("[data-brain-grok-action]"),
    }),
  }),
  personaEnabled: document.querySelector("[data-persona-enabled]"),
  personaId: document.querySelector("[data-persona-id]"),
  personaPicker: document.querySelector("[data-persona-picker]"),
  personaChoiceGroups: document.querySelector("[data-persona-choice-groups]"),
  personaPreview: document.querySelector("[data-persona-preview]"),
  personaPreviewMedia: document.querySelector("[data-persona-preview-media]"),
  personaPreviewName: document.querySelector("[data-persona-preview-name]"),
  personaPreviewGroup: document.querySelector("[data-persona-preview-group]"),
  personaPreviewState: document.querySelector("[data-persona-preview-state]"),
  personaTagline: document.querySelector("[data-persona-tagline]"),
  personaConsentReadAloud: document.querySelector("[data-persona-consent-read-aloud]"),
  personaMotion: document.querySelector("[data-persona-motion]"),
  personaTapLines: document.querySelector("[data-persona-tap-lines]"),
  personaAssets: document.querySelector("[data-persona-assets]"),
  personaAssetSummary: document.querySelector("[data-persona-asset-summary]"),
  personaDisclosure: document.querySelector("[data-persona-disclosure]"),
  personaRelease: document.querySelector("[data-persona-release]"),
  personaHost: document.querySelector("[data-persona-host]"),
  personaPackPath: document.querySelector("[data-persona-pack-path]"),
  personaSize: document.querySelector("[data-persona-size]"),
  personaBoundary: document.querySelector("[data-persona-boundary]"),
  personaProgress: document.querySelector("[data-persona-progress]"),
  personaAssetError: document.querySelector("[data-persona-asset-error]"),
  personaDownload: document.querySelector("[data-persona-download]"),
  personaRepair: document.querySelector("[data-persona-repair]"),
  personaCancel: document.querySelector("[data-persona-cancel]"),
  personaRemove: document.querySelector("[data-persona-remove]"),
  personaVoice: document.querySelector("[data-persona-voice]"),
  personaVoiceState: document.querySelector("[data-persona-voice-state]"),
  localTtsSection: document.querySelector("[data-local-tts-section]"),
  localTtsEnabled: document.querySelector("[data-local-tts-enabled]"),
  localTtsEndpoint: document.querySelector("[data-local-tts-endpoint]"),
  localTtsState: document.querySelector("[data-local-tts-state]"),
  azureSection: document.querySelector("[data-azure-section]"),
  azureEnabled: document.querySelector("[data-azure-enabled]"),
  azureRegion: document.querySelector("[data-azure-region]"),
  azureVoice: document.querySelector("[data-azure-voice]"),
  azureEndpoint: document.querySelector("[data-azure-endpoint]"),
  azureKey: document.querySelector("[data-azure-key]"),
  azureKeySave: document.querySelector("[data-azure-key-save]"),
  azureKeyDelete: document.querySelector("[data-azure-key-delete]"),
  azureConsent: document.querySelector("[data-azure-consent]"),
  azureState: document.querySelector("[data-azure-state]"),
  usageSection: document.querySelector("[data-usage-section]"),
  usageLocalEnabled: document.querySelector("[data-usage-local-enabled]"),
  usageLocalDir: document.querySelector("[data-usage-local-dir]"),
  usagePublicEnabled: document.querySelector("[data-usage-public-enabled]"),
  usageReaction: document.querySelector("[data-usage-reaction]"),
  usageEndpoint: document.querySelector("[data-usage-endpoint]"),
  usageAttribution: document.querySelector("[data-usage-attribution]"),
  usageRefresh: document.querySelector("[data-usage-refresh]"),
  usageState: document.querySelector("[data-usage-state]"),
  usageBoard: document.querySelector("[data-usage-board]"),
  loginStartup: document.querySelector("[data-login-startup]"),
  loginStartupSay: document.querySelector("[data-login-startup-say]"),
  loginStartupSection: document.querySelector("[data-login-startup-section]"),
  platformAccessSection: document.querySelector("[data-platform-access-section]"),
  platformScreenState: document.querySelector("[data-platform-screen-state]"),
  platformScreenOpen: document.querySelector("[data-platform-screen-open]"),
  platformAxState: document.querySelector("[data-platform-ax-state]"),
  platformAxOpen: document.querySelector("[data-platform-ax-open]"),
  platformAccessSay: document.querySelector("[data-platform-access-say]"),
  apps: document.querySelector("[data-apps]"),
  urls: document.querySelector("[data-urls]"),
  titles: document.querySelector("[data-titles]"),
  screenshare: document.querySelector("[data-screenshare]"),
  redact: document.querySelector("[data-redact]"),
  querylog: document.querySelector("[data-querylog]"),
  rememberTold: document.querySelector("[data-remember-told]"),
  framesDays: document.querySelector("[data-frames-days]"),
  textDays: document.querySelector("[data-text-days]"),
  lint: document.querySelector("[data-lint]"),
  health: document.querySelector("[data-health]"),
  captureOff: document.querySelector("[data-capture-off]"),
  machine: document.querySelector("[data-machine]"),
  unreadable: document.querySelector("[data-unreadable]"),
  combo: document.querySelector("[data-combo]"),
  clearCombo: document.querySelector("[data-clear]"),
  hotkeySay: document.querySelector("[data-hotkey-say]"),
  say: document.querySelector("[data-say]"),
  save: document.querySelector("[data-save]"),
  reload: document.querySelector("[data-reload]"),
};

// 設定頁只吃 classic script 預先放好的純本機公開投影。它沒有 prompt、voice、
// permission 或 URL；portrait 也必須逐格等於 `./personas/<id>.webp`。這裡驗的是
// renderer 真正要畫的 shape，不能因為 script 是 bundled 就拿未知欄位冒充可用。
const PERSONA_GROUPS = Object.freeze(["四姊妹", "13 位閨密"]);

function personaCatalogProjection() {
  const projection = globalThis.__AI_SISTER_PERSONA_CATALOG__;
  if (
    projection?.schema !== "ai-sister/persona-catalog/v1" ||
    !Array.isArray(projection?.personas) ||
    projection.personas.length !== 17
  ) {
    return Object.freeze([]);
  }

  const ids = new Set();
  const groupCounts = new Map(PERSONA_GROUPS.map((group) => [group, 0]));
  const catalog = [];
  for (const value of projection.personas) {
    if (
      typeof value?.id !== "string" ||
      !/^[a-z][a-z0-9]*$/u.test(value.id) ||
      ids.has(value.id) ||
      typeof value?.alias !== "string" ||
      value.alias.trim() === "" ||
      !PERSONA_GROUPS.includes(value?.group) ||
      typeof value?.tagline !== "string" ||
      value.tagline.trim() === "" ||
      value?.portrait !== `./personas/${value.id}.webp`
    ) {
      return Object.freeze([]);
    }
    ids.add(value.id);
    groupCounts.set(value.group, groupCounts.get(value.group) + 1);
    catalog.push(
      Object.freeze({
        id: value.id,
        alias: value.alias,
        group: value.group,
        tagline: value.tagline,
        portrait: value.portrait,
      }),
    );
  }
  if (groupCounts.get("四姊妹") !== 4 || groupCounts.get("13 位閨密") !== 13) {
    return Object.freeze([]);
  }
  return Object.freeze(catalog);
}

const PERSONA_CATALOG = personaCatalogProjection();
const PERSONA_BY_ID = Object.freeze(
  Object.fromEntries(PERSONA_CATALOG.map((persona) => [persona.id, persona])),
);
const PERSONA_TAGLINES = Object.freeze(
  Object.fromEntries(PERSONA_CATALOG.map((persona) => [persona.id, persona.tagline])),
);

function say(message, bad = false) {
  el.say.textContent = message;
  el.say.classList.toggle("bad", bad);
}

/**
 * 一行一條，空行丟掉，前後空白剪掉。
 *
 * 剪空白不是為了整齊：`" keepassxc"` 這條規則永遠不會命中任何 app 名稱，
 * 而使用者看著清單上那一行，會以為它擋住了。這是這一頁想擋掉的整類錯誤裡
 * 最不起眼、也最容易犯的一種。
 */
function toLines(text) {
  return text
    .split("\n")
    .map((s) => s.trim())
    .filter((s) => s !== "");
}

// ---------- Windows 登入項 ----------

const LOGIN_STARTUP_STATES = Object.freeze([
  "enabled",
  "disabled",
  "mismatch",
  "unreadable",
  "unsupported",
]);

let loginStartupView = null;
let loginStartupBusy = false;
let loginStartupReadRevision = 0;
let platformAccessView = null;

function loginStartupDetail(label, value) {
  if (typeof value !== "string") return `${label}：後端沒有回報`;
  return `${label}：${value === "" ? "（空值）" : value}`;
}

function loginStartupReason(value) {
  return typeof value === "string" && value !== "" ? `\n原因：${value}` : "";
}

/**
 * 畫的是 registry 現況，不是 config.toml 裡的一顆偏好。
 *
 * 五態各有一個不同的原生 checkbox 形狀：checked、unchecked、可修復的
 * indeterminate、不可判定的 disabled+indeterminate，以及這份執行檔根本不能
 * 管理的 disabled+unchecked。尤其不能把後兩種畫成一顆普通的「關」。
 */
function paintLoginStartup(raw, actionError = "") {
  if (!el.loginStartup || !el.loginStartupSay) return;
  const known = LOGIN_STARTUP_STATES.includes(raw?.state);
  const startupView = known
    ? raw
    : {
        state: "unreadable",
        reason: "後端沒有回傳可辨識的 Windows 登入項狀態。",
      };
  loginStartupView = startupView;

  el.loginStartupSay.classList.remove("ok", "bad");
  el.loginStartup.checked = startupView.state === "enabled";
  el.loginStartup.indeterminate =
    startupView.state === "mismatch" || startupView.state === "unreadable";
  el.loginStartup.disabled =
    loginStartupBusy ||
    startupView.state === "unreadable" ||
    startupView.state === "unsupported";

  let message;
  switch (startupView.state) {
    case "enabled":
      el.loginStartupSay.classList.add("ok");
      message =
        "已登錄：Windows 登入項精確符合這一版預期的命令。這只確認登錄值；" +
        "Windows 工作管理員仍可另外停用登入啟動。";
      break;
    case "disabled":
      message =
        "未登錄：這個 Windows 登入項目前不存在；下次登入不會由這一項啟動 AI-Sister。";
      break;
    case "mismatch":
      el.loginStartupSay.classList.add("bad");
      message =
        "命令不相符：Windows 登入項存在，但不是這一版預期的命令，不能算已開啟。" +
        "勾一下會修正並啟用。\n" +
        `${loginStartupDetail("預期", startupView.expected)}\n` +
        loginStartupDetail("目前", startupView.actual) +
        loginStartupReason(startupView.reason);
      break;
    case "unreadable":
      el.loginStartupSay.classList.add("bad");
      message =
        "狀態未知：讀不出 Windows 登入項，不能把它當成關閉。請按頁尾的「重讀」再試。" +
        loginStartupReason(startupView.reason);
      break;
    case "unsupported":
    default:
      message =
        "免安裝/診斷版需先用 Setup。這份執行檔不管理 Windows 登入項。" +
        loginStartupReason(startupView.reason);
      break;
  }

  if (actionError !== "") {
    el.loginStartupSay.classList.remove("ok");
    el.loginStartupSay.classList.add("bad");
    message = `${actionError}\n重新讀取後：${message}`;
  }
  el.loginStartupSay.textContent = message;
}

/**
 * 和設定檔並排、但不依賴設定檔的讀取。`load()` 一開始就送出這一趟；即使
 * settings_read 炸掉，registry 狀態仍要有自己的答案。
 */
async function refreshLoginStartup() {
  if (!el.loginStartup || !el.loginStartupSay) return;
  if (invoke === null) {
    paintLoginStartup({
      state: "unreadable",
      reason: "這一頁不是在 AI-Sister desktop 裡打開的。",
    });
    return;
  }
  // 寫入期間以寫入回條／失敗後讀回為準，頁尾重讀不插進去蓋掉它。
  if (loginStartupBusy) return;
  const revision = ++loginStartupReadRevision;
  try {
    const startupView = await invoke("login_startup_read");
    if (revision === loginStartupReadRevision) paintLoginStartup(startupView);
  } catch (err) {
    if (revision !== loginStartupReadRevision) return;
    paintLoginStartup({
      state: "unreadable",
      reason: String(err?.message ?? err),
    });
  }
}

async function setLoginStartup(event) {
  if (!el.loginStartup || !el.loginStartupSay || invoke === null) return;
  // 和素材下載一樣，會改外部狀態的入口只收真人／輔助科技送來的 trusted event。
  // 假事件甚至不該讓勾勾留在相反那面。
  if (event?.isTrusted !== true) {
    if (loginStartupView !== null) paintLoginStartup(loginStartupView);
    return;
  }
  if (loginStartupBusy || el.loginStartup.disabled) return;

  const enabled = el.loginStartup.checked === true;
  loginStartupBusy = true;
  ++loginStartupReadRevision;
  el.loginStartup.disabled = true;
  el.loginStartupSay.classList.remove("ok", "bad");
  el.loginStartupSay.textContent = enabled
    ? "正在登錄 Windows 登入項…"
    : "正在移除 Windows 登入項…";

  let startupView;
  try {
    startupView = await invoke("login_startup_set", { enabled });
  } catch (err) {
    const actionError = `變更 Windows 登入項失敗：${String(err?.message ?? err)}`;
    // set 失敗不代表它一定沒改到。再讀一次真相，不能把舊勾勾或使用者剛點的
    // 那一面當成結果；讀回也失敗才落到正式的 unreadable 態。
    let readView;
    try {
      readView = await invoke("login_startup_read");
    } catch (readErr) {
      loginStartupBusy = false;
      paintLoginStartup(
        {
          state: "unreadable",
          reason: `變更後也讀不回 Windows 登入項：${String(readErr?.message ?? readErr)}`,
        },
        actionError,
      );
      return;
    }
    loginStartupBusy = false;
    try {
      paintLoginStartup(readView, actionError);
    } catch {
      // 讀回來了。重畫失敗不說成讀不回。
      // 畫面會停在重畫寫到一半的樣子——這裡修不了那件事（painter 是同步的，
      // 再呼叫一次會丟在同一行）。這裡只負責不要說謊。
    }
    return;
  }
  loginStartupBusy = false;
  try {
    paintLoginStartup(startupView);
  } catch {
    // 登入項已經照回條寫好。重畫失敗不改口成變更失敗。
    // 畫面會停在重畫寫到一半的樣子——這裡修不了那件事（painter 是同步的，
    // 再呼叫一次會丟在同一行）。這裡只負責不要說謊。
  }
}

// ---------- macOS 擷取權限 ----------

function paintPlatformAccess(access, message = "", bad = false) {
  const mac = access?.platform === "macos";
  const windows = access?.platform === "windows";
  if (el.loginStartupSection) el.loginStartupSection.hidden = !windows;
  if (el.platformAccessSection) el.platformAccessSection.hidden = !mac;
  if (!mac) return;

  platformAccessView = access;

  const screenReady = access?.screen_recording === true;
  const axReady = access?.accessibility === true;
  if (el.platformScreenState) {
    el.platformScreenState.textContent =
      access?.screen_recording === null ? "讀不到" : screenReady ? "已開啟" : "未開啟";
  }
  if (el.platformAxState) {
    el.platformAxState.textContent =
      access?.accessibility === null ? "讀不到" : axReady ? "已開啟" : "未開啟";
  }
  if (el.platformScreenOpen) el.platformScreenOpen.hidden = screenReady;
  if (el.platformAxOpen) el.platformAxOpen.hidden = axReady;
  if (el.platformAccessSay) {
    el.platformAccessSay.classList.toggle("bad", bad);
    el.platformAccessSay.classList.toggle("ok", !bad && screenReady && axReady);
    el.platformAccessSay.textContent =
      message || (screenReady && axReady ? "畫面、讀字與隱私排除已就緒。" : "開啟兩項後即可開始記憶。");
  }
}

async function refreshPlatformAccess() {
  if (invoke === null) return;
  try {
    paintPlatformAccess(await invoke("platform_access_read"));
  } catch (err) {
    if (el.platformAccessSection?.hidden === false) {
      paintPlatformAccess(platformAccessView, String(err?.message ?? err), true);
    }
  }
}

async function openPlatformAccess(kind, event) {
  if (event?.isTrusted !== true || invoke === null) return;
  const button =
    kind === "screen-recording" ? el.platformScreenOpen : el.platformAxOpen;
  if (!button || button.disabled) return;
  button.disabled = true;
  let next;
  let failed = false;
  let openError;
  try {
    next = await invoke("platform_access_open", { kind });
  } catch (err) {
    failed = true;
    openError = err;
  }
  try {
    if (!failed) {
      paintPlatformAccess(next, "已開啟 macOS 設定；授權後切回這裡會自動更新。");
    } else {
      paintPlatformAccess(platformAccessView, String(openError?.message ?? openError), true);
    }
  } catch {
    // 系統設定已經照回條打開的那一臂，重畫失敗不改口成沒打開。
    // 畫面會停在重畫寫到一半的樣子——這裡修不了那件事（painter 是同步的，
    // 再呼叫一次會丟在同一行）。這裡只負責不要說謊。
  } finally {
    button.disabled = false;
  }
}

// ---------- 規則檢查 ----------

/**
 * 網址規則的即時檢查。判斷本身在 Rust 那邊（`suspicious_url_rules`），
 * 和 `sister doctor`、`record` 用的是**同一份**——三個地方各寫一次判斷，
 * 遲早會變成三個不一樣的答案。
 */
async function relint() {
  const rules = toLines(el.urls.value);
  await refreshHealth(rules);
  if (invoke === null || rules.length === 0) {
    el.lint.hidden = true;
    return;
  }
  try {
    paintLint(await invoke("lint_url_rules", { rules }));
  } catch {
    // 檢查器掛了不該擋住編輯。它是加分項，不是關卡。
    el.lint.hidden = true;
  }
}

function paintLint(bad) {
  el.lint.replaceChildren();
  for (const [rule, why] of bad) {
    const li = document.createElement("li");
    const name = document.createElement("span");
    name.className = "rule";
    name.textContent = rule;
    const reason = document.createElement("span");
    reason.className = "why";
    reason.textContent = why;
    li.append(name, reason);
    el.lint.append(li);
  }
  el.lint.hidden = bad.length === 0;
}

let lintTimer = null;
el.urls?.addEventListener("input", () => {
  // 每個按鍵都打一次 IPC 太吵；等他停手再說。
  clearTimeout(lintTimer);
  lintTimer = setTimeout(() => void relint(), 250);
});

/**
 * 整組規則到底生不生效。
 *
 * `relint()` 檢查的是**某一條**寫錯了；這一條檢查的是這台機器讀不到瀏覽器
 * 網址，於是**一條都不生效**——而那在每一條規則都寫得完美的時候照樣成立。
 * 以前唯一知道這件事的人是 recorder，它把那句話印進 `record.log`；使用者是
 * 在這一頁上打那些規則的，那句話該出現在這裡。
 *
 * 判斷在 Rust 那邊（`capabilities::Report::broken_privacy_rules`），和
 * `sister doctor`、`record` 用的是同一份。
 */
async function refreshHealth(urls) {
  if (invoke === null || !el.health) return;
  try {
    paintHealth(await invoke("privacy_health", { urls }), urls.length > 0);
  } catch {
    paintHealthUnaskable(urls.length > 0);
  }
}

/**
 * 「問不到」不可以印成空白。
 *
 * `paintHealth` 每一條路都會講一句話，所以空白在這一格只剩一個意思：**你一條
 * 規則都沒寫**，沒有那個問題要回答。他明明寫了、我們只是問不到答案的時候印
 * 空白，等於替一個沒問出口的問題填一個「沒事」。以前這裡是 `hidden = true`。
 */
function paintHealthUnaskable(hasRules) {
  if (!el.health) return;
  // 同一扇視窗可能先畫過 Working。只加 `.unknown` 會留下 `.ok`，而 CSS 裡
  // `.health.ok` 排在後面，最後看起來仍是綠的。
  el.health.classList.remove("ok");
  el.health.classList.add("unknown");
  el.health.textContent =
    "問不出這幾條規則會不會生效（設定或能力報告讀不出來）。" +
    "底下那幾條可能一條都沒在擋——sister doctor 問得到同一份答案。";
  el.health.hidden = !hasRules;
  // 問不到就什麼都不知道，包括總開關和輸入 hook。留著上一次的答案會讓那兩格
  // 變成「現在的狀況」，而它們可能是十分鐘前的。hook 要畫成 Unknown，
  // 不能藏掉；空白和已驗證可用原本就是同一個樣子。
  if (el.captureOff) el.captureOff.hidden = true;
  paintMachine([], "unknown");
}

/**
 * 總開關關著：這一整頁在描述一台不存在的機器。
 *
 * `capture.enabled = false` 的時候底下每一格照樣說「這幾條規則會生效」——而
 * 那句話沒有意義，因為沒有任何畫面進來。它和一台一切正常的機器在畫面上長得
 * 一模一樣。`sister doctor` 早就把這件事當成頭條（「看起來正常，但其實記不住
 * 東西」），而這一頁才是他真正在改設定的地方。
 */
function paintCaptureOff(off) {
  if (!el.captureOff) return;
  el.captureOff.classList.toggle("bad", off);
  el.captureOff.textContent = off
    ? "設定檔裡 [capture] enabled = false：她連開始都不會開始。" +
      "底下這幾條規則現在一條都不會被用到——不是因為壞掉，是因為根本沒有畫面進來。" +
      "把那一行改成 true（或刪掉）她才會真的錄。"
    : "";
  el.captureOff.hidden = !off;
}

/**
 * 不屬於底下任何一格的能力狀態。目前只有輸入 hook。
 *
 * 它以前和網址規則那幾句話擠在同一格裡，而那一格就在網址輸入框正下方——
 * 一個 hook 裝不上的人，讀到的是「我有一條網址規則寫壞了」。
 */
function paintMachine(issues, inputHook) {
  if (!el.machine) return;
  el.machine.classList.remove("bad", "unknown", "ok");
  const lines = issues.map((issue) => issue.message);
  const hasKnownFailure = issues.length > 0 || inputHook === "unavailable";

  // 這是 Rust DTO 的 closed set；每一態都要在這裡有明確的畫法。
  // 漏了欄位的舊 desktop 回應或未來的新值也一律 fail-unknown，
  // 不能因為「沒有 broken 訊息」就藏起來假裝可用。也不能在已知的 privacy
  // 警告後 early return：同一份報告裡的 hook Unknown 仍是一件不同的事。
  switch (inputHook) {
    case "available":
      break;
    case "unavailable":
      // 正常的 DTO 會同時帶著 core 產生的 InputHook reason；若 payload 不完整，
      // 仍不能把一個明確的 Unavailable 畫成空白。
      if (!issues.some((issue) => issue.about === "input_hook")) {
        lines.push("已探測：輸入 hook 裝不上，這一場的節奏訊號會是空的。");
      }
      break;
    case "unknown":
    default:
      lines.push("還不知道輸入 hook 裝不裝得上：這份能力報告沒有量到它。");
  }

  el.machine.textContent = lines.join("\n");
  el.machine.hidden = lines.length === 0;
  if (lines.length > 0) {
    el.machine.classList.add(hasKnownFailure ? "bad" : "unknown");
  }
}

function paintHealth(health, hasRules) {
  if (!el.health) return;
  // 每次都從無判決樣式開始；尤其要在 `at == null` 的早退之前清 `.ok`。
  // 否則同一頁上一拍的綠燈會蓋過下一拍的 Unknown。
  el.health.classList.remove("unknown", "ok");
  // 先把不屬於這一格的兩件事送去它們該去的地方。**在 `at === null` 那條早退
  // 路徑之前**：一台從沒錄過的機器，總開關可能就是關著的，而那正是他最該
  // 知道的時候——他還在設定，還沒按下開始。
  paintCaptureOff(health.capture_off === true);
  paintMachine(
    (health.broken ?? []).filter((b) => b.about !== "url_rules"),
    health.input_hook,
  );
  const urlRules = (health.broken ?? []).filter((b) => b.about === "url_rules");
  const privacyCapture = (health.broken ?? []).filter(
    (b) => b.about === "privacy_capture",
  );
  // **三種狀態，不是兩種。** 「沒有報告」和「都生效」以前會長得一樣，而那
  // 正是這一格要修的那種安靜——一個從沒錄過的人看到一片乾淨，會以為門關好了。
  //
  // 一條規則都還沒寫的時候不講「還不知道」：那句話問的是「你寫的這幾條會不會
  // 生效」，而他還沒寫。空輸入框底下掛一句警告只會變成背景雜訊。
  if (health.at === null || health.at === undefined) {
    el.health.classList.add("unknown");
    // 不寫死「還沒有人跑過記錄」。`capabilities::read` 對三件事都回 `None`
    // ——沒有這個檔、讀不出來、或內容不是我們寫的那個形狀——而它的註解說得
    // 很清楚：對讀的人來說那只是一句「還不知道」。還有第四種：桌面姊妹和
    // `sister record --data-dir X` 指到不同的資料夾，那台機器**天天在錄**，
    // 而「第一次開始記錄之後回來看這裡」那句話永遠不會成真。
    //
    // `.health` 是 `white-space: pre-line`，所以下面那個 `\n` 是真的斷行。
    // 需要它：不斷的話 `--data-dir` 會落在行尾被拆成「--」和「data-dir」，
    // 而這一頁的破折號全寫成「——」，於是行尾那個「--」讀起來像標點，整句
    // 裡唯一可行動的那一半就消失了。
    el.health.textContent =
      "還不知道這幾條會不會生效——這個資料夾裡沒有能力報告。\n" +
      "跑過一次 sister record 之後就會有。已經跑過卻還是這樣的話，" +
      "多半是它寫到別的 --data-dir 去了。";
    el.health.hidden = !hasRules;
    return;
  }
  // 「開始記錄的時候測到的」以前寫在這裡，而那句話本身就是那個 bug：這個檔案
  // 開機寫一次就凍住，於是 UIA 半路投降之後的那幾小時，這一頁拿著一份開機時的
  // 「一切正常」什麼都不說。現在 recorder 錄製途中每分鐘蓋一次，所以這個時戳
  // 講的是「這份報告描述的是哪一刻」——而它離現在多遠，讀的人自己判斷。
  //
  // **時戳掛在每一句上，包括好消息。** 以前只有失敗那一句帶時間，而底下 `when`
  // 那段註解自己論證過為什麼不行：「去年 8/19 測的和今天早上測的長得一模一
  // 樣，而中間隔著一整年的瀏覽器和 Windows 更新」。
  if (urlRules.length > 0) {
    el.health.textContent = `${urlRules.map((b) => b.message).join("\n")}（${when(health.at)} 的狀況）`;
    el.health.hidden = false;
    return;
  }

  // 到這裡 `broken` 裡沒有網址那一格的話——而那**不等於「都生效」**，儘管這一
  // 頁到 alpha.37 為止就是這樣印的。`broken_privacy_rules` 最後
  // 那一格要求 `browser_ticks >= 20` 才敢講話，門檻沒到就什麼都不 push；於是
  // 「UIA 真的讀得到網址」和「UIA 起得來但一次都沒讀到過」印同一片空白，而後
  // 者是 `capabilities.rs` 叫做「這一整條線最常見的壞法」的那一台——那個人
  // 現在就在這一頁上打 `*.bank.com.tw*`，然後去網銀。
  const verdict = health.url_rules;
  switch (verdict?.kind) {
    case "unproven":
      el.health.classList.add("unknown");
      el.health.textContent =
        `還不知道這幾條會不會生效：上一場在瀏覽器視窗上只停了 ${verdict.ticks} 拍` +
        `（要 ${verdict.need} 拍才問得出來），一個網址都還沒讀到過。\n` +
        `多用一下瀏覽器再回來看這裡。（${when(health.at)} 的狀況）`;
      el.health.hidden = !hasRules;
      return;
    case "working":
      el.health.classList.add("ok");
      el.health.textContent =
        `上一場至少有 ${verdict.reads} 個瀏覽器拍讀到網址，可供這幾條規則比對。` +
        `（${when(health.at)} 的狀況）`;
      el.health.hidden = false;
      return;
    case "none":
      // 一條規則都沒寫：沒有這個問題要回答。
      el.health.textContent = "";
      el.health.hidden = true;
      return;
    case "broken":
      // UIA/privacy context 的原因屬於整台 recorder，已經在上面的 machine 格
      // 顯示；它同時讓 URL verdict 成為 Broken，不代表 Rust 漏了原因。不要在
      // 原因正掛在畫面上時，旁邊再捏造一句「沒有帶回原因」。
      if (privacyCapture.length > 0) {
        el.health.textContent = "";
        el.health.hidden = true;
        return;
      }
      // 真的既沒有 URL reason，也沒有 privacy reason，才是一份不完整的回應。
      el.health.textContent =
        `能力報告判定這幾條規則失效，但這份回應找不到對應原因。` +
        `（${when(health.at)} 的狀況）`;
      el.health.hidden = !hasRules;
      return;
    case "unknown":
    default:
      // 舊回應漏了 `url_rules`，或新版多了這頁還不認得的值：都是
      // 「我現在沒有一個可信的結論」，不是 `none` 或 `working`。
      el.health.classList.add("unknown");
      el.health.textContent =
        `還不知道這幾條會不會生效：這份能力報告沒有量到網址擷取能力。` +
        `（${when(health.at)} 的狀況）`;
      el.health.hidden = !hasRules;
  }
}

/**
 * `MM-DD HH:MM`，跨年的話補上年份。
 *
 * 以前不印年份，理由是「年份對『上一次測是什麼時候』這句話沒有用」——但
 * `capabilities.rs` 在同一份 repo 裡寫的正好相反：一份三個禮拜前的報告和
 * 今天早上那份可信度不同，**不要替他決定「夠新了」**。去年 8/19 測的和
 * 今天早上測的長得一模一樣，而中間隔著一整年的瀏覽器和 Windows 更新。
 */
function when(ts) {
  const d = new Date(ts);
  const two = (n) => String(n).padStart(2, "0");
  const stamp = `${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}:${two(d.getMinutes())}`;
  return d.getFullYear() === new Date().getFullYear()
    ? stamp
    : `${d.getFullYear()}-${stamp}`;
}

// ---------- 暫停熱鍵 ----------

/**
 * 瀏覽器的按鍵事件 → Tauri 那邊看得懂的字串。
 *
 * 巧的是不用查表：`KeyboardEvent.code`（`KeyP`、`Digit1`、`Space`、`ArrowUp`、
 * `F5`）和 `global-hotkey` 的解析器收的字**一模一樣**。自己寫一張對照表的話，
 * 它遲早會跟那個 crate 走散——而症狀是某一顆鍵存進去、下次開機註冊不起來。
 *
 * 兩條規則：只按修飾鍵不算（他還沒按完），**一個修飾鍵都沒有也不算**——一組
 * 綁在裸 `P` 上的全域熱鍵，會把整台機器上所有程式裡的 P 都吃掉。
 */
const MODIFIER_KEYS = new Set(["Control", "Alt", "Shift", "Meta"]);

function comboOf(e) {
  if (MODIFIER_KEYS.has(e.key)) return null;
  const parts = [];
  if (e.ctrlKey) parts.push("Ctrl");
  if (e.altKey) parts.push("Alt");
  if (e.shiftKey) parts.push("Shift");
  if (e.metaKey) parts.push("Super");
  if (parts.length === 0) return null;
  parts.push(e.code);
  return parts.join("+");
}

/** `Ctrl+Alt+KeyP` → `Ctrl + Alt + P`。存的是前者，給人看的是後者。 */
function pretty(combo) {
  return combo
    .split("+")
    .map((t) => t.replace(/^Key(?=.$)/, "").replace(/^Digit(?=.$)/, ""))
    .join(" + ");
}

let capturing = false;

/**
 * 那一格上一次**確定是真的**寫的是什麼。
 *
 * 存在的理由是捕捉模式：按下那一格之後它變成「按下你要的那一組…」，而那句話
 * 是一句**承諾**——我在聽。只有 `paintHotkey` 有資格把它換掉。問題是通往
 * `paintHotkey` 的路會失敗，而失敗的那條路以前只寫底下那行說明、不碰這一格：
 * 於是它永遠停在「按下你要的那一組…」，而 `capturing` 已經是 false。他再怎麼
 * 按鍵盤都不會有事發生，畫面卻一直說在等他按。
 *
 * 更糟的是那一格是**唯一**寫著暫停鍵是哪一組的地方。卡在那句話上等於他連
 * 「現在按哪一顆會暫停」都問不到——而後端在那條路上已經把舊的那組裝回去了，
 * 答案是知道的，只是沒有人把它畫回去。
 */
let comboShown = null;

/** 把那一格退回上一次確定為真的內容。不知道就說不知道，不要留著那句承諾。 */
function restoreCombo() {
  capturing = false;
  el.combo.classList.remove("listening");
  el.combo.textContent = comboShown ?? "讀不出來";
}

function paintHotkey(view) {
  // 排版在**這裡**做完，底下那支收到的已經是人看得懂的字。`hands_wanted` 和
  // `wanted` 一樣是生的 accelerator（`Ctrl+Alt+KeyH`），而鍵盤上沒有一顆鍵叫
  // KeyH。`check-combo-is-readable.py` 認得的形狀只有 `view.<欄位>`——把整顆
  // `view` 傳給另一支函式，那道白名單就認不出那邊的每一個用法了（它會紅，而
  // 且它紅得對）。`null` 是「沒有設」，不是「讀不出來」。
  // `!= null` 那一半不是裝飾：`?demo=` 那幾組夾具和 `check-settings-say.mjs`
  // 的假 view 都沒有 `hands_*` 欄位，於是這裡拿到的是 `undefined`——少了它，
  // `pretty(undefined)` 會在 `.split()` 上當場炸掉，而炸掉的是**整頁**，不只是
  // 這一節（實測：那支腳本的第一格就印出兩則
  // `Cannot read properties of undefined`）。正式路徑上 `HotkeyView` 一定帶著
  // 字串，所以這一格只在那兩條路上到得了。
  const handsSet = view.hands_wanted != null && view.hands_wanted !== "";
  paintHandsHotkey(
    handsSet ? pretty(view.hands_wanted) : null,
    view.hands_registered,
    view.hands_reason,
    view.hands_collided,
    view.config_unreadable,
  );
  capturing = false;
  el.combo.classList.remove("listening");
  comboShown = view.wanted === "" ? "沒有設" : pretty(view.wanted);
  el.combo.textContent = comboShown;

  const bad =
    view.rejected != null ||
    view.config_unreadable != null ||
    (view.wanted !== "" && !view.registered);
  el.hotkeySay.classList.toggle("bad", bad);
  // **這一條排在最前面。** 開機讀不出設定檔的時候，底下每一句話講的都是
  // 內建預設值那一組——而它們全都是肯定句（「搶到了。現在按 Ctrl+Alt+P…」）。
  // 他設的是 Ctrl+Alt+S，按下去沒有反應，而這一頁指著另一組說沒問題。
  //
  // 對一顆暫停鍵來說那是最壞的一種壞法：他以為她停了，她還在錄。
  if (view.config_unreadable != null) {
    // 這一段拆出來是因為上一版在 `wanted` 是空字串的時候會印出
    // 「⋯內建預設值；暫停是，不是你設的。」——一個空格子，而句子照樣通過每一條
    // 「有沒有含某個字」的斷言。空字串是一個正當的狀態（熱鍵可以關掉），所以
    // 那一格要有自己的話，不是一段留白。
    const which =
      view.wanted === "" ? "暫停是關掉的" : `暫停是 ${pretty(view.wanted)}`;
    el.hotkeySay.textContent =
      `開機時讀不出設定檔，所以暫停和拔手現在用的都是內建預設值（${which}），不是你設的。` +
      `你設的那一組現在按下去不會有任何反應。修好設定檔再重開一次她：\n${view.config_unreadable}`;
    return;
  }
  // 剛剛試的那組被別人佔走了。後端已經把舊的那組裝回去了——講清楚「你試的
  // 那組沒成功、現在還在用哪一組」，不然他會以為暫停鍵從此不見了（以前**真的**
  // 會不見：`apply_hotkey` 先 `unregister_all()`，失敗就什麼都沒裝回去）。
  if (view.hands_collided) {
    // `rejected` 帶的是他**剛剛打的**那一組，`hands_wanted` 是拔手現在用的那一
    // 組——撞號的時候兩個是同一串字，但來路不同。走 `hotkey_set` 進來的一定有
    // `rejected`（`main.rs` 那一臂自己設的）；開機那條路沒有，所以留一個退路。
    // 兩邊都各自包 `pretty()`，不要寫成 `pretty(a ?? b)`：那個形狀
    // `check-combo-is-readable.py` 認不出來，而它認不出來就等於沒在守。
    const tried =
      view.rejected != null ? pretty(view.rejected) : pretty(view.hands_wanted);
    el.hotkeySay.textContent = `${tried} 和拔手熱鍵撞號了。那一組留給拔手；暫停熱鍵沒有換成你打的那一組。`;
  } else if (view.rejected != null) {
    const now = view.registered
      ? `還在用 ${pretty(view.wanted)}，那一組按得動。`
      : view.wanted === ""
        ? "熱鍵本來就是關掉的，維持原狀。"
        : `而舊的那組 ${pretty(view.wanted)} 現在也搶不到（${view.reason ?? "原因不明"}）——改用系統匣裡的暫停。`;
    el.hotkeySay.textContent = `${pretty(view.rejected)} 搶不到，多半是別的程式先拿走了。${now}`;
  } else if (view.wanted === "") {
    el.hotkeySay.textContent =
      "熱鍵是關掉的。暫停還在系統匣選單和桌面姊妹身上，只是要先找到她。";
  } else if (view.registered) {
    el.hotkeySay.textContent = `搶到了。現在在任何程式裡按 ${pretty(view.wanted)} 都會暫停或繼續。`;
  } else {
    // 這一句是這一格存在的理由：搶不到的時候要指名道姓，而不是讓他按了沒反應。
    el.hotkeySay.textContent = `這一組搶不到（${view.reason ?? "原因不明"}）。換一組，或改用系統匣裡的暫停。`;
  }
}

/**
 * 拔手那一節。
 *
 * **這支函式拿不到 `view`，那是故意的。** `hands_wanted` 和 `wanted` 一樣是生的
 * accelerator（`Ctrl+Alt+KeyH`），而鍵盤上沒有一顆鍵叫 KeyH。
 * `check-combo-is-readable.py` 守的規則是「那個欄位只准拿去比較、或包在
 * `pretty()` 裡」，而它認得的形狀只有 `view.<欄位>` 這一種——整顆 `view` 一旦
 * 被傳出去，它就認不出這裡的每一個用法，於是那道白名單在這一整支函式上等於
 * 一格空白。所以排版留在 `paintHotkey` 裡做完，這裡收到的 `shown` 已經是人看
 * 得懂的字。
 *
 * `shown` 是 `null` 代表**沒有設**（一個正當的選擇），不是「讀不出來」。
 */
function paintHandsHotkey(shown, registered, reason, collided, unreadable) {
  const combo = document.querySelector("[data-hands-combo]");
  const say = document.querySelector("[data-hands-hotkey-say]");
  if (combo === null || say === null) return;
  combo.textContent = shown ?? "沒有設";
  const bad = unreadable != null || collided || (shown !== null && !registered);
  say.classList.toggle("bad", bad);
  if (unreadable != null) {
    say.textContent = `開機時讀不出設定檔，所以暫停和拔手現在用的都是內建預設值，不是你設的。修好設定檔再重開一次她：\n${unreadable}`;
  } else if (collided) {
    say.textContent = `${shown} 和暫停熱鍵撞號了；這一組留給拔手。`;
  } else if (shown === null) {
    say.textContent = "拔手熱鍵是關掉的。仍可從系統匣拔掉她的手。";
  } else if (registered) {
    say.textContent = `搶到了。現在在任何程式裡按 ${shown} 都會嘗試把她的手拔掉。`;
  } else {
    say.textContent = `這一組搶不到（${reason ?? "原因不明"}）。可在 config.toml 的 shell.hands_stop_shortcut 手改另一組，改完要重開一次她；或從系統匣拔掉她的手。`;
  }
}

async function setCombo(combo) {
  if (invoke === null) return;
  try {
    const state = await invoke("hotkey_set", { combo });
    try {
      paintHotkey(state);
    } catch {
      // 組合已經設定成功。重畫失敗不改口成沒設定，
      // 也不可以讓 catch 裡的 restoreCombo 把選單寫回舊組合。
    }
  } catch (err) {
    // **不要在這裡呼叫 `reloadHotkey()`。** 它成功的話會走 `paintHotkey`，
    // 而那件事會把底下這句錯誤蓋掉——換成一句肯定句（「搶到了。現在按…」）。
    // 那正是這一頁上剛修掉的那一族：每一行都是真的，湊起來在說謊。
    //
    // 只有存檔失敗或設定檔讀不出來會走到 catch。後端會嘗試裝回舊組合，但舊組合
    // 仍可能搶不到；重新讀 state，讓暫停和拔手兩節都畫出實際結果。
    try {
      paintHotkey(await invoke("hotkey_state"));
    } catch (_) {
      restoreCombo();
    }
    el.hotkeySay.classList.add("bad");
    el.hotkeySay.textContent = String(err?.message ?? err);
  }
}

el.combo?.addEventListener("click", () => {
  capturing = true;
  el.combo.classList.add("listening");
  el.combo.textContent = "按下你要的那一組…";
  el.hotkeySay.classList.remove("bad");
  el.hotkeySay.textContent = "至少要有一個 Ctrl / Alt / Shift。Esc 取消。";
});

el.clearCombo?.addEventListener("click", () => void setCombo(""));

// 掛在 window 上而不是那顆按鈕上：捕捉模式底下要吃掉**所有**按鍵，不然
// Tab、Enter 這幾顆會先被瀏覽器拿去換焦點、按下另一顆按鈕。
globalThis.addEventListener(
  "keydown",
  (e) => {
    if (!capturing) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") {
      capturing = false;
      void reloadHotkey();
      return;
    }
    const combo = comboOf(e);
    if (combo === null) return;
    // 先關掉再送。押著不放的話 keydown 會一直重複進來，而每一次都是一趟
    // 「拆掉舊的、重新註冊」——那是一個真的會在他手指底下發生的競爭。
    capturing = false;
    void setCombo(combo);
  },
  true,
);

async function reloadHotkey() {
  if (invoke === null) return;
  try {
    paintHotkey(await invoke("hotkey_state"));
  } catch (err) {
    // Esc 取消也走這裡（見上面那個 keydown）。那時候那一格上寫的是
    // 「按下你要的那一組…」，而這條路問不到現在是哪一組——退回上一次
    // 確定為真的那個，問不到就說「讀不出來」。留著那句承諾是最壞的：
    // 沒有人在聽，而畫面說在聽。
    restoreCombo();
    el.hotkeySay.classList.add("bad");
    el.hotkeySay.textContent = String(err?.message ?? err);
  }
}

// ---------- 讀 / 寫 ----------

/**
 * 這一頁攤開的時候，題庫那顆勾是勾著的嗎。
 *
 * 存的時候要拿它比一次：「剛剛關掉」和「本來就關著」對使用者是兩件事，而只有
 * 前者需要一句「先前記下的那些不會跟著消失」。存完 `load()` 會再蓋一次，所以
 * 下一次比的是新的基準。
 */
let queryLogWas = null;
let rememberToldWas = null;

/**
 * 第二張同意書現在算不算數。`true` / `false` / `null`（問不到）。
 *
 * `null` 不可以印成 `false`：那會把「她有 CLI 但你沒許可」講成一件我們沒問
 * 過的事。問的路是既有的 `consent_read`（onboarding / 時間軸同一條），看
 * `cloud-reading` 那張的 `effective`——簽過但條文改版了的，那一格就是 false。
 */
let cloudOk = null;

/**
 * 心跳現在說什麼：`"recording"`／`"booting"`／`"thinking"`／`"none"`／
 * `"unreadable"`。
 *
 * 和 `WriteOutcome.watching` 同一個判斷，不是另一個。存完用後端剛回的那一份；
 * 開場問 `recording_state`（兩邊都從同一顆 `heartbeat::presence` 推出）。認不得的值走
 * `"unreadable"`：沒量到不能冒充量到沒有 recorder。
 */
let watchingNow = "unreadable";
let brainCliView = null;
let brainCliGeneration = 0;
let brainCliRunning = false;
let brainCliCancelling = false;
let brainCliMessage = null;
let brainCliMessageBad = false;
let savedPersonaId = null;
let personaPreviewId = null;
const personaChoices = [];

function personaImageWithFallback(persona, imageClass, fallbackClass) {
  const media = document.createElement("span");
  media.className = imageClass === "persona-choice-image" ? "persona-choice-media" : "";
  media.setAttribute("aria-hidden", "true");

  const image = document.createElement("img");
  image.className = imageClass;
  image.alt = "";
  image.decoding = "async";
  image.draggable = false;
  image.src = persona.portrait;

  const fallback = document.createElement("span");
  fallback.className = fallbackClass;
  fallback.textContent = "圖片讀不到，仍可用名稱選擇";
  fallback.hidden = true;
  image.addEventListener("error", () => {
    image.hidden = true;
    fallback.hidden = false;
  });
  media.append(image, fallback);
  return { media, image, fallback };
}

function renderPersonaPreview(persona) {
  if (!el.personaPreview || !el.personaPreviewMedia) return;
  if (persona === null) {
    personaPreviewId = null;
    el.personaPreviewMedia.replaceChildren();
    el.personaPreviewGroup.textContent = "";
    if (typeof el.personaId?.dataset.unrecognizedPersonaId === "string") {
      el.personaPreviewName.textContent = "角色 ID 不在 17 人名單裡";
      el.personaPreviewState.textContent =
        "設定檔回傳了一個非空、但這一版不認得的角色 ID；沒有改成 ChatGPT，也不能儲存。";
    } else if (PERSONA_CATALOG.length !== 17) {
      el.personaPreviewName.textContent = "角色名單讀不出來";
      el.personaPreviewState.textContent =
        "這一版的本機角色 catalog 不完整；沒有拿預設角色冒充可用。";
    } else {
      el.personaPreviewName.textContent = "角色 ID 讀不出來";
      el.personaPreviewState.textContent =
        "設定檔沒有回傳可辨識的角色 ID；沒有拿預設角色冒充已存設定。";
    }
    return;
  }

  if (personaPreviewId !== persona.id) {
    const { media } = personaImageWithFallback(
      persona,
      "persona-preview-image",
      "persona-preview-image-fallback",
    );
    // 每次換人都換一整棵 image/fallback。上一張圖較晚 error 時只會改已移出的
    // 舊節點，不能把目前這位的預覽誤畫成壞圖。
    el.personaPreviewMedia.replaceChildren(...media.children);
    personaPreviewId = persona.id;
  }
  el.personaPreviewName.textContent = persona.alias;
  el.personaPreviewGroup.textContent = persona.group;

  const saved = savedPersonaId === null ? null : PERSONA_BY_ID[savedPersonaId] ?? null;
  if (unreadable) {
    el.personaPreviewState.textContent = "設定檔讀不出來，不能確認現在存的是哪一位。";
  } else if (saved === null) {
    el.personaPreviewState.textContent = "正在讀已存角色；這張圖目前只是在本機預覽。";
  } else if (saved.id === persona.id) {
    el.personaPreviewState.textContent = `設定檔目前存的是 ${persona.alias}。`;
  } else {
    el.personaPreviewState.textContent =
      `正在本機預覽 ${persona.alias}，尚未儲存；設定檔目前仍是 ${saved.alias}。`;
  }
}

function renderPersonaPicker() {
  if (!el.personaChoiceGroups || !el.personaId) return;
  personaChoices.splice(0);
  if (PERSONA_CATALOG.length !== 17) {
    el.personaChoiceGroups.textContent =
      "這一版的 17 人本機角色 catalog 讀不完整；沒有顯示可操作的假名單。";
    if (el.personaPicker) el.personaPicker.disabled = true;
    renderPersonaPreview(null);
    return;
  }

  const groups = [];
  for (const groupName of PERSONA_GROUPS) {
    const section = document.createElement("section");
    section.className = "persona-choice-group";
    section.setAttribute("role", "group");
    section.setAttribute("aria-label", groupName);

    const heading = document.createElement("h3");
    heading.textContent = groupName;
    const grid = document.createElement("div");
    grid.className = "persona-choice-grid";

    for (const persona of PERSONA_CATALOG.filter((item) => item.group === groupName)) {
      const label = document.createElement("label");
      label.className = "persona-choice";

      const input = document.createElement("input");
      input.type = "radio";
      input.name = "persona-id";
      input.value = persona.id;
      input.dataset.personaChoice = persona.id;
      input.setAttribute("aria-label", `${persona.alias}，${persona.group}`);
      input.setAttribute("aria-checked", "false");

      const card = document.createElement("span");
      card.className = "persona-choice-card";
      const { media } = personaImageWithFallback(
        persona,
        "persona-choice-image",
        "persona-choice-image-fallback",
      );
      const copy = document.createElement("span");
      copy.className = "persona-choice-copy";
      const name = document.createElement("strong");
      name.className = "persona-choice-name";
      name.textContent = persona.alias;
      const group = document.createElement("span");
      group.className = "persona-choice-group-name";
      group.textContent = persona.group;
      const selected = document.createElement("span");
      selected.className = "persona-choice-state";
      selected.setAttribute("aria-hidden", "true");
      copy.append(name, group, selected);
      card.append(media, copy);
      label.append(input, card);
      grid.append(label);

      input.addEventListener("change", () => {
        if (!input.checked || input.disabled) return;
        el.personaId.value = persona.id;
        paintPersonaSettings();
      });
      personaChoices.push({ input, card, selected, persona });
    }
    section.append(heading, grid);
    groups.push(section);
  }
  el.personaChoiceGroups.replaceChildren(...groups);
}

function paintPersonaSettings() {
  if (!el.personaEnabled || !el.personaId) return;
  const persona = PERSONA_BY_ID[el.personaId.value] ?? null;
  const known = persona !== null;
  if (el.personaTagline) {
    el.personaTagline.textContent = known
      ? persona.tagline
      : "這個角色 ID 不在這一版的 17 人名單裡。";
  }

  // 關掉角色不等於清掉他的選擇：三格只灰掉、值留著，下次打開還是同一位。
  const controlsOff = unreadable || !known || !el.personaEnabled.checked;
  el.personaId.disabled = controlsOff;
  if (el.personaPicker) el.personaPicker.disabled = controlsOff;
  for (const choice of personaChoices) {
    const selected = known && choice.persona.id === persona.id;
    choice.input.checked = selected;
    choice.input.disabled = controlsOff;
    choice.input.setAttribute("aria-checked", String(selected));
    choice.card.dataset.selected = String(selected);
    choice.selected.textContent = selected ? "已選" : "";
  }
  if (el.personaMotion) el.personaMotion.disabled = controlsOff;
  if (el.personaTapLines) el.personaTapLines.disabled = controlsOff;
  renderPersonaPreview(persona);
}

const PERSONA_ASSET_PHASES = Object.freeze([
  "unavailable",
  "available",
  "installing",
  "removing",
  "repair-needed",
  "installed",
]);

let personaAssetStatus = null;
let personaAssetRefreshRevision = 0;
let personaAssetOperationRevision = 0;
let personaAssetOperation = null;
let personaVoiceEnabled = false;
let personaVoiceKnown = false;
let personaVoiceBusy = false;
let personaVoiceRevision = 0;

function nonempty(value) {
  return typeof value === "string" && value.trim() !== "" ? value.trim() : null;
}

function wholeNumber(value) {
  return Number.isSafeInteger(value) && value >= 0 ? value : null;
}

function disclosureOf(status) {
  const raw = status?.disclosure;
  if (raw === null || typeof raw !== "object") {
    return { value: null, missing: ["版本、主機、路徑、大小與資料邊界"] };
  }
  const value = {
    releaseId: nonempty(raw.release_id),
    host: nonempty(raw.host),
    path: nonempty(raw.path),
    bytes: wholeNumber(raw.bytes),
    boundary: nonempty(raw.boundary),
  };
  const missing = [];
  if (value.releaseId === null) missing.push("版本");
  if (value.host === null) missing.push("主機");
  if (value.path === null) missing.push("路徑");
  if (value.bytes === null || value.bytes === 0) missing.push("大小");
  if (value.boundary === null) missing.push("資料邊界");
  return { value, missing };
}

function exactBytes(bytes) {
  const mib = bytes / (1024 * 1024);
  return `${bytes.toLocaleString("en-US")} bytes（${mib.toFixed(2)} MiB）`;
}

function showPersonaAssetError(message) {
  if (!el.personaAssetError) return;
  el.personaAssetError.textContent = message;
  el.personaAssetError.hidden = message === "";
}

function paintPersonaDisclosure(status) {
  if (!el.personaDisclosure) return false;
  const { value, missing } = disclosureOf(status);
  el.personaDisclosure.hidden = value === null;
  if (value === null) return false;

  el.personaRelease.textContent = value.releaseId ?? "沒有回報";
  el.personaHost.textContent = value.host ?? "沒有回報";
  el.personaPackPath.textContent = value.path ?? "沒有回報";
  el.personaSize.textContent = value.bytes === null ? "沒有回報" : exactBytes(value.bytes);
  el.personaBoundary.textContent = value.boundary ?? "沒有回報";
  return missing.length === 0;
}

function paintPersonaVoice(error = "") {
  if (!el.personaVoice || !el.personaVoiceState) return;
  el.personaVoice.checked = personaVoiceEnabled;
  el.personaVoice.disabled = unreadable || !personaVoiceKnown || personaVoiceBusy;
  el.personaVoiceState.classList.toggle("bad", error !== "");

  if (error !== "") {
    el.personaVoiceState.textContent = error;
  } else if (unreadable) {
    el.personaVoiceState.textContent = "設定讀取失敗。修正設定檔後重新讀取。";
  } else if (!personaVoiceKnown) {
    el.personaVoiceState.textContent = "正在讀本機聲音設定…";
  } else {
    el.personaVoiceState.textContent = personaVoiceEnabled
      ? "本機角色聲音已開啟。"
      : "本機聲音目前關閉。";
  }
}

function hidePersonaAssetActions() {
  for (const button of [
    el.personaDownload,
    el.personaRepair,
    el.personaCancel,
    el.personaRemove,
  ]) {
    if (!button) continue;
    button.hidden = true;
    button.disabled = false;
  }
}

function paintPersonaAssets(status, error = "") {
  if (!el.personaAssets || !el.personaAssetSummary) return;
  personaAssetStatus = status;
  hidePersonaAssetActions();
  if (el.personaProgress) el.personaProgress.hidden = true;
  if (el.personaDisclosure) el.personaDisclosure.hidden = true;
  showPersonaAssetError(error);

  const phase = status?.phase;
  const disclosureComplete = paintPersonaDisclosure(status);
  const disclosureMissing = disclosureOf(status).missing;
  switch (phase) {
    case "unavailable":
      el.personaAssetSummary.textContent =
        "這台機器問不出舊素材包的 cache 路徑；沒有連線，也沒有把未知位置當成尚未下載。17 張內建角色圖仍可使用。";
      break;
    case "available":
      el.personaAssetSummary.textContent =
        "17 張內建角色圖已可使用；四姊妹的額外固定錄音尚未下載。記錄、搜尋、證據、刪除與匯出不受影響。";
      el.personaDownload.hidden = false;
      el.personaDownload.disabled = !disclosureComplete || personaAssetOperation !== null;
      break;
    case "installing":
      el.personaAssetSummary.textContent =
        "正在下載並驗證舊素材包；完成以前仍使用所選的內建角色圖。";
      if (el.personaProgress) {
        el.personaProgress.hidden = false;
        el.personaProgress.setAttribute("aria-label", "正在下載並驗證角色素材包");
      }
      el.personaCancel.hidden = false;
      el.personaCancel.disabled = personaAssetOperation === "cancel";
      break;
    case "removing":
      el.personaAssetSummary.textContent =
        "正在刪除舊素材包；額外固定錄音已停用，內建角色圖不受影響。";
      if (el.personaProgress) {
        el.personaProgress.hidden = false;
        el.personaProgress.setAttribute("aria-label", "正在刪除角色素材包");
      }
      break;
    case "repair-needed":
      el.personaAssetSummary.textContent =
        "舊素材包不完整或驗證失敗；額外固定錄音已停用，仍使用所選的內建角色圖。";
      el.personaRepair.hidden = false;
      el.personaRepair.disabled = !disclosureComplete || personaAssetOperation !== null;
      el.personaRemove.hidden = false;
      el.personaRemove.disabled = personaAssetOperation !== null;
      break;
    case "installed": {
      const assetFileBytes = wholeNumber(status?.asset_file_bytes);
      const portraits = wholeNumber(status?.portrait_count);
      const voices = wholeNumber(status?.voice_count);
      const release = nonempty(status?.disclosure?.release_id) ?? "未回報版本";
      const counts =
        portraits === null || voices === null
          ? "後端沒有完整回報立繪或語音數量"
          : `${portraits} 張舊版立繪（桌面不採用）、${voices} 句固定台詞錄音`;
      const size =
        assetFileBytes === null
          ? "後端沒有回報素材檔合計大小"
          : `素材檔合計 ${exactBytes(assetFileBytes)}`;
      el.personaAssetSummary.textContent = `已安裝並驗證 ${release}：${counts}，${size}。`;
      el.personaRemove.hidden = false;
      el.personaRemove.disabled = personaAssetOperation !== null;
      break;
    }
    default:
      el.personaAssetSummary.textContent =
        "問不到可辨識的本機素材狀態；這一頁不會啟動下載，也不會把未知狀態當成尚未下載。";
      if (error === "") {
        showPersonaAssetError("素材狀態不是這一版認得的六種之一；重新開啟設定再試一次。");
      }
  }

  if (
    (phase === "available" || phase === "repair-needed") &&
    !disclosureComplete &&
    error === ""
  ) {
    showPersonaAssetError(
      `下載揭露不完整（缺少${disclosureMissing.join("、")}），所以不會啟動下載。`,
    );
  }
  paintPersonaVoice();
}

async function refreshPersonaAssets() {
  if (!el.personaAssets) return;
  if (invoke === null) {
    paintPersonaAssets(null, "這一頁不在 AI-Sister 裡，問不到本機素材狀態，也沒有啟動下載。");
    return;
  }
  const revision = ++personaAssetRefreshRevision;
  try {
    const status = await invoke("persona_asset_status");
    if (revision !== personaAssetRefreshRevision) return;
    const phase = status?.phase;
    paintPersonaAssets(
      PERSONA_ASSET_PHASES.includes(phase) ? status : null,
      PERSONA_ASSET_PHASES.includes(phase)
        ? ""
        : "素材狀態回傳了這一版不認得的值；這一頁不會啟動下載。",
    );
  } catch (err) {
    if (revision !== personaAssetRefreshRevision) return;
    paintPersonaAssets(
      null,
      `問不到本機素材狀態；這一頁沒有啟動下載。${String(err?.message ?? err)}`,
    );
  }
}

async function refreshPersonaVoice() {
  if (!el.personaVoice) return;
  if (invoke === null || unreadable) {
    personaVoiceKnown = false;
    personaVoiceEnabled = false;
    paintPersonaVoice();
    return;
  }
  // 使用者剛按下的 write 才是最新意圖；另一扇視窗的 asset event 可以刷新素材
  // 狀態，但不能讓一個較早送出的 persona_read 把這顆 checkbox 永久卡在 busy。
  if (personaVoiceBusy) return;
  const revision = ++personaVoiceRevision;
  try {
    const persona = await invoke("persona_read");
    if (revision !== personaVoiceRevision) return;
    if (
      typeof persona?.voice_enabled !== "boolean" ||
      typeof persona?.id !== "string" ||
      !Object.hasOwn(PERSONA_TAGLINES, persona.id)
    ) {
      throw new Error("後端沒有回報可辨識的角色與語音開關");
    }
    personaVoiceKnown = true;
    personaVoiceEnabled = persona.voice_enabled;
    paintPersonaVoice();
  } catch {
    if (revision !== personaVoiceRevision) return;
    personaVoiceKnown = false;
    personaVoiceEnabled = false;
    paintPersonaVoice();
  }
}

function isTrustedUserAction(event) {
  return event?.isTrusted === true;
}

// ---------- Azure 雲端朗讀 ----------

const AZURE_ENDPOINTS = Object.freeze({
  eastasia: "https://eastasia.tts.speech.microsoft.com/cognitiveservices/v1",
  southeastasia: "https://southeastasia.tts.speech.microsoft.com/cognitiveservices/v1",
  japaneast: "https://japaneast.tts.speech.microsoft.com/cognitiveservices/v1",
});
const AZURE_VOICES = Object.freeze([
  "zh-TW-HsiaoChenNeural",
  "zh-TW-HsiaoYuNeural",
  "zh-TW-YunJheNeural",
]);
const AZURE_CREDENTIAL_STATES = Object.freeze([
  "present",
  "missing",
  "unreadable",
  "unsupported",
]);

const LOCAL_TTS_ENDPOINT = "http://127.0.0.1:8231/tts";
const LOCAL_TTS_HEALTH = "http://127.0.0.1:8231/health";
const LOCAL_TTS_SERVICES = Object.freeze([
  "missing",
  "not_ready",
  "ready",
  "protocol",
  "cancelled",
  "failed",
]);

let localTtsStatus = null;
let localTtsBusy = false;
let localTtsRevision = 0;
let localTtsRefreshQueued = false;

function localTtsView(raw) {
  if (
    typeof raw !== "object" ||
    raw === null ||
    !Number.isSafeInteger(raw.generation) ||
    raw.generation < 0 ||
    typeof raw.config_readable !== "boolean" ||
    !LOCAL_TTS_SERVICES.includes(raw.service) ||
    typeof raw.ready !== "boolean" ||
    (raw.config_error !== null && typeof raw.config_error !== "string")
  ) {
    return null;
  }
  if (!raw.config_readable) {
    if (
      raw.enabled !== null ||
      raw.voice_enabled !== null ||
      raw.endpoint !== null ||
      raw.health_endpoint !== null ||
      raw.persona !== null ||
      raw.ready !== false ||
      typeof raw.config_error !== "string" ||
      raw.config_error === ""
    ) {
      return null;
    }
    return raw;
  }
  if (
    typeof raw.enabled !== "boolean" ||
    typeof raw.voice_enabled !== "boolean" ||
    raw.endpoint !== LOCAL_TTS_ENDPOINT ||
    raw.health_endpoint !== LOCAL_TTS_HEALTH ||
    (raw.persona !== null && typeof raw.persona !== "string") ||
    raw.config_error !== null
  ) {
    return null;
  }
  const actuallyReady = raw.enabled === true && raw.service === "ready";
  return raw.ready === actuallyReady ? raw : null;
}

function paintLocalTts(raw, actionError = "") {
  if (!el.localTtsSection || !el.localTtsState) return;
  const parsed = localTtsView(raw);
  localTtsStatus = parsed;
  const configUsable = parsed?.config_readable === true;
  const serviceReady = parsed?.service === "ready";
  const enabled = configUsable && parsed.enabled === true;
  if (el.localTtsEnabled) {
    el.localTtsEnabled.checked = enabled;
    el.localTtsEnabled.disabled =
      localTtsBusy || !configUsable || (!serviceReady && !enabled);
  }
  if (el.localTtsEndpoint) {
    el.localTtsEndpoint.textContent = LOCAL_TTS_ENDPOINT;
  }
  el.localTtsState.classList.remove("bad", "ok");
  let message;
  if (actionError !== "") {
    el.localTtsState.classList.add("bad");
    message = actionError;
  } else if (parsed === null) {
    el.localTtsState.classList.add("bad");
    message = "後端沒有回傳可辨識的本機台灣語音狀態。";
  } else if (!parsed.config_readable) {
    el.localTtsState.classList.add("bad");
    message = "本機台灣語音設定讀不出來；沒有把它畫成可用。";
  } else if (!serviceReady && !enabled) {
    message = localTtsUnavailableMessage(parsed.service, false);
  } else if (!enabled) {
    message =
      parsed.voice_enabled === true
        ? "本機台灣語音服務已就緒，目前關閉。答案朗讀仍用系統語音。"
        : "本機台灣語音服務已就緒，目前關閉。答案鍵也不會用系統語音。下一步是打開「本機聲音」。";
  } else if (!serviceReady) {
    el.localTtsState.classList.add("bad");
    message = localTtsUnavailableMessage(parsed.service, true);
  } else if (parsed.ready && parsed.voice_enabled === true) {
    el.localTtsState.classList.add("ok");
    message = `將用目前角色（${parsed.persona ?? "未知"}）的本機台灣語音朗讀答案。`;
  } else if (parsed.ready && parsed.voice_enabled === false) {
    message = "本機台灣語音這一格已經就緒，但答案鍵還不會朗讀。下一步是打開「本機聲音」。";
  } else {
    el.localTtsState.classList.add("bad");
    message = "本機台灣語音狀態不一致；沒有把它畫成已可連線。";
  }
  el.localTtsState.textContent = message;
}

function localTtsUnavailableMessage(service, enabled) {
  if (enabled) {
    switch (service) {
      case "not_ready":
        return "本機台灣語音已打開。服務有回應，但回報尚未載入完成。沒有改用系統語音或 Azure。";
      case "protocol":
        return "本機台灣語音已打開。埠上有回應，但不是認得的健康檢查。沒有改用系統語音或 Azure。";
      case "cancelled":
        return "本機台灣語音已打開。這次健康檢查已停止，還沒有服務結果。沒有改用系統語音或 Azure。";
      case "failed":
        return "本機台灣語音已打開。這次健康檢查沒有完成，還沒有服務結果。沒有改用系統語音或 Azure。";
      case "missing":
        return "本機台灣語音已打開，但服務沒有回應。沒有改用系統語音或 Azure。";
      default:
        return "本機台灣語音狀態不一致；沒有把它畫成已可連線。";
    }
  }
  switch (service) {
    case "not_ready":
      return "本機台灣語音服務有回應，但回報尚未載入完成。載入完成後才可選用。";
    case "protocol":
      return "127.0.0.1:8231 有回應，但不是本機台灣語音認得的健康檢查。這一格不能打開。";
    case "cancelled":
      return "這次健康檢查已停止，還沒有本機台灣語音服務的結果。這一格不能打開。";
    case "failed":
      return "這次健康檢查沒有完成，還沒有本機台灣語音服務的結果。這一格不能打開。";
    case "missing":
      return "沒有偵測到本機台灣語音服務。啟動本機 BreezyVoice 後才可選用。";
    default:
      return "本機台灣語音狀態不一致；沒有把它畫成可用。";
  }
}

async function refreshLocalTts() {
  if (!el.localTtsSection) return null;
  if (invoke === null) {
    paintLocalTts(null, "這一頁不在 AI-Sister desktop 裡，沒有讀取本機台灣語音。");
    return null;
  }
  if (localTtsBusy) {
    localTtsRefreshQueued = true;
    return null;
  }
  localTtsRefreshQueued = false;
  const revision = ++localTtsRevision;
  try {
    const status = await invoke("local_tts_read");
    if (revision === localTtsRevision) paintLocalTts(status);
    return status;
  } catch (err) {
    if (revision === localTtsRevision) {
      paintLocalTts(null, "問不到本機台灣語音狀態。");
    }
    return null;
  }
}

async function setLocalTtsConfig(event) {
  if (event?.isTrusted !== true) return;
  if (!el.localTtsEnabled || localTtsBusy) return;
  localTtsBusy = true;
  el.localTtsEnabled.disabled = true;
  const enabled = el.localTtsEnabled.checked === true;
  const revision = ++localTtsRevision;
  let status;
  try {
    try {
      status = await invoke("local_tts_config_set", { enabled });
    } finally {
      localTtsBusy = false;
    }
  } catch (err) {
    if (revision !== localTtsRevision) {
      if (localTtsRefreshQueued) await refreshLocalTts();
      else paintLocalTts(localTtsStatus);
      return;
    }
    try {
      await refreshLocalTts();
    } catch {
      // 重讀自己丟例外時，不能改口成「後端回了認不得的狀態」。
    }
    paintLocalTts(localTtsStatus, "本機台灣語音設定沒有保存。");
    return;
  }
  try {
    if (revision === localTtsRevision) paintLocalTts(status);
  } catch {
    // 保存已經完成。重畫失敗不改口成沒有保存。
  }
  if (localTtsRefreshQueued) {
    await refreshLocalTts();
  } else {
    paintLocalTts(localTtsStatus);
  }
}

let azureTtsStatus = null;
let azureTtsBusy = false;
let azureTtsRevision = 0;
let azureTtsRefreshQueued = false;

function azureTtsView(raw) {
  if (
    typeof raw !== "object" ||
    raw === null ||
    !Number.isSafeInteger(raw.generation) ||
    raw.generation < 0 ||
    typeof raw.config_readable !== "boolean" ||
    !AZURE_CREDENTIAL_STATES.includes(raw.credential) ||
    (raw.consented !== null && typeof raw.consented !== "boolean") ||
    (raw.consent_at !== null &&
      (!Number.isSafeInteger(raw.consent_at) || raw.consent_at < 0)) ||
    (raw.consented === true ? raw.consent_at === null : raw.consent_at !== null) ||
    typeof raw.ready !== "boolean" ||
    (raw.config_error !== null && typeof raw.config_error !== "string")
  ) {
    return null;
  }
  if (!raw.config_readable) {
    if (
      raw.enabled !== null ||
      raw.region !== null ||
      raw.voice !== null ||
      raw.endpoint !== null ||
      raw.ready !== false ||
      typeof raw.config_error !== "string" ||
      raw.config_error === ""
    ) {
      return null;
    }
    return raw;
  }
  if (
    typeof raw.enabled !== "boolean" ||
    (raw.region !== null && !Object.hasOwn(AZURE_ENDPOINTS, raw.region)) ||
    !AZURE_VOICES.includes(raw.voice) ||
    raw.endpoint !== (raw.region === null ? null : AZURE_ENDPOINTS[raw.region]) ||
    raw.config_error !== null
  ) {
    return null;
  }
  const actuallyReady =
    raw.enabled &&
    raw.region !== null &&
    raw.credential === "present" &&
    raw.consented === true &&
    raw.consent_at !== null;
  return raw.ready === actuallyReady ? raw : null;
}

function paintAzureTts(raw, actionError = "") {
  if (!el.azureSection || !el.azureState) return;
  const parsed = azureTtsView(raw);
  azureTtsStatus = parsed;
  const configUsable = parsed?.config_readable === true;
  const credentialUsable =
    parsed !== null && parsed.credential !== "unsupported";

  if (el.azureEnabled) {
    el.azureEnabled.checked = configUsable && parsed.enabled === true;
    el.azureEnabled.disabled = azureTtsBusy || !configUsable;
  }
  if (el.azureRegion) {
    el.azureRegion.value = configUsable ? (parsed.region ?? "") : "";
    el.azureRegion.disabled = azureTtsBusy || !configUsable;
  }
  if (el.azureVoice) {
    el.azureVoice.value = configUsable ? parsed.voice : AZURE_VOICES[0];
    el.azureVoice.disabled = azureTtsBusy || !configUsable;
  }
  if (el.azureEndpoint) {
    el.azureEndpoint.textContent =
      configUsable && parsed.endpoint !== null ? parsed.endpoint : "尚未選擇可讀取的區域";
  }
  if (el.azureKey) el.azureKey.disabled = azureTtsBusy || !credentialUsable;
  if (el.azureKeySave) {
    el.azureKeySave.disabled =
      azureTtsBusy || !credentialUsable || (el.azureKey?.value ?? "") === "";
  }
  if (el.azureKeyDelete) {
    el.azureKeyDelete.disabled =
      azureTtsBusy ||
      !credentialUsable ||
      (parsed.credential !== "present" && parsed.credential !== "unreadable");
  }
  if (el.azureConsent) el.azureConsent.disabled = azureTtsBusy;

  el.azureState.classList.remove("bad", "ok");
  let message;
  if (actionError !== "") {
    el.azureState.classList.add("bad");
    message = actionError;
  } else if (parsed === null) {
    el.azureState.classList.add("bad");
    message = "後端沒有回傳可辨識的 Azure 狀態；沒有把未知狀態畫成已可連線。";
  } else if (!parsed.config_readable) {
    el.azureState.classList.add("bad");
    message = `Azure 設定讀不出來，開關、區域與聲音都不算數；沒有送出 request。${
      typeof parsed.config_error === "string" && parsed.config_error !== ""
        ? `\n原因：${parsed.config_error}`
        : ""
    }`;
  } else if (parsed.credential === "unsupported") {
    message = "這份執行檔沒有 Windows Credential Manager；不能保存金鑰，也不能用 Azure。";
  } else if (parsed.credential === "unreadable") {
    el.azureState.classList.add("bad");
    message = "Windows Credential Manager 裡的金鑰狀態讀不出來；沒有把它當成不存在，也沒有送出 request。你仍可刪掉那一格後重存。";
  } else if (!parsed.enabled) {
    message = `Azure 雲端朗讀目前關閉；金鑰${
      parsed.credential === "present" ? "已保存在 Windows Credential Manager" : "尚未保存"
    }，但不會因此自動連線。`;
  } else if (parsed.region === null) {
    message = "Azure 開關已打開，但還沒選金鑰所屬區域；沒有可用 endpoint，也不會送出 request。";
  } else if (parsed.credential === "missing") {
    message = "Azure 開關與區域已有設定，但 Windows Credential Manager 裡沒有金鑰；不會送出 request。";
  } else if (parsed.consented !== true) {
    message =
      parsed.consented === false
        ? "還沒勾第四張 Azure 朗讀同意書；即使開關、區域與金鑰都齊了，也不會送出 request。"
        : "問不到第四張 Azure 朗讀同意書；在問得到以前不會送出 request。";
  } else if (parsed.ready) {
    el.azureState.classList.add("ok");
    message = "四個條件都齊了。每份最新答案完成後會自動送出正文並播放一次；答案下方的 Azure 按鈕可停止或手動重播，重播會再送一次。關閉操作成功回覆後就不再開始新的自動朗讀。";
  } else {
    el.azureState.classList.add("bad");
    message = "Azure 狀態彼此不一致；沒有把它畫成已可連線。";
  }
  el.azureState.textContent = message;
}

async function refreshAzureTts() {
  if (!el.azureSection) return null;
  if (invoke === null) {
    paintAzureTts(null, "這一頁不在 AI-Sister desktop 裡，沒有讀取或保存 Azure 設定。");
    return null;
  }
  if (azureTtsBusy) {
    azureTtsRefreshQueued = true;
    return null;
  }
  azureTtsRefreshQueued = false;
  const revision = ++azureTtsRevision;
  try {
    const azureStatus = await invoke("azure_tts_read");
    if (revision !== azureTtsRevision) return null;
    paintAzureTts(azureStatus);
    return azureTtsView(azureStatus);
  } catch (err) {
    if (revision === azureTtsRevision) {
      paintAzureTts(null, `問不到 Azure 雲端朗讀狀態；沒有送出 request。${String(err?.message ?? err)}`);
    }
    return null;
  }
}

async function setAzureTtsConfig(event) {
  if (!isTrustedUserAction(event) || invoke === null || azureTtsBusy || !azureTtsStatus) {
    paintAzureTts(azureTtsStatus);
    return;
  }
  const enabled = el.azureEnabled?.checked === true;
  const region = el.azureRegion?.value ?? "";
  const voice = el.azureVoice?.value ?? "";
  if ((region !== "" && !Object.hasOwn(AZURE_ENDPOINTS, region)) || !AZURE_VOICES.includes(voice)) {
    paintAzureTts(azureTtsStatus, "這不是 alpha.109 允許的 Azure 區域或繁中聲音；沒有保存。");
    return;
  }
  azureTtsBusy = true;
  const revision = ++azureTtsRevision;
  paintAzureTts(azureTtsStatus);
  try {
    const azureStatus = await invoke("azure_tts_config_set", {
      enabled,
      region: region === "" ? null : region,
      voice,
    });
    try {
      if (revision === azureTtsRevision) paintAzureTts(azureStatus);
    } catch {
      // 保存已經完成。重畫失敗不改口成沒有完整存好。
    }
  } catch (err) {
    azureTtsBusy = false;
    if (revision !== azureTtsRevision) {
      if (azureTtsRefreshQueued) await refreshAzureTts();
      else paintAzureTts(azureTtsStatus);
      return;
    }
    try {
      await refreshAzureTts();
    } catch {
      // 重讀的 catch 裡若 paintAzureTts 再丟，例外會穿出 refreshAzureTts。
      // 這次設定 request 已經送出而且失敗了，畫面不能停在「沒有送出 request」。
    }
    paintAzureTts(
      azureTtsStatus,
      `Azure 開關、區域與聲音沒有完整存好：${String(err?.message ?? err)}`,
    );
    return;
  }
  azureTtsBusy = false;
  if (azureTtsRefreshQueued) {
    await refreshAzureTts();
  } else {
    paintAzureTts(azureTtsStatus);
  }
}

async function saveAzureTtsKey(event) {
  if (!isTrustedUserAction(event) || invoke === null || azureTtsBusy || !el.azureKey) return;
  const key = el.azureKey.value;
  // DOM 不保留這串。後端只回 present/missing/unreadable/unsupported，永遠不回 key。
  el.azureKey.value = "";
  if (key === "") {
    paintAzureTts(azureTtsStatus, "金鑰是空的，沒有保存。");
    return;
  }
  azureTtsBusy = true;
  const revision = ++azureTtsRevision;
  paintAzureTts(azureTtsStatus);
  try {
    const azureStatus = await invoke("azure_tts_key_set", { key });
    try {
      if (revision === azureTtsRevision) paintAzureTts(azureStatus);
    } catch {
      // 保存已經完成。重畫失敗不改口成沒有保存。
    }
  } catch (err) {
    azureTtsBusy = false;
    if (revision !== azureTtsRevision) {
      if (azureTtsRefreshQueued) await refreshAzureTts();
      else paintAzureTts(azureTtsStatus);
      return;
    }
    try {
      await refreshAzureTts();
    } catch {
      // 重讀的 catch 裡若 paintAzureTts 再丟，例外會穿出 refreshAzureTts。
      // 這次保存 request 已經送出而且失敗了，畫面不能停在「沒有送出 request」。
    }
    paintAzureTts(azureTtsStatus, `金鑰沒有保存：${String(err?.message ?? err)}`);
    return;
  }
  azureTtsBusy = false;
  if (azureTtsRefreshQueued) {
    await refreshAzureTts();
  } else {
    paintAzureTts(azureTtsStatus);
  }
}

async function deleteAzureTtsKey(event) {
  if (!isTrustedUserAction(event) || invoke === null || azureTtsBusy) return;
  azureTtsBusy = true;
  const revision = ++azureTtsRevision;
  paintAzureTts(azureTtsStatus);
  try {
    const azureStatus = await invoke("azure_tts_key_delete");
    try {
      if (revision === azureTtsRevision) paintAzureTts(azureStatus);
    } catch {
      // 刪除已經完成。重畫失敗不改口成沒有刪掉。
    }
  } catch (err) {
    azureTtsBusy = false;
    if (revision !== azureTtsRevision) {
      if (azureTtsRefreshQueued) await refreshAzureTts();
      else paintAzureTts(azureTtsStatus);
      return;
    }
    try {
      await refreshAzureTts();
    } catch {
      // 重讀的 catch 裡若 paintAzureTts 再丟，例外會穿出 refreshAzureTts。
      // 這次刪除 request 已經送出而且失敗了，畫面不能停在「沒有送出 request」。
    }
    paintAzureTts(azureTtsStatus, `金鑰沒有刪掉：${String(err?.message ?? err)}`);
    return;
  }
  azureTtsBusy = false;
  if (azureTtsRefreshQueued) {
    await refreshAzureTts();
  } else {
    paintAzureTts(azureTtsStatus);
  }
}

async function openAzureConsent(event) {
  if (!isTrustedUserAction(event) || invoke === null) return;
  try {
    await invoke("open_onboarding");
  } catch (err) {
    paintAzureTts(azureTtsStatus, `四張同意書開不起來：${String(err?.message ?? err)}`);
  }
}

let usageStatus = null;
// 畫過的用量畫面裡最新的世代。原生端每作廢一次就前進一代；被作廢的那一趟交回的畫面
// 標著它開始時的世代。
let usageGenerationShown = -1;
// 系統匣最後送來的全停狀態；還沒收到是 null。
let usageStopPhase = null;
// 同一個原生世代內也可能有多次讀取。較新的查詢或讀取一送出，舊重讀就不能重畫。
let usageReadSequence = 0;

function formatUtcStamp(ms) {
  if (typeof ms !== "number" || !Number.isFinite(ms)) return "";
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return "";
  const pad = (n) => String(n).padStart(2, "0");
  return (
    date.getUTCFullYear() +
    "-" +
    pad(date.getUTCMonth() + 1) +
    "-" +
    pad(date.getUTCDate()) +
    " " +
    pad(date.getUTCHours()) +
    ":" +
    pad(date.getUTCMinutes()) +
    " UTC"
  );
}

function previousBoardStamp(raw) {
  const fetched = formatUtcStamp(raw?.last_success_unix_ms);
  if (fetched) return fetched;
  if (typeof raw?.board_updated_at === "string" && raw.board_updated_at.trim() !== "") {
    return raw.board_updated_at.trim();
  }
  return "";
}

function hasPreviousBoard(raw) {
  return (
    (Array.isArray(raw?.products) && raw.products.length > 0) || previousBoardStamp(raw) !== ""
  );
}

// 只有手動重新查詢的回答才說「這次」。連續存檔可能共用前一筆剛查到的結果。
// 開頁、事件和補讀只是讀回存著的看板，那一份可能剛被存檔或背景查詢查過。
function paintUsage(raw, actionError = "", { answersQuery = false } = {}) {
  if (!el.usageState) return;
  // 比畫過的那一份舊就不畫：較新的樣子（全停、剛存的設定）已經在卡上，蓋回去會把它
  // 畫回舊的。同一代照畫。
  if (Number.isSafeInteger(raw?.generation)) {
    if (raw.generation < usageGenerationShown) return;
    usageGenerationShown = raw.generation;
  }
  // 其他行程發出的全停不會改變本行程的世代。以最近一次全停通知為下限。
  if (usageStopPhase !== null && usageStopPhase !== "clear" && !raw?.stopped) {
    raw = { ...raw, stopped: true };
  }
  usageStatus = raw;
  if (el.usageEndpoint) {
    el.usageEndpoint.textContent = raw?.endpoint || "https://limitreset.net/api/v1/status";
  }
  if (el.usageAttribution) {
    el.usageAttribution.textContent = raw?.attribution || "LimitReset（limitreset.net），CC BY 4.0";
  }
  if (el.usageLocalEnabled && typeof raw?.local_sessions_enabled === "boolean") {
    el.usageLocalEnabled.checked = raw.local_sessions_enabled;
  }
  if (el.usagePublicEnabled && typeof raw?.enabled === "boolean") {
    el.usagePublicEnabled.checked = raw.enabled;
  }
  if (el.usageReaction && typeof raw?.reaction_enabled === "boolean") {
    el.usageReaction.checked = raw.reaction_enabled;
  }
  if (el.usageLocalDir && typeof raw?.local_sessions_dir === "string") {
    el.usageLocalDir.value = raw.local_sessions_dir;
  }
  paintUsageRefresh();
  el.usageState.classList.remove("bad", "ok");
  let message;
  if (actionError) {
    el.usageState.classList.add("bad");
    message = actionError;
    if (raw?.stopped === true) message += "\n全停中，公開看板不會連線。";
  } else if (!raw?.config_readable) {
    el.usageState.classList.add("bad");
    message =
      typeof raw?.config_error === "string" && raw.config_error !== ""
        ? raw.config_error
        : "用量設定讀不出來。";
    if (raw?.stopped === true) message += "\n全停中，公開看板不會連線。";
  } else if (raw.stopped) {
    message = "全停中，公開看板不會連線。";
    if (typeof raw.config_error === "string" && raw.config_error !== "") {
      message += `\n${raw.config_error}`;
    }
  } else if (typeof raw.config_error === "string" && raw.config_error !== "") {
    el.usageState.classList.add("bad");
    message = raw.config_error;
  } else if (!raw.enabled) {
    message = "公開看板關閉，不會送出 GET。";
  } else if (raw.fetch_error) {
    el.usageState.classList.add("bad");
    message = `公開看板這次沒查到：${raw.fetch_error}`;
    if (hasPreviousBoard(raw)) {
      const stamp = previousBoardStamp(raw);
      message += stamp ? `。底下列的是上一份（${stamp}）。` : "。底下列的是上一份。";
    }
  } else if (raw.board_live && raw.served_from === "network") {
    el.usageState.classList.add("ok");
    message = "已讀到公開看板，這是即時結果。這是全球產品公告，不是你的帳號重置證明。";
    if (
      Array.isArray(raw.products) &&
      raw.products.length > 0 &&
      raw.products.every((product) => product?.reset === "none")
    ) {
      message += "看板上沒有已驗證重置事件。";
    }
  } else if (raw.board_live && raw.served_from === "cache") {
    const stamp = formatUtcStamp(raw.last_success_unix_ms);
    if (!stamp) {
      message = "公開看板查到過，但沒有記下時間。這是全球產品公告，不是你的帳號重置證明。";
    } else if (answersQuery) {
      message = `公開看板的查到時間是 ${stamp}，這次沒有送出 GET。這是全球產品公告，不是你的帳號重置證明。`;
    } else {
      message = `公開看板上次查到是 ${stamp}。這是全球產品公告，不是你的帳號重置證明。`;
    }
    if (
      Array.isArray(raw.products) &&
      raw.products.length > 0 &&
      raw.products.every((product) => product?.reset === "none")
    ) {
      message += "看板上沒有已驗證重置事件。";
    }
  } else {
    message = "公開看板已開啟，還沒查過。";
  }
  const skipBits = [];
  if (Number(raw?.local_files_capped) > 0) {
    skipBits.push(`達讀取上限未讀 ${raw.local_files_capped} 個檔案`);
  }
  if (Number(raw?.local_skipped_large) > 0) {
    skipBits.push(`過大檔案 ${raw.local_skipped_large} 個`);
  }
  if (Number(raw?.local_truncated_lines) > 0) {
    skipBits.push(`過長資料 ${raw.local_truncated_lines} 行`);
  }
  if (Number(raw?.local_skipped_deep) > 0) {
    skipBits.push(`深度超過上限的目錄 ${raw.local_skipped_deep} 個`);
  }
  if (Number(raw?.local_skipped_symlink) > 0) {
    skipBits.push(`符號連結 ${raw.local_skipped_symlink} 個`);
  }
  if (Number(raw?.local_skipped_hidden) > 0) {
    skipBits.push(`點開頭的項目 ${raw.local_skipped_hidden} 個`);
  }
  if (raw?.local_error) {
    message += `\n本機用量：${raw.local_error}`;
  } else if (raw?.local_sessions_enabled && raw.local_scan_complete === false) {
    message += skipBits.length
      ? `\n本機用量是部分掃描：${skipBits.join("、")}。`
      : "\n本機用量是部分掃描。";
  } else if (raw?.local_sessions_enabled && (!raw.local_products || raw.local_products.length === 0)) {
    message += "\n本機用量：未知。";
  }
  if (raw?.local_sessions_enabled && Number(raw?.local_skipped_auth) > 0) {
    message += `\n另有 ${raw.local_skipped_auth} 個驗證檔沒有讀。`;
  }
  el.usageState.textContent = message;
  if (!el.usageBoard) return;
  const rows = [];
  for (const local of raw?.local_products || []) {
    const observed =
      local.observed_tokens == null ? "已觀察 token：未知" : `已觀察 token：${local.observed_tokens}（本機記錄，不是帳單）`;
    const remaining =
      local.remaining_tokens == null ? "剩餘 token：未知" : `剩餘 token：${local.remaining_tokens}`;
    const observedAt = formatUtcStamp(local.observed_at_unix_ms);
    const when = observedAt === "" ? "" : `；最新紀錄 ${observedAt}`;
    const quotaAt = formatUtcStamp(local.quota_observed_at_unix_ms);
    const quota =
      local.quota_used_percent == null
        ? "額度快照：未知"
        : `額度快照已用 ${local.quota_used_percent}%`;
    const stamp = quotaAt && local.quota_used_percent != null ? `（${quotaAt}）` : "";
    rows.push(`${local.name} ${observed}${when}；${remaining}；${quota}${stamp}`);
  }
  for (const product of raw?.products || []) {
    let reset = "公開看板沒有已驗證重置事件";
    if (product.reset === "confirmed") {
      reset = `已驗證重置 ${product.announced_at || ""}`.trim();
    } else if (product.reset === "unverified") {
      reset = "有事件但未驗證，不當成重置";
    } else if (product.reset === "other") {
      const when = product.announced_at ? `（${product.announced_at}）` : "";
      reset = `有一筆不是重置的事件，不當成重置${when}`;
    }
    const forecast =
      product.forecast_p24 == null
        ? "無預測"
        : `預測 24h ${Math.round(product.forecast_p24 * 100)}%／48h ${Math.round((product.forecast_p48 || 0) * 100)}%（不是確認）`;
    rows.push(`${product.name} ${reset}。${forecast}`);
  }
  el.usageBoard.textContent = rows.join("\n");
}

// 重新查詢鈕：看板開著、沒有全停、也沒有一趟重新查詢在路上才能按。全停也看系統匣送來的
// 狀態：卡上那一份可能還沒重讀到全停。
function paintUsageRefresh() {
  if (!el.usageRefresh) return;
  el.usageRefresh.disabled =
    usageStatus?.enabled !== true ||
    usageStatus?.stopped === true ||
    (usageStopPhase !== null && usageStopPhase !== "clear") ||
    usageSavesUnsettled > 0 ||
    usageQueriesUnsettled > 0;
}

// 這一頁的編號，整頁存活期間不變。原生端拿 (page, sequence) 認出同一頁比較舊的
// 存檔：後面那筆已經排到過，舊的就不寫。所以每一下都立刻送出，不等前一筆回來；
// 他關掉視窗時，最後一下已經送出去了，不是留在這一頁裡排隊。
const usagePage = Math.floor(Math.random() * Number.MAX_SAFE_INTEGER);
// 送出過的存檔筆數，也是最新那筆的 sequence。
let usageRevision = 0;
// 成功回覆記下過的最大 revision。回覆不照送出的順序回來。
let usageAnswered = 0;
// 還沒回來的存檔筆數。
let usageSavesUnsettled = 0;
// 存檔途中略過的重畫；最後一筆存檔回來後補讀一次。
let usageReadOwed = false;
// 還沒回來的重新查詢筆數。一次只跑一趟，所以是 0 或 1。
let usageQueriesUnsettled = 0;
// 存檔或重新查詢途中收到的事件裡，最後交來的那一份畫面。都回來之後卡上就是這一份
// 的話不補讀。
let usageEchoOwed = null;
// 卡上現在那句「用量設定沒有存好：…」，沒有就是空字串。
let usageSaveFailure = "";

// 讀取送出前記下：那時有沒有存檔在路上、送過幾筆。
function usageReadMark() {
  return { quiet: usageSavesUnsettled === 0, revision: usageRevision };
}

// 讀取期間只要碰過存檔，讀回來的可能是存檔之前的樣子：畫上去會把較舊的值放回
// 控制項，他下一下就帶著那個值送出去。這種回覆丟掉。
function usageReadMayPaint(mark) {
  if (mark.quiet && usageSavesUnsettled === 0 && usageRevision === mark.revision) return true;
  if (usageSavesUnsettled > 0) {
    // 最後一筆存檔回來後的補讀會畫。
    usageReadOwed = true;
  } else if (usageSaveFailure !== "") {
    // 卡上是較舊的樣子加上沒存好那句；重讀一次畫出真正存下的，那句留著。
    void refreshUsage(usageSaveFailure);
  }
  // 否則卡上已經是最新那筆存檔自己的回覆。
  return false;
}

// 原生端把同一份畫面同時當事件和回答交出來，序列化出來一字不差。
function sameUsageView(a, b) {
  return (
    Number.isSafeInteger(a?.generation) &&
    Number.isSafeInteger(b?.generation) &&
    JSON.stringify(a) === JSON.stringify(b)
  );
}

// 存檔和重新查詢都回來之後，補讀欠下的那一次。欠的只是事件、而最後那個事件交的
// 正是卡上這一份（他剛才那一下自己的回聲）的話不讀：重讀只會把回答換成「上次查到」
// 那一句。
function settleUsageReads() {
  if (usageSavesUnsettled > 0 || usageQueriesUnsettled > 0) return;
  const owed = usageReadOwed;
  const echo = usageEchoOwed;
  usageReadOwed = false;
  usageEchoOwed = null;
  if (owed || (echo !== null && echo.generation >= usageGenerationShown && !sameUsageView(echo, usageStatus))) {
    void refreshUsage(usageSaveFailure);
  }
}

// `actionError` 是補讀時要留在卡上的那句「沒有存好」。
async function refreshUsage(actionError = "") {
  if (!el.usageSection) return null;
  if (invoke === null) {
    paintUsage(null, "這一頁不在 AI-Sister desktop 裡，沒有讀取用量。");
    return null;
  }
  const mark = usageReadMark();
  const sequence = ++usageReadSequence;
  try {
    const raw = await invoke("usage_status_read");
    // 比卡片更新一代的全停仍然有效，即使這次讀取早於手動查詢。
    const newerStop = raw?.stopped && raw.generation > usageGenerationShown;
    if ((!newerStop && sequence !== usageReadSequence) || !usageReadMayPaint(mark)) return null;
    usageSaveFailure = actionError;
    paintUsage(raw, actionError);
    return raw;
  } catch (err) {
    if (sequence !== usageReadSequence || !usageReadMayPaint(mark)) return null;
    const readFailure = `問不到用量狀態：${String(err?.message ?? err)}`;
    usageSaveFailure = actionError;
    paintUsage(null, actionError ? `${actionError}\n${readFailure}` : readFailure);
    return null;
  }
}

async function setUsageConfig(event) {
  if (!isTrustedUserAction(event) || invoke === null) return;
  const revision = ++usageRevision;
  usageSavesUnsettled++;
  paintUsageRefresh();
  // 上一句沒存好留在卡上，等這一筆回來再換；之後只看這一筆的結果。
  usageSaveFailure = "";
  const request = {
    enabled: el.usagePublicEnabled?.checked === true,
    reactionEnabled: el.usageReaction?.checked === true,
    localSessionsEnabled: el.usageLocalEnabled?.checked === true,
    localSessionsDir: el.usageLocalDir?.value ?? "",
    ticket: { page: usagePage, sequence: revision },
  };
  try {
    const raw = await invoke("usage_public_status_set", request);
    if (revision === usageRevision) {
      usageAnswered = revision;
      usageSaveFailure = "";
      try {
        paintUsage(raw);
      } catch {
        // 設定已經存好。重畫失敗不改口成沒有存好。
        // 畫面會停在重畫寫到一半的樣子——這裡修不了那件事（painter 是同步的，
        // 再呼叫一次會丟在同一行）。這裡只負責不要說謊。
      }
    } else if (revision > usageAnswered) {
      // 被後面蓋過：不重畫，控制項留著他最後選的樣子。只記下目前真正存下的；
      // 比這筆更新的回覆已經記過時，這筆就什麼都不算。
      usageAnswered = revision;
      usageStatus = raw;
      // 最新那筆已經失敗回來：卡上換成真正存下的樣子，沒存好那句留著。
      if (usageSaveFailure !== "") paintUsage(raw, usageSaveFailure);
    }
  } catch (err) {
    // 被蓋過的那筆失敗不說話：後面那筆帶著四格完整的值，由它說話。
    if (revision === usageRevision) {
      usageSaveFailure = `用量設定沒有存好：${String(err?.message ?? err)}`;
      paintUsage(usageStatus, usageSaveFailure);
    }
  } finally {
    usageSavesUnsettled--;
    paintUsageRefresh();
    settleUsageReads();
  }
}

async function refreshUsageBoard(event) {
  if (!isTrustedUserAction(event) || invoke === null) return;
  // 一次只跑一趟。兩趟交錯的話，先按的那一下可能拿到後按那一下剛查完的冷卻快取，回來
  // 把「這是即時結果」換成「這次沒有送出 GET」。
  if (usageQueriesUnsettled > 0 || usageSavesUnsettled > 0 || el.usageRefresh?.disabled) return;
  usageReadSequence++;
  const mark = usageReadMark();
  usageQueriesUnsettled++;
  paintUsageRefresh();
  try {
    const raw = await invoke("usage_public_status_refresh");
    // 已被新存檔作廢的查詢不欠補讀，成功存檔自己的回答才是最新的一份。
    if (mark.revision !== usageRevision) return;
    usageSaveFailure = "";
    paintUsage(raw, "", { answersQuery: true });
  } catch (err) {
    // 已被新存檔作廢的查詢不欠補讀，成功存檔自己的回答才是最新的一份。
    if (mark.revision !== usageRevision) return;
    usageSaveFailure = "";
    paintUsage(usageStatus, `公開看板沒有查到：${String(err?.message ?? err)}`);
  } finally {
    usageQueriesUnsettled--;
    paintUsageRefresh();
    settleUsageReads();
  }
}

async function installPersonaAssets(event) {
  if (!isTrustedUserAction(event) || invoke === null || personaAssetOperation !== null) return;
  if (personaAssetStatus?.phase !== "available" && personaAssetStatus?.phase !== "repair-needed") {
    return;
  }
  if (disclosureOf(personaAssetStatus).missing.length > 0) return;

  const operation = ++personaAssetOperationRevision;
  const repairing = personaAssetStatus.phase === "repair-needed";
  personaAssetRefreshRevision += 1;
  personaAssetOperation = "install";
  paintPersonaAssets({ ...personaAssetStatus, phase: "installing" });
  try {
    await invoke("persona_asset_install");
    if (operation !== personaAssetOperationRevision) return;
    personaAssetOperation = null;
    try {
      await Promise.all([refreshPersonaAssets(), refreshPersonaVoice()]);
    } catch {
      // 下載或修復已經完成。重畫失敗不改口成沒有完成。
    }
  } catch (err) {
    if (operation !== personaAssetOperationRevision) return;
    personaAssetOperation = null;
    try {
      await refreshPersonaAssets();
    } catch {
      // refreshPersonaAssets 的 catch 裡若 paintPersonaAssets 再丟，例外會穿出來。
      // 這次沒有完成，失敗句仍要畫上去。
    }
    showPersonaAssetError(
      `${repairing ? "修復" : "下載"}沒有完成：${String(err?.message ?? err)}。17 張內建角色圖仍可使用。`,
    );
  }
}

async function cancelPersonaAssetInstall(event) {
  if (!isTrustedUserAction(event) || invoke === null || personaAssetStatus?.phase !== "installing") {
    return;
  }
  const operation = ++personaAssetOperationRevision;
  personaAssetRefreshRevision += 1;
  personaAssetOperation = "cancel";
  paintPersonaAssets(personaAssetStatus);
  try {
    await invoke("persona_asset_cancel");
    if (operation !== personaAssetOperationRevision) return;
    personaAssetOperation = null;
    try {
      await refreshPersonaAssets();
    } catch {
      // 取消已經完成。重畫失敗不改口成取消失敗。
    }
  } catch (err) {
    if (operation !== personaAssetOperationRevision) return;
    personaAssetOperation = null;
    try {
      await refreshPersonaAssets();
    } catch {
      // refreshPersonaAssets 的 catch 裡若 paintPersonaAssets 再丟，例外會穿出來。
      // 這次取消失敗，失敗句仍要畫上去。
    }
    showPersonaAssetError(`取消失敗：${String(err?.message ?? err)}。下載狀態沒有被假裝成已停止。`);
  }
}

async function removePersonaAssets(event) {
  if (!isTrustedUserAction(event) || invoke === null || personaAssetOperation !== null) return;
  if (personaAssetStatus?.phase !== "installed" && personaAssetStatus?.phase !== "repair-needed") {
    return;
  }
  const operation = ++personaAssetOperationRevision;
  personaAssetRefreshRevision += 1;
  personaAssetOperation = "remove";
  paintPersonaAssets({ ...personaAssetStatus, phase: "removing" });
  try {
    await invoke("persona_asset_remove");
    if (operation !== personaAssetOperationRevision) return;
    personaAssetOperation = null;
    try {
      await Promise.all([refreshPersonaAssets(), refreshPersonaVoice()]);
    } catch {
      // 刪除已經完成。重畫失敗不落進三臂失敗句。
    }
  } catch (err) {
    if (operation !== personaAssetOperationRevision) return;
    personaAssetOperation = null;
    try {
      await refreshPersonaAssets();
    } catch {
      // refreshPersonaAssets 的 catch 裡若 paintPersonaAssets 再丟，例外會穿出來。
      // 這次刪除的失敗句仍要畫上去。
    }
    const reason = String(err?.message ?? err);
    if (personaAssetStatus?.phase === "available") {
      // 後端可能已精準刪完 cache，只是 config 本來就壞了、因此無法把 voice 偏好
      // 一起寫回。把這種部分成功叫作「刪除失敗」會和同一句後半段互相打臉。
      showPersonaAssetError(`本機素材現在已移除，但後續設定沒有全部完成：${reason}`);
    } else if (
      personaAssetStatus?.phase === "installed" ||
      personaAssetStatus?.phase === "repair-needed"
    ) {
      showPersonaAssetError(`刪除沒有完成：${reason}。畫面仍以後端回報的狀態為準。`);
    } else {
      showPersonaAssetError(`刪除結果無法確認：${reason}。重新開啟設定再查一次本機狀態。`);
    }
  }
}

async function setPersonaVoice(event) {
  if (!isTrustedUserAction(event) || invoke === null || !el.personaVoice) {
    if (el.personaVoice) el.personaVoice.checked = personaVoiceEnabled;
    return;
  }
  if (unreadable || !personaVoiceKnown || personaVoiceBusy) {
    el.personaVoice.checked = personaVoiceEnabled;
    return;
  }

  const wanted = el.personaVoice.checked;
  const revision = ++personaVoiceRevision;
  personaVoiceBusy = true;
  paintPersonaVoice();
  try {
    const result = await invoke("persona_voice_set", { enabled: wanted });
    if (revision !== personaVoiceRevision) return;
    if (typeof result?.voice_enabled !== "boolean") {
      personaVoiceEnabled = false;
      personaVoiceKnown = false;
      personaVoiceBusy = false;
      const unconfirmed = "語音設定結果缺少可辨識的開關；無法確認是否已改，請重新讀取。";
      try {
        paintPersonaVoice(unconfirmed);
      } catch {
        // 這一句是「無法確認」。重畫失敗不能改口成肯定的「沒有改」。
        // 畫面會停在重畫寫到一半的樣子——這裡修不了那件事（painter 是同步的，
        // 再呼叫一次會丟在同一行）。這裡只負責不要說謊。
      }
      return;
    }
    personaVoiceEnabled = result.voice_enabled;
    personaVoiceKnown = true;
    personaVoiceBusy = false;
    try {
      paintPersonaVoice();
    } catch {
      // 開關已經是回條上的值。重畫失敗不改口成沒有改。
      // 畫面會停在重畫寫到一半的樣子——這裡修不了那件事（painter 是同步的，
      // 再呼叫一次會丟在同一行）。這裡只負責不要說謊。
    }
  } catch (err) {
    if (revision !== personaVoiceRevision) return;
    personaVoiceBusy = false;
    el.personaVoice.checked = personaVoiceEnabled;
    paintPersonaVoice(`語音設定沒有改：${String(err?.message ?? err)}`);
  }
}

function apply(s) {
  // settings_read 是 Rust typed config 的投影，但 renderer 不能拿那件事替自己的
  // seam 背書。未知／缺少 ID 讓整份設定 unreadable，不可把它靜默畫成 ChatGPT。
  if (typeof s?.persona_id !== "string" || !Object.hasOwn(PERSONA_TAGLINES, s.persona_id)) {
    if (el.personaId) {
      if (typeof s?.persona_id === "string" && s.persona_id !== "") {
        // 真 select 不接受名單外的 value，另外留一份原值供畫面／診斷分清楚
        // 「讀到未知 ID」和「根本沒讀到」。假 DOM 也會保留 value，守住不能
        // 被開場 ChatGPT 預覽改寫的那條線。
        el.personaId.dataset.unrecognizedPersonaId = s.persona_id;
        el.personaId.value = s.persona_id;
      } else {
        delete el.personaId.dataset.unrecognizedPersonaId;
        el.personaId.value = "";
      }
    }
    throw new Error("設定回傳了這一版不認得的角色 ID；沒有套用這份設定。");
  }
  queryLogWas = s.query_log;
  rememberToldWas = s.remember_told;
  el.path.textContent = s.path;
  if (el.personaEnabled) el.personaEnabled.checked = s.persona_enabled !== false;
  if (el.personaId) {
    delete el.personaId.dataset.unrecognizedPersonaId;
    el.personaId.value = s.persona_id;
  }
  if (el.personaConsentReadAloud) el.personaConsentReadAloud.checked = s.persona_consent_read_aloud === true;
  if (el.personaMotion) el.personaMotion.checked = s.persona_motion !== false;
  if (el.personaTapLines) el.personaTapLines.checked = s.persona_tap_lines !== false;
  el.apps.value = s.excluded_apps.join("\n");
  el.urls.value = s.excluded_urls.join("\n");
  el.titles.value = s.excluded_titles.join("\n");
  el.screenshare.checked = s.pause_on_screenshare;
  el.redact.checked = s.redact_clipboard_secrets;
  el.querylog.checked = s.query_log;
  el.rememberTold.checked = s.remember_told;
  el.framesDays.value = s.frames_days;
  el.textDays.value = s.text_days;
  // 只有完整 settings_read 套用到這裡，才有資格把某位叫作「設定檔目前存的」。
  // 點卡片只會改上面的 hidden select；write 失敗時這個基準不會跟著移動。
  savedPersonaId = s.persona_id;
  paintPersonaSettings();
}

const BRAIN_PROVIDER_IDS = Object.freeze(["claude", "codex", "gemini", "grok"]);

function canConnectBrainCli(provider) {
  return provider?.can_connect ?? (provider?.installed === true);
}

function validBrainCliView(next) {
  if (
    !Array.isArray(next?.providers) ||
    next.providers.length !== BRAIN_PROVIDER_IDS.length ||
    (!BRAIN_PROVIDER_IDS.includes(next?.selected) && next?.selected !== null) ||
    (next?.selected_missing !== undefined && typeof next.selected_missing !== "boolean") ||
    typeof next?.custom_configured !== "boolean" ||
    typeof next?.busy !== "boolean"
  ) {
    return false;
  }
  return next.providers.every(
    (provider, index) =>
      provider?.id === BRAIN_PROVIDER_IDS[index] &&
      typeof provider.label === "string" &&
      typeof provider.installed === "boolean" &&
      (provider.can_connect === undefined || typeof provider.can_connect === "boolean") &&
      (provider.version === null || typeof provider.version === "string") &&
      (provider.alternative == null ||
        (provider.selected && canConnectBrainCli(provider) &&
          (provider.alternative.version === null || typeof provider.alternative.version === "string"))) &&
      typeof provider.selected === "boolean" &&
      provider.selected === (next.selected === provider.id),
  );
}

function setBrainCliView(next) {
  if (!validBrainCliView(next)) {
    throw new Error("CLI 狀態格式不符合這一版 AI-Sister");
  }
  brainCliView = next;
  if (!next.busy) brainCliCancelling = false;
}

function brainCliBusy() {
  return brainCliRunning || brainCliView?.busy === true;
}

function paintBrain() {
  const selected = brainCliView?.selected ?? null;
  const missing = brainCliView?.selected_missing === true;
  const busy = brainCliBusy();
  for (const providerId of BRAIN_PROVIDER_IDS) {
    const nodes = el.brainProviders[providerId];
    const provider = brainCliView?.providers?.find((item) => item.id === providerId);
    const installed = provider?.installed === true;
    const active = selected === providerId;
    nodes.card?.classList.toggle("active", active);
    if (nodes.status) {
      if (!provider) {
        nodes.status.textContent = "正在偵測…";
      } else if (active) {
        const current = missing
          ? "原連線失效"
          : provider.version ? `已選用 · ${provider.version}` : "已選用";
        const other = provider.alternative;
        nodes.status.textContent = !other
          ? current
          : other.version ? `${current} · 另找到 ${other.version}` : `${current} · 另有安裝位置`;
      } else {
        nodes.status.textContent = installed ? provider.version ?? "已安裝" : "未安裝";
      }
    }
    if (nodes.action) {
      nodes.action.textContent = !active
        ? "登入並選用"
        : missing
          ? "重新連接"
          : provider?.alternative ? "登入並改用" : "重新登入";
      nodes.action.disabled = unreadable || busy || !canConnectBrainCli(provider);
    }
  }

  if (el.brainTest) {
    el.brainTest.hidden = selected === null;
    el.brainTest.disabled = unreadable || busy || selected === null || missing;
  }
  if (el.brainCancel) {
    el.brainCancel.hidden = !busy;
    el.brainCancel.disabled = brainCliCancelling;
  }
  if (!el.brainSay) return;
  if (unreadable) {
    el.brainSay.hidden = true;
    return;
  }
  el.brainSay.hidden = false;
  el.brainSay.classList.remove("bad", "ok");
  if (brainCliMessage !== null) {
    el.brainSay.textContent = brainCliMessage;
    if (brainCliMessageBad) el.brainSay.classList.add("bad");
    else if (!busy) el.brainSay.classList.add("ok");
    return;
  }
  if (selected === null) {
    el.brainSay.textContent = brainCliView?.custom_configured
      ? "選一個 CLI，接好後會取代目前的自訂大腦。"
      : "選一個已安裝的 CLI。";
    return;
  }
  const current = brainCliView.providers.find((provider) => provider.id === selected);
  const label = current?.label ?? selected;
  if (missing) {
    el.brainSay.classList.add("bad");
    el.brainSay.textContent = canConnectBrainCli(current)
      ? `找不到原本的 ${label} 連線。按「重新連接」登入並測試，成功後才會更改設定。`
      : `找不到原本的 ${label}。安裝後重開設定，或選用其他已安裝的 CLI。`;
    return;
  }
  if (cloudOk === null) {
    el.brainSay.textContent = `${label} 已接好。`;
    return;
  }
  if (cloudOk === false) {
    el.brainSay.textContent = `${label} 已接好。完成第二張「雲端解讀」後，文字問題才會交給它。`;
    return;
  }
  el.brainSay.classList.add("ok");
  el.brainSay.textContent = `${label} 已接好，會接手每個文字問題並查本機記憶。`;
}

async function refreshBrainCli(generation, keepMessage = false) {
  if (invoke === null || generation !== brainCliGeneration) return;
  try {
    const next = await invoke("brain_cli_read");
    // 登入或測試自己會帶回結果，途中重讀的忙碌狀態不能留到結束後。
    if (generation !== brainCliGeneration || brainCliRunning) return;
    setBrainCliView(next);
  } catch (err) {
    if (generation !== brainCliGeneration || brainCliRunning || keepMessage) return;
    throw err;
  }
  if (!keepMessage) {
    brainCliMessage = null;
    brainCliMessageBad = false;
  }
  paintBrain();
}

async function runBrainCli(event, providerId = null) {
  if (event?.isTrusted !== true || invoke === null || brainCliBusy() || unreadable) return;
  ++brainCliGeneration;
  brainCliRunning = true;
  brainCliMessageBad = false;
  brainCliMessage = providerId === null
    ? "正在測試目前的大腦…"
    : providerId === "gemini"
      ? "Gemini 登入視窗已開啟。完成 Google 登入後輸入 /quit；接著會自動測試。"
      : "登入視窗已開啟；完成後會自動測試。";
  paintBrain();
  try {
    const outcome = providerId === null
      ? await invoke("brain_cli_test")
      : await invoke("brain_cli_connect", { provider: providerId });
    setBrainCliView(outcome.brain);
    brainCliMessage = providerId === null
      ? `${outcome.label} 測試通過。`
      : `${outcome.label} 已登入、測通並設為大腦。`;
    brainCliMessageBad = false;
  } catch (err) {
    brainCliMessage = String(err?.message ?? err);
    brainCliMessageBad = true;
  } finally {
    // 先讓這次的取消回條失效，再顯示最後結果。
    ++brainCliGeneration;
    brainCliRunning = false;
    brainCliCancelling = false;
    paintBrain();
  }
  // 失敗回條沒有附最新狀態，補讀時保留失敗原因。
  if (brainCliMessageBad) await refreshBrainCli(brainCliGeneration, true);
}

async function cancelBrainCli(event) {
  if (event?.isTrusted !== true || invoke === null || !brainCliBusy() || brainCliCancelling) return;
  const generation = brainCliGeneration;
  brainCliCancelling = true;
  paintBrain();
  try {
    const accepted = await invoke("brain_cli_cancel");
    if (generation !== brainCliGeneration || !brainCliBusy()) return;
    brainCliCancelling = accepted && brainCliRunning;
    brainCliMessage = accepted ? "正在取消…" : "登入或測試已經結束。";
    brainCliMessageBad = false;
    // 重開設定時已在進行的工作，這一頁收不到它的完成回條。
    if (!brainCliRunning) await refreshBrainCli(generation);
  } catch (err) {
    if (generation !== brainCliGeneration || !brainCliBusy()) return;
    brainCliMessage = String(err?.message ?? err);
    brainCliMessageBad = true;
    brainCliCancelling = false;
  }
  paintBrain();
}

async function refreshBrainFacts() {
  if (invoke === null) {
    cloudOk = null;
    watchingNow = "unreadable";
    return;
  }
  try {
    // **不可以叫 `view`。** `check-combo-is-readable.py` 的白名單是正面表列：
    // `settings.js` 裡的 `view` 後面永遠要接一個 `.`。那條規則成立的前提是
    // 「這顆物件只活在 `paintHotkey` 裡」——熱鍵那一份，生的 accelerator
    // 不准走上畫面。這裡多一個同名的區域變數，會讓那道閘門在一段跟熱鍵
    // 完全無關的程式碼上翻紅（實測過，就是這兩行）。
    const consentView = await invoke("consent_read");
    const sheet = (consentView?.sheets ?? []).find(
      (s) => s.key === "cloud-reading",
    );
    cloudOk = sheet ? sheet.effective === true : null;
  } catch {
    cloudOk = null;
  }
  try {
    const w = await invoke("recording_state");
    // `recording_state` 回五個字串（見 main.rs 上面那段 doc）。少收一個若掉進
    // `"none"`，那句會寫著「等你按下『開始記錄』」——
    // 想最後一段的那兩分鐘按下去是會被擋的。
    watchingNow =
      w === "recording" ||
      w === "booting" ||
      w === "thinking" ||
      w === "none" ||
      w === "unreadable"
        ? w
        : "unreadable";
  } catch {
    watchingNow = "unreadable";
  }
}

/**
 * 現在這張表是不是「不算數」的狀態。
 *
 * 存在的理由是 `save()` 的 `finally`：它無條件把儲存鍵點亮，而這正好會拆掉
 * `setUnreadable(true)` 剛做的事。那個 `finally` 本來是對的（按鈕在存的期間
 * 灰掉，存完不管成敗都要能再按），它只是不知道自己中間可能經過一個**清空
 * 整張表**的分支。
 */
let unreadable = false;

function setUnreadable(on) {
  unreadable = on;
  if (on) {
    // `persona_asset_status` 不讀 config，所以素材修復／刪除仍能用；語音開關會寫
    // config，讀壞時不能拿上一次的勾勾冒充現在值。
    personaVoiceKnown = false;
    personaVoiceEnabled = false;
    // Azure 的開關／區域／聲音也在同一份 config.toml。先讓較早發出的獨立讀取
    // 失效，不能讓它稍後成功回來，又把壞掉的設定畫成一組可用值。Credential 與
    // 同意書是獨立狀態，保留已經問到的四態與 effective 結果，刪金鑰出口仍可用。
    ++localTtsRevision;
    paintLocalTts({
      generation: localTtsStatus?.generation ?? 0,
      config_readable: false,
      enabled: null,
      voice_enabled: null,
      endpoint: null,
      health_endpoint: null,
      service: "missing",
      persona: null,
      ready: false,
      config_error: "同一份 config.toml 目前讀不出來。",
    });
    ++azureTtsRevision;
    paintAzureTts({
      generation: azureTtsStatus?.generation ?? 0,
      config_readable: false,
      enabled: null,
      region: null,
      voice: null,
      endpoint: null,
      credential: azureTtsStatus?.credential ?? "unreadable",
      consented: azureTtsStatus?.consented ?? null,
      consent_at: azureTtsStatus?.consent_at ?? null,
      ready: false,
      config_error: "同一份 config.toml 目前讀不出來。",
    });
  }
  for (const node of [
    ...BRAIN_PROVIDER_IDS.map((providerId) => el.brainProviders[providerId].action),
    el.brainTest,
    el.personaEnabled,
    el.personaId,
    el.personaConsentReadAloud,
    el.personaMotion,
    el.personaTapLines,
    el.apps,
    el.urls,
    el.titles,
    el.screenshare,
    el.redact,
    el.querylog,
    el.rememberTold,
    el.framesDays,
    el.textDays,
    el.save,
  ]) {
    if (node) node.disabled = on;
  }
  for (const box of [el.apps, el.urls, el.titles]) {
    if (!box) continue;
    if (on) {
      box.value = "";
      box.placeholder =
        "讀不出設定檔——正在跑的記錄用的還是舊的那一份，這裡顯示不了它。";
    } else {
      box.placeholder = "";
    }
  }
  if (on) el.path.textContent = "讀不出來";
  if (el.unreadable) {
    // 這裡是 textContent，不是 markdown——寫 `**…**` 只會印出星號。
    el.unreadable.textContent =
      "讀不出設定檔，所以角色、Azure 開關／區域／聲音與底下由 config.toml 控制的每一格都不算數：" +
      "底下的空白和沒打勾，不代表那些規則沒生效。正在跑的記錄用的是它上次讀成功的那一份，" +
      "排除規則和兩道防線都還在擋。Windows 登入項與 Azure credential 是獨立狀態，仍可照各自回報操作。" +
      "修好底下那行錯誤再回來。";
    el.unreadable.hidden = !on;
  }
  paintBrain();
  paintPersonaSettings();
  paintPersonaVoice();
}

/**
 * 讀一份新的畫上去。回傳「讀出來了沒」。
 *
 * 那個回傳值是給 `save()` 用的，而它是必要的：這個函式成功的時候會 `say("")`
 * ——那件事本身是對的（重新讀一份，就不該留著上一件事的結果掛在那裡），但
 * `save()` 存完會呼叫它，於是「存好了」講完幾毫秒就被抹成空白。兩行各自都對，
 * 湊起來這一頁在**成功**的時候永遠沉默，只有失敗才說話（`catch` 走不到這裡）。
 * 對按下按鈕的人來說，沉默就是「按了沒反應」。
 */
async function load() {
  if (invoke === null) {
    say("這一頁不是在 AI-Sister 裡打開的，改了不會存到任何地方。", true);
    return false;
  }
  // 前兩份都不讀 config；Azure 那份即使 config 壞掉也會獨立回報 credential
  // 狀態。先各自送出去，後面仍 await，讓呼叫 load() 的人拿到穩定畫面。
  const brainGeneration = brainCliGeneration;
  const personaAssetsRead = refreshPersonaAssets();
  const loginStartupRead = refreshLoginStartup();
  const platformAccessRead = refreshPlatformAccess();
  const localTtsRead = refreshLocalTts();
  const azureTtsRead = refreshAzureTts();
  const usageRead = refreshUsage();
  let ok = false;
  try {
    apply(await invoke("settings_read"));
    setUnreadable(false);
    say("");
    await refreshPersonaVoice();
    await refreshBrainCli(brainGeneration);
    await refreshBrainFacts();
    paintBrain();
    await relint();
    ok = true;
  } catch (err) {
    // `apply` 在 `await` 之後才跑，所以讀失敗時不會套用任何可寫設定；唯一可能
    // 留下的是 hidden select 上那份未知 persona ID，專門用來避免把它改寫成 ChatGPT。
    // 其餘畫面仍留著 settings.html 的預設值：三個空的排除框、兩顆沒打勾的防線。
    // 而那正好是「什麼都沒擋、兩道防線都關了」長的樣子。
    //
    // 真正在跑的 recorder 這時候用的是舊的那一份（見 `Config::reload`），
    // 九條 app、十六條網址、兩道防線全部照常生效。畫面和事實完全相反，
    // 而唯一的線索是底下那條 bar 上的 TOML 錯誤。
    setUnreadable(true);
    say(String(err?.message ?? err), true);
  }
  // 素材 cache 有自己的狀態檔，不依賴 config.toml。即使上面的設定讀壞了，
  // 使用者仍要看得到並能修復或刪除素材；把這行放進 try 成功臂會把那條出口一起關掉。
  await personaAssetsRead;
  // Windows 登入項同樣不在 config.toml 裡。設定檔壞掉時仍要顯示真實 registry
  // 狀態，也仍可由可信點擊立即修改。
  await loginStartupRead;
  await platformAccessRead;
  // Azure 金鑰和第四張同意書不屬於頁尾 settings payload；設定檔壞掉時也要
  // 說得出 credential 是 present、missing、unreadable 還是 unsupported。
  await localTtsRead;
  await azureTtsRead;
  await usageRead;
  if (unreadable) {
    // setUnreadable 已推進 revision，所以開場那份平行 snapshot 不得再合併。重新
    // 問一次 authoritative native state，只借它獨立的 credential／consent 四態；
    // 這一輪 settings_read 已經失敗，config projection 仍維持 fail-closed。
    const azureSnapshot = await refreshAzureTts();
    if (azureSnapshot !== null) {
      paintAzureTts({
        generation: azureSnapshot.generation,
        config_readable: false,
        enabled: null,
        region: null,
        voice: null,
        endpoint: null,
        credential: azureSnapshot.credential,
        consented: azureSnapshot.consented,
        consent_at: azureSnapshot.consent_at,
        ready: false,
        config_error: "同一份 config.toml 目前讀不出來。",
      });
    }
  }
  // 熱鍵分開讀：它問的不是設定檔裡寫什麼，是**現在真的搶到了沒**——那個答案
  // 只有已經跑起來的那支程式知道。設定讀失敗也不該讓這一格空著。
  await reloadHotkey();
  return ok;
}

/**
 * 開發用：`settings.html?demo=1`，以及 `?demo=taken`（熱鍵被別的程式佔走）、
 * `?demo=off`（`capture.enabled = false`）、`?demo=nohotkey`（開機讀不出設定檔，
 * 於是熱鍵是內建預設值那一組，不是他設的）。
 *
 * 健康那一格自己有四張臉，**要並排看過**：`1`（橘色，整組規則不生效）、
 * `unknown`（灰，這個資料夾沒有能力報告）、`unproven`（灰，UIA 起得來但瀏覽器
 * 用得還不夠多，問不出來）、`working`（綠，上一場真的讀到過網址）。後面兩張
 * 在這之前一張都畫不出來——`broken` 是空的，這一格就整個藏起來，於是三台不同
 * 的機器共用同一片空白。分不開就等於沒修，所以這四張要一次看完。
 *
 * 和 app.js 的 `?state=` 同一個理由——這台開發機開不起 Tauri 視窗，而這一頁
 * 有一堆版面（八個區塊、警告清單、底下那條）需要真的看過。**它走的是和產品
 * 一樣的 `apply()`、`paintLint()`、`paintBrain()` 與 `paintHotkey()`**，不是另外
 * 畫一份長得像的出來：上一次讓開發開關走自己的路，截出來的圖就騙了我一次。
 *
 * 大腦那一格有四張臉，**要並排看過**：沒填命令、填了但第二張沒勾、兩個都齊
 * 但沒人在錄、兩個都齊而且正在錄。前兩張印成同一句就是這個 repo 犯過四十次
 * 的那個錯。`?demo=brain`（沒勾）、`?demo=brainready`（沒人在錄）、
 * `?demo=brainon`（正在錄）；沒帶這些的 demo 是沒填命令那一張。
 *
 * 熱鍵那一格有兩種畫面，而「搶不到」才是這一格存在的理由，所以它也要被看過。
 */
function demo(variant) {
  // 這一格不屬於 config demo，但不能讓每張 demo 圖都永遠停在「正在讀」。
  paintLoginStartup({ state: "enabled" });
  // 設定檔讀不出來的那一頁（`?demo=broken`）。這是最需要被眼睛看過的一種：
  // 它以前長得跟「你什麼都沒擋、兩道防線都關了」一模一樣。
  if (variant === "broken") {
    setUnreadable(true);
    paintAzureTts({
      generation: 0,
      config_readable: false,
      enabled: null,
      region: null,
      voice: null,
      endpoint: null,
      credential: "present",
      consented: false,
      consent_at: null,
      ready: false,
      config_error: "retention.frames_days 不能是 0",
    });
    paintPersonaAssets({
      phase: "repair-needed",
      disclosure: {
        release_id: "persona-pack-v1",
        host: "assets.example.invalid",
        path: "/ai-sister/persona-pack-v1.zip",
        bytes: 104857600,
        boundary: "只送固定素材包請求；不送角色選擇或任何記錄內容。",
      },
      asset_file_bytes: 31457280,
      portrait_count: 0,
      voice_count: 0,
    });
    say(
      "讀不出設定檔：retention.frames_days 不能是 0。0 在有些工具裡是「不限制」，但在這裡它的意思是「下一次整理就把畫面檔全部刪掉」。",
      true,
    );
    paintHealthUnaskable(true);
    return;
  }
  apply({
    path: "C:\\Users\\ted\\AppData\\Roaming\\ted-h\\AI-Sister\\config\\config.toml",
    excluded_apps: ["keepassxc", "1password", "bitwarden", "authy"],
    excluded_urls: ["*.bank.com.tw*", "https://mail.google.com/*", "*/admin/*"],
    excluded_titles: ["*password*", "*信用卡*"],
    pause_on_screenshare: true,
    redact_clipboard_secrets: true,
    query_log: true,
    remember_told: true,
    frames_days: 30,
    text_days: 365,
    persona_enabled: true,
    persona_id: "chatgpt",
    persona_motion: true,
    persona_tap_lines: true,
  });
  personaVoiceKnown = true;
  personaVoiceEnabled = false;
  paintAzureTts(
    variant === "azure"
      ? {
          generation: 0,
          config_readable: true,
          enabled: true,
          region: "eastasia",
          voice: "zh-TW-HsiaoChenNeural",
          endpoint: AZURE_ENDPOINTS.eastasia,
          credential: "present",
          consented: true,
          consent_at: 1_756_000_000_000,
          ready: true,
          config_error: null,
        }
      : {
          generation: 0,
          config_readable: true,
          enabled: false,
          region: null,
          voice: "zh-TW-HsiaoChenNeural",
          endpoint: null,
          credential: "missing",
          consented: false,
          consent_at: null,
          ready: false,
          config_error: null,
        },
  );
  paintPersonaAssets({
    phase: "available",
    disclosure: {
      release_id: "persona-pack-v1",
      host: "assets.example.invalid",
      path: "/ai-sister/persona-pack-v1.zip",
      bytes: 104857600,
      boundary: "只送固定素材包請求；不送角色選擇或任何記錄內容。",
    },
    asset_file_bytes: 0,
    portrait_count: 0,
    voice_count: 0,
  });
  // 第二條規則故意是壞的，這樣才看得到警告那一格長什麼樣。理由字串抄自
  // `suspicious_url_rules` 真正回傳的那一句。
  paintLint([
    [
      "https://mail.google.com/*",
      "規則比對的是網址本身，開頭帶 https:// 的話多數瀏覽器讀回來的字串對不上；去掉通訊協定寫成 mail.google.com/* 才會命中",
    ],
  ]);
  // 這一格是這一頁上最嚴重的一句話（整組排除規則不生效），所以 demo 版面
  // 一定要看得到它——版面沒被眼睛看過的警告，等於還沒寫。`?demo=unknown` 是
  // 另外那一半：一台還沒錄過的機器。那句話要**看起來明顯比較不吵**，不然
  // 「還不知道」會被當成「有問題」，而那一頁上真正的警告就貶值了。
  // `?demo=unproven`、`?demo=working` 和 `?demo=capability-unknown` 是這一格
  // 的其他幾張臉，而它們在這之前
  // **同一張都畫不出來**：`broken` 是空的，這一格就整個藏起來。三台不同的機器
  // 一片相同的空白，其中一台把使用者的網銀錄了一整天。
  //
  // 這兩張要並排看過一次才算數：`unproven` 必須明顯比 `working` 不確定，而
  // 兩張都必須和上面那則真警告（橘色）分得開。三個都用灰的話，等於沒修。
  const verdicts = {
    unproven: { kind: "unproven", ticks: 6, need: 20 },
    working: { kind: "working", reads: 412 },
    "capability-unknown": { kind: "unknown" },
  };
  paintHealth(
    variant === "unknown"
      ? {
          broken: [],
          at: null,
          capture_off: false,
          input_hook: "unknown",
          url_rules: { kind: "unknown" },
        }
      : verdicts[variant]
        ? {
            broken: [],
            at: Date.now() - 40 * 60 * 1000,
            capture_off: false,
            input_hook: variant === "capability-unknown" ? "unknown" : "available",
            url_rules: verdicts[variant],
          }
        : {
            broken: [
              {
                about: "url_rules",
                message:
                  "沒有 UIA 網址擷取：3 條 excluded_urls 規則（網銀、登入頁）目前不會生效，瀏覽器畫面只靠視窗標題規則過濾",
              },
              // 這一則故意混在同一份回答裡：它**不可以**出現在網址輸入框底下。
              // 那個位置以前讓一句和網址無關的話，看起來像在指著他剛打的三行。
              {
                about: "input_hook",
                message: "輸入 hook 裝不上：節奏訊號這個 session 會是空的",
              },
            ],
            at: Date.now() - 3 * 3600 * 1000,
            // 總開關那一句要被眼睛看過：它是這一頁上唯一一句「這一整頁都不算數」。
            capture_off: variant === "off",
            input_hook: "unavailable",
            url_rules: { kind: "broken" },
          },
    true,
  );
  paintHotkey(
    variant === "taken"
      ? {
          wanted: "Ctrl+Alt+KeyP",
          registered: false,
          reason: "RegisterEventHotKey failed",
          config_unreadable: null,
        }
      : variant === "nohotkey"
        ? {
            // 開機讀不出設定檔 → 用的是內建預設值那一組，而他設的是別的。
            wanted: "Ctrl+Alt+KeyP",
            registered: true,
            reason: null,
            config_unreadable:
              "retention.frames_days 不能是 0：0 的意思是「下一次整理就把畫面檔全部刪掉」",
          }
        : {
            wanted: "Ctrl+Alt+KeyP",
            registered: true,
            reason: null,
            config_unreadable: null,
          },
  );
  const selected = ["brain", "brainready", "brainon"].includes(variant)
    ? "claude"
    : null;
  setBrainCliView({
    selected,
    custom_configured: false,
    busy: false,
    providers: [
      {
        id: "claude",
        label: "Claude Code",
        installed: true,
        version: "2.1.266",
        selected: selected === "claude",
      },
      {
        id: "codex",
        label: "Codex CLI",
        installed: true,
        version: "codex-cli 0.153.2",
        selected: false,
      },
      {
        id: "gemini",
        label: "Gemini CLI",
        installed: false,
        version: null,
        selected: false,
      },
      {
        id: "grok",
        label: "Grok CLI",
        installed: true,
        version: "grok 1.0.13",
        selected: false,
      },
    ],
  });
  brainCliMessage = null;
  brainCliMessageBad = false;
  cloudOk = variant === "brainready" || variant === "brainon";
  watchingNow = variant === "brainon" ? "recording" : "none";
  paintBrain();
  say("這是 demo 版面，沒有讀任何真的設定。");
}

/**
 * 天數欄位。空的、負的、寫成「三十」的，都不可以變成 0——
 * 因為 0 的意思是**立刻刪**，而一個手滑清空的欄位不該把使用者一年的
 * 文字紀錄按下去。看不懂就退回目前的值，並且說出來。
 *
 * 這段註解本來就是這樣寫的，但守衛寫成 `n < 0`——也就是說 0 一路通過，
 * 存進設定檔，然後在下一次開始錄的時候把全部東西清掉。真正擋住的那一道
 * 在 `RetentionConfig::check`（存和讀都會過），這裡只是把話講在他還看得到
 * 那個輸入框的時候。
 */
function days(input, label) {
  const n = Number.parseInt(input.value, 10);
  if (!Number.isInteger(n) || n < 1) {
    throw new Error(
      `${label}的天數要是 1 以上的數字：「${input.value}」。` +
        `0 在這裡不是「不限制」，是「下一次整理就全部刪掉」——想留久一點請寫大一點（36500 大約是 100 年）。`,
    );
  }
  return n;
}

async function save() {
  if (invoke === null) return;
  el.save.disabled = true;
  try {
    const outcome = await invoke("settings_write", {
      settings: {
        excluded_apps: toLines(el.apps.value),
        excluded_urls: toLines(el.urls.value),
        excluded_titles: toLines(el.titles.value),
        pause_on_screenshare: el.screenshare.checked,
        redact_clipboard_secrets: el.redact.checked,
        query_log: el.querylog.checked,
        remember_told: el.rememberTold.checked,
        frames_days: days(el.framesDays, "畫面"),
        text_days: days(el.textDays, "文字"),
        persona_enabled: el.personaEnabled?.checked === true,
        persona_id: el.personaId?.value ?? "chatgpt",
        persona_consent_read_aloud: el.personaConsentReadAloud?.checked === true,
        persona_motion: el.personaMotion?.checked === true,
        persona_tap_lines: el.personaTapLines?.checked === true,
        // `path` 不送。要寫到哪個檔案由 Rust 那邊算，不是這一頁說了算。
      },
    });
    // 「存好了」還不夠。使用者要知道的是「她現在照這份跑了沒」——而那句話
    // 以前寫死是「正在跑的 record 會在 5 秒內換上這一份」，帶著一個沒被檢查
    // 的前提：**真的有一個 record 在跑**。一個剛裝好、還沒按過「開始記錄」的
    // 人，看到的是一句承諾一件不會發生的事的話；而一個以為她在錄、實際上那個
    // 行程幾分鐘前就掛了的人，看到的是一句替那件事背書的話。
    //
    // 三句都是真的，差別只在心跳說什麼——所以去問心跳，不要用猜的。
    //
    // **「正在起來」那一句是第三種，不是「沒有人在錄」的一種。** 上一版收的是
    // 一個布林（`is_recording`），於是開機那幾分鐘（`Db::open` 在一顆大資料庫
    // 上要跑好幾分鐘）這一頁把他送去按「開始記錄」——而那顆按鈕在那幾分鐘按
    // 下去只會回一句「已經有一個 sister record 在跑了」。他剛改完排除規則，
    // 而這一頁給了他一條走不通的路。
    //
    // 認不得的值走 unreadable：不能把沒量到的事情講成沒有 recorder。
    if (
      outcome?.watching === "recording" ||
      outcome?.watching === "booting" ||
      outcome?.watching === "thinking" ||
      outcome?.watching === "none" ||
      outcome?.watching === "unreadable"
    ) {
      watchingNow = outcome.watching;
    } else {
      watchingNow = "unreadable";
    }
    const watching =
      watchingNow === "recording"
        ? "存好了。正在跑的 record 會在 5 秒內換上這一份。"
        : watchingNow === "booting"
          ? "存好了。有一個 sister record 正在起來（多半在開資料庫）——它一開始錄就會換上這一份，不必再按「開始記錄」。"
          : watchingNow === "thinking"
            ? "存好了。上一場錄製剛停，解釋層還在把最後一段想完——想完之後，下一場才會用這一份。"
            : watchingNow === "unreadable"
              ? "存好了。不過目前讀不懂 recording.beat，不能確認這一份何時會由 recorder 讀到；請按「重新讀取」再查。"
              : "存好了——不過現在沒有人在錄，所以這一份要等你按下「開始記錄」才會生效。";
    // 把題庫關掉只擋**新的**問題。不講的話，「不要記下我問過的問題」讀起來像
    // 「那些問題沒了」——而 `queries` 是這整顆資料庫裡唯一一張存著**他自己打
    // 進去的字**的表（`settings.html` 那一格自己就這樣寫），所以它剛好是最容
    // 易被誤以為「我剛剛清掉了」的一張。
    //
    // 隔壁那一頁早就有一模一樣的句子：撤掉截圖同意書的時候，`onboarding.js`
    // 說「先前已經寫下的不會因為這個動作消失——要清掉請用時間軸的『忘掉這一
    // 段』，或跑 sister prune」。同一種動作、同一種誤解，這一頁少了那一句。
    //
    // **在 `load()` 之前算完**：它會把 `el.querylog.checked` 和 `queryLogWas`
    // 一起換成剛存進去的那一份，那之後這個比較永遠是 false。
    const justTurnedOff = queryLogWas === true && el.querylog.checked === false;
    let persistedMessage = justTurnedOff
      ? `${watching}\n從現在起她不會再記你問過的問題。先前記下的那些不會因為這個動作消失——要清掉請用時間軸的「忘掉這一段」，或等文字保留期到。`
      : watching;
    if (rememberToldWas === true && el.rememberTold.checked === false) {
      persistedMessage += "\n從現在起她不會再記你告訴她的話。先前記下的那些不會因為這個動作消失——要清掉請用時間軸的「忘掉這一段」，或等文字保留期到。";
    }
    const personaEventMissed = outcome?.persona_event_emitted === false;
    const message = personaEventMissed
      ? `${persistedMessage}\n角色設定已存進檔案，但即時更新事件沒能送出；重新啟動 AI-Sister desktop 後會讀到。`
      : persistedMessage;
    // 存進去的是剪過空白、丟過空行的版本，畫面要跟著變成那個樣子，
    // 不然他看到的和檔案裡的是兩份東西。
    //
    // **先讀回來，再講話。** 反過來的話這句話活不過幾毫秒——`load()` 成功的
    // 路徑上有一行 `say("")`，而那一行是對的（見它的註解）。這一頁從出生到
    // alpha.37 為止，每一句「存好了」都是這樣被自己抹掉的：存壞了會說話，
    // 存好了什麼都不說，而對按下按鈕的人來說沉默就是「按了沒反應」。
    //
    // 讀不回來就**不要**蓋掉 `load()` 剛印上去的那則錯誤。寫進去了、再讀出來
    // 卻讀不出來，多半是我們剛剛寫壞了那個檔——那件事比「存好了」急，而且
    // 「存好了」在那個當下已經不是一句完整的真話。
    if (await load()) {
      say(message, personaEventMissed);
    }
  } catch (err) {
    say(String(err?.message ?? err), true);
  } finally {
    // **只有在這張表還算數的時候才把按鈕點回來。** 中間那個 `load()` 可能走
    // 進 `setUnreadable(true)`，而那件事會清空三個排除框並灰掉整張表。這一行
    // 無條件寫 `false` 的時候，畫面會變成「規則全空、儲存鍵亮著」——他再按
    // 一次，`[]` 就寫進 excluded_apps / urls / titles，九條 app、十六條網址
    // 靜靜消失。`days()` 攔不住：那兩個天數欄位沒被清掉，照樣是合法的數字。
    //
    // 兩行各自都對：按鈕存完要能再按，讀不回來要把表關掉。湊起來，這一頁的
    // 錯誤處理會刪掉他的隱私規則。
    //
    // 出路是那顆「重新讀取」——它不在停用名單裡，讀成功就會 `setUnreadable(false)`。
    if (!unreadable) el.save.disabled = false;
  }
}

renderPersonaPicker();
// 真 DOM 的 hidden select 會取第一個 option；測試 DOM 與損壞 markup 不一定會。
// 這只決定 settings_read 回來前的本機預覽，savedPersonaId 仍是 null，所以畫面不會
// 把 ChatGPT 冒充成已存設定。
if (
  PERSONA_CATALOG.length === 17 &&
  (typeof el.personaId?.value !== "string" || el.personaId.value === "")
) {
  el.personaId.value = PERSONA_CATALOG[0].id;
}
paintPersonaSettings();

el.save?.addEventListener("click", () => void save());
el.reload?.addEventListener("click", () => void load());
el.loginStartup?.addEventListener("change", (event) => void setLoginStartup(event));
el.platformScreenOpen?.addEventListener("click", (event) =>
  void openPlatformAccess("screen-recording", event),
);
el.platformAxOpen?.addEventListener("click", (event) =>
  void openPlatformAccess("accessibility", event),
);
globalThis.addEventListener("focus", () => void refreshPlatformAccess());
for (const providerId of BRAIN_PROVIDER_IDS) {
  el.brainProviders[providerId].action?.addEventListener("click", (event) =>
    void runBrainCli(event, providerId),
  );
}
el.brainTest?.addEventListener("click", (event) => void runBrainCli(event));
el.brainCancel?.addEventListener("click", (event) => void cancelBrainCli(event));
el.personaEnabled?.addEventListener("change", paintPersonaSettings);
el.personaId?.addEventListener("change", paintPersonaSettings);
el.personaDownload?.addEventListener("click", (event) => void installPersonaAssets(event));
el.personaRepair?.addEventListener("click", (event) => void installPersonaAssets(event));
el.personaCancel?.addEventListener("click", (event) => void cancelPersonaAssetInstall(event));
el.personaRemove?.addEventListener("click", (event) => void removePersonaAssets(event));
el.personaVoice?.addEventListener("change", (event) => void setPersonaVoice(event));
el.localTtsEnabled?.addEventListener("change", (event) => void setLocalTtsConfig(event));
el.azureEnabled?.addEventListener("change", (event) => void setAzureTtsConfig(event));
el.azureRegion?.addEventListener("change", (event) => void setAzureTtsConfig(event));
el.azureVoice?.addEventListener("change", (event) => void setAzureTtsConfig(event));
el.azureKey?.addEventListener("input", () => paintAzureTts(azureTtsStatus));
el.azureKeySave?.addEventListener("click", (event) => void saveAzureTtsKey(event));
el.azureKeyDelete?.addEventListener("click", (event) => void deleteAzureTtsKey(event));
el.azureConsent?.addEventListener("click", (event) => void openAzureConsent(event));
el.usageLocalEnabled?.addEventListener("change", (event) => void setUsageConfig(event));
el.usagePublicEnabled?.addEventListener("change", (event) => void setUsageConfig(event));
el.usageReaction?.addEventListener("change", (event) => void setUsageConfig(event));
el.usageLocalDir?.addEventListener("change", (event) => void setUsageConfig(event));
el.usageRefresh?.addEventListener("click", (event) => void refreshUsageBoard(event));
globalThis.__TAURI__?.event
  ?.listen?.("usage-status-changed", (event) => {
    // 不叫 `view`：check-combo-is-readable.py 把 settings.js 裡的 `view` 留給熱鍵那一份。
    const arrived = event?.payload ?? null;
    if (arrived?.generation < usageGenerationShown) return;
    // 存檔途中原生端也會送這個事件；這時讀回來的可能比他的選擇舊。重新查詢途中送的
    // 多半是那一趟自己的結果，回答隨後就到。都等回來再決定要不要補讀。
    if (usageSavesUnsettled > 0 || usageQueriesUnsettled > 0) {
      if (Number.isSafeInteger(arrived?.generation) && !usageReadOwed) usageEchoOwed = arrived;
      else usageReadOwed = true;
      return;
    }
    // 卡上已經是這一份：他剛才那一下自己的回聲，比回答晚到。
    if (sameUsageView(arrived, usageStatus) && !usageSaveFailure) return;
    void refreshUsage();
  })
  ?.catch?.(() => {});

// 全停與解除全停（系統匣，或別的行程的 `sister stop-all`）不一定伴著用量事件。卡上講的
// 和全停的狀態對不上才重讀；系統匣每 5 秒送一次同樣的狀態，對得上就不讀。
const MASTER_STOP_PHASES = new Set(["clear", "stopping", "stopped", "uncertain"]);
globalThis.__TAURI__?.event
  ?.listen?.("master-stop-changed", (event) => {
    const phase = event?.payload;
    if (!MASTER_STOP_PHASES.has(phase)) return;
    const wasStopped = usageStopPhase !== null && usageStopPhase !== "clear";
    usageStopPhase = phase;
    // 全停一發出，重新查詢鈕當場停用，不等重讀；解除全停等重讀畫出沒停才恢復。
    paintUsageRefresh();
    if (phase !== "clear" && !usageStatus?.stopped) {
      // 不動存檔途中的控制項，先更新文字。解除時等原生重讀再開放按鈕。
      usageStatus = { ...usageStatus, stopped: true };
      if (el.usageState) {
        el.usageState.classList.remove("ok");
        el.usageState.textContent = (usageSaveFailure ? usageSaveFailure + "\n" : "") +
          "全停中，公開看板不會連線。";
      }
    } else if (phase !== "clear" || (!wasStopped && !usageStatus?.stopped)) {
      return;
    }
    if (usageSavesUnsettled > 0 || usageQueriesUnsettled > 0) {
      usageReadOwed = true;
      return;
    }
    void refreshUsage(usageSaveFailure);
  })
  ?.catch?.(() => {});

// 下載在後端完成、取消、修復或被另一扇視窗刪除時，這一頁重讀本機真相。
// 這個事件只會讀 status；不會自己啟動下載。
globalThis.__TAURI__?.event
  ?.listen?.("persona-assets-changed", () => {
    void Promise.all([refreshPersonaAssets(), refreshPersonaVoice()]);
  })
  ?.catch?.(() => {});

// 設定、金鑰或第四張同意書由另一扇 WebView 改變時只重讀狀態；事件本身不會
// 啟動朗讀，也不會把答案送出去。
globalThis.__TAURI__?.event
  ?.listen?.("local-tts-changed", () => {
    void refreshLocalTts();
  })
  ?.catch?.(() => {});

const azureTtsChangedListener = globalThis.__TAURI__?.event?.listen?.(
  "azure-tts-changed",
  () => {
    void refreshAzureTts();
  },
);
azureTtsChangedListener?.then?.(
  () => {
    // async listener 註冊前若剛好發生 mutation，那個 event 已經丟了；註冊完成
    // 再補讀一次。busy 中會排進 azureTtsRefreshQueued，不會安靜漏掉。
    if (new URLSearchParams(globalThis.location.search).get("demo") === null) {
      void refreshAzureTts();
    }
  },
  () => {},
);

/*
 * ---------- 匯出診斷 ----------
 *
 * 寫檔那件事整條在 native（`diagnose_export`）：讀什麼、印什麼和
 * `sister diagnose` 是同一支，所以命令列和這顆鍵印出來的是同一份東西。
 * 這一頁只負責按下去、把路徑講出來、以及**在他還沒貼之前再提醒一次**線以下
 * 是他自己的東西。
 *
 * 路徑印出來就好，不去開檔案總管：開東西是另一種能力，這顆鍵不需要它。
 */
const diagnoseButton = document.querySelector("[data-diagnose-export]");
const diagnoseSay = document.querySelector("[data-diagnose-say]");

function sayAboutDiagnose(text) {
  if (diagnoseSay === null) return;
  diagnoseSay.textContent = text;
}

diagnoseButton?.addEventListener("click", async () => {
  if (invoke === null) {
    sayAboutDiagnose("這一頁不是在 AI-Sister 裡打開的，寫不出檔案。");
    return;
  }
  diagnoseButton.disabled = true;
  sayAboutDiagnose("正在讀…");
  let text;
  try {
    const path = await invoke("diagnose_export");
    text = `寫好了：${path}　貼之前先看一眼那條線以下的兩節，不想給就整段刪掉。`;
  } catch (error) {
    text = `寫不出來：${error}`;
  }
  try {
    sayAboutDiagnose(text);
  } catch {
    // 檔案已經寫出去的那一臂，重畫失敗不改口成寫不出來。
    // 畫面會停在重畫寫到一半的樣子——這裡修不了那件事（painter 是同步的，
    // 再呼叫一次會丟在同一行）。這裡只負責不要說謊。
  } finally {
    diagnoseButton.disabled = false;
  }
});

const variant = new URLSearchParams(globalThis.location.search).get("demo");
if (variant !== null) {
  demo(variant);
} else {
  void load();
}
