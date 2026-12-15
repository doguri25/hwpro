import json, os, sys, collections, statistics as st
d = 'res_a'
docs = {}
for f in sorted(os.listdir(d)):
    docs[f[:-5]] = json.load(open(os.path.join(d, f)))
DIST={'H106','G008','G061','G098'}
for k in DIST: docs[k]={'error':'배포용(ViewText) 제외'}
docs.pop('L1',None)  # H129와 같은 파일
print('문서', len(docs))
kinds = collections.Counter()
ok = []
for k, v in docs.items():
    if 'timeout' in v: kinds['시간 초과'] += 1
    elif 'crash' in v: kinds['비정상 종료'] += 1
    elif 'error' in v:
        e = v['error']
        kinds['HWP3 등 CFB 아님' if 'magic' in e else ('열기 실패' if e.startswith('open') else e[:40])] += 1
    else: ok.append(k)
print('열기 결과', dict(kinds), '정상', len(ok))
pages = sorted(docs[k]['pages'] for k in ok)
print('쪽 분포 min/q1/med/q3/max', pages[0], pages[len(pages)//4], pages[len(pages)//2], pages[3*len(pages)//4], pages[-1])
r0eq = sum(1 for k in ok if docs[k].get('r0_records_equal'))
print('R0(보통 무편집 저장) 레코드 동일', r0eq, '/', len(ok))
ex = collections.Counter(s for k in ok for s in docs[k].get('r0_extra_streams', []))
print('R0 추가 스트림', dict(ex))
cnt = sum(1 for k in ok if docs[k].get('r0p_count_eq'))
allsame = sum(1 for k in ok if docs[k].get('r0p_units')==docs[k].get('r0p_units_same'))
u = sum(docs[k]['r0p_units'] for k in ok); us = sum(docs[k]['r0p_units_same'] for k in ok)
di = sum(1 for k in ok if docs[k].get('r0p_docinfo_eq'))
print(f"R0'(강제 재직렬화) 단위 수 같음 {cnt}/{len(ok)}, 모든 문단 동일 {allsame}/{len(ok)}, 문단 단위 동일 {us}/{u} ({us/u*100:.1f}%), DocInfo 동일 {di}/{len(ok)}")
for sc in ['ins','split','cell','merge','bold']:
    for strat in ['three','track','hybrid']:
        n=0; skip=0; err=collections.Counter(); P=collections.Counter(); fails=collections.Counter()
        for k in ok:
            s = docs[k]['scen'].get(sc, {})
            if 'skip' in s: skip+=1; continue
            if 'error' in s: err['편집/저장 오류: '+s['error'][:30]]+=1; continue
            m = s.get(strat)
            if m is None: err['없음']+=1; continue
            if 'error' in m: err[m['error'][:40]]+=1; continue
            n+=1
            p1 = m['p1_bad_units']==0 and m['p1_count_ok']
            p1l = (m['p1_bad_units']-m.get('p1_bad_lineseg_only',0))==0 and m['p1_count_ok']
            p2 = m['p2_docinfo_same']
            p3 = not m['p3_extra_streams']
            p4 = m['p4_other_streams_same']
            p5 = m.get('p5_ok', False)
            P['1']+=p1; P['1줄배치제외']+=p1l; P['2']+=p2; P['3']+=p3; P['4']+=p4; P['5']+=p5
            if sc=='cell': P['칸글']+=m.get('cell_text_ok',False)
            if not p1: fails['(1) '+('줄배치만' if p1l else '그밖')]+=1
            if not p5:
                if 'p5_error' in m: fails['(5) 다시 열기 실패']+=1
                elif m.get('p5_text_bad',0): fails['(5) 글 다름']+=1
                else: fails['(5) 쪽 수 다름']+=1
                r1 = s.get('r1_reopen_pages','')
                if f"Ok({s['pages_edit']})" != r1: fails['(5) 중 R1 자체도 쪽 수 다름']+=1
        print(f"{sc:5s} {strat:5s} 시험 {n} 건너뜀 {skip} 오류 {dict(err)} 통과 {dict(P)} 실패유형 {dict(fails)}")
    sp = [docs[k]['scen'][sc].get('spill',0) for k in ok if 'spill' in docs[k]['scen'].get(sc,{})]
    tm = [docs[k]['scen'][sc].get('track_matches_gt') for k in ok if 'track_matches_gt' in docs[k]['scen'].get(sc,{})]
    te = collections.Counter(docs[k]['scen'][sc]['track_error'][:30] for k in ok if 'track_error' in docs[k]['scen'].get(sc,{}))
    print(f"      부작용 단위 있는 문서 {sum(1 for x in sp if x)}/{len(sp)} 합 {sum(sp)} 최대 {max(sp) if sp else 0}; 추적=정답 {sum(1 for x in tm if x)}/{len(tm)} 추적오류 {dict(te)}")
    ls = collections.Counter()
    for k in ok:
        s=docs[k]['scen'].get(sc,{})
        if 'lineseg_r1' in s:
            o,r=s['lineseg_o'],s['lineseg_r1']
            ls['R1 줄배치 있음' if r[0]>0 else 'R1 줄배치 없음']+=1
            ls['bit31 표지 있음']+= r[1]>0
    print('      고친 문단 줄 배치', dict(ls))
# 시간·메모리
rows=[]
for k in ok:
    s=docs[k]['scen'].get('ins',{})
    if 'export_ms' in s and 'three' in s and 'merge_ms' in s['three']:
        rows.append((docs[k]['pages'], docs[k]['bytes'], s['export_ms'], s['three']['merge_ms'], s['three'].get('reopen_ms',0), docs[k]['r0p_ms'], s.get('save_peak_rss_kib',0)-s.get('rss_before_save_kib',0), s.get('save_peak_rss_kib',0), docs[k]['open_ms']))
def q(v):
    v=sorted(v); return f"중앙 {v[len(v)//2]} 90% {v[int(len(v)*0.9)]} 최대 {v[-1]}"
print('저장 n', len(rows))
print("export(R1) ms", q([r[2] for r in rows])); print("보존 병합 ms", q([r[3] for r in rows])); print("검증 다시 열기 ms", q([r[4] for r in rows])); print("R0' 만들기 ms", q([r[5] for r in rows])); print('저장 중 RSS 증가 KiB', q([r[6] for r in rows])); print('열기 ms', q([r[8] for r in rows]))
big=sorted(rows)[-5:]
for r in big: print('  큰 문서 쪽', r[0], '크기', r[1], 'export', r[2], '병합', r[3], '다시열기', r[4], "R0'", r[5], '최대RSS KiB', r[7])
