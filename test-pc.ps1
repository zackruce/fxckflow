$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $root

Write-Host "=== 1. Running FxckFlow Rust workspace unit tests ===" -ForegroundColor Cyan
cargo test --workspace

Write-Host "`n=== 2. Running FxckFlow WebSocket Streaming ASR PC demo ===" -ForegroundColor Cyan
cargo run -p fxckflow-cli -- test-streaming

Write-Host "`n=== 3. Running FxckFlow Policy & Text Splice check ===" -ForegroundColor Cyan
cargo run -p fxckflow-cli -- test-policy

Write-Host "`nAll PC tests passed!" -ForegroundColor Green
