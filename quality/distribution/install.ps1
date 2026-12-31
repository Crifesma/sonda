[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string] $Pin,

    [Parameter(Mandatory = $true)]
    [string] $Destination,

    [string[]] $Pack = @("core")
)

$ErrorActionPreference = "Stop"
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) { throw "Se requiere Windows." }

function Stop-Install([string] $Message) {
    throw $Message
}

$packageDirectory = (Get-Item -LiteralPath $PSScriptRoot -Force).FullName
$scriptItem = Get-Item -LiteralPath $PSCommandPath -Force
if (($scriptItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0) {
    Stop-Install "El instalador no puede ser un enlace simbólico."
}

foreach ($name in $Pack) {
    if ($name -notin @("core", "csharp", "web", "react", "vue")) {
        Stop-Install "Paquete no permitido: $name"
    }
}
if ($Pack.Count -eq 0) {
    $Pack = @("core")
}

$architecture = switch ($env:PROCESSOR_ARCHITECTURE.ToUpperInvariant()) {
    "AMD64" { "x86_64"; break }
    "ARM64" { "aarch64"; break }
    default { Stop-Install "Arquitectura no compatible: $env:PROCESSOR_ARCHITECTURE" }
}
$target = "windows-$architecture"
if ($target -ne "windows-x86_64") {
    Stop-Install "No hay un motor firmado para $target."
}

$releasePath = Join-Path $packageDirectory "release.ini"
$releaseItem = Get-Item -LiteralPath $releasePath -Force -ErrorAction SilentlyContinue
if ($null -eq $releaseItem -or $releaseItem.PSIsContainer -or (($releaseItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
    Stop-Install "Falta release.ini válido."
}
$release = @{}
foreach ($line in Get-Content -LiteralPath $releasePath) {
    $parts = $line -split "=", 2
    if ($parts.Count -ne 2 -or $release.ContainsKey($parts[0])) {
        Stop-Install "Metadatos de release inválidos."
    }
    $release[$parts[0]] = $parts[1]
}
if ($release.schema -ne "1" -or $release.target -ne $target -or $release.cli_name -ne "quality.exe" -or $release.engine_name -ne "engine.exe") {
    Stop-Install "El paquete no corresponde a este sistema: se esperaba $target."
}

$pinItem = Get-Item -LiteralPath $Pin -Force -ErrorAction SilentlyContinue
if ($null -eq $pinItem -or $pinItem.PSIsContainer -or (($pinItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
    Stop-Install "El pin externo debe ser un archivo normal."
}
$pinPath = $pinItem.FullName
$pinPrefix = $packageDirectory.TrimEnd([IO.Path]::DirectorySeparatorChar) + [IO.Path]::DirectorySeparatorChar
if ($pinPath.StartsWith($pinPrefix, [StringComparison]::OrdinalIgnoreCase)) {
    Stop-Install "El pin debe estar fuera del paquete."
}

$entries = @{}
foreach ($line in Get-Content -LiteralPath $pinPath) {
    if ($line -notmatch '^([0-9a-f]{64})  ([A-Za-z0-9_.-]+)$' -or $entries.ContainsKey($Matches[2])) {
        Stop-Install "Formato de pin externo inválido."
    }
    $entries[$Matches[2]] = $Matches[1]
}
$requiredFiles = @("release.ini", "quality.exe", "engine.exe", "install.sh", "install.ps1")
if ($entries.Count -ne $requiredFiles.Count -or @($requiredFiles | Where-Object { !$entries.ContainsKey($_) }).Count -ne 0) {
    Stop-Install "El pin externo no enumera exactamente los archivos requeridos."
}
foreach ($name in $requiredFiles) {
    $filePath = Join-Path $packageDirectory $name
    $fileItem = Get-Item -LiteralPath $filePath -Force -ErrorAction SilentlyContinue
    if ($null -eq $fileItem -or $fileItem.PSIsContainer -or (($fileItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
        Stop-Install "Falta un archivo normal del paquete: $name"
    }
    $actual = (Get-FileHash -LiteralPath $filePath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actual -ne $entries[$name]) {
        Stop-Install "SHA-256 no coincide para $name."
    }
}

$destinationPath = [IO.Path]::GetFullPath($Destination)
$destinationParent = Split-Path -Parent $destinationPath
$parentItem = Get-Item -LiteralPath $destinationParent -Force -ErrorAction SilentlyContinue
if ($null -eq $parentItem -or !$parentItem.PSIsContainer -or (($parentItem.Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0)) {
    Stop-Install "El directorio padre debe existir y no ser un enlace simbólico."
}
if (Test-Path -LiteralPath $destinationPath) {
    Stop-Install "El destino ya existe; no se sobrescribe."
}

$quality = Join-Path $packageDirectory "quality.exe"
$engine = Join-Path $packageDirectory "engine.exe"
$qualityHome = Join-Path $destinationPath "data"
$oldQualityHome = $env:QUALITY_HOME
try {
    $env:QUALITY_HOME = $qualityHome
    $planLines = & $quality packs plan @Pack --from $engine 2>&1
    $planExitCode = $LASTEXITCODE
    $planOutput = ($planLines | ForEach-Object { $_.ToString() }) -join [Environment]::NewLine
    if ($planExitCode -ne 0) {
        Write-Output $planOutput
        Stop-Install "El CLI rechazó el plan firmado/offline."
    }
    Write-Output $planOutput
    if ($planOutput -notmatch '(?m)^Plan: ([0-9a-f]{64})$') {
        Stop-Install "El CLI no devolvió un digest de plan válido."
    }
    $planId = $Matches[1]
    Write-Host "El pin externo verificó el paquete; el CLI verificó el catálogo y el motor."
    $answer = Read-Host "¿Autorizas instalar en $destinationPath? [s/N]"
    if ($answer -notin @("s", "S", "si", "Si", "SI", "sí", "Sí", "SÍ")) {
        Write-Host "Instalación cancelada; no se creó el destino."
        return
    }

    # New-Item fails instead of replacing an existing directory.
    New-Item -ItemType Directory -Path $destinationPath -ErrorAction Stop | Out-Null
    $binDirectory = Join-Path $destinationPath "bin"
    New-Item -ItemType Directory -Path $binDirectory -ErrorAction Stop | Out-Null
    $installedQuality = Join-Path $binDirectory "quality.exe"
    [IO.File]::Copy($quality, $installedQuality, $false)
    if ((Get-FileHash -LiteralPath $installedQuality -Algorithm SHA256).Hash -ne $entries["quality.exe"]) {
        Stop-Install "El CLI copiado no coincide con el pin."
    }

    & $installedQuality packs install @Pack --from $engine --plan $planId --confirm
    if ($LASTEXITCODE -ne 0) {
        Stop-Install "La instalación falló después del consentimiento; revisa el destino parcial antes de reintentar."
    }
    Write-Host "Instalación local completada en $destinationPath"
}
finally {
    if ($null -eq $oldQualityHome) {
        Remove-Item Env:QUALITY_HOME -ErrorAction SilentlyContinue
    }
    else {
        $env:QUALITY_HOME = $oldQualityHome
    }
}
