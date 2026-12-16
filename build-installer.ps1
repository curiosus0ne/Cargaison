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
$releaseExe = Join-Path $root "target\release\cargaison.exe"

if (-not (Test-Path $setupPath)) {
    throw "Installeur NSIS introuvable : $setupPath"
}
if (-not (Test-Path $sigPath)) {
    throw "Signature updater introuvable : $sigPath"
}
if (-not (Test-Path $releaseExe)) {
    throw "Executable release introuvable : $releaseExe"
}

$destExe = Join-Path $outDir $setupName
$destSig = "$destExe.sig"
Copy-Item $setupPath $destExe -Force
Copy-Item $sigPath $destSig -Force

$utf8NoBom = New-Object System.Text.UTF8Encoding $false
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
[System.IO.File]::WriteAllText($latestPath, $manifestJson, $utf8NoBom)

# Build autonomous portable ZIP archive
$portableZipName = "Cargaison_${version}_x64-portable.zip"
$portableZipPath = Join-Path $outDir $portableZipName
$stageDir = Join-Path $outDir "_portable_stage"
if (Test-Path $stageDir) {
    Remove-Item $stageDir -Recurse -Force
}
New-Item -ItemType Directory -Path $stageDir -Force | Out-Null
Copy-Item $releaseExe (Join-Path $stageDir "cargaison.exe") -Force
[System.IO.File]::WriteAllText(
    (Join-Path $stageDir "portable.txt"),
    "Cargaison portable mode enabled: stores config, keys, friends and history in ./data and downloads in ./downloads.`r`n",
    $utf8NoBom
)
$portableReadme = @"
Cargaison v${version} — Version Portable / Portable Edition (Windows x64)
=======================================================================

[FR]
- Lancez directement cargaison.exe sans installation.
- La presence de portable.txt active le mode portable : vos cles, amis,
  parametres et historique sont stockes localement dans .\data\ et les
  fichiers recus par defaut dans .\downloads\.
- Prerequis Windows : Microsoft Edge WebView2 Runtime (preinstalle sur
  Windows 11 et la majorite des Windows 10 ; sinon telechargez-le ou
  utilisez l'installeur Cargaison_${version}_x64-setup.exe qui l'installe
  automatiquement).

[EN]
- Run cargaison.exe directly with no installation required.
- Because portable.txt is present, your keys, friends, settings and history
  are stored locally in .\data\ and default downloads go to .\downloads\.
- Windows requirement: Microsoft Edge WebView2 Runtime (built into Windows 11
  and most Windows 10 PCs; otherwise use Cargaison_${version}_x64-setup.exe
  which installs it automatically).
"@
[System.IO.File]::WriteAllText((Join-Path $stageDir "README-PORTABLE.txt"), $portableReadme, $utf8NoBom)

if (Test-Path $portableZipPath) {
    Remove-Item $portableZipPath -Force
}
Compress-Archive -Path "$stageDir\*" -DestinationPath $portableZipPath -CompressionLevel Optimal
Remove-Item $stageDir -Recurse -Force

$setupHash = (Get-FileHash $destExe -Algorithm SHA256).Hash
$portableHash = (Get-FileHash $portableZipPath -Algorithm SHA256).Hash
Write-Host ""
Write-Host "Version        : v$version"
Write-Host "Installeur     : $destExe"
Write-Host "Taille         : $([math]::Round((Get-Item $destExe).Length / 1MB, 2)) Mo ($((Get-Item $destExe).Length) octets)"
Write-Host "SHA-256        : $setupHash"
Write-Host "Signature      : $destSig"
Write-Host "Manifeste      : $latestPath"
Write-Host "Portable ZIP   : $portableZipPath"
Write-Host "Taille ZIP     : $([math]::Round((Get-Item $portableZipPath).Length / 1MB, 2)) Mo ($((Get-Item $portableZipPath).Length) octets)"
Write-Host "SHA-256 ZIP    : $portableHash"
