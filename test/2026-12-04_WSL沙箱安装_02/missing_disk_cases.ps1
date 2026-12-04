# Dot-sourced into the original offline harness. All registry calls stay in this process.
function Get-ChildItem {
    [CmdletBinding()]
    param([string]$LiteralPath, [switch]$Force)
    $state = $global:WslSetupTestState
    if ($LiteralPath -like 'HKCU:*') {
        Assert-Equal $LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss' 'registry allowlist'
        $state.RegistryReads++
        if ($state.RegistryMode -eq 'denied') { throw [UnauthorizedAccessException]::new('registry-denied') }
        if ($state.RegistryMode -eq 'missing') { return }
        [pscustomobject]@{ PSPath = 'MockLxss:\sandbox' }
        if ($state.RegistryMode -eq 'duplicate') { [pscustomobject]@{ PSPath = 'MockLxss:\duplicate' } }
        return
    }
    Microsoft.PowerShell.Management\Get-ChildItem @PSBoundParameters
}

function Get-ItemProperty {
    [CmdletBinding()]
    param([string]$LiteralPath)
    $state = $global:WslSetupTestState
    if ($LiteralPath -notlike 'MockLxss:\*') { throw 'Unexpected registry property read' }
    $state.RegistryProperties++
    $base = $state.ActualInstallPath
    $guid = '{00000000-0000-0000-0000-000000000001}'
    $version = 2
    $vhd = 'ext4.vhdx'
    switch ($state.RegistryMode) {
        'mismatch' { $base += '-other' }
        'extended' { $base = '\\?\' + $base.ToUpperInvariant() + '\' }
        'unc' { $base = '\\server\share\sandbox' }
        'version1' { $version = 1 }
        'other-vhd' { $vhd = 'other.vhdx' }
        'default-vhd' { $vhd = $null }
        'no-guid' { $guid = $null }
        'changed-guid' { if ($state.RegistryProperties -gt 1) { $guid = '{00000000-0000-0000-0000-000000000002}' } }
        'changed-path' { if ($state.RegistryProperties -gt 1) { $base += '-other' } }
        'disk-appears' {
            if ($state.RegistryProperties -gt 1) {
                $null = New-Item -ItemType Directory -Force -Path $state.ActualInstallPath
                [IO.File]::WriteAllText((Join-Path $state.ActualInstallPath 'ext4.vhdx'), 'preserve-recovery-fixture')
            }
        }
    }
    [pscustomobject]@{ DistributionName = $state.Distro; BasePath = $base; PSChildName = $guid; Version = $version; VhdFileName = $vhd }
}

function Get-Item {
    [CmdletBinding()]
    param([Parameter(Position = 0)][string]$LiteralPath, [switch]$Force)
    $state = $global:WslSetupTestState
    if ($state.Recovery) {
        $target = $state.ActualInstallPath
        if ($LiteralPath -ieq $target -and $state.PathMode -eq 'denied') {
            throw [UnauthorizedAccessException]::new('path-denied')
        }
        $isMockLink = ($state.PathMode -eq 'reparse' -and $LiteralPath -ieq $target) -or
            ($state.PathMode -eq 'parent-reparse' -and $LiteralPath -ieq [IO.Path]::GetDirectoryName($target))
        if ($isMockLink) {
            return [pscustomobject]@{ PSIsContainer = $true; Attributes = [IO.FileAttributes]::ReparsePoint }
        }
    }
    Microsoft.PowerShell.Management\Get-Item @PSBoundParameters
}

function Invoke-WebRequest {
    param([string]$Uri, [string]$OutFile, [switch]$UseBasicParsing)
    $state = $global:WslSetupTestState
    $state.Downloads++
    Assert-Equal $state.Unregisters 0 'rootfs prepared before unregister'
    if ($state.RootfsMode -eq 'download-fails') { throw 'rootfs-download-failed' }
    if ($state.RootfsMode -eq 'download-corrupt') { [IO.File]::WriteAllBytes($OutFile, [byte[]]@(1, 2, 3)); return }
    if ($state.RootfsMode -eq 'download-success') { [IO.File]::WriteAllBytes($OutFile, $state.SavedRootfs); return }
    throw 'Unexpected network request in offline regression.'
}

function Initialize-RecoveryCase {
    param([string]$Runtime)
    $state = $global:WslSetupTestState
    if (-not $state.Recovery) { return }
    $state.ActualInstallPath = Join-Path $Runtime 'recover'
    $state.FixtureRoot = $state.ActualInstallPath
    if ($state.PathMode -eq 'root') { $state.ActualInstallPath = [IO.Path]::GetPathRoot($Runtime) }
    if ($state.PathMode -eq 'unavailable') { $state.ActualInstallPath = '?:\astrion-sandbox-test' }
    if ($state.PathMode -in @('empty', 'vhd', 'file', 'hidden', 'child', 'file-target')) {
        if ($state.PathMode -eq 'file-target') {
            [IO.File]::WriteAllText($state.FixtureRoot, 'preserve-recovery-fixture')
        } else {
            $null = New-Item -ItemType Directory -Path $state.FixtureRoot
            switch ($state.PathMode) {
                'vhd' { [IO.File]::WriteAllText((Join-Path $state.FixtureRoot 'ext4.vhdx'), 'preserve-recovery-fixture') }
                'file' { [IO.File]::WriteAllText((Join-Path $state.FixtureRoot 'keep.txt'), 'preserve-recovery-fixture') }
                'hidden' {
                    $hidden = Join-Path $state.FixtureRoot 'hidden.txt'
                    [IO.File]::WriteAllText($hidden, 'preserve-recovery-fixture')
                    [IO.File]::SetAttributes($hidden, [IO.FileAttributes]::Hidden)
                }
                'child' { $null = New-Item -ItemType Directory -Path (Join-Path $state.FixtureRoot 'child') }
            }
        }
    }
    if ($state.RootfsMode) {
        $state.RootfsFixture = Join-Path $Runtime 'astrion-alpine-minirootfs.tar.gz'
        $state.SavedRootfs = [IO.File]::ReadAllBytes($state.RootfsFixture)
        if ($state.CacheMode -eq 'truncated') {
            $truncated = New-Object byte[] ($state.SavedRootfs.Length - 100)
            [Array]::Copy($state.SavedRootfs, $truncated, $truncated.Length)
            Assert-Equal ($truncated.Length -gt 1MB) $true 'truncated fixture passes old minimum size'
            [IO.File]::WriteAllBytes($state.RootfsFixture, $truncated)
        } elseif ($state.CacheMode -eq 'bad-crc') {
            $corrupt = $state.SavedRootfs.Clone()
            $corrupt[$corrupt.Length - 8] = $corrupt[$corrupt.Length - 8] -bxor 255
            [IO.File]::WriteAllBytes($state.RootfsFixture, $corrupt)
        } else {
            [IO.File]::WriteAllBytes($state.RootfsFixture, [byte[]]@(0))
        }
    }
}

function Assert-RecoveryCase {
    $state = $global:WslSetupTestState
    if ($state.InvalidName) { Assert-Equal $state.Calls.Count 0 'invalid distro never reaches WSL'; return }
    if (-not $state.Recovery) { return }
    foreach ($name in @('ext4.vhdx', 'keep.txt', 'hidden.txt')) {
        $file = Join-Path $state.FixtureRoot $name
        if ([IO.File]::Exists($file)) {
            Assert-Equal ([IO.File]::ReadAllText($file)) 'preserve-recovery-fixture' 'existing recovery data unchanged'
        } elseif (($name -eq 'ext4.vhdx' -and ($state.PathMode -eq 'vhd' -or $state.RegistryMode -eq 'disk-appears')) -or
            ($name -eq 'keep.txt' -and $state.PathMode -eq 'file') -or ($name -eq 'hidden.txt' -and $state.PathMode -eq 'hidden')) {
            throw "Existing recovery fixture was removed: $file"
        }
    }
    if ($state.PathMode -eq 'child') { Assert-Equal ([IO.Directory]::Exists((Join-Path $state.FixtureRoot 'child'))) $true 'child directory preserved' }
    if ($state.PathMode -eq 'file-target') { Assert-Equal ([IO.File]::ReadAllText($state.FixtureRoot)) 'preserve-recovery-fixture' 'file at target preserved' }
    if ($state.RootfsMode) {
        Assert-Equal $state.Downloads 1 'one offline download attempt'
        if ($state.RootfsMode -ne 'download-success') { Assert-Equal $state.Registered $true 'registration preserved after rootfs failure' }
    }
    if ($state.Unregisters -gt 0) {
        $index = $state.Calls.IndexOf("--unregister $($state.Distro)")
        Assert-Equal ($index -gt 0) $true 'unregister reached only after startup failure'
        if (-not $state.FailUnregister) { Assert-Equal $state.Calls[$index + 1] '--list --quiet' 'unregister followed by registration recheck' }
        if ($state.Imports -gt 0) {
            Assert-Equal ($state.Calls[$index + 2] -like "--import $($state.Distro) *") $true 'reimport after registration disappearance'
            if (-not $state.ImportError) { Assert-Equal $state.Calls[$index + 3] "-d $($state.Distro) -e true" 'reimport followed by startup probe' }
        }
    }
}

function Clear-RecoveryCase {
    $state = $global:WslSetupTestState
    if (-not $state -or -not $state.Recovery) { return }
    if ($state.SavedRootfs) {
        [IO.File]::WriteAllBytes($state.RootfsFixture, $state.SavedRootfs)
        $state.SavedRootfs = $null
    }
    # Only known synthetic fixtures; never recursively remove a directory.
    foreach ($name in @('ext4.vhdx', 'keep.txt', 'hidden.txt')) {
        $file = Join-Path $state.FixtureRoot $name
        if ([IO.File]::Exists($file)) { Remove-Item -LiteralPath $file -Force }
    }
    $child = Join-Path $state.FixtureRoot 'child'
    if ([IO.Directory]::Exists($child)) { Remove-Item -LiteralPath $child }
    if ([IO.File]::Exists($state.FixtureRoot)) { Remove-Item -LiteralPath $state.FixtureRoot -Force }
    if ([IO.Directory]::Exists($state.FixtureRoot)) { Remove-Item -LiteralPath $state.FixtureRoot }
}

function New-RecoveryCase {
    param([string]$Name, [hashtable]$Set = @{}, [hashtable]$Expect = @{}, [string]$ExpectedError = '')
    $values = @{ Recovery = $true; RegistryMode = 'matching'; ProbeFailures = 1; ProbeError = 'Wsl/Service/CreateInstance/MountDisk/HCS/ERROR_PATH_NOT_FOUND' }
    foreach ($key in $Set.Keys) { $values[$key] = $Set[$key] }
    # Rejected recoveries stop at the first failed startup probe.
    $counts = @{ Apks = 0 }
    if (-not $ExpectedError) { $counts = @{ Unregisters = 1; Imports = 1; Lists = 2; Probes = 2 } }
    foreach ($key in $Expect.Keys) { $counts[$key] = $Expect[$key] }
    return @{ Name = $Name; Set = $values; Expect = $counts; Error = $ExpectedError }
}

$cases += @(
    (New-RecoveryCase 'missing directory rebuilds once'),
    (New-RecoveryCase 'empty directory rebuilds once' @{ PathMode = 'empty' }),
    (New-RecoveryCase 'extended path, case and trailing slash normalize' @{ RegistryMode = 'extended' }),
    (New-RecoveryCase 'custom target is the only unregister target' @{ Distro = 'astrion.test_sandbox' }),
    (New-RecoveryCase 'legacy registration without VhdFileName rebuilds' @{ RegistryMode = 'default-vhd' }),
    (New-RecoveryCase 'MountVhd file missing rebuilds' @{ ProbeError = 'Wsl/Service/CreateInstance/MountVhd/ERROR_FILE_NOT_FOUND' }),
    (New-RecoveryCase 'existing ext4 is preserved' @{ PathMode = 'vhd' } @{} '安装目录仍含文件'),
    (New-RecoveryCase 'other existing file is preserved' @{ PathMode = 'file' } @{} '安装目录仍含文件'),
    (New-RecoveryCase 'hidden file is preserved' @{ PathMode = 'hidden' } @{} '安装目录仍含文件'),
    (New-RecoveryCase 'child directory is preserved' @{ PathMode = 'child' } @{} '安装目录仍含文件'),
    (New-RecoveryCase 'file at install target is preserved' @{ PathMode = 'file-target' } @{} '不是普通目录'),
    (New-RecoveryCase 'path permission error never unregisters' @{ PathMode = 'denied' } @{} 'path-denied'),
    (New-RecoveryCase 'reparse target never unregisters' @{ PathMode = 'reparse' } @{} '不是普通目录'),
    (New-RecoveryCase 'reparse ancestor never unregisters' @{ PathMode = 'parent-reparse' } @{} '不是普通目录'),
    (New-RecoveryCase 'disk root never unregisters' @{ PathMode = 'root' } @{} '磁盘根目录'),
    (New-RecoveryCase 'invalid drive never unregisters' @{ PathMode = 'unavailable' } @{} '无法确认本地磁盘'),
    (New-RecoveryCase 'missing registry never unregisters' @{ RegistryMode = 'missing' } @{} '唯一'),
    (New-RecoveryCase 'duplicate registry never unregisters' @{ RegistryMode = 'duplicate' } @{} '唯一'),
    (New-RecoveryCase 'registry access denied never unregisters' @{ RegistryMode = 'denied' } @{} 'registry-denied'),
    (New-RecoveryCase 'different BasePath never unregisters' @{ RegistryMode = 'mismatch' } @{} '不一致'),
    (New-RecoveryCase 'UNC BasePath never unregisters' @{ RegistryMode = 'unc' } @{} '无法确认本地磁盘'),
    (New-RecoveryCase 'WSL1 registration never unregisters' @{ RegistryMode = 'version1' } @{} '不一致'),
    (New-RecoveryCase 'unknown VHD layout never unregisters' @{ RegistryMode = 'other-vhd' } @{} '不一致'),
    (New-RecoveryCase 'missing registration identity never unregisters' @{ RegistryMode = 'no-guid' } @{} '不一致'),
    (New-RecoveryCase 'registration replaced before unregister stops' @{ RegistryMode = 'changed-guid' } @{} '已变化'),
    (New-RecoveryCase 'registration path changed before unregister stops' @{ RegistryMode = 'changed-path' } @{} '已变化'),
    (New-RecoveryCase 'disk appears before unregister and is preserved' @{ RegistryMode = 'disk-appears' } @{} '安装目录仍含文件'),
    (New-RecoveryCase 'other missing file stage never unregisters' @{ ProbeError = 'Wsl/Service/CreateInstance/ERROR_FILE_NOT_FOUND' } @{} 'ERROR_FILE_NOT_FOUND'),
    (New-RecoveryCase 'unregister failure stops before import' @{ FailUnregister = $true } @{ Unregisters = 1 } 'unregister-failed'),
    (New-RecoveryCase 'registration still exists after unregister stops' @{ KeepRegistered = $true } @{ Unregisters = 1; Lists = 2 } '仍已注册'),
    (New-RecoveryCase 'reimport failure stops and preserves directory' @{ ImportError = $true } @{ Unregisters = 1; Lists = 2; Imports = 1 } 'HCS_E_SERVICE_NOT_AVAILABLE'),
    (New-RecoveryCase 'reimport still missing never rebuilds twice' @{ ProbeFailures = 3 } @{ Unregisters = 1; Lists = 2; Imports = 1; Probes = 2 } 'ERROR_PATH_NOT_FOUND'),
    (New-RecoveryCase 'download failure preserves old registration' @{ RootfsMode = 'download-fails' } @{} 'rootfs-download-failed'),
    (New-RecoveryCase 'corrupt download preserves old registration' @{ RootfsMode = 'download-corrupt' } @{} 'rootfs 下载不完整'),
    (New-RecoveryCase 'large truncated cache is rejected before unregister' @{ CacheMode = 'truncated'; RootfsMode = 'download-fails' } @{} 'rootfs-download-failed'),
    (New-RecoveryCase 'gzip CRC error is rejected before unregister' @{ CacheMode = 'bad-crc'; RootfsMode = 'download-fails' } @{} 'rootfs-download-failed'),
    (New-RecoveryCase 'damaged cache is redownloaded before unregister' @{ RootfsMode = 'download-success' }),
    (New-RecoveryCase 'network recovery still works after disk rebuild' @{ ApkFailures = 1 } @{ Apks = 2; Shutdowns = 1 })
)
foreach ($badName in @('-unsafe', 'bad/name', 'bad name', '沙箱', ('a' * 101))) {
    $cases += @{ Name = "invalid distro <$badName> rejected before WSL"; Set = @{ Distro = $badName; InvalidName = $true }; Expect = @{ Lists = 0; Probes = 0; Apks = 0 }; Error = '发行版名称无效' }
}
