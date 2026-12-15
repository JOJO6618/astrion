# Windows 心跳共享内存回归

## 实测结果

2026-12-15 在 Windows x64 的 Electron 35.7.5 上，使用两个独立的隐藏渲染进程分别加载 `fc4eacd4` 和修复工作树的 `socket.ts`。`windows.cjs` 将完整模块转译后放进隔离页面，使用真实 `fetch`、定时器和本地合成 API。它没有加载完整 Astrion 客户端，不访问现有会话。原始记录见 [verified.json](verified.json)。

| 2 MiB 已提交共享节句柄数 | 起始 | 连续 64 次心跳 | 强制 GC 后 | 再按默认定时器运行 9 次 |
|---|---:|---:|---:|---:|
| 基线 | 0 | 64 | 64 | 73 |
| 修复后 | 0 | 0 | 0 | 0 |

后 9 次依次返回 3 次 HTTP 200、4 次 503、2 次 200。两组均在第 6 次进入断线状态，第 8 次恢复。计数按单进程的节句柄统计，不等同于物理内存大小。本次验证覆盖心跳，未做整机长时间负载测试。

## 重跑

从仓库根目录运行。Node 回归测试使用项目 TypeScript 及现有快照测试工具。

```sh
node --test test/2026-12-15_WinCommit_02/response_body.test.cjs test/2026-10-07_运行对话快照/task_polling_tests.cjs test/2026-10-07_运行对话快照/entry_ownership_tests.cjs
```

Windows 对照需要本地可读取提交 `fc4eacd4`、安装项目依赖、Electron 35.7.5 和 64 位 Python 3，且 `python` 在 PATH 中。以下命令从主仓根运行。如果工作树复用主仓的桌面依赖，将 Electron 路径改为主仓对应的路径即可。

```powershell
node -e "const cp=require('node:child_process');const r=cp.spawnSync('desktop-electron/node_modules/electron/dist/electron.exe',['test/2026-12-15_WinCommit_02/windows.cjs'],{encoding:'utf8',timeout:108000,windowsHide:true});console.log(r.stdout);console.error(r.stderr);process.exitCode=r.status??1"
```

`sample.py` 复用原排查的 Windows 计数方法。回归只对测试进程查询共享节属性和大小，不映射节内容。Electron 配置保存在本目录的 `profile-*` 临时目录内，Git 忽略这些目录。测试打印本轮结果，不覆盖存档。其他 Electron 版本可能改变缓冲区大小和基线行为，需单独核实。
