'use strict';

const priorities = {volume:85, microphone:90, power:75, battery:100, network:65, bluetooth:60, usb:55};
const sources = Object.keys(priorities);
let systemPrefs = {followQuiet:true};
let readings = null;

function systemSummary() {
  const count = sources.filter(name=>systemPrefs[name]).length;
  return count ? copy.signals.count(count) : copy.signals.off;
}

function sensorDescription(name) {
  const t = copy.signals;
  if (name==='followQuiet') {
    if (systemPrefs.followQuiet && readings && readings.quiet !== false) {
      return readings.quiet ? t.quiet : t.unknown;
    }
    return t.hints.followQuiet;
  }
  if (!systemPrefs[name]) return t.hints[name];
  if (!readings) return t.checking;
  const {volume, microphone, power, network} = readings;
  switch (name) {
    case 'volume':
      return volume ? (volume.muted ? t.muted+' · ' : '')+volume.percent+'%' : t.unavailable;
    case 'microphone':
      return microphone == null ? t.unavailable : microphone ? t.muted : t.unmuted;
    case 'power':
      return power?.plugged == null ? t.unavailable : power.charging ? t.charging :
        power.plugged ? t.connected : power.percent == null ? t.unplugged : t.onBattery;
    case 'battery':
      return power?.percent == null ? t.unavailable : power.percent+'% · '+t.batteryHint;
    case 'network':
      return t.links[network] || t.unavailable;
    case 'bluetooth':
      if (readings.bluetooth == null) return t.radio[readings.bluetoothRadio] || t.unavailable;
      return readings.bluetooth ? t.devices(readings.bluetooth) : t.none;
    default:
      return readings[name] == null ? t.unavailable : readings[name] ? t.devices(readings[name]) : t.none;
  }
}

function systemView() {
  const t = copy.signals;
  const row = name => {
    const label = name==='followQuiet' ? t.labels[name] : t.alert(t.labels[name],name);
    return `<button class="option" role="switch" data-system="${name}"
      aria-label="${label}" aria-describedby="hint-${name}">
      <span class="option-symbol">${icon(name==='followQuiet'?'moon':name)}</span>
      <span>${label}<small id="hint-${name}"></small></span>
      <span class="switch" aria-hidden="true"></span></button>`;
  };
  return `${header(`<span class="brand">${t.title}</span>`)}
    <div class="notice-scroll status-scroll">
      <div class="status-intro"><p class="notice-info">${t.intro}</p>
        <button class="chip" data-system="all"></button>
      </div>
      <div class="options">${sources.map(row).join('')}</div>
      <div class="options">${row('followQuiet')}</div>
      <div class="save-error" role="status" hidden>${copy.saveFailed}</div>
    </div>`;
}

// Live volume changes must not replace the switch under the pointer or
// move keyboard focus while a user edits a different source.
function renderSystem(screen) {
  if (!content.querySelector('[data-system=all]') || screen.locale !== board.locale) {
    content.innerHTML = systemView();
    screen.locale = board.locale;
  }
  const some = sources.some(name=>systemPrefs[name]);
  for (const button of content.querySelectorAll('[data-system]')) {
    const name = button.dataset.system;
    if (name==='all') {
      const label = some ? copy.signals.disableAll : copy.signals.enableAll;
      if (button.textContent!==label) button.textContent = label;
    } else {
      const desc = button.querySelector('small');
      const value = sensorDescription(name);
      const text = name!=='followQuiet' && systemPrefs[name] && readings && value!==copy.signals.unavailable
        ? copy.signals.current(value) : value;
      if (desc.textContent!==text) desc.textContent = text;
      button.setAttribute('aria-checked',String(!!systemPrefs[name]));
    }
  }
  content.querySelector('.save-error').hidden = !board.storage;
}

function systemClick(button) {
  const {action,system} = button.dataset;
  if (action==='system') {
    screens.push({view:'system',focus:focusKey()});
    render('[data-action=back]',true);
  } else if (system) {
    const on = system==='all' ? !sources.some(key=>systemPrefs[key]) : !systemPrefs[system];
    send({type:'system', setting:system, on});
  } else return false;
  return true;
}

function system(prefs, snapshot, changes=[]) {
  systemPrefs = prefs;
  readings = snapshot;
  const quiet = prefs.followQuiet && snapshot?.quiet !== false;
  discardBanners(entry => {
    if (entry.type==='notice') return notices.prefs.followQuiet && snapshot?.quiet===true;
    if (!snapshot || quiet || !prefs[entry.kind]) return true;
    if (entry.kind==='battery') return snapshot.power?.plugged!==false ||
      snapshot.power.percent==null || snapshot.power.percent>20;
    return snapshot[entry.kind] == null;
  });
  if (!board || board.demo) return;
  if (current().view==='settings') {
    content.querySelector('#system-status').textContent = systemSummary();
  }
  if (current().view==='system') {
    renderSystem(current());
    measure();
  }
  if (quiet || !snapshot) return;
  for (const change of changes) {
    const kind = change.kind;
    if (!prefs[kind] || !priorities[kind]) continue;
    // A power reconnection supersedes any pending low-battery banner.
    queueFlash({type:'system', id:kind==='battery'?'power':kind, ...change,
      priority:priorities[kind], duration:kind==='volume'?1500:kind==='battery'?4500:2600});
  }
}

function systemMarkup({kind,added,removed}) {
  if (!systemPrefs[kind] || !readings || (systemPrefs.followQuiet && readings.quiet!==false)) return '';
  const t = copy.signals;
  const {volume,microphone,power} = readings;
  let symbol = kind, title = t.labels[kind], detail = sensorDescription(kind);
  let level = null;
  if (kind==='volume') {
    if (!volume) return '';
    level = volume.percent;
    title = volume.muted ? t.muted : title;
    if (volume.muted) symbol='muted';
  } else if (kind==='microphone') {
    title = microphone ? t.micOff : t.micOn;
    detail = t.hints.microphone;
  } else if (kind==='battery' || kind==='power') {
    if (kind==='battery' && (power?.percent==null || power.percent>20 || power.plugged!==false)) return '';
    title = kind==='battery' ? t.low : power?.plugged ? t.connected : t.unplugged;
    level = power?.percent;
    detail = power?.charging ? t.charging : t.labels.power;
  } else if (kind==='usb' || kind==='bluetooth') {
    const add = kind==='usb' ? t.added : t.paired;
    const remove = kind==='usb' ? t.removed : t.lost;
    detail = added && removed ? t.swap(added,removed) : added ? add(added) : remove(removed);
  }
  const meter = level==null ? '' : `<span class="level" aria-hidden="true"><i style="width:${level}%"></i></span>`;
  return `<button data-action="system" data-kind="${kind}" class="flash-row system-flash">
    <span class="option-symbol">${icon(symbol)}</span>
    <span class="flash-copy"><b class="clip">${escapeText(title)}</b>
      ${meter || `<span class="clip">${escapeText(detail)}</span>`}</span>
    ${meter ? `<span class="level-value">${level}%</span>` : icon('arrow')}</button>`;
}
