// Browser transport only. Rust renders the screen and computes every metric.
(() => {
  const live=document.querySelector('#live');
  let generation=0;
  const options={"network-table":{column:0,dir:1,query:""},"docker-table":{column:1,dir:1,query:""}};
  const failures=new Set(), timers=new Map(), controllers=new Map();
  function setStatus(k,err){if(err) failures.add(k);else failures.delete(k);
    document.querySelector('#connection').textContent=failures.size?'Connection interrupted · showing last sample':'';}
  // Patch changed cells, preserving DOM, focus and scroll on ordinary ticks.
  function patch(a,b){
    if(a.nodeType!==b.nodeType||a.nodeName!==b.nodeName){a.replaceWith(b.cloneNode(true));return;}
    if(a.nodeType===3){if(a.data!==b.data)a.data=b.data;return;}
    if(a.nodeType!==1)return;
    for(const k of a.getAttributeNames())if(!b.hasAttribute(k))a.removeAttribute(k);
    for(const k of b.getAttributeNames())if(a.getAttribute(k)!==b.getAttribute(k))a.setAttribute(k,b.getAttribute(k));
    for(let i=0;i<b.childNodes.length;i++){if(a.childNodes[i])patch(a.childNodes[i],b.childNodes[i]);else a.append(b.childNodes[i].cloneNode(true));}
    while(a.childNodes.length>b.childNodes.length)a.lastChild.remove();
  }
  function applyTables(el){
    for(const t of el.querySelectorAll('table[id]')){
      const sort=options[t.id];if(!sort)continue;
      t.querySelectorAll('th').forEach((th,i)=>{if(i===sort.column)th.setAttribute('aria-sort',sort.dir===1?'ascending':'descending');else th.removeAttribute('aria-sort');});
      const body=t.tBodies[0], val=row=>{let cell=row.cells[sort.column];return cell.dataset.key??cell.textContent;};
      const nums=t.id==='network-table'?sort.column>=1:sort.column>=3;
      const sorted=Array.from(body.rows).sort((a,b)=>{let x=val(a),y=val(b);return sort.dir*(nums?Number(x)-Number(y):x.localeCompare(y,undefined,{numeric:true}));});
      sorted.forEach((row,i)=>{row.hidden=!Array.from(row.cells).some(c=>c.textContent.toLowerCase().includes(sort.query));if(body.rows[i]!==row)body.insertBefore(row,body.rows[i]||null);});
    }
  }
  document.addEventListener('input',e=>{const tools=e.target.closest('.tools');if(tools&&e.target.type==='search'){options[tools.dataset.for].query=e.target.value.toLowerCase();applyTables(tools.parentElement);}});
  document.addEventListener('click',e=>{
    const sortBtn=e.target.closest('.sort');if(sortBtn){const t=sortBtn.closest('table'),sort=options[t.id],col=sortBtn.closest('th').cellIndex;sort.dir=sort.column===col?-sort.dir:1;sort.column=col;applyTables(t.closest('section'));return;}
    const action=e.target.closest('[data-action]');if(!action)return;const tools=action.closest('.tools'),t=document.getElementById(tools.dataset.for);
    if(action.dataset.action==='expand'){
      const active=document.body.dataset.expanded===t.id;
      if(active){delete document.body.dataset.expanded;}else{document.body.dataset.expanded=t.id;}
      action.setAttribute('aria-expanded',String(!active));return;
    }
    const csv=Array.from(t.rows).filter(r=>!r.hidden).map(r=>Array.from(r.cells,c=>{let v=(c.getAttribute('aria-label')||c.textContent).trim();if(/^[=+@-]/.test(v))v="'"+v;return '"'+v.replaceAll('"','""')+'"';}).join(',')).join('\r\n');
    const blob=URL.createObjectURL(new Blob([csv],{type:'text/csv;charset=utf-8'}));const a=document.createElement('a');a.href=blob;a.download='kennitoring-'+t.id+'.csv';a.click();setTimeout(()=>URL.revokeObjectURL(blob),1000);
  });
  document.addEventListener('keydown',e=>{if(e.key==='Escape'&&document.body.dataset.expanded){const id=document.body.dataset.expanded;delete document.body.dataset.expanded;const button=document.querySelector('[data-for="'+id+'"] [data-action=expand]');if(button){button.setAttribute('aria-expanded','false');button.focus();}}});
  const intervals={system:1000,containers:5000,infra:15000};
  function schedule(k,ms,g){timers.set(k,setTimeout(()=>tick(k,g),ms));}
  async function tick(k,g){if(g!==generation||!live.checked||document.hidden)return;
    const c=new AbortController();controllers.set(k,c);
    try{const r=await fetch('/fragment/'+k,{signal:c.signal,cache:'no-store'});if(!r.ok)throw Error();
      const html=await r.text();if(g!==generation)return;
      const el=document.getElementById(k),copy=el.cloneNode(false);copy.innerHTML=html;applyTables(copy);patch(el,copy);setStatus(k,false);
    }catch(e){if(g===generation&&e.name!=='AbortError')setStatus(k,true);}finally{if(g===generation)schedule(k,intervals[k],g);}
  }
  function restart(immediate){generation++;for(const t of timers.values())clearTimeout(t);for(const c of controllers.values())c.abort();if(live.checked&&!document.hidden)for(const k of Object.keys(intervals))schedule(k,immediate?0:(k==='infra'?900:intervals[k]),generation);}
  live.addEventListener('change',()=>restart(true));document.addEventListener('visibilitychange',()=>restart(true));applyTables(document);restart(false);
})();
