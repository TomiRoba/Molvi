"""Публикует собранный установщик в GitHub Releases вместе с файлом для автообновления.
python tools/release.py "Что нового"   (сначала sh tools/build.sh)"""
import datetime, json, pathlib, subprocess, sys
root = pathlib.Path(__file__).resolve().parent.parent
conf = json.loads((root / 'src-tauri/tauri.conf.json').read_text('utf-8'))
name, version = conf['productName'], conf['version']
repo = conf['plugins']['updater']['endpoints'][0].split('github.com/')[1].split('/releases')[0]
out = root / 'target/x86_64-pc-windows-gnu/release/bundle/nsis'
exe = out / f'{name}_{version}_x64-setup.exe'
sig = out / (exe.name + '.sig')
notes = sys.argv[1]
latest = out / 'latest.json'
latest.write_text(json.dumps({
    'version': version, 'notes': notes, 'pub_date': datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ'),
    'platforms': {'windows-x86_64': {'signature': sig.read_text('utf-8'), 'url': f'https://github.com/{repo}/releases/download/v{version}/{exe.name}'}},
}, ensure_ascii=False, indent=2), 'utf-8')
subprocess.run(['gh', 'release', 'create', f'v{version}', str(exe), str(latest), '--repo', repo, '--title', f'{name} {version}', '--notes', notes], check=True)
