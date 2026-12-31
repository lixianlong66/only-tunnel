"""Local-only SSH protocol test. Isolated user profile and generated keys."""
import base64, hashlib, json, logging, os, secrets, socket, subprocess, sys, tempfile, threading, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from urllib.request import build_opener, ProxyHandler, Request
from urllib.error import HTTPError
import paramiko as p
import gzip, io, tarfile, zipfile
logging.getLogger('paramiko').setLevel(logging.CRITICAL)
http=build_opener(ProxyHandler({}))
password=secrets.token_hex()
client_key=p.RSAKey.generate(2048)
reject_next=threading.Event()
class Server(p.ServerInterface):
    def check_auth_password(self,user,pw):
        if reject_next.is_set():
            reject_next.clear()
            return p.AUTH_FAILED
        return p.AUTH_SUCCESSFUL if user=='tester' and pw==password else p.AUTH_FAILED
    def get_allowed_auths(self,user):return 'publickey,password'
    def check_auth_publickey(self,user,key):
        return p.AUTH_SUCCESSFUL if key==client_key else p.AUTH_FAILED
    def check_channel_direct_tcpip_request(self,chanid,origin,destination):
        self.direct=True
        return p.OPEN_SUCCEEDED
    def check_channel_request(self,kind,chanid):
        return p.OPEN_SUCCEEDED if kind=='session' else p.OPEN_FAILED_ADMINISTRATIVELY_PROHIBITED
    def check_channel_pty_request(self,*a):return True
    def check_channel_window_change_request(self,*a):return True
    def check_channel_shell_request(self,ch):
        def loop():
            ch.send(b'hello> ')
            while data:=ch.recv(1024):
                if data==b'!':
                    reject_next.set()
                    ch.close()
                    return
                ch.send(b'echo:'+data)
        threading.Thread(target=loop,daemon=True).start()
        return True
class SlowHandle(p.SFTPHandle):
    def read(self,offset,length):
        time.sleep(.05)
        return super().read(offset,length)
    def write(self,offset,data):
        time.sleep(.025)
        return super().write(offset,data)
connections={}
permissions={}
class Files(p.SFTPServerInterface):
    def __init__(self,server,root):
        super().__init__(server)
        self.root=root
        connections[root.name]=server.transport
    def path(self,name):
        path=(self.root/name.lstrip('/')).resolve()
        assert path.is_relative_to(self.root)
        return path
    def list_folder(self,name):
        out=[]
        for f in self.path(name).iterdir():
            attr=p.SFTPAttributes.from_stat(f.stat());attr.filename=f.name;out.append(attr)
        return out
    def stat(self,name):
        try:return p.SFTPAttributes.from_stat(self.path(name).stat())
        except OSError:return p.SFTP_NO_SUCH_FILE
    lstat=stat
    def open(self,name,flags,attr):
        try:
            f=os.fdopen(os.open(self.path(name),flags|os.O_BINARY,0o600),'wb' if flags&os.O_WRONLY else 'rb')
            h=(SlowHandle if name.endswith("slow.bin") else p.SFTPHandle)(flags);h.readfile=h.writefile=f;return h
        except OSError:return p.SFTP_FAILURE
    def chattr(self,name,attr):
        permissions[name]=attr.st_mode
        return p.SFTP_OK
    def mkdir(self,name,attr):self.path(name).mkdir();return p.SFTP_OK
    def rmdir(self,name):self.path(name).rmdir();return p.SFTP_OK
    def remove(self,name):self.path(name).unlink();return p.SFTP_OK
    def rename(self,x,y):
        if x.endswith('.part') and y.endswith('rollback.txt'):return p.SFTP_FAILURE
        self.path(x).rename(self.path(y))
        return p.SFTP_OK
def serve(root):
    root.mkdir()
    key=p.RSAKey.generate(2048)
    sock=socket.socket()
    sock.bind(('127.0.0.1',0));sock.listen()
    def worker(conn):
        t=p.Transport(conn)
        t.add_server_key(key)
        t.set_subsystem_handler('sftp',p.SFTPServer,Files,root)
        server=Server();server.transport=t
        try:t.start_server(server=server)
        except EOFError:return  # Fingerprint-only probes drop the transport before auth
        channel=t.accept(15)
        if getattr(server,'direct',False):
            channel.send(channel.recv(64))
        while channel and t.is_active():time.sleep(.1)
    def accept():
        while True:threading.Thread(target=worker,args=(sock.accept()[0],),daemon=True).start()
    threading.Thread(target=accept,daemon=True).start()
    return sock.getsockname()[1],'SHA256:'+base64.b64encode(hashlib.sha256(key.asbytes()).digest()).decode().rstrip('=')
def req(route='/v1/tools',body=None,auth=True,origin=False):
    headers={'Content-Type':'application/json'}
    if auth:headers['Authorization']='Bearer '+session['token']
    if origin:headers['Origin']='https://example.org'
    with http.open(Request(session['url']+route,json.dumps(body).encode() if body else None,headers),timeout=110) as r:return json.load(r)
def call(name,fail=False,**args):
    r=req('/v1/call',dict(name=name,arguments=args))
    assert r['ok']!=fail,(name,r.get('error'))
    return r.get('result')
def big_text():
    line='0123456789abcdef'*31+'\n'
    return (line*((32<<20)//len(line)+1))[:(32<<20)-len('edited:')]
def archive_checks(a):
    folder=root/'Shanghai'/'目录'
    # Real binary archives; the test server exposes them over SFTP.
    payload=b'port: 8080\n'
    modified='port: 9090\n'
    binary=bytes(range(256))*4
    for ext in ['zip','jar','war','ear','tar','tar.gz','tgz','gz']:
        file=folder/('config.'+ext)
        target=folder/('copy.'+ext)
        if ext in ('zip','jar','war','ear'):
            with zipfile.ZipFile(file,'w',zipfile.ZIP_DEFLATED) as z:
                z.writestr('config/app.yaml',payload)
                z.writestr('pkg/Example.class',binary,zipfile.ZIP_STORED)
        elif ext=='gz':file.write_bytes(gzip.compress(payload))
        else:
            with tarfile.open(file,'w' if ext=='tar' else 'w:gz') as t:
                for name,data in [('config/app.yaml',payload),('pkg/Example.class',binary)]:
                    info=tarfile.TarInfo(name);info.size=len(data);info.mode=0o640
                    t.addfile(info,io.BytesIO(data))
        src=file.read_bytes()
        args=dict(id=a,path='/目录/'+file.name)
        listing=call('archive.list',**args)
        args.update(entry=listing['entries'][0]['name'],revision=listing['revision'])
        assert call('archive.read',**args)['text']==payload.decode()
        args.update(dest='/目录/'+target.name,text=modified)
        call('archive.save',**{**args,'revision':'stale'},fail=True)
        call('archive.save',**args)
        call('archive.save',**args,fail=True)
        assert src==file.read_bytes()
        if ext in ('zip','jar','war','ear'):
            with zipfile.ZipFile(target) as z:
                assert z.testzip() is None and z.read('config/app.yaml')==modified.encode()
                assert z.read('pkg/Example.class')==binary
        elif ext=='gz':assert gzip.decompress(target.read_bytes())==modified.encode()
        else:
            with tarfile.open(target) as t:
                assert t.extractfile('config/app.yaml').read()==modified.encode()
                assert t.getmember('config/app.yaml').mode==0o640
                assert t.extractfile('pkg/Example.class').read()==binary
    with zipfile.ZipFile(folder/'signed.jar','w') as z:
        z.writestr('META-INF/TEST.SF','signature marker')
        z.writestr('config.txt','readable')
    listing=call('archive.list',id=a,path='/目录/signed.jar')
    assert listing['readonly']
    call('archive.save',id=a,path='/目录/signed.jar',revision=listing['revision'],entry='config.txt',text='changed',dest='/目录/new.jar',fail=True)
    assert not (folder/'new.jar').exists()
    with zipfile.ZipFile(folder/'unsafe.zip','w') as z:z.writestr('../invalid','blocked')
    call('archive.list',id=a,path='/目录/unsafe.zip',fail=True)
    print('8 formats, source preservation, sibling bytes, stale version, existing dest and signed JAR OK')
    large=big_text()
    with (folder/'too-large.log').open('wb') as huge:huge.truncate((32<<20)+1)
    call('sftp.read',id=a,path='/目录/too-large.log',fail=True)
    call('sftp.write',id=a,path='/目录/large.log',text=large)
    info=call('sftp.read',id=a,path='/目录/large.log')
    assert info['text']==large
    call('sftp.write',id=a,path='/目录/large.log',revision='stale',overwrite=True,text='oops',fail=True)
    assert (folder/'large.log').read_bytes()==large.encode()
    print('Near 32 MiB Agent API read/write and conflict check OK')
def check():
    for auth,origin in [(False,False),(True,True)]:
        try:req(auth=auth,origin=origin);raise AssertionError('missing guard')
        except HTTPError as e:assert e.code==403
    defaults=call('appearance.get')['defaults']
    assert call('app.state')['appearance']==defaults
    call('appearance.set',fontSize=41,fail=True)
    call('appearance.set',theme='missing',fail=True)
    assert call('appearance.set',fontSize=20)['fontSize']==20
    assert call('appearance.set',reset=True)==defaults
    call('clipboard.read',fail=True)
    call('clipboard.write',fail=True)
    print(len(req()),'tools. Origin and missing token rejected')
    key=root/'client.pem'
    client_key.write_private_key_file(str(key))
    hosts=[]
    for i,label in enumerate(['Shanghai','Beijing']):
        port,fp=serve(root/label)
        addr=dict(address='127.0.0.1',port=port)
        assert call('host.probe',**addr)['fingerprint']==fp
        args=dict(label=label,user='tester',group='测试',secret=password if not i else '',key=str(key) if i else '',**addr)
        h=call('host.save',fingerprint='wrong',**args)['id']
        call('sftp.open',host=h,fail=True)
        call('host.save',id=h,fingerprint=fp,**args)
        hosts.append(h)
    assert password not in str(call('app.state'))
    assert password.encode() not in (root/'OnlyTunnel/vault.dat').read_bytes()
    with ThreadPoolExecutor(2) as pool:
        a,b=pool.map(lambda h:call('sftp.open',host=h)['id'],hosts)
    print('Independent sessions via password and RSA OK')
    call('sftp.mkdir',id=a,path='/目录')
    call('sftp.write',id=a,path='/目录/中文.txt',text='hello 世界')
    call('sftp.write',id=a,path='/目录/中文.txt',text='no',fail=True)
    assert call('sftp.list',id=a,path='/目录')['files'][0]['path']=='/目录/中文.txt'
    assert call('sftp.list',id=b,path='/')['files']==[]
    connections['Shanghai'].close()
    assert call('sftp.list',id=a,path='/目录')['files'][0]['name']=='中文.txt'
    assert call('sftp.reconnect',id=a)['path']=='/目录'
    local=root/'冲突.txt'
    local.write_bytes(b'new contents')
    target='/目录/冲突.txt'
    call('sftp.write',id=a,path=target,text='old')
    upload=dict(id=a,path=str(local),dest=target)
    assert call('sftp.upload',**upload,conflict='ask')==dict(conflict=True,replaceable=True)
    for i in [1,2]:
        assert call('sftp.upload',**upload,conflict='duplicate')['dest']==f'/目录/冲突 ({i}).txt'
    assert call('sftp.read',id=a,path=target)['text']=='old'
    call('sftp.upload',**upload,conflict='replace')
    assert call('sftp.read',id=a,path=target)['text']=='new contents'
    assert call('sftp.preview',id=a,path=target)['hex'].startswith('00000000  6E')
    call('sftp.chmod',id=a,path=target,mode='640')
    assert permissions[target]==0o640
    call('sftp.chmod',id=a,path=target,mode='988',fail=True)
    call('sftp.write',id=a,path='/目录/rollback.txt',text='original')
    call('sftp.upload',id=a,path=str(local),dest='/目录/rollback.txt',conflict='replace',fail=True)
    assert call('sftp.read',id=a,path='/目录/rollback.txt')['text']=='original'
    assert not list((root/'Shanghai'/'目录').glob('.only-tunnel-*'))
    call('sftp.mkdir',id=a,path='/目录/sub')
    call('sftp.mkdir',id=a,path='/目录/sub/empty')
    call('sftp.write',id=a,path='/目录/sub/demo',text='copy tree')
    call('sftp.copy',id=a,target=b,path='/目录/sub',dest='/tree')
    assert call('sftp.read',id=b,path='/tree/demo')['text']=='copy tree'
    assert (root/'Beijing/tree/empty').is_dir()
    assert not call('sftp.upload',id=a,path=str(local),dest='/目录/sub',conflict='ask')['replaceable']
    call('sftp.upload',id=a,path=str(local),dest='/目录/sub',conflict='replace',fail=True)
    local.write_bytes(b'desktop replace')
    (root/'drag.txt').write_bytes(b'dropped')
    print('Upload conflicts, rollback, chmod, preview and directory copy OK')
    print('Dropped SFTP transport recovered and manual reconnect OK')
    slow=os.urandom(2<<20)
    (root/'slow.bin').write_bytes(slow)
    with ThreadPoolExecutor(1) as pool:
        for op,args in [('upload',dict(id=a,path=str(root/'slow.bin'),dest='/目录/slow.bin')),
                        ('copy',dict(id=a,path='/目录/slow.bin',target=b,dest='/slow.bin')),
                        ('download',dict(id=b,path='/slow.bin',dest=str(root/'received.bin')))]:
            job=pool.submit(call,'sftp.'+op,**args)
            for _ in range(120):
                active=call('app.state')['transfers']
                if active and 0<active[0]['bytes']<len(slow):break
                if job.done():raise AssertionError(job.result())
                time.sleep(.04)
            else:raise AssertionError('progress missing')
            assert active[0]['total']==len(slow)
            call('sftp.list',id=a,path='/')
            call('sftp.list',id=b,path='/')
            assert not job.done()
            assert job.result()['bytes']==len(slow)
            assert not call('app.state')['transfers']
    assert (root/'received.bin').read_bytes()==slow
    call('sftp.delete',id=b,path='/slow.bin',confirm=True)
    call('sftp.list',id=a,path='/目录')
    call('sftp.upload',id=a,path=str(root/'slow.bin'),dest='/目录/slow.bin',fail=True)
    assert not call('app.state')['transfers']
    print('Progress, navigation during upload/copy/download, cleanup and content OK')
    call('sftp.copy',id=a,target=b,path='/目录/中文.txt',dest='/copy.txt')
    assert call('sftp.read',id=b,path='/copy.txt')['text']=='hello 世界'
    call('sftp.rename',id=b,path='/copy.txt',dest='/moved.txt')
    call('sftp.delete',id=b,path='/moved.txt',fail=True)
    call('sftp.delete',id=b,path='/moved.txt',confirm=True)
    data=os.urandom(260000);(root/'in.bin').write_bytes(data)
    call('sftp.upload',id=a,path=str(root/'in.bin'),dest='/目录/data.bin')
    call('sftp.copy',id=a,path='/目录/data.bin',target=b,dest='/out.bin')
    call('sftp.download',id=b,path='/out.bin',dest=str(root/'out.bin'))
    assert data==(root/'out.bin').read_bytes()
    sample='\ufeffapiVersion: rbac.authorization.k8s.io/v1\r\nkind: ClusterRole\r\nmetadata:\r\n    name: demo-role\r\nrules:\r\n  - apiGroups: [""]\r\n    resources: ["pods","services"]\r\n    verbs: ["get","list"]\r\n'
    call('sftp.write',id=a,path='/目录/role.yaml',text=sample)
    call('sftp.write',id=a,path='/目录/role.yaml',text='wrong',overwrite=True,expected='stale',fail=True)
    assert call('sftp.read',id=a,path='/目录/role.yaml')['text']==sample
    print('Unicode, copy, rename, overwrite guard, deletion, binary roundtrip OK')
    archive_checks(a)
    t=call('terminal.open',host=hosts[0])['id']
    call('terminal.reconnect',id=t,fail=True)
    call('terminal.resize',id=t,cols=80,rows=21)
    call('terminal.write',id=t,text='test\r')
    for _ in range(50):
        if 'echo:test' in call('terminal.read',id=t)['text']:break
        time.sleep(.1)
    else:raise AssertionError('no terminal output')
    call('app.view',page='terminal',id=t,pane=b,fail=True)
    call('group.create',label='temporary')
    call('group.create',label=' temporary ',fail=True)
    call('group.rename',label='temporary',newLabel='empty')
    call('group.delete',label='empty',confirm=True)
    assert call('app.state')['groups']==['测试']
    print('Groups & PTY OK')
    f=call('forward.open',host=hosts[0],address='127.0.0.1',port=12345)
    with socket.create_connection(('127.0.0.1',f['local']),timeout=5) as local:
        local.sendall(b'ping')
        assert local.recv(4)==b'ping'
    call('forward.close',id=f['id'])
    print('Direct TCP/IP OK')
    if desktop:
        for _ in range(120):
            try:
                with http.open(f'http://127.0.0.1:{debug}/json/list',timeout=1) as res:
                    if any(page.get('title')=='Only Tunnel' for page in json.load(res)):break
            except OSError:pass
            time.sleep(.1)
        subprocess.run(['node','tests/ui.mjs',f'http://127.0.0.1:{debug}',str(root/'冲突.txt'),str(root/'drag.txt')],check=True)
        assert (root/'Shanghai/目录/冲突.txt').read_bytes()==b'desktop replace'
        assert (root/'Shanghai/目录/drag.txt').read_bytes()==b'dropped'
    if desktop:
        assert [item['id'] for item in call('app.state')['terms']]==[t]
        a=call('app.state')['terms'][0]['pane']
        folder=root/'Shanghai'/'目录'
        with zipfile.ZipFile(folder/'changed.jar') as changed,zipfile.ZipFile(folder/'config.jar') as orig:
            assert changed.read('config/app.yaml')==b'port: 1234'
            assert orig.read('config/app.yaml')==b'port: 8080\n'
            assert orig.read('pkg/Example.class')==changed.read('pkg/Example.class')
        assert (folder/'large.log').read_bytes()==b'edited:'+big_text().encode()
        assert (folder/'large.log').stat().st_size==32<<20
        print('JAR and large file desktop readback OK')
        saved=call('sftp.read',id=a,path='/目录/role.yaml')['text']
        assert saved.startswith('\ufeffapiVersion') and '\r\n  name: new-role' in saved and saved.count('\n')==saved.count('\r\n')
        created=call('sftp.read',id=a,path='/目录/verify.json')['text']
        assert json.loads(created)=={'test':[1,2]} and ': ' in created
        print('YAML/JSON, BOM and CRLF remote readback OK')
        state=call('app.state')
        a=state['terms'][0]['pane']
        assert any(p['id']==a and p['path']=='/目录' for p in state['panes'])
    call('terminal.close',id=t)
    call('sftp.close',id=a)
    assert 'out.bin' in [v['name'] for v in call('sftp.list',id=b,path='/')['files']]
    call('sftp.close',id=b)
    x=call('snippet.save',label='sample',command='date')
    call('snippet.delete',**x,confirm=True)
    call('host.delete',id=hosts[1],confirm=True)
    call('app.view',page='agent')
    assert call('app.state')['view']['page']=='agent'
    print('Session isolation, snippets and view OK')
desktop='--desktop' in sys.argv
with tempfile.TemporaryDirectory(dir='target',ignore_cleanup_errors=True) as temp:
    root=Path(temp).resolve()
    env=dict(os.environ,LOCALAPPDATA=str(root),WEBVIEW2_USER_DATA_FOLDER=str(root/'web'))
    if desktop:
        with socket.socket() as sock:
            sock.bind(('127.0.0.1',0));debug=sock.getsockname()[1]
        env['WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS']=f'--remote-debugging-port={debug}'
    def launch(gui):
        global session,proc
        proc=subprocess.Popen(['target/release/only-tunnel.exe']+([] if gui else ['--headless']),env=env)
        for _ in range(120):
            time.sleep(.1)
            try:
                session=json.loads((root/'OnlyTunnel/agent.json').read_text())
                req();return
            except (OSError,ValueError):pass
        raise AssertionError('Startup failed')
    try:
        launch(desktop);check()
        proc.terminate();proc.wait()
        launch(False)
        assert len(call('app.state')['hosts'])==1
        if desktop:
            assert '独立分组' in call('app.state')['groups']
            assert call('appearance.get')['current']==dict(fontFamily='Source Code Pro',fontSize=19,lineHeight=1.33,theme='Hacker Blue',cursorStyle='bar',cursorBlink=False)
            print('Appearance settings restored after restart')
        print('DPAPI reload OK')
    finally:
        proc.terminate();proc.wait()
