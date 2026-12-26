#!/usr/bin/env python3
# [INPUT]: 当前提交、Cargo 锁定依赖和原生 release 二进制
# [OUTPUT]: target/distribution/ 的应用包、提交号与摘要
# [POS]: 官网与 GitHub 共用的显式白名单打包和独立临时地图验证
# [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)
APP = 'oh-my-map'
VERSION = re.search(r'^version = "([^"]+)"', Path('Cargo.toml').read_text(), re.M)[1]
DEST = ROOT / 'target/distribution'
BIN = ROOT / 'target/release'
os.environ['OH_MY_MAP_NO_UPDATE_CHECK'] = '1'


def run(*args, cwd=ROOT):
    return subprocess.check_output(args, cwd=cwd).decode('utf-8').strip()


def notices(path):
    target = re.search(r'host: (.+)', run('rustc', '-vV'))[1].strip()
    meta = json.loads(run('cargo', 'metadata', '--format-version=1', '--locked', '--filter-platform', target))
    names = run('cargo', 'tree', '--locked', '--prefix', 'none', '-e', 'normal').splitlines()
    keys = set(' '.join(row.split()[:2]) for row in names)
    rows, texts = [], {}
    for pkg in meta['packages']:
        key = pkg['name'] + ' v' + pkg['version']
        if key not in keys or pkg['name'] == APP:
            continue
        rows.append(key + '    ' + (pkg['license'] or pkg['repository'] or 'See source'))
        root = Path(pkg['manifest_path']).parent
        files = [p for p in root.iterdir() if p.is_file() and
                 p.name.lower().startswith(('license', 'copying', 'notice', 'copyright', 'licence'))]
        if pkg['name'] == 'epaint_default_fonts':
            files.extend((root / 'fonts').glob('*.txt'))
        for file in sorted(files):
            body = file.read_text('utf-8', errors='replace').strip()
            if body:
                texts.setdefault(body, []).append(key)
    assert len(rows) > 50
    parts = [f'{APP} {VERSION}  {target}', *sorted(rows)]
    for body, owners in texts.items():
        parts.extend(['', ', '.join(sorted(owners)), body])
    path.write_text('\n'.join(parts) + '\n', encoding='utf-8')


def verify(exe, work):
    assert run(exe, '--version') == f'{APP} {VERSION}'
    assert 'history' in run(exe, 'prompt')
    mod = work / 'sample map'
    mod.mkdir()
    original = b'3\n0 0 0\n1 0 0\n0 1 0\n1\n3 0 3 0 1 2\n'
    (mod / 'map.txt').write_bytes(original)

    def cli(*args):
        return json.loads(run(exe, '--module', mod, *args))

    def req(z):
        return json.dumps({'ops': [{'op': 'height', 'id': 1, 'z': z}]})
    a = cli('draft', '--request', req(1))['revision']
    b = cli('draft', '--request', req(2), '--append', a)['revision']
    assert cli('history')['versions'][0]['revision'] == a
    assert not cli('restore', a)['saved']
    assert cli('review')['revision'] == b
    assert cli('restore', a, '--replace', b)['revision'] == a
    assert cli('history')['versions'][0]['revision'] == b
    assert (mod / 'map.txt').read_bytes() == original


def linux(work):
    arch = run('dpkg', '--print-architecture')
    assert arch in ('amd64', 'arm64')
    files = work / 'root'
    (files / 'usr/bin').mkdir(parents=True)
    shutil.copy2(BIN / APP, files / 'usr/bin' / APP)
    share = files / 'usr/share'
    doc = share / 'doc' / APP
    doc.mkdir(parents=True)
    notices(doc / 'copyright')
    icons = share / 'icons/hicolor/256x256/apps'
    icons.mkdir(parents=True)
    shutil.copyfile('tools/map.png', icons / (APP + '.png'))
    (share / 'applications').mkdir()
    (share / 'applications/oh-my-map.desktop').write_text(
        '[Desktop Entry]\nType=Application\nName=oh-my-map\nExec=oh-my-map\n'
        'Icon=oh-my-map\nTerminal=false\nCategories=Development;Graphics;\n')
    (work / 'debian').mkdir()
    (work / 'debian/control').write_text('Source: oh-my-map\n')
    deps = run('dpkg-shlibdeps', '-O', 'root/usr/bin/oh-my-map', cwd=work).split('=', 1)[1]
    (files / 'DEBIAN').mkdir()
    (files / 'DEBIAN/control').write_text(f'''Package: oh-my-map
Version: {VERSION}
Architecture: {arch}
Maintainer: zhangzhao-gg <73875461+zhangzhao-gg@users.noreply.github.com>
Depends: {deps}, curl, libvulkan1, libxkbcommon0, fonts-noto-cjk
Recommends: pkexec, mesa-vulkan-drivers, xdg-desktop-portal
Section: graphics
Priority: optional
Homepage: https://openbrfstudio.okethan.com/oh-my-map/
Description: Warband campaign map viewer and agent draft tools
''')
    package = DEST / f'{APP}_{VERSION}_{arch}.deb'
    run('dpkg-deb', '--root-owner-group', '--build', files, package)
    run('dpkg-deb', '-x', package, work / 'verify')
    verify(work / 'verify/usr/bin' / APP, work)
    return package


def portable(work):
    stage = work / 'stage'
    stage.mkdir()
    check = work / 'verify'
    if sys.platform == 'darwin':
        assert platform.machine() == 'arm64'
        bundle = APP + '.app'
        source = ROOT / 'target/preview.noindex' / VERSION / bundle
        run('ditto', source, stage / bundle)
        notices(stage / 'THIRD-PARTY-NOTICES.txt')
        package = DEST / f'{APP}-macos-arm64.zip'
        run('ditto', '-c', '-k', '--norsrc', stage, package)
        run('ditto', '-x', '-k', package, check)
        run('codesign', '--verify', '--deep', '--strict', check / bundle)
        verify(check / bundle / 'Contents/MacOS' / APP, work)
    else:
        assert sys.platform == 'win32' and platform.machine().lower() in ('amd64', 'x86_64')
        (stage / APP).mkdir()
        notices(stage / APP / 'THIRD-PARTY-NOTICES.txt')
        exe = APP + '.exe'
        shutil.copyfile(BIN / exe, stage / APP / exe)
        package = DEST / f'{APP}-windows-x64.zip'
        with zipfile.ZipFile(package, 'w', zipfile.ZIP_DEFLATED) as z:
            for file in sorted((stage / APP).iterdir()):
                z.write(file, file.relative_to(stage))
        with zipfile.ZipFile(package) as z:
            z.extractall(check)
        verify(check / APP / exe, work)
    return package


DEST.mkdir(exist_ok=True, parents=True)
with tempfile.TemporaryDirectory() as folder:
    package = (linux if sys.platform == 'linux' else portable)(Path(folder))
checksum = hashlib.sha256(package.read_bytes()).hexdigest()
(DEST / 'SHA256SUMS').write_bytes(f'{checksum}  {package.name}\n'.encode())
(DEST / 'commit.txt').write_bytes((run('git', 'rev-parse', 'HEAD') + '\n').encode())
print(package.name, checksum)
