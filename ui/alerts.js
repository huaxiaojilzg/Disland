'use strict';

// The host only supplies display data. All commands are checked against the
// current native snapshot again before any Windows notification is removed.
let notices = {
  prefs:{enabled:false, preview:false, merge:true, followQuiet:true, seconds:4, whitelist:false},
  status:'off', inbox:{items:[], sources:{}}, quiet:null
};
const noticeViews = ['notifications','notice','senders','notificationSettings'];
const notificationCount = () => notices.inbox.items.filter(n => n.unread).length;
const askNotifications = (kind, extra={}) => send({type:'notification',command:{kind,...extra}});
const noticeItem = key => notices.inbox.items.find(n => n.key === key);
const previewText = n => notices.prefs.preview && (n.title || n.body);
const displayCount = n => n > 99 ? '99+' : n;
const flash = document.createElement('div');
flash.id = 'flash';
flash.hidden = true;
flash.setAttribute('role','status');
flash.setAttribute('aria-live','polite');
let flashTimer = 0;
let activeFlash = null;
const flashQueue = [];
let deferredNotices = false;

function senderIcon(source) {
  const image = source.icon;
  if (image && /^data:image\/(png|jpeg);base64,[a-z0-9+/=]+$/i.test(image)) {
    return `<img class="sender" alt="" src="${image}">`;
  }
  return `<span class="sender" aria-hidden="true">${escapeText([...source.name][0] || '•')}</span>`;
}

// Keep one visible banner. The queue stores references to live data, never
// rendered private text. A burst replaces a pending alert from the same source.
function clearBanner() {
  clearTimeout(flashTimer);
  flashTimer = 0;
  activeFlash = null;
  flash.hidden = true;
  flash.replaceChildren();
}

function silence() {
  flashQueue.length = 0;
  clearBanner();
  endGreeting();
}

function canFlash() {
  return board && !board.demo && !drag && !document.hidden && current().view === 'compact' && areaHeight >= 180;
}

function showBanner(entry) {
  if (entry.expires <= performance.now() || !canFlash()) return false;
  const html = entry.type === 'notice' ? noticeMarkup(entry.keys) : systemMarkup(entry);
  if (!html) return false;
  endGreeting();
  activeFlash = entry;
  flash.innerHTML = html;
  flash.hidden = false;
  clearTimeout(flashTimer);
  flashTimer = setTimeout(removeFlash, entry.duration);
  measure();
  return true;
}

function removeFlash() {
  flashTimer = 0;
  if (drag) return; // Keep the grip anchored until pointer release.
  clearBanner();
  while (flashQueue.length) {
    if (showBanner(flashQueue.shift())) return;
  }
  measure();
}

function queueFlash(entry) {
  if (!canFlash()) return;
  discardBanners(item => item!==activeFlash && item.expires <= performance.now());
  const index = flashQueue.findIndex(item => item.id === entry.id);
  const pending = index === -1 ? null : flashQueue.splice(index,1)[0];
  const same = activeFlash?.id === entry.id;
  const old = same ? activeFlash : pending;
  const now = performance.now();
  if (entry.keys && old && old.expires > now) {
    entry.keys = [...new Set([...entry.keys,...old.keys])];
  }
  entry.expires = now + 6500;
  if (!activeFlash || same || entry.priority > activeFlash.priority) {
    const previous = activeFlash;
    if (showBanner(entry) && !same && previous?.type === 'notice') {
      flashQueue.unshift(previous);
    }
  } else {
    flashQueue.push(entry);
  }
  flashQueue.sort((a,b) => b.priority - a.priority);
  if (flashQueue.length > 5) flashQueue.length = 5;
}

function discardBanners(test) {
  for (let i=flashQueue.length-1; i>=0; i--) {
    if (test(flashQueue[i])) flashQueue.splice(i,1);
  }
  if (activeFlash && test(activeFlash)) {
    clearBanner();
    if (!drag) removeFlash();
  }
}

function noticeBanner(keys) {
  if (!canFlash()) return;
  const groups = new Map();
  for (const key of keys) {
    const item = noticeItem(key);
    if (!item?.unread) continue;
    const id = notices.prefs.merge ? item.source : item.key;
    if (!groups.has(id)) groups.set(id,[]);
    groups.get(id).push(key);
  }
  for (const [id,items] of groups) {
    queueFlash({type:'notice', id:'notice-'+id, keys:items, priority:40, duration:notices.prefs.seconds*1000});
  }
}

function noticeMarkup(keys) {
  if (!notices.prefs.enabled || (notices.prefs.followQuiet && notices.quiet !== false)) return '';
  const rows = keys.map(noticeItem).filter(n=>n?.unread);
  if (!rows.length) return '';
  const first = rows[0];
  const source = notices.inbox.sources[first.source];
  const summary = rows.length > 1 ? copy.notice.newCount(rows.length) : (previewText(first) || copy.notice.one);
  return `<button data-action="notifications" class="flash-row">
    ${senderIcon(source)}<span class="flash-copy"><b class="clip">${escapeText(source.name)}</b>
    <span class="clip">${escapeText(summary)}</span></span>${icon('arrow')}</button>`;
}

function notifications(next, keys=[]) {
  const old = notices;
  notices = next;
  discardBanners(entry => {
    if (entry.type==='system') return systemPrefs.followQuiet && next.quiet===true;
    return !next.prefs.enabled || entry.keys.some(key => !noticeItem(key)?.unread) ||
      (old.prefs.preview && !next.prefs.preview) || (next.prefs.followQuiet && next.quiet !== false);
  });
  if (!board) return;
  if (drag && next.prefs.enabled && (!old.prefs.preview || next.prefs.preview)) {
    deferredNotices = true;
    return;
  }
  deferredNotices = false;
  if (['compact','overview','settings',...noticeViews].includes(current().view)) {
    rememberPosition();
    render(document.hasFocus() ? focusKey() : undefined);
  }
  noticeBanner(keys);
}

function noticeBadge() {
  const n = notificationCount();
  return n ? `<span class="bell-count">${icon('bell')}${displayCount(n)}</span>` : '';
}

function noticeButton() {
  const n = notificationCount();
  return `<button class="notice-nav" data-action="notifications" aria-label="${copy.notice.center}" title="${copy.notice.center}">
    ${icon('bell')}<span>${copy.notice.button}</span>${n ? `<b>${displayCount(n)}</b>` : ''}</button>`;
}

function noticeStatus() {
  let text = copy.notice.state[notices.status];
  if (['live','polling'].includes(notices.status) && notices.prefs.followQuiet && notices.quiet !== false) {
    text += ' · ' + (notices.quiet ? copy.notice.quiet : copy.notice.unknown);
  }
  return text;
}

function noticeIntro() {
  let message = copy.notice.intro;
  if (notices.status === 'denied') message = copy.notice.denied;
  if (notices.status === 'unavailable') message = copy.notice.unavailable;
  if (notices.status === 'interrupted') message = copy.notice.interrupted;
  return `<p class="notice-info">${message}</p>`;
}

function notificationSettings() {
  const p = notices.prefs;
  const row = (kind, title, text, on, symbol) =>
    `<button class="option" data-notify="${kind}" role="switch" aria-label="${title}" aria-checked="${on}">
    <span class="option-symbol">${icon(symbol)}</span><span>${title}<small>${text}</small></span>
    <span class="switch" aria-hidden="true"></span></button>`;
  const awaiting = notices.status === 'requesting';
  const syncHint = notices.status === 'polling' ? copy.notice.pollingHint :
    notices.packaged === false && ['off','unavailable'].includes(notices.status) ? copy.notice.compat : '';
  const times = [2,4,6,8].map(n =>
    `<button data-duration="${n}" aria-pressed="${p.seconds===n}">${copy.notice.seconds(n)}</button>`).join('');
  return `${header(`<span class="brand">${copy.notice.settings}</span>`)}
    <div class="notice-scroll"><div class="options">
      ${row(p.enabled || awaiting ? 'disable' : 'enable',copy.notice.enable,noticeStatus(),p.enabled,'bell')}
    </div>
    ${!p.enabled || notices.status==='interrupted' ? noticeIntro() : ''}
    ${syncHint ? `<p class="notice-info">${syncHint}</p>` : ''}
    <div class="options">
      ${row('preview',copy.notice.preview,copy.notice.previewHint,p.preview,'eye')}
      ${row('merge',copy.notice.merge,copy.notice.mergeHint,p.merge,'stack')}
      ${row('quiet',copy.notice.quietSwitch,copy.notice.quietHint,p.followQuiet,'moon')}
      <button class="option" data-action="senders"><span class="option-symbol">${icon('apps')}</span>
        <span>${copy.notice.apps}<small>${p.whitelist ? copy.notice.selectedHint : copy.notice.allHint}</small></span>${icon('arrow')}</button>
    </div><div class="option-label">${copy.notice.duration}</div>
    <div class="filters" role="group" aria-label="${copy.notice.duration}">${times}</div>
    ${board.storage ? `<div class="save-error">${copy.saveFailed}</div>` : ''}</div>`;
}

function sendersView() {
  const p = notices.prefs;
  const sources = Object.entries(notices.inbox.sources).sort((a,b) => a[1].name.localeCompare(b[1].name,board.locale));
  const rows = sources.map(([key,app]) => `<button class="option" data-sender="${escapeText(key)}"
    role="switch" aria-checked="${app.on}">${senderIcon(app)}
    <span class="clip">${escapeText(app.name)}</span><span class="switch"></span></button>`);
  return `${header(`<span class="brand">${copy.notice.apps}</span>`)}
    <div class="filters" role="group" aria-label="${copy.notice.range}">
      <button data-mode="all" aria-pressed="${!p.whitelist}">${copy.notice.all}</button>
      <button data-mode="selected" aria-pressed="${p.whitelist}">${copy.notice.selected}</button>
    </div>
    <p class="notice-info">${p.whitelist?copy.notice.newOff:copy.notice.newOn}${copy.notice.appHint}</p>
    <div class="options notice-scroll">
    ${rows.join('') || `<p class="empty">${copy.notice.noApps}</p>`}</div>
    <button class="text-action" data-notify="resetApps">${copy.notice.reset}</button>`;
}

function noticeTime(at) {
  const date = new Date(at);
  const clock = date.toLocaleTimeString(board.locale,{hour:'2-digit',minute:'2-digit',hour12:false});
  return date.toDateString()===new Date().toDateString() ? clock : `${date.toLocaleDateString(board.locale,{month:'numeric',day:'numeric'})} ${clock}`;
}

function noticeList(screen) {
  const items = notices.inbox.items;
  const n = notificationCount();
  const manage = `<button class="icon" data-action="notificationSettings" aria-label="${copy.notice.settings}">${icon('gear')}</button>`;
  const top = header(`<span class="brand">${copy.notice.center}</span>`,manage);
  if (!notices.prefs.enabled) {
    return `${top}<div class="notice-intro"><span class="bell-large">${icon('bell')}</span>
      <strong>${copy.notice.state[notices.status]}</strong>${noticeIntro()}
      <button data-action="notificationSettings" class="chip">${copy.notice.setup}</button></div>`;
  }
  const groups = new Map();
  for (const item of items) {
    const id = notices.prefs.merge ? item.source : item.key;
    if (!groups.has(id)) groups.set(id,[]);
    groups.get(id).push(item);
  }
  const renderRow = item => {
    const source = notices.inbox.sources[item.source];
    const detail = previewText(item) || (notices.prefs.preview?copy.notice.noText:copy.notice.hidden);
    return `<button class="notice-row" data-notice="${escapeText(item.key)}">
      ${senderIcon(source)}
      <span class="notice-copy"><span class="notice-top"><b class="clip">${escapeText(source.name)}</b>
        ${item.unread ? `<i class="mark unread" aria-label="${copy.status.unread}"></i>`:''}
        <time>${noticeTime(item.at)}</time></span>
        <span class="clip">${escapeText(detail)}</span></span>${icon('arrow')}</button>`;
  };
  const entries = [...groups].map(([key, rows]) => {
    const open = screen.group === key;
    const count = rows.slice(1).filter(n => n.unread).length;
    return `<div class="notice-group">${renderRow(rows[0])}${open ? rows.slice(1).map(renderRow).join('') : ''}
      ${rows.length>1 ? `<button class="group-more" data-group="${escapeText(key)}" aria-expanded="${open}">
        ${open ? copy.collapse : copy.notice.more(rows.length-1,count)}${icon(open?'up':'down')}</button>` : ''}</div>`;
  }).join('');
  return `${top}<div class="notice-tools"><span>${noticeStatus()}</span>
    ${n ? `<button data-notify="readAll">${copy.notice.readAll}</button>` : ''}
    <button data-notify="retry" aria-label="${copy.notice.refresh}">${icon('refresh')}</button></div>
    <div class="notice-scroll">${entries || `<div class="notice-intro">${icon('bell')}
      <strong>${notices.status==='interrupted'?copy.notice.interruptedTitle:copy.notice.empty}</strong>
      <p class="notice-info">${notices.status==='interrupted'?copy.notice.reconnect:notices.prefs.whitelist?copy.notice.selectedOnly:copy.notice.placeholder}</p></div>`}</div>`;
}

function noticeDetail(screen) {
  const item = noticeItem(screen.key);
  if (!item) return `${header(copy.notice.details)}<p class="empty">${copy.notice.gone}</p>`;
  const source = notices.inbox.sources[item.source];
  return `${header(copy.notice.details)}<div class="detail notice-detail">
    <div class="notice-top">${senderIcon(source)}<b class="clip">${escapeText(source.name)}</b><time>${noticeTime(item.at)}</time></div>
    ${notices.prefs.preview
      ? `<h2>${escapeText(item.title || copy.notice.details)}</h2><p>${escapeText(item.body)}</p>`
      : `<p>${copy.notice.hiddenHint}</p>`}
    ${notices.dismissFailed ? `<p class="warning">${copy.notice.failed}</p>` : ''}
    ${screen.confirm
      ? `<p>${copy.notice.confirm}</p>
        <div class="actions"><button class="chip" data-action="cancelDismiss">${copy.notice.cancel}</button>
        <button class="chip danger" data-action="dismiss">${copy.notice.remove}</button></div>`
      : `<div class="actions"><button data-action="notificationSettings" class="chip">${copy.notice.settings}</button>
        <button class="chip" data-action="confirmDismiss">${copy.notice.dismiss}</button></div>`}
    </div>`;
}

function renderNotices(screen) {
  if (screen.view === 'notice') return noticeDetail(screen);
  if (screen.view === 'senders') return sendersView();
  if (screen.view === 'notificationSettings') return notificationSettings();
  return noticeList(screen);
}

function notificationClick(button) {
  const {action,notify,sender,mode,duration,notice,group} = button.dataset;
  const screen = current();
  if (noticeViews.includes(action)) {
    screens.push({view:action, focus:focusKey()});
    render('[data-action=back]',true);
  } else if (notice && noticeItem(notice)) {
    screens.push({view:'notice', key:notice, focus:focusKey()});
    render('[data-action=back]',true);
    askNotifications('read',{key:notice});
  } else if (group) {
    screen.group = screen.group===group ? null : group;
    render(focusKey());
  } else if (notify) {
    const args = ['merge','preview','quiet'].includes(notify) ? {on:button.getAttribute('aria-checked')!=='true'} : {};
    askNotifications(notify,args);
  } else if (sender) {
    askNotifications('app',{key:sender,on:button.getAttribute('aria-checked')!=='true'});
  } else if (mode) {
    askNotifications('whitelist',{on:mode==='selected'});
  } else if (duration) {
    askNotifications('duration',{seconds:Number(duration)});
  } else if (action==='confirmDismiss' || action==='cancelDismiss') {
    screen.confirm = action==='confirmDismiss';
    render(screen.confirm ? '[data-action=cancelDismiss]' : '[data-action=confirmDismiss]');
  } else if (action==='dismiss' && screen.confirm) {
    screen.confirm=false;
    askNotifications('dismiss',{key:screen.key});
    render('[data-action=back]');
  } else return false;
  return true;
}
