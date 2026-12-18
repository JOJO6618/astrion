# 复现与数据核验

## 离线复算

解压到空目录，从包含 `test/` 的目录执行。Python 3.11 标准库即可。下面两条命令不操作桌面。

```bash
t=test/2026-12-18_后台菜单并发
python3.11 -B "$t/verify.py"
python3.11 -B "$t/matrix.py"
```

`verify.py` 校验存档中的数据、批次索引和候选补丁摘要，逐行核对样本分组、键盘、窗口、命令和并发计数。`matrix.py` 按同一规则复算逐项表。索引包含本次二进制的指纹，解压包不包含二进制，无法只用存档重新计算本机可执行文件指纹。`collect.py` 在原始实验工作区读取原始批次并对每个实测二进制做 SHA-256 比对。数据集固定，其他批次请分开导出。

## 构建条件

实机复现需要 macOS、Swift 6.2.4 的 Swift 5 语言模式、本机 Astrion 开发工作树及已构建的 `desktop-electron/.cache/computer-use/host` 和 `display`，并具备相应系统权限。图形测试使用经过授权的空闲桌面。测试会临时建立一个真实的前台空白窗，启动临时浏览器也可能发生应用切换。不要在有人打字或点击时运行。只做数据分析时跳过本节及以下步骤。

使用隔离的 Cua 源码副本，固定提交 `c41cbc0c629bcf7eafea959a6ed4919b9717eecf`，标签 `cua-driver-rs-v0.76.3`。需要保留同提交的 `libs/cua/skills`、`libs/images/sandbox-images.json`、`libs/cua/crates/cua-teleport/src/ux/targets.json` 等构建输入。Rust 锁文件 SHA-256 为 `76c650298510761f8d881ae12e2d3504c3a97aac58b7b9c4a383e3c01df0c8c4`。本机统一使用 `+stable` 1.98.1，未安装 Cua 指定的 1.97.1。源码只应用 [focus-v5.patch](focus-v5.patch) 即可得到候选版本。

下例在新的 Astrion 工作树根执行。将完整的 Cua 源码放在 `_experiments/cu-menu-matrix/shared-src`，官方程序放在 `_experiments/cu-mac/cua/CuaDriver.app/Contents/MacOS/cua-driver`。先准备固定依赖缓存。本例不修改已安装应用。

```bash
set -euo pipefail
t=test/2026-12-18_后台菜单并发
out=_experiments/cu-menu-matrix
src="$out/shared-src"
bash "$t/build-fixtures.sh" regular
git apply --check --directory="$src" "$t/focus-v5.patch"
git apply --directory="$src" "$t/focus-v5.patch"
export CARGO_BUILD_JOBS=5 CARGO_PROFILE_DEV_DEBUG=0
export CARGO_TARGET_DIR="$PWD/$out/build"
manifest="$src/libs/cua-driver/rust/Cargo.toml"
cargo +stable build --locked --offline --manifest-path "$manifest" -p cua-driver --bin cua-driver
cp -n "$CARGO_TARGET_DIR/debug/cua-driver" "$out/cua-shared"
for name in key_focus_guard menu_raise 'tools::click::tests' background_right_click; do
  cargo +stable test --locked --offline --manifest-path "$manifest" -p platform-macos --lib "$name" -- --test-threads=1
done
```

原始实验中两项后台右键测试在受限执行环境停滞，核对 `post_sink::Capture` 测试桩后，单独在宿主前台限时运行通过。主候选驱动共通过 15 项焦点、3 项菜单、25 项点击和 2 项后台右键测试。Astrion 技能格式校验、26 项 Node 集成及 2 项 Rust 工具测试也通过。`audit_sources.py` 在原始工作树中对固定源码归档和对应构建目录进行七组正反向及逐字节核验。

## 实测版本

| `version` | 构建条件 |
|---|---|
| `official` | 官方发行版。启动时强制核对 SHA-256 |
| `base` | 同工具链、未打补丁的上游源码，用于同构建配置对照 |
| `fast` | 第三版 `scoped-focus.patch` |
| `wide` | 第三版再加 `fixture-only.patch`，仅自建夹具。`--control` 保留原始归还时序 |
| `final` / `probe` | 第四版在第三版或夹具版上试过 `context-settle.patch`。实验名沿用原始记录，额外等待没有消除慢路径，不随第五版应用 |
| `shared` | 第五版主补丁。等价于第三版叠加 `pixel-routes.patch` |
| `lab5` | 第五版后单独添加 `fixture-only.patch`，仅供自建程序的三个标识控件诊断 |

候选驱动通过 `CUA_LAB_CONTEXT_DISPLAY` 绑定显示器 ID 与随机序列号。测试入口在建立独立虚拟屏后、启动驱动前设置。物理屏对照会移除此参数。不要把测试变量写入全局环境。诊断版本只用合成程序，禁止作为桌面端驱动。`trace-before.txt` 和 `trace-after.txt` 是额外仪器化构建的事件顺序，仅用于路径排查，不加入统计。

## 图形样本

`build-fixtures.sh regular` 使用 `fixture-variants.patch`，只有 `bar.*` 使用常规应用菜单栏，额外核对弹出按钮第一响应者和组合框文字。早期 `n2` 的 `bar.ax` 用 accessory，未确认展开。`bar-regular`、`bar-official`、`bar5-*` 已改用常规应用。`system-click.patch` 只在测试副本上设置单击状态、40 毫秒按下时长并返回失败行号。`KeySample` 从后期双探针批次开始启用。启动每批请指定尚未存在的记录名。

```bash
python3.11 -B "$t/recheck.py" run-a official native
python3.11 -B "$t/recheck.py" run-b shared native
python3.11 -B "$t/recheck.py" run-c shared pixel-system
python3.11 -B "$t/recheck.py" run-d shared guard --physical
python3.11 -B "$t/batch.py" run-e official native choose bar.ax bar.invoke
python3.11 -B "$t/batch.py" run-f official native idle popup.space popup.value combo.value
```

`choose` 只执行夹具中的合成命令，`idle` 观察，`system` 在空白测试窗做系统合成点击。启动后权限、窗口或用户活动不符时中止。`recheck.py` 中列出了其他命名组。页面组需要指定版本的 Chrome 或工作树内的 Electron，使用独立临时资料。`color.point` 可能留下独立的色板，宿主会因窗口集合变化拒绝退出。先核查测试进程、启动参数中的临时资料、本地页面、原窗口与色板的窗口号和层级，再正常退出该测试实例。禁止批量关闭应用。

Word 组限单独实例，仅打开 `build-fixtures.sh` 复制的合成 `MenuLab417.rtf`。文件 SHA-256 为 `7e283270d7913dff79187d9b819f77d745fbae54b380dda950ef72aedbb9bdd1`。`WordProbe` 检查 AXDocument 和窗口号，`placed` 核对位置并恢复，`suite.py` 对已知附属面板定向取消。只打开和观察，不选择格式。退出前核对实例、唯一文档实际路径、摘要、原位置和无额外对话框。核对原工作窗口与显示器是否恢复。未知窗口或保存提示需要重新观察，不能强退或重发全局输入。
