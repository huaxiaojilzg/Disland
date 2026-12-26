'use strict';

// Optional developer check. Render the shipped view with the offline demo's
// synthetic sessions, without needing a running client or touching its state.
const assert = require('node:assert/strict');
const {mkdir, writeFile} = require('node:fs/promises');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {chromium} = require('../target/ui-tools/node_modules/playwright-core');

const demo = path.resolve(__dirname, '../docs/design/cat-island');
const update = process.argv.includes('--update-images');
const images = new Map();

async function verify(browser, locale) {
  const en = locale === 'en';
  const page = await browser.newPage({
    viewport:{width:1300,height:1300}, deviceScaleFactor:2, reducedMotion:'reduce', locale
  });
  const errors = [];
  page.setDefaultTimeout(5000);
  page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => {
    if (message.type() === 'error') errors.push(message.text());
  });
  await page.clock.setFixedTime(new Date('2026-12-26T10:00:00Z'));
  const url = pathToFileURL(path.join(demo,'index.html'));
  url.searchParams.set('lang',locale);
  await page.goto(url.href);
  const frame = page.frameLocator('#sim');
  const island = frame.locator('#island');
  const desk = page.locator('#desk');
  const demoAction = action => page.locator(`[data-try="${action}"]`).click();

  // Size the desktop backdrop only. The panel, cat and text still use the
  // client styles. Keep desktop content outside the sample out of the corners.
  await page.addStyleTag({content:`
    html.shot, html.shot body {background:transparent}
    .shot body * {visibility:hidden}
    .shot #desk, .shot #desk * {visibility:visible}
    .shot #desk {position:fixed; left:0; top:0; z-index:999; border-radius:20px}
  `});
  async function checkView(view, name, width, below) {
    await frame.locator(`#island[data-view="${view}"] button`).first().waitFor();
    assert.equal(await frame.locator('html').getAttribute('lang'),locale);
    assert.doesNotMatch(await island.innerText(),/undefined|\[object Object\]/);
    if (!update) return;
    await page.mouse.move(1290,10);
    const height = Math.ceil((await island.boundingBox()).height) + below;
    await desk.evaluate((el,{width,height}) => {
      document.documentElement.classList.add('shot');
      el.style.width = width+'px';
      el.style.height = height+'px';
    },{width,height});
    const file = path.join(demo,en?'en':'',name+'.png');
    images.set(file,await desk.screenshot({omitBackground:true}));
    await desk.evaluate(el => {
      document.documentElement.classList.remove('shot');
      el.style.removeProperty('width');
      el.style.removeProperty('height');
    });
  }

  await checkView('compact','compact',986,189);
  await demoAction('overview');
  await checkView('overview','overview',986,119);
  const summaries = await island.locator('.muted').allTextContents();
  assert.deepEqual(summaries, en
    ? ['Completed in 1m 4s','Updated files','Ran a command']
    : ['执行用时 1 分 4 秒','最近更新了文件','最近执行了命令']);
  await demoAction('list');
  await checkView('list','more',980,108);
  await island.locator('[data-task]').first().click();
  await checkView('detail','detail',720,116);
  await demoAction('settings');
  await checkView('settings','settings',832,114);
  await island.locator('[data-action=captureSettings]').click();
  await checkView('captureSettings','capture',832,114);
  assert.equal(await island.locator('[data-capture=region]').innerText(),en?'Region or window':'区域或窗口');
  await island.locator('[data-action=back]').click();
  await frame.locator('#island[data-view=settings] [data-action=captureSettings]:focus').waitFor();
  await island.locator('[data-action=system]').click();
  await island.locator('[data-system=all]').click();
  await island.locator('[data-system=network][aria-checked=true]').waitFor();
  await checkView('system','system',832,114);
  const lastSwitch = island.locator('[data-system=followQuiet]');
  assert.ok(await lastSwitch.evaluate(el => el.getBoundingClientRect().bottom <=
    el.closest('.status-scroll').getBoundingClientRect().bottom+1));
  await demoAction('volume');
  await frame.locator('#flash [data-kind=volume]').waitFor();
  await checkView('compact','volume',986,126);
  await demoAction('battery');
  await frame.locator('#flash [data-kind=battery]').waitFor();
  await checkView('compact','battery',986,126);
  // A low-battery alert intentionally suppresses simultaneous greetings.
  // Reading the status dismisses it before the independent greeting test.
  await frame.locator('#flash [data-kind=battery]').click();
  await island.locator('[data-system=all]').waitFor();
  await demoAction('finish');
  await frame.locator('#greeting').waitFor();
  assert.equal(await frame.locator('.greet-copy').textContent(),en?'All done, meow!':'做好啦，喵！');
  await checkView('compact','greeting',986,152);

  await demoAction('notify');
  await frame.locator('#flash button').waitFor();
  await checkView('compact','alert',986,126);
  await frame.locator('#flash button').click();
  await island.locator('[data-action=notificationSettings]').click();
  await island.locator('[data-notify=preview]').click();
  await island.locator('[data-notify=preview][aria-checked=true]').waitFor();
  await checkView('notificationSettings','preferences',832,114);
  await island.locator('[data-action=back]').click();
  await checkView('notifications','inbox',832,114);
  await island.locator('[data-action=notificationSettings]').click();
  await island.locator('[data-notify=disable]').click();
  await island.locator('[data-notify=enable]').waitFor();

  // Use the same asynchronous message path as a user switching languages.
  await demoAction('list');
  await island.locator('[data-filter=unread]').click();
  const titles = () => island.locator('.entry [data-task] .clip').allTextContents();
  const before = await titles();
  assert.ok(before.length && before.every(Boolean),'Unread tasks must have visible titles');
  await island.locator('[data-action=settings]').click();
  const other = en?'zh-CN':'en';
  const option = island.locator(`[data-language="${other}"]`);
  await option.press('Enter');
  await frame.locator(`html[lang="${other}"]`).waitFor();
  assert.equal(await option.getAttribute('aria-pressed'),'true');
  assert.ok(await option.evaluate(el => el === document.activeElement));
  await island.locator('[data-action=back]').click();
  assert.equal(await island.locator('[data-filter=unread]').getAttribute('aria-pressed'),'true');
  assert.deepEqual(await titles(),before);
  await island.locator('[data-action=settings]').click();
  await island.locator('[data-language=system]').click();
  await frame.locator(`html[lang="${locale}"]`).waitFor();

  const durations = await island.evaluate(() => [0,5234,138123,7504123].map(durationMs =>
    taskSummary({phase:'completed',durationMs},copy)));
  assert.deepEqual(durations, en
    ? ['Completed in under 1s','Completed in 5s','Completed in 2m 18s','Completed in 2h 5m']
    : ['执行用时 不到 1 秒','执行用时 5 秒','执行用时 2 分 18 秒','执行用时 2 小时 5 分']);
  const warnings = await island.evaluate(el => {
    const initial = board;
    const task = {...initial.tasks[0],title:'',phase:'failed',kind:'read',durationMs:0};
    const offline = {...initial,health:'offline',lastSync:Date.now(),tasks:[task],shortlist:[]};
    window.disland.receive({...offline,storage:'denied'});
    const save = el.querySelector('.summary-checks .check:last-child .warning').innerText;
    window.disland.rootView('list');
    const retry = el.querySelector('[data-action=refresh]').textContent;
    el.querySelector('[data-task]').click();
    const title = el.querySelector('h2').innerText;
    const summary = el.querySelector('.detail p').textContent;
    const message = el.querySelector('.issue').innerText;
    // Return an error before the demo's queued success callback.
    el.querySelector('.launch').click();
    window.disland.opened('invalid');
    const link = el.querySelector('.link-error').textContent;
    window.disland.receive(initial);
    return {save,retry,title,summary,message,link};
  });
  assert.equal(warnings.save,en?'Not saved':'未保存');
  assert.equal(warnings.retry,en?'Retry':'重试');
  assert.equal(warnings.title,en?'Untitled task':'未命名任务');
  assert.equal(warnings.summary,en?'Failed · under 1s':'失败 · 用时 不到 1 秒');
  assert.ok(warnings.message.includes(en?'Tasks from the last sync':'上次同步的任务'));
  assert.match(warnings.message,/\d{1,2}:\d{2}/,'Last sync time is visible');
  assert.doesNotMatch(warnings.message,/CODEX_HOME|sessions/);
  assert.ok(warnings.link.includes(en?'Invalid conversation ID':'会话编号不可用'));
  const overflow = await island.evaluate(el => {
    const failures = [];
    const initial = board;
    for (const width of [280,320,520,540,720,800]) {
      window.disland.setArea(width,540);
      for (const n of [0,1,2,3]) {
        const tasks = initial.tasks.slice(0,n);
        const sample = {...initial,tasks,shortlist:tasks.map(t => t.id)};
        window.disland.receive(sample);
        for (const view of ['compact','overview','list','settings','captureSettings']) {
          window.disland.rootView(view);
          if (el.scrollWidth > el.clientWidth+1) failures.push({width,n,view});
        }
      }
    }
    return failures;
  });
  assert.deepEqual(overflow,[]);
  assert.deepEqual(errors,[]);
  await page.close();
  console.log(locale+' views, summaries, language switching, focus and layout passed.');
}

async function main() {
  // Software rendering keeps the backdrop gradients stable between captures.
  const browser = await chromium.launch({channel:'msedge',headless:true,args:['--disable-gpu']});
  try {
    for (const locale of ['zh-CN','en']) await verify(browser,locale);
  } finally {
    await browser.close();
  }
  // Leave tracked files untouched if either language failed validation.
  for (const [file, png] of images) {
    await mkdir(path.dirname(file),{recursive:true});
    await writeFile(file,png);
  }
  if (update) console.log('Updated '+images.size+' README screenshots.');
}

main().catch(error => { console.error(error); process.exitCode = 1; });
