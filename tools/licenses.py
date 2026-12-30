"""Собирает THIRD-PARTY.md из лицензий всех библиотек, которые попадают в программу.
Запуск из корня: python tools/licenses.py"""
import json, pathlib, subprocess, sys
root = pathlib.Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.run(['cargo', 'metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-gnu'], cwd=root, capture_output=True, check=True).stdout)
pk = {p['id']: p for p in meta['packages']}
nodes = {n['id']: n for n in meta['resolve']['nodes']}
todo = [i for i in meta['workspace_members']]; seen = set()
while todo:
    i = todo.pop()
    if i in seen: continue
    seen.add(i)
    todo += [d['pkg'] for d in nodes[i]['deps'] if any(k['kind'] is None for k in d['dep_kinds'])]
texts = {}
for i in sorted(seen, key=lambda i: pk[i]['name']):
    p = pk[i]
    if i in meta['workspace_members']: continue
    d = pathlib.Path(p['manifest_path']).parent
    f = [x for x in sorted(d.iterdir()) if x.is_file() and x.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'UNLICENSE'))]
    # из двух лицензий на выбор берём MIT
    mit = [x for x in f if 'MIT' in x.name.upper()]
    body = '\n\n'.join(x.read_text('utf-8', 'replace').strip() for x in (mit or f))
    texts.setdefault(body, []).append(f"{p['name']} {p['version']} ({p['license']})")
out = ['# Сторонние компоненты\n', '''Распознавание речи: TinyASR и её модели, https://github.com/dkaraush/tinyasr, Apache-2.0.
Модели обучены в основном на YODAS v3 (ESPnet, CC BY 3.0), https://huggingface.co/datasets/espnet/yodas3.
Определение речи: Silero VAD, https://github.com/snakers4/silero-vad, MIT, Copyright (c) 2020-present Silero Team.
Показ окон: Microsoft Edge WebView2.\n''']
for body, names in sorted(texts.items(), key=lambda t: t[1][0]):
    out.append('## ' + ', '.join(names) + '\n')
    out.append(('```\n' + body + '\n```\n') if body else 'Текст лицензии в пакете не приложен, действует указанная в скобках.\n')
(root / 'THIRD-PARTY.md').write_text('\n'.join(out), 'utf-8', newline='\n')
print(len(seen), 'библиотек,', len(texts), 'текстов')
