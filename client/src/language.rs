/// UI language for the native clients. Data and API identifiers are language-independent.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Language {
    #[default]
    English,
    SimplifiedChinese,
}

impl Language {
    pub fn from_tag(tag: &str) -> Self {
        match tag.split(['-', '_']).next() {
            Some(language) if language.eq_ignore_ascii_case("zh") => Self::SimplifiedChinese,
            _ => Self::English,
        }
    }

    pub fn text(self, english: &str) -> &str {
        if self == Self::English {
            return english;
        }
        match english {
            "API Providers" => "模型提供方",
            "Installed" => "已安装",
            "Language" => "语言",
            "System language" => "跟随系统",
            "Cancel" => "取消",
            "Navigation" => "导航",
            "Close navigation" => "关闭导航",
            "Project text files: read and write · Automatic approval" => {
                "当前项目文本文件可读写，工具调用默认自动审批"
            }
            "Long-term memory" => "长期记忆",
            "Shared across this agent’s chats. Send /remember followed by a note to append it." => {
                "此智能体的各个对话共用这份记忆。在聊天中发送「记住：内容」即可追加。"
            }
            "Edit Agent" => "编辑智能体",
            "Save changes" => "保存修改",
            "History" => "历史记录",
            "Back" => "返回",
            "Toggle task sidebar" => "切换任务侧栏",
            "Home" => "主页",
            "Projects" | "Project" => "项目",
            "Agents" | "Agent" => "智能体",
            "Tasks" => "任务",
            "Applications" => "应用",
            "Drivers" => "驱动",
            "Connect to Octopus" => "连接 Octopus",
            "Server address" => "服务器地址",
            "Connection token" => "连接令牌",
            "Connecting…" => "正在连接…",
            "Connect" => "连接",
            "Disconnect" => "断开连接",
            "How can I help?" => "我能帮你做什么？",
            "You" => "你",
            "Workspace" => "工作区",
            "Turn failed" => "本轮处理失败",
            "Idle" => "空闲",
            "Queued" => "排队中",
            "Running" => "运行中",
            "Completed" => "已完成",
            "Failed" => "失败",
            "Message Home" => "向主页发送消息",
            "Message Octopus" => "给 Octopus 发消息",
            "Send message" => "发送消息",
            "Send message (Ctrl+Enter)" => "发送消息（Ctrl+Enter）",
            "No Projects yet" => "还没有项目",
            "No Tasks yet" => "还没有任务",
            "Model unconfigured" => "尚未配置模型",
            "Workspace commands" => "工作区命令",
            "No model provider connected" => "尚未连接模型提供方",
            "Home provider" => "主页的模型提供方",
            "Container" => "容器",
            "Main Agent tool · Hooks + MCP" => "主智能体工具 · Hooks + MCP",
            "Shared Home conversation" => "共用主页对话",
            "Separate Telegram conversation" => "独立的 Telegram 对话",
            "New Project" | "Add Project" => "新建项目",
            "Project name" => "项目名称",
            "Create Project" => "创建项目",
            "New Agent" | "Add Agent" => "新建智能体",
            "Agent name" => "智能体名称",
            "Provider" => "提供方",
            "Model ID" => "模型 ID",
            "Instructions" => "指令",
            "Allow workspace commands" => "允许执行工作区命令",
            "Create Agent" => "创建智能体",
            "New Task" | "Add Task" => "新建任务",
            "Task name" => "任务名称",
            "Describe the task" => "描述任务",
            "What should Octopus work on?" => "你想让 Octopus 做什么？",
            "Task options" => "任务选项",
            "Run as a shell command" => "作为 Shell 命令运行",
            "Start Task" => "开始任务",
            "All tasks" => "全部任务",
            "Select…" => "请选择…",
            "Enter the Octopus server address" => "请输入 Octopus 服务器地址",
            "Use an HTTPS origin or a local tunnel at http://127.0.0.1" => {
                "请使用 HTTPS 地址或 http://127.0.0.1 本地隧道"
            }
            "Enter the 64-character connection token" => "请输入 64 字符的连接令牌",
            "Could not initialize the connection" => "无法初始化连接",
            "Could not reach Octopus" => "无法连接 Octopus",
            "Could not read the Octopus response" => "无法读取 Octopus 的响应",
            "Octopus response is too large" => "Octopus 的响应过大",
            "Octopus returned an invalid response" => "Octopus 返回的响应无效",
            "Invalid connection token" => "连接令牌无效",
            "Could not access Octopus data" => "无法访问 Octopus 数据",
            "Could not read conversation" => "无法读取对话",
            "Unknown conversation" | "Conversation does not exist" => "找不到对话",
            "Wait for the current turn to finish" => "请等待当前一轮处理完成",
            "Enter a name of up to 120 characters" => "请输入名称，最多 120 个字符",
            "Enter a message of up to 32 KiB" => "请输入消息，最大 32 KiB",
            "Model name is too long" => "模型名称过长",
            "Agent instructions exceed 8 KiB" => "智能体指令超过 8 KiB",
            "Not connected" => "尚未连接",
            "Settings" => "设置",
            "Plugins" => "插件",
            "Main model" => "主模型",
            "Provider default" => "提供方默认",
            "Thinking level" => "思考档位",
            "On" => "开启",
            "Off" => "关闭",
            "Minimal" => "最低",
            "Low" => "低",
            "Medium" => "中",
            "High" => "高",
            "Extra high" => "超高",
            "Maximum" => "最高",
            "This model does not advertise thinking levels" => "此模型的 API 未提供可选思考档位",
            "OpenRouter web search" => "OpenRouter 联网搜索",
            "Save settings" => "保存设置",
            "Could not load model capabilities" => "无法获取模型能力",
            "Loading model capabilities…" => "正在获取模型能力…",
            "Refresh model capabilities" => "刷新模型能力",
            "Codex runs on the Linux server" => "Codex 安装并运行在 Linux 服务端",
            "Installing Codex…" => "正在安装 Codex…",
            "Install Codex" => "安装 Codex",
            "Enter the device code on the official ChatGPT page" => {
                "在 ChatGPT 官方页面输入此设备码"
            }
            "Copy device code" => "复制设备码",
            "Open ChatGPT sign-in" => "打开 ChatGPT 登录页",
            "No browser is available" => "找不到可打开登录页的浏览器",
            "Cancel sign-in" => "取消登录",
            "Signed in to ChatGPT" => "已登录 ChatGPT",
            "ChatGPT sign-in required" => "请登录 ChatGPT",
            "Sign out of ChatGPT" => "退出 ChatGPT 登录",
            "Sign in with ChatGPT" => "使用 ChatGPT 登录",
            "Enabled for Main" => "已为主模型启用",
            "Disabled for Main" => "主模型尚未启用此工具",
            "Disable for Main" => "为主模型停用",
            "Enable for Main" => "为主模型启用",
            "Refresh plugin status" => "刷新插件状态",
            "The Main model changed. Refresh settings." => "主模型已变更，请刷新设置",
            "The model did not advertise this reasoning level" => "模型的 API 未声明支持此档位",
            "OpenRouter web search requires a model with tool calling" => {
                "OpenRouter 联网搜索需要支持工具调用的模型"
            }
            "The Main model does not support tool calling" => "主模型不支持工具调用",
            "Could not read the Codex account" => "无法读取 Codex 账户状态",
            "Could not install Codex on the Linux server" => "无法在 Linux 服务端安装 Codex",
            "Install Codex first" => "请先安装 Codex",
            "Codex installation is in progress" => "正在安装 Codex",
            "Sign in with ChatGPT first" => "请先使用 ChatGPT 登录",
            "The ChatGPT device code expired" => "ChatGPT 设备码已过期",
            "ChatGPT sign-in did not complete" => "ChatGPT 登录未完成",
            "Could not start ChatGPT sign-in. Check whether device code sign-in is enabled in ChatGPT Security." => {
                "无法启动登录，请检查 ChatGPT 安全设置中的设备码登录选项"
            }
            "Codex did not find the two Octopus hooks on the server" => {
                "服务端缺少 Octopus 的两个 Hooks"
            }
            _ => english,
        }
    }
}
