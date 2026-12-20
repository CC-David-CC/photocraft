// Signed-in WebOS glue for one native PhotoCraft account canvas. The host
// owns the window, Files and the one-use writer grants. No ambient active tab.
import {digest,pathOK,photoPath,pin,readInput,sha,verify,writeOutputs} from './account-files.mjs';
export {photoPath} from './account-files.mjs';

const fail = () => { throw new DOMException('Check the current PhotoCraft canvas.', 'AbortError'); };
const requireLive = ok => { if (!ok) fail(); };
const object = v => v !== null && typeof v === 'object' && !Array.isArray(v);
const decimal = v => typeof v === 'string' && /^(0|[1-9][0-9]{0,19})$/.test(v);
const equal = (a,b) => JSON.stringify(a) === JSON.stringify(b);
const changed = revision => ({status:'document-changed',applied:false,revision});
const text = (value,isError=false) => ({content:[{type:'text',text:JSON.stringify(value)}],isError});
const unknown = () => Object.assign(Error('Check the canvas and Files. Do not repeat the action.'),{outcome:'unknown'});
const encoder = new TextEncoder();
// The native account inbox runs before the UI handles input and publishes
// its revision. Let the editor paint before checking two consecutive samples.
// No command is issued while waiting, even if the tab stops painting.
async function settleRead(win,signal,observe) {
  const deadline = AbortSignal.any([signal,AbortSignal.timeout(3000)]);
  let previous;
  for (let n=0; n<4; n++) {
    deadline.throwIfAborted();
    await new Promise((resolve,reject)=>{
      const stop = () => { win.cancelAnimationFrame(id); reject(deadline.reason); };
      const id = win.requestAnimationFrame(()=>{
        deadline.removeEventListener('abort',stop);
        resolve();
      });
      deadline.addEventListener('abort',stop,{once:true});
    });
    deadline.throwIfAborted();
    const current = observe();
    if (n>=2 && previous === current.revision) return current;
    previous = current.revision;
  }
  fail();
}

async function preview(bytes,width,height,maxSide,screen) {
  requireLive(Number.isInteger(maxSide) && maxSide >= 1 && maxSide <= 1024);
  let image = screen ? null : new Blob([bytes],{type:'image/png'});
  if (screen || Math.max(width,height) > maxSide) {
    const bitmap = await createImageBitmap(screen ? new ImageData(new Uint8ClampedArray(bytes),width,height) : image);
    try {
      requireLive(bitmap.width === width && bitmap.height === height);
      const ratio = Math.min(1,maxSide / Math.max(width,height));
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1,Math.round(width*ratio));
      canvas.height = Math.max(1,Math.round(height*ratio));
      const ctx = canvas.getContext('2d');
      ctx.imageSmoothingQuality = 'high';
      ctx.drawImage(bitmap,0,0,canvas.width,canvas.height);
      image = await new Promise(resolve=>canvas.toBlob(resolve,'image/png'));
    } finally { bitmap.close(); }
  }
  if (!image || image.size > 3*1024*1024-1024) return text('Request a smaller preview.',true);
  const data = await new Promise((resolve,reject)=>{
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result.split(',')[1]);
    reader.onerror = reject;
    reader.readAsDataURL(image);
  });
  return {isError:false,content:[{type:'image',mimeType:'image/png',data}]};
}

// A human edit expires the reviewed revision. A read may refresh *only* this
// same canvas. Never follow a Save As, another document or another frame.
export function createPhotoEditor({state,native,frame,files,save,notifyFolder,authorize,pngSize}) {
  let writer, busy = false;
  async function openWriter(lifetime,attached,check) {
    requireLive(!busy && (!writer || writer.aborted));
    let target = state(), retired = false, ownJob;
    const win = frame.contentWindow, doc = frame.contentDocument;
    const live = () => requireLive(!retired && !lifetime.aborted && attached() &&
      frame.contentWindow === win && frame.contentDocument === doc);
    busy = true;
    try {
      live();
      await verify(files,target,lifetime);
      check();
      live();
      requireLive(equal(state(),target));
      writer = lifetime;
    } finally { busy = false; }

    async function write(id,input,candidate,guard,operation) {
      requireLive(!busy && id === 'photocraft-mcp' && writer === lifetime);
      live();
      const signal = AbortSignal.any([lifetime,operation]);
      const action = structuredClone(input);
      requireLive(object(action) && Object.keys(action).length === 2 && object(action.arguments) &&
        typeof action.name === 'string' && equal(input,action));
      const {name,arguments:args} = action;
      const {documentId,path,generation} = target;
      authorize(candidate,id,documentId,target.resourceId);
      busy = true;
      let admitted = false, capture, started = false;
      try {
        let basis = state();
        const {humanGeneration} = basis;
        let {revision} = basis;
        const current = (expected=basis) => {
          signal.throwIfAborted();
          guard();
          live();
          requireLive(equal(expected,state()) && equal(action,input));
        };
        current();
        const placement = name === 'command_run' && args.id === 'file.placeEmbedded';
        const listing = name === 'jobs_list' || name === 'control_call' && args.method === 'jobs.list';
        const cancelling = name === 'jobs_cancel';
        const sameJob = ownJob && (listing || cancelling) && equal({...target,revision},basis);
        if (!equal(target,basis) && !sameJob) {
          // An ordinary save can rotate the digest of the same file. Only an
          // explicit inspection can follow its next verified storage version.
          const next = {...target,revision,humanGeneration};
          if (target.path && basis.acceptedRevision !== target.acceptedRevision) {
            const [oldId,oldN] = target.acceptedRevision.split('.');
            const [id,n] = basis.acceptedRevision?.split('.') || [];
            if (oldId !== id || !n || BigInt(n) <= BigInt(oldN)) return changed(revision);
            next.acceptedRevision = basis.acceptedRevision;
            next.sha256 = basis.sha256;
          }
          if (name !== 'doc_inspect' || !equal(next,basis) || BigInt(revision) < BigInt(target.revision) ||
              humanGeneration < target.humanGeneration) return changed(revision);
          if (humanGeneration > target.humanGeneration) {
            basis = await settleRead(win,signal,()=>{
              const seen = state();
              requireLive(BigInt(seen.revision) >= BigInt(revision));
              revision = seen.revision;
              current({...basis,revision});
              return seen;
            });
          }
        }
        if (cancelling && (!ownJob || args.job !== ownJob))
          return text('Only the job started by this link can be cancelled.',true);
        if (name === 'doc_close' && !path) return text('Save this draft before closing.',true);
        const importing = placement || ['doc_place','doc_replace_smart_object','doc_import_data_sets'].includes(name);
        const batch = name === 'doc_export_layers' || name === 'doc_export_data_sets';
        if (batch && !photoPath(args.dir,'')) return text('Use an existing /workspace/ folder.',true);
        const screen = name === 'ui_screenshot';
        const saving = name === 'doc_save', exporting = name === 'doc_export', rendering = screen || name === 'render_preview';
        const destination = Object.hasOwn(args,'path') ? photoPath(args.path,exporting ? '.png' : '.pcraft') : saving && path;
        if ((saving || exporting) && (!destination || Object.keys(args).some(key=>key !== 'path')))
          return text('Use an exact /workspace/ path. Save as .pcraft or export to a fresh .png.',true);
        if (name === 'agent_folders' && !Object.keys(args).length)
          return text({read_folder:'/workspace/',write_folder:'/workspace/',access:'Signed-in account Files only'});
        if (rendering && (Object.keys(args).some(k=>!['index','max_side'].includes(k)) ||
            Object.hasOwn(args,'index') && (screen || args.index !== 0))) return text('Use the linked document at index 0.',true);
        let source;
        if (importing) {
          try { source = await readInput(files,name,placement ? args.params : args,pngSize,signal,current); }
          catch { current(); return text('The account input changed or could not be verified. Check Files.',true); }
          if (!source) return text('Use a bounded UTF-8 CSV or a simple 8-bit RGB or RGBA PNG.',true);
        }
        await verify(files,basis,signal);
        current();
        const command = importing ? 'mcp.import' : batch ? 'mcp.export' : saving ? 'mcp.save' : screen ? 'mcp.screen' : exporting || rendering ? 'document.export_png' : 'mcp.call';
        const body = {revision,...(saving ? {destination} : command === 'mcp.call' || batch || importing ? action : {})};
        const encoded = JSON.stringify(body);
        if (encoder.encode(encoded).length > 16384) return text('Split this call into smaller commands.',true);
        const packet = await native.photoTool({documentId,path,command,args:encoded,source},()=>{
          requireLive(!admitted);
          current();
          admitted = true;
        });
        if (saving && packet?.outcome === 'captured') capture = packet;
        requireLive(admitted && packet?.generation === generation && packet.documentId === documentId);
        if (packet.message) {
          // account_canvas rejects these requests before command dispatch.
          // photoTool has published the new state. Do not adopt it here:
          // only another explicit inspection may advance this writer.
          if (command === 'mcp.call' && (name === 'doc_inspect' || name === 'command_run') &&
              packet.message === 'The PhotoCraft document or revision changed') {
            const next = packet.projectState;
            requireLive(next?.documentId === documentId && next.available === true && next.capturable === true &&
              next.unfinishedEdit === false && next.operationPending === false && decimal(next.revision) &&
              BigInt(next.revision) > BigInt(revision) && !Object.hasOwn(packet,'result') &&
              !Object.hasOwn(packet,'bytes') && !Object.hasOwn(packet,'outcome'));
            current({...basis,revision:next.revision});
            return changed(next.revision);
          }
          current();
          return {...text(String(packet.message).slice(0,512),true),revision};
        }
        if (saving) {
          requireLive(capture && capture.reviewedRevision === revision && capture.revision === revision &&
            capture.path === destination && decimal(capture.ticket));
          const expected = await digest(capture.bytes);
          // Native has a pending ticket now. Check identity, human generation,
          // storage and the grant again immediately before starting the write.
          current();
          started = true;
          const outcome = await save(capture);
          const binding = outcome?.binding;
          if (outcome?.error || binding?.path !== destination || binding.sha256 !== expected ||
              !pin(binding.acceptedRevision)) throw unknown();
          const adopted = {...basis,path:destination,resourceId:destination,sha256:expected,
            acceptedRevision:binding.acceptedRevision};
          const exact = () => {
            signal.throwIfAborted();
            native.assertLive();
            requireLive(frame.contentWindow === win && frame.contentDocument === doc && equal(state(),adopted));
          };
          exact();
          await verify(files,binding,signal);
          exact();
          retired = true;
          return {...text({path:'/workspace/'+destination}),status:'saved',savedPath:destination,revision};
        }
        const result = JSON.parse(packet.result);
        const output = (dir,report,lengths) => writeOutputs({files,signal,current,dir,report,lengths,bytes:packet.bytes,
          source:basis,notifyFolder,begin:()=>{ started = true; }});
        if (batch) {
          current();
          requireLive(result.revision === revision);
          const receipt = await output(args.dir,result.result,result.lengths);
          current();
          return {...text(receipt.report,!!receipt.error),revision};
        }
        if (exporting || rendering) {
          current();
          const {width,height} = result;
          const {bytes} = packet;
          requireLive(result.revision === revision && bytes instanceof ArrayBuffer &&
            [width,height].every(v=>Number.isInteger(v) && v>0 && v<=(screen?8192:4096)));
          if (screen) requireLive(result.format === 'rgba8' && width*height <= 16777216 && bytes.byteLength === width*height*4);
          else requireLive(width*height <= 4194304 && bytes.byteLength <= 20*1024*1024 &&
            new DataView(bytes).getUint32(0) === 0x89504e47);
          if (rendering) {
            const receipt = await preview(bytes,width,height,args.max_side ?? 768,screen);
            current();
            return {...receipt,revision};
          }
          const parts = destination.split('/'), name = parts.pop();
          const receipt = await output(parts.length ? '/workspace/'+parts.join('/') : '',{files:[name],count:1},[bytes.byteLength]);
          current();
          if (receipt.error) return {...text(receipt.report,true),revision};
          return {...text({path:args.path,bytes:bytes.byteLength,width,height}),revision};
        }
        guard();
        live();
        signal.throwIfAborted();
        const after = state();
        requireLive(decimal(result.revision) && packet.projectState?.documentId === documentId &&
          result.revision === packet.projectState.revision && BigInt(result.revision) >= BigInt(revision) &&
          equal(after,{...basis,revision:result.revision}) && Object.hasOwn(result,'result'));
        if (placement && args.wait === false && Object.hasOwn(result.result,'job')) {
          const id = result.result.job;
          requireLive(Number.isSafeInteger(id) && id > 0);
          ownJob = id;
        }
        if (listing) {
          requireLive(Array.isArray(result.result.jobs));
          return {...text({jobs:result.result.jobs.filter(job=>job.id === ownJob)}),revision};
        }
        if (name === 'doc_close') {
          requireLive(result.result.readyToClose === true && revision === result.revision && path);
          return {...text({readyToClose:true}),revision};
        }
        if (!cancelling) target = after;
        return {...text(result.result),revision:result.revision};
      } catch (error) {
        if (capture && !started) {
          try { await native.acknowledge(capture,{outcome:'failed',message:'PhotoCraft save cancelled.'}); }
          catch { retired = true; throw unknown(); }
        }
        if (started || admitted && !capture) { retired = true; throw unknown(); }
        signal.throwIfAborted();
        return changed(target.revision);
      } finally { busy = false; }
    }
    return {write};
  }
  return {openWriter};
}

export function connectPhotoCraft({host,context,storage,native,frame,element,accountSession,signal,valid,
  save,identity,bindCraftChat,notifyFolder,pngSize}) {
  const invocations = new WeakMap(), listeners = new Set(), events = new AbortController();
  let humanGeneration = 0;
  function state() {
    native.assertLive();
    const {binding,identity:document,pending} = storage.inspect();
    const project = accountSession.currentProject(), scope = identity();
    requireLive(!signal.aborted && valid() && context.valid() && !context.files.temporary &&
      context.owner === host.w.ownerSub && scope.ownerId === context.owner &&
      [scope.ownerId,scope.workspaceId,scope.instanceId,scope.sessionId,document?.generation].every(v=>typeof v === 'string' && v) &&
      project?.available && project.capturable && !project.unfinishedEdit && !pending &&
      document.generation === project.generation && document.documentId === project.documentId &&
      decimal(project.documentId) && decimal(project.revision));
    const path = binding?.path ?? null;
    if (path) {
      const launch = host.w.launchContext;
      requireLive(pathOK(path,'.pcraft') && sha(binding.sha256) && pin(binding.acceptedRevision) &&
        launch?.storage === 'account' && launch.owner === context.owner && launch.path === path &&
        launch.sha256 === binding.sha256 && launch.acceptedRevision === binding.acceptedRevision);
    }
    return {...scope,...document,path,humanGeneration,revision:project.revision,
      sha256:binding?.sha256,acceptedRevision:binding?.acceptedRevision,resourceId:path || 'draft:'+document.documentId};
  }
  function authorize(candidate,command,documentId,resourceId) {
    const grant = invocations.get(candidate);
    invocations.delete(candidate);
    requireLive(grant && grant.request.command === command && grant.request.documentId === documentId &&
      grant.request.resourceId === resourceId);
    grant.check();
  }
  const editor = {
    ...createPhotoEditor({frame,state,authorize,files:context.files,native,save,notifyFolder,pngSize}),
    capture() {
      const current = state();
      requireLive(!accountSession.currentProject().operationPending);
      return {...current,stamp:JSON.stringify(current)};
    },
    generation:()=>humanGeneration,commands:[],review:fail,execute:fail
  };
  const fileBinding = {
    snapshot() {
      const {identity,binding} = storage.inspect();
      return {loaded:!!identity,documentId:identity?.documentId,path:binding?.path ?? null,
        revision:binding?.sha256 ?? null,acceptedRevision:binding?.acceptedRevision};
    },
    subscribe(fn) { listeners.add(fn); return () => listeners.delete(fn); }
  };
  const input = new EventTarget();
  const disconnect = bindCraftChat({editor,host,context,valid,invocations,input,view:{fileBinding,lifecycle:accountSession}});
  function takeover(event) {
    if (!event.isTrusted) return;
    humanGeneration++;
    input.dispatchEvent(new Event('change'));
  }
  for (const target of [frame.contentWindow,element])
    for (const type of ['pointerdown','keydown','beforeinput','compositionstart','paste','cut','drop','wheel'])
      target.addEventListener(type,takeover,{capture:true,passive:true,signal:events.signal});
  const dispose = () => { events.abort(); disconnect(); };
  signal.addEventListener('abort',dispose,{once:true});
  return {dispose,bindingChanged() { for (const fn of listeners) fn(); }};
}
