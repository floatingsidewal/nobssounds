# Builds dist\nbs.exe (one self-contained file). Run from the repo root: pwsh ./build.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH" }
cargo build --release --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\nbs.exe dist\nbs.exe -Force
$mb = (Get-Item dist\nbs.exe).Length / 1MB
Write-Host ("dist\nbs.exe ({0:N1} MB)" -f $mb)
