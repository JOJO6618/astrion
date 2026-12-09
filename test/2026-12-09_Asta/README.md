# Asta 回归与验收

全部生产代码与测试由主智能体编写。使用本目录独立工作区、数据、配置、合成凭据、本地回环模型，以及独立 Chrome/Electron profile；不使用用户模型凭据，不清正式历史，不启动沿用正式资料的用户脚本。

## 当前最终结果（2026-12-09）

| 范围 | 实际结果 | 证据 |
|---|---|---|
| Asta完整专项 | 57 passed，0 failed，12.64s | `cache/asta-final-complete.log` |
| Dream完整专项 | 24 passed，0 failed，1.40s | `cache/dream-final-tests.log` |
| 前端行为＋公共滚动 | 41 passed，0 failed | `cache/asta-card-answer-node-final.log` |
| Chat相关回归 | 56 passed，0 failed | `cache/asta-chat-python312.log` |
| Responses相关回归 | 21 passed，0 failed | `cache/asta-responses-regression.log` |
| retry相关回归 | 16 passed，0 failed | `cache/asta-retry-regression.log` |
| 正式前端构建 | TypeScript/stylelint/Vite通过，9.06s | `cache/asta-final-frontend.log` |
| Release后端 | locked/offline通过，3m13s | `cache/asta-release-final.log` |
| Chat完整Chrome页面 | 通过 | `ui-run-xU0MMa/` |
| Responses完整Chrome页面 | 通过 | `ui-run-fhuk19/` |
| 最终打包App本体 | 启动、空结束、慢流发送、输入栏、浏览器、原生通知show通过 | `electron-run-aozOiw/` |

筛选有交集，不将数量相加为独立用例总数。Chat广泛筛选含旧Python兼容夹具，需 `ASTRION_LEGACY_TEST_PYTHON=/opt/homebrew/bin/python3.12`；系统Python3.9不支持夹具中的Z后缀isoformat。这是测试解释器选择，不是产品运行依赖。

## 运行命令

```sh
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib asta_
node --test test/2026-10-30_流式思考与审批滚动/scroll.test.cjs test/2026-12-09_Asta/frontend.cjs test/2026-12-09_Asta/components.cjs test/2026-12-09_Asta/browser_download.cjs test/2026-12-09_Asta/desktop_notifications.cjs
node test/2026-12-09_Asta/ui_page.cjs
ASTRION_TEST_PROTOCOL=responses node test/2026-12-09_Asta/ui_page.cjs
ASTRION_TEST_APP="$PWD/desktop-electron/dist/asta-dream-test-revised/mac-arm64/Astrion.app" node test/2026-12-09_Asta/electron_page.cjs
node test/2026-12-09_Asta/packaged_app.cjs
```

OS沙箱与Chrome/Electron自动化需要允许其真实运行的宿主环境。脚本只结束自己启动的Host/浏览器，不按应用名杀进程。

## Rust覆盖

| 文件 | 覆盖 |
|---|---|
| `core.rs`、`welcome.rs` | SQLite timeline revision/顺序、真人原话、显式发送、首次欢迎、共享称呼/语言、关闭/重启 |
| `empty_final.rs` | 双协议真实Agent：文字＋同批实际读取图片、卡片＋正常空final成功；新输入首轮空final及失败卡片仍报错；不重试成功发送、不重复气泡 |
| `streaming.rs` | 双协议HTTP流暂停于done前：两条交错send已形成两个部分气泡，完成后同ID变sent且全文准确；断流保留片段并标interrupted |
| `card_batch.rs` | 同批介绍→卡片、介绍失败阻止后续卡、校验失败整批不执行 |
| `presentation.rs` | 类型/真实媒体/幂等、问答与即时card_message、真实计划CAS冲突/删除、内部材料能力、欢迎重试、run_command activity投影 |
| `dispatch.rs` | 跨根材料复制、字节与重复派工、关闭不停止普通目标、真实final与结果去重、忙时缺link、重启缺终态凭据 |
| `compression.rs`、`failed_loop.rs` | 四路并行barrier、磁盘断点、150k空闲/400k硬阈值、小窗口保护、工具结果跨阈值、01失败继续、不重复四路、普通压缩拒绝Asta、OpenCode身份 |
| `schedules.rs`、`busy_plans.rs`、`scheduler.rs`、`personal_plans.rs` | 个人计划schema/默认启用、owner恢复撤副作用、忙时消费等待与取消、owned取消、失败重试、queued恢复 |
| `children.rs`、`child_transport.rs` | 50槽位/等待者取消/获槽后预算、只读档、计划实例复用、不复活terminated、模型回退、Responses压缩后缓存身份 |
| `notifications.rs`、`browser_bridge.rs` | outbox事务/租约/ack/重启/关闭，HTTP错误/取消归属和成功不误取消 |

50并发夹具必须先等前50个HTTP请求实际到达，再创建child-50/51并确认waiting_for_slot后停止child-51；不能把创建顺序当作拿槽顺序。此前max=51失败来自停止了一个实际active实例、旧server handler仍计数，新等待者已补位；产品Semaphore无需修改。

计费旧夹具改为不可重试失败、断流后最终失败、502 Retry-After:0后成功、成功缺usage，保留“不向失败尝试记账”的断言；产品10秒传输重试规则不变。

命令activity用非法timeout在spawn前返回，仅证明投影；其他Dream交接用例中的真实sandbox cat读取才属于命令实跑。派工恢复构造持久窗口并重开Runtime，不冒称操作系统强杀测试。

## 前端、真实页面与卡片

- Pinia/deferred HTTP：history失败重试、代际失效、revision不回退、草稿/稳定ID、发送及问答、设置串行、browser scope、通知ack。回答mock使用真实契约：用户消息＋card_message；changes失败仍立即选中且保留草稿。
- Vue SFC真实setup/ref/watch：外观初始化/刷新不覆盖编辑/失败重试/关闭重开/保存快照，卡片刷新恢复和卸载保护；只在真实草稿变化或宽度变化时测量输入，running与snapshot不触发。
- `ui_layout.cjs`：三主题R18/padding10、32/R8发送钮、15/23 Iowan与系统壳字体；换行/末尾换行/删短/窄屏、边框聚焦不变。视口底等于输入框底，无mask/渐隐；慢流时保持locked与remain<2；输入增高推末条、读历史不拖动、wheel到底重锁。
- `ui_cards.cjs`：按用户 `_experiments/2026-12-09_Asta卡片demo/asta-cards.html` 验证R20/padding10/最大380/无边框阴影、气泡同色、40px操作行/R10、三主题层次、选项已答勾、五种卡片真实数据；截图将卡片居中，避免输入栏遮挡。
- `ui_extras.cjs`：真实图片/视频上传、Host文件选择、附件草稿刷新、发送后清空、助手图片灯箱/Esc、视频解码播放、文件芯片；计划启用原ID与持久enabled；设置/对话真实跳转；240条合成历史真实HTTP分页和virtua；更多菜单跨轮询保持。
- Asta无独立停止按钮或API；关闭内部取消main、直属子和browser资源。UI验证运行中仍可编辑发送引导，关闭后running=false，重开同conversation、同消息数、不重复欢迎。
- `electron_page.cjs`：指定最终App时不使用源码后端/资源覆盖。独立资料真实Asta标签、稳定browser_scope、慢流send/正常空结束、无stop、R18及锁定、正文链接进原生WebContentsView；后台outbox到真实Notification观察show。
- `packaged_app.cjs`：新App接受ASTRION_TEST_APP覆盖；验证内嵌Release、155个前端文件全哈希、壳源码、原生组件、arm64与签名。仅对临时Mach-O副本移除签名/归一签名导致的LINKEDIT容量，App原件保持严格签名校验。

动画短时真实WebGL采样接近60fps，不能推广至所有设备/姿态或GPU占用百分比。测试截图已复核，不代替用户视觉认可。没有真实供应商端到端、实际默认程序打开文件、真实过夜/睡眠唤醒、全平台结论；Dream8路与夜间压缩组合、完整权限跨根组合仍是既有专项边界，不能当成本轮已独立端到端覆盖。

完整实施记录 `review_output/asta-dream-implementation.md`。用户启动脚本与实际构建身份见 `output/asta-dream-test/`，该脚本沿用正式资料，**不用于自动冒烟**。
