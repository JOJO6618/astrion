# Offline PowerShell 5.1 regression: execute the real installer with a mocked wsl.exe.
# No real WSL process, network access, distribution registration, or VM shutdown occurs.
param(
    [string]$Installer = (Join-Path $PSScriptRoot '..\..\scripts\setup-wsl-sandbox.ps1'),
    [string]$ExtraCases = ''
)

$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Installer = (Resolve-Path $Installer).Path
$tokens = $null
$parseErrors = $null
$null = [System.Management.Automation.Language.Parser]::ParseFile($Installer, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count -ne 0) { throw ($parseErrors | Out-String) }
$bytes = [System.IO.File]::ReadAllBytes($Installer)
if ($bytes[0] -ne 239 -or $bytes[1] -ne 187 -or $bytes[2] -ne 191) {
    throw 'Installer must retain its UTF-8 BOM for PowerShell 5.1.'
}

function Assert-Equal($Actual, $Expected, [string]$Label) {
    if ($Actual -ne $Expected) { throw "$Label expected <$Expected>, got <$Actual>" }
}

function Invoke-WebRequest { throw 'Unexpected network request in offline regression.' }

function Get-ChildItem {
    [CmdletBinding()]
    param([string]$LiteralPath, [switch]$Force)
    # Never consult the real WSL registry, including the missing-disk negative case.
    if ($LiteralPath -like 'HKCU:*') { return @() }
    Microsoft.PowerShell.Management\Get-ChildItem @PSBoundParameters
}

function Initialize-RecoveryCase { param([string]$Runtime) }
function Assert-RecoveryCase { }
function Clear-RecoveryCase { }

function wsl.exe {
    # The real installer has its own script scope; share only this test process's state.
    $script:State = $global:WslSetupTestState
    $callArgs = @($args)
    $script:State.Calls.Add(($callArgs -join ' '))
    $global:LASTEXITCODE = 0
    if ($callArgs[0] -eq '--status') {
        if ($script:State.FailStatus) { $global:LASTEXITCODE = 1; return 'status-failed' }
        return 'WSL2'
    }
    if ($callArgs[0] -eq '--list') {
        $script:State.Lists++
        if ($script:State.FailList) { $global:LASTEXITCODE = 1; return 'list-failed' }
        if (-not $script:State.Registered) { return $script:State.OtherDistro }
        $names = "docker-desktop`r`n $($script:State.Distro.ToUpperInvariant()) `r`n"
        if ($script:State.UnicodeList) {
            return ([string][char]0xFEFF + (($names.ToCharArray() | ForEach-Object { "$_`0" }) -join ''))
        }
        return $names
    }
    if ($callArgs[0] -eq '--import') {
        $script:State.Imports++
        if ($script:State.ImportError) {
            $global:LASTEXITCODE = 1
            return 'HCS_E_SERVICE_NOT_AVAILABLE import-failed'
        }
        if ($script:State.ImportRace -or $script:State.RaceMissing) {
            $script:State.Registered = -not $script:State.RaceMissing
            $global:LASTEXITCODE = 1
            return 'Wsl/Service/RegisterDistro/ERROR_ALREADY_EXISTS'
        }
        $script:State.Registered = $true
        return 'import-ok'
    }
    if ($callArgs[0] -eq '--unregister') {
        Assert-Equal $callArgs[1] $script:State.Distro 'only unregister the requested sandbox'
        $script:State.Unregisters++
        if ($script:State.FailUnregister) { $global:LASTEXITCODE = 1; return 'unregister-failed' }
        if (-not $script:State.KeepRegistered) { $script:State.Registered = $false }
        return 'unregister-ok'
    }
    if ($callArgs[0] -eq '--shutdown') {
        $script:State.Shutdowns++
        $script:State.DnsPresent = $false
        if ($script:State.FailShutdown) { $global:LASTEXITCODE = 1; return 'shutdown-failed' }
        return 'shutdown-ok'
    }
    if ($callArgs[0] -eq '--terminate') {
        $script:State.Terminates++
        $script:State.DnsPresent = $false
        if ($script:State.FailTerminate) { $global:LASTEXITCODE = 1; return 'terminate-failed' }
        return 'terminate-ok'
    }
    if ($callArgs[0] -ne '-d' -or $callArgs[1] -cne $script:State.Distro) {
        throw "Unexpected WSL arguments: $($callArgs -join ' ')"
    }
    if ($callArgs[-1] -eq 'true' -and $callArgs[2] -eq '-e' -and $callArgs.Count -eq 4) {
        $script:State.Probes++
        if ($script:State.Probes -le $script:State.ProbeFailures) {
            $global:LASTEXITCODE = 1
            return $script:State.ProbeError
        }
        return 'startup-ok'
    }
    if ($callArgs[2] -eq '-e' -and $callArgs[3] -eq 'git') {
        if ($script:State.FailGit -eq $callArgs[-2]) {
            $global:LASTEXITCODE = 1
            return 'git-config-failed'
        }
        return 'git-config-ok'
    }
    if ($callArgs[2] -eq '--' -and $callArgs[3] -eq 'bwrap') {
        if ($script:State.FailEscape) { $global:LASTEXITCODE = 1; return 'bwrap: not found' }
        if ($script:State.InteropEnabled) { return 'escape' }
        return 'interop-blocked'
    }
    if ($callArgs[2] -ne '--' -or $callArgs[3] -ne 'sh' -or $callArgs[4] -ne '-c') {
        throw "Unexpected command: $($callArgs -join ' ')"
    }
    $shellCommand = $callArgs[5]
    if ($shellCommand -like 'apk update && apk add *') {
        $script:State.Apks++
        if (-not $script:State.DnsPresent) {
            $global:LASTEXITCODE = 4
            return 'temporary error: missing /etc/resolv.conf; bad address mirrors.aliyun.com'
        }
        if ($script:State.Apks -le $script:State.ApkFailures) {
            $global:LASTEXITCODE = 4
            return $script:State.ApkError
        }
        return 'OK: installed packages'
    }
    if ($shellCommand -like 'bwrap --version*') {
        if ($script:State.FailVerify) { $global:LASTEXITCODE = 1; return 'toolchain-failed' }
        return 'bubblewrap / bash-ok / Python / git'
    }
    if ($shellCommand -like 'printf *' -or $shellCommand -like 'umount /etc/resolv.conf*') {
        if ($shellCommand -like 'umount /etc/resolv.conf*') {
            $script:State.DnsWrites++
            Assert-Equal ($script:State.Terminates -gt 0) $true 'write DNS after wsl.conf takes effect'
            Assert-Equal ($shellCommand -like '*rm -f /etc/resolv.conf && printf*') $true 'cleanup failure must stop DNS write'
            Assert-Equal ($shellCommand -like '*test -s /etc/resolv.conf && cat /etc/resolv.conf') $true 'DNS file checked and read back'
            if ($script:State.FailDnsAt -eq $script:State.DnsWrites) {
                $global:LASTEXITCODE = 1
                if ($script:State.EmptyDns) { return 'dns-empty-or-unreadable' }
                return 'dns-write-failed'
            }
            $script:State.DnsPresent = $true
        }
        if ($script:State.FailConfig -and $shellCommand.Contains($script:State.FailConfig)) {
            $global:LASTEXITCODE = 1
            return 'config-failed'
        }
        return 'config-ok'
    }
    throw "Unexpected shell command: $shellCommand"
}

$cases = @(
    @{ Name = 'existing healthy'; Set = @{}; Expect = @{} },
    @{ Name = 'registered but cannot start, recover without import'; Set = @{ ProbeFailures = 1 }; Expect = @{ Probes = 2; Shutdowns = 1 } },
    @{ Name = 'registered still cannot start after recovery'; Set = @{ ProbeFailures = 3 }; Expect = @{ Probes = 3; Shutdowns = 1; Apks = 0 }; Error = 'startup-failed' },
    @{ Name = 'startup third probe succeeds without second shutdown'; Set = @{ ProbeFailures = 2 }; Expect = @{ Probes = 3; Shutdowns = 1 } },
    @{ Name = 'missing VHDX does not shut down unrelated distros'; Set = @{ ProbeFailures = 1; ProbeError = 'Wsl/Service/CreateInstance/MountVhd/ERROR_FILE_NOT_FOUND' }; Expect = @{ Apks = 0 }; Error = 'ERROR_FILE_NOT_FOUND' },
    @{ Name = 'WSL list UTF16 NUL, BOM, case and whitespace'; Set = @{ UnicodeList = $true }; Expect = @{} },
    @{ Name = 'empty distribution list imports normally'; Set = @{ Registered = $false; OtherDistro = '' }; Expect = @{ Imports = 1 } },
    @{ Name = 'fresh import does not confuse a name prefix'; Set = @{ Registered = $false }; Expect = @{ Imports = 1 } },
    @{ Name = 'fresh import startup recovers'; Set = @{ Registered = $false; ProbeFailures = 1 }; Expect = @{ Imports = 1; Probes = 2; Shutdowns = 1 } },
    @{ Name = 'same-name import race rechecks registration'; Set = @{ Registered = $false; ImportRace = $true }; Expect = @{ Imports = 1; Lists = 2 } },
    @{ Name = 'already-exists without registration is not success'; Set = @{ Registered = $false; RaceMissing = $true }; Expect = @{ Imports = 1; Lists = 2; Probes = 0; Apks = 0 }; Error = 'ERROR_ALREADY_EXISTS' },
    @{ Name = 'import failure preserves directory and original error'; Set = @{ Registered = $false; ImportError = $true }; Expect = @{ Imports = 1; Probes = 0; Apks = 0 }; Error = 'HCS_E_SERVICE_NOT_AVAILABLE' },
    @{ Name = 'list failure never imports'; Set = @{ FailList = $true }; Expect = @{ Probes = 0; Apks = 0 }; Error = 'list-failed' },
    @{ Name = 'status failure stops early'; Set = @{ FailStatus = $true }; Expect = @{ Lists = 0; Probes = 0; Apks = 0 }; Error = 'WSL' },
    @{ Name = 'apk temporary error recovers even with healthy DNS'; Set = @{ ApkFailures = 1 }; Expect = @{ Apks = 2; Shutdowns = 1 } },
    @{ Name = 'musl name resolution error recovers'; Set = @{ ApkFailures = 1; ApkError = 'Name does not resolve' }; Expect = @{ Apks = 2; Shutdowns = 1 } },
    @{ Name = 'musl temporary resolution failure recovers'; Set = @{ ApkFailures = 1; ApkError = 'Temporary failure in name resolution' }; Expect = @{ Apks = 2; Shutdowns = 1 } },
    @{ Name = 'musl non-recoverable resolution failure gets bounded recovery'; Set = @{ ApkFailures = 1; ApkError = 'Non-recoverable failure in name resolution' }; Expect = @{ Apks = 2; Shutdowns = 1 } },
    @{ Name = 'musl network unreachable recovers'; Set = @{ ApkFailures = 1; ApkError = 'Network unreachable' }; Expect = @{ Apks = 2; Shutdowns = 1 } },
    @{ Name = 'WSL command error is distinguished from apk error'; Set = @{ ApkFailures = 1; ApkError = 'Wsl/Service/CreateInstance/ERROR_FILE_NOT_FOUND' }; Expect = @{}; Error = 'WSL 执行安装命令失败' },
    @{ Name = 'custom distro and mirror use same recovery'; Set = @{ Distro = 'astrion.test-sandbox'; ApkFailures = 1 }; Expect = @{ Apks = 2; Shutdowns = 1 } },
    @{ Name = 'second apk retry succeeds'; Set = @{ ApkFailures = 2 }; Expect = @{ Apks = 3; Shutdowns = 2 } },
    @{ Name = 'persistent network error has bounded retries'; Set = @{ ApkFailures = 10 }; Expect = @{ Apks = 3; Shutdowns = 2 }; Error = 'temporary error' },
    @{ Name = 'permanent package error does not restart VM'; Set = @{ ApkFailures = 1; ApkError = 'ERROR: unable to select packages: missing (no such package)' }; Expect = @{}; Error = 'no such package' },
    @{ Name = 'TLS certificate error does not restart VM'; Set = @{ ApkFailures = 1; ApkError = 'certificate verify failed' }; Expect = @{}; Error = 'certificate verify failed' },
    @{ Name = 'shutdown failure is reported'; Set = @{ ApkFailures = 1; FailShutdown = $true }; Expect = @{ Shutdowns = 1 }; Error = 'shutdown-failed' },
    @{ Name = 'configuration failure stops before apk'; Set = @{ FailConfig = '/etc/wsl.conf' }; Expect = @{ Apks = 0 }; Error = 'config-failed' },
    @{ Name = 'DNS config failure stops before apk'; Set = @{ FailConfig = '/etc/resolv.conf' }; Expect = @{ Apks = 0 }; Error = 'config-failed' },
    @{ Name = 'terminate failure is not silently ignored'; Set = @{ FailTerminate = $true }; Expect = @{ Apks = 0 }; Error = 'terminate-failed' },
    @{ Name = 'git config failure is not success'; Set = @{ FailGit = 'core.checkStat' }; Expect = @{}; Error = 'git-config-failed' },
    @{ Name = 'toolchain verification failure is not success'; Set = @{ FailVerify = $true }; Expect = @{}; Error = 'toolchain-failed' },
    @{ Name = 'bwrap launch failure is not interop blocked'; Set = @{ FailEscape = $true }; Expect = @{}; Error = 'bwrap: not found' },
    @{ Name = 'working Windows interop fails verification'; Set = @{ InteropEnabled = $true }; Expect = @{}; Error = 'escape' }
)

if ($ExtraCases) { . $ExtraCases }
$runtime = Join-Path $PSScriptRoot 'runtime'
if (Test-Path $runtime) { throw "Test runtime already exists; inspect it before retrying: $runtime" }
$null = New-Item -ItemType Directory -Path (Join-Path $runtime 'install')
$sentinel = Join-Path $runtime 'install\keep.txt'
[System.IO.File]::WriteAllText($sentinel, 'preserve-existing-files')
# A real gzip/tar fixture, built with .NET so installer validation uses the real Windows tar.
$payload = New-Object byte[] (1MB)
$rng = [Security.Cryptography.RandomNumberGenerator]::Create()
try { $rng.GetBytes($payload) } finally { $rng.Dispose() }
$header = New-Object byte[] 512
[Text.Encoding]::ASCII.GetBytes('fixture.bin').CopyTo($header, 0)
[Text.Encoding]::ASCII.GetBytes('0000644' + [char]0).CopyTo($header, 100)
[Text.Encoding]::ASCII.GetBytes([Convert]::ToString($payload.Length, 8).PadLeft(11, '0') + [char]0).CopyTo($header, 124)
for ($i = 148; $i -lt 156; $i++) { $header[$i] = 32 }
$header[156] = 48
$checksum = ($header | Measure-Object -Sum).Sum
[Text.Encoding]::ASCII.GetBytes([Convert]::ToString([int]$checksum, 8).PadLeft(6, '0') + [char]0 + ' ').CopyTo($header, 148)
$archiveFile = [IO.File]::Create((Join-Path $runtime 'astrion-alpine-minirootfs.tar.gz'))
$gzip = New-Object IO.Compression.GZipStream($archiveFile, [IO.Compression.CompressionMode]::Compress)
try {
    $gzip.Write($header, 0, $header.Length)
    $gzip.Write($payload, 0, $payload.Length)
    $gzip.Write((New-Object byte[] 1024), 0, 1024)
} finally { $gzip.Dispose(); $archiveFile.Dispose() }
$originalTemp = $env:TEMP
$originalWslUtf8 = $env:WSL_UTF8
$originalExitCode = $global:LASTEXITCODE
$originalEncoding = [Console]::OutputEncoding
$passed = 0
try {
    $env:TEMP = $runtime
    Assert-Equal (Get-Command wsl.exe).CommandType 'Function' 'WSL mock installed'
    foreach ($case in $cases) {
        $script:State = @{
            Distro = 'astrion-sandbox'; Registered = $true; OtherDistro = 'astrion-sandbox-backup'
            Lists = 0; Probes = 0; Imports = 0; Shutdowns = 0; Apks = 0; Terminates = 0; Unregisters = 0
            RegistryReads = 0; RegistryProperties = 0; RegistryMode = 'missing'
            DnsPresent = $false; DnsWrites = 0
            ActualInstallPath = (Join-Path $runtime 'install')
            ProbeFailures = 0; ApkFailures = 0; ProbeError = 'startup-failed'
            ApkError = 'WARNING: updating and opening https://mirrors.aliyun.com/alpine/v3.21/main: temporary error (try again later)'
            Calls = (New-Object 'System.Collections.Generic.List[string]')
        }
        foreach ($key in $case.Set.Keys) { $script:State[$key] = $case.Set[$key] }
        $global:WslSetupTestState = $script:State
        Initialize-RecoveryCase $runtime
        $captured = New-Object 'System.Collections.Generic.List[string]'
        $failure = $null
        try {
            & $Installer -DistroName $script:State.Distro -InstallDir $script:State.ActualInstallPath -ApkMirror 'https://mirror.test/alpine/v3.21' 6>&1 |
                ForEach-Object { $captured.Add([string]$_) }
        } catch { $failure = $_.Exception.Message }
        if ($failure -and -not $case.Error) {
            throw "$($case.Name): unexpected error <$failure>; calls: $($script:State.Calls -join ' | ')"
        }
        $expected = @{ Lists = 1; Probes = 1; Imports = 0; Shutdowns = 0; Apks = 1; Unregisters = 0 }
        foreach ($key in $case.Expect.Keys) { $expected[$key] = $case.Expect[$key] }
        foreach ($key in $expected.Keys) {
            Assert-Equal $script:State[$key] $expected[$key] "$($case.Name): $key"
        }
        if ($case.Error) {
            if (-not $failure -or $failure -notmatch $case.Error) {
                throw "$($case.Name): expected error <$($case.Error)>, got <$failure>"
            }
            if (($captured -join "`n") -match "完成。沙箱发行版") {
                throw "$($case.Name): failed installer reported success"
            }
        } else {
            if ($failure) { throw "$($case.Name): unexpected error <$failure>" }
            if (($captured -join "`n") -notmatch "完成。沙箱发行版") {
                throw "$($case.Name): missing final success message"
            }
        }
        Assert-Equal (Test-Path $sentinel) $true "$($case.Name): installation directory preserved"
        Assert-Equal ([System.IO.File]::ReadAllText($sentinel)) 'preserve-existing-files' "$($case.Name): existing data preserved"
        if ($script:State.Apks -gt 0) {
            $repoCalls = @($script:State.Calls | Where-Object { $_ -like '*/etc/apk/repositories*' })
            Assert-Equal $repoCalls.Count 1 "$($case.Name): repository configured once"
            if ($repoCalls[0] -notlike '*https://mirror.test/alpine/v3.21/main*') { throw 'Custom mirror not used' }
        }
        Assert-RecoveryCase
        Clear-RecoveryCase
        $passed++
        Write-Host "PASS $($case.Name)"
    }
} finally {
    Clear-RecoveryCase
    $env:TEMP = $originalTemp
    $env:WSL_UTF8 = $originalWslUtf8
    Remove-Variable -Name WslSetupTestState -Scope Global
    $global:LASTEXITCODE = $originalExitCode
    [Console]::OutputEncoding = $originalEncoding
    # Only delete the three synthetic fixtures created above, never a distribution directory.
    Remove-Item -LiteralPath $sentinel -Force
    Remove-Item -LiteralPath (Join-Path $runtime 'astrion-alpine-minirootfs.tar.gz') -Force
    Remove-Item -LiteralPath (Join-Path $runtime 'install')
    Remove-Item -LiteralPath $runtime
}
Write-Host "PASS $passed/$($cases.Count) scenarios; PowerShell $($PSVersionTable.PSVersion); no real WSL invoked."
