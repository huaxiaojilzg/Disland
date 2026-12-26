'use strict';

// Static artwork, shared by the native client and the offline design demo.
// No task content is inserted into this template.
document.body.insertAdjacentHTML('beforeend', `
  <!-- One source for the small sticker and its native hit-test outline. -->
  <svg class="artwork" aria-hidden="true" width="0" height="0" xmlns="http://www.w3.org/2000/svg">
    <defs>
      <path id="cat-shape" d="M2 19Q2 15 5 12L6 4Q7 0 10 2L17 8
        Q17 4 22 4Q27 4 27 8L34 2Q38 0 38.5 5L39 12
        Q43 16 42 23Q42 27 38 30Q44 29 43 34Q42 40 33 39
        Q31 44 26 43L22 41Q15 45 12 41Q9 39 10 32Q1 29 2 19Z"/>
      <g id="cat-face">
        <path fill="#38364a" d="m8 11 1-6 5 5zm22-1 5-5 1 6z"/>
        <g class="eyes">
          <ellipse fill="#28e4ff" cx="14" cy="19" rx="2.6" ry="3.9"/>
          <ellipse fill="#60faab" cx="30" cy="19" rx="2.6" ry="3.9"/>
          <path d="M13.3 17.5h.3m15.6 0h.3" stroke="#f7ffff" stroke-width="1.25"/>
        </g>
        <g fill="none" stroke="#fff6dc" stroke-width="1.45">
          <path d="m5.5 19.5 3.3.7m-3 3 3-.6m29.7-3.1-3.3.7m3 3-3-.6"/>
          <path stroke="#fff" d="M19 21.3q.6 2.9 3 .5q2.4 2.4 3-.5"/>
        </g>
      </g>
      <g id="paw" fill="currentColor" stroke="none">
        <path d="M4 16c0-3 5-8 8-8s8 5 8 8c0 5-5 3-8 3S4 21 4 16Z"/>
        <ellipse cx="4" cy="9" rx="2.2" ry="3" transform="rotate(-23 4 9)"/>
        <ellipse cx="20" cy="9" rx="2.2" ry="3" transform="rotate(23 20 9)"/>
        <ellipse cx="9" cy="5" rx="2.1" ry="3"/>
        <ellipse cx="15" cy="5" rx="2.1" ry="3"/>
      </g>
    </defs>
  </svg>
  <button id="tether" hidden aria-controls="island">
    <span class="cord" aria-hidden="true"></span>
    <svg class="kitten" aria-hidden="true" viewBox="0 0 44 44">
      <use href="#cat-shape" fill="#11111b" stroke="#cbc8ed" stroke-width="1.8"/>
      <path fill="#35354b" d="M13 30Q22 34 32 30L32 35Q38 37 40 33Q38 38 32 37Q30 31 27 36Q22 39 17 36Q14 34 12 37Z"/>
      <path fill="none" stroke="#8582a3" stroke-width="1" d="M14 37v2m2-2v2m11-2v2m2-2v2"/>
      <path fill="#7bedce" d="M14 29q8 2 16 0v1q-8 3-16 0z"/>
      <circle cx="22" cy="32" r="1.8" fill="#ffe7ac"/>
      <path d="M22 4v5" stroke="#e3deff" stroke-width="3"/>
      <path d="M16 9Q16 4 20 5Q22 6 20 9m8 0Q28 4 24 5Q22 6 24 9" fill="#292938" stroke="#8380a2" stroke-width="1.2"/>
      <use class="kitten-face" href="#cat-face"/>
      <path class="happy" d="M11 20q3-5 6 0m10 0q3-5 6 0" stroke="url(#eye-shine)" fill="none" stroke-width="2"/>
      <linearGradient id="eye-shine"><stop stop-color="#28e4ff"/><stop offset="1" stop-color="#60faab"/></linearGradient>
    </svg>
  </button>
  <div id="greeting" role="status" aria-live="polite" hidden>
    <div class="parade">
      <svg class="runner" viewBox="0 0 70 46" aria-hidden="true">
        <g fill="#10101a" stroke="#abace0" stroke-width="1.4">
          <path class="tail" d="M22 35Q4 37 3 20C2 13 10 12 10 19Q9 29 24 28Z"/>
          <path class="hind" d="M18 31 8 40Q7 44 13 43L25 37Z"/>
          <path class="front" d="M35 33 46 42Q51 44 50 40L43 31Z"/>
          <path d="M19 39Q11 35 17 25Q23 19 37 22L50 29Q46 41 38 39Z"/>
          <path class="front" d="M28 35 24 41Q23 44 30 43L36 37"/>
          <path class="wave" d="M47 31Q55 36 59 29C65 19 71 27 65 34Q58 43 46 38"/>
          <g class="bob">
            <path d="M25 20Q24 15 28 11L29 4Q30 0 33 2L39 7Q45 5 51 7L58 2Q61 0 62 5L63 12Q70 23 61 28Q45 34 29 28Q25 26 25 20Z"/>
            <use href="#cat-face" transform="translate(23 0)" stroke="none"/>
          </g>
        </g>
      </svg>
      <span class="greet-copy"></span>
      <svg class="print" aria-hidden="true" viewBox="0 0 24 24"><use href="#paw"/></svg>
    </div>
  </div>
`);
const tether = document.querySelector('#tether');
const greeting = document.querySelector('#greeting');

// Keep one capture target and a constant native surface throughout a pull.
const PULL_THRESHOLD = 32;
const REST = 62;
const TRAVEL = 72;
let maxStretch = TRAVEL;
let areaHeight = 700;
let drag = null;
let stretch = 0;
let frame = 0;
let greetingTimer = 0;
let greetingCount = 0;
let lastGreeting = -Infinity;

function canShowTether() {
  return !board?.hideTether && areaHeight >= (current().view === 'compact' ? 150 : 350);
}

function setHandle() {
  const compact = current().view === 'compact';
  tether.hidden = !canShowTether();
  tether.setAttribute('aria-expanded',String(!compact));
  tether.setAttribute('aria-label',compact ? copy.pull : copy.push);
  tether.title = compact ? copy.pullHint : copy.pushHint;
  const available = Math.max(1, areaHeight - (tether.hidden ? 0 : REST));
  root.style.setProperty('--height',available+'px');
  root.classList.toggle('short',available < 320);
}

function endGreeting() {
  clearTimeout(greetingTimer);
  greetingTimer = 0;
  greeting.hidden = true;
  greetingCount = 0;
}

function updateGreeting() {
  greeting.querySelector('.greet-copy').textContent = copy.greet(greetingCount);
}

function greet(count) {
  if (!count || board.demo || captureState.active || board.muteGreeting || drag || !flash.hidden ||
      document.hidden || current().view !== 'compact' || areaHeight < 180) return;
  // Consecutive completions update the same badge, never queue a parade.
  const now = performance.now();
  if (greeting.hidden && now - lastGreeting < 6000) return;
  greetingCount += count;
  updateGreeting();
  if (!greeting.hidden) return;
  lastGreeting = now;
  greeting.hidden = false;
  greetingTimer = setTimeout(() => {
    greetingTimer = 0;
    // The cord is anchored to the panel's lower edge. Do not move the
    // anchor underneath an active pointer when the greeting expires.
    if (!drag) { endGreeting(); measure(); }
  }, 2000);
  measure();
}

function setStretch(value) {
  stretch = Math.min(maxStretch, Math.max(0, Math.round(value)));
  tether.style.height = (REST + stretch) + 'px';
}

function atRest() {
  setStretch(0);
  // Give the compositor a frame at the resting position before restoring
  // the narrow hit mask. A new pointerdown can interrupt either callback.
  frame = requestAnimationFrame(() => {
    frame = requestAnimationFrame(() => { frame = 0; measure(); });
  });
}

function cancelPull(rebound=false) {
  if (!drag && !frame) return;
  const held = drag;
  const distance = stretch;
  drag = null;
  if (held && tether.hasPointerCapture(held.id)) tether.releasePointerCapture(held.id);
  cancelAnimationFrame(frame);
  tether.classList.remove('pulling','armed');
  if (!flash.hidden && !flashTimer) silence();
  if (deferredNotices) notifications(notices);
  if (!greeting.hidden && !greetingTimer) endGreeting();
  if (rebound === true && distance > 0 && !pending &&
      !matchMedia('(prefers-reduced-motion:reduce)').matches) {
    const start = performance.now();
    function retract(now) {
      const remaining = Math.min(1, Math.max(0, 1 - (now-start)/140));
      setStretch(distance*remaining*remaining);
      if (stretch) frame = requestAnimationFrame(retract);
      else atRest();
    }
    frame = requestAnimationFrame(retract);
    return;
  }
  atRest();
  if (pending) receive(pending);
}

tether.addEventListener('pointerdown', e => {
  if (!e.isPrimary || e.button !== 0 || drag || !board || opening) return;
  cancelAnimationFrame(frame);
  frame = 0;
  tether.setPointerCapture(e.pointerId);
  drag = {id:e.pointerId, x:e.screenX, y:e.screenY, origin:stretch, compact:current().view === 'compact', moved:false};
  tether.classList.add('pulling');
  measure();
});

function motion(e) {
  const dy = e.screenY - drag.y;
  const dx = Math.abs(e.screenX - drag.x);
  if (Math.abs(dy) >= 5 || dx >= 5) drag.moved = true;
  const distance = drag.compact ? dy : -dy;
  return {dy, armed:distance >= PULL_THRESHOLD && distance >= dx};
}

tether.addEventListener('pointermove', e => {
  if (!drag || e.pointerId !== drag.id) return;
  const {dy,armed} = motion(e);
  // No native layout IPC on move. Both pieces are drawn in the same frame.
  setStretch(drag.origin + dy);
  tether.classList.toggle('armed',armed);
});

function toggleWithCat() {
  if (opening || !board) return;
  const keyboard = tether.matches(':focus-visible');
  rootView(current().view === 'compact' ? 'overview' : 'compact', !keyboard);
  if (keyboard && !tether.hidden) tether.focus({preventScroll:true});
}

tether.addEventListener('pointerup', e => {
  if (!drag || e.pointerId !== drag.id) return;
  const {armed} = motion(e);
  const toggle = !drag.moved || armed;
  cancelPull(!toggle);
  if (toggle) toggleWithCat();
});
for (const name of ['lostpointercapture','pointercancel']) {
  tether.addEventListener(name, e => { if (drag?.id === e.pointerId) cancelPull(); });
}
// Native buttons also get a synthetic click on Enter, Space and UI Automation
// Invoke. Pointer activation has already been handled at release.
tether.addEventListener('click', e => { if (e.detail === 0 && !drag) toggleWithCat(); });
// On the first press WebView2 can transfer focus to the host and back
// before pointerup. Only abandon this particular pull on a lasting blur.
// Temporary title visibility has its own immediate blur handler.
window.addEventListener('blur', () => {
  const held = drag;
  if (held) setTimeout(() => {
    if (drag === held && !document.hasFocus()) cancelPull();
  }, 100);
});

function kittenOutline() {
  const shape = document.querySelector('#cat-shape');
  const length = shape.getTotalLength();
  return Array.from({length:80}, (_,i) => {
    const p = shape.getPointAtLength(i*length/80);
    return [Math.round(p.x), Math.round(p.y)];
  });
}
