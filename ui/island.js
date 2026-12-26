'use strict';

const statusName = {unread:'未读', running:'进行中', read:'已读'};
const paths = {
  launch: 'M14 4h6v6m0-6L9 15m2-10H5a1 1 0 0 0-1 1v13a1 1 0 0 0 1 1h13a1 1 0 0 0 1-1v-6',
  up: 'm5 15 7-7 7 7', arrow: 'm9 6 6 6-6 6',
  back: 'M20 12H4m7-7-7 7 7 7', read: 'm4 13 5 5L20 6',
  gear: 'M10 2h4l.6 2.5 1.2.5 2.2-1.3 2.3 2.3L19 8.2l.5 1.2L22 10v4l-2.5.6-.5 1.2 1.3 2.2-2.3 2.3-2.2-1.3-1.2.5L14 22h-4l-.6-2.5-1.2-.5L6 20.3 3.7 18 5 15.8l-.5-1.2L2 14v-4l2.5-.6L5 8.2 3.7 6 6 3.7 8.2 5l1.2-.5z M15.5 12a3.5 3.5 0 1 1-7 0 3.5 3.5 0 1 1 7 0',
  pull: 'M5 4h14M12 8v12m-6-6 6 6 6-6',
  done: 'M22 12A10 10 0 1 1 2 12a10 10 0 1 1 20 0m-14 0 3 3 5-6'
};
function icon(name) {
  if (name === 'paw') return '<svg class="logo" aria-hidden="true" viewBox="0 0 24 24"><use href="#paw"/></svg>';
  return '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="' + paths[name] + '"/></svg>';
}
function mark(kind) {
  return kind === 'read' ? icon('read') : '<i class="mark ' + kind + '" aria-hidden="true"></i>';
}

const back = `<button class="icon" data-action="back" aria-label="返回">${icon('back')}</button>`;
const collapse = `<button class="icon" data-action="compact" aria-label="收起">${icon('up')}</button>`;
const more = `<button class="more" data-action="more">更多${icon('arrow')}</button>`;
const brand = `<span class="brand">${icon('paw')}<span>Codex<span class="suffix"> 任务</span></span></span>`;
const settings = `<button class="icon" data-action="settings" aria-label="灵动岛设置" title="灵动岛设置">${icon('gear')}</button>`;
const header = (title=brand, tools='') =>
  `<div class="bar">${back}${title}<span class="stretch"></span>${tools}${collapse}</div>`;

const island = document.querySelector('#island');
const content = document.createElement('div');
content.id = 'content';
island.append(content,greeting);
const send = message => window.ipc.postMessage(JSON.stringify(message));
const root = document.documentElement;
const screens = [{view:'compact'}];
const current = () => screens.at(-1);
let board = null;
let byId = new Map();
let pending = null;
let slots = 3;
let lastSize = '';
let opening = null;

// A superellipse joins each straight edge with zero curvature. Integrate
// pixel coverage along 32 subrows, then mirror the exact same corner.
// The 1px strips between the two corners stretch to any panel size.
async function cornerMask(size, scale) {
  const r = Math.round(size * scale);
  const canvas = document.createElement('canvas');
  canvas.width = 2*r + 1;
  canvas.height = r + 1;
  const ctx = canvas.getContext('2d');
  const bitmap = ctx.createImageData(canvas.width,canvas.height);
  const alpha = bitmap.data;
  for (let i=3; i<alpha.length; i+=4) alpha[i] = 255;
  const samples = 32;
  for (let y=0; y<r; y++) {
    const row = new Float64Array(r);
    for (let j=0; j<samples; j++) {
      const t = (y+(j+.5)/samples)/r;
      const edge = r * (1 - (1 - t**2.5)**.4);
      for (let x=0; x<edge; x++) row[x] += Math.min(1, edge-x);
    }
    const start = (y+1)*canvas.width;
    for (let x=0; x<r; x++) {
      const opacity = 255*(1-row[x]/samples);
      alpha[4*(start+x)+3] = alpha[4*(start+2*r-x)+3] = opacity;
    }
  }
  ctx.putImageData(bitmap,0,0);
  const image = new Image();
  image.src = canvas.toDataURL();
  await image.decode();
  const extent = r/scale;
  return `url(${image.src}) 0 ${r} ${r} fill / 0 ${extent}px ${extent}px`;
}

let cornerScale = 0;
async function prepareCorners() {
  const scale = Math.max(1, Math.min(4, window.devicePixelRatio));
  if (cornerScale === scale || !CSS.supports('-webkit-mask-box-image','none')) return;
  cornerScale = scale;
  try {
    // Match the diagonal inset of the original 19px and 24px round corners.
    const [small,big] = await Promise.all([cornerMask(23,scale),cornerMask(29,scale)]);
    if (cornerScale !== scale) return;
    island.style.setProperty('--small-mask',small);
    island.style.setProperty('--big-mask',big);
    island.classList.add('smooth');
  } catch {
    // Standard CSS corners remain usable if image decoding is unavailable.
    if (cornerScale === scale) island.classList.remove('smooth');
  }
}
window.addEventListener('resize',prepareCorners);

// Native input is data only. Session titles can contain markup and quotes.
const escapeText = value => value.replace(/[&<>"']/g, ch => ({
  '&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;'
})[ch]);
const labels = {
  running:'进行中', completed:'已完成', failed:'失败', interrupted:'已中断'
};

function formatTime(task) {
  const end = board.health === 'offline' ? board.lastSync || task.at : Date.now();
  const seconds = Math.max(0, Math.floor((end - task.at) / 1000));
  const two = n => String(n).padStart(2, '0');
  if (task.phase === 'running') {
    const hours = Math.floor(seconds / 3600);
    return (hours ? hours + ':' : '') + two(Math.floor(seconds / 60) % 60) + ':' + two(seconds % 60);
  }
  if (seconds < 60) return '刚刚';
  if (seconds < 3600) return Math.floor(seconds / 60) + ' 分钟前';
  if (seconds < 86400) return Math.floor(seconds / 3600) + ' 小时前';
  if (seconds < 604800) return Math.floor(seconds / 86400) + ' 天前';
  const d = new Date(task.at);
  return `${d.getMonth()+1} 月 ${d.getDate()} 日`;
}

function setBoard(next) {
  board = next;
  byId = new Map(next.tasks.map(t => [t.id, t]));
  pending = null;
}

const lookup = id => byId.get(id);
const thread = id => id.split('/')[0];
const count = kind => board.tasks.filter(t => t.kind === kind).length;
const badge = kind => `<span class="inline">${mark(kind)}${statusName[kind]} ${count(kind)}</span>`;
const time = t => `<time data-clock="${t.id}">${formatTime(t)}</time>`;

function meta(t, detail = false) {
  const done = detail && t.phase !== 'running';
  const warning = ['failed','interrupted'].includes(t.phase);
  const color = done ? (warning ? 'warning' : 'unread') : t.kind;
  const symbol = done ? (warning ? '' : icon('done')) : mark(t.kind);
  return `<span class="meta">
    <span class="inline ${color}">${symbol}${done ? labels[t.phase] : statusName[t.kind]}</span>${time(t)}
  </span>`;
}

function taskButton(t, action, content) {
  const title = escapeText(t.title);
  const outcome = (t.previous ? '历史轮次，' : '') +
    (['failed','interrupted'].includes(t.phase) ? labels[t.phase] + '，' : '');
  const hint = action === 'open' ? '在 Codex 打开' : '查看详情';
  return `<button data-${action}="${t.id}" title="${hint} · ${title}"
    aria-label="${hint}，${statusName[t.kind]}，${outcome}${title}">${content}</button>`;
}

function issueText() {
  if (board.health === 'offline') return '状态暂不可用';
  if (board.health === 'partial') return '部分任务读取失败';
  if (board.saveFailed) return '本地状态未保存';
  return '';
}

function warningBar() {
  if (!issueText()) return '';
  const last = board.lastSync ? ' · 上次同步 ' + new Date(board.lastSync).toLocaleTimeString('zh-CN') : '';
  return `<div class="issue" role="status"><span>${issueText()}${last}</span>
    <button class="chip" data-action="refresh">重试</button></div>`;
}

function quickView(compact) {
  const shown = board.shortlist.slice(0, slots).map(lookup).filter(Boolean);
  const reminders = board.tasks.filter(t => t.previous && t.keptUnread).length;
  const empty = reminders ? `还有 ${reminders} 条历史提醒`
    : board.tasks.length ? '任务已全部查看' : '暂无任务';
  if (compact) {
    // One target across the whole strip. Task actions exist only after expansion.
    const summary = shown.map(t => statusName[t.kind]+'，'+t.title).join('。');
    const label = ['展开任务速览',issueText(),summary || empty].filter(Boolean).join('，');
    const status = issueText() && shown.length ? '<span class="warning">!</span>' : '';
    const previews = shown.map(t =>
      `<span class="slot">${mark(t.kind)}<span class="clip">${escapeText(t.title)}</span></span>`);
    return `<button class="compact" data-action="overview" aria-label="${escapeText(label)}">
      <span class="brand">${icon('paw')}<span>Codex</span>${status}</span>
      ${shown.length ? `<span class="columns">${previews.join('')}</span>`
        : `<span class="empty">${issueText() || empty}</span>`}
    </button>`;
  }
  const items = shown.map(t => {
    const title = taskButton(t, 'open', `<span class="clip">${escapeText(t.title)}</span>`);
    const detail = taskButton(t, 'task', `${meta(t)}<span class="clip muted">${escapeText(t.note)}</span>`);
    return `<div class="slot">${title}${detail}</div>`;
  }).join('');
  const content = shown.length
    ? `<div class="columns cards">${items}</div>`
    : `<div class="empty">${issueText() || empty}</div>`;
  return `<div class="bar">${brand}
    <div class="counts">${badge('unread')}${badge('running')}</div>
    <span class="stretch"></span>${more}${settings}${collapse}
  </div>${warningBar()}${!shown.length && issueText() ? '' : content}`;
}

function listView(filter) {
  const rows = board.tasks.filter(t => filter === 'all' || t.kind === filter);
  const tabs = ['all','unread','running'].map(kind => {
    const label = kind === 'all' ? '全部 ' + board.tasks.length : badge(kind);
    return `<button data-filter="${kind}" aria-pressed="${kind === filter}">${label}</button>`;
  });
  const entries = rows.map(t => {
    const title = taskButton(t, 'open', `${mark(t.kind)}<span class="clip">${t.previous ? '历史 · ' : ''}${escapeText(t.title)}</span>`);
    const detail = taskButton(t, 'task', `<span class="status ${t.kind}">${statusName[t.kind]}</span>
      ${time(t)}${icon('arrow')}`);
    return `<div class="entry ${t.kind}-row">${title}${detail}</div>`;
  });
  const empty = {all:'暂无任务', unread:'没有未读结果', running:'暂无进行中的任务'};
  return `${header(brand,settings)}<div class="filters" role="group" aria-label="状态筛选">${tabs.join('')}</div>
    ${warningBar()}<div class="entries">${entries.join('') || `<div class="empty">${empty[filter]}</div>`}</div>`;
}

function settingsView() {
  const option = (action, symbol, label, hint) =>
    `<button class="option" data-action="${action}" role="switch" aria-label="${label}" aria-describedby="${action}-hint">
      <span class="option-symbol">${icon(symbol)}</span>
      <span>${label}<small id="${action}-hint">${hint}</small></span>
      <span class="switch" aria-hidden="true"></span>
    </button>`;
  return `${header('<span class="brand">灵动岛设置</span>')}
    <div class="option-label">黑猫值班</div>
    <div class="options">
      ${option('toggleTether','pull','显示拉绳小猫','下拉查看速览，上推收起')}
      ${option('toggleGreeting','paw','完成时小猫问候','任务完成后，小猫会悄悄挥爪')}
    </div>
    <div class="save-error" role="status" hidden>本地状态未保存</div>`;
}

function detailView(t) {
  if (!t) return `${header()}<div class="empty">此任务已不在本地列表中</div>`;
  const reason = {
    invalid:'会话编号不可用，已保留本地详情。',
    unavailable:'未找到 Codex，请检查桌面客户端是否已安装。',
    unconfirmed:'已请求打开会话，暂时无法确认跳转。请检查 Codex 侧栏，或展开对应项目后重试。',
    failed:'未能唤起 Codex，请稍后重试。'
  }[current().error];
  const action = t.kind === 'running'
    ? ''
    : `<button class="chip" data-action="toggle">${t.kind === 'read' ? '标为未读' : '标为已读'}</button>`;
  return `${header()}${warningBar()}<div class="detail">
    <h2><button data-open="${t.id}" title="在 Codex 打开">${escapeText(t.title)}</button></h2>
    ${t.kind === 'unread' && !t.keptUnread
      ? `<button class="read-result" data-action="viewed" aria-label="查看结果并标为已读">${meta(t,true)}</button>`
      : meta(t,true)}
    ${t.keptUnread ? `<div class="kept">${t.previous ? '历史轮次 · ' : ''}已手动保留未读</div>` : ''}
    <p>${escapeText(t.note)}</p>
    ${reason ? `<p class="link-error" role="alert">${reason}</p>` : ''}
    <div class="actions"><button class="chip launch" data-open="${t.id}">
      ${icon('launch')}${reason ? '重试打开' : '在 Codex 打开'}</button>${action}</div>
    </div>`;
}

function measure() {
  const rect = island.getBoundingClientRect();
  // A 762px layout can measure 762.00003 at 175% DPI. Widths are integral
  // by design. Round heights outwards only for the native hit region.
  const size = {
    type:'layout', width:island.offsetWidth, height:Math.min(areaHeight,Math.ceil(rect.height)),
    compact:current().view === 'compact',
    tail:tether.hidden ? 0 : REST + (drag || frame ? TRAVEL : 0)
  };
  if (size.tail) {
    tether.style.top = rect.bottom+'px';
    tether.style.left = 'calc(50% + ' + (size.width/2-60) + 'px)';
    maxStretch = Math.min(TRAVEL, Math.max(0, areaHeight - size.height - REST));
    setStretch(stretch);
  }
  const signature = JSON.stringify(size);
  if (signature !== lastSize) {
    lastSize = signature;
    send(size);
  }
}

// Keep rebuilt dots on the document timeline, including after a slow first paint.
function syncBreathing() {
  for (const animation of content.getAnimations({subtree:true})) {
    if (animation.animationName === 'breathe') animation.startTime = 0;
  }
}
matchMedia('(prefers-reduced-motion:reduce)').addEventListener('change',syncBreathing);

function render(focusSelector, animate=false) {
  if (!board) return;
  const screen = current();
  if (screen.view !== 'compact' || board.muteGreeting) endGreeting();
  setHandle();
  island.classList.toggle('animate', animate);
  island.classList.toggle('has-running', board.health !== 'offline' && board.tasks.some(t => t.kind === 'running'));
  island.dataset.view = screen.view;
  island.dataset.issue = Boolean(issueText());
  root.classList.toggle('nap', board.shortlist.length === 0 && !issueText());
  island.style.setProperty('--cols', Math.max(1, Math.min(board.shortlist.length, slots)));
  if (screen.view === 'list') {
    content.innerHTML = listView(screen.filter);
  } else if (screen.view === 'settings') {
    // Keep the switch nodes alive across snapshots for focus and knob motion.
    if (!content.querySelector('.options')) content.innerHTML = settingsView();
    content.querySelector('[data-action=toggleTether]').setAttribute('aria-checked',String(!board.hideTether));
    content.querySelector('[data-action=toggleGreeting]').setAttribute('aria-checked',String(!board.muteGreeting));
    content.querySelector('.save-error').hidden = !board.saveFailed;
  } else if (screen.view === 'detail') {
    content.innerHTML = detailView(lookup(screen.id));
  } else {
    content.innerHTML = quickView(screen.view === 'compact');
  }
  const moreButton = island.querySelector('.more');
  if (moreButton && board.tasks.some(t => t.previous && t.keptUnread)) {
    moreButton.classList.add('reminders');
    moreButton.title = '还有手动保留的历史提醒';
  }
  const scroller = island.querySelector('.entries, .detail');
  if (scroller) scroller.scrollTop = screen.scroll || 0;
  if (focusSelector) {
    const target = island.querySelector(focusSelector) || island.querySelector('[aria-pressed=true],button');
    target?.focus({preventScroll:true});
  }
  measure();
  syncBreathing();
}

function rememberPosition() {
  const scroller = island.querySelector('.entries, .detail');
  if (scroller) current().scroll = scroller.scrollTop;
}

function focusKey() {
  const data = document.activeElement?.dataset;
  for (const key of ['task','open','filter','action']) {
    if (data?.[key]) return `[data-${key}="${data[key]}"]`;
  }
}

function adoptPending() {
  if (!pending) return false;
  setBoard(pending);
  return true;
}

function receive(next, completions=0) {
  if (drag) { pending = next; return; }
  // Don't move a new title under a pointer already targeting another task.
  // A read or resumed chat must update even if the pointer hasn't moved.
  const hovering = island.querySelector('.cards .slot:hover, .entry:hover');
  const incoming = new Map(next.tasks.map(t => [t.id,t]));
  const order = b => current().view === 'list'
    ? b.tasks.filter(t => current().filter === 'all' || t.kind === current().filter).map(t => t.id)
    : b.shortlist.slice(0,slots);
  if (board && hovering && next.health === board.health &&
      next.hideTether === board.hideTether && next.muteGreeting === board.muteGreeting &&
      !board.tasks.some(t => incoming.get(t.id)?.kind !== t.kind ||
        incoming.get(t.id)?.previous !== t.previous) && order(board).join() !== order(next).join()) {
    pending = next;
    greet(completions);
    return;
  }
  rememberPosition();
  const screen = current();
  if (screen.view === 'detail' && (!incoming.has(screen.id) ||
      (!lookup(screen.id)?.previous && incoming.get(screen.id).previous))) {
    // Follow a chat into its next turn. A historical reminder explicitly
    // cleared in More should return to the list instead of opening another turn.
    const replacement = next.tasks.find(t => !t.previous && thread(t.id) === thread(screen.id));
    if (lookup(screen.id)?.previous) screens.pop();
    else if (replacement) {
      screen.id = replacement.id;
      screen.scroll = 0;
      delete screen.error;
    }
  }
  setBoard(next);
  render(document.hasFocus() ? focusKey() : undefined);
  greet(completions);
}

function rootView(view, focus=false) {
  cancelPull();
  adoptPending();
  screens.splice(0, screens.length, {view});
  if (view === 'list') {
    screens[0] = {view:'compact'};
    screens.push({view:'list',filter:'all',focus:'[data-action=overview]'});
  }
  const target = view === 'compact' ? '[data-action=overview]' : '[data-action=more]';
  render(focus ? target : undefined, true);
}

function goBack() {
  adoptPending();
  if (screens.length > 1) {
    const prev = screens.pop();
    render(prev.focus, true);
  } else if (current().view !== 'compact') {
    rootView('compact', true);
  }
}

island.addEventListener('pointerout', event => {
  if (drag || !pending || event.relatedTarget?.closest?.('.slot, .entry')) return;
  rememberPosition();
  adoptPending();
  render(document.hasFocus() ? focusKey() : undefined);
});

function opened(result) {
  if (!opening) return;
  const {id, origin} = opening;
  opening = null;
  island.removeAttribute('aria-busy');
  if (result === 'accepted') {
    rootView('compact');
  } else if (origin === current()) {
    if (origin.view === 'detail') origin.error = result;
    else screens.push({view:'detail', id, error:result, focus:`[data-open="${id}"]`});
    render('.launch', true);
  }
}

island.addEventListener('click', event => {
  const button = event.target.closest('button');
  if (!board) return;
  if (!button) {
    // The greeting briefly extends the compact surface below the button.
    if (current().view === 'compact') rootView('overview', true);
    return;
  }
  const {action,task,open,filter} = button.dataset;
  const screen = current();
  rememberPosition();
  adoptPending();
  if (open) {
    if (opening) return;
    opening = {id:open, origin:screen};
    island.setAttribute('aria-busy','true');
    send({type:'open',id:open});
  } else if (task) {
    const item = lookup(task);
    screens.push({view:'detail', id:task, focus:`[data-task="${task}"]`});
    render('[data-action=back]', true);
    if (item?.kind === 'unread' && !item.keptUnread && island.querySelector('.detail')) {
      send({type:'viewed', id:task});
    }
  } else if (filter) {
    screen.filter = filter;
    screen.scroll = 0;
    render(`[data-filter="${filter}"]`);
  } else if (action === 'settings') {
    screens.push({view:'settings',focus:'[data-action=settings]'});
    render('[data-action=back]', true);
  } else if (action === 'toggleTether' || action === 'toggleGreeting') {
    send({type:action});
  } else if (action === 'more') {
    screens.push({view:'list', filter:'all', focus:'[data-action=more]'});
    render('[data-filter=all]', true);
  } else if (action === 'back') {
    goBack();
  } else if (action === 'toggle') {
    const item = lookup(screen.id);
    if (item) send({type:'mark', id:item.id, read:item.kind === 'unread'});
  } else if (action === 'viewed') {
    send({type:'viewed', id:screen.id});
  } else if (action === 'refresh') {
    send({type:'refresh'});
  } else if (action === 'overview' || action === 'compact') {
    rootView(action, true);
  }
});

function setArea(width,height) {
  prepareCorners();
  // The fixed transparent surface is narrower than many monitors.
  // Column count depends on the monitor's available width.
  slots = width >= 720 ? 3 : width >= 520 ? 2 : 1;
  root.classList.toggle('narrow', width <= 520);
  cancelPull();
  areaHeight = height;
  root.style.setProperty('--space', Math.max(1, width - 20) + 'px');
  rememberPosition();
  render();
}

document.addEventListener('keydown', event => {
  if (event.key === 'Escape') { if (drag) cancelPull(); else goBack(); }
  if (event.key === 'F5') {
    event.preventDefault();
    send({type:'refresh'});
  }
});
document.addEventListener('contextmenu', event => {
  event.preventDefault();
  send({type:'menu'});
});
setInterval(() => {
  if (document.hidden || !board) return;
  for (const clock of island.querySelectorAll('time')) {
    const task = lookup(clock.dataset.clock);
    if (!task) continue;
    const value = formatTime(task);
    if (clock.textContent !== value) clock.textContent = value;
  }
}, 1000);
new ResizeObserver(() => { if (board) measure(); }).observe(island);
window.disland = Object.freeze({receive, setArea, rootView, opened, cancelPull});
send({type:'ready',outline:kittenOutline()});
