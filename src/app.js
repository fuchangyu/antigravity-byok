/* antigravity-byok — 控制台前端 (Tauri v2 / Rust 网关) */
const $ = (id) => document.getElementById(id);
const esc = (v) =>
  String(v ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));

const platform = (() => {
  const p = (navigator.userAgentData?.platform || navigator.platform || '').toLowerCase();
  if (p.includes('mac')) return 'darwin';
  if (p.includes('win')) return 'win32';
  if (p.includes('linux')) return 'linux';
  return '';
})();
document.body.dataset.platform = platform;

const THEMES = ['system', 'light', 'dark'];
const THEME_LABELS = { system: '跟随系统', light: '浅色', dark: '深色' };
const themeMedia = window.matchMedia ? window.matchMedia('(prefers-color-scheme: dark)') : null;
let currentTheme = 'system';
function normalizeTheme(value) {
  return THEMES.includes(value) ? value : 'system';
}
function resolvedTheme(value) {
  const theme = normalizeTheme(value);
  if (theme === 'system') return themeMedia?.matches ? 'dark' : 'light';
  return theme;
}
function syncNativeWindowTheme(value) {
  if (platform !== 'win32') return;
  const invoke = window.__TAURI__?.core?.invoke;
  if (!invoke) return;
  invoke('desktop_set_theme', { theme: resolvedTheme(value) }).catch(() => {});
}
function applyTheme(value) {
  const theme = normalizeTheme(value);
  currentTheme = theme;
  if (theme === 'system') delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
  try {
    localStorage.setItem('byok-theme', theme);
  } catch {}
  syncNativeWindowTheme(theme);
  return theme;
}
function renderThemeControls(value) {
  const theme = applyTheme(value);
  const group = $('set-theme');
  if (group) {
    group.querySelectorAll('button[data-theme]').forEach((btn) => {
      const active = btn.dataset.theme === theme;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-pressed', active ? 'true' : 'false');
    });
  }
  const caption = $('set-theme-caption');
  if (caption) {
    caption.textContent = theme === 'system'
      ? '根据系统外观自动切换深色或浅色。'
      : theme === 'light'
        ? '始终使用浅色外观。'
        : '始终使用深色外观。';
  }
  return theme;
}
(function initTheme() {
  let stored = 'system';
  try {
    stored = localStorage.getItem('byok-theme') || 'system';
  } catch {}
  renderThemeControls(stored);
})();
if (themeMedia?.addEventListener) {
  themeMedia.addEventListener('change', () => {
    if (currentTheme === 'system') syncNativeWindowTheme('system');
  });
}

let status = null;
let models = [];
let calls = [];
let range = '1d';
let view = 'overview';
let host = 'ide';
let editingId = null;
let callsFilter = 'all';
let callsSort = { key: 'createdAt', dir: 'desc' };
let lastFocus = null;
let confirmResolver = null;
let presets = [];
let selectedPreset = 'custom';
let modelGrouping = 'flat';
const testResults = new Map();
const testingIds = new Set();
let batchRun = null;
let modalTestController = null;
let dragState = null;
let orderSaveInFlight = false;
let pendingOrderIds = null;
let editingHasKey = false;
let editingMaskedKey = '';
let desktopSettings = { silentStart: false, closeAction: 'ask', detailMode: false, theme: 'system' };
let autoStartStatus = { supported: false, enabled: false, path: '' };
let callDetail = null;
let hostBusy = null;

/* ---------- API ---------- */
async function api(path, options = {}) {
  const res = await fetch(path, {
    ...options,
    headers: { 'Content-Type': 'application/json', ...(options.headers || {}) },
    ...(options.body !== undefined && typeof options.body !== 'string'
      ? { body: JSON.stringify(options.body) }
      : {}),
  });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) {
    const msg = typeof data.error === 'string' ? data.error : data.error?.message || `请求失败 (HTTP ${res.status})`;
    throw new Error(msg);
  }
  return data;
}

/* ---------- Toast ---------- */
function toast(message, isError = false) {
  const el = $('toast');
  el.textContent = message;
  el.className = `toast${isError ? ' err' : ''}`;
  el.setAttribute('role', isError ? 'alert' : 'status');
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => el.classList.add('hidden'), isError ? 4000 : 2400);
}

/* ---------- Ranges ---------- */
const RANGES = {
  '10m': { ms: 10 * 60e3, buckets: 10, labels: ['-10m', '-5m', '现在'] },
  '1h': { ms: 60 * 60e3, buckets: 12, labels: ['-60m', '-45m', '-30m', '-15m', '现在'] },
  '1d': { ms: 24 * 60 * 60e3, buckets: 24, labels: ['00:00', '06:00', '12:00', '18:00', '现在'] },
  '1w': { ms: 7 * 24 * 60 * 60e3, buckets: 7, labels: ['7天前', '5天前', '3天前', '昨天', '今天'] },
  '1M': { ms: 30 * 24 * 60 * 60e3, buckets: 30, labels: ['30天前', '20天前', '10天前', '今天'] },
};
const RANGE_NAMES = { '10m': '近 10 分钟', '1h': '近 1 小时', '1d': '近 1 天', '1w': '近 1 周', '1M': '近 1 月' };
const fmtNum = new Intl.NumberFormat('zh-CN');

function isOk(c) { return c.status >= 200 && c.status < 300; }
function filteredCalls() {
  const since = Date.now() - RANGES[range].ms;
  return calls.filter((c) => new Date(c.createdAt).getTime() >= since);
}

/* ---------- Overview ---------- */
function renderOverview() {
  const items = filteredCalls();
  const { buckets, labels } = RANGES[range];
  const now = Date.now();
  const start = now - RANGES[range].ms;
  const counts = new Array(buckets).fill(0);
  for (const c of items) {
    const idx = Math.floor(((new Date(c.createdAt).getTime() - start) / RANGES[range].ms) * buckets);
    if (idx >= 0 && idx < buckets) counts[idx]++;
  }
  const max = Math.max(1, ...counts);
  $('bars').innerHTML = counts
    .map((n, i) => {
      const h = n ? Math.max(12, Math.round((n / max) * 100)) : 6;
      return `<div class="bar ${n ? 'on' : ''}" style="height:${h}%" title="${esc(labels[Math.min(labels.length - 1, Math.floor((i / buckets) * labels.length))] || '')} · ${n} 次"></div>`;
    })
    .join('');
  $('bar-labels').innerHTML = labels.map((l) => `<span>${esc(l)}</span>`).join('');
  $('chart-sub').textContent = RANGE_NAMES[range];

  const ok = items.filter(isOk).length;
  const bad = items.length - ok;
  const prompt = items.reduce((s, c) => s + (c.promptTokens || 0), 0);
  const completion = items.reduce((s, c) => s + (c.completionTokens || 0), 0);
  const tokens = prompt + completion;

  $('m-cache').textContent = '0.00%';
  $('m-cache-sub').textContent = items.length ? '上游未返回缓存命中数据' : '尚无缓存数据';
  const gauge = $('gauge-fill');
  gauge.setAttribute('stroke-dasharray', '0 100');
  $('m-calls').textContent = fmtNum.format(items.length);
  $('m-calls-sub').textContent = `成功 ${ok} · 异常 ${bad}`;
  $('m-tokens').textContent = fmtNum.format(tokens);
  $('m-tokens-sub').textContent = `提示词 ${fmtNum.format(prompt)} · 补全 ${fmtNum.format(completion)}`;
  $('m-cost').textContent = '$0.00';
  $('m-cost-sub').textContent = '按已记录 Token 计';

  renderHeatmap();
}

function renderHeatmap() {
  const cols = 52;
  const days = cols * 7;
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const dayKey = (d) => `${d.getFullYear()}-${d.getMonth()}-${d.getDate()}`;
  const byDay = new Map();
  for (const c of calls) {
    const k = dayKey(new Date(c.createdAt));
    byDay.set(k, (byDay.get(k) || 0) + 1);
  }
  const cells = [];
  for (let i = days - 1; i >= 0; i--) {
    const d = new Date(today.getTime() - i * 86400e3);
    const n = byDay.get(dayKey(d)) || 0;
    const level = n >= 3 ? 'l3' : n === 2 ? 'l2' : n === 1 ? 'l1' : '';
    cells.push(`<span class="cell ${level}" title="${d.getMonth() + 1}/${d.getDate()} · ${n} 次调用"></span>`);
  }
  $('heatmap').innerHTML = cells.join('');
  const months = [];
  for (let i = 0; i < 6; i++) {
    const d = new Date(today.getFullYear(), today.getMonth() - 5 + i, 1);
    months.push(`<span>${d.getMonth() + 1}月</span>`);
  }
  $('heat-labels').innerHTML = months.join('');
}

/* ---------- Calls ---------- */
function renderCalls() {
  let items = filteredCalls();
  if (callsFilter === 'ok') items = items.filter(isOk);
  if (callsFilter === 'err') items = items.filter((c) => !isOk(c));
  const { key, dir } = callsSort;
  items = [...items].sort((a, b) => {
    const av = key === 'createdAt' ? new Date(a.createdAt).getTime() : (a[key] ?? -1);
    const bv = key === 'createdAt' ? new Date(b.createdAt).getTime() : (b[key] ?? -1);
    return dir === 'asc' ? av - bv : bv - av;
  });
  items = items.slice(0, 40);
  $('calls-sub').textContent = `${RANGE_NAMES[range]}${callsFilter === 'all' ? '' : callsFilter === 'ok' ? ' · 成功' : ' · 异常'} · ${items.length} 条`;
  const empty = items.length === 0;
  $('calls-empty').classList.toggle('hidden', !empty);
  $('calls-body').innerHTML = items
    .map((c) => {
      const ok = isOk(c);
      return `<tr class="call-row" data-call-id="${c.id}">
        <td>${esc(new Date(c.createdAt).toLocaleString('zh-CN', { hour12: false }))}</td>
        <td title="${esc(c.modelId || '')}">${esc(c.modelName || c.modelId || '-')}</td>
        <td><span class="status-cell ${ok ? 'ok' : 'err'}"><span class="status-dot"></span>${ok ? '成功' : '异常'} <span class="dim">${c.status}</span></span></td>
        <td><span class="mode-chip">${c.stream ? 'SSE' : 'JSON'}</span></td>
        <td>${c.ttftMs != null ? `${fmtNum.format(c.ttftMs)} ms` : '<span class="dim">—</span>'}</td>
        <td>${c.durationMs != null ? `${fmtNum.format(c.durationMs)} ms` : '<span class="dim">—</span>'}</td>
        <td class="${c.error ? 'cell-error' : 'dim'}" title="${esc(c.error || '')}">${esc(c.error || '—')}</td>
        <td><button type="button" class="link-btn" data-call-detail="${c.id}" title="${c.hasDetail ? '查看输入与输出数据' : '查看调用信息'}">查看</button></td>
      </tr>`;
    })
    .join('');
  document.querySelectorAll('th[aria-sort]').forEach((th) => th.removeAttribute('aria-sort'));
  document.querySelectorAll('.th-btn').forEach((b) => {
    if (b.dataset.sort === key) b.closest('th').setAttribute('aria-sort', dir === 'asc' ? 'ascending' : 'descending');
  });
}

function detailText(value) {
  if (value == null) return '';
  if (typeof value === 'string') return value;
  return JSON.stringify(value, null, 2);
}

function renderCallDetail(call) {
  callDetail = call;
  $('call-modal-sub').textContent = `#${call.id} · ${new Date(call.createdAt).toLocaleString('zh-CN', { hour12: false })}`;
  const ok = isOk(call);
  const items = [
    ['模型', esc(call.modelName || call.modelId || '-') + (call.modelId && call.modelName ? `<span class="dim"> · ${esc(call.modelId)}</span>` : '')],
    ['状态', `${call.status} · ${ok ? '成功' : '异常'}`, ok ? 'ok' : 'err'],
    ['模式', call.stream ? 'SSE 流式' : 'JSON 非流式'],
    ['首字延迟', call.ttftMs != null ? `${fmtNum.format(call.ttftMs)} ms` : '—'],
    ['总耗时', call.durationMs != null ? `${fmtNum.format(call.durationMs)} ms` : '—'],
    ['Token', `提示 ${fmtNum.format(call.promptTokens || 0)} · 补全 ${fmtNum.format(call.completionTokens || 0)}`],
  ];
  if (call.error) items.push(['错误', `<span class="call-summary-value err">${esc(call.error)}</span>`]);
  const reqText = detailText(call.requestData);
  const resText = detailText(call.responseData);
  const summaryHtml = items
    .map(([label, value, tone]) => {
      const valueHtml = label === '错误' ? value : `<span class="call-summary-value ${tone || ''}">${value}</span>`;
      return `<div class="call-summary-item"><span class="call-summary-label">${esc(label)}</span>${valueHtml}</div>`;
    })
    .join('');
  const block = (key, title, text, hint) => `<section class="detail-block">
    <div class="detail-block-head">
      <h3 class="detail-block-title">${title}</h3>
      ${text ? `<button type="button" class="btn small subtle" data-copy-detail="${key}">复制</button>` : ''}
    </div>
    ${text ? `<pre class="detail-pre">${esc(text)}</pre>` : `<p class="detail-hint">${hint}</p>`}
  </section>`;
  $('call-detail-body').innerHTML = `
    <div class="call-summary">${summaryHtml}</div>
    ${block('request', '输入数据', reqText, '该记录未保存输入数据。在系统设置开启「详细模式」后发起的调用会记录输入与输出。')}
    ${block('response', '输出数据', resText, '该记录未保存输出数据。在系统设置开启「详细模式」后发起的调用会记录输入与输出。')}
  `;
}

async function openCallDetail(id) {
  try {
    const { call } = await api(`/api/calls/${encodeURIComponent(id)}`);
    renderCallDetail(call);
    $('call-modal').classList.remove('hidden');
    lastFocus = document.activeElement;
    $('call-modal-close').focus();
  } catch (err) {
    toast(err.message, true);
  }
}

function closeCallDetail() {
  $('call-modal').classList.add('hidden');
  callDetail = null;
  if (lastFocus && document.contains(lastFocus)) lastFocus.focus();
}

/* ---------- Hosts ---------- */
function hostMetaRows(h) {
  const rows = [];
  rows.push(['安装状态', h.installed ? '已安装' : '未安装', h.installed ? 'ok' : '']);
  if (h.installPath) rows.push([host === 'cli' ? 'CLI 路径' : '安装路径', h.installPath]);
  if (host === 'ide') {
    rows.push(['IDE 进程', h.installed ? (h.ideRunning ? '运行中' : '已退出') : '未安装', h.ideRunning ? 'ok' : '']);
    rows.push(['Cloud Code 地址', h.cloudCodeUrl || '未设置']);
    rows.push(['接入凭据', h.fakeTokenInjected ? '已配置' : '未配置', h.fakeTokenInjected ? 'ok' : '']);
    rows.push(['IDE 配置', h.settingsPath || '—']);
    rows.push(['IDE 状态库', h.stateDbPath || '—']);
  } else {
    rows.push(['CLOUD_CODE_URL', h.cloudCodeUrl || '未设置']);
    rows.push(['接入凭据', h.fakeTokenInjected ? '已配置' : '未配置', h.fakeTokenInjected ? 'ok' : '']);
    const accessState = !h.installed ? '未安装客户端' : h.ready ? '已就绪' : h.gatewayLinked || h.fakeTokenInjected ? '部分接入' : '未接入';
    rows.push(['接入状态', accessState, h.installed && h.ready ? 'ok' : '']);
    if (host === 'app') {
      rows.push(['应用进程', !h.installed ? '未安装' : h.running ? '运行中' : '已退出']);
    }
    if (host === 'cli') {
      rows.push(['CLI 状态', h.installed ? '已安装' : '未安装', h.installed ? 'ok' : '']);
      if (h.installed && h.cliPath) rows.push(['启动脚本', h.cliPath]);
    }
  }
  return rows;
}

function renderHost() {
  if (!status) return;
  const h = status.hosts[host];
  if (!h) return;
  $('host-mark').textContent = host === 'ide' ? 'I' : host === 'app' ? 'A' : 'C';
  $('host-name').textContent = h.label;
  $('host-pill').textContent = !h.installed ? '未安装' : h.ready ? '已接入' : '未接入';
  $('host-pill').className = `pill ${h.installed && h.ready ? 'ok' : ''}`;
  $('host-url').textContent = h.cloudCodeUrl || '未设置';
  const running = host === 'ide' ? !!h.ideRunning : host === 'app' ? !!h.running : false;
  const showProcessActions = host !== 'cli' && running;
  const busyAction = hostBusy && hostBusy.targetHost === host ? hostBusy.action : '';
  const launchLabel = host === 'cli' ? '生成启动脚本' : '启动应用';
  $('host-launch').textContent =
    busyAction === 'launch' ? (host === 'cli' ? '正在生成…' : '正在启动…') : launchLabel;
  $('host-terminate').textContent = busyAction === 'terminate' ? '正在终止…' : '终止应用';
  $('host-restart').textContent = busyAction === 'restart' ? '正在重启…' : '重启应用';
  $('host-launch').classList.toggle('hidden', showProcessActions);
  $('host-terminate').classList.toggle('hidden', !showProcessActions);
  $('host-restart').classList.toggle('hidden', !showProcessActions);
  const missingTitle = h.installed ? '' : `未检测到已安装的 ${h.label}`;
  $('host-apply').disabled = !h.installed;
  $('host-apply').title = missingTitle;
  for (const id of ['host-launch', 'host-terminate', 'host-restart']) {
    $(id).disabled = !h.installed || !!hostBusy;
    $(id).title = hostBusy ? '正在处理中…' : missingTitle;
    $(id).setAttribute('aria-busy', hostBusy && hostBusy.targetHost === host && hostBusy.action === id.slice(5) ? 'true' : 'false');
  }
  $('host-restore').disabled = !h.gatewayLinked && !h.fakeTokenInjected && !h.ready;
  $('host-meta').innerHTML = hostMetaRows(h)
    .map(([label, value, tone]) => {
      const mono =
        label === 'IDE 配置' || label === 'IDE 状态库' || label === '启动脚本' || label === 'Cloud Code 地址' || label === 'CLOUD_CODE_URL';
      const display = tone
        ? `<span class="pill ${tone}">${esc(value)}</span>`
        : `<code class="row-value ${mono ? 'mono' : ''}">${esc(value)}</code>`;
      return `<div class="group-row">
        <span class="row-label">${esc(label)}</span>
        ${display}
      </div>`;
    })
    .join('');
}

/* ---------- System ---------- */
function formatBytes(bytes) {
  const n = Number(bytes);
  if (!Number.isFinite(n) || n <= 0) return '';
  if (n < 1024) return `${Math.round(n)} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(n < 10 * 1024 ? 1 : 0)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

function renderSystem() {
  if (!status) return;
  const ide = status.hosts?.ide || {};
  const setPath = (id, value) => {
    const el = $(id);
    if (!el) return;
    el.textContent = value;
    el.title = value && value !== '—' ? value : '';
  };
  const dataDir =
    status.dataDir ||
    (ide.settingsPath || '').replace(/[\\/]User[\\/]settings\.json$/, '') ||
    '~/.antigravity-byok';
  const dbPath = status.dbPath || `${dataDir}/byok.db`;
  setPath('sys-gateway', status.gateway || '—');
  setPath('sys-data', dataDir);
  setPath('sys-db-path', dbPath);
  setPath('sys-cert', status.certDir || `${dataDir}/cert`);
  setPath('sys-settings', ide.settingsPath || '—');
  setPath('sys-db', ide.stateDbPath || '—');
  const size = formatBytes(status.dbSizeBytes);
  $('sys-db-size').textContent = size ? `SQLite · ${size}` : 'SQLite';
  const models = Number(status.modelCount) || 0;
  const enabled = Number(status.enabledModelCount) || 0;
  const calls = Number(status.callCount) || 0;
  $('sys-stats').textContent = `${fmtNum.format(models)} 个模型（${fmtNum.format(enabled)} 个已启用） · ${fmtNum.format(calls)} 条调用记录`;
  $('sys-cache-stats').textContent = calls ? `${fmtNum.format(calls)} 条记录` : '暂无记录';
  const clearCacheBtn = $('btn-clear-cache');
  if (clearCacheBtn) {
    clearCacheBtn.disabled = calls === 0;
    clearCacheBtn.title = calls === 0 ? '暂无调用记录' : '清空调用记录并压缩数据库';
  }
  const version = status.version ? `v${status.version}` : '';
  const platformMap = { macos: 'macOS', darwin: 'macOS', windows: 'Windows', win32: 'Windows', linux: 'Linux' };
  const platformLabel = platformMap[status.platform] || status.platform || '';
  $('sys-meta').textContent = [version, platformLabel].filter(Boolean).join(' · ') || '—';

  if (status.desktop && typeof status.desktop === 'object') {
    desktopSettings = { ...desktopSettings, ...status.desktop };
  }
  if (status.autoStart && typeof status.autoStart === 'object') {
    autoStartStatus = { ...autoStartStatus, ...status.autoStart };
  }
  renderThemeControls(desktopSettings.theme);
  const autoStartInput = $('set-auto-start');
  autoStartInput.checked = !!autoStartStatus.enabled;
  autoStartInput.disabled = !autoStartStatus.supported;
  $('set-auto-start-text').textContent = !autoStartStatus.supported
    ? '不支持'
    : autoStartStatus.enabled ? '开启' : '关闭';
  $('set-auto-start-path').textContent = autoStartStatus.supported
    ? autoStartStatus.path ? `启动项：${autoStartStatus.path}` : ''
    : '当前平台暂不支持开机自启';

  const detail = !!desktopSettings.detailMode;
  $('set-detail-mode').checked = detail;
  $('set-detail-mode-text').textContent = detail ? '开启' : '关闭';

  const isWindows = status.platform === 'windows' || status.platform === 'win32';
  $('set-desktop-section').classList.toggle('hidden', !isWindows);
  if (isWindows) {
    const silent = !!desktopSettings.silentStart;
    $('set-silent-start').checked = silent;
    $('set-silent-start-text').textContent = silent ? '开启' : '关闭';
    $('set-close-action').value = desktopSettings.closeAction || 'ask';
  }
}

async function saveDesktopSettings(patch, okMessage) {
  try {
    const saved = await api('/api/desktop/settings', { method: 'PUT', body: patch });
    desktopSettings = { ...desktopSettings, ...saved };
    if (status) status.desktop = desktopSettings;
    renderSystem();
    toast(okMessage);
  } catch (err) {
    renderSystem();
    toast(err.message, true);
  }
}

function configExportFilename() {
  const now = new Date();
  const pad = (n) => String(n).padStart(2, '0');
  const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}`;
  return `antigravity-byok-config-${stamp}.json`;
}

async function exportConfig() {
  const btn = $('btn-export-config');
  btn.disabled = true;
  try {
    const data = await api('/api/config/export');
    const filename = configExportFilename();
    const content = `${JSON.stringify(data, null, 2)}\n`;
    const invoke = window.__TAURI__?.core?.invoke;
    if (invoke) {
      const path = await invoke('desktop_save_export', { filename, content });
      toast(`配置已导出到：${path}`);
    } else {
      const blob = new Blob([content], { type: 'application/json' });
      const url = URL.createObjectURL(blob);
      const link = document.createElement('a');
      link.href = url;
      link.download = filename;
      link.style.display = 'none';
      document.body.appendChild(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      toast('配置已导出');
    }
  } catch (err) {
    toast(err.message, true);
  } finally {
    btn.disabled = false;
  }
}

async function importConfigText(text) {
  let config;
  try {
    config = JSON.parse(text);
  } catch {
    toast('配置文件不是有效的 JSON', true);
    return;
  }
  if (!config || config.format !== 'antigravity-byok-config') {
    toast('配置文件格式无效', true);
    return;
  }
  const count = Array.isArray(config.models) ? config.models.length : 0;
  const mode = $('set-import-mode').value === 'replace' ? 'replace' : 'merge';
  const existing = models.length;
  const desc = mode === 'replace'
    ? `将清空当前 ${existing} 个模型后导入 ${count} 个模型，并覆盖系统设置；调用记录不会被删除。`
    : `将导入 ${count} 个模型并合并到当前配置（模型 ID、服务地址与协议相同的模型会更新），同时应用系统设置；调用记录不会被删除。`;
  const confirmed = await openConfirm({
    title: '导入配置？',
    desc,
    okLabel: '导入',
    danger: mode === 'replace',
  });
  if (!confirmed) return;
  try {
    const res = await api('/api/config/import', { method: 'POST', body: { config, mode } });
    await Promise.all([loadStatus(), loadModels(), loadCalls()]);
    setView(view);
    toast(`已导入 ${fmtNum.format(Number(res.result?.imported) || 0)} 个模型`);
  } catch (err) {
    toast(err.message, true);
  }
}

/* ---------- Models ---------- */
const FORMAT_LABELS = {
  chat: 'OpenAI Chat',
  responses: 'OpenAI Responses',
  messages: 'Anthropic Messages',
  generateContent: 'Gemini generateContent',
};
const RESERVED_EXTRA_KEYS = [
  'model', 'stream', 'messages', 'input', 'tools', 'system', 'instructions',
  'contents', 'systemInstruction', 'prompt_cache_key',
];
const EFFORTS = ['', 'low', 'medium', 'high', 'xhigh', 'max'];

function providerForFormat(format) {
  if (format === 'messages') return 'anthropic';
  if (format === 'generateContent') return 'gemini';
  return 'openai';
}

function truncate(s, n) {
  const t = String(s ?? '').replace(/\s+/g, ' ').trim();
  return t.length > n ? `${t.slice(0, n)}…` : t;
}

function fmtSpeed(v) {
  const n = Number(v);
  return (Number.isFinite(n) && n > 0 ? n : 0).toFixed(1);
}

function modelResultHtml(id) {
  const state = testResults.get(id);
  if (!state) return '';
  if (state.state === 'testing') {
    return '<span class="testing-text"><span class="test-spinner" aria-hidden="true"></span> 正在测试连接…</span>';
  }
  if (state.state === 'cancelled') return '<span class="testing-text">已取消测试</span>';
  if (state.state === 'ok') return `<span class="test-ok">速度：${fmtSpeed(state.tokensPerSecond)} tokens/s</span>`;
  const msg = state.error || '连接失败';
  return `<span class="test-err" title="${esc(msg)}">失败</span>`;
}

function modelGroupKey(m) {
  if (modelGrouping === 'group') return (m.groupName || '').trim() || '未分组';
  if (modelGrouping === 'provider') return m.provider || 'custom';
  if (modelGrouping === 'format') return m.apiFormat || 'chat';
  return '';
}

function modelRowHtml(m, groupKey = '') {
  const glyph = m.apiFormat === 'messages' ? 'M'
    : m.apiFormat === 'generateContent' ? 'G'
      : m.apiFormat === 'responses' ? 'R' : 'O';
  const testing = testingIds.has(m.id);
  const groupTag = m.groupName ? `<span class="tag subtle">${esc(m.groupName)}</span>` : '';
  const thinkingTag = m.supportsThinking ? '<span class="tag subtle">思考</span>' : '';
  const keyTag = m.hasApiKey ? '' : '<span class="tag subtle">无 Key</span>';
  const name = m.displayName || m.modelId;
  return `<div class="list-row model-row ${m.enabled ? '' : 'off'}" data-id="${esc(m.id)}" data-group-key="${esc(groupKey)}">
    <button type="button" class="drag-handle" data-drag-handle aria-label="拖动排序：${esc(name)}" title="拖动排序，或聚焦后按 ↑ / ↓">⠿</button>
    <span class="model-avatar ${esc(m.apiFormat)}" aria-hidden="true">${glyph}</span>
    <div class="model-main">
      <div class="model-name">
        <span>${esc(name)}</span>
        <span class="tag">${esc(m.apiFormat)}</span>
        ${groupTag}${thinkingTag}${keyTag}
        ${m.enabled ? '' : '<span class="pill">已停用</span>'}
      </div>
      <div class="model-meta" title="${esc(m.modelId)} · ${esc(m.baseUrl)}">${esc(m.modelId)} · ${esc(m.baseUrl)}${m.useFullUrl ? ' · 完整 URL' : ''}${m.tooltip ? ` · ${esc(m.tooltip)}` : ''}</div>
      <div class="model-result" data-result-for="${esc(m.id)}" aria-live="polite">${modelResultHtml(m.id)}</div>
    </div>
    <div class="model-actions">
      <button type="button" class="btn small" data-act="test" data-id="${esc(m.id)}" ${testing ? 'disabled' : ''}>${testing ? '测试中…' : '测试'}</button>
      <button type="button" class="btn small" data-act="edit" data-id="${esc(m.id)}">编辑</button>
      <button type="button" class="btn small" data-act="duplicate" data-id="${esc(m.id)}">复制</button>
      <button type="button" class="btn small" data-act="toggle" data-id="${esc(m.id)}">${m.enabled ? '停用' : '启用'}</button>
      <button type="button" class="btn small danger-subtle" data-act="delete" data-id="${esc(m.id)}">删除</button>
    </div>
  </div>`;
}

function renderModels() {
  const count = models.length;
  const enabledCount = models.filter((m) => m.enabled).length;
  $('model-count').textContent = String(count);
  $('models-sub').textContent = `${count} 个模型 · ${enabledCount} 个已启用`;
  $('models-empty').classList.toggle('hidden', count > 0);
  const list = $('model-list');
  list.classList.toggle('hidden', count === 0);
  if (!count) {
    list.innerHTML = '';
    return;
  }
  if (modelGrouping === 'flat') {
    list.innerHTML = models.map((m) => modelRowHtml(m)).join('');
    return;
  }
  const groups = [];
  const byKey = new Map();
  for (const m of models) {
    const key = modelGroupKey(m);
    let group = byKey.get(key);
    if (!group) {
      group = { key, items: [] };
      byKey.set(key, group);
      groups.push(group);
    }
    group.items.push(m);
  }
  list.innerHTML = groups
    .map((g) => {
      const label = modelGrouping === 'format' ? FORMAT_LABELS[g.key] || g.key : g.key;
      return `<div class="model-group-head"><span>${esc(label)}</span><span class="group-count">${g.items.length} 个</span></div>${g.items.map((m) => modelRowHtml(m, g.key)).join('')}`;
    })
    .join('');
}

function findModelRow(id) {
  for (const row of document.querySelectorAll('.model-row')) {
    if (row.dataset.id === id) return row;
  }
  return null;
}

function updateModelTestUi(id) {
  const row = findModelRow(id);
  if (!row) return;
  const resultEl = row.querySelector('[data-result-for]');
  if (resultEl) resultEl.innerHTML = modelResultHtml(id);
  const btn = row.querySelector('button[data-act="test"]');
  if (btn) {
    const testing = testingIds.has(id);
    btn.disabled = testing;
    btn.textContent = testing ? '测试中…' : '测试';
  }
}

async function runModelTest(id, signal) {
  if (testingIds.has(id)) return false;
  testingIds.add(id);
  testResults.set(id, { state: 'testing' });
  updateModelTestUi(id);
  try {
    const { result } = await api(`/api/models/${encodeURIComponent(id)}/test`, { method: 'POST', signal });
    testResults.set(id, { state: 'ok', tokensPerSecond: Number(result?.tokensPerSecond) || 0 });
    return true;
  } catch (err) {
    if (err.name === 'AbortError') {
      testResults.set(id, { state: 'cancelled' });
      return false;
    }
    testResults.set(id, { state: 'err', error: err.message || String(err) });
    return false;
  } finally {
    testingIds.delete(id);
    updateModelTestUi(id);
  }
}

async function runAllTests() {
  if (batchRun || !models.length) return;
  const run = { cancelled: false, controller: new AbortController() };
  batchRun = run;
  $('btn-test-all').classList.add('hidden');
  $('btn-cancel-tests').classList.remove('hidden');
  const ids = models.map((m) => m.id);
  let cursor = 0;
  const worker = async () => {
    while (!run.cancelled) {
      const idx = cursor++;
      if (idx >= ids.length) break;
      await runModelTest(ids[idx], run.controller.signal);
    }
  };
  try {
    await Promise.all(Array.from({ length: Math.min(3, ids.length) }, () => worker()));
  } finally {
    if (batchRun === run) {
      batchRun = null;
      $('btn-test-all').classList.remove('hidden');
      $('btn-cancel-tests').classList.add('hidden');
    }
    if (run.cancelled) {
      for (const id of ids) {
        if (testResults.get(id)?.state === 'testing') {
          testingIds.delete(id);
          testResults.set(id, { state: 'cancelled' });
          updateModelTestUi(id);
        }
      }
      toast('已取消批量测试');
    } else {
      const ok = ids.filter((id) => testResults.get(id)?.state === 'ok').length;
      toast(`测试完成：成功 ${ok} / ${ids.length}`);
    }
  }
}

function cancelAllTests() {
  if (!batchRun) return;
  batchRun.cancelled = true;
  batchRun.controller.abort();
}

function applyModelOrder(ids, focusId = '') {
  const byId = new Map(models.map((m) => [m.id, m]));
  models = ids.map((id) => byId.get(id)).filter(Boolean);
  renderModels();
  renderGroupOptions();
  if (focusId) {
    requestAnimationFrame(() => {
      findModelRow(focusId)?.querySelector('[data-drag-handle]')?.focus({ preventScroll: true });
    });
  }
  saveModelOrder(ids);
}

// Serialize reorder writes so rapid drags/keyboard presses can't land out of
// order on the backend: only the latest pending sequence is sent next.
async function saveModelOrder(ids) {
  if (orderSaveInFlight) {
    pendingOrderIds = ids;
    return;
  }
  orderSaveInFlight = true;
  let nextIds = ids;
  try {
    while (nextIds) {
      pendingOrderIds = null;
      const res = await api('/api/models/reorder', { method: 'POST', body: { ids: nextIds } });
      if (!pendingOrderIds) {
        // Re-rendering replaces the row DOM; keep focus on the same handle so
        // repeated ArrowUp/ArrowDown presses keep working after the save lands.
        const active = document.activeElement;
        const focusedId = active?.closest?.('#model-list .model-row')?.dataset.id;
        const focusWasHandle = !!active?.closest?.('[data-drag-handle]');
        if (Array.isArray(res.models)) models = res.models;
        renderModels();
        if (focusWasHandle && focusedId) {
          findModelRow(focusedId)?.querySelector('[data-drag-handle]')?.focus({ preventScroll: true });
        }
        toast('模型顺序已保存');
        nextIds = null;
      } else {
        nextIds = pendingOrderIds;
      }
    }
  } catch (err) {
    pendingOrderIds = null;
    toast(err.message, true);
    await loadModels();
  } finally {
    orderSaveInFlight = false;
    if (pendingOrderIds) {
      const queued = pendingOrderIds;
      pendingOrderIds = null;
      saveModelOrder(queued);
    }
  }
}

function clearDragOver() {
  document.querySelectorAll('.model-row.drag-over-top, .model-row.drag-over-bottom').forEach((row) => {
    row.classList.remove('drag-over-top', 'drag-over-bottom');
  });
}

function renderGroupOptions() {
  const names = [...new Set(models.map((m) => (m.groupName || '').trim()).filter(Boolean))]
    .sort((a, b) => a.localeCompare(b, 'zh-CN'));
  const dl = $('group-options');
  if (dl) dl.innerHTML = names.map((n) => `<option value="${esc(n)}"></option>`).join('');
}

/* ---------- Status / loaders ---------- */
function renderHostPills() {
  for (const key of ['ide', 'app', 'cli']) {
    const h = status.hosts[key];
    const pill = document.querySelector(`[data-pill="${key}"]`);
    if (!pill) continue;
    pill.textContent = !h.installed ? '未安装' : h.ready ? '已接入' : '未接入';
    pill.className = `pill ${h.installed && h.ready ? 'ok' : ''}`;
    pill.title = !h.installed ? '未检测到已安装的客户端' : h.ready ? '已接入' : '未接入';
  }
}

async function loadStatus() {
  status = await api('/api/status');
  if (status.desktop && typeof status.desktop === 'object') {
    desktopSettings = { ...desktopSettings, ...status.desktop };
  }
  renderHostPills();
  renderHost();
  renderSystem();
  $('gateway-url').textContent = status.gateway.replace(/^https?:\/\//, '');
  presets = Array.isArray(status.presets) ? status.presets : [];
  if (selectedPreset !== 'custom' && !presets.some((p) => p.id === selectedPreset)) selectedPreset = 'custom';
  renderPresetOptions();
}

async function loadModels() {
  models = (await api('/api/models')).models || [];
  renderModels();
  renderGroupOptions();
}

async function loadCalls() {
  calls = (await api('/api/calls')).calls || [];
  renderOverview();
  renderCalls();
}

/* ---------- Navigation ---------- */
function setView(next) {
  view = next;
  if (next.startsWith('host:')) host = next.slice(5);
  document.querySelectorAll('#nav .nav-item').forEach((b) => {
    const active = b.dataset.view === next;
    b.classList.toggle('active', active);
    if (active) b.setAttribute('aria-current', 'page');
    else b.removeAttribute('aria-current');
  });
  document.querySelectorAll('.view').forEach((v) => v.classList.remove('active'));
  const name = next.startsWith('host:') ? 'host' : next;
  $(`view-${name}`).classList.add('active');
  const showRange = name === 'overview' || name === 'calls';
  $('range-bar').hidden = !showRange;
  $('range-bar').style.display = showRange ? '' : 'none';

  const titles = {
    overview: ['数据概览', RANGE_NAMES[range]],
    calls: ['调用详细', ''],
    models: ['模型配置', ''],
    system: ['系统设置', ''],
  };
  if (next.startsWith('host:') && status) {
    const h = status.hosts[host];
    $('view-title').textContent = h.label;
    $('view-sub').textContent = !h.installed
      ? '未安装'
      : h.ready
        ? '已接入'
        : h.gatewayLinked || h.fakeTokenInjected
          ? '接入未完成'
          : '未接入';
    renderHost();
  } else {
    const [t, s] = titles[name] || ['', ''];
    $('view-title').textContent = t;
    $('view-sub').textContent = s;
  }
  if (name === 'overview') renderOverview();
  if (name === 'calls') renderCalls();
  if (name === 'models') renderModels();
  if (name === 'system') renderSystem();
}

/* ---------- Confirm dialog ---------- */
function openConfirm({ title, desc, okLabel = '确认', danger = true }) {
  return new Promise((resolve) => {
    confirmResolver = resolve;
    $('confirm-title').textContent = title;
    $('confirm-desc').textContent = desc;
    $('confirm-ok').textContent = okLabel;
    $('confirm-ok').className = `btn ${danger ? 'destructive' : 'primary'}`;
    $('confirm').classList.remove('hidden');
    lastFocus = document.activeElement;
    $('confirm-cancel').focus();
  });
}
function closeConfirm(result) {
  $('confirm').classList.add('hidden');
  if (confirmResolver) {
    const r = confirmResolver;
    confirmResolver = null;
    r(result);
  }
  if (lastFocus && document.contains(lastFocus)) lastFocus.focus();
}

/* ---------- Close window dialog (Windows tray) ---------- */
const tauri = window.__TAURI__;
function openCloseDialog() {
  if (!$('close-dialog').classList.contains('hidden')) return;
  $('close-remember').checked = false;
  $('close-dialog').classList.remove('hidden');
  $('close-tray').focus();
}
function hideCloseDialog() {
  $('close-dialog').classList.add('hidden');
}
async function respondClose(action) {
  if (!tauri?.core?.invoke) {
    hideCloseDialog();
    return;
  }
  const remember = $('close-remember').checked;
  hideCloseDialog();
  try {
    await tauri.core.invoke('desktop_close_action', { action, remember });
    if (remember) {
      desktopSettings = { ...desktopSettings, closeAction: action };
      if (status) status.desktop = desktopSettings;
    }
  } catch (err) {
    toast(err?.message || String(err), true);
  }
}
if (tauri?.event?.listen) {
  tauri.event.listen('close-requested', () => openCloseDialog()).catch(() => {});
}
$('close-cancel').addEventListener('click', hideCloseDialog);
$('close-tray').addEventListener('click', () => respondClose('tray'));
$('close-exit').addEventListener('click', () => respondClose('exit'));
$('close-dialog').addEventListener('mousedown', (e) => {
  if (e.target.classList.contains('mask')) hideCloseDialog();
});

/* ---------- Model sheet ---------- */
function presetById(id) {
  return presets.find((p) => p.id === id) || null;
}

function presetEndpoint(preset, format) {
  if (!preset || !preset.endpoints) return null;
  return preset.endpoints[format] || null;
}

function normalizePresetUrl(value) {
  const raw = String(value || '').trim();
  if (!raw) return '';
  try {
    const url = new URL(raw);
    let path = url.pathname.replace(/\/+$/, '');
    path = path.replace(/\/models\/[^/]+:(?:stream)?generateContent$/i, '');
    path = path.replace(/:?(?:stream)?generateContent$/i, '');
    path = path.replace(/\/(chat\/completions|completions|responses|messages|models)$/i, '');
    path = path.replace(/\/v\d+(?:beta|alpha)?$/i, '');
    path = path.replace(/\/+$/, '');
    return `${url.protocol}//${url.host}${path}`.toLowerCase();
  } catch {
    return raw.replace(/\/+$/, '').replace(/\/v\d+(?:beta|alpha)?$/i, '').toLowerCase();
  }
}

function findPresetForModel(model) {
  if (!model) return null;
  const target = normalizePresetUrl(model.baseUrl);
  if (!target) return null;
  const format = model.apiFormat || 'chat';
  let fallback = null;
  for (const preset of presets) {
    for (const [endpointFormat, endpoint] of Object.entries(preset.endpoints || {})) {
      if (normalizePresetUrl(endpoint?.baseUrl) !== target) continue;
      if (endpointFormat === format) return preset;
      fallback = fallback || preset;
    }
  }
  return fallback;
}

function renderPresetOptions() {
  const sel = $('f-preset');
  if (!sel) return;
  sel.innerHTML =
    presets.map((p) => `<option value="${esc(p.id)}">${esc(p.label)}</option>`).join('') +
    '<option value="custom">自定义</option>';
  sel.value = presetById(selectedPreset) ? selectedPreset : 'custom';
  updatePresetHint();
}

function updatePresetHint() {
  const hint = $('preset-hint');
  if (!hint) return;
  const preset = presetById(selectedPreset);
  hint.textContent = preset
    ? preset.keyHint || ''
    : '自行填写服务商、协议与端点。';
}

function renderPresetModels(selectedModelId = '') {
  const sel = $('f-presetModel');
  const preset = presetById(selectedPreset);
  const list = preset?.models || [];
  $('preset-model-row').classList.toggle('hidden', list.length === 0);
  sel.innerHTML =
    '<option value="">自定义模型</option>' +
    list
      .map((m) => `<option value="${esc(m.modelId)}">${esc(m.displayName)} — ${esc(m.modelId)}</option>`)
      .join('');
  sel.disabled = list.length === 0;
  sel.value = selectedModelId && list.some((m) => m.modelId === selectedModelId) ? selectedModelId : '';
}

function syncSwitches() {
  $('f-customHeaders').disabled = !$('f-customHeadersEnabled').checked;
  $('f-extraBody').disabled = !$('f-extraBodyEnabled').checked;
}

function syncFormatFields() {
  const format = $('f-apiFormat').value;
  const isMessages = format === 'messages';
  $('field-reasoning').classList.toggle('hidden', isMessages);
  $('field-thinking-effort').classList.toggle('hidden', !isMessages);
  $('field-thinking-budget').classList.toggle('hidden', !isMessages);
  syncSwitches();
  $('f-baseUrl').placeholder = $('f-useFullUrl').checked ? 'https://api.example.com/v1/...' : 'https://api.example.com';
}

function isLocalBaseUrl(value) {
  try {
    const host = new URL(value.trim()).hostname.toLowerCase();
    return ['localhost', '127.0.0.1', '::1', '[::1]', '0.0.0.0'].includes(host);
  } catch {
    return false;
  }
}

function updateApiKeyHint() {
  const hint = $('f-apiKey-hint');
  if (editingId && editingHasKey) {
    hint.textContent = '';
  } else if (!$('f-apiKey').value.trim() && isLocalBaseUrl($('f-baseUrl').value)) {
    hint.textContent = '本地服务地址无需填写 API Key。';
  } else {
    hint.textContent = '';
  }
}

function encodeModelIdForUrl(id) {
  return encodeURIComponent(id || '{modelId}');
}

function predictRequestUrl() {
  const format = $('f-apiFormat').value;
  const base = $('f-baseUrl').value.trim().replace(/\/+$/, '');
  const full = $('f-useFullUrl').checked;
  const modelId = $('f-modelId').value.trim() || '{modelId}';
  if (!base) return '';
  if (format === 'generateContent') {
    if (full) return base;
    const match = /^(https?:\/\/[^/?#]+)(\/[^?#]*)?/i.exec(base);
    if (!match) return base;
    const origin = match[1];
    let path = (match[2] || '').replace(/\/+$/, '');
    if (/:generateContent$|:streamGenerateContent$/i.test(path)) {
      return `${origin}${path.replace(/:generateContent$|:streamGenerateContent$/i, ':streamGenerateContent')}?alt=sse`;
    }
    if (/\/models$/i.test(path)) path = `${path}/${encodeModelIdForUrl(modelId)}:streamGenerateContent?alt=sse`;
    else if (/\/v\d+(?:beta|alpha)?$/i.test(path)) path = `${path}/models/${encodeModelIdForUrl(modelId)}:streamGenerateContent?alt=sse`;
    else path = `${path}/v1beta/models/${encodeModelIdForUrl(modelId)}:streamGenerateContent?alt=sse`;
    return origin + path;
  }
  if (full) return base;
  const endpoint = format === 'messages' ? 'messages' : format === 'responses' ? 'responses' : 'chat/completions';
  const stripped = base.replace(/\/(chat\/completions|responses|messages|models)$/i, '');
  const match = /^(https?:\/\/[^/?#]+)(\/[^?#]*)?/i.exec(stripped);
  if (!match) return base;
  const origin = match[1];
  const path = (match[2] || '').replace(/\/+$/, '');
  const last = path.split('/').filter(Boolean).pop() || '';
  return `${origin}${path}${/^v\d+$/i.test(last) ? `/${endpoint}` : `/v1/${endpoint}`}`;
}

function updateUrlPreview() {
  const preview = $('f-url-preview');
  const base = $('f-baseUrl').value.trim();
  if (!base) {
    preview.textContent = '填写服务地址后显示';
    preview.title = '';
    return;
  }
  const url = predictRequestUrl();
  preview.textContent = url;
  preview.title = url;
}

function applyEndpoint(endpoint) {
  if (!endpoint) return false;
  $('f-baseUrl').value = endpoint.baseUrl || '';
  $('f-useFullUrl').checked = !!endpoint.useFullUrl;
  const headers = endpoint.customHeaders && typeof endpoint.customHeaders === 'object' ? endpoint.customHeaders : {};
  $('f-customHeaders').value = JSON.stringify(headers);
  $('f-customHeadersEnabled').checked = Object.keys(headers).length > 0;
  syncSwitches();
  return true;
}

function guessThinking(format, preset, modelId) {
  if (format === 'messages') return true;
  if (preset?.id === 'anthropic') return true;
  return /(reason|think|r1|o[134]|gpt-[5-9]|claude|k[23]|kimi|glm-5|minimax-m[3-9]|deepseek-(v4|flash)|gemini)/i.test(modelId || '');
}

function applyPresetModel(entry, forceName = false) {
  if (!entry) return;
  const oldName = $('f-displayName').value.trim();
  const oldModel = $('f-modelId').value.trim();
  $('f-modelId').value = entry.modelId;
  if (forceName || !oldName || oldName === oldModel) {
    $('f-displayName').value = entry.displayName || entry.modelId;
  }
  if (entry.contextWindow) $('f-contextWindow').value = formatTokenCount(entry.contextWindow);
  if (entry.maxOutputTokens) $('f-maxOutputTokens').value = formatTokenCount(entry.maxOutputTokens);
  updateUrlPreview();
}

function resetDiscovered() {
  const row = $('discovered-row');
  if (row) row.classList.add('hidden');
  const sel = $('f-discovered');
  sel.innerHTML = '<option value="">请先获取模型列表</option>';
  sel.disabled = true;
}

function resetCustomFields() {
  $('f-displayName').value = '';
  $('f-modelId').value = '';
  $('f-baseUrl').value = '';
  $('f-useFullUrl').checked = false;
  $('f-contextWindow').value = '1M';
  $('f-maxOutputTokens').value = '128K';
  $('f-reasoningEffort').value = '';
  $('f-thinkingEffort').value = '';
  $('f-thinkingBudget').value = 0;
  $('f-supportsThinking').checked = false;
  $('f-customHeaders').value = '{}';
  $('f-customHeadersEnabled').checked = true;
  $('f-extraBody').value = '{}';
  $('f-extraBodyEnabled').checked = true;
  $('f-provider').value = providerForFormat($('f-apiFormat').value);
  syncFormatFields();
}

function applyPreset(presetId) {
  const preset = presetById(presetId);
  selectedPreset = presetId;
  renderPresetOptions();
  renderPresetModels();
  clearFieldErrors();
  setFormResult('');
  if (!preset) {
    updatePresetHint();
    syncFormatFields();
    updateUrlPreview();
    updateApiKeyHint();
    return;
  }
  const formats = Object.keys(preset.endpoints || {});
  const current = $('f-apiFormat').value;
  const format = formats.includes(preset.defaultFormat)
    ? preset.defaultFormat
    : formats.includes(current)
      ? current
      : formats[0] || 'chat';
  $('f-apiFormat').value = format;
  $('f-provider').value = providerForFormat(format);
  applyEndpoint(presetEndpoint(preset, format));
  const first = (preset.models || [])[0];
  if (first) {
    applyPresetModel(first, true);
    $('f-presetModel').value = first.modelId;
    $('f-supportsThinking').checked = guessThinking(format, preset, first.modelId);
  }
  renderPresetModels($('f-modelId').value.trim());
  resetDiscovered();
  syncFormatFields();
  updateUrlPreview();
  updateApiKeyHint();
}

function applyDiscoveredModel(id) {
  if (!id) return;
  const oldModel = $('f-modelId').value.trim();
  const oldName = $('f-displayName').value.trim();
  $('f-modelId').value = id;
  const preset = presetById(selectedPreset);
  const entry =
    preset?.models?.find((m) => m.modelId === id) ||
    presets.flatMap((p) => p.models || []).find((m) => m.modelId === id);
  if (entry) {
    if (!oldName || oldName === oldModel) $('f-displayName').value = entry.displayName || id;
    if (entry.contextWindow) $('f-contextWindow').value = formatTokenCount(entry.contextWindow);
    if (entry.maxOutputTokens) $('f-maxOutputTokens').value = formatTokenCount(entry.maxOutputTokens);
    if (preset?.models?.some((m) => m.modelId === id)) $('f-presetModel').value = id;
  } else {
    if (!oldName || oldName === oldModel) $('f-displayName').value = id;
    $('f-presetModel').value = '';
  }
  updateUrlPreview();
}

function handleFormatChange() {
  const format = $('f-apiFormat').value;
  $('f-provider').value = providerForFormat(format);
  const preset = presetById(selectedPreset);
  if (preset) {
    const endpoint = presetEndpoint(preset, format);
    if (endpoint) applyEndpoint(endpoint);
    $('f-supportsThinking').checked = guessThinking(format, preset, $('f-modelId').value.trim());
  }
  resetDiscovered();
  setFormResult('');
  syncFormatFields();
  updateUrlPreview();
  updateApiKeyHint();
}

function openModal(model = null) {
  editingId = model?.id || null;
  if (modalTestController) {
    modalTestController.abort();
    modalTestController = null;
  }
  $('modal-title').textContent = model ? '编辑模型' : '添加模型';
  $('modal-sub').textContent = model ? model.displayName || model.modelId : '';
  $('btn-save-model').textContent = model ? '保存更改' : '添加模型';
  setFormResult('');
  clearFieldErrors();
  resetDiscovered();
  $('btn-discover').disabled = false;
  $('btn-test-form').disabled = false;

  const format = model?.apiFormat || 'chat';
  const presetMatch = findPresetForModel(model);
  selectedPreset = presetMatch ? presetMatch.id : 'custom';
  renderPresetOptions();
  renderPresetModels(model?.modelId || '');

  $('f-displayName').value = model?.displayName || '';
  $('f-modelId').value = model?.modelId || '';
  $('f-apiFormat').value = format;
  const providerOptions = ['openai', 'anthropic', 'gemini', 'custom'];
  $('f-provider').value = providerOptions.includes(model?.provider)
    ? model.provider
    : providerForFormat(format);
  $('f-baseUrl').value = model?.baseUrl || '';
  $('f-useFullUrl').checked = !!model?.useFullUrl;
  $('f-apiKey').value = '';
  editingHasKey = !!model?.hasApiKey;
  editingMaskedKey = model?.apiKey || '••••';
  $('f-apiKey').placeholder = editingHasKey ? `已保存 ${editingMaskedKey}，留空保持不变` : 'sk-...';
  $('f-groupName').value = model?.groupName || '';
  $('f-tooltip').value = model?.tooltip || '';
  $('f-contextWindow').value = formatTokenCount(model?.contextWindow ?? 1048576);
  $('f-maxOutputTokens').value = formatTokenCount(model?.maxOutputTokens ?? 131072);
  $('f-supportsTools').checked = model?.supportsTools ?? true;
  $('f-supportsImages').checked = model?.supportsImages ?? false;
  $('f-supportsThinking').checked = model?.supportsThinking ?? false;
  $('f-enabled').checked = model?.enabled ?? true;
  const reasoningEffort = model?.reasoningEffort || '';
  const thinkingEffort = model?.thinkingEffort || '';
  $('f-reasoningEffort').value = EFFORTS.includes(reasoningEffort) ? reasoningEffort : '';
  $('f-thinkingEffort').value = EFFORTS.includes(thinkingEffort) ? thinkingEffort : '';
  $('f-thinkingBudget').value = model?.thinkingBudgetTokens ?? 0;
  $('f-customHeaders').value = JSON.stringify(model?.customHeaders || {});
  $('f-customHeadersEnabled').checked = model ? (model.customHeadersEnabled ?? true) : true;
  $('f-extraBody').value = JSON.stringify(model?.extraBody || {});
  $('f-extraBodyEnabled').checked = model ? (model.extraBodyEnabled ?? true) : true;
  $('advanced').open = !!model;
  syncFormatFields();
  updateUrlPreview();
  updateApiKeyHint();
  renderGroupOptions();
  $('modal').classList.remove('hidden');
  lastFocus = document.activeElement;
  setTimeout(() => $(model ? 'f-displayName' : 'f-preset').focus(), 30);
}

function closeModal() {
  if (modalTestController) {
    modalTestController.abort();
    modalTestController = null;
  }
  $('modal').classList.add('hidden');
  if (lastFocus && document.contains(lastFocus)) lastFocus.focus();
}

function setFormResult(text, tone = 'ok', html = false) {
  const el = $('form-result');
  if (html) el.innerHTML = text;
  else el.textContent = text;
  el.className = `form-result${tone === 'err' ? ' err' : tone === 'info' ? ' info' : ''}`;
  el.setAttribute('role', tone === 'err' ? 'alert' : 'status');
}

function clearFieldErrors() {
  document.querySelectorAll('#model-form .field-error').forEach((el) => el.remove());
  document.querySelectorAll('#model-form [aria-invalid]').forEach((el) => {
    el.removeAttribute('aria-invalid');
    el.removeAttribute('aria-describedby');
  });
}

function clearFieldErrorFor(el) {
  if (!el || !el.id) return;
  document.querySelectorAll(`#model-form .field-error[data-for="${el.id}"]`).forEach((node) => node.remove());
  if (el.getAttribute('aria-describedby') === `err-${el.id}`) el.removeAttribute('aria-describedby');
  el.removeAttribute('aria-invalid');
}

function markInvalid(id, message) {
  const el = $(id);
  clearFieldErrorFor(el);
  el.setAttribute('aria-invalid', 'true');
  const host = el.closest('.form-control') || el.closest('.form-row') || el.parentElement;
  const err = document.createElement('p');
  err.className = 'field-error';
  err.id = `err-${id}`;
  err.dataset.for = id;
  err.setAttribute('role', 'alert');
  err.textContent = message;
  host.appendChild(err);
  el.setAttribute('aria-describedby', err.id);
  const details = el.closest('details');
  if (details) details.open = true;
  el.focus();
  const target = el.closest('.form-row') || el;
  target.scrollIntoView({ block: 'center' });
  const error = new Error(message);
  error.fieldError = true;
  throw error;
}

function parseTokenCount(raw) {
  const text = String(raw).trim();
  const match = /^(\d+(?:\.\d+)?)\s*([kKmM]?)$/.exec(text);
  if (!match) return null;
  const value = Number(match[1]);
  const unit = match[2].toUpperCase();
  if (!Number.isFinite(value)) return null;
  if (!unit && !Number.isInteger(value)) return null;
  const multiplier = unit === 'M' ? 1048576 : unit === 'K' ? 1024 : 1;
  const tokens = Math.round(value * multiplier);
  return Number.isSafeInteger(tokens) && tokens >= 1 ? tokens : null;
}

function formatTokenCount(tokens) {
  const n = Number(tokens);
  if (!Number.isFinite(n) || n <= 0) return '';
  const inUnit = (unit) => {
    if (n < unit) return '';
    const rounded = Math.round((n / unit) * 1000) / 1000;
    return Math.round(rounded * unit) === n ? `${rounded}${unit === 1048576 ? 'M' : 'K'}` : '';
  };
  return inUnit(1048576) || inUnit(1024) || String(n);
}

function readForm(requireModel = true) {
  clearFieldErrors();
  const baseUrl = $('f-baseUrl').value.trim();
  const modelId = $('f-modelId').value.trim();
  const format = $('f-apiFormat').value;
  if (!baseUrl) markInvalid('f-baseUrl', '请填写服务地址');
  let parsedUrl;
  try {
    parsedUrl = new URL(baseUrl);
  } catch {
    markInvalid('f-baseUrl', '请输入完整的 http:// 或 https:// 地址');
  }
  if (!/^https?:$/i.test(parsedUrl.protocol)) markInvalid('f-baseUrl', '服务地址需以 http:// 或 https:// 开头');
  if (!parsedUrl.hostname) markInvalid('f-baseUrl', '服务地址缺少主机名');
  if (baseUrl.includes('#')) markInvalid('f-baseUrl', '服务地址不能包含 # 片段');
  if (requireModel && !modelId) markInvalid('f-modelId', '请填写模型 ID，或点击「获取模型」');

  const jsonObject = (id, label) => {
    const text = $(id).value.trim();
    if (!text) return {};
    let parsed;
    try {
      parsed = JSON.parse(text);
    } catch {
      markInvalid(id, `${label} 不是有效的 JSON`);
    }
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
      markInvalid(id, `${label} 需为 JSON 对象，例如 {"key": "value"}`);
    }
    return parsed;
  };
  const customHeaders = $('f-customHeadersEnabled').checked
    ? jsonObject('f-customHeaders', '自定义 Headers')
    : {};
  for (const [key, value] of Object.entries(customHeaders)) {
    if (!key.trim()) markInvalid('f-customHeaders', '自定义 Headers 的名称不能为空');
    if (typeof value !== 'string') {
      markInvalid('f-customHeaders', `自定义 Headers 的值必须都是字符串（${key}）`);
    }
  }
  const extraBody = $('f-extraBodyEnabled').checked
    ? jsonObject('f-extraBody', '额外请求参数')
    : {};
  const reservedHit = Object.keys(extraBody).find((key) => RESERVED_EXTRA_KEYS.includes(key));
  if (reservedHit) {
    markInvalid('f-extraBody', `额外请求参数不能覆盖网关管理的字段：${reservedHit}`);
  }

  const intField = (id, label, min) => {
    const raw = $(id).value.trim();
    const value = Number(raw);
    if (!raw || !Number.isInteger(value) || value < min) {
      markInvalid(id, `${label}必须为${min > 0 ? '大于 0' : '不小于 0'}的整数`);
    }
    return value;
  };
  const contextRaw = $('f-contextWindow').value.trim();
  const contextWindow = parseTokenCount(contextRaw);
  if (contextWindow === null) markInvalid('f-contextWindow', '上下文需为数字或带 K / M 的大小（如 256K、1M）');
  const maxOutputRaw = $('f-maxOutputTokens').value.trim();
  const maxOutputTokens = parseTokenCount(maxOutputRaw);
  if (maxOutputTokens === null) markInvalid('f-maxOutputTokens', '最大输出需为数字或带 K / M 的大小（如 8K、128K、1M）');
  const isMessages = format === 'messages';
  let thinkingBudgetTokens = 0;
  if (isMessages) {
    const raw = $('f-thinkingBudget').value.trim();
    thinkingBudgetTokens = raw === '' ? 0 : Number(raw);
    if (!Number.isInteger(thinkingBudgetTokens) || thinkingBudgetTokens < 0) {
      markInvalid('f-thinkingBudget', '思考预算 Token 不能为负数');
    }
  }
  const displayName = $('f-displayName').value.trim() || modelId;
  return {
    id: editingId || undefined,
    displayName,
    modelId,
    apiFormat: format,
    provider: $('f-provider').value,
    baseUrl,
    useFullUrl: $('f-useFullUrl').checked,
    groupName: $('f-groupName').value.trim(),
    tooltip: $('f-tooltip').value.trim(),
    apiKey: $('f-apiKey').value.trim(),
    contextWindow,
    maxOutputTokens,
    supportsTools: $('f-supportsTools').checked,
    supportsImages: $('f-supportsImages').checked,
    supportsThinking: $('f-supportsThinking').checked,
    enabled: $('f-enabled').checked,
    reasoningEffort: isMessages ? '' : $('f-reasoningEffort').value,
    thinkingEffort: isMessages ? $('f-thinkingEffort').value : '',
    thinkingBudgetTokens,
    customHeaders,
    customHeadersEnabled: $('f-customHeadersEnabled').checked,
    extraBody,
    extraBodyEnabled: $('f-extraBodyEnabled').checked,
  };
}

/* ---------- Events ---------- */
$('nav').addEventListener('click', (e) => {
  const btn = e.target.closest('button[data-view]');
  if (btn) setView(btn.dataset.view);
});

$('range-bar').addEventListener('click', (e) => {
  const btn = e.target.closest('button[data-range]');
  if (!btn) return;
  range = btn.dataset.range;
  document.querySelectorAll('#range-bar [data-range]').forEach((b) => {
    const active = b === btn;
    b.classList.toggle('active', active);
    b.setAttribute('aria-pressed', active ? 'true' : 'false');
  });
  renderOverview();
  renderCalls();
  if (view === 'overview' || view === 'calls') {
    $('view-sub').textContent = view === 'overview' ? RANGE_NAMES[range] : '';
  }
});

$('calls-filter').addEventListener('click', (e) => {
  const btn = e.target.closest('button[data-filter]');
  if (!btn) return;
  callsFilter = btn.dataset.filter;
  document.querySelectorAll('#calls-filter button').forEach((b) => {
    const active = b === btn;
    b.classList.toggle('active', active);
    b.setAttribute('aria-pressed', active ? 'true' : 'false');
  });
  renderCalls();
});

document.querySelectorAll('.th-btn').forEach((btn) => {
  btn.addEventListener('click', () => {
    const key = btn.dataset.sort;
    callsSort = callsSort.key === key
      ? { key, dir: callsSort.dir === 'desc' ? 'asc' : 'desc' }
      : { key, dir: key === 'createdAt' ? 'desc' : 'asc' };
    renderCalls();
  });
});

$('btn-refresh').addEventListener('click', async () => {
  const btn = $('btn-refresh');
  btn.disabled = true;
  try {
    await Promise.all([loadStatus(), loadModels(), loadCalls()]);
    setView(view);
    toast('数据已刷新');
  } catch (e) {
    toast(e.message, true);
  } finally {
    btn.disabled = false;
  }
});

/* Host actions */
$('host-apply').addEventListener('click', async (e) => {
  e.target.disabled = true;
  try {
    await api(`/api/hosts/${host}/apply`, { method: 'POST' });
    await loadStatus();
    setView(`host:${host}`);
    const applied = status.hosts[host];
    toast(
      host === 'cli'
        ? `${applied.label} 已接入本地网关`
        : `${applied.label} 已接入，请点击「启动应用」`,
    );
  } catch (err) {
    toast(err.message, true);
  } finally {
    e.target.disabled = false;
  }
});

function refreshHostProcessState() {
  // GUI 客户端启动/退出需要一点时间，稍后自动刷新运行状态。
  for (const delay of [1200, 3200]) {
    setTimeout(() => {
      loadStatus().catch(() => {});
    }, delay);
  }
}

$('host-launch').addEventListener('click', async () => {
  if (hostBusy) return;
  const targetHost = host;
  hostBusy = { targetHost, action: 'launch' };
  renderHost();
  try {
    const res = await api(`/api/hosts/${targetHost}/launch`, { method: 'POST' });
    if (res.cliPath) {
      toast(`启动脚本已生成：${res.cliPath}`);
      await loadStatus();
    } else {
      toast(`已启动 ${status?.hosts[targetHost]?.label || ''}`);
      await loadStatus();
      refreshHostProcessState();
    }
  } catch (err) {
    toast(err.message, true);
  } finally {
    hostBusy = null;
    renderHost();
  }
});

$('host-terminate').addEventListener('click', async () => {
  if (hostBusy) return;
  const targetHost = host;
  const label = status?.hosts[targetHost]?.label || '';
  hostBusy = { targetHost, action: 'terminate' };
  renderHost();
  try {
    await api(`/api/hosts/${targetHost}/terminate`, { method: 'POST' });
    await loadStatus();
    toast(`已终止 ${label}`);
  } catch (err) {
    toast(err.message, true);
  } finally {
    hostBusy = null;
    renderHost();
  }
});

$('host-restart').addEventListener('click', async () => {
  if (hostBusy) return;
  const targetHost = host;
  const label = status?.hosts[targetHost]?.label || '';
  hostBusy = { targetHost, action: 'restart' };
  renderHost();
  try {
    await api(`/api/hosts/${targetHost}/restart`, { method: 'POST' });
    await loadStatus();
    toast(`已重启 ${label}`);
    refreshHostProcessState();
  } catch (err) {
    toast(err.message, true);
  } finally {
    hostBusy = null;
    renderHost();
  }
});

$('host-restore').addEventListener('click', async () => {
  const h = status.hosts[host];
  const confirmed = await openConfirm({
    title: '还原官方配置？',
    desc: `将移除 ${h.label} 中由 antigravity-byok 写入的本地网关地址与接入凭据，恢复为接入前的配置。`,
    okLabel: '还原',
  });
  if (!confirmed) return;
  try {
    await api(`/api/hosts/${host}/restore`, { method: 'POST' });
    await loadStatus();
    setView(`host:${host}`);
    toast(`${h.label} 已还原`);
  } catch (err) {
    toast(err.message, true);
  }
});

/* Appearance, startup, detailed mode and configuration backup */
$('set-theme').addEventListener('click', (e) => {
  const btn = e.target.closest('button[data-theme]');
  if (!btn) return;
  const theme = normalizeTheme(btn.dataset.theme);
  renderThemeControls(theme);
  saveDesktopSettings({ theme }, `主题：${THEME_LABELS[theme]}`);
});
$('set-auto-start').addEventListener('change', async (e) => {
  const enabled = e.target.checked;
  e.target.disabled = true;
  try {
    const saved = await api('/api/desktop/autostart', { method: 'PUT', body: { enabled } });
    autoStartStatus = { ...autoStartStatus, ...saved };
    if (status) status.autoStart = autoStartStatus;
    toast(enabled ? '已开启开机自启' : '已关闭开机自启');
  } catch (err) {
    toast(err.message, true);
  } finally {
    renderSystem();
  }
});
$('set-detail-mode').addEventListener('change', (e) => {
  const checked = e.target.checked;
  saveDesktopSettings(
    { detailMode: checked },
    checked ? '已开启详细模式，后续调用将记录输入与输出' : '已关闭详细模式',
  );
});
$('btn-export-config').addEventListener('click', exportConfig);
$('btn-import-config').addEventListener('click', () => {
  const input = $('import-config-file');
  input.value = '';
  input.click();
});
$('import-config-file').addEventListener('change', async (e) => {
  const file = e.target.files?.[0];
  if (!file) return;
  try {
    const text = await file.text();
    await importConfigText(text);
  } catch (err) {
    toast(err.message || String(err), true);
  } finally {
    e.target.value = '';
  }
});

/* Call detail modal */
$('calls-body').addEventListener('click', (e) => {
  const btn = e.target.closest('[data-call-detail]');
  if (btn) {
    e.stopPropagation();
    openCallDetail(Number(btn.dataset.callDetail));
    return;
  }
  const row = e.target.closest('.call-row[data-call-id]');
  if (row) openCallDetail(Number(row.dataset.callId));
});
$('call-modal-close').addEventListener('click', closeCallDetail);
$('call-modal-done').addEventListener('click', closeCallDetail);
$('call-modal').addEventListener('mousedown', (e) => {
  if (e.target.classList.contains('mask')) closeCallDetail();
});
$('call-detail-body').addEventListener('click', async (e) => {
  const btn = e.target.closest('[data-copy-detail]');
  if (!btn || !callDetail) return;
  const text = btn.dataset.copyDetail === 'request'
    ? detailText(callDetail.requestData)
    : detailText(callDetail.responseData);
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    toast('已复制到剪贴板');
  } catch {
    toast('复制失败，请手动选择文本', true);
  }
});

/* Desktop lifecycle settings (Windows tray / silent start / close button) */
$('set-silent-start').addEventListener('change', (e) => {
  const checked = e.target.checked;
  saveDesktopSettings({ silentStart: checked }, checked ? '已开启静默启动' : '已关闭静默启动');
});
$('set-close-action').addEventListener('change', (e) => {
  const label = e.target.selectedOptions[0]?.textContent || '';
  saveDesktopSettings({ closeAction: e.target.value }, `关闭按钮行为：${label}`);
});

/* System cache */
$('btn-clear-cache').addEventListener('click', async () => {
  const count = Number(status?.callCount) || 0;
  if (!count) {
    toast('当前没有调用记录');
    return;
  }
  const confirmed = await openConfirm({
    title: '清理调用缓存？',
    desc: `将删除 ${fmtNum.format(count)} 条调用记录并压缩数据库，模型与接入配置不受影响。`,
    okLabel: '清理缓存',
  });
  if (!confirmed) return;
  const btn = $('btn-clear-cache');
  const label = btn.textContent;
  btn.disabled = true;
  btn.textContent = '清理中…';
  try {
    const res = await api('/api/cache/clear', { method: 'POST' });
    await Promise.all([loadStatus(), loadCalls()]);
    toast(`已清理 ${fmtNum.format(Number(res.clearedCalls) || 0)} 条记录`);
  } catch (err) {
    toast(err.message, true);
  } finally {
    btn.textContent = label;
    renderSystem();
  }
});

/* System copy */
$('system-settings').addEventListener('click', async (e) => {
  const btn = e.target.closest('button[data-copy-target]');
  if (!btn) return;
  const text = $(btn.dataset.copyTarget)?.textContent || '';
  if (!text || text === '—') return;
  try {
    await navigator.clipboard.writeText(text);
    if (!btn.dataset.label) btn.dataset.label = btn.textContent;
    btn.textContent = '已复制';
    clearTimeout(btn._copyTimer);
    btn._copyTimer = setTimeout(() => {
      btn.textContent = btn.dataset.label || '复制';
    }, 1400);
    toast('已复制到剪贴板');
  } catch {
    toast('复制失败，请手动选择文本', true);
  }
});

/* Models */
$('btn-add-model').addEventListener('click', () => openModal());
$('btn-empty-add').addEventListener('click', () => openModal());
$('btn-test-all').addEventListener('click', runAllTests);
$('btn-cancel-tests').addEventListener('click', cancelAllTests);
$('modal-close').addEventListener('click', closeModal);
$('modal-cancel').addEventListener('click', closeModal);
$('modal').addEventListener('mousedown', (e) => {
  if (e.target.classList.contains('mask')) closeModal();
});

$('f-preset').addEventListener('change', () => {
  const id = $('f-preset').value;
  clearFieldErrors();
  setFormResult('');
  if (id === 'custom') {
    selectedPreset = 'custom';
    renderPresetOptions();
    renderPresetModels();
    resetDiscovered();
    if (!editingId) resetCustomFields();
    updatePresetHint();
    syncFormatFields();
    updateUrlPreview();
    updateApiKeyHint();
    return;
  }
  applyPreset(id);
});

$('f-presetModel').addEventListener('change', () => {
  const preset = presetById(selectedPreset);
  const entry = (preset?.models || []).find((m) => m.modelId === $('f-presetModel').value);
  if (entry) applyPresetModel(entry, true);
});

$('f-apiFormat').addEventListener('change', handleFormatChange);
$('f-baseUrl').addEventListener('input', () => {
  updateUrlPreview();
  updateApiKeyHint();
});
$('f-apiKey').addEventListener('input', updateApiKeyHint);
$('f-modelId').addEventListener('input', () => {
  updateUrlPreview();
  const preset = presetById(selectedPreset);
  const val = $('f-modelId').value.trim();
  $('f-presetModel').value = preset?.models?.some((m) => m.modelId === val) ? val : '';
});
$('f-useFullUrl').addEventListener('change', () => {
  syncFormatFields();
  updateUrlPreview();
});
$('f-customHeadersEnabled').addEventListener('change', syncSwitches);
$('f-extraBodyEnabled').addEventListener('change', syncSwitches);
$('f-discovered').addEventListener('change', (e) => applyDiscoveredModel(e.target.value));
$('model-form').addEventListener('input', (e) => clearFieldErrorFor(e.target));
$('model-form').addEventListener('change', (e) => clearFieldErrorFor(e.target));

$('model-grouping').addEventListener('click', (e) => {
  const btn = e.target.closest('button[data-group]');
  if (!btn) return;
  modelGrouping = btn.dataset.group;
  document.querySelectorAll('#model-grouping button').forEach((b) => {
    const active = b === btn;
    b.classList.toggle('active', active);
    b.setAttribute('aria-pressed', active ? 'true' : 'false');
  });
  renderModels();
});

$('model-form').addEventListener('submit', async (event) => {
  event.preventDefault();
  let input;
  try {
    input = readForm();
  } catch (err) {
    if (!err.fieldError) setFormResult(err.message, 'err');
    return;
  }
  const saveBtn = event.submitter || $('model-form').querySelector('button[type="submit"]');
  if (saveBtn) saveBtn.disabled = true;
  try {
    if (editingId) await api(`/api/models/${encodeURIComponent(editingId)}`, { method: 'PUT', body: input });
    else await api('/api/models', { method: 'POST', body: input });
    closeModal();
    await Promise.all([loadModels(), loadStatus()]);
    setView('models');
    toast('模型已保存');
  } catch (err) {
    setFormResult(err.message, 'err');
  } finally {
    if (saveBtn) saveBtn.disabled = false;
  }
});

$('btn-discover').addEventListener('click', async (e) => {
  let input;
  try {
    input = readForm(false);
  } catch (err) {
    if (!err.fieldError) setFormResult(err.message, 'err');
    return;
  }
  e.target.disabled = true;
  setFormResult('<span class="test-spinner" aria-hidden="true"></span>正在获取模型列表…', 'info', true);
  try {
    const { models: found } = await api('/api/models/discover-url', { method: 'POST', body: input });
    const list = Array.isArray(found) ? found : [];
    if (!list.length) {
      setFormResult('上游没有返回模型', 'info');
    } else {
      const sel = $('f-discovered');
      sel.innerHTML =
        `<option value="">选择模型（共 ${list.length} 个）</option>` +
        list.map((id) => `<option value="${esc(id)}">${esc(id)}</option>`).join('');
      sel.disabled = false;
      $('discovered-row').classList.remove('hidden');
      if (!$('f-modelId').value.trim()) {
        sel.value = list[0];
        applyDiscoveredModel(list[0]);
      }
      setFormResult(`已获取 ${fmtNum.format(list.length)} 个模型`, 'ok');
    }
  } catch (err) {
    setFormResult(err.message, 'err');
  } finally {
    e.target.disabled = false;
  }
});

$('btn-test-form').addEventListener('click', async (e) => {
  let input;
  try {
    input = readForm();
  } catch (err) {
    if (!err.fieldError) setFormResult(err.message, 'err');
    return;
  }
  if (modalTestController) modalTestController.abort();
  modalTestController = new AbortController();
  const signal = modalTestController.signal;
  const isCurrent = () => modalTestController && modalTestController.signal === signal;
  e.target.disabled = true;
  setFormResult('<span class="test-spinner" aria-hidden="true"></span>正在测试连接…', 'info', true);
  try {
    const { result } = await api('/api/models/test-url', { method: 'POST', body: input, signal });
    if (isCurrent()) {
      setFormResult(`<span class="test-ok">速度：${fmtSpeed(result?.tokensPerSecond)} tokens/s</span>`, 'ok', true);
    }
  } catch (err) {
    if (err.name === 'AbortError') return;
    if (isCurrent()) setFormResult('<span class="test-err">失败</span>', 'err', true);
  } finally {
    if (isCurrent()) {
      modalTestController = null;
      e.target.disabled = false;
    }
  }
});

$('model-list').addEventListener('click', async (event) => {
  const btn = event.target.closest('button[data-act]');
  if (!btn) return;
  const { act, id } = btn.dataset;
  const model = models.find((m) => m.id === id);
  if (!model) return;
  try {
    if (act === 'edit') {
      openModal(model);
    } else if (act === 'toggle') {
      btn.disabled = true;
      await api(`/api/models/${encodeURIComponent(id)}`, { method: 'PUT', body: { enabled: !model.enabled } });
      await Promise.all([loadModels(), loadStatus()]);
      toast(model.enabled ? '模型已停用' : '模型已启用');
    } else if (act === 'duplicate') {
      btn.disabled = true;
      try {
        const { model: copy } = await api(`/api/models/${encodeURIComponent(id)}/duplicate`, { method: 'POST' });
        await Promise.all([loadModels(), loadStatus()]);
        toast(`已复制为「${copy.displayName || copy.modelId}」`);
      } finally {
        btn.disabled = false;
      }
    } else if (act === 'delete') {
      const confirmed = await openConfirm({
        title: '删除这个模型？',
        desc: `“${model.displayName || model.modelId}” 将从模型配置列表中移除，使用该模型的请求会失败。此操作无法撤销。`,
        okLabel: '删除',
      });
      if (!confirmed) return;
      await api(`/api/models/${encodeURIComponent(id)}`, { method: 'DELETE' });
      testResults.delete(id);
      await Promise.all([loadModels(), loadStatus()]);
      setView('models');
      toast('模型已删除');
    } else if (act === 'test') {
      const ok = await runModelTest(id);
      const state = testResults.get(id);
      if (ok) {
        toast(`速度：${fmtSpeed(state?.tokensPerSecond)} tokens/s`);
      } else if (state?.state === 'err') {
        toast('失败', true);
      }
    }
  } catch (err) {
    toast(err.message, true);
  }
});

// Reorder within the current visual scope (all models in flat mode, or only
// models of the same rendered group in grouped mode), keeping each model in
// its original global slot so group order doesn't jump around.
function reorderIdsWithinGroup(draggedId, targetId, after) {
  const byId = new Map(models.map((m) => [m.id, m]));
  const dragged = byId.get(draggedId);
  const target = byId.get(targetId);
  if (!dragged || !target) return null;
  const scope = modelGroupKey(dragged);
  if (modelGroupKey(target) !== scope) return null;
  const slots = [];
  const sequence = [];
  models.forEach((m, index) => {
    if (modelGroupKey(m) === scope) {
      slots.push(index);
      sequence.push(m.id);
    }
  });
  const from = sequence.indexOf(draggedId);
  if (from < 0) return null;
  sequence.splice(from, 1);
  let to = sequence.indexOf(targetId);
  if (to < 0) return null;
  if (after) to += 1;
  sequence.splice(to, 0, draggedId);
  const ids = models.map((m) => m.id);
  slots.forEach((slot, index) => { ids[slot] = sequence[index]; });
  return ids.every((id, index) => id === models[index].id) ? null : ids;
}

function dragScopeRows() {
  if (!dragState) return [];
  const list = $('model-list');
  return [...list.querySelectorAll('.model-row')].filter(
    (row) => row !== dragState.row && (row.dataset.groupKey || '') === dragState.scopeKey,
  );
}

function updateDragTarget(clientY) {
  if (!dragState || !dragState.active) return;
  const rows = dragScopeRows();
  let target = null;
  let after = false;
  if (rows.length) {
    const firstRect = rows[0].getBoundingClientRect();
    const lastRect = rows[rows.length - 1].getBoundingClientRect();
    if (clientY >= firstRect.top - 16 && clientY <= lastRect.bottom + 16) {
      for (const row of rows) {
        const rect = row.getBoundingClientRect();
        if (clientY < rect.top + rect.height / 2) {
          target = row;
          after = false;
          break;
        }
        target = row;
        after = true;
      }
    }
  }
  clearDragOver();
  dragState.targetId = target?.dataset.id || null;
  dragState.after = after;
  if (target) target.classList.add(after ? 'drag-over-bottom' : 'drag-over-top');
}

function cleanupDrag() {
  if (dragState?.row) dragState.row.classList.remove('dragging');
  document.body.classList.remove('reordering');
  clearDragOver();
  dragState = null;
}

function finishDrag(e) {
  if (!dragState || e.pointerId !== dragState.pointerId) return;
  const state = dragState;
  try {
    state.handle.releasePointerCapture(e.pointerId);
  } catch {}
  if (e.type === 'pointerup' && state.active) {
    updateDragTarget(e.clientY);
    if (state.targetId && state.targetId !== state.id) {
      const ids = reorderIdsWithinGroup(state.id, state.targetId, state.after);
      if (ids) applyModelOrder(ids, state.id);
    }
  }
  cleanupDrag();
}

$('model-list').addEventListener('pointerdown', (e) => {
  if (dragState || e.button !== 0 || e.isPrimary === false) return;
  const handle = e.target.closest('[data-drag-handle]');
  if (!handle) return;
  const row = handle.closest('.model-row');
  if (!row) return;
  e.preventDefault();
  dragState = {
    id: row.dataset.id,
    row,
    handle,
    scopeKey: row.dataset.groupKey || '',
    pointerId: e.pointerId,
    startX: e.clientX,
    startY: e.clientY,
    active: false,
    targetId: null,
    after: false,
  };
  try {
    handle.setPointerCapture(e.pointerId);
  } catch {}
  handle.focus({ preventScroll: true });
});

function onDragPointerMove(e) {
  if (!dragState || e.pointerId !== dragState.pointerId) return;
  e.preventDefault();
  if (!dragState.active) {
    if (Math.hypot(e.clientX - dragState.startX, e.clientY - dragState.startY) < 4) return;
    dragState.active = true;
    dragState.row.classList.add('dragging');
    document.body.classList.add('reordering');
  }
  const scroller = document.querySelector('.content');
  if (scroller) {
    const rect = scroller.getBoundingClientRect();
    const edge = 56;
    if (e.clientY < rect.top + edge) scroller.scrollTop -= 18;
    else if (e.clientY > rect.bottom - edge) scroller.scrollTop += 18;
  }
  updateDragTarget(e.clientY);
}

document.addEventListener('pointermove', onDragPointerMove, { passive: false });
document.addEventListener('pointerup', finishDrag);
document.addEventListener('pointercancel', finishDrag);

$('model-list').addEventListener('keydown', (e) => {
  const handle = e.target.closest('[data-drag-handle]');
  if (!handle || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
  e.preventDefault();
  if (dragState) return;
  const row = handle.closest('.model-row');
  if (!row) return;
  const scopeKey = row.dataset.groupKey || '';
  const rows = [...$('model-list').querySelectorAll('.model-row')].filter(
    (r) => (r.dataset.groupKey || '') === scopeKey,
  );
  const idx = rows.indexOf(row);
  if (idx < 0) return;
  const target = rows[idx + (e.key === 'ArrowUp' ? -1 : 1)];
  if (!target) return;
  const ids = reorderIdsWithinGroup(row.dataset.id, target.dataset.id, e.key === 'ArrowDown');
  if (ids) applyModelOrder(ids, row.dataset.id);
});

/* Confirm dialog events */
$('confirm-cancel').addEventListener('click', () => closeConfirm(false));
$('confirm-ok').addEventListener('click', () => closeConfirm(true));
$('confirm').addEventListener('mousedown', (e) => {
  if (e.target.classList.contains('mask')) closeConfirm(false);
});

/* Global keyboard: Escape + focus trap */
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && dragState) {
    cleanupDrag();
    return;
  }
  const closeDialogOpen = !$('close-dialog').classList.contains('hidden');
  const confirmOpen = !$('confirm').classList.contains('hidden');
  const modalOpen = !$('modal').classList.contains('hidden');
  const callModalOpen = !$('call-modal').classList.contains('hidden');
  if (e.key === 'Escape') {
    if (closeDialogOpen) { hideCloseDialog(); return; }
    if (confirmOpen) { closeConfirm(false); return; }
    if (callModalOpen) { closeCallDetail(); return; }
    if (modalOpen) { closeModal(); return; }
  }
  if (e.key === 'Tab' && (closeDialogOpen || confirmOpen || modalOpen || callModalOpen)) {
    const root = closeDialogOpen
      ? $('close-dialog').querySelector('.alert')
      : confirmOpen
        ? $('confirm').querySelector('.alert')
        : callModalOpen
          ? $('call-modal').querySelector('.sheet')
          : $('modal').querySelector('.sheet');
    const focusables = [...root.querySelectorAll('button, input, select, textarea, [href], [tabindex]:not([tabindex="-1"])')]
      .filter((el) => !el.disabled && el.offsetParent !== null);
    if (!focusables.length) return;
    const first = focusables[0];
    const last = focusables[focusables.length - 1];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  }
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'r') {
    e.preventDefault();
    $('btn-refresh').click();
  }
});

/* Boot */
Promise.all([loadStatus(), loadModels(), loadCalls()])
  .then(() => setView('overview'))
  .catch((e) => toast(e.message, true));
