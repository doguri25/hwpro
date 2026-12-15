#!/usr/bin/python3.12
"""경우 디렉터리 하나를 단계별로 요약한다: 조합 갱신 목록, 확정 목록, 끝 값, 지연."""
import json, sys, os, statistics
d = sys.argv[1]
rows = []
for fn in ('events.jsonl', 'steps.jsonl'):
    p = os.path.join(d, fn)
    if os.path.exists(p):
        for l in open(p, encoding='utf-8'):
            try: rows.append(json.loads(l))
            except Exception: pass
rows = sorted([r for r in rows if 'w' in r], key=lambda r: r['w'])
steps = []; cur = None
for r in rows:
    if 'step' in r:
        cur = {'name': r['step'], 'ev': []}; steps.append(cur); continue
    if cur is not None: cur['ev'].append(r)
lat = []
for s in steps:
    ev = s['ev']; page = [e for e in ev if 'ev' in e]
    upd = [e.get('data') for e in page if e['ev'] == 'compositionupdate']
    ins = [(e.get('inputType'), e.get('data')) for e in page if e['ev'] == 'input' and e.get('inputType') in ('insertText', 'insertFromComposition', 'insertFromPaste', 'insertReplacementText')]
    other = sorted({e.get('inputType') for e in page if e['ev'] == 'input'} - {'insertText', 'insertFromComposition', 'insertCompositionText', 'deleteCompositionText', 'insertFromPaste'} - {None})
    cs = sum(1 for e in page if e['ev'] == 'compositionstart'); ce = sum(1 for e in page if e['ev'] == 'compositionend')
    hp = [e.get('preedit') for e in ev if e.get('host_sig') in ('preedit-changed', 'own-preedit-changed')]
    ownc = [e.get('data') for e in page if e['ev'] == 'own-commit']
    ownp = [e.get('data') for e in page if e['ev'] == 'own-preedit']
    hc = [e.get('text') for e in ev if e.get('host_sig') in ('committed', 'own-commit')]
    final = next((e.get('val') for e in reversed(page) if 'val' in e), None)
    keys = [e.get('key') for e in page if e['ev'] == 'keydown' and e.get('key') not in ('Unidentified', 'Control', 'Shift')]
    print(f"== {s['name']}")
    print(f"   page: cstart={cs} cend={ce} updates={upd}")
    print(f"   page commits/inserts={ins} other_input={other} keys={keys}")
    if hp or hc: print(f"   host: preedit={hp} committed={hc}")
    if ownc or ownp: print(f"   own(page): preedit={ownp} commit={ownc}")
    print(f"   final={json.dumps(final, ensure_ascii=False)}")
    cl = sum(1 for e in page if e['ev'] == 'CLEARED')
    if cl:
        # 비우는 경우: 확정된 글자들을 이어 붙인 것이 '사용자가 친 글'
        txt = ''.join(e.get('data') or '' for e in page if e['ev'] == 'input' and e.get('inputType') in ('insertText', 'insertFromComposition', 'insertFromPaste'))
        print(f"   cleared={cl} committed_concat={json.dumps(txt, ensure_ascii=False)}")
    # 지연: host committed -> 같은 data의 page input
    for i, e in enumerate(ev):
        if e.get('host_sig') == 'own-commit':
            for f in ev[i+1:]:
                if f.get('ev') == 'own-commit' and f.get('data') == e.get('text'):
                    lat.append(f['w'] - e['w']); break
        if e.get('host_sig') in ('committed',):
            t = e.get('text')
            for f in ev[i+1:]:
                if f.get('ev') == 'input' and f.get('data') == t:
                    lat.append(f['w'] - e['w']); break
if lat:
    lat.sort()
    print(f"\nlatency host-commit -> page input (ms): n={len(lat)} median={statistics.median(lat)} p90={lat[int(len(lat)*0.9)-1]} max={lat[-1]}")
