import json, os, collections
rows=[]; C=collections.Counter()
for f in sorted(os.listdir('res_c')):
    d=json.load(open('res_c/'+f))
    if 'timeout' in d: C['시간초과']+=1; continue
    if 'crash' in d: C['비정상종료']+=1; continue
    if 'error' in d: C['열기실패']+=1; continue
    if 'skip' in d: C['대상없음']+=1; continue
    rows.append(d)
print(dict(C), '측정', len(rows))
def q(v):
    v=sorted(v); n=len(v); return f"중앙 {v[n//2]:.2f} / 90% {v[int(n*0.9)]:.2f} / 최대 {v[-1]:.2f}"
for k in ['ins_ms','ins_render_ms','ins_total_ms','del_ms','del_repaginate_ms','del_render_ms','bold_ms','bold_repaginate_ms','bold_render_ms','ins10_one_call_ms','ins10_batch_ms','ins10_batch_inner_ms','ins10_separate_ms','all_pages_svg_ms']:
    v=[r[k] for r in rows if k in r]
    print(f"{k:22s} n={len(v)} {q(v)}")
# 쪽 수 구간별
B=[(1,1),(2,5),(6,20),(21,60),(61,10000)]
for a,b in B:
    v=[r for r in rows if a<=r['pages']<=b]
    if not v: continue
    t=sorted(r['ins_total_ms'] for r in v); o=sorted(r['open_ms'] for r in v)
    print(f"쪽 {a}-{b}: 문서 {len(v)} 넣기+그리기 중앙 {t[len(t)//2]:.1f} 최대 {t[-1]:.1f}ms / 열기 중앙 {o[len(o)//2]:.0f}ms / 넣기÷열기 중앙 {sorted(r['ins_ms']/max(r['open_ms'],0.01) for r in v)[len(v)//2]:.2f}")
import math
xs=[math.log(r['pages']) for r in rows]; ys=[math.log(max(r['ins_ms'],0.01)) for r in rows]
mx=sum(xs)/len(xs); my=sum(ys)/len(ys)
sl=sum((x-mx)*(y-my) for x,y in zip(xs,ys))/sum((x-mx)**2 for x in xs)
print('log(넣기) ~ log(쪽) 기울기', round(sl,2))
ratio=[r['ins_ms']/max(r['open_ms'],0.01) for r in rows]
print('넣기/열기 비율', q(ratio))
slow=sorted(rows,key=lambda r:-r['ins_total_ms'])[:6]
for r in slow: print('  느린 문서 쪽', r['pages'], '크기', r['bytes'], '넣기', r['ins_ms'], '그리기', r['ins_render_ms'], '열기', r['open_ms'], '지우기', r['del_ms'], '지운뒤조판', r['del_repaginate_ms'], '굵게', r['bold_ms'], '묶음10', r['ins10_batch_ms'], '한호출10', r['ins10_one_call_ms'], '따로10', r['ins10_separate_ms'])
pc=collections.Counter('같음' if r['pages_after_del'][0]==r['pages_after_del'][1] else '다름' for r in rows); print('지우기 뒤 쪽수', dict(pc))
