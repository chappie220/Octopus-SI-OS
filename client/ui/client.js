// The document owns presentation and draft state. The native worker owns the session and network.
(() => {
  const root = document.getElementById('app');
  function measureViewport() {
    const height = window.visualViewport ? window.visualViewport.height : window.innerHeight;
    if (height > 0) document.documentElement.style.setProperty('--octopus-viewport-height', Math.round(height) + 'px');
  }
  measureViewport();
  window.addEventListener('resize', measureViewport);
  window.visualViewport?.addEventListener('resize', measureViewport);
  let frame, locale = 'en', pending = null, queued = null, drawer = false, taskOptions = false;
  const visits = [];
  let visitIndex = -1, travelTarget = null;
  let geometry, stopScene, version = 0, composedReply = null;
  const narrow = matchMedia('(max-width: 700px)');
  const labels = {Home:'主页', Tasks:'任务', Applications:'应用', Plugins:'插件', Drivers:'驱动', Settings:'设置',
    'New Task':'新建任务', Forward:'前进', Back:'返回', Navigation:'导航', History:'历史记录', Language:'语言', Disconnect:'断开连接', Send:'发送',
    Search:'搜索', General:'通用', Project:'项目', Agent:'智能体', 'System language':'跟随系统', 'Task options':'任务选项',
    'Copy Markdown':'复制 Markdown', 'No matches':'没有匹配结果', 'Edit Home agent':'编辑主页智能体', 'Long-term memory':'长期记忆', Activity:'活动', Options:'选项', 'Server address':'服务器地址'};
  const t = label => locale.toLowerCase().startsWith('zh') ? labels[label] || label : label;
  function el(tag, cls, text) {
    const node = document.createElement(tag);
    if (cls) node.className = cls;
    if (text != null) node.textContent = text;
    return node;
  }
  function box(tag, cls, ...children) {
    const node = el(tag, cls);
    node.append(...children.filter(Boolean));
    return node;
  }
  function glyph(name) {
    const ns = 'http://www.w3.org/2000/svg', svg = document.createElementNS(ns, 'svg'), use = document.createElementNS(ns, 'use');
    svg.setAttribute('aria-hidden','true'); svg.setAttribute('class','glyph'); use.setAttribute('href','#icon-'+name);
    svg.append(use); return svg;
  }
  function button(label, click, cls, icon, caption = true) {
    const b = el('button', cls);
    b.type = 'button'; b.title = label; b.setAttribute('aria-label',label);
    if (icon) b.append(glyph(icon));
    if (caption) b.append(document.createTextNode(label));
    b.onclick = click;
    return b;
  }
  function iconButton(label, icon, click, cls='icon-button') {
    return button(label, click, cls, icon, false);
  }
  function post(action, fields = {}, value = '') {
    const bridge = window.octopusNative || window.ipc;
    bridge.postMessage(JSON.stringify({action,fields,value}));
  }
  function readFields() {
    return Object.fromEntries(Array.from(root.querySelectorAll('[data-field]'), n => [n.dataset.field, n.type === 'checkbox' ? String(n.checked) : n.value]));
  }
  function submit(action, value = '') {
    if (pending) {
      if (action !== 'poll' && pending.action === 'poll') queued = {action,value};
      return;
    }
    if (action !== 'poll') drawer = false;
    pending = {action, fields:readFields()};
    root.classList.toggle('working', !['ready','poll','language'].includes(action));
    post(action, pending.fields, value);
  }
  function paintReply(reply) {
    const request = pending;
    pending = null;
    root.classList.remove('working');
    if (reply.frame) {
      const active = document.activeElement;
      const context = {
        fields:readFields(), focus:active?.dataset.field, caret:active?.selectionStart,
        scroll:root.querySelector('[data-scroll]')?.scrollTop || 0,
        sideScroll:root.querySelector('.task-list')?.scrollTop || 0,
        follow:(() => {const n = root.querySelector('[data-scroll]');return !n || n.scrollHeight-n.clientHeight-n.scrollTop < 32;})()
      };
      const stay = frame && frame.view === reply.frame.view && frame.route === reply.frame.route && Boolean(frame.composer) === Boolean(reply.frame.composer);
      const preserve = stay && (['poll','language'].includes(request?.action) || reply.frame.error);
      if (stay && request?.action === 'send' && context.fields.message !== request.fields.message) {
        context.editedWhileSending = true;
      }
      const sameReply = frame?.home_message_id === reply.frame.home_message_id;
      frame = reply.frame; locale = reply.locale || 'en';
      if (!frame.navigation) {
        visits.length = 0; visitIndex = -1;
      } else if (frame.route && frame.route !== visits[visitIndex]) {
        if (travelTarget !== null && frame.route === visits[travelTarget]) visitIndex = travelTarget;
        else {visits.splice(visitIndex + 1);visits.push(frame.route);visitIndex = visits.length - 1;}
      }
      if (request?.action !== 'poll') travelTarget = null;
      document.documentElement.lang = locale;
      if (!stay) taskOptions = false;
      render();
      for (const n of root.querySelectorAll('[data-field]')) {
        if ((preserve || (context.editedWhileSending && n.dataset.field==='message')) && Object.prototype.hasOwnProperty.call(context.fields,n.dataset.field)) {
          if (n.type === 'checkbox') n.checked = context.fields[n.dataset.field] === 'true';
          else n.value = context.fields[n.dataset.field];
        }
        if (stay && n.dataset.field === context.focus) {
          n.focus({preventScroll:true});
          if (context.caret != null && n.setSelectionRange && n.type !== 'url') {
            const at = Math.min(n.value.length,context.caret); n.setSelectionRange(at,at);
          }
        }
      }
      root.querySelectorAll('textarea').forEach(autosize);
      const scroller = root.querySelector('[data-scroll]');
      if (scroller) scroller.scrollTop = frame.tail && (!stay || context.follow) ? scroller.scrollHeight : stay && sameReply ? context.scroll : 0;
      const sidebar = root.querySelector('.task-list'); if (sidebar && stay) sidebar.scrollTop = context.sideScroll;
    }
    if (queued) { const next = queued; queued = null; submit(next.action,next.value); }
  }
  let composing = false;
  root.addEventListener('compositionstart', () => {composing=true;});
  root.addEventListener('compositionend', () => {composing=false;if(composedReply){const r=composedReply;composedReply=null;paintReply(r);}});
  window.octopusReceive = reply => {
    if(composing && pending?.action === 'poll' && reply.frame) composedReply=reply;
    else paintReply(reply);
  };
  function input(c) {
    let n;
    if (c.kind==='choice') {
      n=el('select');
      c.choices.forEach(item=>n.add(new Option(item.label,item.key)));
      n.value=c.value;
    } else if (c.mode==='multiline') {
      n=el('textarea');n.rows=2;n.value=c.text;n.oninput=()=>autosize(n);
    } else {
      n=el('input');n.type=c.kind==='check'?'checkbox':c.mode==='password'?'password':c.mode==='url'?'url':'text';
      if(c.kind==='check') n.checked=c.checked;else n.value=c.text || '';
    }
    n.dataset.field=c.id;
    const label=c.caption || c.hint || c.label;
    n.setAttribute('aria-label',label);
    if(c.hint) n.placeholder=c.hint;
    if(c.id==='token') n.autocomplete='off';
    return n;
  }
  function autosize(n) { n.style.height='auto';n.style.height=Math.min(n.scrollHeight,152)+'px'; }
  function control(c) {
    switch(c.kind) {
      case 'button': {
        const b=button(c.label,()=>submit(c.event),'action'); b.disabled=!c.enabled;return b;
      }
      case 'section': {
        const add=iconButton(c.add_label,'plus',()=>submit(c.action.event));add.disabled=!c.action.enabled;
        return box('div','section-heading',el('span','',c.label),add);
      }
      case 'note':return el(c.quiet?'p':'h3',c.quiet?'muted':'',c.text);
      case 'choice':case 'input':return box('label','field',el('span','',c.caption || c.hint),input(c));
      case 'check':return box('label','check',input(c),document.createTextNode(c.label));
      case 'browser_link':return button(c.label,()=>post('external',{},c.url),'action');
      case 'copy':return button(c.label,()=>post('clipboard',{},c.value),'action','copy');
      case 'message':return message(c);
    }
  }
  function message(c) {
    const article=el('article','message '+c.style);
    if(c.style==='assistant') {
      const body=el('div','markdown');
      // HTML is produced by the embedded Markdown parser, with raw HTML escaped.
      body.innerHTML=c.html || '';
      body.querySelectorAll('a').forEach(a=>{
        const url=a.getAttribute('href') || '';
        if(!/^https?:\/\//i.test(url)) a.removeAttribute('href');
        else a.onclick=e=>{e.preventDefault();post('external',{},url);};
      });
      article.append(body,iconButton(t('Copy Markdown'),'copy',()=>post('clipboard',{},c.text),'message-copy icon-button'));
    } else {
      article.append(el('small','',c.speaker),el('div','literal',c.text));
    }
    return article;
  }
  function composer(controls, newTask=false) {
    const field = controls.find(c=>c.kind==='input' && c.mode==='multiline');
    const action = controls.find(c=>c.kind==='button');
    if(!field || !action) return el('div');
    const edit=input(field);
    const send=()=>{if(edit.value.trim() && action.enabled)submit(action.event);};
    edit.onkeydown=e=>{
      if(e.key==='Enter' && !e.isComposing && !e.shiftKey && (!matchMedia('(pointer:coarse)').matches || e.ctrlKey || e.metaKey)){
        e.preventDefault();send();
      }
    };
    const b=iconButton(action.enabled?t('Send'):action.label,'send',send,'send');b.disabled=!action.enabled;
    const form=el('div','composer');
    if(newTask){
      const choices=controls.filter(c=>c.kind==='choice');
      form.append(box('div','composer-picks',...choices.map(c=>box('label','pick',glyph(c.id==='project'?'tasks':'user'),input(c)))));
    }
    form.append(edit);
    const tools=box('div','composer-tools');
    if(newTask) {
      const details=box('div','options',...controls.filter(c=>c.id==='title'||c.kind==='check').map(control));
      details.hidden=!taskOptions;
      tools.append(iconButton(t('Options'),'plus',()=>{taskOptions=!taskOptions;details.hidden=!taskOptions;}));
      form.append(details);
    } else {
      const options = box('div','composer-menu',button(t('New Task'),()=>submit('task_canvas'),'menu-row','tasks'));
      if(frame.action?.event==='task:home') options.append(button(t('History'),()=>submit('task:home'),'menu-row','tasks'));
      options.hidden=true;
      const toggle=iconButton(t('Options'),'plus',()=>{options.hidden=!options.hidden;toggle.setAttribute('aria-expanded',String(!options.hidden));});
      tools.append(toggle,options);
    }
    tools.append(b);form.append(tools);
    return form;
  }
  const routes={Home:'home',Tasks:'tasks',Applications:'applicationsRail',Plugins:'plugins',Drivers:'driversRail',Settings:'settings'};
  function navButton(label,current,withText=false) {
    const active=label===current;
    const icon=routes[label]+(active && ['Home','Tasks','Applications','Drivers'].includes(label)?'Filled':'');
    const b=button(t(label),()=>submit(label==='Tasks'?'task_canvas':'open:'+label),'rail-button',icon,withText);
    if(active)b.setAttribute('aria-current','page');
    return b;
  }
  function language() {
    const n=el('select','language');n.setAttribute('aria-label',t('Language'));
    n.add(new Option(t('Language'),'',true,true));n.options[0].disabled=true;
    [['system',t('System language')],['en','English'],['zh-CN','简体中文']].forEach(([k,v])=>n.add(new Option(v,k)));
    n.onchange=()=>submit('language',n.value);
    return n;
  }
  function login() {
    const form=el('form','welcome-lock-form welcome-agent-form');
    form.append(el('h1','welcome-title',frame.body[0].text));
    for(const c of frame.body.filter(c=>c.kind==='input')){
      const field=input(c);field.className='welcome-lock-input';field.required=true;
      form.append(box('label','',document.createTextNode(c.hint),box('span','welcome-lock-row',field)));
    }
    if(frame.error)form.append(el('p','error',frame.error));
    const connect=frame.body.find(c=>c.kind==='button');
    const go=el('button','welcome-lock-primary',connect.label);go.disabled=!connect.enabled;form.append(go);
    form.onsubmit=e=>{e.preventDefault();submit(connect.event);};
    return box('main','welcome welcome-agent',box('header','welcome-top',box('div','welcome-brand',glyph('octopus'),el('span','welcome-brand-name','Octopus OS')),language()),box('div','welcome-stage',form));
  }
  function home() {
    const scene=el('div','voice-home-scene');
    const heading=box('header','voice-session-heading',el('h1','',frame.heading));
    if(frame.home_environment)heading.append(box('div','voice-session-status',el('span','',frame.home_environment)));
    heading.append(box('div','home-actions',button(t('Edit Home agent'),()=>submit('edit_agent:octopus'),'home-edit','settings'),button(t('Long-term memory'),()=>submit('memory:octopus'),'home-edit')));
    const content=el('div','home-response-stage__content');
    if(!frame.welcome_mark)content.append(box('article','home-response-output',...frame.body.map(control)));
    const scroll=box('div','home-response-stage__viewport',content);scroll.dataset.scroll='';
    const stage=box('section','home-response-stage '+(frame.compact_reply?'is-compact':'is-expanded')+(frame.welcome_mark?' is-empty':' has-response'),
        box('div','home-response-stage__body',scroll));
    const footer=box('div','home-response-stage__composer-footer',box('div','home-response-stage__composer',frame.composer && composer(frame.composer)));
    if (frame.action?.event === 'task:home') {
      footer.append(button(t('Activity'),()=>submit('task:home'),'home-activity','chevronDown'));
    }
    stage.append(footer);
    const view=box('section','voice-view has-home-composer',scene,heading,box('main','voice-session-stage',stage));
    const metrics=()=>{stage.style.setProperty('--home-stage-height',stage.clientHeight+'px');stage.style.setProperty('--home-composer-height',footer.offsetHeight+'px');};
    geometry=new ResizeObserver(metrics);geometry.observe(stage);geometry.observe(footer);
    const id=version;requestAnimationFrame(()=>{if(id===version)stopScene=startHomeScene(scene);});
    return view;
  }
  function taskSidebar() {
    const list=el('aside','task-list');
    const rows=frame.task_sidebar || [];
    for(let i=0;i<rows.length;i++){
      const c=rows[i];
      if(c.kind==='button'){
        const b=button(c.label,()=>submit(c.event),'task-row',c.event.startsWith('task_project:')?'tasks':null);
        b.disabled=!c.enabled;
        if(c.event.startsWith('task:') && rows[i+1]?.kind==='note')b.append(el('small','',rows[++i].text));
        list.append(b);
      } else if(c.kind==='section') {
        const row=control(c), name=row.firstChild;
        const target={new_agent:'open:Agents',new_project:'open:Projects',new_task:'open:Tasks'}[c.action.event];
        if(target)name.replaceWith(button(c.label,()=>submit(target),'section-link'));
        list.append(row);
      } else list.append(control(c));
    }
    return list;
  }
  function taskCanvas() {
    return box('section','task-canvas',box('div','task-center',glyph('octopus'),el('h1','',frame.body[0]?.text),composer(frame.body,true)));
  }
  function catalog() {
    const panel=el('section','document'),content=el('div','document-inner');
    panel.dataset.scroll='';panel.append(content);
    content.append(el('h1','',frame.heading));
    if(frame.action && frame.action.event!=='task:home')content.append(control(frame.action));
    if(['Applications','Drivers','Agents'].includes(frame.view)){
      const filter=el('input','filter');filter.type='search';filter.placeholder=t('Search');filter.setAttribute('aria-label',t('Search'));
      content.append(filter);
      const groups=frame.body.some(c=>c.kind==='group')?frame.body:[{label:'',items:frame.body}];
      for(const group of groups){
        const section=el('section','catalog-section');
        if(group.label)section.append(el('h2','',group.label));
        const grid=el('div','catalog-grid');let card;
        for(const c of group.items){
          if(!card || (c.kind==='note' && !c.quiet)){
            card=el('div','catalog-item');grid.append(card);
            card.append(glyph(routes[frame.destination]||'user'));
          }
          card.append(control(c));
        }
        section.append(grid);content.append(section);
      }
      const empty=el('p','muted',t('No matches'));empty.hidden=true;
      filter.oninput=()=>{
        const q=filter.value.trim().toLowerCase();
        for(const row of content.querySelectorAll('.catalog-item')) row.hidden=!row.textContent.toLowerCase().includes(q);
        for(const section of content.querySelectorAll('.catalog-section')) section.hidden=!section.querySelector('.catalog-item:not([hidden])');
        empty.hidden=!!content.querySelector('.catalog-item:not([hidden])');
      };
      content.append(empty);
    } else content.append(...frame.body.map(control));
    return panel;
  }
  function conversation() {
    const log=box('div','chat-log',box('div','chat-column',...frame.body.map(control)));log.dataset.scroll='';
    return box('section','conversation',log,box('div','chat-footer',composer(frame.composer)));
  }
  function menu(anchor) {
    document.querySelector('.account-menu')?.remove();
    const pop=box('div','account-menu',language(),button(t('Settings'),()=>submit('open:Settings'),'menu-row','settings'),button(t('Disconnect'),()=>submit('disconnect'),'menu-row','navigateBack'));
    anchor.after(pop);pop.querySelector('select').focus();
    const outside=e=>{if(!pop.contains(e.target)&&e.target!==anchor){pop.remove();document.removeEventListener('pointerdown',outside,true);}};
    document.addEventListener('pointerdown',outside,true);
  }
  function toggleDrawer() {
    drawer=!drawer;root.classList.toggle('drawer-open',drawer);
  }
  function travel(step) {
    const target=visitIndex+step;
    if(target<0 || target>=visits.length || (pending && pending.action!=='poll'))return;
    travelTarget=target;submit(visits[target]);
  }
  window.octopusBack=()=>{
    if(drawer){toggleDrawer();return true;}
    if(document.querySelector('.account-menu')){document.querySelector('.account-menu').remove();return true;}
    if(!frame?.navigation)return false;
    if(visitIndex>0)travel(-1);else submit('back');return true;
  };
  function render(){
    version++;geometry?.disconnect();stopScene?.();stopScene=null;
    root.textContent='';root.classList.toggle('drawer-open',drawer);
    if(!frame.navigation){root.append(login());return;}
    const current=frame.destination;
    const rail=box('nav','navigation-rail',box('div','navigation-rail-destinations',...Object.keys(routes).filter(k=>k!=='Settings').map(k=>navButton(k,current))));
    const account=button(t('Settings'),()=>menu(account),'navigation-rail-avatar','user',false);rail.append(account);
    const back=iconButton(t('Back'),'navigateBack',()=>travel(-1));back.disabled=visitIndex<=0;
    const forward=iconButton(t('Forward'),'navigateBack',()=>travel(1),'icon-button forward');forward.disabled=visitIndex>=visits.length-1;
    const bar=box('header','app-titlebar',
      iconButton(t('Navigation'),'sidebarOpen',toggleDrawer,'mobile-menu icon-button'),
      back,forward,
      box('span','page-label',glyph(routes[current]||'tasks'),document.createTextNode(frame.task_canvas ? t('Tasks') : frame.heading)));
    if(frame.action?.event==='task:home')bar.append(iconButton(t('History'),'activityOptions',()=>submit('task:home'),'title-action icon-button'));
    const page=el('main','app-shell-page');
    if(frame.task_sidebar)page.append(taskSidebar());
    if(['Settings','Plugins'].includes(current)){
      page.append(box('aside','settings-list',navButton('Settings',current,true),navButton('Plugins',current,true),language()));
    }
    const workspace=el('div','workspace-panel'+(current==='Home'?' is-voice':''));
    if(frame.error)workspace.append(el('div','error',frame.error));
    workspace.append(current==='Home'?home():frame.task_canvas?taskCanvas():frame.composer?conversation():catalog());
    page.append(workspace);
    const dismiss=button(t('Navigation'),toggleDrawer,'drawer-dismiss',null,false);
    root.append(box('div','app-shell',bar,rail,page,dismiss));
  }
  window.octopusRefreshLanguage=()=>submit('language');
  document.addEventListener('keydown',e=>{if(e.key==='Escape')window.octopusBack();});
  narrow.addEventListener?.('change',()=>{drawer=false;root.classList.remove('drawer-open');});
  setInterval(()=>{if(frame?.navigation && !document.hidden && !composing)submit('poll');},3000);
  submit('ready');
})();
