# 运行中对话的增量同步与掉帧回归

## 功能测试

从 `mobile/` 执行。

```sh
flutter test --no-pub --concurrency=1 -r expanded ../test/2026-12-28_MobileRunningOpen/
```

- `reuse_test.dart` 覆盖旧 Host 等长编辑，v2 增补、改序、删除，工具配对和并行结果独立失效，别名、生命周期、Chat 版本及分支，历史分组、实时块复用，混合事件批次的原子性和游标缺口。
- `polling_test.dart` 使用正式 `Conversations`、`PhoneHome` 和行组件。用虚拟时钟验证无变化时仍持续推进轮询，有效更新只重建需要变化的行。强制同步覆盖提交、断档和审批。用独立临时目录和合成数据检查历史与实时文件的保存次数、失败后保留旧记录和离开时重试。平台加密通道在该文件计数用例中使用测试替身，iOS 模拟器则走实际实现。

## 模拟器性能对照

`simulator_probe.dart` 是仅用于模拟器的独立入口。`simulator_host.dart` 在采样前生成响应，按正式客户端 128 KiB 阈值决定是否将 JSON 解码交给 isolate。没有真实用户数据，未访问外部服务。为避免干扰真机包或其他测试，请用单独的模拟器和构建输出。从 `mobile/` 执行，先设定测试专用的 `SIMULATOR_ID`。

```sh
set -eu
suite="$PWD/../test/2026-12-28_MobileRunningOpen"
out="$PWD/build/live-opening-probe"
xcodebuild -workspace ios/Runner.xcworkspace -scheme Runner -configuration Debug \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -derivedDataPath "$out" \
  FLUTTER_BUILD_MODE=debug FLUTTER_TARGET="$suite/simulator_probe.dart" build
xcrun simctl install "$SIMULATOR_ID" "$out/Build/Products/Debug-iphonesimulator/Runner.app"
xcrun simctl launch "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile
sandbox=$(xcrun simctl get_app_container "$SIMULATOR_ID" com.cyjai.astrion.astrionMobile data)
tail -1 "$sandbox/tmp/running-27.jsonl"
```

等待末行的 `done` 为 `true`，读取 `tmp/running-27.jsonl`。`error` 或工具标签未推进均视为无效。此入口不能用于发布。发布必须使用 `lib/main.dart`。

2026-12-28 在独立 iPhone 15 Pro Max、iOS 26.2 模拟器测量。三轮各 12 组，头两组预热。`before` 从构建 27 的开发副本中仅撤回本次性能改动。`after` 在同一基线上应用改动。`final` 用打包前合并了并行修订的 `lib`，与构建 28 归档输入核对一致。每次使用新对话标识，直接调用打开对话的控制器，按 30 ms 合成响应延迟执行。未模拟侧栏手势或公网延迟。

## 测量结果

下表记录每次打开后 3 秒的工具更新。2 轮和 65 轮两组均含 96 个工具结果，总历史约 1 MiB。`intent` 表示连续工具意图事件，`snapshot` 每批都强制推进提交边界，让手机重新取得正式快照，v2 验证历史未变。

| 场景 | 改前同步处理 | 同基线改后 | 最终代码 | 改前 / 最终超过 40 ms 的引擎帧间隔 | 改前 / 最终列表重建 | 最终有效更新数 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 2 轮，工具意图 | 43.991 ms | 0.506 ms | 0.556 ms | 10 / 0 | 10 / 0 | 13 |
| 65 轮，工具意图 | 43.000 ms | 0.664 ms | 0.551 ms | 10 / 0 | 10 / 0 | 13 |
| 2 轮，强制快照 | 42.276 ms | 0.527 ms | 0.602 ms | 10 / 0 | 10 / 0 | 12 |
| 65 轮，强制快照 | 41.487 ms | 0.612 ms | 0.564 ms | 10 / 0 | 10 / 0 | 12 |

连续工具意图组的快照请求从 11 次降到 1 次，包含首次打开。两组空轮询原先各重建列表和输入栏 13 次，最终仍发起 14 次任务轮询，没有重复重建。模拟旧 Host、32 个工具结果时，连续工具意图组的总返回数据由 4,091,656 字节降至 345,784 字节。需要强制同步时旧 Host 仍返回完整正文。

`processUs` 从测试响应解码完成计至模型状态通知界面，排除第一次加载，取有通知样本的中位项。该时间不含传输、解码和最终绘制。`above40` 按相邻 `FrameTiming.vsyncStart` 差值统计，额外持续请求帧，去掉首屏加载耗时和首 85 ms，截止到采样窗口末尾。`list`、`input` 统计同时段 `Transcript` 和 `Composer` 的构建，单行更新单独用组件测试验证。模拟器负载会波动，改前 65 轮静态样本曾出现单次较长间隔。以上数据只用于同场景机制对照，不能换算成真机帧率。

本地三轮原始记录位于 `output/Astrion-Remote-1.1.7/build-28/` 下的 `before.jsonl`、`after.jsonl`、`final.jsonl`。
