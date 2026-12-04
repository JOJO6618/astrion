# Run both the original installer regressions and the missing-disk recovery cases.
param([string]$Installer = (Join-Path $PSScriptRoot '..\..\scripts\setup-wsl-sandbox.ps1'))
$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot '..\2026-12-04_WSL沙箱安装\run_regressions.ps1') `
    -Installer $Installer -ExtraCases (Join-Path $PSScriptRoot 'missing_disk_cases.ps1')
