# Windows 原生工作树补测回执

2026-12-06，目标设备 win。通过已授权远程连接的真实产品工具执行，未启动 Windows 第二份 Host。

## 通过的实测

- 新绑定的 `worktree=null`，源为 Windows 共享主目录 `E:/astrion/agent-Specialization`。
- `enter_worktree(create)` 成功。新分支 `test/win-native-wsl-20261206-r2`，start_ref=`30d9f6c2d8772d5c6c62c84c029479f377ea7897`，`include_uncommitted=false`。
- 新目录 `.astrion/worktrees/test-win-native-wsl-20261206-r2-346f0aea`。这是 B 的 Windows 原生后端运行产品 Git 创建路径；未调用 WSL `git worktree add`。
- WSL 的 `/usr/bin/git` 2.47.3 在新树成功执行 `rev-parse --show-toplevel`、`branch --show-current`、`status --porcelain=v1`、`rev-parse --git-dir`、`rev-parse HEAD`、`diff --exit-code` 和 `log -1 --format=%H`，命令均退出 0。

实际关键输出：

```text
.git:
gitdir: ../../../.git/worktrees/test-win-native-wsl-20261206-r2-346f0aea

branch:
test/win-native-wsl-20261206-r2

HEAD:
30d9f6c2d8772d5c6c62c84c029479f377ea7897

status --porcelain=v1:
<empty>

native gitdir backlink:
E:/astrion/agent-Specialization/.astrion/worktrees/test-win-native-wsl-20261206-r2-346f0aea/.git

commondir:
../..
```

`exit_worktree` 成功返回 Windows 主目录 main / `4b6e9adf7e26df1d571e1f823a3872920958ccad`。断开连接后本地仍回到原修复工作树。

## 未通过/未执行

当前控制端冻结的工具定义将 enter 的 branch_name 与 directory 都声明为必填字符串，无法表达只填其中一个。空 directory 仍是存在的字段，目标端按契约拒绝。主侧误进行了七次带有相同互斥字段的调用，均在执行前拒绝，无目标树改动。不能把本轮称为重入验收通过。

未独立运行 Windows git.exe inspect，也未测旧指针迁移、只读/plan 不迁移；本轮通过结论限于 Windows 产品原生创建和 WSL Git 实读。此前本地模块回归不能替代这些剩余 Windows 实测。

独立临时仓库的完整 Runner E2E 有现成入口 `test/2026-12-02_AstrionRemote/runner_host_git_disconnect_e2e.py --keep`，但当前远程命令运行在禁用 interop 的 WSL，不能启动 Windows 原生测试程序。因此本轮直接通过产品入口在共享仓库新增一棵干净测试树，没有进入旧测试树，没有改共享配置。新树和分支保留，未清理。

Windows 原始回执位于目标机 `cache/astrion-win-native-wsl-20261206-r2/RESULT.md`。本文件依据本轮工具返回转录，便于在 Mac 本地查阅，不将目标文件伪装成本地文件。

Windows 当前包用于本轮工作树验证；本次新写的 file 外链资源修复尚未部署至 Windows，需 B 的新 Rust Host 与 Electron 才能实测。

## 同步 main 后的源码状态

用户随后指出 main 已有 enter 修复。已核对并同步提交 `0d0d406c6481f613cd0b583a400422d3d2f450a5`：工具 Schema 分别声明按分支、按路径和二者同时提供；同时提供时要求目录当前分支相符。连同分支名解析、main 原有两项回归、AGENTS、契约和主子提示词一起同步。

当前分支已将 Worktree 拆成 core.rs，所以将 main 的 mod.rs 行为接入 core.rs，并保留当前分支的可写切换指针迁移和远程共享目录检查；远程同时提供分支/目录也要先通过共享范围校验。该同步只改源码，不会改写本会话已冻结的系统提示词或正在运行的 A/B 程序。

`verify_windows_native.ps1` 是针对本轮新树准备的原生 Git 只读核验脚本，会把结果另存为新 JSON 回执；当前 Mac 没有 PowerShell，脚本尚未执行，不能将其视为验收通过。Windows 重入和旧树迁移仍需在更新程序后补做。
