import { parseArgs } from "node:util";
import { Console } from "node:console";
import { fileURLToPath } from "node:url";
import { createHash, randomUUID } from "node:crypto";
import { createInterface } from "node:readline";
import { readFile, realpath } from "node:fs/promises";
import { dirname, isAbsolute, relative, resolve, sep } from "node:path";
import {
  DefaultResourceLoader,
  ModelRuntime,
  SessionManager,
  SettingsManager,
  createAgentSession,
} from "@earendil-works/pi-coding-agent";

const runtimeDirectory = dirname(fileURLToPath(import.meta.url));
const diagnosticConsole = new Console({ stdout: process.stderr, stderr: process.stderr });

function emit(event) {
  process.stdout.write(JSON.stringify(event) + "\n");
}

function historyMessage(message, model) {
  const timestamp = Date.now();
  if (message.role === "user") {
    return { role: "user", content: contentParts(message.content), timestamp };
  }
  if (message.role === "tool") {
    return {
      role: "toolResult",
      toolCallId: message.tool_call_id,
      toolName: message.name || "",
      content: contentParts(message.content),
      isError: false,
      timestamp,
    };
  }
  if (message.role !== "assistant") throw new Error("Unsupported Pi history role");
  return {
    role: "assistant",
    content: [
      ...contentParts(message.content),
      ...(message.tool_calls ?? []).map(({ id, function: tool }) => ({
        type: "toolCall", id, name: tool.name, arguments: JSON.parse(tool.arguments),
      })),
    ],
    api: model.api,
    provider: model.provider,
    model: model.id,
    usage: emptyUsage(),
    stopReason: message.tool_calls?.length ? "toolUse" : "stop",
    timestamp,
  };
}

function contentParts(content) {
  if (typeof content === "string") return [{ type: "text", text: content }];
  return (content ?? []).map(part => {
    if (part.type === "text") return { type: "text", text: part.text };
    const image = part.type === "image_url" && /^data:(image\/[\w.+-]+);base64,([\w+/=]+)$/.exec(part.image_url.url);
    if (image) return { type: "image", mimeType: image[1], data: image[2] };
    throw new Error("Pi requires image attachments to be supplied as image data");
  });
}

function emptyUsage() {
  return {
    input: 0, output: 0, cacheRead: 0, cacheWrite: 0, totalTokens: 0,
    cost: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, total: 0 },
  };
}

function normalizedReply(message) {
  const text = message.content.filter(part => part.type === "text").map(part => part.text).join("");
  const reasoning = message.content.filter(part => part.type === "thinking").map(part => part.thinking).join("");
  const toolCalls = message.content.filter(part => part.type === "toolCall").map(part => ({
    id: part.id,
    type: "function",
    function: { name: part.name, arguments: JSON.stringify(part.arguments) },
  }));
  return {
    choices: [{
      message: {
        role: "assistant",
        content: text,
        ...(reasoning ? { reasoning } : {}),
        ...(toolCalls.length ? { tool_calls: toolCalls } : {}),
      },
      finish_reason: toolCalls.length ? "tool_calls" : message.stopReason === "length" ? "length" : "stop",
    }],
    usage: {
      prompt_tokens: message.usage.input + message.usage.cacheRead + message.usage.cacheWrite,
      completion_tokens: message.usage.output,
      total_tokens: message.usage.totalTokens,
    },
  };
}

async function approvedResources(root) {
  if (!root) return {};
  if (!isAbsolute(root)) throw new Error("Pi resource root must be absolute");
  const directory = await realpath(root);
  const manifest = JSON.parse(await readFile(resolve(directory, "resources.json"), "utf8"));
  if (manifest.schema_version !== 1) throw new Error("Unsupported Pi resource manifest version");

  async function approvedPath(path) {
    if (typeof path !== "string" || isAbsolute(path)) throw new Error("Pi resource paths must be relative");
    const file = await realpath(resolve(directory, path));
    const location = relative(directory, file);
    if (!location || isAbsolute(location) || location === ".." || location.startsWith(`..${sep}`)) {
      throw new Error("Pi resource is outside the trusted directory");
    }
    return file;
  }

  const extensions = [];
  for (const entry of manifest.extensions ?? []) {
    if (entry.enabled === false) continue;
    const file = await approvedPath(entry.path);
    const digest = createHash("sha256").update(await readFile(file)).digest("hex");
    if (entry.sha256 !== digest) throw new Error("Pi extension digest differs from the approved version");
    extensions.push(file);
  }
  return {
    extensions,
    skills: await Promise.all((manifest.skills ?? []).map(approvedPath)),
    prompts: await Promise.all((manifest.prompts ?? []).map(approvedPath)),
  };
}

async function turn({ request, apiKey, baseUrl, headers, instructions }, confirm) {
  const resources = await approvedResources(process.env.OCTOPUS_PI_RESOURCE_ROOT);
  const modelRuntime = await ModelRuntime.create({
    credentials: { async read() {}, async list() { return []; } },
    modelsPath: null,
    refreshOnCreate: false,
  });
  const known = modelRuntime.getModel("openrouter", request.model);
  modelRuntime.registerProvider("openrouter", {
    baseUrl,
    apiKey,
    headers,
    api: "openai-completions",
    models: [{
      id: request.model,
      name: known?.name ?? request.model,
      reasoning: known?.reasoning ?? Boolean(request.reasoning?.effort),
      input: known?.input ?? ["text", "image"],
      cost: known?.cost ?? emptyUsage().cost,
      contextWindow: known?.contextWindow ?? 128000,
      maxTokens: request.max_completion_tokens ?? request.max_tokens ?? known?.maxTokens ?? 8192,
      compat: known?.api === "openai-completions" ? known.compat : undefined,
    }],
  });
  const model = modelRuntime.getModel("openrouter", request.model);
  const sessionManager = SessionManager.inMemory(runtimeDirectory);
  const settingsManager = SettingsManager.inMemory({
    compaction: { enabled: false },
    retry: { enabled: false },
  });
  const history = request.messages.filter(message => message.role !== "system" && message.role !== "developer");
  const last = history.at(-1);
  if (!last) throw new Error("Pi turn is missing a message");
  for (const message of last.role === "user" ? history.slice(0, -1) : history) {
    sessionManager.appendMessage(historyMessage(message, model));
  }

  const systemPrompt = request.messages.filter(message => message.role === "system" || message.role === "developer")
    .flatMap(message => contentParts(message.content).map(part => part.text)).join("\n\n");
  const resourceLoader = new DefaultResourceLoader({
    cwd: runtimeDirectory,
    agentDir: runtimeDirectory,
    settingsManager,
    noExtensions: true,
    noSkills: true,
    noPromptTemplates: true,
    noThemes: true,
    additionalExtensionPaths: resources?.extensions ?? [],
    additionalSkillPaths: resources?.skills ?? [],
    additionalPromptTemplatePaths: resources?.prompts ?? [],
    systemPromptOverride: () => systemPrompt,
    appendSystemPromptOverride: () => instructions ? [instructions] : [],
    agentsFilesOverride: () => ({ agentsFiles: [] }),
  });
  await resourceLoader.reload();
  const customTools = (request.tools ?? []).map(({ function: tool }) => ({
    name: tool.name,
    label: tool.name,
    description: tool.description,
    parameters: tool.parameters,
    async execute() { throw new Error("Octopus owns tool execution"); },
  }));
  const effort = request.reasoning?.effort ?? request.reasoning_effort;
  const { session, extensionsResult } = await createAgentSession({
    cwd: runtimeDirectory,
    agentDir: runtimeDirectory,
    sessionManager,
    settingsManager,
    resourceLoader,
    modelRuntime,
    model,
    thinkingLevel: ({ none: "off", minimal: "minimal", low: "low", medium: "medium", high: "high", max: "xhigh", xhigh: "xhigh" })[effort] ?? "off",
    tools: customTools.map(tool => tool.name),
    customTools,
  });
  if (extensionsResult.errors.length) {
    session.dispose();
    throw new Error("An approved Pi extension failed to load");
  }

  let reply;
  const notices = [];
  const unsubscribe = session.subscribe(event => {
    if (event.type === "message_update" && event.assistantMessageEvent.type === "text_delta") {
      emit({ kind: "delta", text: event.assistantMessageEvent.delta });
    }
    if (event.type === "message_end" && event.message.role === "assistant") {
      if (reply) return;
      reply = event.message;
      // Octopus commits calls and their results to the run ledger before the next Pi invocation.
      if (reply.content.some(part => part.type === "toolCall")) session.agent.abort();
    }
  });
  try {
    if (resources.extensions?.length) {
      await session.bindExtensions({
        mode: "rpc",
        uiContext: {
          notify(message) {
            notices.push(message);
            emit({ kind: "notice", text: message });
          },
          confirm,
        },
        onError(error) { emit({ kind: "notice", text: error.error ?? "Pi extension error" }); },
      });
      session.setActiveToolsByName(customTools.map(tool => tool.name));
    }
    if (last.role === "user") {
      const parts = contentParts(last.content);
      await session.prompt(parts.filter(part => part.type === "text").map(part => part.text).join("\n"),
        { images: parts.filter(part => part.type === "image") });
    } else {
      await session.agent.continue();
    }
    if (!reply) {
      return normalizedReply({ content: contentParts(notices.join("\n")), stopReason: "stop", usage: emptyUsage() });
    }
    if (reply.stopReason === "error" || reply.stopReason === "aborted") {
      throw new Error(reply.errorMessage?.replaceAll(apiKey, "[redacted]") || "OpenRouter stream ended before completion");
    }
    return normalizedReply(reply);
  } finally {
    unsubscribe();
    session.dispose();
  }
}

const { values } = parseArgs({ options: { doctor: { type: "boolean" } } });
if (values.doctor) {
  emit({ kind: "ready", engine: "pi" });
} else {
  globalThis.console = diagnosticConsole;
  const lines = createInterface({ input: process.stdin, crlfDelay: Infinity });
  const frames = lines[Symbol.asyncIterator]();
  let invocation;
  try {
    const initial = await frames.next();
    if (initial.done) throw new Error("Pi turn input is missing");
    invocation = JSON.parse(initial.value);
    const response = await turn(invocation, async (title, message) => {
      const id = randomUUID();
      emit({ kind: "confirmation", id, title: String(title).slice(0, 256), message: String(message).slice(0, 4096) });
      const result = await frames.next();
      if (result.done) return false;
      const approval = JSON.parse(result.value);
      return approval.id === id && approval.approved === true;
    });
    emit({ kind: "complete", response });
  } catch (error) {
    const message = error instanceof Error ? error.message : "Pi turn failed";
    emit({ kind: "error", message: invocation?.apiKey ? message.replaceAll(invocation.apiKey, "[redacted]") : message });
  } finally {
    lines.close();
    process.stdin.destroy();
  }
}
