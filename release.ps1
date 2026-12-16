param(
    [Parameter(Mandatory = $true)]
    [ValidatePattern("^\d+\.\d+\.\d+$")]
    [string]$Version,

    [string]$Notes = "Nouvelle version de Cargaison avec ameliorations et correctifs."
)

$ErrorActionPreference = "Stop"

$env:PATH = "$env:USERPROFILE\.cargo\bin;C:\Program Files (x86)\NSIS;$env:PATH"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

$utf8NoBom = New-Object System.Text.UTF8Encoding $false

Write-Host "==> Synchronisation de la version $Version dans tous les manifestes..."
# 1. package.json
$pkgPath = Join-Path $root "package.json"
$pkgRaw = Get-Content $pkgPath -Raw
$pkgRaw = [regex]::Replace($pkgRaw, '"version"\s*:\s*"[^"]+"', "`"version`": `"$Version`"", 1)
[System.IO.File]::WriteAllText($pkgPath, $pkgRaw, $utf8NoBom)

# 2. src-tauri/tauri.conf.json
$tauriConfPath = Join-Path $root "src-tauri\tauri.conf.json"
$tauriRaw = Get-Content $tauriConfPath -Raw
$tauriRaw = [regex]::Replace($tauriRaw, '"version"\s*:\s*"[^"]+"', "`"version`": `"$Version`"", 1)
[System.IO.File]::WriteAllText($tauriConfPath, $tauriRaw, $utf8NoBom)

# 3. src-tauri/Cargo.toml
$tauriCargoPath = Join-Path $root "src-tauri\Cargo.toml"
$tauriCargoRaw = Get-Content $tauriCargoPath -Raw
$tauriCargoRaw = [regex]::Replace($tauriCargoRaw, '(?m)^version\s*=\s*"[^"]+"', "version = `"$Version`"", 1)
[System.IO.File]::WriteAllText($tauriCargoPath, $tauriCargoRaw, $utf8NoBom)

# 4. crates/cargaison-core/Cargo.toml
$coreCargoPath = Join-Path $root "crates\cargaison-core\Cargo.toml"
$coreCargoRaw = Get-Content $coreCargoPath -Raw
$coreCargoRaw = [regex]::Replace($coreCargoRaw, '(?m)^version\s*=\s*"[^"]+"', "version = `"$Version`"", 1)
[System.IO.File]::WriteAllText($coreCargoPath, $coreCargoRaw, $utf8NoBom)

Write-Host "==> Verification TypeScript et tests Rust..."
& npm.cmd exec tsc -- --noEmit
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

cargo test --workspace
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> Compilation release et signature NSIS..."
& "$root\build-installer.ps1" -Notes $Notes
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$exePath = Join-Path $root "installer\Cargaison_${Version}_x64-setup.exe"
$sigPath = "$exePath.sig"
$latestPath = Join-Path $root "installer\latest.json"
$portableZip = Join-Path $root "installer\Cargaison_${Version}_x64-portable.zip"

Write-Host "==> Commit, tag v$Version et push vers GitHub..."
git add package.json package-lock.json Cargo.lock src-tauri/tauri.conf.json src-tauri/Cargo.toml crates/cargaison-core/Cargo.toml
git commit -m "chore(release): bump version to v$Version"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

git tag -a "v$Version" -m "Cargaison v$Version"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

git push origin main --tags
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> Publication de la GitHub Release v$Version..."
gh release create "v$Version" $exePath $sigPath $portableZip $latestPath --title "Cargaison v$Version" --notes $Notes
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host ""
Write-Host "Release v$Version publiee avec succes !"
