# Run earlier installer regressions plus DNS lifecycle recovery cases.
param([string]$Installer = (Join-Path $PSScriptRoot '..\..\scripts\setup-wsl-sandbox.ps1'))
$ErrorActionPreference = 'Stop'
& (Join-Path $PSScriptRoot '..\2026-12-04_WSL沙箱安装\run_regressions.ps1') `
    -Installer $Installer -ExtraCases (Join-Path $PSScriptRoot 'dns_cases.ps1')
