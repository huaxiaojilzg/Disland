// Optional rendering/IPC regression tests. Only synthetic in-memory sessions.
// Run with Playwright available to Node and the local Microsoft Edge browser.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const {chromium} = require('../target/ui-tools/node_modules/playwright-core');
const repo = path.resolve(__dirname,'..');
const ui = f => fs.readFileSync(path.join(repo,'ui',f),'utf8');
let html = ui('index.html').replace('__VERSION__',fs.readFileSync(path.join(repo,'Cargo.toml'),'utf8').match(/^version = "(.*?)"/m)[1]);
for (const file of ['island.css','strings.js','companion.js','support.js','alerts.js','system.js','island.js']) {
  html = html.replace('/* '+file+' */',() => ui(file));
}
const out = path.join(repo,'target','ui-smoke');
const secret = 'QA_PRIVATE_TITLE';
function fixture(locale) {
  const tasks = ['failed','running','interrupted','completed','failed','unknown','running'].map((phase,i) => ({
    id:'private-thread-'+i+'/turn-'+i,
    title:['修复登录超时','更新接口文档','优化搜索体验','补齐单元测试','任务归档','核对发布说明','同步历史资料'][i],
    at:Date.now()-[54,123,78,380,721,42,3605][i]*1000,
    lastEvent:Date.now()-(i===6?3605:42)*1000, phase,
    kind:['unread','running','unread','read','read','pending','pending'][i],
    activity:i===1?'fileChange':null,durationMs:i===3?10000:null,
    previous:false,keptUnread:false,snoozed:false
  }));
  return {tasks,locale,language:locale,shortlist:tasks.slice(0,3).map(t=>t.id),health:'ready',lastSync:null,
    showTitles:true,hideTether:false,muteGreeting:false,demo:false,storage:null,backup:false,recoverySeq:0,
    report:{logs:7, index:null, directory:null, unreadable:0, unnamed:0,
      records:{malformed:0,unknown:0,oversized:0,unfinished:0}}};
}

async function run() {
  fs.mkdirSync(out,{recursive:true});
  const browser = await chromium.launch({channel:'msedge',headless:true});
  try {
    const matrix = process.argv.includes('--matrix');
    const scales = matrix ? [1,1.25,1.5,1.75,2,2.25,2.5,3,3.5,4] : [1,1.5,2];
    for (const scale of scales) for (const locale of ['zh-CN','en']) {
      const en = locale==='en';
      const sample = () => fixture(locale);
      const page = await browser.newPage({viewport:{width:840,height:790},deviceScaleFactor:scale,locale,reducedMotion:'reduce'});
      page.setDefaultTimeout(4000);
      const faults = [];
      page.on('pageerror',e=>faults.push(e.message));
      page.on('request',r=>{ if (/^https?:/.test(r.url())) faults.push('unwanted network request'); });
      await page.evaluate(()=>{
        window.messages = [];
        window.ipc = {postMessage:raw=>window.messages.push(JSON.parse(raw))};
      });
      await page.setContent(html);
      const push = (data,reveal=false,done=0) => page.evaluate(([data,done,reveal]) => window.disland.receive(data,done,reveal),[data,done,reveal]);
      const view = v => page.evaluate(v=>window.disland.rootView(v),v);
      const area = (w=820,h=700) => page.evaluate(([w,h])=>window.disland.setArea(w,h),[w,h]);
      const click = name => page.locator('[data-action="'+name+'"]').first().click();
      const message = type=>page.evaluate(t=>window.messages.filter(m=>m.type===t).at(-1),type);
      const body = () => page.locator('#island').innerText();
      const masked = async () => {
        const doc = await page.locator('body').innerHTML();
        assert.ok(!doc.includes(secret),'DOM, hover text and accessible names must be masked');
        assert.ok(!(await page.locator('#island').ariaSnapshot()).includes(secret),'accessibility leak');
      };
      const shot = async name => {
        await page.evaluate(()=>document.fonts.ready);
        const overflows = await page.evaluate(()=>[...document.querySelectorAll('#island,#content,.cards,.entry,.filters,.bar,.detail,.actions,.compact,.support,.options,.slot,.privacy-line')].filter(e=>e.scrollWidth>e.clientWidth+2).map(e=>[e.className||e.id,e.scrollWidth,e.clientWidth]));
        if (name.startsWith('overview')) {
          assert.ok(await page.locator('.bar').evaluate(el=>{
            const buttons=[...el.querySelectorAll('button')];
            const top=buttons[0]?.getBoundingClientRect().top;
            return buttons.every(b=>Math.abs(b.getBoundingClientRect().top-top)<2);
          }),locale+' '+name+' header actions split across rows');
        }
        assert.deepEqual(overflows,[],name+' horizontal overflow '+JSON.stringify(overflows));
        assert.doesNotMatch(await body(),/undefined|NaN|\[object Object\]/,locale+' '+name);
        if (scale===1) await page.locator('#island').screenshot({path:path.join(out,(en?'en-product-':'')+name+'.png'),omitBackground:true});
      };
      await area();
      const data = sample();
      data.showTitles = null;
      data.tasks[0].title=secret+' <img src=x onerror="alert()">';
      await push(data);
      await masked();
      await shot('first');
      await click('overview');
      await shot('intro');
      assert.match(await body(),en?/Counts only/:/仅显示数量/);
      await click('demo');
      assert.deepEqual(await message('demo'),{type:'demo',active:true});
      await push({...data,demo:true,tasks:[],shortlist:[]});
      await shot('demo');
      await click('simulate');
      assert.match(await body(),en?/Completed · Unread/:/已完成 · 未读/);
      await click('simulate');
      assert.match(await body(),en?/Completed · Read/:/已完成 · 已读/);
      for(const action of ['mark','viewed','open','recover']) assert.equal(await message(action),undefined);
      // While the worker is still leaving the demo, incoming system samples
      // must not show a live banner or assume the real settings DOM exists.
      const emitVolume = () => page.evaluate(()=>window.disland.system(
        {volume:true,followQuiet:true},{volume:{percent:48,muted:false},quiet:false},[{kind:'volume'}]));
      await view('compact');
      await emitVolume();
      assert.equal(await page.locator('#flash').isVisible(),false);
      await view('settings');
      await emitVolume();
      assert.deepEqual(await message('demo'),{type:'demo',active:false});
      await push(data);
      assert.equal(await page.locator('#island').getAttribute('data-view'),'settings');
      assert.match(await page.locator('#system-status').innerText(),/1/);
      await page.evaluate(()=>window.disland.system({followQuiet:true},null));
      await view('overview');
      await click('countsOnly');
      assert.deepEqual(await message('titles'),{type:'titles',visible:false});
      // A slow writer must never leave a clickable reveal button while
      // the native side still expects the initial choice.
      assert.equal(await page.locator('[data-action=reveal]').count(),0);
      data.showTitles=false;
      await push({...data,titleChangePending:true});
      await masked();
      assert.equal(await page.locator('[data-action=reveal]').count(),0);
      await push(data);
      await masked();
      await shot('counts');
      await click('reveal');
      assert.equal((await message('reveal')).active,true);
      await push(data,true);
      assert.match(await body(),new RegExp(secret));
      assert.equal(await page.locator('#island img').count(),0);
      await click('more');
      await masked();
      await push(data,true); // a delayed temporary grant must be discarded
      await masked();
      await shot('private-list');
      await page.locator('[data-task]').first().click();
      await masked();
      await shot('private-detail');
      await click('compact');
      await push(data,false,1);
      await masked();
      await shot('private-greeting');
      await click('overview');
      await click('reveal');
      await push(data,true);
      await page.evaluate(()=>window.dispatchEvent(new Event('blur')));
      await masked();
      await view('compact');
      await push({...data,showTitles:true});
      await page.evaluate(()=>{drag={id:999,compact:true};});
      await push({...data,showTitles:true});
      await push(data);
      await page.evaluate(()=>window.disland.cancelPull());
      await masked();
      await push(sample());
      await shot('compact');
      const overflow = sample();
      overflow.shortlist = [overflow.tasks[1].id];
      await push(overflow);
      assert.match(await page.locator('.compact').getAttribute('aria-label'),en?/Interrupted 1/:/已中断 1/);
      assert.equal(await page.locator('.compact .warning').textContent(),'!');
      await push(sample());
      assert.match(await page.locator('.compact').getAttribute('aria-label'),en?/Unread, Failed/:/未读，失败/);
      await click('overview');
      await shot('overview');
      await click('more');
      await shot('list');
      for(const name of en ? ['Failed · Unread','Interrupted · Unread','Completed · Read','Failed · Read','Pending']
        : ['失败 · 未读','已中断 · 未读','已完成 · 已读','失败 · 已读','待确认']) assert.ok((await body()).includes(name),name);
      await page.locator('[data-filter=pending]').click();
      await page.locator('[data-task]').last().click();
      assert.match(await body(),en?/Last activity/:/最近活动/);
      await shot('pending');
      await click('snooze');
      assert.equal((await message('snooze')).hidden,true);
      await view('settings');
      await shot('settings');
      assert.ok(await page.locator('#island').evaluate(el=>el.scrollHeight<=el.clientHeight+1),'Settings must fit at full height');
      await click('notificationSettings');
      await click('back');
      assert.equal(await page.locator('[data-action=toggleTitles]').getAttribute('aria-checked'),'true');
      assert.equal(await page.locator('[data-language]').count(),3);
      assert.equal(await page.evaluate(()=>document.activeElement.dataset.action),'notificationSettings');
      assert.equal(await page.locator('html').getAttribute('lang'),locale);

      data.showTitles=true;
      data.storage='full';
      data.report.directory='denied';
      data.health='offline';
      data.backup=true;
      await push(data);
      assert.match(await body(),en?/Session folder access denied/:/会话目录无读取权限/);
      assert.match(await body(),en?/Not saved/:/未保存/);
      await click('system');
      assert.ok(await page.locator('.save-error').isVisible(),'system preferences need a storage warning');
      await click('back');
      assert.equal(await page.evaluate(()=>document.activeElement.dataset.action),'system');
      await click('diagnose');
      await shot('diagnostics');
      assert.match(await body(),en?/Free up disk space/:/磁盘空间不足/);
      await click('preview');
      const text = await page.locator('textarea').inputValue();
      assert.match(text,en?/Disk full/:/空间不足/);
      assert.doesNotMatch(text,/QA_PRIVATE|private-thread|turn-|[\\/:]|<img|Codex|更新接口/);
      await page.evaluate(()=>{
        document.execCommand=action=>{
          if (action!=='copy') return false;
          const area = document.activeElement;
          window.clip = area.value.slice(area.selectionStart,area.selectionEnd);
          return true;
        };
      });
      assert.equal(await page.evaluate(()=>window.clip),undefined);
      await shot('summary');
      await click('copy');
      assert.equal(await page.evaluate(()=>window.clip),text);
      await page.evaluate(()=>{document.execCommand=()=>false});
      await click('copy');
      assert.match(await body(),/Ctrl\+C/);
      const other = en?'zh-CN':'en';
      await push({...data,language:other,locale:other});
      assert.match(await page.locator('textarea').inputValue(),en ? /本地配置 空间不足/ : /Local settings Disk full/);
      assert.equal(await page.evaluate(()=>window.clip),text);
      await push(data);
      await click('cancel');
      await click('reset');
      await shot('confirm');
      await click('cancel');
      assert.equal(await message('recover'),undefined);
      await click('restore');
      await click('confirm');
      assert.deepEqual(await message('recover'),{type:'recover',confirmed:true,restore:true});
      // An unrelated scan cannot acknowledge a pending write or re-enable
      // a second reset. A failed attempt must re-enable recovery.
      await push(data);
      assert.match(await body(),en?/Updating local settings/:/正在处理本地配置/);
      assert.equal(await page.locator('[data-action=reset],[data-action=restore]').count(),0);
      await push({...data,recoverySeq:1,recovery:{failed:'denied'}});
      assert.match(await body(),en?/settings are unchanged/:/当前配置已保留/);
      assert.equal(await page.locator('[data-action=restore]').count(),1);
      const baseline = {...sample(),recoverySeq:1};
      await push(baseline);
      await view('overview');
      await page.locator('[data-open]').first().click();
      await click('settings');
      await page.evaluate(()=>window.disland.opened('accepted'));
      assert.equal(await page.locator('#island').getAttribute('data-view'),'settings','late reply displaced settings');
      await click('back');
      await page.locator('[data-open]').first().click();
      await click('settings');
      await click('diagnose');
      await click('reset');
      await click('confirm');
      assert.deepEqual(await message('recover'),{type:'recover',confirmed:true,restore:false});
      await page.evaluate(()=>window.disland.opened('accepted'));
      assert.match(await body(),en?/Updating local settings/:/正在处理本地配置/);
      await push({...baseline,showTitles:false,recoverySeq:2,recovery:'reset'});
      assert.match(await body(),en?/Reset complete/:/已重置/);
      baseline.recoverySeq=2;
      await push(baseline);
      await view('overview');
      const previous = await message('viewed');
      for(const outcome of ['invalid','unavailable','failed','unconfirmed']) {
        await page.locator('[data-open]').first().click();
        const request = await message('open');
        assert.equal(request.unreadAt,baseline.tasks[0].at);
        await page.evaluate(outcome=>window.disland.opened(outcome),outcome);
        assert.match(await body(),en?/Still marked as unread/:/未读提醒已保留/);
        assert.deepEqual(await message('viewed'),previous);
        await shot('error-'+outcome);
        await page.keyboard.press('Escape');
      }
      await page.locator('[data-open]').nth(1).click();
      assert.equal((await message('open')).unreadAt,null);
      await page.locator('[data-open]').first().click();
      assert.equal((await message('open')).unreadAt,null);
      await page.evaluate(()=>window.disland.opened('accepted'));
      assert.equal(await page.locator('#island').getAttribute('data-view'),'compact');
      await view('overview');
      await page.locator('[data-task]').first().click();
      assert.deepEqual(await message('viewed'),{type:'viewed',id:baseline.tasks[0].id,at:baseline.tasks[0].at});
      await page.keyboard.press('Escape');
      assert.equal(await page.locator('#island').getAttribute('data-view'),'overview');
      const sizes = matrix ? [[280,405],[320,500],[415,620],[519,540],[520,540],[719,640],[720,640],[762,720]]
        : [[320,500],[415,620],[530,640],[725,600]];
      for(const [w,h] of sizes) {
        await area(w,h);
        for(const v of ['compact','overview','list','settings']) {
          await view(v);
          await shot(v+'-'+w);
        }
      }
      await area();
      await view('overview');
      const empty = {...sample(),tasks:[],shortlist:[],report:{...sample().report,logs:0,index:'missing'}};
      await push(empty);
      assert.match(await body(),en?/No task records yet/:/尚未生成任务记录/);
      await shot('empty');
      await push({...empty,health:'offline',report:{...empty.report,directory:'missing'}});
      assert.match(await body(),en?/Session folder missing/:/未找到会话目录/);
      await shot('offline');
      const large = sample();
      large.report.records.oversized = 16;
      await push(large);
      await view('compact');
      assert.equal(await page.locator('.compact .brand .warning').count(),0);
      await view('settings');
      await click('diagnose');
      assert.match(await body(),en?/Oversized 16/:/超长 16/);
      assert.match(await body(),/2 MiB/);
      await view('overview');
      await push({...empty,health:'partial',report:{...empty.report,records:{...empty.report.records,malformed:1}}});
      assert.match(await body(),en?/could not be parsed/:/无法解析/);
      const history = sample();
      history.tasks=history.tasks.filter(t=>t.kind==='read');
      history.shortlist=[];
      await push(history);
      assert.match(await body(),en?/No new results/:/已连接，暂无新结果/);
      await push({...history,report:{...history.report,index:'missing'}});
      assert.match(await body(),en?/Title index missing/:/缺少标题索引/);
      await push({...sample(),showTitles:false});
      await click('reveal');
      await push({...sample(),showTitles:false},true);
      await click('notifications');
      assert.equal((await message('reveal')).active,false);
      await click('back');
      assert.equal(await page.locator('[data-open]').count(),0);
      assert.deepEqual(faults,[]);
      console.log('PASS',locale,scale+'x','privacy, demo, recovery, copy, task states, links and layout');
      await page.close();
    }

    // The offline fixture reuses production JS and CSS with an in-memory bridge.
    const demo = await browser.newPage({viewport:{width:920,height:760},reducedMotion:'reduce'});
    const errors = [];
    demo.on('pageerror',e=>errors.push(e.message));
    demo.setDefaultTimeout(4000);
    await demo.goto(pathToFileURL(path.join(repo,'docs/design/cat-island/demo.html')).href);
    const action = name => demo.locator('[data-action="'+name+'"]').first().click();
    await action('overview');
    await action('settings');
    await action('toggleTitles');
    await action('back');
    await action('reveal');
    assert.ok((await demo.locator('[data-open]').count()) > 0);
    await action('more');
    assert.equal(await demo.locator('[data-open]').count(),0);
    await action('settings');
    await action('diagnose');
    await action('reset');
    await action('confirm');
    await action('restore');
    await action('confirm');
    await action('demo');
    await action('simulate');
    await action('exitDemo');
    await action('settings');
    await action('toggleTitles');
    await action('back');
    await demo.locator('[data-open]').first().click();
    await demo.locator('.compact').waitFor();
    assert.deepEqual(errors,[]);
    console.log('PASS standalone offline fixture');
    await demo.close();
  } finally {
    await browser.close();
  }
}

run().catch(e=>{console.error(e);process.exitCode=1;});
