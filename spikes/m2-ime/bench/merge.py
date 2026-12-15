#!/usr/bin/python3.12
"""events.jsonl(페이지·호스트 신호)와 steps.jsonl(구동 단계)을 시각 순으로 합쳐 짧은 줄로 찍는다."""
import json, sys, os
d = sys.argv[1]
rows = []
def load(fn):
    p = os.path.join(d, fn)
    if not os.path.exists(p): return
    for line in open(p, encoding='utf-8'):
        line = line.strip()
        if not line: continue
        try: rows.append(json.loads(line))
        except Exception: rows.append({'raw': line})
load('events.jsonl'); load('steps.jsonl')
head = [r for r in rows if 'w' not in r]
body = sorted([r for r in rows if 'w' in r], key=lambda r: r['w'])
for r in head: print('#', json.dumps(r, ensure_ascii=False))
for r in body:
    if 'step' in r: print(f"\n=== {r['step']}"); continue
    if 'host_sig' in r:
        print(f"   [host] {r['host_sig']} {json.dumps(r.get('preedit', r.get('text')), ensure_ascii=False)}" + (f" cur={r['cursor']}" if 'cursor' in r else '')); continue
    if r.get('ev') == 'keyup': continue
    parts = [r.get('ev', '?')]
    if 'key' in r: parts.append(f"key={r['key']!s} code={r['code']} kc={r['kc']}" + (f" mods={r['mods']}" if r.get('mods') else '') + (' REPEAT' if r.get('rep') else ''))
    if 'inputType' in r: parts.append(f"type={r['inputType']}")
    if 'data' in r: parts.append(f"data={json.dumps(r['data'], ensure_ascii=False)}")
    if 'isComposing' in r: parts.append(f"comp={int(bool(r['isComposing']))}")
    if 'clip' in r: parts.append(f"clip={r['clip']}")
    parts.append(f"val={json.dumps(r.get('val'), ensure_ascii=False)} sel={r.get('sel')}")
    print('  ' + ' '.join(parts))
