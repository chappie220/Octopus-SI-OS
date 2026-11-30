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
            "Language" => "语言",
            "System language" => "跟随系统",
            "Cancel" => "取消",
            "Navigation" => "导航",
            "Close navigation" => "关闭导航",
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
            _ => english,
        }
    }
}
