import os, sys
root = sys.argv[1]; n = int(sys.argv[2]); ext = sys.argv[3]
fs = []
for d, _, names in os.walk(root):
    if '/.git' in d: continue
    for x in names:
        if x.lower().endswith('.' + ext):
            p = os.path.join(d, x)
            fs.append((os.path.getsize(p), p))
fs.sort()
print(len(fs), file=sys.stderr)
# 크기 순으로 고르게 n개
step = len(fs) / n
sel = [fs[int(i * step)] for i in range(n)]
for i, (s, p) in enumerate(sel):
    print(f"H{i+1:03d}\t{s}\t{p}")
