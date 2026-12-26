'use strict';

// Display only fixed strings and counts in diagnostics. Even when titles are
// allowed in the task views, the summary contains no task or notification text.
function connection() {
  const r = board.report;
  if (board.health === 'offline') {
    if (r.directory === 'missing') return product.directoryMissing;
    if (r.directory === 'denied') return product.directoryDenied;
    return product.directoryError;
  }
  if (board.health === 'partial') {
    if (r.records.unknown) return product.unknownLog;
    if (r.records.malformed) return product.malformedLog;
    if (r.unreadable) return product.unreadableLog;
    return product.indexError;
  }
  if (r.index === 'missing' && board.tasks.length) return product.indexMissing;
  if (r.unnamed) return product.unnamed;
  return '';
}

function issueText() {
  const source = board.health === 'offline' ?
    (board.tasks.length ? product.lastTasks : product.checkSource) : connection();
  return [source, board.storage && copy.saveFailed].filter(Boolean).join(' · ');
}

function warningBar() {
  const issue = issueText();
  if (!issue) return '';
  const synced = board.lastSync && new Date(board.lastSync);
  const stamp = synced && (synced.toDateString()===new Date().toDateString() ?
    synced.toLocaleTimeString(board.locale) : synced.toLocaleString(board.locale));
  const stale = board.health === 'offline' && board.tasks.length;
  const last = stamp ? ' · '+(stale ? '' : copy.lastSync+' ')+stamp : '';
  const help = board.health === 'offline' ? `<small>${product.offlineHelp}</small>` : '';
  return `<div class="issue" role="status"><span>${issue}${last}${help}</span>
    <button class="chip" data-action="diagnose">${product.diagnose}</button>
    <button class="chip" data-action="refresh">${copy.retry}</button></div>`;
}

function idleText() {
  if (board.health === 'offline') return product.checkSource;
  if (board.health === 'partial' && !board.tasks.length) return product.partialEmpty;
  if (board.tasks.some(t => t.snoozed)) return product.snoozedEmpty;
  const history = board.tasks.filter(t => t.previous && t.keptUnread).length;
  if (history) return copy.reminders(history);
  if (board.tasks.length) return product.caughtUp;
  if (board.report.records.unfinished) return product.waiting;
  return board.report.logs ? product.noTask : product.noLogs;
}

function introView() {
  return `<div class="bar">${brand()}<span class="stretch"></span>${settings()}${collapse()}</div>
    <section class="support intro"><h2>${product.intro}</h2>
    <p>${product.about}</p><p>${product.sharing}</p>
    <div class="actions"><button class="chip primary" data-action="countsOnly">${product.counts}</button>
    <button class="chip" data-action="showTitles">${product.show}</button>
    <button class="quiet" data-action="demo">${product.demo}</button></div></section>
    ${warningBar()}${!issueText() && !board.tasks.length ? `<div class="footnote">${idleText()}</div>` : ''}`;
}

function emptyView() {
  if (board.tasks.some(t => t.snoozed)) {
    return `<section class="support"><strong>${product.snoozedEmpty}</strong><p>${product.snoozedHelp}</p>
      <div class="actions"><button class="chip primary" data-list="hidden">${product.hiddenTasks}</button></div></section>`;
  }
  if (board.health === 'offline') {
    return `<button class="quiet" data-action="demo">${product.demo}</button>`;
  }
  const help = board.health === 'partial' ? product.partialHelp :
    board.tasks.length ? product.historyHelp : product.startHelp;
  return `<section class="support"><strong>${idleText()}</strong><p>${help}</p>
    <div class="actions"><button class="chip" data-action="demo">${product.demo}</button>
    ${issueText() ? '' : `<button class="quiet" data-action="refresh">${copy.retry}</button>
      <button class="quiet" data-action="diagnose">${product.checkConnection}</button>`}
    </div></section>`;
}

function demoView() {
  const state = current().example || 0;
  const exit = `<button class="chip" data-action="exitDemo">${product.exitDemo}</button>`;
  if (state === 2) {
    return `${header(`<span class="brand">${product.demoTitle}</span>`)}
      <div class="detail"><h2>${product.sampleA}</h2>
      <span class="inline read">${mark('read')}${copy.phase.completed} · ${copy.status.read}</span>
      <p>${product.sampleSummary}</p><div class="actions">
      <button class="chip primary" data-action="simulate">${product.repeat}</button>${exit}</div></div>`;
  }
  const action = state===0 ? product.simulate : state===1 ? product.sampleResult : product.repeat;
  const kind = state===0 ? 'running' : state===1 ? 'unread' : 'read';
  const label = (state ? copy.phase.completed+' · ' : '') + copy.status[kind];
  return `<div class="bar">${icon('paw')} ${product.demoTitle}<span class="stretch"></span>${collapse()}</div>
    <section class="support"><div class="sample-row"><strong>${product.sampleA}</strong><span class="inline ${kind}">${mark(kind)}${label}</span></div>
    <div class="sample-row"><strong>${product.sampleB}</strong><span class="warning">${copy.phase.interrupted} · ${copy.status.read}</span></div>
    <p>${product.demoNote}</p>
    <div class="actions"><button class="chip primary" data-action="simulate">${action}</button>
    ${exit}</div></section>`;
}

function counters(entries) {
  return entries.map(([label,n]) => label+' '+(Number.isSafeInteger(n) && n >= 0 ? n : 0)).join(' · ');
}

function recordSummary(a) {
  return counters([[product.unknownCount,a.unknown],[product.badCount,a.malformed],
    [product.largeCount,a.oversized],[product.writingCount,a.unfinished]]);
}

function checkRows(detail) {
  const {report:r, health, storage} = board;
  const a = r.records;
  const row = (name, value, hint, warning) => `<span class="check"><strong>${name}</strong>
    <span class="${warning?'warning':value===product.unchecked?'unchecked':''}">${value}</span>
    ${detail && hint ? `<small>${hint}</small>` : ''}</span>`;
  const offline = health === 'offline';
  const source = offline ? connection() : !detail ? product.connected :
    r.logs ? product.connected+' · '+product.logs+' '+r.logs : product.noRecords;
  const names = offline ? product.unchecked : r.index === 'missing' ? product.missingIndex :
    r.index === 'damaged' ? product.damagedIndex : r.index ? product.unreadable :
    r.unnamed ? product.noName+' '+r.unnamed : product.readable;
  const bad = a.unknown + a.malformed + r.unreadable;
  const records = offline ? product.unchecked : bad ? product.partial :
    a.unfinished ? product.incomplete : a.oversized ? product.skipped : r.logs ? product.ok : product.first;
  return row(product.directory,source,offline ? product.sourceHelp : '',offline) +
    row(product.index,names,!offline && (r.index || r.unnamed) ? product.indexHelp : '',!offline && (r.index || r.unnamed)) +
    row(product.log,records,offline ? '' : recordSummary(a)+' · '+product.unreadableCount+' '+r.unreadable+
      (a.oversized ? ' '+product.sizeHelp : '') +
      (a.unknown || a.malformed ? ' '+product.formatHelp : ''),bad && !offline) +
    row(product.config,storage ? product.unsaved : product.ok,product.advice[storage],storage);
}

function redactedSummary() {
  const {report:r, storage} = board;
  const issue = code => !code ? product.ok :
    (Object.hasOwn(product.issue,code) ? product.issue[code] : product.issue.unavailable);
  const version = document.querySelector('meta[name=version]')?.content;
  const offline = board.health === 'offline';
  return [
    'Disland ' + (/^\d+\.\d+\.\d+$/.test(version) ? version : product.localVersion) + ' · Windows',
    product.directory+' '+issue(r.directory)+' · '+product.index+' '+(offline?product.unchecked:issue(r.index))+' · '+product.config+' '+issue(storage),
    offline ? product.offline : counters([[product.logs,r.logs],[product.noName,r.unnamed],[product.unreadableCount,r.unreadable]]),
    offline ? '' : recordSummary(r.records),
    counters(['running','pending','unread'].map(k=>[copy.status[k], count(k)]))
  ].filter(Boolean).join('\n');
}

function recoveryText() {
  const result = board.recovery;
  if (result === 'reset') return product.resetOK;
  if (result === 'restored') return product.restoreOK;
  if (result?.failed) {
    if (['unsupported','damaged','missing'].includes(result.failed)) return product.noBackup;
    return product.recoveryFailed+' '+product.advice[result.failed];
  }
  return '';
}

function diagnosisView() {
  const report = `${header(`<span class="brand">${product.diagnostics}</span>`)}
    <section class="support checks">${checkRows(true)}</section>`;
  if (recovering) return report + `<div class="footnote" role="status">${product.recovering}</div>`;
  return report + `<div class="actions support-tools"><button class="chip primary" data-action="refresh">${product.recheck}</button>
    <button class="chip" data-action="preview">${product.preview}</button>
    <button class="quiet" data-action="demo">${product.demo}</button></div>
    <div class="footnote" role="status">${recoveryText() || (current().checked ? product.checked : product.localOnly)}</div>
    <div class="actions"><button class="quiet" data-action="reset">${product.reset}</button>
    ${board.backup ? `<button class="quiet" data-action="restore">${product.restore}</button>` : ''}</div>`;
}

function confirmView(restore) {
  const title = restore ? product.restoreLast : product.reset;
  const effect = restore ? product.restoreEffect : product.resetEffect;
  return `${header(`<span class="brand">${title}</span>`)}
    <section class="support"><p>${effect} ${product.scope}</p><p>${product.backupHelp}</p>
    <div class="actions"><button class="chip" data-action="cancel">${copy.notice.cancel}</button>
    <button class="chip warning" data-action="confirm">${restore ? product.confirmRestore : product.confirmReset}</button></div></section>`;
}

function previewView(summary) {
  return `${header(`<span class="brand">${product.summary}</span>`)}
    <section class="support"><p>${product.summaryHelp}</p>
    <textarea aria-label="${product.redacted}" rows="7" readonly spellcheck="false">${escapeText(summary)}</textarea>
    <div class="actions"><button class="chip primary" data-action="copy">${product.copy}</button>
    <button class="quiet" data-action="cancel">${copy.notice.cancel}</button><span role="status" class="copy-result"></span></div></section>`;
}

function copyPreview() {
  const area = content.querySelector('textarea');
  if (!area) return;
  area.focus();
  area.select();
  let copied = false;
  try { copied = document.execCommand('copy'); } catch {}
  content.querySelector('.copy-result').textContent = copied ? product.copied : product.manualCopy;
}
