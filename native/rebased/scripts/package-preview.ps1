param(
    [string]$Configuration = "debug"
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$binary = Join-Path $root "target\$Configuration\rebased-app.exe"
if (-not (Test-Path $binary)) {
    throw "Missing $binary. Run cargo build -p rebased-app first."
}

$stage = Join-Path $root "target\preview"
if (Test-Path $stage) {
    Remove-Item -Recurse -Force $stage
}
New-Item -ItemType Directory -Path $stage | Out-Null
Copy-Item $binary (Join-Path $stage "rebased-app.exe")
Copy-Item (Join-Path $root "README.md") (Join-Path $stage "README.md")

$notes = @"
Rebased preview ($Configuration)

This archive is an internal preview. It is not a release.
It is not signed and it has no update feed.
The original Rebased build remains the default release.

Run rebased-app.exe with a repository path, or set REBASED_REPO.
Settings live in %APPDATA%\Rebased\settings.txt unless REBASED_CONFIG is set.
"@
Set-Content -Path (Join-Path $stage "PREVIEW.txt") -Value $notes -Encoding ASCII

$zip = Join-Path $root "target\rebased-preview-$Configuration.zip"
if (Test-Path $zip) {
    Remove-Item -Force $zip
}
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip
$hash = (Get-FileHash -Path $zip -Algorithm SHA256).Hash
$size = (Get-Item $zip).Length
Write-Output "archive=$zip"
Write-Output "bytes=$size"
Write-Output "sha256=$hash"
