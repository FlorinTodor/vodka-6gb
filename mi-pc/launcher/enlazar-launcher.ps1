# Enlaza la entrada "Vodka 6GB" de Americas Launcher con su repositorio de GitHub.
# No toca el juego, la partida ni los ajustes: solo la ficha del launcher.
# Uso: pwsh -File enlazar-launcher.ps1 -Launcher "carpeta de AmericasLauncher.exe" [-Esperar]
# Hay que repetirlo si se cambia de carpeta o de version del launcher.
param(
    [Parameter(Mandatory)][string]$Launcher,
    [string]$Config = (Join-Path $env:LOCALAPPDATA 'AmericasLauncher\config.json'),
    [string]$Nombre = 'Vodka 6GB',
    [string]$Url = 'https://github.com/FlorinTodor/vodka-6gb',
    [string]$Cpu = 'x86-64-v3',
    [string]$Notas = 'Vodka 0.9.2 a medida para RTX 2060 de 6 GB. Cambios y pruebas en la carpeta mi-pc de GitHub.',
    [switch]$Esperar,
    [switch]$SinComprobarProcesos
)
$ErrorActionPreference = 'Stop'
$fichas = Join-Path $Launcher 'Data\runners.json'
foreach ($f in $Config, $fichas) { if (-not (Test-Path -LiteralPath $f)) { throw "No existe: $f" } }

function Test-Abierto { [bool](Get-Process -Name 'AmericasLauncher', 'vodka*' -ErrorAction SilentlyContinue) }
if (-not $SinComprobarProcesos) {
    if ($Esperar) {
        # Al cerrarse, el launcher guarda su configuracion: se espera a que lleve unos segundos cerrado.
        $cerrado = 0
        while ($cerrado -lt 3) { Start-Sleep -Seconds 2; if (Test-Abierto) { $cerrado = 0 } else { $cerrado++ } }
    }
    elseif (Test-Abierto) { throw 'Cierra antes el juego y el launcher.' }
}

$texto = [IO.File]::ReadAllText($Config)
$datos = $texto | ConvertFrom-Json
$hueco = @($datos.CustomRunnerNames.PSObject.Properties | Where-Object Value -eq $Nombre)
if ($hueco.Count -ne 1) { throw "No encuentro una unica entrada llamada '$Nombre'." }
$id = $hueco[0].Name
$clave = @{ custom = 'CustomRunnerGitUrl'; custom2 = 'CustomRunner2GitUrl'; custom3 = 'CustomRunner3GitUrl' }[$id]
if (-not $clave) { throw "Hueco desconocido: $id" }
if ($datos.$clave -and $datos.$clave -ne $Url) { throw "La entrada ya apunta a otro repositorio: $($datos.$clave)" }

$patron = [regex]('("' + $clave + '"\s*:\s*)"[^"]*"')
if ($patron.Matches($texto).Count -ne 1) { throw "No encuentro $clave en la configuracion." }
$nuevoTexto = $patron.Replace($texto, { param($m) $m.Groups[1].Value + '"' + $Url + '"' })

$lista = [IO.File]::ReadAllText($fichas) | ConvertFrom-Json -NoEnumerate
$ficha = @($lista | Where-Object id -eq $id)
if ($ficha.Count -ne 1) { throw "No encuentro la ficha $id en runners.json." }
$ficha[0].gitUrl = $Url
$ficha[0].buildCommands = @("set `"RUSTFLAGS=-C target-cpu=$Cpu`"", 'cargo build --release --locked -p larp')
$ficha[0].exe = 'target\release\vodka.exe'
$ficha[0].notes = $Notas
$nuevasFichas = ConvertTo-Json -InputObject $lista -Depth 20

$sello = Get-Date -Format 'yyyyMMdd-HHmmss'
$copias = @{ $Config = "$Config.antes-github-$sello"; $fichas = "$fichas.antes-github-$sello" }
foreach ($o in $copias.Keys) { Copy-Item -LiteralPath $o -Destination $copias[$o] }
try {
    $utf8 = [Text.UTF8Encoding]::new($false)
    [IO.File]::WriteAllText($Config, $nuevoTexto, $utf8)
    [IO.File]::WriteAllText($fichas, $nuevasFichas, $utf8)
    if (([IO.File]::ReadAllText($Config) | ConvertFrom-Json).$clave -ne $Url) { throw 'La configuracion no se ha guardado bien.' }
    if (([IO.File]::ReadAllText($fichas) | ConvertFrom-Json | Where-Object id -eq $id).gitUrl -ne $Url) { throw 'La ficha no se ha guardado bien.' }
}
catch {
    foreach ($o in $copias.Keys) { Copy-Item -LiteralPath $copias[$o] -Destination $o -Force }
    throw
}
"Hecho: '$Nombre' ($id) enlazado con $Url"
"Copias: $($copias.Values -join ' ; ')"
