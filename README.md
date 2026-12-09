# Octopus

Octopus 把持久化的 Home 对话、Projects、Agents 和 Tasks 放到 Linux 服务端，
由内嵌 WebUI 以及原生 Android 和 Windows 客户端操作。服务端、任务队列、数据存储、模型适配、
网络代理和两端共用的客户端状态都用 Rust 实现，单二进制自带零 Node 依赖的 WebUI。Windows 使用
原生窗口和 Rust 绘制组件，Android 宿主通过 JNI 把 Rust 生成的界面模型渲染为系统控件。

## Linux

发行构建提供 x86_64 Linux 和 aarch64 Alpine 的 musl 可执行文件。树莓派 5 需要
64 位 Alpine，可用 `uname -m` 确认结果是 `aarch64`。从源码本机编译时使用
Rust、C 编译器和系统证书。

```sh
cargo build --locked --release -p octopus
```

用普通用户运行服务。默认数据目录为 `~/.local/share/octopus`。测试或部署到
指定目录时，设置 `OCTOPUS_DATA` 并使用该用户拥有的 `0700` 目录。

### Ollama

```sh
export OCTOPUS_TOKEN="$(openssl rand -hex 32)"
export OCTOPUS_OLLAMA_URL=http://127.0.0.1:11434
export OCTOPUS_MODEL=your-installed-ollama-model
./octopus serve
```

### OpenRouter

在 Linux 服务端的进程环境中设置 `OCTOPUS_OPENROUTER_API_KEY`。Home 和使用
内置 Octopus Agent 的任务读取 `OCTOPUS_PROVIDER` 与 `OCTOPUS_MODEL`。例如可以选
`openrouter/auto`，也可以填写 OpenRouter 模型目录里的具体模型 ID。

```sh
export OCTOPUS_TOKEN="$(openssl rand -hex 32)"
export OCTOPUS_PROVIDER=openrouter
export OCTOPUS_MODEL=openrouter/auto
./octopus serve
```

### OpenAI API（及兼容网关）

设置 `OCTOPUS_OPENAI_API_KEY`（兼容 `OCTOPUS_PROVIDER_OPENAI_API_KEY`），可选通过
`OCTOPUS_OPENAI_BASE_URL`（兼容 `OCTOPUS_PROVIDER_OPENAI_API_BASE_URL`，默认
`https://api.openai.com/v1`）指向 OpenAI 兼容网关：

```sh
export OCTOPUS_TOKEN="$(openssl rand -hex 32)"
export OCTOPUS_PROVIDER=openai
export OCTOPUS_OPENAI_API_KEY="sk-..."
export OCTOPUS_OPENAI_BASE_URL="https://api.openai.com/v1"
export OCTOPUS_MODEL="gpt-6-luna"
./octopus serve
```

三种提供方（Ollama、OpenRouter、OpenAI）可以同时配置。在客户端或 WebUI 的
**Tasks → Agents → +** 中选择提供方并填写模型 ID。手动创建的 Agent 保留自己的提供方。
启用工作区命令时，请选择支持工具调用的模型。

将生成的连接令牌输入客户端或浏览器 WebUI。只运行容器命令时，可以省略模型配置。
服务端在 `127.0.0.1:4180` 监听，可通过 `OCTOPUS_PORT` 更改端口。远程连接使用 HTTPS
反向代理，将 `/`、`/auth/`、`/assets/`、`/api/v1/` 以及 `Host`、`Origin`、
`Authorization`、`Cookie` 请求头转发到服务端。

## WebUI 与登录保护

启动 `./octopus serve` 后直接打开 `http://127.0.0.1:4180/`（或反向代理后的 HTTPS 地址）即可使用内嵌 WebUI：

- 默认支持使用 64 位十六进制 `OCTOPUS_TOKEN` 登录（签发 `HttpOnly; SameSite=Strict` 会话 Cookie），同时保留 `/api/v1/` 的 `Authorization: Bearer` 鉴权供 Android 和 Windows 客户端使用。
- 可选启用管理员账号密码登录与 Cloudflare Turnstile 人机验证（任一成对变量缺失时启动 fail-closed）：

```sh
export OCTOPUS_AGENT_PUBLIC_ORIGIN="https://agent.example.com"
export OCTOPUS_CLIENT_ADMIN_USERNAME="operator"
export OCTOPUS_CLIENT_ADMIN_SECRET="your-strong-password"
export OCTOPUS_TURNSTILE_SITE_KEY="0x..."
export OCTOPUS_TURNSTILE_SECRET_KEY="0x..."
```

## 网络代理

服务端所有出站请求（OpenAI / OpenRouter / Ollama、Telegram Bot API、Codex CLI 下载与运行、
Cloudflare Turnstile 校验）均支持标准代理环境变量（大写优先于小写），支持 `http://`、
`https://`、`socks5://`、`socks5h://` 及用户名密码认证，非法代理地址会在启动时 fail-closed：

```sh
export HTTP_PROXY="http://127.0.0.1:18090"
export HTTPS_PROXY="http://127.0.0.1:18090"
export WS_PROXY="http://127.0.0.1:18090"
export WSS_PROXY="http://127.0.0.1:18090"
export ALL_PROXY="socks5h://127.0.0.1:10809"
export NO_PROXY="localhost,127.0.0.1,::1,10.0.0.0/8,172.16.0.0/12,192.168.0.0/16"
# 可选：为 Telegram 单独指定代理
# export OCTOPUS_TELEGRAM_PROXY="socks5h://127.0.0.1:10809"
```

## Alpine OpenRC 部署

使用 `deploy/openrc/install-openrc.sh` 安装 OpenRC 服务脚本：

```sh
sudo sh deploy/openrc/install-openrc.sh /opt/octopus /var/lib/octopus octopus octopus
```

将密钥（`OCTOPUS_TOKEN`、API Key、管理员密码、Turnstile 密钥、代理配置等）写入
`/var/lib/octopus/.env`（权限 `0600`，属主 `octopus`），然后启动：

```sh
rc-service octopus start
rc-service octopus status
```

## 主模型设置

Android 和 Windows 连接服务端后，在 **设置** 里查看当前 Main 模型、调整思考档位。
Octopus 从 Ollama 的 `/api/show` 或 OpenRouter 的 `/api/v1/models` 读取能力。
选定档位后，服务端向 OpenRouter 提交 `reasoning_effort`，向 Ollama 提交 `think`。
“提供方默认”沿用模型的默认行为。提供方未给出档位时，界面只显示能力状态。
在同一页打开 **OpenRouter 联网搜索**，该功能使用 OpenRouter 的
`openrouter:web_search` 服务端工具，回复会保留搜索来源。模型需要支持工具调用，
搜索可能产生额外的 OpenRouter 费用。设置按 Main 的提供方和模型保存。

## 在客户端安装 Codex 插件

升级 Linux 服务端和客户端后，打开 **插件 → Codex → 安装 Codex**。Linux x86_64 和
aarch64 会下载并校验固定版本的官方 Codex CLI，安装到 `$OCTOPUS_DATA/codex-plugin/`。
安装完成后点击 **使用 ChatGPT 登录**，打开官方授权页并输入应用显示的设备码。
如果 ChatGPT 要求开启设备码登录，请在 ChatGPT 的安全设置中启用它。

返回 Octopus 点 **为主模型启用**，Main 就可以调用 `codex_delegate`。选择支持工具调用的
Ollama 或 OpenRouter 模型。Codex 插件用 ChatGPT 登录授权执行委托，在服务端保管
自己的登录状态，可在插件页退出登录。

### 使用已安装的 Codex CLI

Linux 上安装支持 `SessionStart` 和 `Stop` Hooks 的 Codex CLI，并用服务用户准备独立的登录配置。

```sh
export OCTOPUS_CODEX_BIN=/absolute/path/to/codex
export OCTOPUS_CODEX_HOME="$HOME/.local/share/octopus-codex"
install -d -m 700 "$OCTOPUS_CODEX_HOME"
CODEX_HOME="$OCTOPUS_CODEX_HOME" "$OCTOPUS_CODEX_BIN" login
./octopus codex-hooks
```

把最后一条命令输出的 Hooks 合并到 `$OCTOPUS_CODEX_HOME/hooks.json`。用该配置打开
Codex，在 `/hooks` 中检查并信任这两个 Hook，再以相同环境启动 `./octopus serve`。
移动 `octopus` 可执行文件后，重新生成 Hooks 以更新路径。

Home 和选用内置 Octopus Agent 的任务可以调用 `codex_delegate`。主 Agent 把委托交给
`codex exec`，工作目录是宿主机的 `$OCTOPUS_DATA/workspaces/`，和 Debian 容器的
`/workspace` 共享文件。Codex 用自己的权限配置运行工具和编辑文件。Octopus 提供任务
信息和文件读取的 MCP 工具，并在活动记录显示 Hook 生命周期和 Codex 的最终回复。

托管插件在 `$OCTOPUS_DATA/codex-plugin/profile/config.toml` 为缺少的键补上以下 Codex
设置。使用外部 CLI 时，可以在 `$OCTOPUS_CODEX_HOME/config.toml` 设置相同的参数。

```toml
default_permissions = ":workspace"
approval_policy = "on-request"
approvals_reviewer = "auto_review"
```

## Telegram

在 BotFather 创建机器人，把 token 通过 Linux 服务的进程环境传入，并填写允许访问的
私聊数字 ID。先在 Telegram 打开该机器人并发送 `/start`，然后发送普通文本。

```sh
# 通过服务配置注入 OCTOPUS_TELEGRAM_BOT_TOKEN
export OCTOPUS_TELEGRAM_CHAT_ID='123456789' # 换成你的私聊数字 ID
export OCTOPUS_TELEGRAM_MODE=home
./octopus serve
```

`home` 在 Home 对话中提交消息。Android、Windows 和 Telegram 共用这段历史，
机器人把对应的回复发回这条私聊。`separate` 是默认值，使用 Tasks 下单独的持久对话，
同样由内置 Octopus Agent 回复。两种模式只接收配置 ID 对应用户的私聊文本。
后台使用 Telegram 长轮询，同一机器人由一个 Octopus 实例负责收取消息。
如果该机器人已有 Telegram webhook，先在旧集成里解除 webhook。
连接器的启用状态和对话模式可在 **Applications** 查看。

## 沙盒

Alpine 安装 `podman crun shadow-uidmap fuse-overlayfs catatonit`，Debian 或 Ubuntu
安装 `podman crun uidmap fuse-overlayfs catatonit`。按 Podman 版本安装 rootless 网络助手，
Podman 5.3 及以上用支持 `--map-host-loopback` 的 `passt`，旧版用 `slirp4netns`。给运行用户分配 subordinate UID/GID，
并配置该用户可写的 `XDG_RUNTIME_DIR`。在同一个用户会话中预拉取镜像。

```sh
podman --remote=false --runtime=crun pull docker.io/library/debian:bookworm-slim
./octopus doctor
```

所有 Agent 的工作区命令共用一个长期运行的 Debian Slim 容器。容器可联网，内部的 root
映射到运行 Octopus 的宿主普通用户。可以用 `apt-get update`、`apt-get install` 和
`apt-get purge` 管理软件，安装结果随容器保留。命令默认在 `/workspace` 用 Bash 执行，最长
10 分钟。`/workspace` 可写挂载宿主机的 `$OCTOPUS_DATA/workspaces/`，旧项目目录
保留在该目录下。文件与宿主机即时共享。

在客户端的 **Agents** 中新建 Agent 并启用 **Allow workspace commands**，
然后在 **Tasks** 中选择这个 Agent。**Run as a shell command** 用于明确执行
用户输入的命令。普通聊天也可以在已授权的 Agent 中调用工作区工具。

### 连接宿主机代理

容器使用独立的网络命名空间。容器内访问 `host.containers.internal` 可以连接宿主上监听
IPv4 回环地址的服务，例如 `http://host.containers.internal:7890`。
在 Octopus 服务进程的环境中设置 `OCTOPUS_SANDBOX_PROXY`，或直接设置标准宿主机代理
`HTTP_PROXY` / `HTTPS_PROXY` / `WS_PROXY` / `WSS_PROXY` / `ALL_PROXY` / `NO_PROXY`，工作区命令及其子进程就会收到标准的代理环境变量，
且指向 `127.0.0.1` / `localhost` 的代理地址会自动改写为 `host.containers.internal`：

```sh
export OCTOPUS_SANDBOX_PROXY=http://127.0.0.1:7890
```

设置值也可以使用 `host.containers.internal`。容器内的 `localhost` 仍指容器自身。
升级后，用运行 Octopus 的同一用户执行 `./octopus sandbox stop` 和
`./octopus sandbox start`，让已创建的容器应用新的网络配置并保留已安装的软件。
更改代理地址后，将变量更新到 Octopus 的启动配置并重启服务。

在忽略 `CONTAINERS_CONF_OVERRIDE` 的旧版 Podman（如 Debian 12 的 4.3）上，已有的
slirp4netns 容器需要在该用户的 `~/.config/containers/containers.conf` 的 `[engine]` 下
将 `"allow_host_loopback=true"` 加入 `network_cmd_options`，再重启容器。如果旧容器的
`host.containers.internal` 仍指向宿主网卡，用 `http://10.0.2.2:7890` 作为代理地址。

### 在沙盒里运行站点

让站点监听容器内的 `0.0.0.0:8080`。首次创建沙盒时，Octopus 把它映射到宿主机的
`127.0.0.1` 上的一个可用端口。需要固定端口或局域网访问时，在创建前设置
`OCTOPUS_SITE_BIND=127.0.0.1:18080` 或 `OCTOPUS_SITE_BIND=0.0.0.0:18080`。

工作区命令可以在后台启动站点，并把标准输入和输出重定向。也可以把启动命令写进
`/workspace/.octopus/start-sites.sh`。每次容器启动时会执行这个脚本，日志写入
`/workspace/.octopus/sites.log`。容器和站点可在 Octopus 服务重启期间继续运行。

```sh
./octopus sandbox start   # 启动容器并显示站点地址
./octopus sandbox status  # 查看状态和端口
./octopus sandbox stop    # 停止容器，保留文件和已装软件
```

## Android

Android 的右上角地球按钮可选择 **跟随系统**、**English** 或 **简体中文**。
语言设置会保存。手机沿用旧版的 48 dp 顶栏、全宽内容区和左侧抽屉。
在平板上，当应用窗口至少为 600 dp 宽时，任务列表和对话区会并排显示。
窗口变窄或在分屏中缩小时可从左上角重新打开抽屉，当前会话和草稿会保留。

APK 支持 Android 7.0 及以上的 arm64-v8a 和 x86_64。构建需要 Linux x86_64、
JDK 21、Android SDK、NDK、`zip`，以及以下 Rust 目标。

```sh
sdkmanager 'platforms;android-35' 'build-tools;35.0.0' 'ndk;27.2.12479018'
rustup target add aarch64-linux-android x86_64-linux-android
./android/build.sh
adb install -r android/build/octopus-debug.apk
```

在手机上填写 HTTPS 地址和连接令牌。USB 调试时也可以执行
`adb reverse tcp:4180 tcp:4180`，再连接 `http://127.0.0.1:4180`。
构建生成本地签名的调试 APK。

## Windows

在 Windows 10 或 11 x64 上启动 `Octopus.exe`，填写 Linux 服务端的 HTTPS 地址和连接令牌。
客户端需要支持 OpenGL 2.0 或更高版本的显卡驱动。
窗口保留原桌面版的图标栏、Projects、Agents 和 Tasks 侧栏，以及独立的对话区。
标题栏右侧可选跟随系统语言、英文或简体中文。内置常用中文字形来自 Noto Sans CJK SC，
其字体许可证随构建包提供。
从源码构建需要 Rust 和 Visual Studio C++ Build Tools。

```powershell
cargo build --locked --release -p octopus-windows
.\target\release\Octopus.exe
```

## 验证

```sh
cargo fmt --all --check
cargo check --locked --workspace
python3 tests/smoke.py target/release/octopus
python3 tests/smoke.py target/release/octopus --sandbox
```

普通冒烟测试用本地 Ollama 协议测试服务验证对话与持久化。
`cargo test --locked -p octopus` 用本地 HTTP 服务验证 OpenRouter 鉴权和工具调用。加
`--sandbox` 后也会启动实际 Debian Slim 容器。CI 分别在 x86_64 和 aarch64
的 Alpine 环境构建并测试运行时，并为 Windows x64 构建 `Octopus.exe`。
