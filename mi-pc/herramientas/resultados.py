"""Tabla de resultados del banco: python -I resultados.py [ETIQUETA ...]"""
import os,sys,json,csv,glob,re,time,datetime as D
r=os.path.join(os.path.dirname(os.path.abspath(sys.argv[0])),'virage','runs')
for lab in sys.argv[1:] or sorted(os.listdir(r)):
    for d in sorted(glob.glob(os.path.join(r,lab,'*',''))):
        try: j=json.load(open(d+'run.json',encoding='utf-8'))
        except OSError: print(lab,'sin resultado'); continue
        ev=j.get('scenario',{}).get('events',[]); hz=1e7
        P=[int(x['qpc_ticks']) for x in csv.DictReader(open(d+'presents.csv'))]
        out=[]; st=None; W=[]
        for e in ev:
            if e['event']=='phase' and e['name']=='flight': st=e['qpc_ticks']
            if e['event']=='finish' and e['name']=='flyover' and st:
                t=[p for p in P if st<=p<=e['qpc_ticks']]; f=sorted((b-a)/hz*1000 for a,b in zip(t,t[1:])); W.append((st,e['qpc_ticks'])); st=None
                w=f[-max(1,len(f)//100):]; out.append((1000*len(f)/sum(f),1000/(sum(w)/len(w)),sum(x>66 for x in f)))
        log=re.sub(r'\x1b?\[[0-9;]*m','',open(d+'victory.log',encoding='utf-8',errors='replace').read())
        v=[int(x) for x in re.findall(r'\blocal_mb=Some\((\d+)\)',log)]
        # FPS reales del juego (sin contar las imagenes generadas), segun el registro
        import ctypes; q=ctypes.c_longlong(); ctypes.windll.kernel32.QueryPerformanceCounter(ctypes.byref(q)); off=time.time()-q.value/hz; L=[(D.datetime.strptime(t[:26],'%Y-%m-%dT%H:%M:%S.%f').replace(tzinfo=D.timezone.utc).timestamp(),float(f)) for t,f in re.findall(r'(?m)^(\S+)Z +INFO larp_gpu::host: +([\d.]+) fps',log)]
        R=[[f for t,f in L if a/hz+off+5<=t<=b/hz+off] for a,b in W]; reales=' / '.join('%.1f'%(len(x)/sum(1/y for y in x)) if x else '?' for x in R)
        m=re.search(r'DLSS: feature made.*?preset="(\w+)"',log)
        print(f'{lab:16}',j.get('status'),' | '.join('%5.1f fps  1%%low %4.1f  tirones %3d'%o for o in out),'| reales',reales,'| VRAM max',max(v,default=0),'| DLSS',m and m[1],'| int8' if re.search(r'(?i)dlss.?int8.*(loaded|active|ready)',log) else '')
