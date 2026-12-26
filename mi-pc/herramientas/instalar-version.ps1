<#
  Compila el codigo de una version propia de Vodka y la instala en su carpeta.
  Uso normal, tras cambiar el codigo:
    pwsh -File instalar-version.ps1
  Otra version (otra carpeta, con su propia partida):
    pwsh -File instalar-version.ps1 -Nombre vodka-prueba -Codigo "C:\ruta\al\codigo"
  Version de desarrollo (parte de la estable, con copia propia de la partida):
    pwsh -File instalar-version.ps1 -Nombre vodka-6gb-dev -Codigo ..\vodka-6gb-dev -Base "$env:LOCALAPPDATA\vodka-6gb" -ShadersDelCodigo
  No modifica la carpeta de la base: solo copia desde ella.
#>
param(
    [ValidatePattern('^[A-Za-z0-9._-]+$')][string]$Nombre = 'vodka-6gb',
    [string]$Codigo = (Join-Path $PSScriptRoot '..\vodka-6gb'),
    [string]$Base = (Join-Path $env:LOCALAPPDATA 'vodka'),
    [switch]$SinCompilar,
    [switch]$ShadersDelCodigo   # usa los sombreadores compilados con este codigo en vez de los de la base
)
$ErrorActionPreference = 'Stop'
if ($Nombre -in 'vodka', 'vodka-continued', 'vodka-rdna') { throw "'$Nombre' es una instalacion oficial. Elige otro nombre." }
$destino = Join-Path $env:LOCALAPPDATA $Nombre
$Codigo = (Resolve-Path -LiteralPath $Codigo).Path

if (-not $SinCompilar) {
    $antes = $env:RUSTFLAGS
    Push-Location -LiteralPath $Codigo
    try {
        $env:RUSTFLAGS = '-C target-cpu=znver2'   # Ryzen 5 3600X
        cargo build --release --locked -p larp
        if ($LASTEXITCODE -ne 0) { throw 'La compilacion ha fallado. No se ha instalado nada.' }
    } finally { Pop-Location; $env:RUSTFLAGS = $antes }
}
$exe = Join-Path $Codigo 'target\release\vodka.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "No existe $exe" }
if (Get-Process | Where-Object { $_.ProcessName -eq 'vodka' -or $_.ProcessName -eq 'vodka-continued' -or $_.ProcessName -like 'vodka-6gb*' -or $_.ProcessName -eq $Nombre }) {
    throw 'Cierra el juego antes de instalar.'
}

$nueva = -not (Test-Path -LiteralPath $destino)
New-Item -ItemType Directory -Force $destino | Out-Null
# Componentes: solo los que falten.
foreach ($d in 'D3D12','dlss','dlss-int8','dlss-nr-compat','fsr','mfg','streamline','xess','shader-replace','licenses') {
    $de = Join-Path $Base $d; $a = Join-Path $destino $d
    if ((Test-Path -LiteralPath $de) -and -not (Test-Path -LiteralPath $a)) { Copy-Item -LiteralPath $de -Destination $a -Recurse }
}
foreach ($f in 'SDL3.dll','sdl3-license.txt','LICENSE','bindings.ini') {
    $de = Join-Path $Base $f; $a = Join-Path $destino $f
    if ((Test-Path -LiteralPath $de) -and -not (Test-Path -LiteralPath $a)) { Copy-Item -LiteralPath $de -Destination $a }
}
if ($ShadersDelCodigo) {
    $de = Join-Path $Codigo 'target\shader-replace'; $a = Join-Path $destino 'shader-replace'
    if (-not (Test-Path -LiteralPath $de)) { throw "No existe $de" }
    if (Test-Path -LiteralPath $a) { Remove-Item -LiteralPath $a -Recurse -Force }
    Copy-Item -LiteralPath $de -Destination $a -Recurse
}
# Partida y ajustes: solo la primera vez. Despues nunca se tocan.
if (-not (Test-Path -LiteralPath (Join-Path $destino 'data'))) {
    Copy-Item -LiteralPath (Join-Path $Base 'data') -Destination (Join-Path $destino 'data') -Recurse
}
if (-not (Test-Path -LiteralPath (Join-Path $destino 'cache'))) {
    New-Item -ItemType Directory (Join-Path $destino 'cache') | Out-Null
    $ds = Join-Path $Base 'cache\dstorage'
    if (Test-Path -LiteralPath $ds) { Copy-Item -LiteralPath $ds -Destination (Join-Path $destino 'cache\dstorage') -Recurse }
}
$final = Join-Path $destino "$Nombre.exe"
if (Test-Path -LiteralPath $final) { Copy-Item -LiteralPath $final -Destination "$final.anterior" -Force }
Copy-Item -LiteralPath $exe -Destination $final -Force
"{0}: {1}" -f ($nueva ? 'Creada' : 'Actualizada'), $final
