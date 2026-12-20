import test from 'node:test';
import assert from 'node:assert/strict';
import {createPhotoEditor} from '../chat-editor.mjs';

const stale='The PhotoCraft document or revision changed';
const inspect={name:'doc_inspect',arguments:{}};
const edit={name:'command_run',arguments:{id:'layer.new.layer',params:{name:'Next'}}};
const noop=()=>{};

async function setup(t) {
  const lifetime=new AbortController(), calls=[], applied=[], tickets=new Set();
  t.after(()=>lifetime.abort());
  const s={generation:'a'.repeat(32),ownerId:'owner',workspaceId:'A',instanceId:'window',sessionId:'session',
    documentId:'7',path:null,revision:'2',resourceId:'draft:7',humanGeneration:0};
  const hook={tick:noop,reply:noop};
  let ticks=0;
  const frame={contentDocument:{},contentWindow:{
    requestAnimationFrame(cb){return setImmediate(()=>{hook.tick(++ticks);cb();});},
    cancelAnimationFrame:clearImmediate,
  }};
  const native={async photoTool(body,admit){
    const action=JSON.parse(body.args);
    admit();
    calls.push(action);
    const reply={generation:s.generation,documentId:body.documentId,projectState:{documentId:'7',available:true,
      capturable:true,unfinishedEdit:false,operationPending:false,revision:s.revision}};
    if(hook.reply(reply,action))return reply;
    if(action.name==='command_run')applied.push(action);
    return {...reply,result:JSON.stringify({revision:s.revision,result:{observed:s.revision}})};
  }};
  const editor=createPhotoEditor({state:()=>({...s}),frame,native,files:{check:noop},
    authorize:candidate=>assert.ok(tickets.delete(candidate))});
  const writer=await editor.openWriter(lifetime.signal,()=>true,noop);
  const send=(args,cancel=new AbortController(),check=noop)=>{
    const candidate={};
    tickets.add(candidate);
    return writer.write('photocraft-mcp',args,candidate,check,cancel.signal);
  };
  return {s,frame,calls,applied,hook,send,lifetime,ticks:()=>ticks};
}

test('human undo arriving on the next frame precedes one explicit inspection, never a queued edit',async t=>{
  const f=await setup(t);
  await f.send(inspect);
  assert.equal(f.ticks(),0);
  f.s.humanGeneration++;
  assert.equal((await f.send(edit)).applied,false);
  assert.equal(f.calls.length,1);
  f.hook.tick=n=>{if(n===2)f.s.revision='3';};
  const read=await f.send(inspect);
  assert.equal(read.revision,'3');
  assert.deepEqual(f.calls.map(c=>[c.name,c.revision]),[['doc_inspect','2'],['doc_inspect','3']]);
  assert.deepEqual(f.applied,[]);
  await f.send(edit);
  assert.equal(f.applied.length,1);
});

for(const action of [inspect,edit])test(action.name+' rejected by the revision check keeps only the same canvas for a fresh inspection',async t=>{
  const f=await setup(t);
  if(action===inspect)f.s.humanGeneration++;
  f.hook.reply=packet=>{
    f.s.revision=packet.projectState.revision='3';
    packet.message=stale;
    return true;
  };
  assert.deepEqual(await f.send(action),{status:'document-changed',applied:false,revision:'3'});
  f.hook.reply=noop;
  assert.equal((await f.send(edit)).applied,false);
  assert.equal(f.calls.length,1);
  assert.equal((await f.send(inspect)).revision,'3');
  assert.deepEqual(f.calls.map(v=>v.name),[action.name,'doc_inspect']);
  assert.deepEqual(f.applied,[]);
});

for(const kind of ['typing','binding','generation','frame','workspace','owner','session','rollback','unstable','cancel','stop'])
test('pending inspection does not dispatch after '+kind,async t=>{
  const f=await setup(t),cancel=new AbortController();
  f.s.humanGeneration++;
  f.hook.tick=n=>{
    if(kind==='unstable')f.s.revision=String(n+2);
    if(n!==1)return;
    if(kind==='typing')f.s.humanGeneration++;
    if(kind==='binding')f.s.path='Pictures/Other.pcraft';
    if(kind==='generation')f.s.generation='b'.repeat(32);
    if(kind==='workspace')f.s.workspaceId='B';
    if(kind==='frame')f.frame.contentDocument={};
    if(kind==='owner')f.s.ownerId='changed';
    if(kind==='session')f.s.sessionId='changed';
    if(kind==='rollback')f.s.revision='1';
    if(kind==='cancel')cancel.abort();
    if(kind==='stop')f.lifetime.abort();
  };
  const pending=f.send(inspect,cancel);
  if(['cancel','stop'].includes(kind))await assert.rejects(pending,{name:'AbortError'});
  else assert.equal((await pending).applied,false);
  assert.deepEqual(f.calls,[]);
});

for(const kind of ['different error','revision mismatch','different document','binding','newer input','unfinished','pending','result','bytes'])
test('uncertain native outcome still retires the writer for '+kind,async t=>{
  const f=await setup(t);
  f.hook.reply=packet=>{
    packet.message=kind==='different error'?'Unexpected':stale;
    f.s.revision=packet.projectState.revision='3';
    if(kind==='revision mismatch')packet.projectState.revision='4';
    if(kind==='different document')packet.projectState.documentId='8';
    if(kind==='binding')f.s.path='Elsewhere.pcraft';
    if(kind==='newer input')f.s.humanGeneration++;
    if(kind==='unfinished')packet.projectState.unfinishedEdit=true;
    if(kind==='pending')packet.projectState.operationPending=true;
    if(kind==='result')packet.result='{}';
    if(kind==='bytes')packet.bytes=new ArrayBuffer(4);
    return true;
  };
  await assert.rejects(f.send(edit),{outcome:'unknown'});
  await assert.rejects(f.send(inspect),{name:'AbortError'});
  assert.equal(f.calls.length,1);
});
