$ErrorActionPreference = "Stop"

$env:PATH = "$env:USERPROFILE\.cargo\bin;C:\Program Files (x86)\NSIS;$env:PATH"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

if (-not (Test-Path "$root\node_modules\.bin\tauri.cmd")) {
    & npm.cmd install
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

& "$root\node_modules\.bin\tauri.cmd" build --bundles nsis
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$outDir = Join-Path $root "installer"
New-Item -ItemType Directory -Path $outDir -Force | Out-Null

$setup = Get-ChildItem "$root\target\release\bundle\nsis\Cargaison_*_x64-setup.exe" |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1

if (-not $setup) {
    throw "Installeur NSIS introuvable dans target\release\bundle\nsis"
}

$dest = Join-Path $outDir $setup.Name
Copy-Item $setup.FullName $dest -Force

$hash = (Get-FileHash $dest -Algorithm SHA256).Hash
Write-Host ""
Write-Host "Installeur pret : $dest"
Write-Host "Taille : $([math]::Round($setup.Length / 1MB, 2)) Mo ($($setup.Length) octets)"
Write-Host "SHA-256 : $hash"
