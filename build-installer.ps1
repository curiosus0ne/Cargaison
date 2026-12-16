param(
    [string]$Notes = "Mise a jour de Cargaison"
)

$ErrorActionPreference = "Stop"

$env:PATH = "$env:USERPROFILE\.cargo\bin;C:\Program Files (x86)\NSIS;$env:PATH"
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

if (-not $env:TAURI_SIGNING_PRIVATE_KEY) {
    $defaultKey = Join-Path $env:USERPROFILE ".tauri\cargaison.key"
    if (-not (Test-Path $defaultKey)) {
        throw "Cle privee de signature introuvable : $defaultKey. Genere-la avec: .\node_modules\.bin\tauri.cmd signer generate -w `"$defaultKey`" --ci"
    }
    $env:TAURI_SIGNING_PRIVATE_KEY = (Get-Content $defaultKey -Raw).Trim()
}

if (-not (Test-Path "$root\node_modules\.bin\tauri.cmd")) {
    & npm.cmd install
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$tauriConf = Get-Content "$root\src-tauri\tauri.conf.json" -Raw | ConvertFrom-Json
$version = $tauriConf.version
if (-not $version) {
    throw "Version introuvable dans src-tauri/tauri.conf.json"
}

& "$root\node_modules\.bin\tauri.cmd" build --bundles nsis
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

$outDir = Join-Path $root "installer"
New-Item -ItemType Directory -Path $outDir -Force | Out-Null

$setupName = "Cargaison_${version}_x64-setup.exe"
$nsisDir = Join-Path $root "target\release\bundle\nsis"
$setupPath = Join-Path $nsisDir $setupName
$sigPath = "$setupPath.sig"

if (-not (Test-Path $setupPath)) {
    throw "Installeur NSIS introuvable : $setupPath"
}
if (-not (Test-Path $sigPath)) {
    throw "Signature updater introuvable : $sigPath"
}

$destExe = Join-Path $outDir $setupName
$destSig = "$destExe.sig"
Copy-Item $setupPath $destExe -Force
Copy-Item $sigPath $destSig -Force

$signature = (Get-Content $destSig -Raw).Trim()
$pubDate = [DateTime]::UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ")
$downloadUrl = "https://github.com/curiosus0ne/Cargaison/releases/download/v${version}/${setupName}"

$manifest = [ordered]@{
    version   = $version
    notes     = $Notes
    pub_date  = $pubDate
    platforms = [ordered]@{
        "windows-x86_64" = [ordered]@{
            signature = $signature
            url       = $downloadUrl
        }
    }
}

$manifestJson = $manifest | ConvertTo-Json -Depth 4
$latestPath = Join-Path $outDir "latest.json"
[System.IO.File]::WriteAllText($latestPath, $manifestJson, (New-Object System.Text.UTF8Encoding $false))

$hash = (Get-FileHash $destExe -Algorithm SHA256).Hash
Write-Host ""
Write-Host "Version        : v$version"
Write-Host "Installeur     : $destExe"
Write-Host "Signature      : $destSig"
Write-Host "Manifeste      : $latestPath"
Write-Host "Taille         : $([math]::Round((Get-Item $destExe).Length / 1MB, 2)) Mo ($((Get-Item $destExe).Length) octets)"
Write-Host "SHA-256        : $hash"
