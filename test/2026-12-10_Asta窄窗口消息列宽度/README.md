# Asta 窄窗口消息列宽度

## 问题

Asta 页面在窄窗口（形象回到顶部，宽度 < 720 且高度 < 640，或浏览器面板打开）时，消息列 `.asta-flow` 比输入栏 `.asta-compose` 左右各宽出几像素。宽窗口（形象停靠右侧）正常。

## 根因

`static/src/styles/components/chat/_chat-area.scss` 里 `@media (max-width: 768px)` 的移动端规则用 `padding-left/right: 12px !important` 覆盖所有 `.messages-area`。Asta 复用 `.messages-area` 作为滚动容器，它的左右内边距本应和 footer 输入栏一致：

| 宽度 | 滚动容器（修复前） | 输入栏 | 每侧偏差 |
|---|---|---|---|
| ≤ 600 | 12px（被全局覆盖，Asta 自己的 14px 失效） | 14px | 2px |
| 601–768 | 12px | 24px | 12px |
| ≥ 769 | 24px | 24px | 0 |

## 修复

全局移动端规则改为 `.messages-area:not(.asta-scroll)`，Asta 页面保留自己的 24px / ≤600px 14px 内边距。

## 运行

```sh
npx vite build   # 需要最新 static/dist
node test/2026-12-10_Asta窄窗口消息列宽度/rail_width.cjs
```

需要宿主环境（Playwright 启动 Chrome、启动 `backend-rust/target/debug/astrion-headless`），受限沙箱内 Chrome 启动会 SIGABRT。

脚本使用独立临时工作区、数据目录与本地回环模型夹具，测量 390/480/540/600/601/640/700/719/760/900/1280 共 11 个视口，断言 `.asta-flow` 与 `.asta-compose` 左右边缘偏差 ≤ 0.5px，证据写入 `run-*/rail-width.json`。

## 结果（2026-12-10）

修复前：≤600 每侧 +2px，601–760 每侧 +12px。修复后 11 个视口全部 0.00px，`run-kO1sZi/rail-width.json` 为证据。
