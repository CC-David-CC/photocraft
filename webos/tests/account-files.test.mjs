import test from 'node:test';
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
import {digest,photoPath,readInput,writeOutputs} from '../account-files.mjs';

// Synthetic one-pixel fixture. No ambient filesystem or account credentials.
const png = Uint8Array.from(Buffer.from(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M/wHwAF/gL+JxX9WQAAAABJRU5ErkJggg==','base64'));
function account() {
  const attempts = [], rows = new Map(), notifications = [], controller = new AbortController();
  const files = {
    async version(path) {
      const row = rows.get(path);
      if (!row) throw Object.assign(Error('Missing'),{status:404});
      const {sha256,acceptedRevision,data} = row;
      return {sha256,acceptedRevision,bytes:data.length};
    },
    async read(path) {return {...await this.version(path),data:rows.get(path).data.slice()};},
    async list() {return {entries:[...rows.keys()].map(p=>({name:p.split('/').at(-1)}))};},
    async write(path,blob,base,{signal}) {
      signal.throwIfAborted();
      attempts.push(path);
      assert.equal(base,null);
      if (rows.has(path)) throw Object.assign(Error('Busy'),{status:409});
      const data = new Uint8Array(await blob.arrayBuffer());
      rows.set(path,{data,sha256:await digest(data),acceptedRevision:randomUUID()+'.1'});
      return this.version(path);
    }
  };
  const signal = controller.signal;
  const current = () => signal.throwIfAborted();
  const save = (names=['One.png','Two.png'],extra={}) => writeOutputs({
    files,signal,current,notifyFolder:path=>notifications.push(path),source:{path:null},
    dir:'/workspace/Art',report:{files:names,count:names.length},
    bytes:new Uint8Array([...png,...png]).buffer,lengths:[png.length,png.length],begin:current,...extra});
  return {attempts,rows,files,save,signal,current,controller,notifications};
}

test('an existing name stops the entire export before creating the first output',async()=>{
  const h = account();
  h.rows.set('Art/Two.png',{});
  assert.equal((await h.save()).error,true);
  assert.deepEqual(h.attempts,[]);
  assert.deepEqual(h.notifications,[]);
});

test('racing a second writer reports just the verified prefix and never deletes or overwrites either file',async()=>{
  const h = account();
  const other = {data:Uint8Array.of(4),acceptedRevision:randomUUID()+'.1'};
  const write = h.files.write.bind(h.files);
  h.files.write = async(...args) => {
    const first = await write(...args);
    h.rows.set('Art/Two.png',other);
    return first;
  };
  const receipt = await h.save();
  assert.equal(receipt.error,true);
  assert.deepEqual(receipt.report.files,['/workspace/Art/One.png']);
  assert.equal(receipt.report.check,'/workspace/Art/Two.png');
  assert.deepEqual(h.rows.get('Art/One.png').data,png);
  assert.equal(h.rows.get('Art/Two.png'),other);
  assert.deepEqual(h.notifications,['Art/One.png']);
  assert.deepEqual(h.attempts,['Art/One.png','Art/Two.png']);
});

test('a changed readback, generation or cancellation cannot produce a successful receipt',async()=>{
  for (const kind of ['generation','bytes','stop']) {
    const h = account();
    const read = h.files.read.bind(h.files);
    h.files.read = async path => {
      const r = await read(path);
      if (kind === 'generation') r.acceptedRevision=randomUUID()+'.1';
      if (kind === 'bytes') r.data[0]^=1;
      if (kind === 'stop') h.controller.abort();
      return r;
    };
    if (kind === 'stop') await assert.rejects(h.save(),{name:'AbortError'});
    else {
      const receipt = await h.save();
      assert.equal(receipt.error,true);
      assert.equal(receipt.report.count,0);
      assert.equal(receipt.report.check,'/workspace/Art/One.png');
    }
    assert.deepEqual(h.attempts,['Art/One.png']);
  }
});

test('malformed names and split points stop the whole sequence before any write',async()=>{
  const h = account();
  for (const names of [['One.png','one.png'],['One.png','../Two.png'],['One.png','Folder/Two.png'],
        ['.One.png','Two.png'],['One.png','Two.bmp'],['Café.png','Cafe\u0301.png']])
    await assert.rejects(h.save(names));
  await assert.rejects(h.save(undefined,{lengths:[png.length,png.length+1]}));
  for(const bad of ['../x.png','/workspace/../x.png','/workspace/Art//x.png','/workspace/Art/ .png','/workspace/Art/\u202ex.png'])
    assert.equal(photoPath(bad,'.png'),null);
  assert.deepEqual(h.attempts,[]);
});

test('readInput binds exactly one checked byte snapshot to a version and refuses replacement with the same hash',async()=>{
  const h = account();
  const path = 'Art/Source.png';
  const row = {data:png,sha256:await digest(png),acceptedRevision:randomUUID()+'.1'};
  h.rows.set(path,row);
  const read = (inspect=async()=>true) => readInput(h.files,'doc_place',{path:'/workspace/'+path},inspect,h.signal,h.current);
  const copy = await read();
  assert.deepEqual(new Uint8Array(copy),png);
  assert.notEqual(copy,png.buffer);
  assert.equal(await read(async()=>false),undefined);
  await assert.rejects(read(async()=>{row.acceptedRevision=randomUUID()+'.1';return true;}));
  row.sha256='1'.repeat(64);
  await assert.rejects(read());
  assert.deepEqual(h.attempts,[]);
});
