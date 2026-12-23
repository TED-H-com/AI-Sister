// Only explicit expansion/refresh probes CLIs. Account snapshots stay in memory.
const panel = document.querySelector('[data-cli-status]');
const rows = document.querySelector('[data-cli-rows]');
const refresh = document.querySelector('[data-cli-refresh]');
const cancel = document.querySelector('[data-cli-cancel]');
const outbound = document.querySelector('[data-cli-outbound]');
const board = document.querySelector('[data-cli-board]');
const invoke = globalThis.__TAURI__?.core?.invoke ?? null;
const ids = ['claude', 'codex', 'grok', 'gemini'];
let generation = 0;
let busy = false;
// 畫過的看板裡最新的原生世代。事件和讀取的回覆走不同的路，晚到的舊畫面不畫。
let boardGeneration = -1;
// 系統匣送來的全停狀態。系統匣每 5 秒送一次目前的狀態，所以只看進出全停那一下。
let stopPhase = null;
const isStopPhase = phase => phase === 'stopping' || phase === 'stopped' || phase === 'uncertain';
function bubbleVisible() {
  return document.body.classList.contains('has-hits') ||
    document.body.classList.contains('has-consent-guide');
}
function paintRows(values, fallback = '問不到；請重新查詢') {
  rows.replaceChildren(...ids.map(id => {
    const li = document.createElement('li');
    const value = values?.find(row => row.id === id)?.status;
    const note = id === 'codex' ? '；這支 CLI 不報帳號' :
      id === 'grok' ? '；這支 CLI 沒有提供登入狀態查詢' :
      id === 'gemini' ? '；此處只查安裝狀態' : '';
    li.textContent = `${id}：${typeof value === 'string' && value ? value : fallback}${note}`;
    return li;
  }));
}
function failureReason(error) {
  const reason = typeof error === 'string' ? error : error?.message;
  return reason === '查詢已停止' ? reason : '問不到；請重新查詢';
}
function paintBoard(view) {
  // 全停中送到的運作中看板是全停之前的，不畫。
  if (isStopPhase(stopPhase) && !view?.stopped) return;
  if (Number.isSafeInteger(view?.generation)) {
    if (view.generation < boardGeneration) return;
    boardGeneration = view.generation;
  }
  if (view?.stopped) board.textContent = '公開看板已停止';
  else if (!view?.config_readable) board.textContent = '公開看板問不到；可重新查詢';
  else if (!view.enabled) board.textContent = '公開看板未開啟，可到設定開啟';
  else {
    const labels = {confirmed: '已驗證重置', unverified: '事件未驗證，不當成重置', other: '不是重置的事件', none: '沒有已驗證重置事件'};
    const lines = (view.products ?? []).map(p => `${p.name}：${labels[p.reset] ?? '問不到'}${p.announced_at ? `（${p.announced_at}）` : ''}`);
    const source = view.board_live ? '' : view.last_success_unix_ms != null ? '上次儲存的紀錄：' : '尚未查到公開看板：';
    board.textContent = `${source}${lines.join('；') || '尚無紀錄'}。${view.attribution ?? ''}`;
  }
}
async function readStatus(force = false) {
  if (busy || !panel.open || bubbleVisible()) return;
  if (!invoke) {
    const reason = '這裡查不到；請在桌面程式裡查看';
    paintRows([], reason);
    outbound.textContent = `今天 AI-Sister 的大腦外送：${reason}`;
    board.textContent = `公開看板：${reason}`;
    refresh.disabled = true;
    cancel.hidden = true;
    return;
  }
  const current = ++generation;
  busy = true;
  refresh.disabled = true;
  cancel.hidden = false;
  paintRows([], '查詢中');
  outbound.textContent = '今天 AI-Sister 的大腦外送：查詢中';
  const valid = () => current === generation && panel.open && !bubbleVisible();
  await Promise.allSettled([
    invoke('cli_status_read', { refresh: force }).then(value => {
      if (valid()) paintRows(value);
    }).catch(error => { if (valid()) paintRows([], failureReason(error)); }),
    invoke('cli_status_outbound').then(value => {
      if (valid()) outbound.textContent = Number.isSafeInteger(value) && value >= 0
        ? `今天 AI-Sister 的大腦外送：${value} 趟（所有 CLI 合計）`
        : '今天 AI-Sister 的大腦外送：問不到；請重新查詢';
    }).catch(error => { if (valid()) outbound.textContent = `今天 AI-Sister 的大腦外送：${failureReason(error)}`; }),
    invoke('usage_status_read').then(value => { if (valid()) paintBoard(value); })
      .catch(error => { if (valid()) board.textContent = `公開看板：${failureReason(error)}`; }),
  ]);
  if (current === generation) {
    busy = false;
    refresh.disabled = false;
    cancel.hidden = true;
  }
}
async function stop() {
  const wasBusy = busy;
  ++generation;
  busy = false;
  refresh.disabled = true;
  cancel.hidden = true;
  paintRows([], '查詢已停止');
  outbound.textContent = '今天 AI-Sister 的大腦外送：查詢已停止';
  board.textContent = '公開看板：查詢已停止';
  try { if (wasBusy) await invoke('cli_status_cancel'); }
  finally { refresh.disabled = false; }
}
panel.addEventListener('toggle', () => {
  if (panel.open && !bubbleVisible()) void readStatus();
  else void stop().catch(() => {});
});
refresh.addEventListener('click', event => { if (event.isTrusted) void readStatus(true); });
cancel.addEventListener('click', event => { if (event.isTrusted) void stop().catch(() => {}); });
window.addEventListener('pagehide', () => { void stop().catch(() => {}); });
new MutationObserver(() => {
  if (!bubbleVisible()) return;
  panel.open = false;
  void stop().catch(() => {});
}).observe(document.body, { attributes: true, attributeFilter: ['class'] });
window.__TAURI__?.event?.listen?.('usage-status-changed', event => {
  if (panel.open) paintBoard(event.payload);
});
// 解除全停不會另外送用量事件；面板開著的話只重讀看板這一行，不重新查 CLI。
async function rereadBoard() {
  if (!invoke || !panel.open || bubbleVisible()) return;
  const current = generation;
  const valid = () => current === generation && panel.open && !bubbleVisible();
  try {
    const view = await invoke('usage_status_read');
    if (valid()) paintBoard(view);
  } catch (error) {
    if (valid()) board.textContent = `公開看板：${failureReason(error)}`;
  }
}
window.__TAURI__?.event?.listen?.('master-stop-changed', event => {
  const phase = event?.payload;
  if (phase !== 'clear' && !isStopPhase(phase)) return;
  const was = stopPhase;
  stopPhase = phase;
  // 進入全停：停掉這一頁的查詢。離開全停：重讀看板。其餘是同一個狀態的重送。
  if (isStopPhase(phase) && !isStopPhase(was)) void stop().catch(() => {});
  else if (phase === 'clear' && isStopPhase(was)) void rereadBoard();
});
