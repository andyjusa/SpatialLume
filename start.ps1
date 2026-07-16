$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$native = Join-Path $root "native\target\release\signalrgb-for-me.exe"
$nodeBin = Join-Path $env:USERPROFILE ".cache\codex-runtimes\codex-primary-runtime\dependencies\node\bin"
$pnpm = Join-Path $env:USERPROFILE ".cache\codex-runtimes\codex-primary-runtime\dependencies\bin\pnpm.cmd"

if (-not (Test-Path -LiteralPath $pnpm)) {
    $pnpm = (Get-Command pnpm -ErrorAction Stop).Source
}

if (-not (Test-Path -LiteralPath $native)) {
    $cargo = (Get-Command cargo -ErrorAction Stop).Source
    & $cargo build --release --manifest-path (Join-Path $root "native\Cargo.toml")
    if ($LASTEXITCODE -ne 0) {
        throw "Rust backend build failed"
    }
}

$env:PATH = "$nodeBin;$env:PATH"

if (-not (Get-NetTCPConnection -LocalPort 8765 -State Listen -ErrorAction SilentlyContinue)) {
    Start-Process -FilePath $native `
        -ArgumentList @("serve", "--live", "--host", "0.0.0.0", "--port", "8765", "--fps", "20") `
        -WorkingDirectory $root `
        -WindowStyle Hidden
}

if (-not (Get-NetTCPConnection -LocalPort 3000 -State Listen -ErrorAction SilentlyContinue)) {
    Start-Process -FilePath $pnpm `
        -ArgumentList @("start") `
        -WorkingDirectory $root `
        -WindowStyle Hidden
}
