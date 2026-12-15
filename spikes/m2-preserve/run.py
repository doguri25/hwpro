# 사용: python3 -I run.py <bin> <list.tsv> <결과디렉터리> <cpu> [timeout초] [추가 인자...]
import subprocess, sys, os, json, time
binp, lst, outd, cpu = sys.argv[1:5]
to = int(sys.argv[5]) if len(sys.argv) > 5 else 300
extra = sys.argv[6:]
os.makedirs(outd, exist_ok=True)
for line in open(lst):
    lab, size, path = line.rstrip('\n').split('\t')
    out = os.path.join(outd, lab + '.json')
    if os.path.exists(out):
        continue
    t = time.time()
    try:
        p = subprocess.run(['taskset', '-c', cpu, binp, path, out] + extra, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=to)
        if p.returncode != 0 or not os.path.exists(out):
            json.dump({'crash': p.returncode, 'stderr': p.stderr.decode('utf-8', 'replace')[-600:]}, open(out, 'w'))
    except subprocess.TimeoutExpired:
        json.dump({'timeout': to}, open(out, 'w'))
    print(lab, round(time.time() - t, 1), flush=True)
