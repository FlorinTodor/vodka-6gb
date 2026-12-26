# Añade a Americas Launcher la entrada "Vodka 6GB DEV" con las mismas opciones que "Vodka 6GB".
# No toca la entrada estable ni las partidas. Uso: pwsh -File anadir-desarrollo.ps1 [-Esperar]
param(
    [string]$Carpeta = (Join-Path $env:LOCALAPPDATA 'AmericasLauncher'),
    [string]$Exe = (Join-Path $env:LOCALAPPDATA 'vodka-6gb-dev\vodka-6gb-dev.exe'),
    [string]$Nombre = 'Vodka 6GB DEV', [string]$Estable = 'Vodka 6GB',
    [string]$Url = 'https://github.com/FlorinTodor/vodka-6gb',
    [switch]$Esperar, [switch]$SinComprobarProcesos
)
$ErrorActionPreference = 'Stop'
$config = Join-Path $Carpeta 'config.json'; $opciones = Join-Path $Carpeta 'launch-options.json'
foreach ($f in $config, $opciones, $Exe) { if (-not (Test-Path -LiteralPath $f)) { throw "No existe: $f" } }
function Test-Abierto { [bool](Get-Process -Name 'AmericasLauncher', 'vodka*' -ErrorAction SilentlyContinue) }
if (-not $SinComprobarProcesos) {
    if ($Esperar) { $c = 0; while ($c -lt 3) { Start-Sleep -Seconds 2; if (Test-Abierto) { $c = 0 } else { $c++ } } }
    elseif (Test-Abierto) { throw 'Cierra antes el juego y el launcher.' }
}
$d = [IO.File]::ReadAllText($config) | ConvertFrom-Json -DateKind String
$o = [IO.File]::ReadAllText($opciones) | ConvertFrom-Json -DateKind String
$base = @($d.CustomRunnerNames.PSObject.Properties | Where-Object Value -eq $Estable)
if ($base.Count -ne 1) { throw "No encuentro la entrada '$Estable'." }
$ya = @($d.CustomRunnerNames.PSObject.Properties | Where-Object Value -eq $Nombre)
$id = if ($ya) { $ya[0].Name } else { 'custom', 'custom2', 'custom3' | Where-Object { $_ -notin $d.AddedCustomRunners -and -not $d.LinkedRunners.$_ } | Select-Object -First 1 }
if (-not $id) { throw 'No queda ningun hueco libre en el launcher.' }
$clave = @{ custom = 'CustomRunnerGitUrl'; custom2 = 'CustomRunner2GitUrl'; custom3 = 'CustomRunner3GitUrl' }[$id]
$d.CustomRunnerNames | Add-Member $id $Nombre -Force
$d.LinkedRunners | Add-Member $id $Exe -Force
if ($id -notin $d.AddedCustomRunners) { $d.AddedCustomRunners = @($d.AddedCustomRunners) + $id }
$d.$clave = $Url
$dir = Split-Path $Exe
if ($dir -notin $d.SaveBackupFolders) { $d.SaveBackupFolders = @($d.SaveBackupFolders) + $dir }
if (-not $ya) { $o.runners | Add-Member $id ($o.runners.($base[0].Name) | ConvertTo-Json -Depth 10 | ConvertFrom-Json) -Force }
$sello = Get-Date -Format 'yyyyMMdd-HHmmss'; $utf8 = [Text.UTF8Encoding]::new($false)
foreach ($f in $config, $opciones) { Copy-Item -LiteralPath $f "$f.antes-dev-$sello" }
try {
    [IO.File]::WriteAllText($config, (ConvertTo-Json $d -Depth 20), $utf8)
    [IO.File]::WriteAllText($opciones, (ConvertTo-Json $o -Depth 20), $utf8)
    if (([IO.File]::ReadAllText($config) | ConvertFrom-Json).LinkedRunners.$id -ne $Exe) { throw 'No se ha guardado bien.' }
} catch { foreach ($f in $config, $opciones) { Copy-Item -LiteralPath "$f.antes-dev-$sello" $f -Force }; throw }
"Hecho: '$Nombre' en el hueco $id"
