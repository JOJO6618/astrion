# WSL 沙箱安装：重启后重建 DNS

2026-12-04 用户实机诊断发现 `/etc/resolv.conf` 不存在，`nslookup` 向 `127.0.0.1` 查询被拒绝，`wget` 报 `bad address mirrors.aliyun.com`。手动清理失效 DNS 文件、写入原设计的两个 nameserver 后，用户报告恢复。文件消失的具体生命周期步骤尚未确认。

安装脚本现先写入 `generateResolvConf=false` 并终止专用发行版使配置生效，再在每次 apk 尝试前重建 DNS。临时网络故障触发 shutdown 后，下次尝试同样重建；清理、写入、非空检查或读回失败即停止，不运行该次 apk。apk 最多三次、shutdown 最多两次的网络恢复上限不变。

## 执行

```powershell
powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "test\2026-12-04_WSL沙箱安装_03\run_regressions.ps1"
```

原生 Windows PowerShell 5.1.26100.9818：**82/82 场景通过**，退出码 0。

入口复用前两批的 76 项并追加六项：

- 已注册发行版终止后丢失 DNS，首次 apk 前重建。
- 新导入发行版终止后丢失 DNS，首次 apk 前重建。
- 两次网络恢复 shutdown 后均重建 DNS，第三次 apk 成功。
- 首次 DNS 写入失败，不执行 apk。
- shutdown 后 DNS 恢复失败，不执行第二次 apk。
- DNS 为空或读回失败，不执行 apk。

## 验证边界

WSL 命令和注册表读取均为进程内 mock，不运行真实导入、注销、shutdown 或 terminate。mock 在 terminate/shutdown 时清除 DNS 状态，并要求 apk 前状态已恢复。此前框架只返回配置成功，未模拟生命周期后丢失 DNS，因而漏检了写入顺序问题；本批补上了该状态模型。文件清理失败必须阻断后续写入、非空检查及读回的命令链另有断言。

沿用前两批的合成文件和真实 Windows tar / .NET GZipStream 校验。测试只创建、逐项清理框架的 fixture，不操作本机实际发行版。

用户已验证手动 DNS 恢复有效；新脚本的自动 DNS 顺序和缺盘自动重建流程尚未在故障机完整重跑，离线回归不等同于实机安装验收。
