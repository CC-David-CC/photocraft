"""Verify the private PhotoCraft source kit using exact local base repositories."""
from pathlib import Path
import csv,hashlib,json,os,subprocess,sys,tempfile
ROOT=Path(__file__).resolve().parent
def run(*args,env=None):
    return subprocess.run(args,check=True,stdout=subprocess.PIPE,env=env).stdout.decode().strip()
def git(d,*args,env=None):
    return run('git','-C',str(d),*map(str,args),env=env)
def check(ok,reason):
    if not ok:raise SystemExit('Verification failed for '+str(reason))
if len(sys.argv)!=2:raise SystemExit('Usage: python3 -IB verify.py DIRECTORY_WITH_LOCAL_BASE_REPOSITORIES')
base=Path(sys.argv[1]).resolve()
for line in (ROOT/'SHA256SUMS').read_text().splitlines():
    digest,name=line.split('  ',1)
    check(Path(name).name==name and hashlib.sha256((ROOT/name).read_bytes()).hexdigest()==digest,name)
rows=list(csv.DictReader((ROOT/'revisions.tsv').open(),delimiter='\t'))
pins={row['project']:row['commit'] for row in rows}
check(set(pins)=={'files','desktop','photocraft','webos-qcodex','WebOS'},'repository list')
for r in rows:
    project=r['project']
    src=base/project
    objects=git(src,'rev-parse','--path-format=absolute','--git-path','objects')
    fmt=git(src,'rev-parse','--show-object-format')
    check(fmt==r['objectFormat'],project+' format')
    with tempfile.TemporaryDirectory(prefix='photocraft-check-') as path:
        d=Path(path)
        run('git','init','--quiet','--bare','--object-format='+fmt,path)
        shallow=Path(git(src,'rev-parse','--path-format=absolute','--git-path','shallow'))
        if shallow.exists():
            (d/'shallow').write_bytes(shallow.read_bytes())
        env=dict(os.environ,GIT_ALTERNATE_OBJECT_DIRECTORIES=objects,GIT_INDEX_FILE=str(d/'scratch-index'))
        def bare(*args):return git(d,*args,env=env)
        old=r['base']
        head=r['commit']
        bare('cat-file','-e',old+'^{commit}')
        bundle=ROOT/(project+'.bundle')
        bare('bundle','verify',bundle)
        listed=bare('bundle','unbundle',bundle)
        check(listed==head+' refs/heads/'+r['branch'],project+' ref')
        bare('merge-base','--is-ancestor',old,head)
        bare('read-tree',old)
        patch=ROOT/(project+'.patch')
        bare('apply','--cached','--check',patch)
        bare('apply','--cached',patch)
        check(bare('write-tree')==bare('rev-parse',head+'^{tree}')==r['tree'],project+' tree')
        if project=='WebOS':
            for other,p in [('files','apps/files'),('photocraft','apps/photocraft'),('desktop','platform/desktop')]:
                check(bare('rev-parse',head+':'+p)==pins[other],p)
            data=json.loads(bare('show',head+':component-sources.json'))
            check(any(isinstance(v,dict) and v.get('apps/qcodex',{}).get('commit')==pins['webos-qcodex'] for v in data.values()),'QCodex component pin')
        print('PASS',project,head)
tools=json.loads((ROOT/'mcp-tools.json').read_bytes())
entries=list(csv.DictReader((ROOT/'tools.csv').open()))
check(len(entries)==len(tools)==27,'catalog length')
check({x['name']for x in tools}=={r['function']for r in entries},'tool names')
for key,count in [('headless',20),('window',21),('browser',27)]:
    check(sum(x[key]=='yes' for x in entries)==count,key)
check([x['function'] for x in entries if x['window']==x['headless']=='no']==['flip_copy'],'native union')
print('PASS exact source trees, cross-repository pins and tool inventory')
