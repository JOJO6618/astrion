# 发送附件、置顶和末尾新建回归

从手机工作树根目录运行。测试仅使用隔离的对话、模拟存储和本地合成视频，保留当前设备配对和真实对话。

## 手机

```sh
(cd mobile && flutter test --no-pub ../test/2026-12-29_MobileAttachmentsAndPins/ ../test/2026-12-27_MobileConversationDisplay/projection_test.dart)
```

专项用例核对关闭 Chat 后跨工作区同编号的置顶、打开 Chat 正文时不请求普通列表、双向空白页草稿和问候、本机开关的旧设置兼容、首次展开前的本地读取、视频缩略图和时长复用、图片同步方块、回拖取消以及运行中对话的真实滚动手势。目录压力用例用 72 个其他工作区、25 份其他会话预览，核对目录 67 份、预览 20 份和一个索引，保护当前会话、Chat 及置顶。

## 桌面与 Host

```sh
node --test test/2026-12-29_MobileAttachmentsAndPins/desktop_video.test.mjs
sample=$(mktemp -d)
ffmpeg -n -v error -f lavfi -i 'testsrc2=size=1280x720:rate=24:duration=8' -f lavfi -i 'anullsrc=channel_layout=mono:sample_rate=16000:d=8' -vf 'drawbox=enable=lt(t\,1):x=0:y=0:w=iw:h=ih:color=black:t=fill' -c:v libx264 -preset ultrafast -c:a aac -movflags +faststart "$sample/clip.mp4"
ASTRION_TEST_VIDEO="$sample/clip.mp4" cargo test --locked --offline --manifest-path backend-rust/Cargo.toml --lib -- video_ chat_mode::tests::http_routes_read_edit_and_run_tasks pinned_chat_metadata --include-ignored
```

Vue 测试在内存渲染器中加载真实组件，检查可见性、请求头、时长、播放触发和切换源后的资源释放。Rust 测试校验 8 秒视频的首秒全黑时 JPEG 仍含亮像素，文件句柄和媒体字节返回同样规格，原件范围响应保持 206，普通文件不接受取帧。Chat HTTP 测试检查元数据只返回编号与标题，缺失记录返回 404。

## 设备验收

1. 同一配对电脑分别置顶 Chat、Agent。关闭手机「显示 Chat 模式」，退出重开并立即打开侧栏。检查普通聊天分组隐藏，置顶 Chat 标题与状态仍显示，点开正文后可以正常回复。
2. 查看多图历史时限制带宽，检查图片占位与加载后等宽等高。通过相册和文件各发送一个视频，检查选中、发送回执、重新打开、点击播放和拖动进度。历史视频封面和仅标题读取需要更新 Host。
3. 在长、短和运行中对话上分别轻拖、越线回退、松手、快速甩到末尾。检查原对话继续运行，新页键盘和输入栏联动。空白页、Asta、工具内部滚动不触发。

## HTTPS Relay 隔离联调

先构建相同源码的调试 Host，准备好 `astrion-relay` 与 `static/dist`。沿用上面的合成视频，运行以下命令。已有 Relay 二进制位于其他位置时，可用 `ASTRION_RELAY_BIN` 指定。

```sh
cargo build --locked --offline --manifest-path backend-rust/Cargo.toml --bin astrion-headless
ASTRION_HEADLESS_BIN="$PWD/backend-rust/target/debug/astrion-headless" ASTRION_TEST_VIDEO="$sample/clip.mp4" python3 -B test/2026-12-27_MobileRemote/run_relay.py --flutter test/2026-12-29_MobileAttachmentsAndPins/relay_test.dart
```

临时环境中依次验证 Chat、Agent 工作区上传、Asta 的 JPEG 封面和首个 1024 字节范围。Agent 文件上传不会建立任何对话，借此验证 Asta 在没有 Agent 历史时也能第一次上传。随后用本地模拟模型创建 Chat，置顶、隐藏普通 Chat、重新读取标题、打开消息并取消置顶。测试时只使用临时配对身份。
