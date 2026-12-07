# Keep all existing registration, networking and missing-disk recovery coverage.
. (Join-Path $PSScriptRoot '..\2026-12-04_WSL沙箱安装_02\missing_disk_cases.ps1')

$cases += @(
    @{ Name = 'DNS recreated after terminating an existing distro'; Set = @{}; Expect = @{ DnsWrites = 1 } },
    @{ Name = 'DNS recreated after terminating a newly imported distro'; Set = @{ Registered = $false }; Expect = @{ Imports = 1; DnsWrites = 1 } },
    @{ Name = 'DNS recreated after every network recovery shutdown'; Set = @{ ApkFailures = 2 }; Expect = @{ Apks = 3; Shutdowns = 2; DnsWrites = 3 } },
    @{ Name = 'initial DNS write failure prevents apk'; Set = @{ FailDnsAt = 1 }; Expect = @{ Apks = 0; DnsWrites = 1 }; Error = 'dns-write-failed' },
    @{ Name = 'DNS recovery failure prevents another apk attempt'; Set = @{ ApkFailures = 1; FailDnsAt = 2 }; Expect = @{ Apks = 1; Shutdowns = 1; DnsWrites = 2 }; Error = 'dns-write-failed' },
    @{ Name = 'empty or unreadable DNS file prevents apk'; Set = @{ FailDnsAt = 1; EmptyDns = $true }; Expect = @{ Apks = 0; DnsWrites = 1 }; Error = 'dns-empty-or-unreadable' }
)
