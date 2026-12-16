import sys, glob, collections, re
prefix = sys.argv[1]
files = sorted(glob.glob(prefix + "-*.tsv"))
picks_docs = 0; chosen = 0; docs = set(); skip = collections.Counter(); errs = collections.Counter()
res = collections.Counter(); resdocs = collections.defaultdict(set)
outside = collections.Counter(); reject = collections.Counter(); notry = collections.Counter()
dep = collections.Counter(); depdocs = collections.defaultdict(set)
ok_by_scen = collections.Counter(); tot_by_scen = collections.Counter()
for f in files:
    for line in open(f, encoding='utf-8'):
        p = line.rstrip('\n').split('\t')
        if len(p) < 2 or p[0] == '끝': continue
        i = int(p[0]); kind = p[1]
        docs.add(i)
        if kind == 'skip': skip[p[2]] += 1
        elif kind == 'err': errs[p[2]] += 1
        elif kind == 'picks':
            if int(p[3]) > 0: picks_docs += 1
            chosen += int(p[3])
        elif kind == 'res':
            scen, pol = p[2], p[3]
            if pol == '시도 못함':
                notry[(scen, re.sub(r'\d+', 'N', p[4]))] += 1; tot_by_scen[(scen,'시도 못함')] += 1; continue
            if pol == '엄격' and p[4].startswith('머리 정보'):
                res[(scen, pol, '머리 정보 바뀜')] += 1; continue
            body = p[4]
            if body == '병합 거절' or body == '제품 병합 거절':
                cat = body
                reason = '\t'.join(p[5:]).split(' | ')[0].split('\t제품잠김')[0]
                reject[(pol, scen, body, reason)] += 1
            else:
                da = '\t'.join(p[5:-4])
                inside = '밖 같음' if da == '밖 같음' else '밖 다름'
                cat = f'{body} / {inside}'
                if da != '밖 같음':
                    for d in da[len('밖 다름: '):].split(' ; '):
                        outside[(pol, scen, d)] += 1
            res[(scen, pol, cat)] += 1
            resdocs[(scen, pol, cat)].add(i)
        elif kind == 'dep':
            scen = p[2]; d = '\t'.join(p[3:])
            dep[(scen, d)] += 1; depdocs[(scen, d)].add(i)
print('문서', len(docs), '건너뜀', dict(skip), '오류', dict(errs))
print('풀린 칸 문단이 있는 문서', picks_docs, '고른 칸 문단', chosen)
print('== 결과 (시나리오, 정책, 결과): 시도 수 / 문서 수')
for k in sorted(res): print(f'  {k}: {res[k]} / {len(resdocs[k])}')
print('== 시도 못함'); [print('  ', k, c) for k, c in notry.most_common()]
print('== 거절 까닭'); [print('  ', k, c) for k, c in reject.most_common(30)]
print('== 밖 다름 항목(정책, 시나리오, 항목): 시도 수'); [print('  ', k, c) for k, c in outside.most_common(40)]
print('== 물음 4: R0\'→R1 딸린 변화 (시나리오, 항목): 시도 수 / 문서 수')
for k, c in sorted(dep.items(), key=lambda x: -x[1])[:60]: print(f'  {k}: {c} / {len(depdocs[k])}')
