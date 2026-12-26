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
  await page.close();

  let tested=0;
  for (const [width,height,scale] of [[280,320,1],[320,540,1.25],[430,560,1.5],[520,540,1.75],
      [600,420,2],[720,720,2.5],[800,600,3],[1120,720,4]]) {
    const p = await open(browser,width,height,scale,locale);
    await p.evaluate(()=>window.postMessage({dislandControl:true,action:'notify'},'*'));
    await p.waitForSelector('.bell-count');
    for (const view of ['compact','overview','notifications','notificationSettings','senders','settings','list']) {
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
  console.log(`${locale} notification flow, privacy, filters and ${tested} responsive layouts passed.`);
}

(async()=>{
  const browser = await chromium.launch({headless:true, channel:'msedge'});
  try {for (const locale of ['zh-CN','en']) await run(browser,locale);} finally {await browser.close();}
})().catch(err=>{console.error(err,errors); process.exitCode=1;});
