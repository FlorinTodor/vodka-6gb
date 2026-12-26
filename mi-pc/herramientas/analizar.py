"""Resumen de una o varias sesiones: python -I analizar.py sesion.log [otra.log]"""
import re, sys, os, csv
def q(v, p): v = sorted(v); return v[min(len(v) - 1, int(len(v) * p))] if v else 0
for path in sys.argv[1:]:
    f, h, vr, err = [], [], [], []
    for l in open(path, encoding='utf-8', errors='replace'):
        l = re.sub(r'\x1b?\[[0-9;]*m', '', l)
        if m := re.search(r'host: ([\d.]+) fps.*?, (\d+) draws', l): f.append((l[:19], float(m[1]), int(m[2])))
        if m := re.search(r'hitch: .*?dt_ms=([\d.]+)', l): h.append((l[:19], float(m[1])))
        if m := re.search(r'\blocal_mb=Some\((\d+)\)', l): vr.append(int(m[1]))
        if 'ERROR' in l[:60] or 'panicked' in l or 'device removed' in l: err.append(l.strip()[:200])
    g = [x for x in f if x[2] > 1500]; v = [x[1] for x in g]
    print(f'\n## {os.path.basename(path)}: {len(g) * 5 / 60:.0f} min de juego ({f[0][0][11:] if f else "-"} a {f[-1][0][11:] if f else "-"} UTC)')
    if not v: continue
    print(f'FPS reales: media {sum(v)/len(v):.1f}  mediana {q(v,.5)}  peor 5% {q(v,.05)}  peor 1% {q(v,.01)}  | <27: {100*sum(x<27 for x in v)/len(v):.0f}%  <24: {100*sum(x<24 for x in v)/len(v):.0f}%')
    for a, b in ((1500, 3000), (3000, 4500), (4500, 6000), (6000, 10**9)):
        s = [x[1] for x in g if a <= x[2] < b]
        if s: print(f'  objetos {a}-{b if b < 10**9 else "+"}: {len(s)*5/60:5.1f} min  media {sum(s)/len(s):.1f}')
    ini = g[0][0]; d = [x[1] for x in h if x[0] >= ini]
    print(f'Tirones: {len(d)} ({len(d)/(len(g)*5/3600):.0f}/h)  mediana {q(d,.5):.0f} ms  max {max(d, default=0):.0f} ms  >150 ms: {sum(x>150 for x in d)}')
    if vr: print(f'VRAM MB: mediana {q(vr,.5)}  max {max(vr)}')
    c = path[:-4] + '.gpu.csv'
    if os.path.exists(c):
        r = [x for x in list(csv.reader(open(c)))[1:] if len(x) == 6 and x[1].strip().isdigit()]
        u = [int(x[1]) for x in r]
        if u: print(f'GPU: media {sum(u)/len(u):.0f}%  al 97%+ el {100*sum(x>=97 for x in u)/len(u):.0f}% del tiempo  temp max {max(float(x[3]) for x in r):.0f} C')
    print(f'Errores: {len(err)}', *err[-3:], sep='\n  ')
