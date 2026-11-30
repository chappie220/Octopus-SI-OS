# Octopus

Octopus 把持久化的 Home 对话、Projects、Agents 和 Tasks 放到 Linux 服务端，
由原生 Android 和 Windows 客户端操作。服务端、任务队列、数据存储、模型适配和
两端共用的客户端状态都用 Rust 实现。Android System WebView 和 Windows WebView2 显示同一份内嵌界面。
界面沿用原版的导航图标、主页样式和粒子着色器。Home 和任务回复均支持 Markdown。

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

两种提供方可以同时配置。在客户端的 **Tasks → Agents → +** 中选择提供方并填写模型
ID。手动创建的 Agent 保留自己的提供方。启用工作区命令时，请选择支持工具调用的模型。

将生成的连接令牌输入客户端。只运行容器命令时，可以省略模型配置。
API 在 `127.0.0.1:4180` 监听，可通过
`OCTOPUS_PORT` 更改端口。远程连接使用 HTTPS 反向代理，把 `/api/v1/`
和 Authorization 请求头转发到服务端。

## 长期记忆

在主页或智能体卡片点「长期记忆」可以查看、编辑或清空 `MEMORY.md`。在对话中发送「记住：默认使用中文」或 `/remember 内容` 可以追加一条记忆。同一智能体在不同项目和任务中共用这份文件，每次请求模型时都会读取最新内容。

文件保存在服务端的 `$OCTOPUS_DATA/memories/<智能体 ID>/MEMORY.md`，主页使用 `octopus`。文件采用 UTF-8 编码，最多 16 KiB。迁移或备份时，请同时保留数据库和 `memories` 目录。

## 主模型设置

从主页标题下点 **编辑主页智能体**，或到 **任务 → 智能体** 点对应条目的 **编辑智能体**。可以修改名称、提供方、模型 ID、指令和工作区命令开关。修改保存在 Linux 服务端，下次运行使用新配置；已编辑过的内置智能体会在服务重启后保留配置。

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
`codex exec`，同时启动本地 stdio
MCP 服务。Codex 可以查询当前 Project 信息、读取其中的普通文本文件并写入所请求的修改。
Octopus MCP 工具默认自动审批，可以在当前项目已有目录中创建或更新最多 64 KiB 的 UTF-8 文本文件。模型的终端工具关闭。活动记录显示 Hook 生命周期和 Codex 的最终回复，
项目文件会在工具读取后提交到所登录的 Codex 服务。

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

Alpine 安装 `podman crun shadow-uidmap fuse-overlayfs`，Debian 或 Ubuntu
安装 `podman crun uidmap fuse-overlayfs`。给运行用户分配 subordinate UID/GID，
并配置该用户可写的 `XDG_RUNTIME_DIR`。在同一个用户会话中预拉取镜像。

```sh
podman --remote=false --runtime=crun pull docker.io/library/debian:bookworm-slim
./octopus doctor
```

工作区命令从 Debian Slim 启动，使用 rootless Podman、crun 和独立的用户、
PID 及 IPC 命名空间。容器默认断网、根文件系统只读，并移除 capabilities。
命令获得当前 Project 的可写工作区、临时目录和有限的执行时间及进程资源。
项目工作区保存在 `$OCTOPUS_DATA/workspaces/`。沙盒在任务结束或超时后清理，
重启时会处理仍在回收队列中的容器。

在客户端的 **Agents** 中新建 Agent 并启用 **Allow workspace commands**，
然后在 **Tasks** 中选择这个 Agent。**Run as a shell command** 用于明确执行
用户输入的命令。普通聊天也可以在已授权的 Agent 中调用工作区工具。

## Android

连接页和左下角账户菜单可选择跟随系统、英文或简体中文。语言设置会保存。
宽窗口并排展示导航、任务侧栏和工作区。手机通过左上角按钮打开导航抽屉。
主页显示本轮回复，下方的“活动”打开完整历史。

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
需要安装 Microsoft Edge WebView2 Runtime。使用 GNU 工具链的发行包请先解压，
让 WebView2Loader.dll 与 Octopus.exe 位于同一目录。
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
