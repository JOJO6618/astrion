# Astrion Remote 手机访问与设备配对

手机和普通浏览器可以登录自建 Relay，从设备列表打开已配对电脑上的 Astrion。模型请求、对话、任务及审批仍由这台电脑的 Host 处理。网页请求和响应经过 Relay，部署者需要信任这台中转服务器。

## 部署 Relay

准备一个固定域名，例如 `relay.example.com`，将它解析到 HTTPS 反向代理，安装该域名的证书。所有电脑共用这个域名和端口。用户在 `https://relay.example.com/` 登录，从设备列表进入 `https://relay.example.com/d/<设备 ID>/`。更换 Relay 域名会影响已有通行密钥和设备配对。

下载并解压适合服务器的 Relay 包（Linux x86_64 或 macOS Apple Silicon）。首次部署时运行下面两条命令，`bootstrap` 会输出 15 分钟内有效的首位管理员邀请码。升级已有实例时，仅用新程序运行 `serve`，沿用原 HTTPS 来源、端口和原数据目录。账号、注册关系、配对公钥都保存在该目录，Unix 权限为 `0700`。

```sh
./astrion-relay bootstrap ./relay-data
./astrion-relay serve ./relay-data https://relay.example.com 8142
```

自行编译时，在装有 Rust 和 OpenSSL 开发库的机器上，从仓库根目录执行 `cargo build --locked --release --manifest-path backend-rust/Cargo.toml -p astrion-relay`，然后进入 `backend-rust/target/release/` 运行上述命令。

Relay 监听 `127.0.0.1:8142`。在已有 nginx 的 HTTPS `server` 中加入以下配置，证书路径按部署填写。保留原始 Host 头，包括自定义 HTTPS 端口。单次网页正文上限为 16 MiB，设备回包使用 Base64 编码，反向代理应给编码后的请求留出空间。

```nginx
server_name relay.example.com;
client_max_body_size 24m;
location / {
    proxy_pass http://127.0.0.1:8142;
    proxy_http_version 1.1;
    proxy_set_header Host $http_host;
    proxy_read_timeout 60s;
}
```

在 Relay 首页点击「使用邀请码注册」，选择密码或通行密钥。管理员可继续签发有效期 24 小时的注册邀请码。账号和凭据归该 Relay 管理。

### Android 应用内的通行密钥

密码和普通浏览器的通行密钥可以直接使用。若要让 Android 应用内的通行密钥关联这个域名，部署者可以在 Relay 服务环境中设置 `ASTRION_REMOTE_ANDROID_CERT_SHA256`，取值为所分发 APK 签名证书的 SHA-256 指纹，可使用连续十六进制或冒号分隔格式。用 Android SDK 的 `apksigner verify --print-certs <APK>` 可核对指纹。重启 Relay 后，访问 `https://relay.example.com/.well-known/assetlinks.json` 可核对包名 `com.cyjai.astrion.remote` 和指纹。Relay 用同一指纹校验 Android 的签名来源。应用内注册与登录还需要设备上支持 WebAuthn 的 WebView 和系统凭据提供方。[Android 官方配置说明](https://developer.android.com/identity/sign-in/credential-manager-webview)

## 打开电脑上的 Astrion

1. 在 Relay 网页登录，点击「生成设备配对码」。配对码有效期为 5 分钟。
2. 在电脑 Astrion 的「设置 → 系统 → 远程控制」点击「配对中转」，填写域名、设备名称和配对码。App、电脑和独立设备命令行都接受 `relay.example.com`、`relay.example.com:8443` 或完整 HTTPS 来源。
3. 回到 Relay 设备列表，点击「刷新」。核对两端显示的完整设备指纹，匹配后点击「确认配对」。电脑下次上报心跳后，再次刷新即可点击「打开 Astrion」。
4. 在 Android Remote App 填入同一域名，点击「连接」。App 验证 `/.well-known/astrion-remote` 后，在应用内打开首页。可在这里注册、登录、选电脑，操作这台电脑自己安装的 Astrion 界面。地址页与应用内工具栏均有「用浏览器打开」，点击后系统浏览器打开服务器首页。两边分别保存登录状态，首次在另一边打开时需要登录。已有的独立 HTTPS Host 也可以直接填写。

Host 配置了密码时，无论它由桌面应用还是 Web 服务启动，手机首次打开这台电脑都要在 Host 登录页输入该密码。未配置密码时，已登录 Relay 的用户可以从已确认配对的设备直接进入。手机与电脑使用同一套工作区、权限、审批和设置。Host 在本机保存私有会话 Cookie，并继续校验网页操作的 CSRF 凭据。

手机关闭页面或系统结束 App 后，电脑继续处理已受理的任务。重开 App 后点「连接」，从设备列表再次打开这台电脑。有效登录和查看记录均保留时，可继续原来的 Agent 或 Chat 对话。也可以直接收藏地址栏里的设备对话路径。若登录已过期，用原账号登录后，从设备列表进入并选择原对话。

设备页面运行在不透明来源的浏览器沙箱里。Relay 只为当前标签绑定的已配对电脑传递网页请求，电脑自己的登录 Cookie 留在电脑内。两个设备可以在不同标签同时打开，各自保存界面偏好和上次查看记录。从旧子域名版升级后，在原设备列表重新点击「打开 Astrion」即可建立新版设备网页会话。

Relay 登录有效期为 12 小时。退出 Relay 或撤销设备会同时撤销相应的设备网页会话。清空浏览器站点数据也会触发重新登录。

使用组织 CA 签发的证书时，可以在启动 Host 或独立设备程序前设置 `ASTRION_REMOTE_CA_FILE`，指向该 CA 的 PEM 文件。手机端的地址检查和随后打开的浏览器各自验证 HTTPS 证书。面向普通 Android 用户部署时，使用 Android 系统和浏览器均信任的证书。

## 从另一台电脑查询共享工作区

两台电脑在同一个 Relay 账号下配对后，在项目所在电脑打开侧边栏，点击工作区旁的「… → 设置为远程工作区」。另一台电脑在当前对话的工具菜单启用「远程工作区」后，可以让模型用 `list_remote_workspaces` 列出同一 Relay 账号下的其他已配对设备。离线设备和未开放工作区的设备也出现在列表中，工作区列表为空。只有在线且开放的工作区提供连接目标。两台电脑之间无需再次核对校验码。项目名称可以相同，列表里的 `target` 只对发起查询的对话和执行者有效。

使用支持加密读取的 Relay 和 Host 时，可以让模型连接列表中的工作区。控制端会显示设备名和工作区名，供你选择「拒绝」「允许一次」或「以后都允许」。连接后可读取目标工作区的文本文件、技能和专题记忆，Git 面板显示目标项目的当前分支和差异。在输入栏「权限与沙箱」菜单中可单独查看和修改目标工作区的执行环境。

从状态栏的设备和工作区菜单选择「断开连接」，当前对话就会回到本机。要停止共享，在项目所在电脑选择「关闭远程工作区」。重新开放同一工作区后需重新连接，仍然有效的长期许可可以复用。在控制端「设置 → 系统 → 远程控制」可逐条撤销长期许可。跨机文件编辑、命令和终端仍待接入。

## 独立设备程序

下载对应系统的 CLI 包，解压后在该目录打开终端。用自己的 Relay 地址、设备名称和本机已有的项目目录替换示例值。执行 `pair` 后粘贴从 Relay 设备列表生成的配对码，核对 `status` 显示的指纹，并在 Relay 网页确认配对。

macOS 和 Linux 使用以下命令。

```sh
./astrion-remote pair https://relay.example.com build-host
./astrion-remote status
./astrion-remote share project /path/to/project
./astrion-remote run
```

Windows 使用 PowerShell。

```powershell
.\astrion-remote.exe pair https://relay.example.com build-host
.\astrion-remote.exe status
.\astrion-remote.exe share project 'C:\Projects\example'
.\astrion-remote.exe run
```

自行编译 CLI 时，从仓库根目录执行 `cargo build --locked --release --manifest-path backend-rust/Cargo.toml -p astrion-remote-device`。可执行文件生成在 `backend-rust/target/release/`。

`pair` 从标准输入读取一次性配对码。默认数据目录为用户目录下的 `.astrion/remote`，也可在子命令前传 `--data DIR`。`status` 显示本机指纹、已共享目录及两项本机策略。保持 `run` 运行，它每 12 秒发送一次心跳。执行 `unshare ID` 后，下次成功上报心跳时，Relay 会更新共享列表。`forget` 清除本机绑定、共享和授权记录。在 Relay 设备列表点击「撤销」会撤销服务器端的设备身份。

Relay 网页显示设备列表。同一账号的已确认设备可通过设备接口 `POST /device/directory` 查询其他在线设备的共享名称与标识。项目绝对路径保存在开放目录的电脑上。

`policy off off` 是初始值。第一个参数保存是否允许控制电脑切换到完全访问，第二个参数保存是否允许申请单条命令完全访问。手机操作已配对 Host 时沿用 Host 的权限和审批。

支持加密读取的独立端可以向已连接的 Host 提供工作区文本读取、搜索和按行抽取。保持 `run` 运行，控制端读取时使用相对于已开放目录的文件路径。

## 构建 Android 调试包

工程在 `android-remote/`，使用 JDK 17 或 21 和 Android SDK 35。执行 `./gradlew assembleDebug`（Windows 使用 `gradlew.bat assembleDebug`），APK 位于 `app/build/outputs/apk/debug/app-debug.apk`。调试包与商店发行版使用不同的签名。
