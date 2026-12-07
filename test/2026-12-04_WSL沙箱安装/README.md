# Windows WSL 沙箱安装恢复回归

生产入口：`scripts/setup-wsl-sandbox.ps1`。本次不改前端、Rust 后端、发行版本号或发布产物。

## 运行

在仓库根目录使用 Windows PowerShell 5.1：

```powershell
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "test\2026-12-04_WSL沙箱安装\run_regressions.ps1"
```

回归执行真实安装脚本，在测试进程内用函数模拟 `wsl.exe` 并阻止下载；不创建、修改、停止或注销真实 WSL 发行版，不执行真实 `wsl --shutdown`。合成 rootfs 与目录保留标记只写入本目录临时 `runtime/`，执行结束后清理。

## 行为覆盖

- 已注册发行版：健康、首次启动失败后恢复、重启后仍失败，均不得误导入。
- 注册列表：精确名称匹配、大小写、空白、BOM/NUL 兼容、查询失败不导入。
- 新安装：成功导入、导入后首次启动恢复、同名导入竞态复查、未注册的同名错误和虚拟机平台错误保留原错误与目录。
- 网络恢复：DNS 可用但 apk 返回原日志的 `temporary error`，自动 shutdown 后重试；自定义发行版和软件源使用同一路径；第三次尝试成功、持续失败最多三次；正常路径不 shutdown。
- 失败边界：永久包错误、证书错误、shutdown 失败、配置写入失败、terminate 失败、Git 配置失败、工具链缺失、bwrap 启动失败和 Windows interop 仍可执行，均不得误报就绪。
- 兼容性：Windows PowerShell 解析与安装脚本 UTF-8 BOM 检查。

## 已执行结果与限制

2026-12-04 在 Windows PowerShell `5.1.26100.9818` 执行，33/33 场景通过，包括第三次启动探测成功、空发行版列表、虚拟磁盘缺失不重启、musl 网络错误及 WSL 自身错误分类。

这些结果验证安装脚本的决策、错误传播及重试行为，不等同于故障电脑上 WSL NAT/DNS、HTTPS 网络和真实 apk 安装已验收。发布前仍需在原问题设备或可复现的 Windows 环境中确认：第一次安装可完成；半安装状态下重跑可继续完成；正常路径不停止其它 WSL 发行版。

## 缺盘恢复追加回归

缺失虚拟磁盘的自动重建与更严格的 rootfs 完整性校验，见 [第二批回归](../2026-12-04_WSL沙箱安装_02/README.md)。第二批入口包含本批全部场景，并模拟注册表，累计 76/76 通过；本批上面的 33 项为首次执行记录。
