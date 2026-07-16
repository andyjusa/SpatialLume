$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$app = Join-Path $root "src-tauri\target\release\SpatialLume.exe"

if (-not (Test-Path -LiteralPath $app)) {
    $cargo = (Get-Command cargo -ErrorAction Stop).Source
    & $cargo build --release --manifest-path (Join-Path $root "src-tauri\Cargo.toml")
    if ($LASTEXITCODE -ne 0) {
        throw "SpatialLume Tauri build failed"
    }
}

if (-not (Get-Process -Name "SpatialLume" -ErrorAction SilentlyContinue)) {
    Start-Process -FilePath $app `
        -ArgumentList @("--autostart") `
        -WorkingDirectory $root `
        -WindowStyle Hidden
}
