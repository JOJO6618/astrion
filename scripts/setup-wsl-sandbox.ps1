# setup-wsl-sandbox.ps1 — 创建 astrion WSL2+bwrap 专用沙箱发行版
#
# 用法（PowerShell，普通用户即可，无需管理员）：
#   powershell -ExecutionPolicy Bypass -File scripts\setup-wsl-sandbox.ps1
# 可选参数：
#   -DistroName   发行版名称（默认 astrion-sandbox，需与 HOST_SANDBOX_WSL_DISTRO 一致）
#   -InstallDir   发行版 VHDX 安装目录（默认 ~\.astrion\wsl-sandbox）
#   -RootfsUrl    Alpine minirootfs 下载地址（默认阿里云镜像）
#   -ApkMirror    apk 软件源镜像（默认阿里云）
#
# 设计依据：wsl2-sandbox-poc-report.md
#   - 必须是专用发行版并关闭 interop，否则沙箱内可经 cmd.exe 逃逸到宿主机；
#   - 固化公共 DNS，规避 localhost 代理导致的 WSL NAT DNS 失效；
#   - 内置国内 apk 镜像，避免官方源大包下载卡死。

param(
    [string]$DistroName = "astrion-sandbox",
    [string]$InstallDir = (Join-Path $env:USERPROFILE ".astrion\wsl-sandbox"),
    [string]$RootfsUrl  = "https://mirrors.aliyun.com/alpine/v3.21/releases/x86_64/alpine-minirootfs-3.21.3-x86_64.tar.gz",
    [string]$ApkMirror  = "https://mirrors.aliyun.com/alpine/v3.21"
)

$ErrorActionPreference = "Stop"
$DistroName = $DistroName.Trim()
if (-not $DistroName) { $DistroName = 'astrion-sandbox' }
if ($DistroName.Length -gt 100 -or $DistroName.StartsWith('-') -or $DistroName -notmatch '^[A-Za-z0-9._-]+$') {
    throw '发行版名称无效：仅允许最多 100 个 ASCII 字母、数字、点、下划线和连字符，且不能以连字符开头'
}
$env:WSL_UTF8 = "1"
# 控制台与输出流统一 UTF-8：后端以管道读取本脚本输出，默认 GBK 会导致中文乱码
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$OutputEncoding = [System.Text.Encoding]::UTF8

function Invoke-Wsl {
    # PS 5.1 下 ValueFromRemainingArguments 会把 -d/-e 等 wsl 参数误绑定到函数通用参数
    # （-e 前缀匹配 -ErrorAction/-ErrorVariable 报二义性错误），故改为单个数组传参，
    # 调用处一律：Invoke-Wsl @('-d', $Name, '-e', 'true')
    param([string[]]$WslArgs)
    # PS 5.1 坑：全局 EAP=Stop 时原生命令写 stderr（如 wsl 的 localhost 代理警告）
    # 会直接抛 NativeCommandError 终止脚本，Where 过滤来不及生效。
    # 函数内降为 Continue（函数作用域，不影响全局 Stop 对其它命令的保护）。
    $ErrorActionPreference = 'Continue'
    $output = & wsl.exe @WslArgs 2>&1 | Where-Object { $_ -notmatch "localhost 代理|localhost proxy" }
    return @{ Code = $LASTEXITCODE; Output = ($output -join "`n") }
}

function Test-RootfsIntact {
    # 历史失败可能残留半截下载；魔数和最小体积只能快速排除明显错误，
    # 还须用 Windows 自带 tar 遍历整个归档，避免注销后才发现 gzip/tar 损坏。
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) { return $false }
    if ((Get-Item -LiteralPath $Path).Length -lt 1MB) { return $false }
    $fs = [System.IO.File]::OpenRead($Path)
    try {
        $b1 = $fs.ReadByte(); $b2 = $fs.ReadByte()
        if ($b1 -ne 0x1F -or $b2 -ne 0x8B) { return $false }
    } finally { $fs.Close() }
    # tar 列表可能在归档结束标记处停止，另将 gzip 读到底以验证压缩流尾部校验。
    $compressed = [System.IO.File]::OpenRead($Path)
    $gzip = New-Object System.IO.Compression.GZipStream($compressed, [System.IO.Compression.CompressionMode]::Decompress)
    try { $gzip.CopyTo([System.IO.Stream]::Null) }
    catch [System.IO.InvalidDataException] { return $false }
    finally { $gzip.Dispose(); $compressed.Dispose() }
    $tarExe = Join-Path $env:SystemRoot 'System32\tar.exe'
    if (-not (Test-Path -LiteralPath $tarExe)) { throw '缺少 Windows tar.exe，无法校验 rootfs，安装已停止' }
    # 与 Invoke-Wsl 一样，仅在本函数内允许原生 stderr，实际成功以退出码为准。
    $ErrorActionPreference = 'Continue'
    & $tarExe -tzf $Path 2>&1 | Out-Null
    return ($LASTEXITCODE -eq 0)
}

Write-Host "==> [1/6] 检查 WSL 环境"
$wslStatus = Invoke-Wsl @('--status')
if ($wslStatus.Code -ne 0) {
    throw "WSL 不可用。请先启用 WSL2（wsl --install --no-distribution 或安装 Docker Desktop 后重试）。"
}

function Test-DistroRegistered {
    # 注册状态与能否启动是两回事；启动失败不能作为重新导入的依据。
    $listed = Invoke-Wsl @('--list', '--quiet')
    if ($listed.Code -ne 0) { throw "查询 WSL 发行版列表失败: $($listed.Output)" }
    # 某些 WSL 版本即使设置 WSL_UTF8 仍输出带 NUL/BOM 的名称。
    $names = ($listed.Output -replace "`0", '' -replace [string][char]0xFEFF, '') -split "`r?`n"
    return @($names | Where-Object { $_.Trim() -ieq $DistroName }).Count -gt 0
}

function Restart-WslForSetup {
    param([string]$Reason)
    Write-Host "    $Reason；重启 WSL 虚拟机后重试（会停止其他 WSL 发行版，包括 Docker）"
    # --terminate 不会重建共享 VM 的网络状态，网络恢复必须使用 --shutdown。
    $stopped = Invoke-Wsl @('--shutdown')
    if ($stopped.Code -ne 0) { throw "重启 WSL 虚拟机失败: $($stopped.Output)" }
}

function Get-DistroRegistration {
    $registrations = @(Get-ChildItem -LiteralPath 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Lxss' -ErrorAction Stop |
        ForEach-Object { Get-ItemProperty -LiteralPath $_.PSPath -ErrorAction Stop } |
        Where-Object { $_.DistributionName -ieq $DistroName })
    if ($registrations.Count -ne 1) { throw '无法确认唯一的 WSL 发行版注册记录' }
    return $registrations[0]
}

function Get-NormalizedInstallPath {
    param([string]$Path)
    if ($Path.StartsWith('\\?\', [StringComparison]::Ordinal)) { $Path = $Path.Substring(4) }
    if ($Path -notmatch '^[A-Za-z]:\\') { throw '无法确认本地磁盘安装路径' }
    return [System.IO.Path]::GetFullPath($Path).TrimEnd([System.IO.Path]::DirectorySeparatorChar)
}

function Assert-EmptyLocalInstallPath {
    param([string]$Path)
    $root = [System.IO.Path]::GetPathRoot($Path)
    if ($Path.Length -le $root.Length) { throw '拒绝对磁盘根目录执行沙箱恢复' }
    $drive = New-Object System.IO.DriveInfo($root)
    if (-not $drive.IsReady -or $drive.DriveType -ne [System.IO.DriveType]::Fixed) {
        throw '安装目录所在磁盘不可用或不是本地固定磁盘'
    }
    # 不用 Test-Path 的 False 代替「不存在」：权限错误、脱机磁盘和链接均不得触发注销。
    $current = $Path
    while ($current) {
        $item = $null
        try { $item = Get-Item -LiteralPath $current -Force -ErrorAction Stop }
        catch [System.Management.Automation.ItemNotFoundException] { }
        if ($item) {
            if (-not $item.PSIsContainer -or ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint)) {
                throw '安装目录或其父目录不是普通目录，无法安全恢复'
            }
            if ($current -eq $Path -and @(Get-ChildItem -LiteralPath $Path -Force -ErrorAction Stop).Count -ne 0) {
                throw '安装目录仍含文件，保留现有数据，不自动重建'
            }
        }
        $current = [System.IO.Path]::GetDirectoryName($current)
    }
}

function Repair-MissingDistroDisk {
    param([string]$StartupOutput)
    # 只处理明确发生在挂载虚拟磁盘阶段的缺失错误，不能把其它启动失败当作磁盘丢失。
    if ($StartupOutput -notmatch '/Mount(Disk|Vhd)/.*ERROR_(FILE|PATH)_NOT_FOUND') { return $null }
    try {
        $registration = Get-DistroRegistration
        $expectedPath = Get-NormalizedInstallPath $InstallDir
        $registeredPath = Get-NormalizedInstallPath $registration.BasePath
        if ($registration.Version -ne 2 -or -not $registration.PSChildName -or
            $registeredPath -ine $expectedPath -or
            ($registration.VhdFileName -and $registration.VhdFileName -ine 'ext4.vhdx')) {
            throw '注册目录或磁盘布局与当前沙箱安装目标不一致'
        }
        Assert-EmptyLocalInstallPath $registeredPath
        # 先准备安装镜像；下载或缓存校验失败时保留原注册，避免尚未能重装就注销。
        $preparedRootfs = Get-SandboxRootfs
        # 注销前复查注册身份与文件状态；发现变更即保留，避免覆盖另一个安装进程的成果。
        $confirmed = Get-DistroRegistration
        if ($confirmed.PSChildName -cne $registration.PSChildName -or $confirmed.Version -ne 2 -or
            $confirmed.BasePath -cne $registration.BasePath -or $confirmed.VhdFileName -cne $registration.VhdFileName) {
            throw '发行版注册记录已变化，请重试安装'
        }
        Assert-EmptyLocalInstallPath $registeredPath
    } catch {
        throw "发行版启动失败: $StartupOutput`n未自动重建: $($_.Exception.Message)"
    }
    Write-Host "    挂载错误: $StartupOutput"
    Write-Host "    已确认 '$DistroName' 的虚拟磁盘缺失且目录不存在或为空: $registeredPath；清理失效注册后重新安装"
    $unregistered = Invoke-Wsl @('--unregister', $DistroName)
    if ($unregistered.Code -ne 0) { throw "清理失效沙箱注册失败: $($unregistered.Output)" }
    if (Test-DistroRegistered) { throw '清理后沙箱发行版仍已注册，停止自动重建，请重试安装' }
    return $preparedRootfs
}

function Get-SandboxRootfs {
    Write-Host "==> [3/6] 下载 Alpine rootfs"
    $rootfs = Join-Path $env:TEMP "astrion-alpine-minirootfs.tar.gz"
    if (-not (Test-RootfsIntact $rootfs)) {
        # 残留的不完整文件直接删掉重下
        Remove-Item -LiteralPath $rootfs -Force -ErrorAction SilentlyContinue
        Invoke-WebRequest -Uri $RootfsUrl -OutFile $rootfs -UseBasicParsing
        if (-not (Test-RootfsIntact $rootfs)) { throw "rootfs 下载不完整或已损坏: $rootfs" }
    }
    Write-Host "    rootfs: $rootfs ($([math]::Round((Get-Item -LiteralPath $rootfs).Length/1MB,1)) MB)"
    return $rootfs
}

function Import-SandboxDistro {
    param([string]$RootfsPath)
    if (-not $RootfsPath) { $RootfsPath = Get-SandboxRootfs }
    Write-Host "==> [4/6] 导入为 WSL2 发行版"
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    $import = Invoke-Wsl @('--import', $DistroName, $InstallDir, $RootfsPath, '--version', '2')
    if ($import.Code -ne 0) {
        # 其它安装进程可能刚刚注册了同名发行版，重新查列表后继续启动检查。
        # 任何导入失败都不得递归删除 InstallDir：它可能属于已有发行版或含用户文件。
        if ($import.Output -match 'ERROR_ALREADY_EXISTS|0x800700b7' -and (Test-DistroRegistered)) {
            Write-Host "    发行版已由其他进程注册，继续检查并配置沙箱"
        } else {
            $hint = ""
            if ($import.Output -match "HCS_E_SERVICE_NOT_AVAILABLE|0x80370102|未安装所需的特性") {
                $hint = "`n提示：WSL2 依赖的「虚拟机平台」Windows 功能未启用或 CPU 虚拟化未开启。" +
                        "`n请以管理员身份执行: dism.exe /online /enable-feature /featurename:VirtualMachinePlatform /all" +
                        "`n然后重启电脑再重试（若仍报 0x80370102，需在 BIOS 中开启 VT-x/SVM）。"
            }
            throw "发行版导入失败: $($import.Output)$hint`n安装目录已保留: $InstallDir`n若该目录含上次失败的残留文件，请先备份检查，或用 -InstallDir 指定新的空目录后重试。"
        }
    }
}

Write-Host "==> [2/6] 检查发行版 '$DistroName' 是否已存在"
if (Test-DistroRegistered) {
    Write-Host "    发行版已注册，跳过导入，继续检查并配置沙箱"
} else {
    Import-SandboxDistro
}

# 磁盘丢失最多重建一次；其它短暂启动失败仍使用既有的有界 VM 恢复。
$diskRebuilt = $false
for ($startupAttempt = 1; $startupAttempt -le 3; $startupAttempt++) {
    $probe = Invoke-Wsl @('-d', $DistroName, '-e', 'true')
    if ($probe.Code -eq 0) { break }
    if ($probe.Output -match 'ERROR_(FILE|PATH)_NOT_FOUND|0x8007000[23]|WSL_E_DISTRO_NOT_FOUND') {
        $recoveryRootfs = $null
        if (-not $diskRebuilt) { $recoveryRootfs = Repair-MissingDistroDisk $probe.Output }
        if ($recoveryRootfs) {
            $diskRebuilt = $true
            Import-SandboxDistro -RootfsPath $recoveryRootfs
            $startupAttempt = 0
            continue
        }
        throw "发行版启动失败: $($probe.Output)`n请检查发行版注册状态及虚拟磁盘路径。数据已保留，如需重建沙箱请先备份发行版数据。"
    }
    if ($startupAttempt -eq 3) {
        throw "发行版启动失败（已重启 WSL 虚拟机并重试）: $($probe.Output)"
    }
    Write-Host "    发行版已注册但启动未就绪: $($probe.Output)"
    if ($startupAttempt -eq 1) {
        Restart-WslForSetup '发行版启动未就绪'
    } else {
        Start-Sleep -Milliseconds 500
    }
}

function Set-SandboxDns {
    # 必须在 generateResolvConf=false 生效、发行版重启后写入；启动前写入的
    # 自动生成文件可能随生命周期清理。每次网络恢复也重新建立，不能只 shutdown。
    # 兼容旧 bind mount 和失效符号链接；清理失败则停止，不继续写入未知目标。
    $resolv = Invoke-Wsl @('-d', $DistroName, '--', 'sh', '-c', "umount /etc/resolv.conf 2>/dev/null; rm -f /etc/resolv.conf && printf 'nameserver 223.5.5.5\nnameserver 119.29.29.29\n' > /etc/resolv.conf && test -s /etc/resolv.conf && cat /etc/resolv.conf")
    if ($resolv.Code -ne 0) { throw "写入 resolv.conf 失败: $($resolv.Output)" }
}

Write-Host "==> [5/6] 写入沙箱配置（关闭 interop / 固定 DNS / 国内镜像）"
# 关闭 Windows 互操作：防止沙箱内经 cmd.exe 逃逸宿主机（PoC 已验证该逃逸路径）
$conf = Invoke-Wsl @('-d', $DistroName, '--', 'sh', '-c', "printf '[network]\ngenerateResolvConf = false\n\n[interop]\nenabled = false\nappendWindowsPath = false\n' > /etc/wsl.conf")
if ($conf.Code -ne 0) { throw "写入 wsl.conf 失败: $($conf.Output)" }
$apkRepo = Invoke-Wsl @('-d', $DistroName, '--', 'sh', '-c', "printf '$ApkMirror/main\n$ApkMirror/community\n' > /etc/apk/repositories")
if ($apkRepo.Code -ne 0) { throw "写入 apk 镜像源失败: $($apkRepo.Output)" }

# 使 wsl.conf 生效；下一次 WSL 调用负责等待启动，不靠固定睡眠猜测就绪。
$terminated = Invoke-Wsl @('--terminate', $DistroName)
if ($terminated.Code -ne 0) { throw "停止沙箱发行版以应用配置失败: $($terminated.Output)" }

Write-Host "==> [6/6] 安装沙箱工具链（bubblewrap / bash / python3 / git）"
# 直接以 apk 的真实访问结果判定网络是否可用。DNS 成功不代表 HTTPS/软件包下载可用，
# 只探测 nslookup 会漏掉 temporary error，且无法覆盖用户自定义的 ApkMirror。
# apk update/add 可安全重跑；仅临时网络错误重启共享 VM，永久软件包错误直接透出。
$maxApkAttempts = 3
for ($attempt = 1; $attempt -le $maxApkAttempts; $attempt++) {
    # 首次在 terminate 后写入；后续在 shutdown 后重建，写入/读取失败不运行 apk。
    Set-SandboxDns
    $apk = Invoke-Wsl @('-d', $DistroName, '--', 'sh', '-c', "apk update && apk add bubblewrap bash ncurses-libs python3 git")
    if ($apk.Code -eq 0) { break }
    if ($apk.Output -match 'Wsl/|WslRegisterDistribution') {
        throw "WSL 执行安装命令失败: $($apk.Output)"
    }
    $transientNetworkError = $apk.Output -match 'temporary error|network error|network (is )?(unreachable|down)|bad address|name does not resolve|failure in name resolution|could not resolve|could not connect|connection (timed out|reset|refused|aborted)|operation timed out|TLS (handshake|error)|unexpected EOF|IO ERROR'
    if (-not $transientNetworkError -or $attempt -eq $maxApkAttempts) {
        throw "apk 安装失败（第 $attempt/$maxApkAttempts 次）: $($apk.Output)"
    }
    Write-Host $apk.Output
    Restart-WslForSetup "软件源访问暂时失败（第 $attempt/$maxApkAttempts 次）"
}

# 与 Windows 端 Git for Windows 默认的 core.autocrlf=true 对齐：
# Windows 检出的工作区文件是 CRLF，沙箱 git 不开 autocrlf 会把全部文件误判为已修改
# （全量 +/-），且全量内容读取+xdiff 会让 git 命令慢到触发执行超时。
$gitConfig = Invoke-Wsl @('-d', $DistroName, '-e', 'git', 'config', '--system', 'core.autocrlf', 'true')
if ($gitConfig.Code -ne 0) { throw "写入 Git autocrlf 配置失败: $($gitConfig.Output)" }
# 9P 挂载的 inode/ctime 语义与 Windows git 写入的索引不匹配，会导致沙箱 git 对全部
# 文件做内容重读（全树 status/diff >20s）；放宽 stat 校验后只需秒级。
$gitConfig = Invoke-Wsl @('-d', $DistroName, '-e', 'git', 'config', '--system', 'core.checkStat', 'minimal')
if ($gitConfig.Code -ne 0) { throw "写入 Git stat 配置失败: $($gitConfig.Output)" }
$gitConfig = Invoke-Wsl @('-d', $DistroName, '-e', 'git', 'config', '--system', 'core.trustctime', 'false')
if ($gitConfig.Code -ne 0) { throw "写入 Git ctime 配置失败: $($gitConfig.Output)" }

# 验收
$verify = Invoke-Wsl @('-d', $DistroName, '--', 'sh', '-c', "bwrap --version && bash -c 'echo bash-ok' && python3 --version && git --version")
if ($verify.Code -ne 0) { throw "沙箱工具链验收失败: $($verify.Output)" }
Write-Host $verify.Output
$escape = Invoke-Wsl @('-d', $DistroName, '--', 'bwrap', '--die-with-parent', '--new-session', '--unshare-all', '--ro-bind', '/', '/', '--proc', '/proc', '--dev', '/dev', '--', 'bash', '-c', "cmd.exe /c echo escape 2>&1 || echo interop-blocked")
if ($escape.Code -ne 0 -or $escape.Output -notmatch 'interop-blocked') {
    throw "interop 逃逸封堵验收失败: $($escape.Output)"
}
Write-Host "    interop 逃逸封堵验证: OK"

Write-Host ""
Write-Host "完成。沙箱发行版 '$DistroName' 就绪。"
Write-Host "若使用了非默认名称，请设置环境变量 HOST_SANDBOX_WSL_DISTRO=$DistroName"
