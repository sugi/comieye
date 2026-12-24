import collections, json, statistics, sys

runs = collections.defaultdict(list)
for line in open(sys.argv[1]):
    r = json.loads(line)
    runs[r["app"], r["mode"]].append(r)
keys = ["first_ms", "total_ms", "pages_per_s", "gap_p95", "gap_max", "frame_p50", "cpu_s", "mem_mb"]
print(f"{"median":<22}" + "".join(f"{k:>12}" for k in keys) + "  runs view / renderer")
for (app, mode), rs in runs.items():
    vals = "".join(f"{statistics.median(r[k] for r in rs):>12.1f}" for k in keys)
    print(f"{app + ' ' + mode:<22}{vals}  {len(rs):>4} {rs[0]['view']} {rs[0]['renderer']}")
