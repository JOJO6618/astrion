# Internal inventory pipe. No launch, link resolution UI, or console dump.
param([switch]$InventoryPipe)
if (!$InventoryPipe -or ![Console]::IsOutputRedirected) { throw 'Use apps.mjs' }
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$WarningPreference = 'SilentlyContinue'
$result = @{}
$timing = @{}
$failed = @{}
function Read-Source($key, [scriptblock]$reader) {
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $failed[$key] = 0
    $result[$key] = @()
    try { $result[$key] = @(& $reader) } catch { $failed[$key]++ }
    $timing[$key] = $clock.ElapsedMilliseconds
}
Read-Source 'start' {
    Get-StartApps | ForEach-Object { @{name=$_.Name; id=$_.AppID} }
}
Read-Source 'folder' {
    $shell = New-Object -ComObject Shell.Application
    $folder = $shell.NameSpace('shell:::{4234d49b-0245-4df3-b780-3893943456e1}')
    foreach ($item in $folder.Items()) {
        try { @{name=$item.Name; id=$item.Path} } catch { $failed.folder++ }
    }
}
Read-Source 'manifest' {
    foreach ($pkg in Get-AppxPackage -PackageTypeFilter Main) {
        try {
            $xml = Get-AppxPackageManifest -Package $pkg.PackageFullName
            foreach ($app in $xml.Package.Applications.Application) {
                if ($app.Id) { @{id=($pkg.PackageFamilyName + '!' + $app.Id); exe=[IO.Path]::GetFileName([string]$app.Executable)} }
            }
        } catch { $failed.manifest++ }
    }
}
Read-Source 'links' {
    $ws = New-Object -ComObject WScript.Shell
    foreach ($key in 'DesktopDirectory','CommonDesktopDirectory','Programs','CommonPrograms') {
        $root = [Environment]::GetFolderPath($key)
        if ($root -notmatch '^[A-Za-z]:\\') { $failed.links++; continue }
        $pending = New-Object 'System.Collections.Generic.Stack[string]'
        $pending.Push($root)
        while ($pending.Count) {
            try { $items = Get-ChildItem -LiteralPath $pending.Pop() -Force } catch { $failed.links++; continue }
            foreach ($entry in $items) {
                if ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
                if ($entry.PSIsContainer) {
                    if ($key -like '*Programs') { $pending.Push($entry.FullName) }
                } elseif ($entry.Extension -eq '.lnk') {
                    try {
                        $link = $ws.CreateShortcut($entry.FullName)
                        $path = $link.TargetPath
                        $local = $path -match '^[a-z]:\\[^:"]+\.exe$'
                        @{name=$entry.BaseName; source=$key; path=$path; link=$entry.FullName;
                          args=$link.Arguments; cwd=$link.WorkingDirectory; exists=($local -and [IO.File]::Exists($path))}
                    } catch { $failed.links++ }
                }
            }
        }
    }
}
$result.timing = $timing
$result.failed = $failed
[Console]::WriteLine(($result | ConvertTo-Json -Depth 5 -Compress))
