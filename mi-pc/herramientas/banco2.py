"""Banco de pruebas: python -I banco.py ETIQUETA PORT [CLAVE=VALOR ...]   (PORT: vodka | vodka-6gb | vodka-6gb-dev; RESERVA=MB cambia --stream-budget). No usa partidas guardadas."""
import os,sys,subprocess,time,shutil
la=os.environ['LOCALAPPDATA']; v=os.path.join(os.path.dirname(os.path.abspath(sys.argv[0])),'virage')
app=os.path.join(v,'app','virage-v0.7.3-win-x64')
label,port,extra=sys.argv[1],sys.argv[2],[x for x in sys.argv[3:] if x not in('--probar','--captura')]
if not {'--probar','--captura'}&set(sys.argv) and any(l.lower().startswith('vodka') for l in subprocess.run(['tasklist'],capture_output=True,text=True,errors='replace').stdout.splitlines()): sys.exit('Hay un juego abierto')
root=os.path.join(la,port); exe=os.path.join(root,next((x[4:] for x in extra if x.startswith('EXE=')),port+'.exe')); reserva=next((x[8:] for x in extra if x.startswith('RESERVA=')),'3400'); extra=[x for x in extra if not x.startswith(('EXE=','RESERVA='))]
env={k:x for k,x in os.environ.items() if not k.upper().startswith(('LARP_','VICTORY_'))}
env.update(LARP_D3D12_BG_MODE='no-work',LARP_RESOLUTION='1920x1080',LARP_DSTORAGE_CACHE_GB='256',LARP_LAZY_PIPELINES='0',
  LARP_DLSS_PATH=root+r'\dlss',LARP_STREAMLINE_DIR=root+r'\streamline',LARP_FSR_PATH=root+r'\fsr',LARP_XESS_PATH=root+r'\xess',
  LARP_MODS_DIR=os.path.join(v,'mods'),LARP_MODS_DIR_ONLY='1',LARP_FRAME_GENERATION='off',LARP_XESS_FG='0',LARP_FRAME_RATE='1000',LARP_FRAME_PACING='off')
ajustes={}
for x in extra:
    k,_,val=x.partition('=')
    if k.startswith(('LARP_','LLVM_')): env[k]=val
    else: ajustes[k]=val
# Carpeta de ajustes de la prueba: solo configuracion, nunca partidas (SARC*).
import glob,re
src=os.path.join(la,r'vodka\data\7952987A'); ts=os.path.join(v,'ajustes',label,'7952987A'); shutil.rmtree(os.path.join(v,'ajustes',label),ignore_errors=True); os.makedirs(ts)
txt=open(os.path.join(src,'settings.ini'),encoding='utf-8',newline='').read()
for k,val in ajustes.items():
    txt,n=re.subn(r'(?m)^'+re.escape(k)+r' *=[^\r\n]*',k+' = '+val,txt)
    if n!=1: sys.exit('Ajuste desconocido: '+k)
open(os.path.join(ts,'settings.ini'),'w',encoding='utf-8',newline='').write(txt)
shutil.copytree(os.path.join(src,'storage','settings'),os.path.join(ts,'storage','settings'))
for q in glob.glob(os.path.join(src,'saves','*','*','SettingsProfileSettings*')): shutil.copytree(q,os.path.join(ts,os.path.relpath(q,src)))
if '--probar' in sys.argv: sys.exit(0)

# Captura de la ventana del juego (solo si esta en primer plano) durante la preparacion de cada tramo, antes de medir.
import ctypes as C,struct,zlib,threading
from ctypes import wintypes as WT
def captura(dest,exe):
    u,g,k=C.WinDLL('user32'),C.WinDLL('gdi32'),C.WinDLL('kernel32')
    for f in (u.GetForegroundWindow,u.GetDC,g.CreateCompatibleDC,g.CreateCompatibleBitmap,g.SelectObject,k.OpenProcess): f.restype=C.c_void_p
    try: u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
    except Exception: pass
    # Busca la ventana del juego por su proceso; vale aunque no este delante y nunca captura otra cosa.
    def nombre(h):
        pid=WT.DWORD(); u.GetWindowThreadProcessId(C.c_void_p(h),C.byref(pid)); p=C.c_void_p(k.OpenProcess(0x1000,False,pid.value)); b=C.create_unicode_buffer(600); n=WT.DWORD(600)
        k.QueryFullProcessImageNameW(p,0,b,C.byref(n)); k.CloseHandle(p); return os.path.basename(b.value).lower()
    W=[]
    @C.WINFUNCTYPE(C.c_bool,C.c_void_p,C.c_void_p)
    def ve(h,_):
        if u.IsWindowVisible(C.c_void_p(h)) and nombre(h)==os.path.basename(exe).lower():
            r=WT.RECT(); u.GetClientRect(C.c_void_p(h),C.byref(r)); W.append((r.right*r.bottom,h))
        return True
    u.EnumWindows(ve,None)
    if not W or max(W)[0]<100000: return 'sin ventana del juego'
    h=C.c_void_p(max(W)[1])
    r=WT.RECT(); u.GetClientRect(h,C.byref(r)); o=WT.POINT(0,0); u.ClientToScreen(h,C.byref(o)); w,a=r.right,r.bottom
    s=C.c_void_p(u.GetDC(None)); m=C.c_void_p(g.CreateCompatibleDC(s)); bm=C.c_void_p(g.CreateCompatibleBitmap(s,w,a)); g.SelectObject(m,bm)
    u.PrintWindow(h,m,3)
    hd=C.create_string_buffer(struct.pack('<IiiHHIIiiII',40,w,-a,1,32,0,0,0,0,0,0)); d=C.create_string_buffer(w*a*4); g.GetDIBits(m,bm,0,a,d,hd,0)
    g.DeleteObject(bm); g.DeleteDC(m); u.ReleaseDC(None,s)
    x=d.raw; rgb=bytearray(w*a*3); rgb[0::3]=x[2::4]; rgb[1::3]=x[1::4]; rgb[2::3]=x[0::4]
    raw=b''.join(b'\0'+rgb[y*w*3:(y+1)*w*3] for y in range(a)); ch=lambda t,c: struct.pack('>I',len(c))+t+c+struct.pack('>I',zlib.crc32(t+c))
    open(dest,'wb').write(b'\x89PNG\r\n\x1a\n'+ch(b'IHDR',struct.pack('>IIBBBBB',w,a,8,2,0,0,0))+ch(b'IDAT',zlib.compress(raw,1))+ch(b'IEND',b'')); return '%dx%d'%(w,a)
def vigilar(logf,pos,label,exe,fin):
    n=0; os.makedirs(os.path.join(v,'capturas'),exist_ok=True)
    while not fin.wait(1):
        t=open(logf,encoding='utf-8',errors='replace'); t.seek(pos); c=t.read().count('phase warmup'); t.close()
        if c>n:
            n=c
            if fin.wait(9): return
            try: print('captura',n,captura(os.path.join(v,'capturas','%s-%d.png'%(label,n)),exe),flush=True)
            except Exception as e: print('captura fallida',e,flush=True)
if '--captura' in sys.argv: print(captura(os.path.join(v,'capturas',label+'.png'),exe)); sys.exit(0)
runs=os.path.join(v,'runs',label); os.makedirs(runs,exist_ok=True)
cmd=[os.path.join(app,'virage.exe'),'--track','rtx2060','--executable',exe,'--game',os.environ['VODKA_JUEGO'],
 '--title-settings',ts,'--runs',runs,'--cache',os.path.join(root,'cache'),'--mods-dir',os.path.join(v,'mods'),
 '--env-prefix','LARP_','--startup-timeout','2400','--idle-timeout','600','--arg=--console','--arg=series-s','--arg=--stream-budget','--arg='+reserva]
logf=os.path.join(v,'logs',label+'.txt'); fin=threading.Event(); threading.Thread(target=vigilar,args=(logf,os.path.getsize(logf) if os.path.exists(logf) else 0,label,exe,fin),daemon=True).start()
t=time.time(); r=subprocess.run(cmd,cwd=app,env=env,stdout=open(os.path.join(v,'logs',label+'.txt'),'a',encoding='utf-8'),stderr=subprocess.STDOUT)
fin.set(); print(label,'exit',r.returncode,'%.0f s'%(time.time()-t))
