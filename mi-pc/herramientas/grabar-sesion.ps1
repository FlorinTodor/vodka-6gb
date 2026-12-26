# Guarda el registro del juego y los datos de la tarjeta mientras juegas. Solo lee; termina al cerrar el juego.
param([int]$EsperaHoras = 6)
$nombres = 'vodka', 'vodka-6gb', 'vodka-6gb-dev', 'vodka-continued'
$log = Join-Path $env:LOCALAPPDATA 'AmericasLauncher\logs\game.log'
$fin = (Get-Date).AddHours($EsperaHoras)
while (-not ($p = Get-Process -Name $nombres -ErrorAction SilentlyContinue | Select-Object -First 1)) {
    if ((Get-Date) -gt $fin) { 'No se ha abierto ningun juego.'; exit 1 }
    Start-Sleep 5
}
$base = Join-Path $PSScriptRoot ("registros\{0:yyyyMMdd-HHmmss}_{1}" -f $p.StartTime, $p.ProcessName)
"Grabando $($p.ProcessName) (proceso $($p.Id)) en $base"
$gpu = Start-Process nvidia-smi -PassThru -WindowStyle Hidden -ArgumentList '--query-gpu=timestamp,utilization.gpu,memory.used,temperature.gpu,clocks.gr,power.draw', '--format=csv,nounits', '-l', '5', '-f', "`"$base.gpu.csv`""
$pos = 0L
function Copy-NewLog {
    try {
        $i = [IO.File]::Open($log, 'Open', 'Read', 'ReadWrite,Delete')
        try {
            if ($i.Length -lt $script:pos) { return }   # otro inicio lo ha vaciado: conservar lo guardado
            [void]$i.Seek($script:pos, 'Begin')
            $o = [IO.File]::Open("$base.log", 'Append', 'Write', 'Read')
            try { $i.CopyTo($o); $script:pos = $i.Position } finally { $o.Dispose() }
        } finally { $i.Dispose() }
    } catch [IO.IOException] { }
}
try { while (-not $p.WaitForExit(5000)) { Copy-NewLog }; Start-Sleep 1; Copy-NewLog }
finally { if (-not $gpu.HasExited) { $gpu.Kill() } }
"SESION TERMINADA: $base"
