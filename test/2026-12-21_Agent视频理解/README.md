# Agent 视频理解回归

在仓库根目录运行 `cargo test --locked --manifest-path backend-rust/Cargo.toml --lib video_` 验证模型能力、普通工具定义、路径通知、图文混发和分页。

以下测试用本机 FFmpeg 生成合成样片。模拟服务仅监听回环地址，不使用真实订阅或发送外部请求。

```bash
sample=$(mktemp -d)
ffmpeg -n -v error -f lavfi -i 'testsrc2=size=1280x720:rate=24:duration=8' -f lavfi -i 'sine=frequency=660:sample_rate=16000:duration=8' -c:v libx264 -preset fast -c:a aac -movflags +faststart "$sample/clip.mp4"
ASTRION_TEST_VIDEO="$sample/clip.mp4" cargo test --locked --manifest-path backend-rust/Cargo.toml --lib video_ -- --include-ignored
```

实片断言覆盖元数据、拒绝越界路径、两页帧数和音频、缓存副本、切换模型时的隔离。HTTP 用例启动真实 Agent 任务和模拟 Responses 服务，检查首轮路径、工具定义、后续调用 ID 及图片和音频回执。将相同的 Rust 测试可执行文件放入已装配的临时 `runtime/rust`，与 `video-tools` 并列运行 `video_ --include-ignored`，可验证发行版的解码器查找和能力，测试文件不得随产品发布。

## 随包解码检查

将 `ASTRION_TEST_VIDEO_TOOLS` 指向打包后的 `runtime/rust/video-tools`，或构建脚本最后打印的 `bin` 目录。未指定时以下六项会跳过。生成样片的系统 FFmpeg 需要 libx264、libx265、libvpx、libsvtav1、mpeg4 及 AAC 编码器。读取样片只使用指定目录的二进制，通过文件句柄验证元数据、PNG 尺寸和 H.264 样片中的音频。每个目标架构分别执行，Apple Silicon 上的 x64 运行需要 Rosetta。

```bash
node desktop-electron/scripts/build_video_tools.mjs x64
ASTRION_TEST_VIDEO_TOOLS="$(node desktop-electron/scripts/build_video_tools.mjs x64 | tail -1)" node --test test/2026-12-21_Agent视频理解/desktop_codecs.test.mjs
```
