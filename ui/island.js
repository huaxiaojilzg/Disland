'use strict';

const statusName = {unread:'未读', running:'进行中', read:'已读'};
const paths = {
  term: 'm4 6 8 6-8 6m10 0h7', up: 'm5 15 7-7 7 7', arrow: 'm9 6 6 6-6 6',
  back: 'M20 12H4m7-7-7 7 7 7', read: 'm4 13 5 5L20 6',
  done: 'M22 12A10 10 0 1 1 2 12a10 10 0 1 1 20 0m-14 0 3 3 5-6'
};
function icon(name) {
  return '<svg aria-hidden="true" viewBox="0 0 24 24"><path d="' + paths[name] + '"/></svg>';
}
function mark(kind) {
  return kind === 'read' ? icon('read') : '<i class="mark ' + kind + '" aria-hidden="true"></i>';
}

const back = `<button class="icon" data-action="back" aria-label="返回">${icon('back')}</button>`;
const collapse = `<button class="icon" data-action="compact" aria-label="收起">${icon('up')}</button>`;
const more = `<button class="more" data-action="more">更多${icon('arrow')}</button>`;
const brand = `<span class="brand">${icon('term')}Codex 任务</span>`;
const header = `<div class="bar">${back}${brand}<span class="stretch"></span>${collapse}</div>`;

const island = document.querySelector('#island');
const send = message => window.ipc.postMessage(JSON.stringify(message));
const root = document.documentElement;
const screens = [{view:'compact'}];
const current = () => screens.at(-1);
let board = null;
let byId = new Map();
let pending = null;
let slots = 3;
let lastSize = '';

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

function taskButton(t, content, style='') {
  const title = escapeText(t.title);
  const outcome = ['failed','interrupted'].includes(t.phase) ? labels[t.phase] + '，' : '';
  return `<button class="${style}" data-task="${t.id}" title="${title}"
    aria-label="${statusName[t.kind]}，${outcome}${title}">${content}</button>`;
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
  const items = shown.map(t => taskButton(t, compact
    ? `${mark(t.kind)}<span class="clip">${escapeText(t.title)}</span>`
    : `<strong class="clip">${escapeText(t.title)}</strong>${meta(t)}<span class="clip muted">${escapeText(t.note)}</span>`
  )).join('');
  const empty = board.tasks.length ? '任务已全部查看' : '暂无任务';
  const content = shown.length
    ? `<div class="columns ${compact ? '' : 'cards'}">${items}</div>`
    : `<div class="empty">${issueText() || empty}</div>`;
  if (compact) {
    const status = issueText() && shown.length ? `<span class="warning" title="${issueText()}">!</span>` : '';
    return `<div class="compact">
      <button data-action="overview" class="brand" aria-label="展开任务速览">${icon('term')}<span>Codex</span>${status}</button>
      ${content}${more}</div>`;
  }
  return `<div class="bar">${brand}
    <div class="counts">${badge('unread')}${badge('running')}</div>
    <span class="stretch"></span>${more}${collapse}
  </div>${warningBar()}${!shown.length && issueText() ? '' : content}`;
}

function listView(filter) {
  const rows = board.tasks.filter(t => filter === 'all' || t.kind === filter);
  const tabs = ['all','unread','running'].map(kind => {
    const label = kind === 'all' ? '全部 ' + board.tasks.length : badge(kind);
    return `<button data-filter="${kind}" aria-pressed="${kind === filter}">${label}</button>`;
  });
  const entries = rows.map(t => taskButton(t, `${mark(t.kind)}
      <span class="clip">${escapeText(t.title)}</span><span class="status ${t.kind}">${statusName[t.kind]}</span>
      ${time(t)}${icon('arrow')}`, 'entry ' + t.kind + '-row'));
  const empty = {all:'暂无任务', unread:'没有未读结果', running:'暂无进行中的任务'};
  return `${header}<div class="filters" role="group" aria-label="状态筛选">${tabs.join('')}</div>
    ${warningBar()}<div class="entries">${entries.join('') || `<div class="empty">${empty[filter]}</div>`}</div>`;
}

function detailView(t) {
  if (!t) return `${header}<div class="empty">此任务已不在本地列表中</div>`;
  const action = t.kind === 'running'
    ? '<div class="track"></div>'
    : `<button class="chip" data-action="toggle">${t.kind === 'read' ? '标为未读' : '标为已读'}</button>`;
  return `${header}${warningBar()}<div class="detail"><h2>${escapeText(t.title)}</h2>
    ${meta(t,true)}<p>${escapeText(t.note)}</p>${action}</div>`;
}

function measure() {
  const rect = island.getBoundingClientRect();
  const size = {
    type:'layout', width:Math.ceil(rect.width), height:Math.ceil(rect.height),
    compact:current().view === 'compact'
  };
  const signature = JSON.stringify(size);
  if (signature !== lastSize) {
    lastSize = signature;
    send(size);
  }
}

function render(focusSelector, animate=false) {
  if (!board) return;
  const screen = current();
  island.classList.toggle('animate', animate);
  island.dataset.view = screen.view;
  island.dataset.issue = Boolean(issueText());
  island.style.setProperty('--cols', Math.max(1, Math.min(board.shortlist.length, slots)));
  if (screen.view === 'list') {
    island.innerHTML = listView(screen.filter);
  } else if (screen.view === 'detail') {
    island.innerHTML = detailView(lookup(screen.id));
  } else {
    island.innerHTML = quickView(screen.view === 'compact');
  }
  const scroller = island.querySelector('.entries, .detail');
  if (scroller) scroller.scrollTop = screen.scroll || 0;
  if (focusSelector) {
    const target = island.querySelector(focusSelector) || island.querySelector('[aria-pressed=true],button');
    target?.focus({preventScroll:true});
  }
  measure();
}

function rememberPosition() {
  const scroller = island.querySelector('.entries, .detail');
  if (scroller) current().scroll = scroller.scrollTop;
}

function focusKey() {
  const data = document.activeElement?.dataset;
  for (const key of ['task','filter','action']) {
    if (data?.[key]) return `[data-${key}="${data[key]}"]`;
  }
}

function adoptPending() {
  if (!pending) return false;
  setBoard(pending);
  return true;
}

function receive(next) {
  root.dataset.theme = next.theme;
  // Don't move a new title under a pointer already targeting another task.
  const hovering = island.querySelector('button[data-task]:hover');
  const order = b => current().view === 'list'
    ? b.tasks.filter(t => current().filter === 'all' || t.kind === current().filter).map(t => t.id)
    : b.shortlist.slice(0,slots);
  if (board && hovering && next.health === board.health && order(board).join() !== order(next).join()) {
    pending = next;
    return;
  }
  rememberPosition();
  setBoard(next);
  render(document.hasFocus() ? focusKey() : undefined);
}

function rootView(view, focus=false) {
  adoptPending();
  screens.splice(0, screens.length, {view});
  if (view === 'list') {
    screens[0] = {view:'compact'};
    screens.push({view:'list',filter:'all',focus:'[data-action=more]'});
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
  if (!pending || event.relatedTarget?.closest?.('button[data-task]')) return;
  rememberPosition();
  adoptPending();
  render(document.hasFocus() ? focusKey() : undefined);
});

island.addEventListener('click', event => {
  const button = event.target.closest('button');
  if (!button || !board) return;
  const {action,task,filter} = button.dataset;
  const screen = current();
  rememberPosition();
  adoptPending();
  if (task) {
    const item = lookup(task);
    screens.push({view:'detail', id:task, focus:`[data-task="${task}"]`});
    render('[data-action=back]', true);
    if (item?.kind === 'unread' && island.querySelector('.detail')) {
      send({type:'mark', id:task, read:true});
    }
  } else if (filter) {
    screen.filter = filter;
    screen.scroll = 0;
    render(`[data-filter="${filter}"]`);
  } else if (action === 'more') {
    screens.push({view:'list', filter:'all', focus:'[data-action=more]'});
    render('[data-filter=all]', true);
  } else if (action === 'back') {
    goBack();
  } else if (action === 'toggle') {
    const item = lookup(screen.id);
    if (item) send({type:'mark', id:item.id, read:item.kind === 'unread'});
  } else if (action === 'refresh') {
    send({type:'refresh'});
  } else if (action === 'overview' || action === 'compact') {
    rootView(action, true);
  }
});

function setArea(width,height) {
  // The native HWND fits the island, so its innerWidth cannot be used to
  // decide how much space is available on the entire monitor.
  slots = width >= 720 ? 3 : width >= 520 ? 2 : 1;
  root.classList.toggle('narrow', width <= 520);
  root.classList.toggle('short', height < 320);
  root.style.setProperty('--space', Math.max(1, width - 20) + 'px');
  root.style.setProperty('--height', Math.max(1, height - 28) + 'px');
  rememberPosition();
  render();
}

document.addEventListener('keydown', event => {
  if (event.key === 'Escape') goBack();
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
window.disland = Object.freeze({receive, setArea, rootView});
send({type:'ready'});
