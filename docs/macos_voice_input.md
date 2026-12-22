# macOS 桌面语音输入

## 使用

Agent、Chat、Asta 和 Quick Chat 共用听写控件。点击发送按钮左侧的麦克风，或在应用内长按 Fn 350 毫秒。首次使用先允许语音识别和麦克风。若系统授权窗口打断了长按，授权完成后重新按住即可。macOS 可能占用 Fn，可在「设置 → 语音」改用其他按键。

- 点击勾号、按 Enter 或松开长按键，等待系统定稿后替换录音开始时的选区。没有选区时插入光标处。发送由用户另行操作，运行中的 Agent 仍可接收普通引导。
- 点击叉号或按 Esc 放弃本次听写并恢复选区。切换对话、隐藏视图、关闭快捷窗、禁用语音或更改语音设置会取消录音。
- 单次最多 60 秒，从设备开始采集时计时。停止后先释放麦克风，最多等 12 秒定稿。超时或识别异常时提示错误，并尽量保留已识别的文字供检查。

## 权限与数据

仅 macOS 的两套顶层 preload 暴露 `window.astrionSpeech`。设置页 `/settings/voice` 仅在 macOS 桌面壳出现。偏好保存在 Electron `userData` 下的 `speech.json`，默认启用、跟随系统语言、仅本机识别、长按 Fn。

进入设置只查询权限。用户可以对尚未决定的语音识别和麦克风分别点击「请求授权」。原生请求只针对所选服务，不启动听写。拒绝后提供对应的系统设置入口，受限或已允许时不显示申请按钮。返回页面时复查。麦克风与语音识别的拒绝和受限枚举值顺序相反。

强化运行时下主应用必须带 `com.apple.security.device.audio-input`。正式 macOS 构建使用 `desktop-electron/build/entitlements.mac.plist`，签名后由 `scripts/check_mac_permissions.cjs` 校验实际签名、两项用途说明及原生资源。以未启用强化运行时的本地调试包测试不能覆盖此项。`node --test test/2026-12-20_macOS系统授权/*.test.mjs` 验证授权分流及签名样本，不改用户权限。

默认设置 `requiresOnDeviceRecognition = true`，所选语言的本机能力不可用时直接报错。用户关闭「仅在本机识别」后由 macOS 决定是否将音频发给 Apple。Astrion 不把音频写入文件或发送到 Rust 后端。已插入的文字遵循原有草稿与发送规则。

## 实现与边界

- `desktop-electron/native/speech/` 使用 `SFSpeechRecognizer`、`AVAudioEngine` 和应用本地 `NSEvent`。Fn 仅处理键码 63 的标志变更。`AudioCapture.m` 在音频设备调用处处理 Objective-C 异常。原生事件经 Node-API 返回主进程，只传文字、音量和状态。
- Apple Speech 在停顿后可能重新从空白开始报告当前段，最终结果也可能只包含最后一句。`Transcript.swift` 结合阶段元数据、可信时间、静音和文本关系判断回改、追加或累计全文。不要用最后一次回调直接替换整段。
- `desktop-electron/src/speech/` 验证受管视图、窗口来源、主 frame、路由及发起录音时的焦点。进程只允许一个录音所有者，主进程内部 UUID 与页面 ID 分开，权限回调和识别结果都要核对归属。仅设置页可修改偏好。
- `useVoiceInput.ts` 管理键盘、计时和生命周期。临时文字由 `VoicePreview` 独立显示。`richTextTarget.ts` 使用原文档选区提交一次 ProseMirror 事务，`textareaTarget` 在提交前比对草稿。原文档已经改变时跳过写回。

## 本地验证

在仓库根目录执行以下命令。`build:quick-native` 会同时编译 arm64 和 x86_64 的 `speech.node`，随 macOS 应用放入 `Contents/Resources`。目录包的应用架构取决于构建机。

```bash
node --test test/2026-12-17_macOS原生语音输入/*.test.mjs
node desktop-electron/scripts/build_speech.mjs
swiftc -swift-version 5 -module-cache-path "$PWD/desktop-electron/.cache/speech-modules" \
  desktop-electron/native/speech/Transcript.swift test/2026-12-16_AppleSpeech停顿/Regression.swift \
  -o desktop-electron/.cache/speech-regression
desktop-electron/.cache/speech-regression
npm --prefix desktop-electron run build:rust:app
desktop-electron/node_modules/.bin/electron test/2026-12-17_macOS原生语音输入/electron.cjs
desktop-electron/node_modules/.bin/electron test/2026-12-17_macOS原生语音输入/quick-renderer.cjs
```

两项 Electron 测试使用独立临时目录，不启动后端或麦克风。第一项验证两套 preload、语言查询、偏好同步和来源隔离，拒绝终端页面时预期出现 `Untrusted speech sender`。第二项加载目录包中的 Quick Chat 页面和 preload，用合成事件验证预览、取消、确认与防误发。可选的 `bash test/2026-12-16_AppleSpeech停顿/build-probe.sh` 构建单独的合成音频回放程序。

使用含 `NSSpeechRecognitionUsageDescription` 和 `NSMicrophoneUsageDescription` 的目录包验收。裸 Electron 开发壳缺少声明时会拒绝录音。退出原 Astrion 后再启动同数据目录的验收包。分别在 Apple Silicon 和 Intel Mac 上实测首次授权、真实 Fn、长停顿、拔掉输入设备、切换窗口、运行中引导和三主题显示。
