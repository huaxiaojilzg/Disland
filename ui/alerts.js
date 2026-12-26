'use strict';

// The host only supplies display data. All commands are checked against the
// current native snapshot again before any Windows notification is removed.
let notices = {
  prefs:{enabled:false, preview:false, merge:true, followQuiet:true, seconds:4, whitelist:false, allowed:[]},
  status:'off', inbox:{items:[], sources:{}}, quiet:null
};
const noticeViews = ['notifications','notice','senders','notificationSettings'];
const notificationCount = () => notices.inbox.items.filter(n => n.unread).length;
const askNotifications = (kind, extra={}) => send({type:'notification',command:{kind,...extra}});
const noticeItem = key => notices.inbox.items.find(n => n.key === key);
const previewText = n => notices.prefs.preview && (n.title || n.body);
const noSelectedApps = () => notices.prefs.whitelist && notices.prefs.allowed?.length === 0;
const removalFailed = key => notices.dismissFailed?.includes(key);
const removing = key => notices.dismissing?.includes(key);
let inspectRequest = 0;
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
  return board && !board.demo && !captureState.active && !drag && !document.hidden && current().view === 'compact' && areaHeight >= 180;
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

// Keep one-off text on the requesting detail only. A late reply must not
// reveal or mark a message after leaving and reopening the same row.
function concealNotice() {
  const screen = current();
  if (screen.view !== 'notice' || (!screen.inspection && !screen.confirm)) return false;
  screen.confirm = false;
  if (screen.inspection) {
    delete screen.inspection;
    askNotifications('conceal');
  }
  return true;
}

function inspected(one) {
  const screen = current();
  const item = noticeItem(one.key);
  if (!item || document.hidden || notices.prefs.preview || screen.view !== 'notice' ||
      screen.key !== one.key || !screen.inspection?.loading || screen.inspection.request !== one.request) return;
  screen.inspection = one;
  render('[data-action=concealNotice]');
  if (item.unread && (one.title || one.body)) askNotifications('read',{key:one.key});
}

function notifications(next, keys=[]) {
  const old = notices;
  const screen = current();
  const before = noticeItem(screen.key);
  notices = next;
  if (screen.view === 'notice') {
    const item = noticeItem(screen.key);
    if (screen.removing && !item && next.prefs.enabled && ['live','polling'].includes(next.status)) screen.removed = true;
    if (!item || old.prefs.preview !== next.prefs.preview || before?.version !== item.version ||
        before?.title !== item.title || before?.body !== item.body || (screen.removing && removalFailed(screen.key))) {
      concealNotice();
    }
    if (!removing(screen.key)) screen.removing = false;
  }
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
    let focus = document.hasFocus() ? focusKey() : undefined;
    if (focus && screen.view === 'notificationSettings' && next.status !== old.status) {
      if (next.status === 'requesting') focus = '[data-notify=cancelRequest]';
      else if (old.status === 'requesting') focus = next.prefs.enabled ? '[data-notify=disable]' : '[data-notify=enable]';
    }
    render(focus);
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
  if (notices.status === 'requesting') message = copy.notice.awaiting;
  return `<p class="notice-info">${message}</p>${!notices.prefs.enabled ?
    `<p id="preview-effect" class="notice-info${notices.prefs.preview?' privacy-warning':''}">${notices.prefs.preview?copy.notice.previewOn:copy.notice.previewOff}</p>` : ''}`;
}

function notificationSettings() {
  const p = notices.prefs;
  const row = (kind, title, text, on, symbol) =>
    `<button class="option" data-notify="${kind}" role="switch" aria-label="${title}" aria-checked="${on}"
      aria-describedby="notify-${kind}${kind==='enable'?' preview-effect':''}">
    <span class="option-symbol">${icon(symbol)}</span><span>${title}<small id="notify-${kind}">${text}</small></span>
    <span class="switch" aria-hidden="true"></span></button>`;
  const awaiting = notices.status === 'requesting';
  const syncHint = notices.status === 'polling' ? copy.notice.pollingHint :
    notices.packaged === false && ['off','unavailable'].includes(notices.status) ? copy.notice.compat : '';
  const times = [2,4,6,8].map(n =>
    `<button data-duration="${n}" aria-pressed="${p.seconds===n}">${copy.notice.seconds(n)}</button>`).join('');
  return `${header(`<span class="brand">${copy.notice.settings}</span>`)}
    <div class="notice-scroll">
    ${!p.enabled && !awaiting ? noticeIntro() : ''}
    <div class="options">
      ${awaiting ? `<div class="access-pending"><span role="status">${noticeStatus()}</span>
        <button data-notify="cancelRequest" class="chip">${copy.notice.cancelRequest}</button></div>` :
        row(p.enabled ? 'disable' : 'enable',copy.notice.enable,noticeStatus(),p.enabled,'bell')}
    </div>
    ${awaiting || notices.status==='interrupted' ? noticeIntro() : ''}
    ${syncHint ? `<p class="notice-info">${syncHint}</p>` : ''}
    <div class="options">
      ${row('preview',copy.notice.preview,copy.notice.previewHint,p.preview,'eye')}
      ${row('merge',copy.notice.merge,copy.notice.mergeHint,p.merge,'stack')}
      ${row('quiet',copy.notice.quietSwitch,copy.notice.quietHint,p.followQuiet,'moon')}
      <button class="option" data-action="senders"><span class="option-symbol">${icon('apps')}</span>
        <span>${copy.notice.apps}<small>${noSelectedApps() ? copy.notice.noneSelected : p.whitelist ? copy.notice.selectedHint : copy.notice.allHint}</small></span>${icon('arrow')}</button>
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
    <p class="notice-info">${noSelectedApps()?copy.notice.chooseHint:p.whitelist?copy.notice.newOff:copy.notice.newOn} ${copy.notice.appHint}</p>
    <div class="options notice-scroll">
    ${rows.join('') || `<p class="empty">${copy.notice.noApps}</p>`}</div>
    <button class="text-action" data-notify="resetApps">${copy.notice.reset}</button>`;
}

function noticeTime(at) {
  const date = new Date(at);
  const clock = date.toLocaleTimeString(board.locale,{hour:'2-digit',minute:'2-digit',second:'2-digit',hour12:false});
  return date.toDateString()===new Date().toDateString() ? clock : `${date.toLocaleDateString(board.locale,{month:'numeric',day:'numeric'})} ${clock}`;
}

function noticeHeader(title) {
  const manage = `<button class="icon" data-action="notificationSettings" aria-label="${copy.notice.settings}">${icon('gear')}</button>`;
  return header(`<span class="brand">${title}</span>`,manage);
}

function noticeList(screen) {
  const items = notices.inbox.items;
  const n = notificationCount();
  const top = noticeHeader(copy.notice.center);
  if (!notices.prefs.enabled) {
    return `${top}<div class="notice-intro"><span class="bell-large">${icon('bell')}</span>
      <strong>${copy.notice.state[notices.status]}</strong>${noticeIntro()}
      ${notices.status==='requesting' ? `<button data-notify="cancelRequest" class="chip">${copy.notice.cancelRequest}</button>` :
      `<button data-action="notificationSettings" class="chip">${copy.notice.setup}</button>`}</div>`;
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
    const state = removalFailed(item.key) ? copy.notice.failedShort : removing(item.key) ? copy.notice.removing : '';
    return `<button class="notice-row" data-notice="${escapeText(item.key)}">
      ${senderIcon(source)}
      <span class="notice-copy"><span class="notice-top"><b class="clip">${escapeText(source.name)}</b>
        ${item.unread ? `<i class="mark unread" aria-label="${copy.status.unread}"></i>`:''}
        <time>${noticeTime(item.at)}</time></span>
        <span class="clip">${state ? `<span class="warning">${state} · </span>` : ''}${escapeText(detail)}</span></span>${icon('arrow')}</button>`;
  };
  const entries = [...groups].map(([key, rows]) => {
    const open = screen.group === key;
    const count = rows.slice(1).filter(n => n.unread).length;
    const failed = rows.slice(1).some(n => removalFailed(n.key));
    return `<div class="notice-group">${renderRow(rows[0])}${open ? rows.slice(1).map(renderRow).join('') : ''}
      ${rows.length>1 ? `<button class="group-more" data-group="${escapeText(key)}" aria-expanded="${open}">
        ${open ? copy.collapse : copy.notice.more(rows.length-1,count)}${failed && !open ? ` · ${copy.notice.failedShort}` : ''}${icon(open?'up':'down')}</button>` : ''}</div>`;
  }).join('');
  const interrupted = notices.status === 'interrupted';
  const choose = !interrupted && noSelectedApps();
  return `${top}<div class="notice-tools"><span>${noticeStatus()}</span>
    ${n ? `<button data-notify="readAll">${copy.notice.readAll}</button>` : ''}
    <button data-notify="retry" aria-label="${copy.notice.refresh}">${icon('refresh')}</button></div>
    <div class="notice-scroll">${entries || `<div class="notice-intro">${icon('bell')}
      <strong>${interrupted?copy.notice.interruptedTitle:choose?copy.notice.noneSelected:copy.notice.empty}</strong>
      <p class="notice-info">${interrupted?copy.notice.reconnect:choose?copy.notice.chooseHint:notices.prefs.whitelist?copy.notice.selectedOnly:copy.notice.placeholder}</p>
      ${choose ? `<button class="chip" data-action="senders">${copy.notice.choose}</button>` : ''}</div>`}</div>`;
}

function reviewedText(screen) {
  const text = notices.prefs.preview ? noticeItem(screen.key) : screen.inspection;
  return text && (text.title || text.body) ? text : null;
}

function noticeDetail(screen) {
  const t = copy.notice;
  const item = noticeItem(screen.key);
  if (!item) return `${noticeHeader(t.details)}<p class="empty" role="status">${screen.removed ? t.removed : t.gone}</p>`;
  const source = notices.inbox.sources[item.source];
  const text = reviewedText(screen);
  const busy = removing(screen.key) || screen.removing;
  const hidden = !notices.prefs.preview && !screen.inspection;
  const loading = screen.inspection?.loading;
  const button = (action, label, style='', hint='') =>
    `<button class="chip ${style}" data-action="${action}"${hint ? ` aria-describedby="${hint}"` : ''}>${label}</button>`;
  let actions = '';
  if (busy) {
    actions = `<p role="status">${t.removing}</p>`;
  } else if (loading) {
    actions = button('concealNotice',t.cancel);
  } else if (text && screen.confirm) {
    actions = `<p id="confirm-notice">${t.confirm}</p><div class="actions">
      ${button('cancelDismiss',t.cancel,'','confirm-notice')}
      ${button('dismiss',t.remove,'danger','confirm-notice')}</div>`;
  } else {
    actions = `<div class="actions">
      ${hidden ? button('inspect',t.inspect,'launch','hidden-notice') : ''}
      ${!text && item.unread ? button('readNotice',t.read) : ''}
      ${screen.inspection ? button('concealNotice',text?t.conceal:t.cancel) : ''}
      ${text ? button('confirmDismiss',t.dismiss) : ''}</div>`;
  }
  return `${noticeHeader(t.details)}<div class="detail notice-detail">
    <div class="notice-top">${senderIcon(source)}<b class="clip">${escapeText(source.name)}</b><time>${noticeTime(item.at)}</time></div>
    <div class="notice-state">${item.unread ? copy.status.unread : copy.status.read}${text && screen.inspection ? ' · '+t.temporary : ''}</div>
    ${text
      ? `${text.title ? `<h2>${escapeText(text.title)}</h2>` : ''}<p>${escapeText(text.body)}</p>`
      : `<p id="hidden-notice" role="status">${loading?t.inspecting:hidden?(item.unread?t.hiddenHint:t.hiddenRead):t.noReview}</p>`}
    ${removalFailed(item.key) && !busy ? `<p class="warning" role="alert">${t.failed}</p>` : ''}
    ${actions}</div>`;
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
    concealNotice();
    screens.push({view:action, focus:focusKey()});
    render('[data-action=back]',true);
  } else if (notice && noticeItem(notice)) {
    screens.push({view:'notice', key:notice, focus:focusKey()});
    render('[data-action=back]',true);
    if (previewText(noticeItem(notice)) && noticeItem(notice).unread) askNotifications('read',{key:notice});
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
  } else if (action==='inspect' && screen.view==='notice' && !notices.prefs.preview) {
    screen.inspection = {request:++inspectRequest,loading:true};
    render('[data-action=concealNotice]');
    askNotifications('inspect',{key:screen.key,request:inspectRequest});
  } else if (action==='concealNotice') {
    concealNotice();
    render('[data-action=inspect]');
  } else if (action==='readNotice') {
    askNotifications('read',{key:screen.key});
  } else if ((action==='confirmDismiss' || action==='cancelDismiss') && reviewedText(screen)) {
    screen.confirm = action==='confirmDismiss';
    render(screen.confirm ? '[data-action=cancelDismiss]' : '[data-action=confirmDismiss]');
    island.querySelector('.notice-detail .actions')?.scrollIntoView({block:'nearest'});
  } else if (action==='dismiss' && screen.confirm && reviewedText(screen) && !removing(screen.key)) {
    screen.confirm = false;
    screen.removing = true;
    askNotifications('dismiss',{key:screen.key,version:noticeItem(screen.key).version,request:screen.inspection?.request});
    render('[data-action=back]');
  } else return false;
  return true;
}
