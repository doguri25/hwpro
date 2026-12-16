import sys, collections, glob
prefix = sys.argv[1]  # e.g. .../hwp-q12
files = sorted(glob.glob(prefix + "-*.tsv"))
docs = {}
q1 = collections.Counter(); q1u = collections.Counter()
offs = collections.Counter(); why = collections.Counter()
status = collections.Counter()
for f in files:
    for line in open(f, encoding='utf-8'):
        p = line.rstrip('\n').split('\t')
        if p[0] == 'doc':
            docs[int(p[1])] = p[2:]
        elif p[0] == 'q1':
            key = '\t'.join(p[2:-1]); q1[key] += int(p[-1]); q1u[key] += 1
        elif p[0] == 'off':
            offs['\t'.join(p[2:-1])] += int(p[-1])
        elif p[0] == 'why':
            why['\t'.join(p[2:-1])] += int(p[-1])
KN = ['표', '개체', '글만']
NK = 13
tot = [[0]*NK for _ in KN]
cc = [0,0,0]; pp=[0,0,0]; ext=[0,0]
before = collections.Counter(); after = collections.Counter()
for i, d in docs.items():
    st = d[0]
    if st != 'ok':
        status[(st, d[1])] += 1
        if st == 'view': before['보기만']+=1; after['보기만']+=1
        continue
    v = list(map(int, d[1:]))
    for j in range(3): cc[j]+=v[j]; pp[j]+=v[3+j]
    if len(v) >= 6+3*NK+2: ext[0]+=v[6+3*NK]; ext[1]+=v[6+3*NK+1]
    locked_units = 0; locked_paras_after = v[5]; paras_total = v[3]
    for k in range(3):
        row = v[6+k*NK:6+(k+1)*NK]
        for t in range(NK): tot[k][t]+=row[t]
        locked_units += row[1]
    units_total = sum(v[6+k*NK] for k in range(3))
    if locked_units == 0: before['모두']+=1
    elif locked_units == units_total: before['보기만']+=1
    else: before['일부']+=1
    if locked_paras_after == 0: after['모두']+=1
    elif locked_paras_after == paras_total: after['보기만']+=1
    else: after['일부']+=1
def pct(a,b): return '-' if b==0 else f'{a*100/b:.1f}%'
print('상태', dict(status))
print('문서 전', dict(before), '후', dict(after))
print(f'칸 글자 전체 {cc[0]}, 고칠 수 없음 전 {cc[1]} ({pct(cc[1],cc[0])}) 후 {cc[2]} ({pct(cc[2],cc[0])})')
print(f'뒤에도 잠긴 칸 문단 중 확장 컨트롤 글자 덧붙은 값만 다른 것: {ext[0]}문단, {ext[1]}글자 (칸 글자의 {pct(ext[1],cc[0])})')
print(f'문단(모든 깊이) 전체 {pp[0]}, 잠김 전 {pp[1]} ({pct(pp[1],pp[0])}) 후 {pp[2]} ({pct(pp[2],pp[0])})')
names = ['units','locked','unl_inner','unl_cell','unl_top','inner','inner_ok','inner_ch','inner_ch_ok','cell','cell_ok','cell_ch','cell_ch_ok']
for k in range(3):
    t = dict(zip(names, tot[k]))
    print(f"[{KN[k]}] 단위 {t['units']} 잠김 {t['locked']} ({pct(t['locked'],t['units'])}) | 잠긴 단위 중 안쪽 문단 하나라도 풀림 {t['unl_inner']} ({pct(t['unl_inner'],t['locked'])}), 칸 문단 하나라도 {t['unl_cell']} ({pct(t['unl_cell'],t['locked'])}), 최상위 문단 글 풀림 {t['unl_top']} ({pct(t['unl_top'],t['locked'])})")
    print(f"     안쪽 문단 {t['inner']} 중 풀림 {t['inner_ok']} ({pct(t['inner_ok'],t['inner'])}), 글자 {t['inner_ch']} 중 {t['inner_ch_ok']} ({pct(t['inner_ch_ok'],t['inner_ch'])}) | 칸 문단 {t['cell']} 중 {t['cell_ok']} ({pct(t['cell_ok'],t['cell'])}), 글자 {t['cell_ch']} 중 {t['cell_ch_ok']} ({pct(t['cell_ch_ok'],t['cell_ch'])})")
print('== 잠긴 단위 까닭 갈래')
for k,c in why.most_common(): print(f'  {c}\t{k}')
print('== 물음1 위 25 (걸린 단위 수, 레코드 수 아님: 단위마다 1)')
for k,c in q1u.most_common(25): print(f'  단위 {q1[k]}\t문서 {c}\t{k}')
print('== 처음 다른 자리 위 30')
for k,c in offs.most_common(30): print(f'  {c}\t{k}')
