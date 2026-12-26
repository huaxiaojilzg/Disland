'use strict';

let copy, product;
const taskTitle = task => task.title || copy.untitled;
const paths = {
  capture:'M3 9V5a2 2 0 0 1 2-2h4m6 0h4a2 2 0 0 1 2 2v4m0 6v4a2 2 0 0 1-2 2h-4M9 21H5a2 2 0 0 1-2-2v-4M8 8h8v8H8z',
  monitor:'M3 5h18v12H3zM8 21h8m-4-4v4',
  clipCopy:'M5 16H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2v1M10 8h10a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H10a2 2 0 0 1-2-2V10a2 2 0 0 1 2-2z',
  save:'M12 3v12m-5-5 5 5 5-5M3 15v4a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-4',
  pin:'M13 3l8 8M14 4 8 9H5l-1 1 10 10 1-1v-3l5-6M9 15l-6 6',
  hide:'M3 3l18 18M9 5q7-2 13 7l-3 4M6 6l-4 6q6 10 14 6M9 10a3 3 0 0 0 5 4',
  pointer:'M4 3l17 8-7 2 4 7-3 2-4-7-5 5z',
  close:'M5 5l14 14M5 19 19 5',
  privacy: 'M5 10h14v11H5z M8 10V7a4 4 0 0 1 8 0v3 M12 14v3',
  signals:'M3 12h4l3-8 4 16 3-8h4',
  volume:'M3 9v6h4l5 4V5L7 9H3Zm13-1a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14',
  muted:'M3 9v6h4l5 4V5L7 9H3Zm13 1 5 5m0-5-5 5',
  microphone:'M9 5a3 3 0 1 1 6 0v6a3 3 0 0 1-6 0zM5 10v1a7 7 0 0 0 14 0v-1M12 18v4m-4 0h8',
  power:'M8 3v5m8-5v5M5 8h14v2a7 7 0 0 1-14 0zM12 17v4',
  battery:'M4 6h14q2 0 2 2v8q0 2-2 2H4q-2 0-2-2V8q0-2 2-2zM22 10v4M6 10v4',
  network:'M2 8a15 15 0 0 1 20 0M5 12a11 11 0 0 1 14 0m-11 4a6 6 0 0 1 8 0m-4 4h.01',
  bluetooth:'m6 6 12 12-6 4V2l6 4L6 18',
  usb:'M12 19V3m0 0-2 3m2-3 2 3m-2 10-6-4V9m6 4 6-4V7m-8 14a2 2 0 1 0 4 0 2 2 0 1 0-4 0M5 9h2m10-3h2v2h-2z',
  bell:'M18 9a6 6 0 1 0-12 0c0 6-3 7-3 8h18c0-1-3-2-3-8M10 20q2 2 4 0',
  stack:'m3 7 9-4 9 4-9 4zM3 12l9 4 9-4M3 17l9 4 9-4',
  eye:'M2 12Q12-3 22 12 12 27 2 12ZM15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
  moon:'M20 14A9 9 0 0 1 10 4a9 9 0 1 0 10 10Z',
  apps:'M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z',
  down:'m5 9 7 7 7-7', refresh:'M20 11a8 8 0 1 0-2 7M20 4v7h-7',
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

const collapse = () => `<button class="icon" data-action="compact" aria-label="${copy.collapse}">${icon('up')}</button>`;
const more = () => `<button class="more" data-action="more">${copy.more}${icon('arrow')}</button>`;
const brand = () => `<span class="brand">${icon('paw')}<span>Codex<span class="suffix"> ${copy.tasks}</span></span></span>`;
const settings = () => `<button class="icon" data-action="settings" aria-label="${copy.settings}" title="${copy.settings}">${icon('gear')}</button>`;
const header = (title=brand(), tools='') =>
  `<div class="bar"><button class="icon" data-action="back" aria-label="${copy.back}">${icon('back')}</button>
    ${title}<span class="stretch"></span>${tools}${collapse()}</div>`;

const island = document.querySelector('#island');
const content = document.createElement('div');
content.id = 'content';
island.append(content,greeting,flash);
const send = message => window.ipc.postMessage(JSON.stringify(message));
const root = document.documentElement;
const screens = [{view:'compact'}];
const current = () => screens.at(-1);
let board = null;
let byId = new Map();
// The same turn keeps its anonymous number through reads, sorting, demo
// snapshots and temporary removal. Never persist names or reuse a number.
const taskNumbers = new Map();
let pending = null;
let slots = 3;
let lastSize = '';
let opening = null;
let recovering = false;
let revealing = false;
let requestedReveal = false;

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

function formatTime(task) {
  const end = board.health === 'offline' ? board.lastSync || task.at : Date.now();
  const stamp = task.kind === 'pending' ? task.lastEvent : task.at;
  const seconds = Math.max(0, Math.floor((end - stamp) / 1000));
  const two = n => String(n).padStart(2, '0');
  if (task.kind === 'running') {
    const hours = Math.floor(seconds / 3600);
    return (hours ? hours + ':' : '') + two(Math.floor(seconds / 60) % 60) + ':' + two(seconds % 60);
  }
  if (seconds < 60) return copy.now;
  if (seconds < 3600) return copy.minutes(Math.floor(seconds / 60));
  if (seconds < 86400) return copy.hours(Math.floor(seconds / 3600));
  if (seconds < 604800) return copy.days(Math.floor(seconds / 86400));
  return copy.date(new Date(stamp));
}

function setBoard(next) {
  // A periodic refresh or a late jump response cannot complete a recovery.
  if (next.recoverySeq !== board?.recoverySeq) recovering = false;
  const localeChanged = next.locale !== board?.locale;
  if (localeChanged) {
    copy = messages[next.locale];
    product = copy.product;
    root.lang = next.locale;
    document.title = 'Disland · ' + copy.theme;
    island.setAttribute('aria-label','Codex ' + copy.tasks);
    if (!greeting.hidden) updateGreeting();
  }
  board = next;
  byId = new Map(next.tasks.map(t => {
    if (!taskNumbers.has(t.id)) taskNumbers.set(t.id, taskNumbers.size + 1);
    t.number = taskNumbers.get(t.id);
    if (!visibleTitles()) t.title = '';
    return [t.id,t];
  }));
  if (localeChanged && current().view === 'preview') current().summary = redactedSummary();
  pending = null;
}

const lookup = id => byId.get(id);
const thread = id => id.split('/')[0];
const count = kind => board.tasks.filter(t => t.kind === kind).length;
const badge = kind => `<span class="inline">${mark(kind)}${copy.status[kind]} ${count(kind)}</span>`;
const time = t => `<time data-clock="${t.id}">${formatTime(t)}</time>`;

const visibleTitles = () => board.showTitles === true || revealing;
const terminal = t => t.kind === 'unread' || t.kind === 'read';
const warningResult = t => ['failed','interrupted'].includes(t.phase);
const readState = t => t.keptUnread ? product.kept : copy.status[t.kind];
const result = t => terminal(t) ? copy.phase[t.phase]+' · '+readState(t) : copy.status[t.kind];
const titleOf = t => visibleTitles() ? taskTitle(t) : product.task+' '+t.number;
const noteOf = t => t.kind !== 'pending' ? taskSummary(t,copy) :
  t.phase === 'unknown' ? product.unknown : product.stale;
const revealButton = () => board.showTitles === false && !board.titleChangePending && !board.storage
  ? `<button class="quiet reveal" data-action="reveal">${revealing ? product.conceal : product.reveal}</button>` : '';

function meta(t) {
  const color = warningResult(t) ? 'warning' : t.kind;
  return `<span class="meta">
    <span class="inline ${color}">${mark(t.kind)}${result(t)}</span>${time(t)}
  </span>`;
}

function taskButton(t, action, content) {
  const title = escapeText(titleOf(t));
  const hint = action === 'open' ? copy.open : copy.details;
  const label = [hint,t.snoozed ? product.snoozed : readState(t),t.previous && copy.previous,
    terminal(t) && copy.phase[t.phase],title].filter(Boolean).join(copy.comma);
  return `<button data-${action}="${t.id}" title="${hint} · ${title}"
    aria-label="${label}">${content}</button>`;
}

function openButton(t) {
  return visibleTitles() ? taskButton(t, 'open',
    `${icon('launch')}<span class="open-label">${copy.open}</span><span class="open-short">Codex</span>`) : '';
}

function matchesFilter(t, filter) {
  if (filter === 'hidden') return t.kind === 'pending' && t.snoozed;
  if (filter === 'failed' || filter === 'interrupted') return t.kind === 'unread' && t.phase === filter;
  return filter === 'all' || t.kind === filter;
}

function taskAlerts(shown) {
  const actions = ['failed','interrupted'].map(phase => {
    const n = board.tasks.filter(t => matchesFilter(t,phase)).length;
    return n ? `<button class="warning" data-list="${phase}">
      ${product.outcome(copy.phase[phase],n)}${icon('arrow')}</button>` : '';
  }).join('');
  const hidden = shown.length && board.tasks.some(t => t.snoozed)
    ? `<button data-list="hidden">${product.hiddenTasks}${icon('arrow')}</button>` : '';
  if (!actions && !hidden) return '';
  return `<div class="task-alerts">${actions ? `<span>${copy.status.unread}</span>${actions}` : ''}${hidden}</div>`;
}

function quickView(compact) {
  if (board.demo) {
    return compact ? `<button class="compact" data-action="overview">${brand()} · ${product.demoTitle}</button>` : demoView();
  }
  const shown = board.shortlist.slice(0, slots).map(lookup).filter(Boolean);
  const reminders = board.tasks.filter(t => t.previous && t.keptUnread).length;
  const empty = reminders ? copy.reminders(reminders) : idleText();
  const kinds = ['unread','running',...(count('pending') ? ['pending'] : [])];
  const totals = kinds.map(k => copy.status[k]+' '+count(k)).join(' · ');
  if (compact) {
    // Only counts are shown unless the user permanently opted in. A temporary
    // reveal is scoped to one expanded screen and can never reach this strip.
    const masked = board.showTitles !== true;
    const issues = ['failed','interrupted'].map(phase => {
      const n = board.tasks.filter(t => t.phase === phase && t.kind === 'unread' &&
        (masked || !shown.includes(t))).length;
      return n ? copy.phase[phase]+' '+n : '';
    }).filter(Boolean);
    const details = masked ? [totals] : shown.map(t =>
      readState(t)+copy.comma+(terminal(t) ? copy.phase[t.phase]+copy.comma : '')+taskTitle(t));
    const summary = [...details,...issues].join(copy.period);
    const n = notificationCount();
    const label = [copy.expand,issueText(),summary || empty,n ? copy.notice.center+' '+n : ''].filter(Boolean).join(copy.comma);
    const status = issueText() || issues.length ? '<span class="warning">!</span>' : '';
    const previews = shown.map(t =>
      `<span class="slot">${mark(t.kind)}${warningResult(t) ? '<span class="warning">'+copy.phase[t.phase]+'</span>' : ''}<span class="clip">${escapeText(taskTitle(t))}</span></span>`);
    const hint = board.showTitles == null ? product.mode :
      masked && board.tasks.length ? totals : issueText() || empty;
    return `<button class="compact" data-action="overview" aria-label="${escapeText(label)}">
      <span class="brand">${icon('paw')}<span>Codex</span>${status}</span>
      ${shown.length && !masked ? `<span class="columns">${previews.join('')}</span>`
        : `<span class="empty clip">${hint}</span>`}${noticeBadge()}
    </button>`;
  }
  if (board.showTitles == null) return introView();
  const items = shown.map(t => {
    const detail = taskButton(t, 'task', `<span class="slot-title"><span class="clip">${escapeText(titleOf(t))}</span>${icon('arrow')}</span>
      ${meta(t)}<span class="clip muted">${escapeText(noteOf(t))}</span>`);
    return `<div class="slot">${detail}${openButton(t)}</div>`;
  }).join('');
  const cards = visibleTitles() && shown.length ? `<div class="columns cards">${items}</div>` : '';
  const privacy = board.showTitles === false && board.tasks.length ?
    `<div class="privacy-line">${revealing ? product.temporary : product.private}${revealButton()}</div>` : '';
  return `<div class="bar">${brand()}
    <div class="counts">${kinds.map(k => `<button data-list="${k}" aria-label="${product.filterCount(copy.status[k],count(k))}">${badge(k)}</button>`).join('')}</div>
    <span class="stretch capture-slot">${captureButton()}</span>${noticeButton()}${more()}${settings()}${collapse()}
  </div>${warningBar()}${taskAlerts(shown)}${cards}${privacy}${!shown.length ? emptyView() : ''}`;
}

function listView(filter) {
  const rows = board.tasks.filter(t => matchesFilter(t,filter));
  const parent = filter==='hidden' ? 'pending' : ['failed','interrupted'].includes(filter) ? 'unread' : filter;
  const tabs = ['all','unread','running',...(count('pending') || parent==='pending' ? ['pending'] : [])].map(kind => {
    const label = kind === 'all' ? copy.all+' '+board.tasks.length : badge(kind);
    return `<button data-filter="${kind}" aria-pressed="${kind === parent}">${label}</button>`;
  });
  const refined = parent === filter ? '' : `<div class="task-alerts refined">
    <span>${filter==='hidden' ? product.hiddenFilter : copy.phase[filter]+' · '+copy.status.unread} ${rows.length}</span>
    <button data-action="clearFilter" data-parent="${parent}">${product.showAll(copy.status[parent])}${icon('arrow')}</button></div>`;
  const entries = rows.map(t => {
    const value = `${mark(t.kind)}<span class="clip">${t.previous ? copy.history+' · ' : ''}${escapeText(titleOf(t))}</span>`;
    const status = t.snoozed ? product.snoozed : result(t);
    const detail = taskButton(t, 'task', `${value}<span class="entry-meta">
      <span class="status ${warningResult(t)?'warning':t.kind}">${status}</span>${time(t)}</span>${icon('arrow')}`);
    return `<div class="entry ${t.kind}-row">${detail}${openButton(t)}</div>`;
  });
  const empty = {...copy.empty,all:idleText(),pending:product.emptyPending};
  return `${header(brand(),revealButton()+settings())}<div class="filters" role="group" aria-label="${copy.filter}">${tabs.join('')}</div>
    ${refined}${warningBar()}<div class="entries">${entries.join('') || `<div class="empty">${empty[filter] || product.remaining}</div>`}</div>`;
}

function settingsView() {
  const option = (action, symbol, label, hint) =>
    `<button class="option" data-action="${action}" role="switch" aria-label="${label}" aria-describedby="${action}-hint">
      <span class="option-symbol">${icon(symbol)}</span>
      <span>${label}<small id="${action}-hint">${hint}</small></span>
      <span class="switch" aria-hidden="true"></span>
    </button>`;
  return `${header(`<span class="brand">${copy.settings}</span>`)}
    <div class="option-label" id="language-label">${copy.language}</div>
    <div class="filters languages" role="group" aria-labelledby="language-label">
      <button data-language="system">${copy.system}</button>
      <button data-language="zh-CN" lang="zh-CN">简体中文</button>
      <button data-language="en" lang="en">English</button>
    </div>
    <div class="options privacy-option">${option('toggleTitles','privacy',product.titles,product.titlesHint)}</div>
    <div class="option-label">${copy.theme}</div>
    <div class="options">
      ${option('toggleTether','pull',copy.tether,copy.tetherHint)}
      ${option('toggleGreeting','paw',copy.greeting,copy.greetingHint)}
    </div>
    <div class="option-label">${copy.capture.tools}</div>
    <div class="options">
      <button class="option" data-action="notificationSettings" aria-label="${copy.notice.settings}">
        <span class="option-symbol">${icon('bell')}</span>
        <span>${copy.notice.windows}<small id="notice-status"></small></span>${icon('arrow')}</button>
      <button class="option" data-action="system" aria-label="${copy.signals.title}">
        <span class="option-symbol">${icon('signals')}</span>
        <span>${copy.signals.title}<small id="system-status"></small></span>${icon('arrow')}</button>
      <button class="option" data-action="captureSettings" aria-label="${copy.capture.title}">
        <span class="option-symbol">${icon('capture')}</span>
        <span>${copy.capture.title}<small id="capture-status"></small></span>${icon('arrow')}</button>
    </div>
    <div class="option-label">${product.local}</div>
    <button class="support check-button" data-action="diagnose" aria-label="${product.support}" aria-describedby="check-summary">
      <span id="check-summary" class="summary-checks"></span><span class="check-link">${product.support} ${icon('arrow')}</span>
    </button>`;
}

function detailView(t) {
  if (!t) return `${header()}<div class="empty">${copy.missing}</div>`;
  const reason = copy.error[current().error];
  const action = t.kind === 'pending'
    ? `<button class="chip" data-action="snooze">${t.snoozed ? product.restoreTask : product.snooze}</button>`
    : terminal(t) ? `<button class="chip" data-action="toggle">${t.kind === 'read' ? copy.unread : copy.read}</button>` : '';
  const title = escapeText(titleOf(t));
  const last = new Date(t.lastEvent || t.at).toLocaleString(board.locale,{hour12:false});
  const progress = terminal(t) ? '' : `<p>${product.last} · ${last}${t.kind === 'pending'
    ? '<br>'+product.pendingHint : ''}</p>`;
  const launch = visibleTitles()
    ? `<button class="chip launch" data-open="${t.id}">${icon('launch')}${reason ? copy.retryOpen : copy.open}</button>`
    : revealButton();
  return `${header()}${warningBar()}<div class="detail">
    <h2>${title}</h2>
    ${t.kind === 'unread' && !t.keptUnread
      ? `<button class="read-result" data-action="viewed" aria-label="${copy.viewed}">${meta(t)}</button>`
      : meta(t)}
    ${t.keptUnread ? `<div class="kept">${t.previous ? copy.previous + ' · ' : ''}${copy.kept}</div>` : ''}
    <p>${noteOf(t)}</p>${progress}
    ${reason ? `<p class="link-error" role="alert">${reason}${t.kind === 'unread' ? ' '+product.retained : ''}
      ${!visibleTitles() && launch ? product.retryHint : ''}</p>` : ''}
    <div class="actions">${launch}${action}</div>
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
  const hadCaptureFocus = document.activeElement?.matches('.capture-slot button');
  if (screen.view!=='captureSettings') recordingShortcut = false;
  if (board.demo || screen.view !== 'compact') silence();
  else if (board.muteGreeting) endGreeting();
  setHandle();
  island.classList.toggle('animate', animate);
  island.classList.toggle('has-running', board.health !== 'offline' && board.tasks.some(t => t.kind === 'running'));
  if (island.dataset.view !== screen.view) island.scrollTop = 0;
  island.dataset.view = screen.view;
  island.dataset.issue = Boolean(issueText());
  island.dataset.private = !visibleTitles();
  island.dataset.intro = board.showTitles == null || board.demo;
  root.classList.toggle('nap', board.shortlist.length === 0 && !issueText());
  island.style.setProperty('--cols', Math.max(1, Math.min(board.shortlist.length, slots)));
  if (board.demo) {
    content.innerHTML = quickView(screen.view === 'compact');
  } else if (screen.view === 'diagnose') {
    content.innerHTML = diagnosisView();
  } else if (screen.view === 'confirm') {
    content.innerHTML = confirmView(screen.restore);
  } else if (screen.view === 'preview') {
    content.innerHTML = previewView(screen.summary);
  } else if (screen.view === 'captureSettings') {
    renderCapture(screen);
  } else if (screen.view === 'system') {
    renderSystem(screen);
  } else if (noticeViews.includes(screen.view)) {
    content.innerHTML = renderNotices(screen);
  } else if (screen.view === 'list') {
    content.innerHTML = listView(screen.filter);
  } else if (screen.view === 'settings') {
    // Keep the switch nodes alive across snapshots for focus and knob motion.
    if (!content.querySelector('#notice-status') || screen.locale !== board.locale) {
      content.innerHTML = settingsView();
      screen.locale = board.locale;
    }
    for (const button of content.querySelectorAll('[data-language]')) {
      button.setAttribute('aria-pressed',String(button.dataset.language === board.language));
    }
    content.querySelector('#notice-status').textContent = noticeStatus();
    content.querySelector('#system-status').textContent = systemSummary();
    content.querySelector('#capture-status').textContent = captureSummary();
    content.querySelector('[data-action=toggleTether]').setAttribute('aria-checked',String(!board.hideTether));
    content.querySelector('[data-action=toggleGreeting]').setAttribute('aria-checked',String(!board.muteGreeting));
    content.querySelector('[data-action=toggleTitles]').setAttribute('aria-checked',String(board.showTitles === true));
    content.querySelector('.summary-checks').innerHTML = checkRows(false);
  } else if (screen.view === 'detail') {
    content.innerHTML = detailView(lookup(screen.id));
  } else {
    content.innerHTML = quickView(screen.view === 'compact');
  }
  const moreButton = island.querySelector('.more');
  if (moreButton && board.tasks.some(t => t.previous && t.keptUnread)) {
    moreButton.classList.add('reminders');
    moreButton.title = copy.reminderHint;
  }
  const scroller = island.querySelector('.entries, .detail, .notice-scroll');
  if (scroller) scroller.scrollTop = screen.scroll || 0;
  if (animate) island.scrollTop = screen.outerScroll || 0;
  if (focusSelector) {
    const target = island.querySelector(focusSelector) || island.querySelector('[data-filter][aria-pressed=true]') || island.querySelector('button');
    target?.focus({preventScroll:true});
    if (target && animate) target.scrollIntoView({block:'nearest'});
  }
  if (hadCaptureFocus && screen.view==='overview') focusCapture();
  measure();
  syncBreathing();
}

function rememberPosition() {
  current().outerScroll = island.scrollTop;
  const scroller = island.querySelector('.entries, .detail, .notice-scroll');
  if (scroller) current().scroll = scroller.scrollTop;
}

function focusKey() {
  const data = document.activeElement?.dataset;
  for (const key of ['task','open','filter','list','action','language','system','capture','delay','sender','mode','notice','notify','duration','group']) {
    if (data?.[key]) return `[data-${key}="${CSS.escape(data[key])}"]`;
  }
}

function adoptPending() {
  if (!pending) return false;
  setBoard(pending);
  return true;
}

function stopReveal() {
  if (!requestedReveal && !revealing) return;
  revealing = requestedReveal = false;
  pending = null;
  if (board?.showTitles !== true) board?.tasks.forEach(t => { t.title = ''; });
  send({type:'reveal',active:false});
}

function receive(next, completions=0, reveal=false) {
  let demoFocus;
  const allowed = reveal && requestedReveal && current().view !== 'compact' &&
    next.showTitles === false && !next.demo && !next.titleChangePending && !next.storage;
  if (next.showTitles !== true && !allowed) next.tasks.forEach(t => { t.title = ''; });
  const modeChanged = !board || board.showTitles !== next.showTitles ||
    board.titleChangePending !== next.titleChangePending || revealing !== allowed ||
    board.demo !== next.demo || board.storage !== next.storage;
  if (modeChanged) {
    // Privacy transitions take priority over hover stability and drag capture.
    pending = null;
    cancelPull();
    endGreeting();
    revealing = requestedReveal = allowed;
    if (board && !board.demo && next.demo && current().view !== 'compact') {
      rememberPosition();
      screens.push({view:'overview',sample:true,focus:'[data-action=demo]',example:0});
      demoFocus = '[data-action=simulate]';
    } else if (board?.demo && !next.demo && current().sample) {
      demoFocus = screens.pop().focus;
    }
  }
  if (drag) { pending = next; return; }
  // Don't move a new title under a pointer already targeting another task.
  // A read or resumed chat must update even if the pointer hasn't moved.
  const hovering = island.querySelector('.cards .slot:hover, .entry:hover');
  const incoming = new Map(next.tasks.map(t => [t.id,t]));
  const order = b => current().view === 'list'
    ? b.tasks.filter(t => matchesFilter(t,current().filter)).map(t => t.id)
    : b.shortlist.slice(0,slots);
  if (!modeChanged && board && hovering && next.health === board.health &&
      next.locale === board.locale && next.language === board.language &&
      next.hideTether === board.hideTether && next.muteGreeting === board.muteGreeting &&
      !board.tasks.some(t => incoming.get(t.id)?.kind !== t.kind ||
        incoming.get(t.id)?.previous !== t.previous) && order(board).join() !== order(next).join()) {
    pending = next;
    greet(completions);
    return;
  }
  if (!demoFocus) rememberPosition();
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
  if (screen.checking) {
    screen.checking = false;
    screen.checked = true;
  }
  setBoard(next);
  render(demoFocus || (document.hasFocus() ? focusKey() : undefined), Boolean(demoFocus));
  greet(completions);
}

function rootView(view, focus=false) {
  concealNotice();
  stopReveal();
  if (board?.demo && view !== 'overview') send({type:'demo',active:false});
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
  if (board?.demo && current().sample) {
    if (current().example === 2) {
      current().example = 3;
      render('[data-action=simulate]',true);
    } else send({type:'demo',active:false});
    return;
  }
  if (current().view === 'notice' && current().confirm) {
    current().confirm = false;
    render('[data-action=confirmDismiss]');
    return;
  }
  concealNotice();
  stopReveal();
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
  // The user may already be in another view or the next turn.
  if (origin !== current() || (origin.view === 'detail' && origin.id !== id)) return;
  if (result === 'accepted') {
    rootView('compact');
  } else if (lookup(id)) {
    stopReveal();
    if (origin.view === 'detail') origin.error = result;
    else screens.push({view:'detail', id, error:result, focus:`[data-open="${id}"]`});
    render(visibleTitles() ? '.launch' : '[data-action=reveal]', true);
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
  const {action,task,open,filter,list,language} = button.dataset;
  const clicked = lookup(open || task);
  const screen = current();
  rememberPosition();
  adoptPending();
  if (['settings','more','diagnose','preview','reset','restore','demo','system','captureSettings'].includes(action) || task || list) stopReveal();
  if (noticeViews.includes(action)) stopReveal();
  if (captureClick(button) || systemClick(button) || notificationClick(button)) return;
  if (open) {
    if (opening || board.demo || !visibleTitles() || !clicked) return;
    opening = {id:open, origin:screen};
    island.setAttribute('aria-busy','true');
    const unreadAt = clicked.kind === 'unread' && !clicked.keptUnread && !clicked.previous ? clicked.at : null;
    send({type:'open',id:open,unreadAt});
  } else if (task) {
    const item = lookup(task);
    screens.push({view:'detail', id:task, focus:`[data-task="${task}"]`});
    render('[data-action=back]', true);
    if (clicked?.kind === 'unread' && item?.kind === 'unread' && clicked.at === item.at && !item.keptUnread && island.querySelector('.detail')) {
      send({type:'viewed', id:task, at:item.at});
    }
  } else if (filter || action==='clearFilter') {
    screen.filter = filter || button.dataset.parent;
    screen.scroll = 0;
    render(`[data-filter="${screen.filter}"]`);
  } else if (action === 'settings') {
    screens.push({view:'settings',focus:'[data-action=settings]'});
    render('[data-action=back]', true);
  } else if (language) {
    send({type:'setLanguage',language});
  } else if (action === 'toggleTether' || action === 'toggleGreeting') {
    send({type:action});
  } else if (action === 'more' || list) {
    screens.push({view:'list', filter:list || 'all', focus:focusKey()});
    render('[data-filter][aria-pressed=true]', true);
  } else if (action === 'back') {
    goBack();
  } else if (action === 'toggle') {
    const item = lookup(screen.id);
    if (item) send({type:'mark', id:item.id, read:item.kind === 'unread'});
  } else if (action === 'viewed') {
    const item = lookup(screen.id);
    if (item) send({type:'viewed', id:item.id, at:item.at});
  } else if (action === 'snooze') {
    const item = lookup(screen.id);
    if (item) send({type:'snooze', id:item.id, hidden:!item.snoozed});
  } else if (action === 'reveal') {
    if (revealing) {
      stopReveal();
      render('[data-action=reveal]');
    } else {
      requestedReveal = true;
      send({type:'reveal',active:true});
    }
  } else if (['toggleTitles','showTitles','countsOnly'].includes(action)) {
    const visible = action === 'showTitles' || (action === 'toggleTitles' && board.showTitles !== true);
    stopReveal();
    if (!visible) {
      pending = null;
      board.showTitles = false;
      board.titleChangePending = true;
      board.tasks.forEach(t => { t.title = ''; });
      render('[data-action=toggleTitles]');
    }
    send({type:'titles', visible});
  } else if (action === 'demo' || action === 'exitDemo') {
    send({type:'demo',active:action === 'demo'});
  } else if (action === 'simulate' && board.demo) {
    screen.example = screen.example >= 2 ? 0 : (screen.example || 0) + 1;
    screen.scroll = screen.outerScroll = 0;
    render(screen.example===2 ? '[data-action=back]' : '[data-action=simulate]',true);
  } else if (action === 'diagnose' || action === 'preview') {
    screens.push({view:action,focus:'[data-action='+action+']',summary:action==='preview' ? redactedSummary() : null});
    render('[data-action=back]', true);
  } else if (action === 'reset' || action === 'restore') {
    screens.push({view:'confirm',restore:action==='restore',focus:'[data-action='+action+']'});
    render('[data-action=cancel]', true);
  } else if (action === 'cancel') {
    goBack();
  } else if (action === 'confirm' && screen.view === 'confirm' && !recovering) {
    recovering = true;
    send({type:'recover',restore:screen.restore,confirmed:true});
    goBack();
  } else if (action === 'copy') {
    copyPreview();
  } else if (action === 'refresh') {
    screen.checking = true;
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
  if (captureKey(event)) return;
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
function hidePrivateContent() {
  if (concealNotice() || revealing || requestedReveal) {
    stopReveal();
    render();
  }
}
window.addEventListener('blur', hidePrivateContent);
document.addEventListener('visibilitychange', () => { if (document.hidden) hidePrivateContent(); });
window.disland = Object.freeze({receive, setArea, rootView, opened, cancelPull, notifications, inspected, system, capture,
  silence() { silence(); hidePrivateContent(); }});
send({type:'ready',outline:kittenOutline()});
