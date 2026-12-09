(function () {
  "use strict";

  const ZH = {
    "Language": "语言",
    "System language": "跟随系统",
    "Cancel": "取消",
    "Navigation": "导航",
    "Home": "主页",
    "Projects": "项目",
    "Project": "项目",
    "Agents": "智能体",
    "Agent": "智能体",
    "Tasks": "任务",
    "Applications": "应用",
    "Settings": "设置",
    "Plugins": "插件",
    "Drivers": "驱动",
    "Connect to Octopus": "连接 Octopus",
    "Sign in": "登录",
    "Signing in…": "正在登录…",
    "Sign out": "退出登录",
    "Connection token": "连接令牌",
    "Token sign-in": "令牌登录",
    "Admin sign-in": "管理员登录",
    "Username": "用户名",
    "Password": "密码",
    "How can I help?": "我能帮你做什么？",
    "You": "你",
    "Workspace": "工作区",
    "Turn failed": "本轮处理失败",
    "Idle": "空闲",
    "Queued": "排队中",
    "Running": "运行中",
    "Completed": "已完成",
    "Failed": "失败",
    "Message Octopus": "给 Octopus 发消息",
    "Send": "发送",
    "No Projects yet": "还没有项目",
    "No Tasks yet": "还没有任务",
    "Model unconfigured": "尚未配置模型",
    "Workspace commands": "工作区命令",
    "No model provider connected": "尚未连接模型提供方",
    "Home provider": "主页的模型提供方",
    "Container": "容器",
    "Main Agent tool · Hooks + MCP": "主智能体工具 · Hooks + MCP",
    "Shared Home conversation": "共用主页对话",
    "Separate Telegram conversation": "独立的 Telegram 对话",
    "New Project": "新建项目",
    "Add Project": "新建项目",
    "Project name": "项目名称",
    "Create Project": "创建项目",
    "New Agent": "新建智能体",
    "Add Agent": "新建智能体",
    "Agent name": "智能体名称",
    "Provider": "提供方",
    "Model ID": "模型 ID",
    "Instructions": "指令",
    "Allow workspace commands": "允许执行工作区命令",
    "Create Agent": "创建智能体",
    "New Task": "新建任务",
    "Add Task": "新建任务",
    "Task name": "任务名称",
    "Describe the task": "描述任务",
    "What should Octopus work on?": "你想让 Octopus 做什么？",
    "Run as a shell command": "作为 Shell 命令运行",
    "Start Task": "开始任务",
    "All tasks": "全部任务",
    "Main model": "主模型",
    "Provider default": "提供方默认",
    "Thinking level": "思考档位",
    "On": "开启",
    "Off": "关闭",
    "Minimal": "最低",
    "Low": "低",
    "Medium": "中",
    "High": "高",
    "Extra high": "超高",
    "Maximum": "最高",
    "This model does not advertise thinking levels": "此模型的 API 未提供可选思考档位",
    "OpenRouter web search": "OpenRouter 联网搜索",
    "Save settings": "保存设置",
    "Could not load model capabilities": "无法获取模型能力",
    "Loading model capabilities…": "正在获取模型能力…",
    "Refresh model capabilities": "刷新模型能力",
    "Codex runs on the Linux server": "Codex 安装并运行在 Linux 服务端",
    "Installing Codex…": "正在安装 Codex…",
    "Install Codex": "安装 Codex",
    "Enter the device code on the official ChatGPT page": "在 ChatGPT 官方页面输入此设备码",
    "Copy device code": "复制设备码",
    "Copied": "已复制",
    "Open ChatGPT sign-in": "打开 ChatGPT 登录页",
    "Cancel sign-in": "取消登录",
    "Signed in to ChatGPT": "已登录 ChatGPT",
    "ChatGPT sign-in required": "请登录 ChatGPT",
    "Sign out of ChatGPT": "退出 ChatGPT 登录",
    "Sign in with ChatGPT": "使用 ChatGPT 登录",
    "Enabled for Main": "已为主模型启用",
    "Disabled for Main": "主模型尚未启用此工具",
    "Disable for Main": "为主模型停用",
    "Enable for Main": "为主模型启用",
    "Refresh plugin status": "刷新插件状态",
    "Invalid connection token": "连接令牌无效",
    "Invalid username or password": "用户名或密码无效",
    "Complete a new human verification and try again.": "请完成人机验证后再试。",
    "Human verification is temporarily unavailable. Try again.": "人机验证暂时不可用，请重试。",
    "Wait for the current turn to finish": "请等待当前一轮处理完成",
    "Enter a name of up to 120 characters": "请输入名称，最多 120 个字符",
    "Enter a message of up to 32 KiB": "请输入消息，最大 32 KiB",
    "The Main model changed. Refresh settings.": "主模型已变更，请刷新设置",
    "The model did not advertise this reasoning level": "模型的 API 未声明支持此档位",
    "OpenRouter web search requires a model with tool calling": "OpenRouter 联网搜索需要支持工具调用的模型",
    "The Main model does not support tool calling": "主模型不支持工具调用",
    "Could not read the Codex account": "无法读取 Codex 账户状态",
    "Could not install Codex on the Linux server": "无法在 Linux 服务端安装 Codex",
    "Install Codex first": "请先安装 Codex",
    "Codex installation is in progress": "正在安装 Codex",
    "Sign in with ChatGPT first": "请先使用 ChatGPT 登录",
    "The ChatGPT device code expired": "ChatGPT 设备码已过期",
    "ChatGPT sign-in did not complete": "ChatGPT 登录未完成",
    "Could not reach Octopus": "无法连接 Octopus",
    "Settings saved": "设置已保存"
  };

  const PROVIDER_LABELS = {
    ollama: "Ollama",
    openrouter: "OpenRouter",
    openai: "OpenAI"
  };

  const STATUS_LABELS = {
    idle: "Idle",
    queued: "Queued",
    running: "Running",
    completed: "Completed",
    failed: "Failed"
  };

  const state = {
    langPref: loadLangPref(),
    authConfig: null,
    authenticated: false,
    loginMode: "token",
    turnstileToken: "",
    turnstileWidgetId: null,
    turnstileScriptLoaded: false,
    screen: "home",
    selectedTaskId: "home",
    selectedProjectId: null,
    drawerOpen: false,
    overview: null,
    conversation: null,
    settings: null,
    plugin: null,
    busy: false,
    error: "",
    notice: "",
    draftMessage: "",
    retryKey: null,
    retryId: null,
    pollTimer: null,
    lastWorkspaceSig: ""
  };

  function loadLangPref() {
    try {
      const saved = localStorage.getItem("octopus_lang");
      if (saved === "en" || saved === "zh-CN" || saved === "system") {
        return saved;
      }
    } catch (_) {}
    return "system";
  }

  function effectiveLang() {
    if (state.langPref === "zh-CN") return "zh-CN";
    if (state.langPref === "en") return "en";
    const nav = (navigator.language || "en").toLowerCase();
    return nav.startsWith("zh") ? "zh-CN" : "en";
  }

  function t(en) {
    if (effectiveLang() === "zh-CN" && Object.prototype.hasOwnProperty.call(ZH, en)) {
      return ZH[en];
    }
    return en;
  }

  function providerLabel(id) {
    return PROVIDER_LABELS[id] || id || "";
  }

  function reasoningLabel(value) {
    if (value === true) return t("On");
    if (value === false) return t("Off");
    const map = {
      none: "Off",
      minimal: "Minimal",
      low: "Low",
      medium: "Medium",
      high: "High",
      xhigh: "Extra high",
      max: "Maximum"
    };
    return t(map[value] || String(value));
  }

  function newUuid() {
    if (window.crypto && typeof window.crypto.randomUUID === "function") {
      return window.crypto.randomUUID();
    }
    const bytes = new Uint8Array(16);
    window.crypto.getRandomValues(bytes);
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
  }

  function stableRequestId(intent) {
    if (state.retryKey === intent && state.retryId) {
      return state.retryId;
    }
    const id = newUuid();
    state.retryKey = intent;
    state.retryId = id;
    return id;
  }

  function clearRetry() {
    state.retryKey = null;
    state.retryId = null;
  }

  async function apiFetch(path, options) {
    const opts = Object.assign({ credentials: "same-origin" }, options || {});
    const headers = Object.assign({ "X-Octopus-Web": "1" }, opts.headers || {});
    if (opts.body !== undefined) {
      headers["Content-Type"] = "application/json";
    }
    opts.headers = headers;
    let res;
    try {
      res = await fetch(path, opts);
    } catch (_) {
      throw new Error("Could not reach Octopus");
    }
    let data = null;
    try {
      data = await res.json();
    } catch (_) {}
    if (!res.ok) {
      if (res.status === 401 && path.startsWith("/api/v1/")) {
        state.authenticated = false;
        stopPolling();
        render();
      }
      throw new Error((data && data.error) || `HTTP ${res.status}`);
    }
    return data;
  }

  function el(tag, attrs, children) {
    const node = document.createElement(tag);
    if (attrs) {
      for (const [k, v] of Object.entries(attrs)) {
        if (v === null || v === undefined || v === false) continue;
        if (k === "className") {
          node.className = v;
        } else if (k === "textContent") {
          node.textContent = v;
        } else if (k.startsWith("on") && typeof v === "function") {
          node.addEventListener(k.slice(2).toLowerCase(), v);
        } else if (k === "checked" || k === "disabled" || k === "selected" || k === "value") {
          node[k] = v;
        } else {
          node.setAttribute(k, String(v));
        }
      }
    }
    if (children !== undefined) {
      const list = Array.isArray(children) ? children : [children];
      for (const child of list) {
        if (child === null || child === undefined || child === false) continue;
        if (typeof child === "string" || typeof child === "number") {
          node.appendChild(document.createTextNode(String(child)));
        } else {
          node.appendChild(child);
        }
      }
    }
    return node;
  }

  function renderFormattedText(text) {
    const container = el("div", { className: "message-body" });
    const parts = String(text || "").split("```");
    for (let i = 0; i < parts.length; i++) {
      if (i % 2 === 1) {
        let code = parts[i];
        const firstNewline = code.indexOf("\n");
        if (firstNewline !== -1 && /^[a-zA-Z0-9_+-]{0,20}$/.test(code.slice(0, firstNewline).trim())) {
          code = code.slice(firstNewline + 1);
        }
        container.appendChild(el("pre", { className: "code-block", textContent: code.replace(/\n$/, "") }));
      } else if (parts[i]) {
        container.appendChild(document.createTextNode(parts[i]));
      }
    }
    return container;
  }

  function buildLangSelect() {
    const select = el(
      "select",
      {
        className: "lang-select",
        "aria-label": t("Language"),
        onChange: (e) => {
          state.langPref = e.target.value;
          try {
            localStorage.setItem("octopus_lang", state.langPref);
          } catch (_) {}
          render();
        }
      },
      [
        el("option", { value: "system", selected: state.langPref === "system", textContent: t("System language") }),
        el("option", { value: "en", selected: state.langPref === "en", textContent: "English" }),
        el("option", { value: "zh-CN", selected: state.langPref === "zh-CN", textContent: "简体中文" })
      ]
    );
    return select;
  }

  function ensureTurnstileScript(onReady) {
    if (window.turnstile) {
      onReady();
      return;
    }
    if (state.turnstileScriptLoaded) {
      const check = setInterval(() => {
        if (window.turnstile) {
          clearInterval(check);
          onReady();
        }
      }, 100);
      return;
    }
    state.turnstileScriptLoaded = true;
    const script = document.createElement("script");
    script.src = "https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit";
    script.async = true;
    script.defer = true;
    script.onload = () => onReady();
    document.head.appendChild(script);
  }

  function mountTurnstile(container) {
    if (!state.authConfig || !state.authConfig.turnstile_site_key) return;
    const siteKey = state.authConfig.turnstile_site_key;
    state.turnstileToken = "";
    ensureTurnstileScript(() => {
      if (!container.isConnected || !window.turnstile) return;
      container.textContent = "";
      state.turnstileWidgetId = window.turnstile.render(container, {
        sitekey: siteKey,
        action: "agent_login",
        callback: (token) => {
          state.turnstileToken = token;
        },
        "expired-callback": () => {
          state.turnstileToken = "";
        },
        "error-callback": () => {
          state.turnstileToken = "";
        }
      });
    });
  }

  function resetTurnstile() {
    state.turnstileToken = "";
    if (window.turnstile && state.turnstileWidgetId !== null) {
      try {
        window.turnstile.reset(state.turnstileWidgetId);
      } catch (_) {}
    }
  }

  function renderLogin() {
    const hasAdmin = Boolean(state.authConfig && state.authConfig.admin_login);
    const hasTurnstile = Boolean(state.authConfig && state.authConfig.turnstile_site_key);

    const card = el("div", { className: "login-card" }, [
      el("div", { className: "login-mark" }, [
        el("img", { src: "/assets/octopus-glyph.png", alt: "Octopus" }),
        el("h1", { textContent: t("Connect to Octopus") })
      ])
    ]);

    if (hasAdmin) {
      card.appendChild(
        el("div", { className: "login-tabs" }, [
          el("button", {
            type: "button",
            className: `login-tab ${state.loginMode === "admin" ? "active" : ""}`,
            textContent: t("Admin sign-in"),
            onClick: () => {
              state.loginMode = "admin";
              state.error = "";
              render();
            }
          }),
          el("button", {
            type: "button",
            className: `login-tab ${state.loginMode === "token" ? "active" : ""}`,
            textContent: t("Token sign-in"),
            onClick: () => {
              state.loginMode = "token";
              state.error = "";
              render();
            }
          })
        ])
      );
    }

    const errorBox = el("div", {
      className: "error-banner error-banner-inline",
      textContent: state.error ? t(state.error) : ""
    });
    if (!state.error) {
      errorBox.hidden = true;
    }
    card.appendChild(errorBox);

    const submitBtn = el("button", {
      type: "submit",
      className: "btn btn-primary btn-full",
      disabled: state.busy,
      textContent: state.busy ? t("Signing in…") : t("Sign in")
    });

    const showLoginError = (msg) => {
      state.error = msg;
      errorBox.textContent = t(msg);
      errorBox.hidden = !msg;
    };

    const form = el("form", {
      onSubmit: async (e) => {
        e.preventDefault();
        if (state.busy) return;
        let turnstileToken = state.turnstileToken;
        if (hasTurnstile && !turnstileToken && window.turnstile && state.turnstileWidgetId !== null) {
          try {
            turnstileToken = window.turnstile.getResponse(state.turnstileWidgetId) || "";
          } catch (_) {}
        }
        if (hasTurnstile && !turnstileToken) {
          showLoginError("Complete a new human verification and try again.");
          return;
        }
        const isAdmin = hasAdmin && state.loginMode === "admin";
        const username = isAdmin ? form.elements.username.value : "";
        const password = isAdmin ? form.elements.password.value : "";
        const token = isAdmin ? "" : form.elements.token.value.trim();

        state.busy = true;
        showLoginError("");
        submitBtn.disabled = true;
        submitBtn.textContent = t("Signing in…");
        try {
          if (isAdmin) {
            await apiFetch("/auth/login", {
              method: "POST",
              body: JSON.stringify({
                username,
                password,
                turnstile_token: hasTurnstile ? turnstileToken : undefined
              })
            });
          } else {
            await apiFetch("/auth/token", {
              method: "POST",
              body: JSON.stringify({
                token,
                turnstile_token: hasTurnstile ? turnstileToken : undefined
              })
            });
          }
          state.authenticated = true;
          state.turnstileToken = "";
          state.turnstileWidgetId = null;
          state.screen = "home";
          state.selectedTaskId = "home";
          await refreshWorkspace(true);
          startPolling();
          render();
        } catch (err) {
          showLoginError(err.message || "Could not reach Octopus");
          resetTurnstile();
        } finally {
          state.busy = false;
          if (!state.authenticated) {
            submitBtn.disabled = false;
            submitBtn.textContent = t("Sign in");
          }
        }
      }
    });

    if (hasAdmin && state.loginMode === "admin") {
      form.appendChild(
        el("div", { className: "form-group" }, [
          el("label", { className: "form-label", for: "login-username", textContent: t("Username") }),
          el("input", {
            id: "login-username",
            name: "username",
            type: "text",
            autocomplete: "username",
            required: true,
            className: "text-input"
          })
        ])
      );
      form.appendChild(
        el("div", { className: "form-group" }, [
          el("label", { className: "form-label", for: "login-password", textContent: t("Password") }),
          el("input", {
            id: "login-password",
            name: "password",
            type: "password",
            autocomplete: "current-password",
            required: true,
            className: "text-input"
          })
        ])
      );
    } else {
      form.appendChild(
        el("div", { className: "form-group" }, [
          el("label", { className: "form-label", for: "login-token", textContent: t("Connection token") }),
          el("input", {
            id: "login-token",
            name: "token",
            type: "password",
            autocomplete: "off",
            required: true,
            placeholder: "64-hex OCTOPUS_TOKEN",
            className: "text-input"
          })
        ])
      );
    }

    let tsBox = null;
    if (hasTurnstile) {
      tsBox = el("div", { className: "turnstile-box" });
      form.appendChild(tsBox);
    }

    form.appendChild(submitBtn);

    card.appendChild(form);

    const shell = el("div", { className: "login-shell" }, [
      el("div", { className: "login-topbar" }, [
        el("div", { className: "brand-inline" }, [
          el("img", { src: "/assets/octopus-glyph.png", alt: "Octopus" }),
          el("span", { textContent: "Octopus" })
        ]),
        buildLangSelect()
      ]),
      el("div", { className: "login-main" }, [card])
    ]);

    const root = document.getElementById("root");
    root.textContent = "";
    root.appendChild(shell);

    if (tsBox) {
      mountTurnstile(tsBox);
    }
  }

  function screenTitle() {
    switch (state.screen) {
      case "home": return t("Home");
      case "projects": return t("Projects");
      case "agents": return t("Agents");
      case "tasks": {
        if (state.selectedProjectId && state.overview) {
          const found = state.overview.projects.find((p) => p.id === state.selectedProjectId);
          if (found) return found.name;
        }
        return t("Tasks");
      }
      case "task":
        return (state.conversation && state.conversation.task && state.conversation.task.title) || t("Tasks");
      case "applications": return t("Applications");
      case "settings": return t("Settings");
      case "plugins": return t("Plugins");
      case "drivers": return t("Drivers");
      case "new_project": return t("New Project");
      case "new_agent": return t("New Agent");
      case "new_task": return t("New Task");
      default: return "Octopus";
    }
  }

  function isTasksGroup() {
    return ["tasks", "task", "projects", "agents", "new_project", "new_agent", "new_task"].includes(state.screen);
  }

  function navigate(screen, opts) {
    opts = opts || {};
    state.screen = screen;
    state.drawerOpen = false;
    state.error = "";
    state.notice = "";
    if (opts.projectId !== undefined) state.selectedProjectId = opts.projectId;
    if (screen === "home") {
      state.selectedTaskId = "home";
      state.conversation = null;
      refreshWorkspace(true);
    } else if (screen === "task" && opts.taskId) {
      state.selectedTaskId = opts.taskId;
      state.conversation = null;
      refreshWorkspace(true);
    } else if (screen === "settings") {
      loadSettings(false);
    } else if (screen === "plugins") {
      loadPlugin(true);
    } else {
      refreshWorkspace(false);
    }
    render();
  }

  async function refreshWorkspace(loadConversation, silent) {
    try {
      const overview = await apiFetch("/api/v1/overview");
      let conversation = state.conversation;
      const shouldLoadTask = loadConversation || state.screen === "home" || state.screen === "task";
      if (shouldLoadTask) {
        const taskId = state.screen === "home" ? "home" : state.selectedTaskId;
        if (taskId) {
          conversation = await apiFetch(`/api/v1/tasks/${encodeURIComponent(taskId)}`);
        }
      }
      const sig = JSON.stringify({ overview, conversation });
      state.overview = overview;
      state.conversation = conversation;
      if (!silent || sig !== state.lastWorkspaceSig) {
        state.lastWorkspaceSig = sig;
        render();
      }
    } catch (err) {
      if (!silent) {
        state.error = err.message || "Could not reach Octopus";
        render();
      }
    }
  }

  async function loadSettings(refresh) {
    state.busy = true;
    state.error = "";
    render();
    try {
      const suffix = refresh ? "?refresh=true" : "";
      state.settings = await apiFetch(`/api/v1/settings/main${suffix}`);
    } catch (err) {
      state.error = err.message || "Could not load model capabilities";
    } finally {
      state.busy = false;
      render();
    }
  }

  async function loadPlugin(refresh) {
    try {
      const suffix = refresh ? "?refresh=true" : "";
      state.plugin = await apiFetch(`/api/v1/plugins/codex${suffix}`);
      render();
    } catch (err) {
      state.error = err.message || "Could not reach Octopus";
      render();
    }
  }

  async function runPluginAction(action) {
    state.busy = true;
    state.error = "";
    render();
    try {
      state.plugin = await apiFetch(`/api/v1/plugins/codex/${encodeURIComponent(action)}`, {
        method: "POST",
        body: "{}"
      });
      await refreshWorkspace(false);
    } catch (err) {
      state.error = err.message || "Could not reach Octopus";
    } finally {
      state.busy = false;
      render();
    }
  }

  function startPolling() {
    stopPolling();
    const tick = async () => {
      if (!state.authenticated) return;
      if (!document.hidden && !state.busy) {
        if (state.screen === "plugins") {
          await loadPlugin(false);
        } else if (state.screen === "home" || state.screen === "task") {
          await refreshWorkspace(true, true);
        } else if (isTasksGroup() || state.screen === "applications") {
          await refreshWorkspace(false, true);
        }
      }
      const isBusyTurn =
        (state.conversation && state.conversation.task && ["queued", "running"].includes(state.conversation.task.status)) ||
        (state.plugin && (state.plugin.installing || state.plugin.login));
      state.pollTimer = setTimeout(tick, isBusyTurn ? 1200 : 3500);
    };
    state.pollTimer = setTimeout(tick, 2000);
  }

  function stopPolling() {
    if (state.pollTimer) {
      clearTimeout(state.pollTimer);
      state.pollTimer = null;
    }
  }

  function renderNavRail() {
    const items = [
      { id: "home", icon: "⌂", label: t("Home") },
      { id: "tasks", icon: "☰", label: t("Tasks") },
      { id: "projects", icon: "◫", label: t("Projects") },
      { id: "agents", icon: "◎", label: t("Agents") },
      { id: "applications", icon: "❖", label: t("Applications") },
      { id: "plugins", icon: "⬡", label: t("Plugins") },
      { id: "drivers", icon: "▣", label: t("Drivers") },
      { id: "settings", icon: "⚙", label: t("Settings") }
    ];
    const rail = el("nav", { className: `nav-rail ${state.drawerOpen ? "open" : ""}`, "aria-label": t("Navigation") });
    for (const item of items) {
      const active =
        state.screen === item.id ||
        (item.id === "tasks" && ["task", "new_task"].includes(state.screen)) ||
        (item.id === "projects" && state.screen === "new_project") ||
        (item.id === "agents" && state.screen === "new_agent");
      rail.appendChild(
        el(
          "button",
          {
            type: "button",
            className: `nav-item ${active ? "active" : ""}`,
            onClick: () => navigate(item.id, { projectId: item.id === "tasks" ? null : state.selectedProjectId })
          },
          [
            el("span", { className: "nav-icon", textContent: item.icon }),
            el("span", { textContent: item.label })
          ]
        )
      );
    }
    rail.appendChild(el("div", { className: "nav-spacer" }));
    rail.appendChild(el("div", { className: "nav-divider" }));
    rail.appendChild(
      el(
        "button",
        {
          type: "button",
          className: "nav-item",
          onClick: async () => {
            try {
              await apiFetch("/auth/logout", { method: "POST", body: "{}" });
            } catch (_) {}
            state.authenticated = false;
            state.overview = null;
            state.conversation = null;
            stopPolling();
            render();
          }
        },
        [
          el("span", { className: "nav-icon", textContent: "↪" }),
          el("span", { textContent: t("Sign out") })
        ]
      )
    );
    return rail;
  }

  function renderTaskSidebar() {
    if (!isTasksGroup() || !state.overview) return null;
    const ws = state.overview;
    const aside = el("aside", { className: "task-sidebar" });

    aside.appendChild(
      el("button", {
        type: "button",
        className: `sidebar-item ${state.screen === "new_task" && !state.selectedProjectId ? "active" : ""}`,
        onClick: () => navigate("new_task", { projectId: null }),
        textContent: t("All tasks")
      })
    );

    aside.appendChild(
      el("div", { className: "sidebar-section" }, [
        el("span", { textContent: t("Projects") }),
        el("button", {
          type: "button",
          className: "sidebar-add",
          title: t("Add Project"),
          textContent: "+",
          onClick: () => navigate("new_project")
        })
      ])
    );
    if (ws.projects.length === 0) {
      aside.appendChild(el("div", { className: "sidebar-empty", textContent: t("No Projects yet") }));
    } else {
      for (const proj of ws.projects) {
        aside.appendChild(
          el("button", {
            type: "button",
            className: `sidebar-item ${state.selectedProjectId === proj.id ? "active" : ""}`,
            onClick: () => navigate("tasks", { projectId: proj.id })
          }, [el("span", { className: "sidebar-item-title", textContent: proj.name })])
        );
      }
    }

    aside.appendChild(
      el("div", { className: "sidebar-section" }, [
        el("span", { textContent: t("Agents") }),
        el("button", {
          type: "button",
          className: "sidebar-add",
          title: t("Add Agent"),
          textContent: "+",
          onClick: () => navigate("new_agent")
        })
      ])
    );
    for (const agent of ws.agents) {
      aside.appendChild(
        el("button", {
          type: "button",
          className: "sidebar-item",
          onClick: () => navigate("agents")
        }, [el("span", { className: "sidebar-item-title", textContent: agent.name })])
      );
    }

    aside.appendChild(
      el("div", { className: "sidebar-section" }, [
        el("span", { textContent: t("Tasks") }),
        el("button", {
          type: "button",
          className: "sidebar-add",
          title: t("Add Task"),
          textContent: "+",
          onClick: () => navigate("new_task")
        })
      ])
    );
    const filteredTasks = ws.tasks.filter(
      (task) => task.id !== "home" && (!state.selectedProjectId || task.project_id === state.selectedProjectId)
    );
    if (filteredTasks.length === 0) {
      aside.appendChild(el("div", { className: "sidebar-empty", textContent: t("No Tasks yet") }));
    } else {
      for (const task of filteredTasks) {
        aside.appendChild(
          el("button", {
            type: "button",
            className: `sidebar-item ${state.screen === "task" && state.selectedTaskId === task.id ? "active" : ""}`,
            onClick: () => navigate("task", { taskId: task.id })
          }, [
            el("span", { className: "sidebar-item-title", textContent: task.title }),
            el("span", { className: `status-dot ${task.status}`, title: t(STATUS_LABELS[task.status] || task.status) })
          ])
        );
      }
    }

    return aside;
  }

  function renderChatView() {
    const conv = state.conversation;
    const scroll = el("div", { className: "content-scroll" });
    const col = el("div", { className: "centered-column" });

    if (!conv) {
      col.appendChild(el("div", { className: "muted-note", textContent: "…" }));
    } else {
      if (conv.messages.length === 0) {
        col.appendChild(
          el("div", { className: "welcome-block" }, [
            el("img", { src: "/assets/octopus-glyph.png", alt: "Octopus" }),
            el("h2", { textContent: t("How can I help?") })
          ])
        );
      } else {
        const list = el("div", { className: "messages-list" });
        for (const msg of conv.messages) {
          const speakerMap = {
            user: t("You"),
            assistant: "Octopus",
            tool: t("Workspace"),
            error: t("Turn failed")
          };
          const bodyText = msg.role === "error" ? t(msg.text) : msg.text;
          list.appendChild(
            el("div", { className: `message-card ${msg.role}` }, [
              el("div", { className: "message-speaker", textContent: speakerMap[msg.role] || msg.role }),
              msg.role === "tool"
                ? el("div", { className: "message-body", textContent: bodyText })
                : renderFormattedText(bodyText)
            ])
          );
        }
        col.appendChild(list);
      }

      const isTurnBusy = conv.task && (conv.task.status === "queued" || conv.task.status === "running");
      if (isTurnBusy) {
        col.appendChild(
          el("div", { className: "status-row" }, [
            el("span", { className: `status-dot ${conv.task.status}` }),
            el("span", { textContent: t(STATUS_LABELS[conv.task.status] || conv.task.status) })
          ])
        );
      }
    }

    scroll.appendChild(col);

    const isTurnBusy = conv && conv.task && (conv.task.status === "queued" || conv.task.status === "running");
    const taskId = state.screen === "home" ? "home" : state.selectedTaskId;

    const sendNow = async () => {
      const text = state.draftMessage.trim();
      if (!text || state.busy || isTurnBusy) return;
      state.busy = true;
      state.error = "";
      render();
      try {
        const reqId = stableRequestId(`${taskId}:${text}`);
        await apiFetch(`/api/v1/tasks/${encodeURIComponent(taskId)}/messages`, {
          method: "POST",
          body: JSON.stringify({ id: reqId, text })
        });
        state.draftMessage = "";
        clearRetry();
        await refreshWorkspace(true);
      } catch (err) {
        state.error = err.message || "Could not reach Octopus";
      } finally {
        state.busy = false;
        render();
      }
    };

    const textarea = el("textarea", {
      className: "composer-input",
      rows: 2,
      placeholder: t("Message Octopus"),
      value: state.draftMessage,
      disabled: state.busy || isTurnBusy,
      onInput: (e) => {
        state.draftMessage = e.target.value;
      },
      onKeydown: (e) => {
        if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
          e.preventDefault();
          sendNow();
        }
      }
    });

    const composer = el("div", { className: "composer-wrap" }, [
      el("div", { className: "composer-inner" }, [
        textarea,
        el("button", {
          type: "button",
          className: "btn btn-primary",
          disabled: state.busy || isTurnBusy,
          textContent: state.busy || isTurnBusy ? "…" : t("Send"),
          onClick: sendNow
        })
      ])
    ]);

    return { scroll, composer, autoTail: true };
  }

  function renderProjectsView() {
    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [
        el("h2", { textContent: t("Projects") }),
        el("button", {
          type: "button",
          className: "btn btn-primary",
          textContent: `+ ${t("New Project")}`,
          onClick: () => navigate("new_project")
        })
      ])
    ]);
    const projects = (state.overview && state.overview.projects) || [];
    if (projects.length === 0) {
      col.appendChild(el("div", { className: "card muted-note", textContent: t("No Projects yet") }));
    } else {
      for (const proj of projects) {
        col.appendChild(
          el("button", {
            type: "button",
            className: "list-item",
            onClick: () => navigate("tasks", { projectId: proj.id })
          }, [
            el("div", { className: "item-title", textContent: proj.name }),
            el("span", { className: "muted-note", textContent: "→" })
          ])
        );
      }
    }
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderNewProjectView() {
    const form = el("form", {
      className: "card",
      onSubmit: async (e) => {
        e.preventDefault();
        if (state.busy) return;
        state.busy = true;
        state.error = "";
        render();
        try {
          await apiFetch("/api/v1/projects", {
            method: "POST",
            body: JSON.stringify({ name: form.elements.name.value })
          });
          await refreshWorkspace(false);
          navigate("projects");
        } catch (err) {
          state.error = err.message || "Could not reach Octopus";
        } finally {
          state.busy = false;
          render();
        }
      }
    }, [
      el("div", { className: "form-group" }, [
        el("label", { className: "form-label", for: "proj-name", textContent: t("Project name") }),
        el("input", { id: "proj-name", name: "name", type: "text", required: true, maxLength: 120, className: "text-input" })
      ]),
      el("div", { className: "btn-row" }, [
        el("button", { type: "submit", className: "btn btn-primary", disabled: state.busy, textContent: t("Create Project") }),
        el("button", { type: "button", className: "btn", textContent: t("Cancel"), onClick: () => navigate("projects") })
      ])
    ]);
    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [el("h2", { textContent: t("New Project") })]),
      form
    ]);
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderAgentsView() {
    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [
        el("h2", { textContent: t("Agents") }),
        el("button", {
          type: "button",
          className: "btn btn-primary",
          textContent: `+ ${t("New Agent")}`,
          onClick: () => navigate("new_agent")
        })
      ])
    ]);
    const agents = (state.overview && state.overview.agents) || [];
    for (const agent of agents) {
      const model = agent.model || t("Model unconfigured");
      const detailParts = [providerLabel(agent.provider), model];
      if (agent.workspace_commands) detailParts.push(t("Workspace commands"));
      col.appendChild(
        el("div", { className: "list-item" }, [
          el("div", {}, [
            el("div", { className: "item-title", textContent: agent.name }),
            el("div", { className: "item-sub", textContent: detailParts.join(" · ") })
          ])
        ])
      );
    }
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderNewAgentView() {
    const ws = state.overview;
    const providers = (ws && ws.providers) || [];
    const defaultProvider =
      providers.find((p) => ws && ws.provider === providerLabel(p)) || providers[0] || "";

    const form = el("form", {
      className: "card",
      onSubmit: async (e) => {
        e.preventDefault();
        if (state.busy) return;
        state.busy = true;
        state.error = "";
        render();
        try {
          const payload = {
            name: form.elements.name.value,
            model: form.elements.model.value,
            instructions: form.elements.instructions.value,
            workspace_commands: Boolean(form.elements.commands.checked)
          };
          if (form.elements.provider && form.elements.provider.value) {
            payload.provider = form.elements.provider.value;
          }
          await apiFetch("/api/v1/agents", {
            method: "POST",
            body: JSON.stringify(payload)
          });
          await refreshWorkspace(false);
          navigate("agents");
        } catch (err) {
          state.error = err.message || "Could not reach Octopus";
        } finally {
          state.busy = false;
          render();
        }
      }
    });

    form.appendChild(
      el("div", { className: "form-group" }, [
        el("label", { className: "form-label", for: "agent-name", textContent: t("Agent name") }),
        el("input", { id: "agent-name", name: "name", type: "text", required: true, maxLength: 120, className: "text-input" })
      ])
    );

    if (providers.length > 0) {
      form.appendChild(
        el("div", { className: "form-group" }, [
          el("label", { className: "form-label", for: "agent-provider", textContent: t("Provider") }),
          el(
            "select",
            { id: "agent-provider", name: "provider", className: "select-input" },
            providers.map((p) =>
              el("option", { value: p, selected: p === defaultProvider, textContent: providerLabel(p) })
            )
          )
        ])
      );
    }

    form.appendChild(
      el("div", { className: "form-group" }, [
        el("label", { className: "form-label", for: "agent-model", textContent: t("Model ID") }),
        el("input", { id: "agent-model", name: "model", type: "text", maxLength: 256, className: "text-input" })
      ])
    );
    form.appendChild(
      el("div", { className: "form-group" }, [
        el("label", { className: "form-label", for: "agent-inst", textContent: t("Instructions") }),
        el("textarea", { id: "agent-inst", name: "instructions", className: "textarea-input" })
      ])
    );
    form.appendChild(
      el("label", { className: "checkbox-row" }, [
        el("input", { name: "commands", type: "checkbox" }),
        el("span", { textContent: t("Allow workspace commands") })
      ])
    );
    form.appendChild(
      el("div", { className: "btn-row" }, [
        el("button", { type: "submit", className: "btn btn-primary", disabled: state.busy, textContent: t("Create Agent") }),
        el("button", { type: "button", className: "btn", textContent: t("Cancel"), onClick: () => navigate("agents") })
      ])
    );

    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [el("h2", { textContent: t("New Agent") })]),
      form
    ]);
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderTasksView() {
    const ws = state.overview;
    const tasks = ((ws && ws.tasks) || []).filter(
      (task) => task.id !== "home" && (!state.selectedProjectId || task.project_id === state.selectedProjectId)
    );
    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [
        el("h2", { textContent: screenTitle() }),
        el("button", {
          type: "button",
          className: "btn btn-primary",
          textContent: `+ ${t("New Task")}`,
          onClick: () => navigate("new_task")
        })
      ])
    ]);
    if (tasks.length === 0) {
      col.appendChild(el("div", { className: "card muted-note", textContent: t("No Tasks yet") }));
    } else {
      for (const task of tasks) {
        col.appendChild(
          el("button", {
            type: "button",
            className: "list-item",
            onClick: () => navigate("task", { taskId: task.id })
          }, [
            el("div", { className: "item-title", textContent: task.title }),
            el("span", { className: `badge ${task.status === "failed" ? "error" : ""}` }, [
              el("span", { className: `status-dot ${task.status}` }),
              el("span", { textContent: t(STATUS_LABELS[task.status] || task.status) })
            ])
          ])
        );
      }
    }
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderNewTaskView() {
    const ws = state.overview;
    const projects = [{ id: "home", name: t("Home") }].concat((ws && ws.projects) || []);
    const agents = (ws && ws.agents) || [];
    const defaultProj = state.selectedProjectId || "home";

    const form = el("form", {
      className: "card",
      onSubmit: async (e) => {
        e.preventDefault();
        if (state.busy) return;
        const text = form.elements.text.value;
        const rawTitle = form.elements.title.value.trim();
        const title = rawTitle || text.trim().slice(0, 60);
        const payload = {
          id: "",
          title,
          project_id: form.elements.project.value,
          agent_id: form.elements.agent.value,
          text,
          action: form.elements.shell.checked ? "command" : "chat"
        };
        payload.id = stableRequestId(JSON.stringify(payload));
        state.busy = true;
        state.error = "";
        render();
        try {
          const created = await apiFetch("/api/v1/tasks", {
            method: "POST",
            body: JSON.stringify(payload)
          });
          clearRetry();
          navigate("task", { taskId: created.id });
        } catch (err) {
          state.error = err.message || "Could not reach Octopus";
        } finally {
          state.busy = false;
          render();
        }
      }
    }, [
      el("div", { className: "form-group" }, [
        el("label", { className: "form-label", for: "task-title", textContent: t("Task name") }),
        el("input", { id: "task-title", name: "title", type: "text", maxLength: 120, className: "text-input" })
      ]),
      el("div", { className: "form-group" }, [
        el("label", { className: "form-label", for: "task-proj", textContent: t("Project") }),
        el(
          "select",
          { id: "task-proj", name: "project", className: "select-input" },
          projects.map((p) => el("option", { value: p.id, selected: p.id === defaultProj, textContent: p.name }))
        )
      ]),
      el("div", { className: "form-group" }, [
        el("label", { className: "form-label", for: "task-agent", textContent: t("Agent") }),
        el(
          "select",
          { id: "task-agent", name: "agent", className: "select-input" },
          agents.map((a) => el("option", { value: a.id, selected: a.id === "octopus", textContent: a.name }))
        )
      ]),
      el("label", { className: "checkbox-row" }, [
        el("input", { name: "shell", type: "checkbox" }),
        el("span", { textContent: t("Run as a shell command") })
      ]),
      el("div", { className: "form-group" }, [
        el("label", { className: "form-label", for: "task-text", textContent: t("Describe the task") }),
        el("textarea", { id: "task-text", name: "text", required: true, className: "textarea-input" })
      ]),
      el("div", { className: "btn-row" }, [
        el("button", { type: "submit", className: "btn btn-primary", disabled: state.busy, textContent: t("Start Task") }),
        el("button", { type: "button", className: "btn", textContent: t("Cancel"), onClick: () => navigate("tasks") })
      ])
    ]);

    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [el("h2", { textContent: t("What should Octopus work on?") })]),
      form
    ]);
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderApplicationsView() {
    const ws = state.overview;
    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [el("h2", { textContent: t("Applications") })])
    ]);
    if (!ws || ws.providers.length === 0) {
      col.appendChild(
        el("div", { className: "card muted-note", textContent: t("No model provider connected") })
      );
    } else {
      for (const provider of ws.providers) {
        const label = providerLabel(provider);
        const isHome = ws.provider === label;
        col.appendChild(
          el("div", { className: "list-item" }, [
            el("div", {}, [
              el("div", { className: "item-title", textContent: label }),
              isHome ? el("div", { className: "item-sub", textContent: t("Home provider") }) : null
            ]),
            isHome ? el("span", { className: "badge", textContent: t("Home") }) : null
          ])
        );
      }
    }
    for (const app of (ws && ws.applications) || []) {
      col.appendChild(
        el("div", { className: "list-item" }, [
          el("div", {}, [
            el("div", { className: "item-title", textContent: app.name }),
            el("div", { className: "item-sub", textContent: t(app.detail) })
          ])
        ])
      );
    }
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderSettingsView() {
    const s = state.settings;
    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [
        el("h2", { textContent: t("Settings") }),
        el("button", {
          type: "button",
          className: "btn",
          disabled: state.busy,
          textContent: t("Refresh model capabilities"),
          onClick: () => loadSettings(true)
        })
      ])
    ]);

    if (state.notice) {
      col.appendChild(el("div", { className: "card", textContent: t(state.notice) }));
    }

    const card = el("div", { className: "card" }, [
      el("div", { className: "item-title", textContent: t("Main model") })
    ]);

    if (!s) {
      card.appendChild(el("div", { className: "item-sub", textContent: t("Loading model capabilities…") }));
    } else {
      card.appendChild(
        el("div", {
          className: "item-sub mb-14",
          textContent: `${providerLabel(s.provider)} · ${s.model || t("Model unconfigured")}`
        })
      );
      const caps = s.capabilities;
      if (!caps) {
        card.appendChild(el("div", { className: "muted-note", textContent: t("Could not load model capabilities") }));
      } else {
        const form = el("form", {
          onSubmit: async (e) => {
            e.preventDefault();
            if (state.busy) return;
            state.busy = true;
            state.error = "";
            state.notice = "";
            render();
            try {
              const rawReasoning = form.elements.reasoning ? form.elements.reasoning.value : "auto";
              const reasoning = rawReasoning === "auto" ? null : JSON.parse(rawReasoning);
              const webSearch = form.elements.web_search ? Boolean(form.elements.web_search.checked) : false;
              state.settings = await apiFetch("/api/v1/settings/main", {
                method: "POST",
                body: JSON.stringify({
                  provider: s.provider,
                  model: s.model,
                  options: { reasoning, web_search: webSearch }
                })
              });
              state.notice = "Settings saved";
            } catch (err) {
              state.error = err.message || "Could not reach Octopus";
            } finally {
              state.busy = false;
              render();
            }
          }
        });

        if (caps.reasoning_values && caps.reasoning_values.length > 0) {
          const defaultLabel =
            caps.reasoning_default !== null && caps.reasoning_default !== undefined
              ? `${t("Provider default")} · ${reasoningLabel(caps.reasoning_default)}`
              : t("Provider default");
          const currentKey =
            s.options && s.options.reasoning !== null && s.options.reasoning !== undefined
              ? JSON.stringify(s.options.reasoning)
              : "auto";
          const opts = [el("option", { value: "auto", selected: currentKey === "auto", textContent: defaultLabel })];
          for (const val of caps.reasoning_values) {
            const key = JSON.stringify(val);
            opts.push(el("option", { value: key, selected: currentKey === key, textContent: reasoningLabel(val) }));
          }
          form.appendChild(
            el("div", { className: "form-group" }, [
              el("label", { className: "form-label", for: "set-reasoning", textContent: t("Thinking level") }),
              el("select", { id: "set-reasoning", name: "reasoning", className: "select-input" }, opts)
            ])
          );
        } else {
          form.appendChild(
            el("div", {
              className: "muted-note mb-10",
              textContent: t("This model does not advertise thinking levels")
            })
          );
        }

        if (caps.web_search) {
          form.appendChild(
            el("label", { className: "checkbox-row" }, [
              el("input", { name: "web_search", type: "checkbox", checked: Boolean(s.options && s.options.web_search) }),
              el("span", { textContent: t("OpenRouter web search") })
            ])
          );
        }

        if (
          caps.web_search ||
          (caps.reasoning_values && caps.reasoning_values.length > 0) ||
          (s.options && (s.options.reasoning !== null || s.options.web_search))
        ) {
          form.appendChild(
            el("div", { className: "btn-row" }, [
              el("button", { type: "submit", className: "btn btn-primary", disabled: state.busy, textContent: t("Save settings") })
            ])
          );
        }
        card.appendChild(form);
      }
    }

    col.appendChild(card);
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderPluginsView() {
    const p = state.plugin;
    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [
        el("h2", { textContent: t("Plugins") }),
        el("button", {
          type: "button",
          className: "btn",
          disabled: state.busy,
          textContent: t("Refresh plugin status"),
          onClick: () => loadPlugin(true)
        })
      ])
    ]);

    const card = el("div", { className: "card" }, [
      el("div", { className: "item-title", textContent: "Codex" }),
      el("div", { className: "item-sub mb-12", textContent: t("Main Agent tool · Hooks + MCP") })
    ]);

    if (!p) {
      card.appendChild(el("div", { className: "muted-note", textContent: "…" }));
    } else {
      if (p.notice) {
        card.appendChild(el("div", { className: "muted-note mb-10", textContent: t(p.notice) }));
      }
      if (!p.installed) {
        card.appendChild(el("div", { className: "muted-note", textContent: t("Codex runs on the Linux server") }));
        card.appendChild(
          el("div", { className: "btn-row" }, [
            el("button", {
              type: "button",
              className: "btn btn-primary",
              disabled: state.busy || p.installing,
              textContent: p.installing ? t("Installing Codex…") : t("Install Codex"),
              onClick: () => runPluginAction("install")
            })
          ])
        );
      } else if (p.login) {
        card.appendChild(
          el("div", { className: "muted-note", textContent: t("Enter the device code on the official ChatGPT page") })
        );
        card.appendChild(el("div", { className: "device-code", textContent: p.login.code }));
        const btns = el("div", { className: "btn-row" }, [
          el("button", {
            type: "button",
            className: "btn",
            textContent: t("Copy device code"),
            onClick: async (e) => {
              try {
                await navigator.clipboard.writeText(p.login.code);
                e.target.textContent = t("Copied");
              } catch (_) {}
            }
          })
        ]);
        try {
          const parsed = new URL(p.login.url);
          if (parsed.protocol === "https:" && parsed.hostname === "auth.openai.com" && parsed.pathname === "/codex/device") {
            btns.appendChild(
              el("a", {
                href: parsed.toString(),
                target: "_blank",
                rel: "noopener noreferrer",
                className: "btn btn-primary",
                textContent: t("Open ChatGPT sign-in")
              })
            );
          }
        } catch (_) {}
        btns.appendChild(
          el("button", {
            type: "button",
            className: "btn",
            disabled: state.busy,
            textContent: t("Cancel sign-in"),
            onClick: () => runPluginAction("cancel")
          })
        );
        card.appendChild(btns);
      } else {
        card.appendChild(
          el("div", {
            className: "muted-note",
            textContent: p.signed_in ? t("Signed in to ChatGPT") : t("ChatGPT sign-in required")
          })
        );
        card.appendChild(
          el("div", {
            className: "muted-note mt-4",
            textContent: p.enabled ? t("Enabled for Main") : t("Disabled for Main")
          })
        );
        const btns = el("div", { className: "btn-row" });
        if (p.signed_in) {
          btns.appendChild(
            el("button", {
              type: "button",
              className: "btn",
              disabled: state.busy,
              textContent: t("Sign out of ChatGPT"),
              onClick: () => runPluginAction("sign-out")
            })
          );
        } else {
          btns.appendChild(
            el("button", {
              type: "button",
              className: "btn btn-primary",
              disabled: state.busy,
              textContent: t("Sign in with ChatGPT"),
              onClick: () => runPluginAction("sign-in")
            })
          );
        }
        if (p.enabled) {
          btns.appendChild(
            el("button", {
              type: "button",
              className: "btn",
              disabled: state.busy,
              textContent: t("Disable for Main"),
              onClick: () => runPluginAction("disable")
            })
          );
        } else if (p.signed_in) {
          btns.appendChild(
            el("button", {
              type: "button",
              className: "btn btn-primary",
              disabled: state.busy,
              textContent: t("Enable for Main"),
              onClick: () => runPluginAction("enable")
            })
          );
        }
        card.appendChild(btns);
      }
    }

    col.appendChild(card);
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderDriversView() {
    const col = el("div", { className: "centered-column" }, [
      el("div", { className: "page-header" }, [el("h2", { textContent: t("Drivers") })]),
      el("div", { className: "card" }, [
        el("div", { className: "item-title", textContent: t("Container") }),
        el("div", { className: "item-sub", textContent: "Rootless Podman · crun" }),
        state.overview && state.overview.image
          ? el("div", { className: "item-sub", textContent: state.overview.image })
          : null
      ])
    ]);
    return { scroll: el("div", { className: "content-scroll" }, [col]) };
  }

  function renderApp() {
    const topbar = el("header", { className: "topbar" }, [
      el("div", { className: "topbar-left" }, [
        el("button", {
          type: "button",
          className: "icon-btn mobile-only",
          "aria-label": t("Navigation"),
          textContent: "☰",
          onClick: () => {
            state.drawerOpen = !state.drawerOpen;
            render();
          }
        }),
        el("div", { className: "brand-inline" }, [
          el("img", { src: "/assets/octopus-glyph.png", alt: "Octopus" }),
          el("span", { className: "topbar-title", textContent: screenTitle() })
        ])
      ]),
      el("div", { className: "topbar-right" }, [buildLangSelect()])
    ]);

    let view;
    switch (state.screen) {
      case "home":
      case "task":
        view = renderChatView();
        break;
      case "projects":
        view = renderProjectsView();
        break;
      case "new_project":
        view = renderNewProjectView();
        break;
      case "agents":
        view = renderAgentsView();
        break;
      case "new_agent":
        view = renderNewAgentView();
        break;
      case "tasks":
        view = renderTasksView();
        break;
      case "new_task":
        view = renderNewTaskView();
        break;
      case "applications":
        view = renderApplicationsView();
        break;
      case "settings":
        view = renderSettingsView();
        break;
      case "plugins":
        view = renderPluginsView();
        break;
      case "drivers":
        view = renderDriversView();
        break;
      default:
        view = renderChatView();
    }

    const mainPane = el("main", { className: "main-pane" });
    if (state.error) {
      mainPane.appendChild(
        el("div", { className: "error-banner" }, [
          el("span", { textContent: t(state.error) }),
          el("button", {
            type: "button",
            className: "icon-btn",
            textContent: "×",
            onClick: () => {
              state.error = "";
              render();
            }
          })
        ])
      );
    }
    mainPane.appendChild(view.scroll);
    if (view.composer) {
      mainPane.appendChild(view.composer);
    }

    const backdrop = el("div", {
      className: `drawer-backdrop ${state.drawerOpen ? "open" : ""}`,
      onClick: () => {
        state.drawerOpen = false;
        render();
      }
    });

    const body = el("div", { className: "workspace-body" }, [
      backdrop,
      renderNavRail(),
      renderTaskSidebar(),
      mainPane
    ]);

    const shell = el("div", { className: "app-shell" }, [topbar, body]);
    const root = document.getElementById("root");
    const prevScroll = root.querySelector(".content-scroll");
    const prevAtBottom = prevScroll
      ? prevScroll.scrollHeight - prevScroll.scrollTop - prevScroll.clientHeight < 48
      : true;
    const prevTop = prevScroll ? prevScroll.scrollTop : 0;
    const prevComposer = root.querySelector(".composer-input");
    const hadComposerFocus = Boolean(prevComposer && document.activeElement === prevComposer);
    const prevSelStart = hadComposerFocus ? prevComposer.selectionStart : null;
    const prevSelEnd = hadComposerFocus ? prevComposer.selectionEnd : null;

    root.textContent = "";
    root.appendChild(shell);

    if (view.autoTail && prevAtBottom) {
      view.scroll.scrollTop = view.scroll.scrollHeight;
    } else if (prevScroll) {
      view.scroll.scrollTop = prevTop;
    }
    if (hadComposerFocus) {
      const nextComposer = root.querySelector(".composer-input");
      if (nextComposer && !nextComposer.disabled) {
        nextComposer.focus();
        if (prevSelStart !== null && prevSelEnd !== null) {
          nextComposer.setSelectionRange(prevSelStart, prevSelEnd);
        }
      }
    }
  }

  function render() {
    if (!state.authenticated) {
      renderLogin();
    } else {
      renderApp();
    }
  }

  async function boot() {
    try {
      const cfg = await apiFetch("/auth/config");
      state.authConfig = cfg;
      state.loginMode = cfg.admin_login ? "admin" : "token";
      state.authenticated = Boolean(cfg.authenticated);
      if (state.authenticated) {
        await refreshWorkspace(true);
        startPolling();
      }
    } catch (err) {
      state.error = err.message || "Could not reach Octopus";
    }
    render();
  }

  boot();
})();
