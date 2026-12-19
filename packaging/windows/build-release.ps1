# Builds the Windows release binary without embedding local build paths.
# Usage:
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build-release.ps1
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$remaps = @(
    "--remap-path-prefix=$env:USERPROFILE=home"
    "--remap-path-prefix=$cargoHome=cargo"
    "--remap-path-prefix=$root=fastifypp"
)
$env:RUSTFLAGS = (($env:RUSTFLAGS, ($remaps -join ' ')) | Where-Object { $_ }) -join ' '
Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }
    $exe = Join-Path $root 'target\release\fastifypp.exe'
    $text = [System.Text.Encoding]::GetEncoding(28591).GetString([System.IO.File]::ReadAllBytes($exe))
    if ($text.Contains($env:USERPROFILE)) {
        throw "The release binary still contains the local profile path: $env:USERPROFILE"
    }
    Write-Host "Release binary: $exe"
    Write-Host 'Local build paths are remapped.'
} finally {
    Pop-Location
}
