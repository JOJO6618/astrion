# Dream 回归与实机证据

所有测试由主智能体编写，使用独立工作区、配置、数据与合成本地 HTTP 模型，不调用真实供应商，不使用用户正式历史或凭据。

## Rust 完整专项

```sh
cargo test --locked --offline --manifest-path backend-rust/Cargo.toml -p astrion-headless --lib dream::tests
```

2026-12-09 最新完整结果24 passed，0 failed（1.28s），包括原有全部23项，包括真实只读沙箱工具循环与不继承账号额外路径授权的策略测试。此前目标模式 `goal_interaction_denied` 和外层沙箱限制是历史过程，用户关闭目标模式并授权后已解除，不再列为当前阻塞。

原23项覆盖整对话40,000字符分组、来源与当前Chat分支、旧消息编辑、增量游标、部分报告、失败补缺、稳定投递、断点恢复、空闲与夜间失败节流、所选模型→低档→全局默认的本地HTTP回退、Responses缓存身份。筛选范围可能与Asta交叉，不简单相加。

新增 `asta_handoff.rs` 通过真实Dream投递、Asta生命周期及生产Agent工具循环验证：Asta关闭时不消费报告，重开后用内部只读沙箱实际读取报告，显式发一条用户回复，隐藏内部final，相同delivery不重复消费。最新执行结果以 `cache/dream-full-access-tests.log` 和实施记录为准。

## 真实Chrome设置页

```sh
npm run build
node test/2026-12-09_Dream/settings_page.cjs
```

脚本构建最新Rust后端，自己启动随机回环端口的Host与全新Chrome context，先核对工作区确实属于fixture再操作。两套fixture分别验证跳过历史和14天回顾，同时覆盖默认7天、Esc取消、关闭重开、时间校验、04:30保存、两个模型选择、Chat/工作区来源与刷新持久。

最新三主题有效证据：

- 跳过历史：`ui-run-ITzKP1/`。
- 回顾14天：`ui-run-MUQFnd/`。
- 每次通过真实 `/api/personalization` 保存主题，刷新后断言html/body主题与实际背景色，保存 `themes.json`。不只改本地缓存或截图文件名。

真实页面曾发现 `actor/poses.ts` 漏导入 `ASTA_SHADERS` 导致设置页无法挂载，已修复并构建、复验通过。模型下拉定位限定到当前具名dialog，避免过渡期退出DOM造成严格定位冲突；此处为夹具修正。

脚本保留截图、失败原文、控制台和自有pid/origin，只结束自己创建的Host和Chrome。测试截图用于复核，不代替用户最终视觉认可。没有真实过夜、系统睡眠唤醒或供应商端到端验收的结论。
