import sys, collections, glob
files = sys.argv[1:]
rows = []
docs = collections.Counter()
for f in files:
    for line in open(f, encoding='utf-8'):
        c = line.rstrip('\n').split('\t')
        if len(c) < 4 or c[0] not in ('hwp','hwpx'): continue
        if c[2] == 'doc':
            if c[3] == '준비': docs[(c[0],'준비')] += 1
            elif c[3].startswith('건너뜀'): docs[(c[0],c[3])] += 1
            continue
        rows.append(c)
print("== 문서 ==")
for k,v in sorted(docs.items()): print(k, v)
def short(s):
    return s.split('{')[0].split('(')[0]
for fmt in ('hwp','hwpx'):
    print(f"\n== {fmt}: 고침별 제품 결과 ==")
    by = collections.defaultdict(collections.Counter)
    for c in rows:
        if c[0]!=fmt: continue
        by[c[2]][short(c[3])] += 1
    for k in sorted(by): print(k, dict(by[k]))
    print(f"\n== {fmt}: 받았을 때 저장본 값 남음 / R1 값 ==")
    sv = collections.defaultdict(collections.Counter)
    for c in rows:
        if c[0]!=fmt or len(c)<6: continue
        if c[3]=='ok': sv[c[2]]['saved='+c[5]] += 1
        if c[3] not in ('na',) and len(c)>4: sv[c[2]]['r1='+c[4]] += 1
    for k in sorted(sv): print(k, dict(sv[k]))
    print(f"\n== {fmt}: 머리 R0'->R1 갈래 ==")
    hd = collections.defaultdict(collections.Counter)
    for c in rows:
        if c[0]!=fmt or len(c)<7: continue
        h = c[6]
        if fmt=='hwp':
            h = '같음' if h=='같음' else ('덧붙기만' if h.endswith('true') else ('아님:'+h if h.endswith('false') else h))
        else:
            if h.startswith('덧붙기'): h='덧붙기'
        hd[c[2]][h] += 1
    for k in sorted(hd): print(k, dict(hd[k]))
    if fmt=='hwp':
        print("\n== hwp: 받은 저장본 다른 단위(전체/내용) ==")
        u = collections.defaultdict(collections.Counter)
        oh = collections.defaultdict(collections.Counter)
        ch = collections.defaultdict(collections.Counter)
        for c in rows:
            if c[0]!=fmt or c[3]!='ok': continue
            content = c[8].split('/')[-1] if '/' in c[8] else c[8]
            u[c[2]][content] += 1
            oh[c[2]][c[9]] += 1
            ch[c[2]][c[7]] += 1
        for k in sorted(u): print(k, dict(u[k]))
        print("-- 저장본 DocInfo vs O")
        for k in sorted(oh): print(k, dict(oh[k]))
        print("-- 바뀐 스트림")
        for k in sorted(ch): print(k, dict(ch[k]))
    else:
        print("\n== hwpx: 스파이크 ==")
        sp = collections.defaultdict(collections.Counter)
        su = collections.defaultdict(collections.Counter)
        for c in rows:
            if c[0]!=fmt or len(c)<11: continue
            if c[3]!='HeaderChanged': continue
            sp[c[2]][short(c[10])] += 1
            if c[10]=='ok':
                sp[c[2]]['값='+c[11]] += 1
                su[c[2]][c[12]] += 1
        for k in sorted(sp): print(k, dict(sp[k]))
        print("-- 스파이크 ok: 바뀐항목|다른단위")
        for k in sorted(su): print(k, dict(collections.Counter({ (x.split('|')[0]+'|내용'+x.split('내용')[-1]):v for x,v in su[k].items()})))

print("\n== 새 모양 vs O 원래 모양 ==")
for fmt in ('hwp','hwpx'):
    sd = collections.defaultdict(collections.Counter)
    for c in rows:
        if c[0]!=fmt or len(c)<15: continue
        if c[2] in ('잠긴단위굵게',): continue
        v = c[14]
        if fmt=='hwp':
            key = v
        else:
            key = 'O만없음' if v.startswith('O만[]') else ('O만있음' if v.startswith('O만') else v)
        sd[c[2]][key] += 1
    print('--', fmt)
    for k in sorted(sd): print(k, dict(sd[k].most_common(6)))

print("\n== hwpx 스파이크 ok: 바뀐 항목 수/내용 단위 ==")
su = collections.defaultdict(collections.Counter)
for c in rows:
    if c[0]!='hwpx' or len(c)<13 or c[10]!='ok': continue
    ch, un = c[12].split('|')
    su[c[2]][f"항목{len(ch.split(','))}개 내용{un.split('내용')[-1]}"] += 1
for k in sorted(su): print(k, dict(su[k]))
print("\n== hwp 받음: 바뀐 스트림 수 ==")
sc = collections.defaultdict(collections.Counter)
for c in rows:
    if c[0]!='hwp' or c[3]!='ok': continue
    sc[c[2]][f"스트림{len(c[7].split(','))}개"] += 1
for k in sorted(sc): print(k, dict(sc[k]))
