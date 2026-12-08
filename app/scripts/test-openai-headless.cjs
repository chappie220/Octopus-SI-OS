const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { test } = require("node:test");

const repoRoot = path.resolve(__dirname, "../..");
const PROXY_ENVS = [
  "HTTP_PROXY",
  "HTTPS_PROXY",
  "WS_PROXY",
  "WSS_PROXY",
  "ALL_PROXY",
  "NO_PROXY",
  "http_proxy",
  "https_proxy",
  "ws_proxy",
  "wss_proxy",
  "all_proxy",
  "no_proxy",
];

function readJson(relativePath) {
  return JSON.parse(fs.readFileSync(path.join(repoRoot, relativePath), "utf8"));
}

test("native Rust OpenAI API provider and headless pack are self-contained and proxy-ready", () => {
  const descriptor = readJson("registry/interface/world_provider_openai_chat/interface.json");
  const life = readJson("registry/interface/world_provider_openai_chat/life.json");
  const application = readJson("registry/interface/world_provider_openai_chat/application.json");
  const pkg = readJson("app/distribution/local-packages/packages/world_provider_openai_chat.json");
  const pack = readJson("app/distribution/local-packages/packs/openai-headless.json");

  assert.equal(descriptor.id, "world_provider_openai_chat");
  assert.equal(descriptor.interface_driver_ref, "openai_compatible");
  assert.equal(descriptor.interface_driver_config.transport.base_url, "https://api.openai.com/v1");
  assert.equal(descriptor.interface_driver_config.transport.base_url_env, "OCTOPUS_PROVIDER_OPENAI_API_BASE_URL");
  assert.equal(descriptor.interface_driver_config.transport.auth_env_key, "OCTOPUS_PROVIDER_OPENAI_API_KEY");
  assert.equal(descriptor.interface_driver_config.private_config.model, "gpt-6-luna");
  assert.equal(descriptor.interface_driver_config.private_config.model_env, "OCTOPUS_PROVIDER_OPENAI_API_MODEL");
  assert.ok(descriptor.interface_policy.variables.models.default.includes("gpt-6-luna"));
  assert.ok(descriptor.interface_policy.variables.models.default.includes("*"));

  const proc = life.processes[0];
  assert.equal(proc.bin, "target/debug/octopus-world-provider-openai-compatible-life");
  for (const name of PROXY_ENVS) {
    assert.ok(proc.inherit_env.includes(name), `life.json missing proxy env ${name}`);
  }
  assert.ok(proc.inherit_env_from_interface.includes("/interface_driver_config/transport/auth_env_key"));
  assert.ok(proc.inherit_env_from_interface.includes("/interface_driver_config/transport/base_url_env"));
  assert.ok(proc.inherit_env_from_interface.includes("/interface_driver_config/private_config/model_env"));

  assert.equal(application.id, "world_provider_openai_chat");
  assert.equal(application.setup.fields.find((f) => f.pointer.endsWith("auth_env_key")).required, true);
  assert.equal(application.setup.fields.find((f) => f.pointer.endsWith("base_url_env")).required, false);
  assert.equal(application.setup.fields.find((f) => f.pointer.endsWith("model_env")).required, false);

  assert.equal(pkg.id, "world_provider_openai_chat");
  assert.deepEqual(pkg.required_packages, []);

  assert.equal(pack.id, "openai-headless");
  assert.equal(pack.workspace_setup.home.provider_interface_id, "world_provider_openai_chat");
  assert.equal(pack.workspace_setup.home.default_model, "gpt-6-luna");
  assert.ok(pack.components.some((c) => c.package_id === "world_provider_codex"));
  const included = new Set(pack.components.map((c) => c.package_id));
  for (const component of pack.components) {
    const manifest = readJson(`app/distribution/local-packages/packages/${component.package_id}.json`);
    for (const dep of manifest.required_packages ?? []) {
      assert.ok(included.has(dep), `pack component ${component.package_id} requires ${dep}`);
    }
  }

  for (const policyPath of [
    "registry/interface/system_worker_operator_home/policy.json",
    "registry/interface/system_worker_operator_task/policy.json",
    "registry/interface/system_worker_coder/policy.json",
  ]) {
    const policy = readJson(policyPath);
    assert.ok(policy.ceiling.interfaces.includes("world_provider_openai_chat"), `${policyPath} missing world_provider_openai_chat`);
  }

  for (const lifePath of [
    "registry/interface/world_provider_realtime/life.json",
    "registry/interface/world_provider_openai/life.json",
    "registry/interface/world_mcp_example/life.json",
    "registry/interface/world_image_generation/life.json",
    "registry/interface/system_web_search/life.json",
    "registry/interface/system_workspace_env/life.json",
    "registry/interface/world_telegram/life.json",
    "registry/interface/world_slack/life.json",
  ]) {
    const doc = readJson(lifePath);
    for (const name of PROXY_ENVS) {
      assert.ok(doc.processes[0].inherit_env.includes(name), `${lifePath} missing ${name}`);
    }
  }
});
