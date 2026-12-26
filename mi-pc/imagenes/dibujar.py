"""Dibuja las imagenes de Vodka 6GB en SVG: python -I dibujar.py CARPETA"""
import math, random, sys, os
W, H, HZ = 1280, 640, 430
P = {
 'produccion': dict(cielo=('#1b0b3a', '#5b1a6e', '#d1346b', '#ff9a4d'), sol=('#ffe27a', '#ff4f7b'), agua=('#5a1a63', '#12082a'), ed=('#2a1048', '#1a0a33'), luz='#ffd27a', neon='#ff5fa2', sil='#0d0520', et='PRODUCCIÓN', sub='LA ESTABLE · PARA JUGAR LA HISTORIA', b=('#ff5fa2', '#ff9a4d')),
 'dev': dict(cielo=('#04121f', '#063a4a', '#0a7d7a', '#7be0a0'), sol=('#e9ffd0', '#2fd3a6'), agua=('#075058', '#031019'), ed=('#07303d', '#04202c'), luz='#9dffcf', neon='#4ade80', sil='#020b12', et='DEV', sub='LO NUEVO · EN PRUEBAS', b=('#4ade80', '#38d6e0')),
}
def palmera(x, y, h, inc, c, s):
    r = random.Random(s); tx, ty = x + inc, y - h; w = h * .028
    o = [f'<path d="M{x-w*1.5:.1f},{y} Q{x+inc*.1:.1f},{y-h*.55:.1f} {tx-w*.5:.1f},{ty:.1f} L{tx+w*.5:.1f},{ty:.1f} Q{x+inc*.1+w*2:.1f},{y-h*.55:.1f} {x+w*1.5:.1f},{y} Z" fill="{c}"/>']
    for a in (-172, -150, -122, -95, -68, -40, -14, 8, 188):
        a = math.radians(a + r.uniform(-7, 7)); L = h * r.uniform(.36, .46)
        cx, cy = tx + math.cos(a) * L * .6, ty + math.sin(a) * L * .6 - h * .05
        ex, ey = tx + math.cos(a) * L, ty + math.sin(a) * L * .55 + h * .13
        q = lambda t: ((1-t)**2*tx + 2*t*(1-t)*cx + t*t*ex, (1-t)**2*ty + 2*t*(1-t)*cy + t*t*ey)
        o.append(f'<path d="M{tx:.1f},{ty:.1f} Q{cx:.1f},{cy:.1f} {ex:.1f},{ey:.1f}" stroke="{c}" stroke-width="{w*.55:.1f}" fill="none" stroke-linecap="round"/>')
        for i in range(3, 24):   # hojas colgando a los dos lados del nervio
            t = i / 24; px, py = q(t); nx, ny = q(min(1, t + .04)); d = math.atan2(ny - py, nx - px); l = h * .105 * math.sin(math.pi * min(1, t * .9 + .12))
            for lado in (1, -1):
                b = d + lado * 1.05; vx, vy = px + math.cos(b) * l, py + math.sin(b) * l + l * .45
                o.append(f'<path d="M{px:.1f},{py:.1f} L{vx:.1f},{vy:.1f}" stroke="{c}" stroke-width="{max(1.1, w*.32):.1f}" stroke-linecap="round"/>')
    return ''.join(o)
def edificios(c, luz, alto, s, op):
    r = random.Random(s); x = -10; o = []
    while x < W + 10:
        w = r.randint(34, 78); k = 1 - .55 * abs(x - W * .5) / (W * .5); h = r.randint(int(alto * .35), alto) * k + 18; y = HZ - h
        o.append(f'<rect x="{x}" y="{y:.0f}" width="{w}" height="{h:.0f}" fill="{c}"/>')
        if r.random() < .3: o.append(f'<rect x="{x+w*.46:.0f}" y="{y-24:.0f}" width="3" height="24" fill="{c}"/>')
        for yy in range(int(y) + 9, HZ - 8, 11):
            for xx in range(x + 6, x + w - 7, 9):
                if r.random() < .3: o.append(f'<rect x="{xx}" y="{yy}" width="4" height="5" fill="{luz}" opacity="{r.uniform(.3,.95)*op:.2f}"/>')
        x += w + r.choice((0, 0, 4, 9))
    return ''.join(o)
def imagen(n):
    c = P[n]; r = random.Random(6); g = lambda i, cs, d='x2="0" y2="1"': f'<linearGradient id="{i}" x1="0" y1="0" {d}>' + ''.join(f'<stop offset="{k/(len(cs)-1):.2f}" stop-color="{v}"/>' for k, v in enumerate(cs)) + '</linearGradient>'
    sx, sy, sr = 900, 300, 178
    o = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}"><defs>', g('ci', c['cielo']), g('so', c['sol']), g('ag', c['agua']), g('bo', c['b'], 'x2="1" y2="0"'), g('ch', ('#ffffff', '#f3e9ff', '#c9b6e6') if n != 'dev' else ('#ffffff', '#e6fff4', '#a9dfcf')),
         f'<linearGradient id="om" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="{c["sil"]}" stop-opacity=".78"/><stop offset=".62" stop-color="{c["sil"]}" stop-opacity="0"/></linearGradient>',
         '<filter id="ne" x="-20%" y="-40%" width="140%" height="180%"><feGaussianBlur stdDeviation="14"/></filter><filter id="ha" x="-60%" y="-60%" width="220%" height="220%"><feGaussianBlur stdDeviation="46"/></filter><mask id="ra"><rect width="1280" height="640" fill="#fff"/>',
         *[f'<rect x="600" y="{y}" width="600" height="{h}" fill="#000"/>' for y, h in ((292, 4), (318, 6), (345, 9), (373, 12), (403, 15))], '</mask></defs>',
         f'<rect width="{W}" height="{HZ}" fill="url(#ci)"/>']
    o += [f'<circle cx="{r.uniform(0,W):.0f}" cy="{r.uniform(0,210)**1:.0f}" r="{r.uniform(.6,1.7):.1f}" fill="#fff" opacity="{r.uniform(.25,.9):.2f}"/>' for _ in range(95)]
    o += [f'<circle cx="{sx}" cy="{sy}" r="{sr+18}" fill="{c["sol"][1]}" opacity=".55" filter="url(#ha)"/><circle cx="{sx}" cy="{sy}" r="{sr}" fill="url(#so)" mask="url(#ra)"/>',
          edificios(c['ed'][0], c['luz'], 150, 3, .55), edificios(c['ed'][1], c['luz'], 104, 11, 1), f'<rect y="{HZ}" width="{W}" height="{H-HZ}" fill="url(#ag)"/>']
    for i in range(74):
        t = r.random(); y = HZ + 6 + t * 190; w = r.uniform(20, 150) * (.35 + t); x = sx + r.gauss(0, 60 + 150 * t) - w / 2
        o.append(f'<rect x="{x:.0f}" y="{y:.0f}" width="{w:.0f}" height="{1.4+t*3:.1f}" rx="2" fill="{c["sol"][i%2]}" opacity="{.62-.42*t:.2f}"/>')
    o += [palmera(1190, 660, 430, -46, c['sil'], 1), palmera(1262, 660, 300, 24, c['sil'], 5), palmera(1086, 662, 236, 30, c['sil'], 9), f'<rect width="{W}" height="{H}" fill="url(#om)"/>']
    F = "font-family=\"'Segoe UI Black','Arial Black',sans-serif\" font-style=\"italic\""; G = "font-family=\"'Bahnschrift','Segoe UI',sans-serif\""
    tx = lambda a, y, z: f'<text x="64" y="{y}" {F} font-size="{z}" {a}</text>'
    o += [tx(f'fill="{c["neon"]}" opacity=".8" filter="url(#ne)">VODKA', 262, 150), tx(f'fill="{c["neon"]}" opacity=".7" filter="url(#ne)">6GB', 404, 150),
          tx('fill="url(#ch)">VODKA', 262, 150), tx('fill="url(#bo)">6GB', 404, 150)]
    a = 24 + len(c['et']) * 19.5
    o += [f'<rect x="70" y="80" width="{a:.0f}" height="42" rx="8" fill="url(#bo)"/><text x="{70+a/2:.0f}" y="110" {G} font-weight="700" font-size="26" letter-spacing="3" text-anchor="middle" fill="{c["sil"]}">{c["et"]}</text>',
          f'<text x="70" y="462" {G} font-weight="600" font-size="25" letter-spacing="2" fill="#fff">HECHA A MEDIDA · RTX 2060 · RYZEN 5 3600X</text>',
          f'<text x="70" y="500" {G} font-size="21" letter-spacing="2" fill="#fff" opacity=".82">{c["sub"]}</text>',
          f'<text x="70" y="584" {G} font-size="20" letter-spacing="1.5" fill="{c["luz"]}">por FlorinTodor · versión no oficial basada en Vodka</text></svg>']
    return ''.join(o)
for n in P:
    open(os.path.join(sys.argv[1], n + '.svg'), 'w', encoding='utf-8', newline='\n').write(imagen(n))
