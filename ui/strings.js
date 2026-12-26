'use strict';

// Only Disland's own labels are translated. Session names stay in the
// original language and are escaped at the point of rendering.
const messages = {
  'zh-CN': {
    theme:'黑猫值班', tasks:'任务', back:'返回', collapse:'收起', more:'更多',
    settings:'灵动岛设置', language:'界面语言', system:'跟随系统',
    tether:'显示拉绳小猫', tetherHint:'下拉查看速览，上推收起',
    greeting:'完成时小猫问候', greetingHint:'任务完成后，小猫会悄悄挥爪',
    pull:'拉动小猫展开', push:'拉动小猫收起',
    pullHint:'下拉或点按小猫展开', pushHint:'上推或点按小猫收起',
    greet:n => n === 1 ? '做好啦，喵！' : n + ' 项完成啦！',
    status:{unread:'未读', running:'进行中', read:'已读'},
    phase:{running:'进行中', completed:'已完成', failed:'失败', interrupted:'已中断'},
    activity:{
      command:'最近执行了命令', fileChange:'最近更新了文件', tool:'最近调用了工具',
      search:'最近进行了搜索', image:'最近查看了图片', progress:'已更新任务进展'
    },
    summary:{
      running:'正在处理任务', completed:'本轮执行已完成',
      failed:'本轮执行失败', interrupted:'本轮执行已中断'
    },
    elapsed:{completed:'执行用时 ', failed:'失败 · 用时 ', interrupted:'已中断 · 用时 '},
    duration:(h,m,s) => h ? `${h} 小时 ${m} 分` : m ? `${m} 分 ${s} 秒` : s ? `${s} 秒` : '不到 1 秒',
    now:'刚刚', minutes:n => n + ' 分钟前', hours:n => n + ' 小时前', days:n => n + ' 天前',
    date:d => `${d.getMonth()+1} 月 ${d.getDate()} 日`,
    comma:'，', period:'。', untitled:'未命名任务',
    expand:'展开任务速览', all:'全部', filter:'状态筛选',
    empty:{all:'暂无任务', unread:'没有未读结果', running:'暂无进行中的任务'},
    caughtUp:'任务已全部查看', reminders:n => `还有 ${n} 条历史提醒`,
    reminderHint:'还有手动保留的历史提醒', history:'历史', previous:'历史轮次',
    kept:'已手动保留未读', missing:'此任务已不在本地列表中',
    open:'在 Codex 打开', details:'查看详情', retryOpen:'重试打开',
    read:'标为已读', unread:'标为未读', viewed:'查看结果并标为已读',
    offline:'状态暂不可用', partial:'部分任务读取失败', saveFailed:'本地状态未保存',
    lastSync:'上次同步', retry:'重试',
    error:{
      invalid:'会话编号不可用，已保留本地详情。',
      unavailable:'未找到 Codex，请检查桌面客户端是否已安装。',
      unconfirmed:'已请求打开会话，暂时无法确认跳转。请检查 Codex 侧栏，或展开对应项目后重试。',
      failed:'未能唤起 Codex，请稍后重试。'
    }
  },
  en: {
    theme:'Cat on duty', tasks:'tasks', back:'Back', collapse:'Collapse', more:'More',
    settings:'Island settings', language:'Language', system:'System',
    tether:'Show hanging cat', tetherHint:'Pull down to expand, push up to collapse',
    greeting:'Greet on completion', greetingHint:'The cat waves when a task finishes',
    pull:'Pull the cat to expand', push:'Push the cat to collapse',
    pullHint:'Pull down or click to expand', pushHint:'Push up or click to collapse',
    greet:n => n === 1 ? 'All done, meow!' : n + ' tasks done!',
    status:{unread:'Unread', running:'Running', read:'Read'},
    phase:{running:'Running', completed:'Completed', failed:'Failed', interrupted:'Interrupted'},
    activity:{
      command:'Ran a command', fileChange:'Updated files', tool:'Used a tool',
      search:'Searched the web', image:'Viewed an image', progress:'Updated progress'
    },
    summary:{
      running:'Working on this task', completed:'Task completed',
      failed:'Task failed', interrupted:'Task interrupted'
    },
    elapsed:{completed:'Completed in ', failed:'Failed · ', interrupted:'Interrupted · '},
    duration:(h,m,s) => h ? `${h}h ${m}m` : m ? `${m}m ${s}s` : s ? `${s}s` : 'under 1s',
    now:'Just now', minutes:n => n + ' min ago', hours:n => n + ' hr ago',
    days:n => n === 1 ? '1 day ago' : n + ' days ago',
    date:new Intl.DateTimeFormat('en',{month:'short',day:'numeric'}).format,
    comma:', ', period:'. ', untitled:'Untitled task',
    expand:'Expand task overview', all:'All', filter:'Filter by status',
    empty:{all:'No tasks yet', unread:'No unread results', running:'No tasks running'},
    caughtUp:'All caught up', reminders:n => n === 1 ? '1 earlier reminder' : `${n} earlier reminders`,
    reminderHint:'Earlier tasks marked as unread', history:'Earlier', previous:'Earlier turn',
    kept:'Kept unread', missing:'This task is no longer in the local list',
    open:'Open in Codex', details:'View details', retryOpen:'Try again',
    read:'Mark as read', unread:'Mark as unread', viewed:'View result and mark as read',
    offline:'Status unavailable', partial:'Some tasks could not be read', saveFailed:'Local changes not saved',
    lastSync:'Last sync', retry:'Retry',
    error:{
      invalid:'Invalid conversation ID. You can still view the task here.',
      unavailable:'Codex was not found. Check that the desktop app is installed.',
      unconfirmed:'Could not confirm that Codex opened this conversation. Expand the project in the Codex sidebar and try again.',
      failed:'Could not open Codex. Try again later.'
    }
  }
};

function taskSummary(task, copy) {
  if (task.phase === 'running') return copy.activity[task.activity] || copy.summary.running;
  if (task.durationMs == null) return copy.summary[task.phase];
  const seconds = Math.floor(task.durationMs / 1000);
  const elapsed = copy.duration(Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60);
  return copy.elapsed[task.phase] + elapsed;
}
