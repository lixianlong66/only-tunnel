from pathlib import Path
import shutil,tomllib,zipfile
version=tomllib.loads(Path('Cargo.toml').read_text())['package']['version']
out=Path('dist')/version
out.mkdir(parents=True,exist_ok=True)
notices=[]
import json
for package in json.loads(Path('package-lock.json').read_text())['packages']:
    if not package.startswith('node_modules/'):continue
    for license_file in Path(package).glob('LICENSE*'):
        if license_file.is_file():
            notices.append(package+'\n'+license_file.read_text(encoding='utf8',errors='replace'))
for dep in tomllib.loads(Path('Cargo.lock').read_text())['package']:
    label=dep['name']+'-'+dep['version']
    for folder in (Path.home()/'.cargo/registry/src').glob('*/'+label):
        notices.append(label)
        for file in folder.iterdir():
            if file.is_file() and file.name.upper().startswith(('LICENSE','COPYING','NOTICE')):
                notices.append(file.read_text(encoding='utf8',errors='replace'))
        for rel in ['libssh2/COPYING','openssl/LICENSE.txt','src/zlib/LICENSE']:
            if (folder/rel).exists():notices.append((folder/rel).read_text(encoding='utf8',errors='replace'))
        break
(out/'THIRD-PARTY.txt').write_text('\n\n'.join(notices),encoding='utf8')
files=[Path('target/release/only-tunnel.exe'),Path('README.md'),Path('ui/logo.svg'),Path('ui/logo.png')]
for f in files:shutil.copy2(f,out/f.name)
with zipfile.ZipFile(out.parent/f'OnlyTunnel-{version}-win-x64.zip','w',zipfile.ZIP_DEFLATED) as z:
    for f in files+[out/'THIRD-PARTY.txt']:z.write(f,f.name)
    assert z.testzip() is None
