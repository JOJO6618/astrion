# Read-only native Git acceptance for the tree created by the remote product tool.
param(
    [string]$RepoRoot = 'E:\astrion\agent-Specialization',
    [string]$TreeRelative = '.astrion\worktrees\test-win-native-wsl-20261206-r2-346f0aea'
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath $RepoRoot).Path
$tree = (Resolve-Path -LiteralPath (Join-Path $repo $TreeRelative)).Path
$git = (Get-Command git.exe -ErrorAction Stop).Source
function Invoke-GitRead([string[]]$GitArgs) {
    $output = @(& $git -C $tree @GitArgs 2>&1)
    if ($LASTEXITCODE -ne 0) { throw ($output -join "`n") }
    return ($output -join "`n").Trim()
}
$marker = (Get-Content -LiteralPath (Join-Path $tree '.git') -Raw).Trim()
if ($marker -notmatch '^gitdir: (\.\./)+\.git/worktrees/[^/\\]+$') {
    throw 'The forward gitdir marker is not the expected portable relative path.'
}
$branch = Invoke-GitRead @('branch', '--show-current')
$head = Invoke-GitRead @('rev-parse', 'HEAD')
if ($branch -ne 'test/win-native-wsl-20261206-r2') { throw "Unexpected branch: $branch" }
if ($head -ne '30d9f6c2d8772d5c6c62c84c029479f377ea7897') { throw "Unexpected HEAD: $head" }
$admin = Invoke-GitRead @('rev-parse', '--absolute-git-dir')
$backlink = (Get-Content -LiteralPath (Join-Path $admin 'gitdir') -Raw).Trim()
$expected = (Join-Path $tree '.git').Replace('\', '/')
if ($backlink.Replace('\', '/') -ine $expected) { throw 'The Windows native backlink changed unexpectedly.' }
$receipt = [ordered]@{
    verified_at = (Get-Date).ToUniversalTime().ToString('o')
    native_git = $git
    git_version = Invoke-GitRead @('--version')
    tree = $tree
    marker = $marker
    native_backlink = $backlink
    branch = $branch
    head = $head
    status = Invoke-GitRead @('status', '--porcelain=v1')
    native_inspect = 'passed'
    product_reenter = 'not exercised by this read-only script'
}
$folder = Join-Path $repo 'cache\astrion-win-native-wsl-20261206-r2'
New-Item -ItemType Directory -Path $folder -Force | Out-Null
$result = Join-Path $folder ('native-git-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0, 8) + '.json')
$receipt | ConvertTo-Json -Depth 4 | Set-Content -LiteralPath $result -Encoding UTF8
$receipt | ConvertTo-Json -Depth 4
Write-Host "Receipt: $result"
