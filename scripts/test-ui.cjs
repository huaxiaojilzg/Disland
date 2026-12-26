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

async function run(browser,locale) {
  const en = locale==='en';
  fs.mkdirSync(output,{recursive:true});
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
  assert.match(await page.locator('.detail').innerText(),en?/Content hidden/:/内容已隐藏/);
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
  assert.match(await page.locator('#content').innerText(),en?/removed/:/已移除/);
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
  await click('[data-system=microphone]');
  assert.equal(await page.locator('[data-system=microphone]').getAttribute('aria-checked'),'false');
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.system),'microphone');
  assert.equal(await page.evaluate(()=>{
    const focused = document.activeElement;
    window.disland.system(systemPrefs,{...readings,volume:{percent:41,muted:false}},[{kind:'volume'}]);
    return focused===document.activeElement && document.querySelector('#hint-volume').textContent==='41%';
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
  await page.close();

  let tested=0;
  for (const [width,height,scale] of [[280,320,1],[320,540,1.25],[430,560,1.5],[520,540,1.75],
      [600,420,2],[720,720,2.5],[800,600,3],[1120,720,4]]) {
    const p = await open(browser,width,height,scale,locale);
    await p.evaluate(()=>window.postMessage({dislandControl:true,action:'notify'},'*'));
    await p.waitForSelector('.bell-count');
    for (const view of ['compact','overview','notifications','notificationSettings','senders','settings','system','list']) {
      const test = await p.evaluate(view=>{
        window.disland.rootView(view);
        const island = document.querySelector('#island');
        const bad = [...island.querySelectorAll('.bar,.notice-row,.option,.compact,.filters,.options,#flash')]
          .filter(el => el.clientWidth>0 && el.scrollWidth-el.clientWidth>2).map(el=>el.className);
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
