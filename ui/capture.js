// Capture preferences and commands.
'use strict';

// The native side owns all frames, file dialogs and pin windows. These are
// the only fields the page needs to display and edit capture preferences.
let captureState = {
  prefs:{shortcut:null,delay:0,excludeHistory:true,showButton:true},
  pins:0,registered:false,conflict:false,active:false
};
let recordingShortcut = false;

function shortcutName(key) {
  if (!key) return copy.capture.off;
  const name = key.key>=112 ? 'F'+(key.key-111) : String.fromCharCode(key.key);
  return [key.ctrl && 'Ctrl',key.alt && 'Alt',key.shift && 'Shift',name].filter(Boolean).join(' + ');
}

function captureSummary() {
  const {pins,registered,prefs} = captureState;
  const labels = [pins && copy.capture.pins(pins),registered && shortcutName(prefs.shortcut)];
  return labels.filter(Boolean).join(' · ') || copy.capture.hint;
}

function captureButton() {
  if (!captureState.prefs.showButton) return '';
  const label=copy.capture.name;
  return `<button class="icon snap" data-capture="region" aria-label="${label}" title="${label}">${icon('capture')}</button>`;
}

function focusCapture() {
  const snap=content.querySelector('.snap');
  const target=snap?.offsetWidth ? snap : content.querySelector('.notice-nav, [data-action=more]');
  target?.focus({preventScroll:true});
}

function captureView() {
  const t=copy.capture;
  const option=(name,symbol)=>`<button class="option" role="switch" data-capture="${name}"
    aria-label="${t[name]}" aria-describedby="${name}-hint">
    <span class="option-symbol">${icon(symbol)}</span>
    <span>${t[name]}<small id="${name}-hint">${t[name+'Hint']}</small></span>
    <span class="switch" aria-hidden="true"></span></button>`;
  return `${header(`<span class="brand">${t.title}</span>`)}
    <div class="notice-scroll capture-scroll">
      <div class="capture-actions">
        <button data-capture="region">${icon('capture')}${t.region}</button>
        <button data-capture="screen">${icon('monitor')}${t.screen}</button>
      </div>
      <div class="capture-keys">
        ${[['clipCopy','Enter'],['save','Ctrl + S'],['pin','Ctrl + T']].map(([name,key])=>
          `<span>${icon(name)}${t[name]}<kbd>${key}</kbd></span>`).join('')}
      </div>
      <div class="option-label" id="delay-title">${t.delay}</div>
      <div class="filters" role="group" aria-labelledby="delay-title">
        ${[0,3,5].map(n=>`<button data-delay="${n}">${n?t.seconds(n):t.now}</button>`).join('')}
      </div>
      <div class="options capture-shortcut">
        <div class="capture-row">
          <span>${t.shortcut}</span>
          <button data-capture="record" class="chip" aria-describedby="chord-info"></button>
          <button data-capture="clear">${t.clear}</button>
        </div>
        <p id="chord-info" class="notice-info" role="status"></p>
      </div>
      <div class="options">${option('showButton','capture')}${option('excludeHistory','stack')}</div>
      <div id="pin-actions">
        <div class="option-label" id="pin-count"></div>
        <div class="capture-actions">
          ${[['show','eye'],['hide','hide'],['recover','pointer'],['closeAll','close']].map(([id,symbol])=>
            `<button data-capture="${id}">${icon(symbol)}${t[id]}</button>`).join('')}
        </div>
      </div>
      <p class="notice-info capture-privacy">${t.privacy}</p>
      <div class="save-error" role="status" hidden>${copy.saveFailed}</div>
    </div>`;
}

function renderCapture(screen) {
  if (!content.querySelector('#chord-info') || screen.locale!==board.locale) {
    recordingShortcut=false;
    content.innerHTML=captureView();
    screen.locale=board.locale;
  }
  const {prefs,pins,conflict,registered}=captureState;
  const t=copy.capture;
  for (const b of content.querySelectorAll('[data-delay]')) {
    b.setAttribute('aria-pressed',String(Number(b.dataset.delay)===prefs.delay));
  }
  for (const b of content.querySelectorAll('[data-capture][role=switch]')) {
    b.setAttribute('aria-checked',String(prefs[b.dataset.capture]));
  }
  const record=content.querySelector('[data-capture=record]');
  record.textContent=recordingShortcut ? t.press : prefs.shortcut ? shortcutName(prefs.shortcut) : t.record;
  record.setAttribute('aria-pressed',String(recordingShortcut));
  content.querySelector('[data-capture=clear]').hidden=!prefs.shortcut && !conflict;
  const info=content.querySelector('#chord-info');
  info.classList.toggle('conflict',!recordingShortcut && conflict);
  info.textContent=recordingShortcut ? t.chord : conflict ? t.conflict+(registered?' '+t.active:'') :
    registered ? '' : t.off+' · '+t.chord;
  info.hidden=!info.textContent;
  content.querySelector('#pin-count').textContent=t.pins(pins);
  content.querySelector('#pin-actions .capture-actions').hidden=!pins;
  content.querySelector('.save-error').hidden=!board.storage;
}

function capture(next) {
  const old=captureState;
  captureState=next;
  if (next.active) {
    recordingShortcut=false;
    if (revealing || requestedReveal) {
      stopReveal();
      render();
    }
    silence();
  }
  if (!board || board.demo) return;
  const screen=current();
  if (screen.view==='settings') {
    content.querySelector('#capture-status').textContent=captureSummary();
  } else if (screen.view==='captureSettings') {
    renderCapture(screen);
  } else if (screen.view==='overview' && old.prefs.showButton!==next.prefs.showButton) {
    render(document.hasFocus()?focusKey():undefined);
  }
  measure();
}

function captureClick(button) {
  const {action,capture:kind,delay}=button.dataset;
  if (action==='captureSettings') {
    screens.push({view:'captureSettings',focus:'[data-action=captureSettings]'});
    render('[data-action=back]',true);
  } else if (delay!=null) {
    send({type:'capture',command:{kind:'delay',seconds:Number(delay)}});
  } else if (kind==='record') {
    recordingShortcut=!recordingShortcut;
    renderCapture(current());
  } else if (kind==='clear') {
    send({type:'capture',command:{kind:'shortcut',shortcut:null}});
    content.querySelector('[data-capture=record]').focus();
  } else if (kind==='excludeHistory' || kind==='showButton') {
    send({type:'capture',command:{kind,on:!captureState.prefs[kind]}});
  } else if (kind) {
    send({type:'capture',command:{kind}});
  } else return false;
  return true;
}

function captureKey(event) {
  if (!recordingShortcut) return false;
  if (event.key==='Tab') return false;
  event.preventDefault();
  if (event.key==='Escape') {
    recordingShortcut=false;
    renderCapture(current());
    return true;
  }
  const {ctrlKey:ctrl,altKey:alt,shiftKey:shift,code}=event;
  if (event.repeat || event.metaKey || !(ctrl||alt)) return true;
  const key=/^(Key[A-Z]|Digit[0-9])$/.test(code) ? code.charCodeAt(code.length-1) :
    /^F([1-9]|10|11)$/.test(code) ? 111+Number(code.slice(1)) : 0;
  if (key) {
    recordingShortcut=false;
    send({type:'capture',command:{kind:'shortcut',shortcut:{ctrl,alt,shift,key}}});
    renderCapture(current());
  }
  return true;
}

document.addEventListener('focusout', event=>{
  if (recordingShortcut && event.target.matches('[data-capture=record]')) {
    recordingShortcut=false;
    if (current().view==='captureSettings' && content.contains(event.target)) renderCapture(current());
  }
});
