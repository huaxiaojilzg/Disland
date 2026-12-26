// Offline regression suite. It loads only the shipped UI with synthetic data.
'use strict';
const path = require('node:path');
const fs = require('node:fs');
const {pathToFileURL} = require('node:url');
const assert = require('node:assert/strict');
const {chromium} = require('../target/ui-tools/node_modules/playwright-core');
const demo = pathToFileURL(path.join(__dirname,'../docs/design/cat-island/demo.html')).href;
const output = path.join(__dirname,'../target/ui-smoke');
const errors = [];

async function open(browser, width, height, scale, locale='zh-CN') {
  const page = await browser.newPage({viewport:{width,height}, deviceScaleFactor:scale, reducedMotion:'reduce'});
  page.setDefaultTimeout(3500);
  page.on('pageerror', e => errors.push(e.message));
  page.on('console', m => { if (m.type()==='error') errors.push(m.text()); });
  await page.route(/^https?:/, route => route.abort());
  await page.goto(demo+'?lang='+locale);
  await page.waitForSelector('button.compact');
  await page.evaluate(([w,h]) => window.disland.setArea(w,h),[width,height]);
  return page;
}

// Keep replies under test control so they can arrive after navigation, a
// privacy change or the user clicking the same row for a second time.
async function notificationFlows(browser, locale) {
  const en = locale==='en';
  const page = await open(browser,740,690,1,locale);
  const click = selector => page.locator(selector).first().click();
  const action = name => click('[data-action="'+name+'"]');
  const body = () => page.locator('#island').innerText();
  const view = name => page.evaluate(name=>window.disland.rootView(name),name);
  const push = state => page.evaluate(state=>window.disland.notifications(state),state);
  const commands = () => page.evaluate(()=>window.requests);
  const last = async () => (await commands()).at(-1);
  const shot = name => page.locator('#island').screenshot({path:path.join(output,locale+'-'+name+'.png'),omitBackground:true});
  const checkHidden = async () => {
    assert.doesNotMatch(await page.locator('body').innerHTML(),/ONE_PRIVATE|TWO_PRIVATE/);
    assert.doesNotMatch(await page.locator('#island').ariaSnapshot(),/ONE_PRIVATE|TWO_PRIVATE/);
  };
  await page.evaluate(()=>{
    window.requests = [];
    window.ipc = {postMessage(raw) {
      const msg = JSON.parse(raw);
      if (msg.type==='notification') window.requests.push(msg.command);
    }};
  });
  const prefs = {enabled:false,preview:true,whitelist:false,allowed:[],merge:true,followQuiet:true,seconds:4};
  const state = {prefs,status:'off',quiet:false,packaged:true,inbox:{items:[],sources:{}},dismissFailed:[],dismissing:[]};
  await view('notificationSettings');
  for (const status of ['off','denied','cancelled','unavailable']) {
    await push({...state,status,packaged:false});
    assert.match(await body(),en?/Previews are on/:/接入后将显示标题和正文/);
    assert.equal(await page.locator('[data-notify=preview]').getAttribute('aria-checked'),'true');
    assert.equal(await page.locator('[data-notify=enable]').count(),1);
    assert.match(await page.locator('[data-notify=enable]').getAttribute('aria-describedby'),/preview-effect/);
    assert.ok(await page.locator('.notice-scroll').evaluate(el=>el.scrollHeight<=el.clientHeight+1),
      locale+' duration controls below the fold with '+status+' and previews enabled');
  }
  await shot('reconnect');
  await click('[data-notify=preview]');
  assert.deepEqual(await last(),{kind:'preview',on:false});
  prefs.preview = false;
  await push(state);
  assert.match(await body(),en?/will stay hidden/:/接入后将隐藏标题和正文/);
  await click('[data-notify=enable]');
  assert.deepEqual(await last(),{kind:'enable'});
  await push({...state,status:'requesting'});
  assert.match(await body(),en?/Waiting for Windows/:/等待 Windows 授权/);
  assert.equal(await page.locator('[data-notify=enable],[data-notify=disable]').count(),0);
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.notify),'cancelRequest');
  await shot('awaiting');
  await click('[data-notify=cancelRequest]');
  assert.deepEqual(await last(),{kind:'cancelRequest'});
  await push({...state,status:'cancelled'});
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.notify),'enable');

  prefs.enabled = prefs.whitelist = true;
  state.status = 'live';
  await push(state);
  await view('notifications');
  assert.match(await body(),en?/No apps selected/:/尚未选择应用/);
  await shot('no-apps');
  await action('senders');
  assert.equal(await page.locator('[data-mode=selected]').getAttribute('aria-pressed'),'true');
  await action('back');
  prefs.allowed = ['previous-app'];
  await push(state);
  assert.match(await body(),en?/No notifications/:/暂无通知/);
  assert.equal(await page.locator('[data-action=senders]').count(),0);
  prefs.allowed = [];
  await push({...state,status:'interrupted'});
  assert.equal(await page.locator('[data-action=senders]').count(),0);
  assert.match(await body(),en?/Notifications unavailable/:/通知暂不可用/);

  const at = new Date(2026,11,22,10,30,17).getTime();
  const row = {key:'A',at,source:'app',title:'',body:'',unread:true,version:3};
  prefs.whitelist = false;
  state.inbox = {items:[row,{...row,key:'B',at:at-1000}],sources:{app:{name:'QA',on:true}}};
  await push(state);
  await click('[data-group]');
  const times = await page.locator('.notice-row time').allTextContents();
  assert.equal(new Set(times).size,2);
  await click('[data-notice=A]');
  assert.equal((await commands()).filter(c=>c.kind==='read').length,0);
  assert.equal(await page.locator('[data-action=confirmDismiss]').count(),0);
  await shot('hidden-detail');
  await action('inspect');
  const old = await last();
  assert.equal(old.kind,'inspect');
  await action('back');
  assert.equal((await last()).kind,'conceal');
  await click('[data-notice=A]');
  await action('inspect');
  const now = await last();
  assert.notEqual(now.request,old.request);
  const reply = (request,key='A',title='ONE_PRIVATE',body='QA <button>') =>
    page.evaluate(one=>window.disland.inspected(one),{request,key,title,body});
  await reply(old.request);
  await reply(now.request,'B','TWO_PRIVATE');
  await checkHidden();
  assert.equal((await commands()).filter(c=>c.kind==='read').length,0);
  await reply(now.request);
  assert.match(await body(),/ONE_PRIVATE/);
  assert.doesNotMatch(await body(),/TWO_PRIVATE/);
  assert.equal(await page.locator('.detail p button').count(),0);
  assert.deepEqual(await last(),{kind:'read',key:'A'});
  row.unread = false;
  await push(state);
  await action('confirmDismiss');
  await shot('one-confirm');
  await page.keyboard.press('Escape');
  assert.equal(await page.locator('[data-action=dismiss]').count(),0);
  assert.match(await body(),/ONE_PRIVATE/);
  await action('confirmDismiss');
  await page.evaluate(()=>window.dispatchEvent(new Event('blur')));
  await checkHidden();
  assert.equal(await page.locator('[data-action=dismiss],[data-action=confirmDismiss]').count(),0);
  await action('inspect');
  const inspect = await last();
  await reply(inspect.request);
  await action('confirmDismiss');
  await action('dismiss');
  assert.deepEqual(await last(),{kind:'dismiss',key:'A',version:3,request:inspect.request});
  state.dismissing = ['A'];
  await push(state);
  assert.equal(await page.locator('[data-action=confirmDismiss]').count(),0);
  await action('back');
  await checkHidden();
  await click('[data-notice=B]');
  state.dismissing = [];
  state.dismissFailed = ['A'];
  await push(state);
  assert.equal(await page.locator('.notice-detail .warning').count(),0);
  await action('inspect');
  await reply((await last()).request,'B','','');
  assert.match(await body(),en?/No text to verify/:/没有可核对的文字/);
  assert.equal(await page.locator('[data-action=confirmDismiss]').count(),0);
  assert.equal((await commands()).filter(c=>c.kind==='read' && c.key==='B').length,0);
  await action('readNotice');
  assert.deepEqual(await last(),{kind:'read',key:'B'});
  await action('back');
  assert.match(await page.locator('[data-notice=A]').innerText(),en?/Removal failed/:/删除失败/);
  assert.equal(await page.locator('[data-notice=B] .warning').count(),0);
  await click('[data-notice=A]');
  assert.match(await body(),en?/Could not remove this notification/:/这条通知未能删除/);
  await action('inspect');
  await reply((await last()).request);
  await page.evaluate(()=>window.disland.silence());
  await checkHidden();
  prefs.preview = true;
  row.title = 'ONE_PRIVATE';
  await push(state);
  await action('confirmDismiss');
  row.title = 'Message updated';
  await push(state);
  assert.equal(await page.locator('[data-action=dismiss]').count(),0,'changes must cancel confirmation');
  await action('confirmDismiss');
  prefs.preview = false;
  row.title = '';
  await push(state);
  await checkHidden();
  assert.equal(await page.locator('[data-action=dismiss],[data-action=confirmDismiss]').count(),0);
  await page.evaluate(()=>window.disland.setArea(280,380));
  await action('inspect');
  await reply((await last()).request,'A','ONE_PRIVATE'.repeat(10),'A'.repeat(420));
  await action('confirmDismiss');
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.action),'cancelDismiss');
  assert.ok(await page.locator('.notice-detail').evaluate(el=>{
    const box = el.getBoundingClientRect();
    const buttons = el.querySelector('.actions').getBoundingClientRect();
    return el.scrollWidth<=el.clientWidth+1 && buttons.bottom<=box.bottom+1 && buttons.top>=box.top-1;
  }),'long message must keep both confirmation choices reachable');
  await page.keyboard.press('Enter');
  assert.equal(await page.locator('[data-action=dismiss]').count(),0);
  await action('notificationSettings');
  await checkHidden();
  await action('back');
  await checkHidden();
  assert.equal(await page.locator('[data-action=inspect]').count(),1);
  await page.close();
}

async function run(browser,locale) {
  const en = locale==='en';
  fs.mkdirSync(output,{recursive:true});
  await notificationFlows(browser,locale);
  const page = await open(browser,1120,720,1,locale);
  await page.addStyleTag({content:'html {height:100%; background:linear-gradient(145deg,#8681cc,#cbc3f5 65%,#f4dddf)}'});
  const click = selector => page.locator(selector).first().click();
  const demoAction = action => page.evaluate(action=>window.postMessage({dislandControl:true, action},'*'),action);
  const save = async name => {
    await page.waitForTimeout(80);
    await page.screenshot({path:path.join(output,locale+'-'+name+'.png'),omitBackground:true,clip:{x:0,y:0,width:1120,
      height:Math.min(720,Math.ceil((await page.locator('#island').boundingBox()).height)+84)}});
  };
  await click('.compact');
  await save('overview');
  await click('[data-action=settings]');
  await save('settings');
  await click('[data-action=captureSettings]');
  await page.locator('[data-view=captureSettings]').waitFor();
  assert.deepEqual(await page.locator('.capture-keys kbd').allInnerTexts(),['Enter','Ctrl + S','Ctrl + T']);
  assert.equal(await page.locator('.capture-keys svg[aria-hidden=true]').count(),3);
  const value = name => page.locator(`[data-capture=${name}]`).getAttribute('aria-checked');
  assert.equal(await value('excludeHistory'),'true');
  assert.equal(await value('showButton'),'true');
  await click('[data-delay="3"]');
  await page.locator('[data-delay="3"][aria-pressed=true]').waitFor();
  await click('[data-capture=record]');
  await page.keyboard.press('F12');
  assert.equal(await page.evaluate(()=>recordingShortcut),true);
  await page.keyboard.press('Escape');
  assert.equal(await page.evaluate(()=>recordingShortcut),false);
  await click('[data-capture=record]');
  await page.keyboard.press('Control+Shift+K');
  await page.waitForFunction(()=>captureState.registered);
  assert.equal(await page.locator('[data-capture=record]').innerText(),'Ctrl + Shift + K');
  await page.evaluate(()=>window.disland.capture({...captureState,conflict:true,pins:2}));
  assert.equal(await page.locator('#pin-actions button:visible svg').count(),4);
  assert.ok(await page.locator('.capture-scroll svg path').evaluateAll(nodes=>
    nodes.every(el=>el.getAttribute('d') && el.getAttribute('d')!=='undefined' && el.getTotalLength()>0)));
  assert.match(await page.locator('#chord-info').innerText(),en?/previous shortcut/:/原快捷键/);
  await page.evaluate(()=>window.disland.capture({...captureState,conflict:false}));
  await save('capture-settings');
  await click('[data-capture=clear]');
  await page.waitForFunction(()=>!captureState.registered);
  await click('[data-capture=excludeHistory]');
  assert.equal(await value('excludeHistory'),'false');
  await click('[data-capture=excludeHistory]');
  await click('[data-capture=showButton]');
  await click('[data-action=back]');
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.action),'captureSettings');
  assert.equal(await page.locator('[data-language]').count(),3);
  assert.match(await page.locator('#capture-status').innerText(),/2/);
  await click('[data-action=back]');
  assert.equal(await page.locator('.snap').count(),0);
  await page.evaluate(()=>window.disland.capture({...captureState,pins:0,
    prefs:{...captureState.prefs,showButton:true,delay:0}}));
  await page.locator('.snap').focus();
  await page.evaluate(()=>window.disland.setArea(320,540));
  assert.equal(await page.locator('.snap').isVisible(),false);
  assert.ok(await page.evaluate(()=>document.activeElement.matches('.notice-nav,[data-action=more]')));
  await page.evaluate(()=>window.disland.setArea(1120,720));
  await click('[data-action=settings]');
  // Both settings pages use .options. Back must restore the parent controls
  // and keyboard focus instead of keeping the notification switches.
  await click('[data-action=notificationSettings]');
  for (const status of ['polling','live','off']) {
    await page.evaluate(status=>window.disland.notifications({...notices,packaged:false,status,
      prefs:{...notices.prefs,enabled:status!=='off'}}),status);
    const description = await page.locator('#content').innerText();
    assert.equal(/2 seconds|每 2 秒/.test(description),status==='polling');
    assert.equal(/Compatibility mode|兼容模式/.test(description),status==='off');
  }
  await click('[data-action=back]');
  assert.equal(await page.locator('[data-language]').count(),3);
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.action),'notificationSettings');
  await click('[data-action=back]');
  await click('[data-action=notifications]');
  assert.match(await page.locator('#content').innerText(),en?/Off/:/未开启/);
  await click('[data-action=notificationSettings]');
  await click('[data-notify=enable]');
  await click('[data-duration="6"]');
  await click('[data-action=compact]');
  await demoAction('notify');
  await page.waitForSelector('#flash:not([hidden])');
  assert.match(await page.locator('#flash').innerText(),en?/2 new notifications/:/收到 2 条新通知/);
  assert.equal(await page.locator('.bell-count').innerText(),'4');
  await save('alert');
  await click('#flash button');
  assert.equal(await page.locator('.notice-row').count(),3);
  assert.doesNotMatch(await page.locator('#island').innerText(),/小林|周报|Alex|Weekly report/);
  await click('[data-group]');
  assert.equal(await page.locator('.notice-row').count(),4);
  await click('[data-notice]');
  assert.match(await page.locator('.detail').innerText(),en?/Other previews stay hidden/:/内容已隐藏/);
  assert.equal(await page.locator('[data-action=confirmDismiss]').count(),0);
  assert.equal(await page.evaluate(()=>notificationCount()),4);
  await click('[data-action=inspect]');
  assert.match(await page.locator('.detail').innerText(),en?/Alex/:/小林/);
  assert.equal(await page.evaluate(()=>notices.prefs.preview),false);
  assert.equal(await page.evaluate(()=>notificationCount()),3);
  await click('[data-action=confirmDismiss]');
  await click('[data-action=cancelDismiss]');
  await click('[data-action=back]');
  assert.equal(await page.locator('.notice-row').count(),4);
  await click('[data-action=notificationSettings]');
  await click('[data-notify=preview]');
  await click('[data-action=senders]');
  await click('[data-mode=selected]');
  await click('[data-sender=mail]');
  await click('[data-action=back]');
  await click('[data-action=back]');
  assert.equal(await page.locator('.notice-row').count(),1);
  assert.match(await page.locator('.notice-row').innerText(),en?/Weekly report/:/周报/);
  await click('[data-action=notificationSettings]');
  await click('[data-action=senders]');
  await click('[data-notify=resetApps]');
  await click('[data-action=back]');
  await save('preferences');
  await click('[data-action=back]');
  await save('inbox');
  await click('[data-notify=readAll]');
  assert.equal(await page.locator('.notice-group .unread').count(),0);
  await click('[data-notice]');
  await click('[data-action=confirmDismiss]');
  await click('[data-action=dismiss]');
  assert.match(await page.locator('#content').innerText(),en?/Removed from Windows/:/已从 Windows 通知中心删除/);
  await click('[data-action=back]');
  await click('[data-action=compact]');
  await page.evaluate(() => {
    const source={name:'<button>不可信</button>',icon:null,on:true};
    const item={key:'sample', at:Date.now(), source:'app', title:'<script>throw 42</script>',body:'模拟私信',unread:true};
    window.disland.notifications({prefs:{enabled:true,preview:true,merge:true,followQuiet:true,seconds:4},
       status:'live',quiet:false,inbox:{sources:{app:source},items:[item]}},['sample']);
  });
  assert.equal(await page.locator('#flash script').count(),0);
  assert.match(await page.locator('#flash').innerText(),/throw 42/);
  await page.evaluate(()=>window.disland.notifications({prefs:{enabled:false},status:'denied',inbox:{items:[],sources:{}}}));
  assert.doesNotMatch(await page.locator('body').textContent(),/throw 42|模拟私信/);
  assert.equal(await page.locator('#flash').isVisible(),false);
  await click('.compact');
  await click('[data-action=settings]');
  await click('[data-action=system]');
  await click('[data-system=all]');
  assert.equal(await page.locator('[data-system][aria-checked=true]').count(),8);
  assert.match(await page.locator('#hint-volume').innerText(),/64%/);
  assert.equal(await page.locator('[data-system=microphone]').getAttribute('aria-label'),en?'Microphone mute alerts':'麦克风静音提醒');
  assert.equal(await page.locator('#hint-microphone').innerText(),en?'Now · Unmuted':'当前未静音');
  await click('[data-system=microphone]');
  assert.equal(await page.locator('[data-system=microphone]').getAttribute('aria-checked'),'false');
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.system),'microphone');
  assert.equal(await page.evaluate(()=>{
    const focused = document.activeElement;
    window.disland.system(systemPrefs,{...readings,volume:{percent:41,muted:false}},[{kind:'volume'}]);
    return focused===document.activeElement && document.querySelector('#hint-volume').textContent.endsWith('41%');
  }),true);
  await save('system');
  for (const [state,expected] of [
    ['off',en?/Bluetooth is off/:/蓝牙已关闭/],
    ['disabled',en?/Bluetooth is disabled/:/蓝牙已禁用/],
    ['on',en?/audio status unknown/:/音频设备状态未知/],
    [null,en?/unavailable/i:/当前不可用/]
  ]) {
    await page.evaluate(state=>window.disland.system(systemPrefs,{...readings,bluetooth:null,bluetoothRadio:state}),state);
    assert.match(await page.locator('#hint-bluetooth').innerText(),expected);
  }
  await page.evaluate(()=>window.disland.system(systemPrefs,{...readings,bluetooth:0}));
  assert.match(await page.locator('#hint-bluetooth').innerText(),en?/No devices connected/:/未连接设备/);
  await click('[data-action=back]');
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.action),'system');
  assert.match(await page.locator('#system-status').innerText(),/6/);
  await click('[data-action=compact]');

  // Use Windows-shaped samples. All sensor data and toast text are fictional.
  const sample = {volume:{percent:61,muted:false},microphone:true,network:'wifi',
    power:{plugged:false,percent:18,charging:false},usb:3,bluetooth:1,quiet:false};
  const options = {volume:true,microphone:true,power:true,battery:true,usb:true,
    bluetooth:true,network:true,followQuiet:true};
  const emit = (kinds,values={},prefs={}) => page.evaluate(([p,s,kinds])=>window.disland.system(p,s,
    kinds.map(kind=>({kind,added:1,removed:0}))),[{...options,...prefs},{...sample,...values},kinds]);
  const kind = () => page.locator('#flash button').getAttribute('data-kind');
  const dismiss = () => page.evaluate(()=>window.disland.silence());
  const visible = () => page.locator('#flash').isVisible();
  await emit([]);
  assert.equal(await visible(),false);
  await emit(['volume']);
  assert.equal(await kind(),'volume');
  await emit(['volume'],{volume:{percent:82,muted:true}});
  assert.match(await page.locator('#flash').innerText(),/82%/);
  assert.equal(await page.locator('#flash button').count(),1);
  await save('volume');
  await page.locator('#flash').waitFor({state:'hidden',timeout:4000});
  await emit(['microphone']);
  assert.match(await page.locator('#flash').innerText(),en?/Microphone muted/:/麦克风已静音/);
  await emit(['battery']);
  assert.equal(await kind(),'battery');
  await save('battery');
  await emit(['power'],{power:{plugged:true,charging:true,percent:19}});
  assert.equal(await kind(),'power');
  await click('#flash button');
  assert.equal(await page.locator('#island').getAttribute('data-view'),'system');
  await emit(['usb']);
  assert.equal(await visible(),false);
  await click('[data-action=compact]');
  for (const k of ['network','bluetooth','usb']) {
    await emit([k]);
    assert.equal(await kind(),k);
    assert.doesNotMatch(await page.locator('#flash').innerText(),/undefined|null/);
    await dismiss();
  }
  await emit(['usb'],{quiet:true});
  assert.equal(await visible(),false);
  await emit(['volume'],{quiet:null});
  assert.equal(await visible(),false);
  await emit(['usb'],{quiet:true},{followQuiet:false});
  assert.equal(await kind(),'usb');
  await emit(['usb'],{},{usb:false});
  assert.equal(await visible(),false);

  // An urgent status preempts a message. Repeated adjustments keep one
  // latest value, and reopening the panel discards the rest of the queue.
  await demoAction('notify');
  await page.waitForSelector('#flash [data-action=notifications]');
  await emit(['volume']);
  await emit(['usb','network','network','bluetooth']);
  assert.equal(await kind(),'volume');
  const order = await page.evaluate(()=>{
    const queue = flashQueue.map(e=>e.kind || e.type);
    clearTimeout(flashTimer);
    removeFlash();
    return queue;
  });
  assert.deepEqual(order,['network','bluetooth','usb','notice']);
  assert.equal(await kind(),'network');
  await emit(['battery']);
  assert.equal(await kind(),'battery');
  await click('.compact');
  assert.equal(await page.evaluate(()=>flashQueue.length),0);
  await click('[data-action=compact]');
  await emit(['usb','bluetooth','volume']);
  await page.evaluate(()=>{
    flashQueue.forEach(e=>e.expires=0);
    clearTimeout(flashTimer);
    removeFlash();
  });
  assert.equal(await visible(),false);
  await emit(['battery'],{power:null});
  assert.equal(await visible(),false);
  await emit(['battery']);
  assert.equal(await kind(),'battery');
  await emit([],{power:{plugged:true,charging:true,percent:18}},{power:false});
  assert.equal(await visible(),false);
  await demoAction('notify');
  await page.waitForSelector('#flash [data-action=notifications]');
  await emit(['volume']);
  await emit([],{quiet:true});
  assert.equal(await visible(),false);
  assert.equal(await page.evaluate(()=>flashQueue.length),0);
  // Even unexpected non-empty events must not replay after a capture.
  const muted=await page.evaluate(()=>{
    window.disland.rootView('compact');
    window.disland.capture({...captureState,active:true});
    const next=structuredClone(notices);
    const old=notificationCount();
    const item={...next.inbox.items[0],key:'capture-fixture',unread:true};
    next.inbox.items.unshift(item);
    window.disland.notifications(next,[item.key]);
    window.disland.system({...systemPrefs,volume:true},{quiet:false,volume:{percent:85,muted:false}},[{kind:'volume'}]);
    window.disland.receive(board,2);
    const silent=flash.hidden && greeting.hidden && !flashQueue.length;
    window.disland.capture({...captureState,active:false});
    return [silent,notificationCount()-old,readings.volume.percent,flash.hidden,greeting.hidden,flashQueue.length];
  });
  assert.deepEqual(muted,[true,1,85,true,true,0]);
  // Revoke permission while an overlay is open. No queued previews survive
  // its dismissal, but a genuinely new arrival can still alert afterwards.
  const recovery=await page.evaluate(async()=>{
    const arrival=key=>window.disland.notifications({
      prefs:{enabled:true,preview:true,merge:true,followQuiet:true,seconds:4},
      status:'live',quiet:false,inbox:{sources:{fixture:{name:'Example',on:true}},
        items:[{key,at:Date.now(),source:'fixture',title:key,body:'Sample',unread:true}]}
    },[key]);
    window.disland.capture({...captureState,active:true});
    arrival('private-fixture');
    window.disland.receive(board,1);
    await new Promise(resolve=>setTimeout(resolve,5100));
    const quiet=flash.hidden && greeting.hidden && !flashQueue.length;
    window.disland.notifications({prefs:{enabled:false},status:'denied',inbox:{sources:{},items:[]}});
    window.disland.capture({...captureState,active:false});
    const cleared=flash.hidden && !noticeItem('private-fixture') && !document.body.innerHTML.includes('private-fixture');
    arrival('new-arrival');
    return [quiet,cleared,!flash.hidden && flash.textContent.includes('new-arrival')];
  });
  assert.deepEqual(recovery,[true,true,true]);
  await page.close();

  let tested=0;
  for (const [width,height,scale] of [[280,320,1],[320,540,1.25],[430,560,1.5],[520,540,1.75],
      [600,420,2],[720,720,2.5],[800,600,3],[1120,720,4]]) {
    const p = await open(browser,width,height,scale,locale);
    await p.evaluate(()=>window.postMessage({dislandControl:true,action:'notify'},'*'));
    await p.waitForSelector('.bell-count');
    for (const view of ['compact','overview','notifications','notificationSettings','senders','settings','captureSettings','system','list']) {
      const test = await p.evaluate(view=>{
        window.disland.rootView(view);
        const island = document.querySelector('#island');
        const bad = [...island.querySelectorAll('.bar,.notice-row,.option,.compact,.filters,.options,.capture-actions,.capture-keys,.capture-row,#flash')]
          .filter(el => el.clientWidth>0 && el.scrollWidth-el.clientWidth>2).map(el=>el.className);
        if (view==='compact' && island.querySelector('.snap')) bad.push('compact capture');
        if (view==='overview') {
          const bar=island.querySelector('.bar');
          const slot=bar.querySelector('.capture-slot');
          const btn=slot.querySelector('.snap');
          const height=bar.offsetHeight;
          if (Boolean(btn.offsetWidth)!==(slot.getBoundingClientRect().width>=40)) bad.push('slot');
          const positions=()=>[...bar.children].map(b=>[b.offsetLeft,b.offsetTop,b.offsetWidth,b.offsetHeight]);
          const before=positions();
          btn.remove();
          if (height!==bar.offsetHeight || JSON.stringify(before)!==JSON.stringify(positions())) bad.push('layout shift');
        }
        return {bad,w:island.offsetWidth,h:island.offsetHeight,overflow:island.scrollWidth-island.clientWidth};
      },view);
      assert.ok(test.w<=width && test.h<=height && test.overflow<=2 && !test.bad.length,
        JSON.stringify({width,height,scale,view,...test}));
      tested++;
    }
    await p.close();
  }
  assert.deepEqual(errors,[]);
  console.log(`${locale} notifications, system alerts, privacy, filters and ${tested} responsive layouts passed.`);
}

(async()=>{
  const browser = await chromium.launch({headless:true, channel:'msedge'});
  try {for (const locale of ['zh-CN','en']) await run(browser,locale);} finally {await browser.close();}
})().catch(err=>{console.error(err,errors); process.exitCode=1;});
