# 消息来源与工具媒体回归

在当前工作树根目录执行。测试使用临时合成项目和本机回环模型服务，不需要真实提供商凭据。

```bash
cargo test --locked --manifest-path backend-rust/Cargo.toml --lib origins_
cargo test --locked --manifest-path backend-rust/Cargo.toml --test responses_contract
```

`origins_http_tool_roles_replay_and_manual_refresh` 分别启动 Chat Completions 和 Responses。Chat 同一批读取直传视频与图片，核对工具 ID、内容字节和角色。两种协议都删除原文件、恢复对话、修改项目规范并执行真实手动压缩，验证压缩前后内容的冻结和刷新。未指定样片时只验证直传字节封装。若需实际解码和完整 MP4 测试，可在仓库根执行以下命令。

```bash
sample=$(mktemp -d)
ffmpeg -n -v error -f lavfi -i 'testsrc2=size=1280x720:rate=24:duration=8' -f lavfi -i 'sine=frequency=660:sample_rate=16000:duration=8' -c:v libx264 -preset fast -c:a aac -movflags +faststart "$sample/clip.mp4"
ASTRION_TEST_VIDEO="$sample/clip.mp4" cargo test --locked --manifest-path backend-rust/Cargo.toml --lib -- origins_ video_ --include-ignored
```

其他用例覆盖 XML 闭合符与属性转义、真人引导、审核续工来源、旧格式无配对回执、浅压缩事务回滚、MCP 及截图的按调用回放。聚合浏览器、子任务与远程引用使用合成记录，不代表真实设备验收。第三方接口是否接受多模态 tool 取决于该接口，不将工具媒体降级成 user。
