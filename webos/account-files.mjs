// A file operation always has a named account input or a fresh account output.
// No folder grants, host paths, file bytes in arguments, or automatic retries.
const encoder = new TextEncoder();
const requireLive = ok => { if (!ok) throw new DOMException('Check the file revision.', 'AbortError'); };
export const pin = v => typeof v === 'string' && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}\.[1-9][0-9]{0,18}$/.test(v);
export const sha = v => typeof v === 'string' && /^[a-f0-9]{64}$/.test(v);
export const pathOK = (path,ext) => typeof path === 'string' && path.toLowerCase().endsWith(ext) &&
  path.split('/').every(p => p && encoder.encode(p).length <= 255 && p.trim() === p && !p.startsWith('.')) &&
  !/[\\:\p{Cc}\p{Cs}\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u.test(path) && encoder.encode(path).length <= 2048;

export function photoPath(path,ext) {
  if (typeof path !== 'string' || !path.startsWith('/workspace/')) return null;
  const file = path.slice(11);
  return pathOK(file,ext) ? file : null;
}

export async function digest(bytes) {
  requireLive((bytes instanceof ArrayBuffer || bytes instanceof Uint8Array) &&
    bytes.byteLength > 0 && bytes.byteLength <= 128*1024*1024);
  const hash = await crypto.subtle.digest('SHA-256',bytes);
  return Array.from(new Uint8Array(hash),b=>b.toString(16).padStart(2,'0')).join('');
}

export async function verify(files,target,signal) {
  if (target.path === null) return;
  const current = await files.version(target.path,{signal});
  requireLive(current.sha256 === target.sha256 && current.acceptedRevision === target.acceptedRevision);
}

// Before authorization, retrieve exactly one bounded version. The native gate
// compares all its bytes with the structured clone before admitting the edit.
export async function readInput(files,name,args,pngSize,signal,current) {
  const csv = name === 'doc_import_data_sets';
  const path = photoPath(args.path,csv ? '.csv' : '.png');
  if (!path) return;
  const {sha256,acceptedRevision,bytes} = await files.version(path,{signal});
  current();
  if (!sha(sha256) || !pin(acceptedRevision) || !Number.isSafeInteger(bytes) || bytes < 1 ||
      bytes > (csv ? 256*1024 : 16*1024*1024)) return;
  const row = await files.read(path,{signal});
  current();
  requireLive(row.sha256 === sha256 && row.acceptedRevision === acceptedRevision &&
    row.data instanceof Uint8Array && row.data.length === bytes);
  const data = row.data.slice();
  requireLive(await digest(data) === sha256);
  if (!csv && !await pngSize(data,digest)) return;
  current();
  await verify(files,{path,sha256,acceptedRevision},signal);
  current();
  return data.buffer;
}

const canonical = path => path.normalize('NFC').toLowerCase();
const failure = (message,files=[],path) => ({error:true,report:{message,files,count:files.length,...(path && {check:path})}});
const taken = () => failure('No files were written. Choose unused names in an existing account folder.');
const uncertain = 'Check Files before continuing. Only the listed files were verified. Do not retry automatically.';

// Treat a sequence as several create-only writes. A concurrent writer may win
// a later name. Never erase or replace an accepted file in an attempt to undo
// that race. Report only the verified prefix, plus the path to check.
export async function writeOutputs({files,signal,current,notifyFolder,source,dir,bytes,report,lengths,begin}) {
  const folder = dir ? photoPath(dir,'') : null;
  const names = report.files;
  requireLive((folder || dir === '') && Array.isArray(names) && Array.isArray(lengths) &&
    names.length === lengths.length && names.length === report.count && names.length > 0 && names.length <= 16 &&
    bytes instanceof ArrayBuffer && bytes.byteLength > 0 && bytes.byteLength <= 64*1024*1024);
  const planned = [], unique = new Set();
  let offset = 0, pixels = 0;
  for (const [i,name] of names.entries()) {
    const size = lengths[i];
    requireLive(pathOK(name,'.png') && !name.includes('/') && !unique.has(canonical(name)) &&
      Number.isSafeInteger(size) && size >= 45 && size <= 20*1024*1024 && offset+size <= bytes.byteLength);
    const path = folder ? folder+'/'+name : name;
    requireLive(pathOK(path,'.png'));
    const data = new Uint8Array(bytes,offset,size), view = new DataView(bytes,offset,size);
    requireLive(view.getUint32(0) === 0x89504e47 && view.getUint32(4) === 0xd0a1a0a &&
      view.getUint32(8) === 13 && view.getUint32(12) === 0x49484452);
    const width = view.getUint32(16), height = view.getUint32(20);
    pixels += width*height;
    requireLive(width && height && width <= 4096 && height <= 4096 && pixels <= 16777216);
    unique.add(canonical(name));
    planned.push({path,data,expected:await digest(data)});
    offset += size;
    current();
  }
  requireLive(offset === bytes.byteLength);
  const listing = await files.list(folder || '',{signal});
  current();
  if (!Array.isArray(listing?.entries) || listing.complete === false ||
      listing.entries.some(row=>typeof row.name !== 'string' || unique.has(canonical(row.name)))) return taken();
  for (const {path} of planned) {
    try { await files.version(path,{signal}); current(); return taken(); }
    catch (error) { if (error.status !== 404) throw error; }
    current();
  }
  const confirmed = [];
  for (const {path,data,expected} of planned) {
    current();
    const full = '/workspace/'+path;
    try {
      await verify(files,source,signal);
      current();
      begin();
      const receipt = await files.write(path,new Blob([data],{type:'image/png'}),null,{signal});
      current();
      requireLive(receipt?.sha256 === expected && pin(receipt.acceptedRevision) && receipt.acceptedRevision.endsWith('.1') &&
        !receipt.error && receipt.committed !== false && receipt.outcome !== 'unknown' &&
        (receipt.path === undefined || receipt.path === path) && (receipt.bytes === undefined || receipt.bytes === data.byteLength));
      const stored = await files.read(path,{signal});
      current();
      requireLive(stored.acceptedRevision === receipt.acceptedRevision && stored.sha256 === expected &&
        stored.data instanceof Uint8Array && stored.data.length === data.byteLength && await digest(stored.data) === expected);
      current();
      await verify(files,{path,sha256:expected,acceptedRevision:receipt.acceptedRevision},signal);
      current();
      confirmed.push(full);
      notifyFolder(path);
    } catch {
      current();
      return failure(uncertain,confirmed,full);
    }
  }
  return {report:{...report,files:confirmed}};
}
