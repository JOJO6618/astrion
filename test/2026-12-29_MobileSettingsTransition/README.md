# iOS 设置子页转场

`transition_probe.dart` 使用合成主界面和本地偏好数据，不连接电脑。`top` 调用原生菜单关闭后的设置动作，`sidebar` 调用侧栏打开动作后触发齿轮。两条路径都使用真实的设置导航、个性化列表和 UIKit 开关。这里不检查 UIKit 菜单本身的收起动画。

## 复测

在 `mobile/` 下使用已启动的专用 iPhone 15 Pro Max 模拟器，环境变量 `SIMULATOR_ID` 指定该模拟器。只在测试模拟器上安装这个合成入口。

```sh
suite="$PWD/../test/2026-12-29_MobileSettingsTransition"
xcodebuild -workspace ios/Runner.xcworkspace -scheme Runner -configuration Debug \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" -derivedDataPath "$PWD/build/settings-simulator" \
  FLUTTER_TARGET="$suite/transition_probe.dart" FLUTTER_BUILD_MODE=debug build
xcrun simctl install "$SIMULATOR_ID" build/settings-simulator/Build/Products/Debug-iphonesimulator/Runner.app
python3 -B "$suite/measure.py" "$SIMULATOR_ID" top
python3 -B "$suite/measure.py" "$SIMULATOR_ID" sidebar
```

使用 Python 3 和 Pillow 读取最终合成画面。浅色、1290 × 2796 像素，横向转场放慢 12 倍。测量区域为 x 78–1211、y 560–2379，避开固定按钮和输入栏上沿以下的残留文字。两页都使用深色文字、白色行背景与绿色开关。对每个方向至少取四个样本，每个样本须有超过 18000 个深色像素和超过 100 万个白色像素。停稳时另外检查原生开关。其他大小或主题需要重新标定。真实的展开时长、平移位置和手势由 `../2026-12-28_MobileAttachmentMotion/settings_motion_test.dart` 单独检查。

## 2026-12-29 记录

表内数字为正文区域完全空白的采样帧数 / 转场采样帧数。采样间隔受模拟器和图像读取速度影响，不能推算真机丢帧比例。

| 变体 | 顶栏进入 | 顶栏返回 | 侧栏进入 | 侧栏返回 |
| --- | --- | --- | --- | --- |
| 原有每页独立合成，500 ms | 4/15 | 5/16 | 6/15 | 5/16 |
| 跨页统一提交开关，500 ms | 0/16 | 0/16 | 0/16 | 0/16 |
| 构建 39，进入 280 ms，返回 500 ms | 0/7 | 0/14 | 0/8 | 0/14 |

修订前停稳后文字恢复，转场中可见原生开关和最底几行文字。原速对照只调整跨页合成与裁切，保留底层玻璃。构建 39 采样的正文深色像素最低为 25279。结果支持统一跨页合成可以消除该复现场景中的空白，无法据此确定引擎内部原因或真机主观速度。

### 构建 40

展开、点击返回共用 280 毫秒。模拟器探针通过左上返回键的回调退出子页。顶栏和侧栏各采到进入 8 帧、返回 7 帧，均无正文空白。Flutter 测试通过点击按钮核对 140 毫秒时动画进度为 0.5、280 毫秒时上一页位置恢复。路由卸载在动画结束后单独检查，另走一次侧滑返回。
