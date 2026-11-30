const assert = require("node:assert/strict");
const { test } = require("node:test");
const Ajv2020 = require("ajv/dist/2020");
const pack = require("../distribution/local-packages/packs/openrouter-headless.json");
const { compileSetupPlan } = require("../cli/setup.cjs");
const provider = require("../../registry/interface/world_provider_openrouter/interface.json");
const search = require("../../registry/tool/web.search/tool.json");
const searchDoor = require("../../registry/interface/system_web_search/life.json");

test("the headless pack installs the reviewed dependencies and selects OpenRouter chat and search", () => {
  const validate = new Ajv2020({ strict: false }).compile(require("../schemas/local_application_pack.schema.json"));
  assert.equal(validate(pack), true, JSON.stringify(validate.errors));
  const validatePackage = new Ajv2020({ strict: false }).compile(require("../schemas/local_package_manifest.schema.json"));
  const providerPackage = require("../distribution/local-packages/packages/world_provider_openrouter.json");
  assert.equal(validatePackage(providerPackage), true, JSON.stringify(validatePackage.errors));
  const providerId = pack.workspace_setup.home.provider_interface_id;
  const model = pack.workspace_setup.home.default_model;
  assert.equal(provider.id, providerId);
  assert.equal(model, "deepseek/deepseek-v4.1-flash-1017");
  assert.ok(provider.interface_policy.variables.models.default.includes(model));
  const config = provider.interface_driver_config.private_config;
  assert.ok(config.model_catalog.some((entry) => entry.model === model && entry.supports_tools && entry.show_in_picker));
  assert.equal(config.openai_compatible.executor, "pi");
  assert.equal(config.openai_compatible.request.stream, true);

  const included = new Set(pack.components.map((row) => row.package_id));
  const components = pack.components.map((component) => {
    const manifest = require(`../distribution/local-packages/packages/${component.package_id}.json`);
    for (const dependency of manifest.required_packages ?? []) {
      assert.ok(included.has(dependency), `${component.package_id} requires ${dependency}`);
    }
    return { ...component, product_id: manifest.product_id, product_kind: manifest.product_kind, source_digest: "a".repeat(64) };
  });
  const plan = compileSetupPlan({ ...pack, components, manifest_digest: "b".repeat(64) }, {
    operationId: "test-openrouter-headless", workspaceName: "Octopus", workspaceGoal: "Run Octopus",
    projects: [{ name: "Telegram" }], model, reasoningEffort: "none", recommended: [],
    requiredState: "credential_configured",
  });
  assert.equal(plan.provider.interface_id, providerId);
  assert.deepEqual(plan.workspace.request.home.selectedWorkerEnvironmentKinds, ["system_room", "web_search"]);
  assert.deepEqual(plan.workspace.request.task.selectedWorkerEnvironmentKinds, ["system_room", "web_search"]);
  assert.ok(plan.packages.some((row) => row.id === "world_telegram"));

  const backend = search.handler_config.providers.openrouter;
  assert.equal(backend.auth.env, provider.interface_driver_config.transport.auth_env_key);
  for (const name of [backend.auth.env, search.handler_config.default_provider_env]) {
    assert.ok(search.process.inherit_env.includes(name));
    assert.ok(searchDoor.processes[0].inherit_env.includes(name));
  }
});

test("the Pi upgrade rewires stopped OpenRouter conversations and preserves their identity", async t => {
  const fs = require("node:fs/promises");
  const os = require("node:os");
  const path = require("node:path");
  const { migratePiHome } = require("../cli/pi-home.cjs");
  const home = await fs.mkdtemp(path.join(os.tmpdir(), "octopus-pi-upgrade-"));
  t.after(() => fs.rm(home, { recursive: true, force: true }));
  const registry = path.join(home, "registry", "interface");
  const sourceRoot = path.join(registry, provider.id);
  const copiedRoot = path.join(registry, "world_provider_openrouter_existing");
  const authoringRoot = path.join(registry, "world_operator_chat", "client");
  await Promise.all([sourceRoot, copiedRoot, authoringRoot].map(root => fs.mkdir(root, { recursive: true })));
  await fs.writeFile(path.join(sourceRoot, "interface.json"), JSON.stringify(provider));
  const piLife = structuredClone(require("../../registry/interface/world_provider_openrouter/life.json"));
  piLife.processes[0].bin = "owner://packages/bin/octopus-world-provider-openai-compatible-life";
  await fs.writeFile(path.join(sourceRoot, "life.json"), JSON.stringify(piLife));
  await fs.writeFile(path.join(copiedRoot, "life.json"), JSON.stringify({ processes: [{
    bin: "interface://world_provider_codex/packages/octopus-provider-codex/life-bin/octopus-provider-opencodex-life",
  }] }));
  const copyFile = path.join(copiedRoot, "interface.json");
  await fs.writeFile(copyFile, JSON.stringify({
    id: "world_provider_openrouter_existing",
    copy_of: provider.id,
    interface_driver_ref: "codex_app_server",
    interface_driver_config: { private_config: { model: "selected/model", reasoning_effort: "high", opencodex: {} } },
  }));
  await fs.writeFile(path.join(authoringRoot, "publication.cjs"), `
    exports.commitClientWrites = async writes => {
      for (const write of writes) await require("node:fs/promises").writeFile(write.filePath, write.content);
    };
  `);

  const environment = { home, installationRoot: home, piHistoryAfter: "27", status: async () => ({ runtimeReady: false }) };
  assert.equal((await migratePiHome(environment)).migrated, 1);
  const migrated = JSON.parse(await fs.readFile(copyFile, "utf8"));
  assert.equal(migrated.id, "world_provider_openrouter_existing");
  assert.equal(migrated.copy_of, provider.id);
  assert.equal(migrated.interface_driver_ref, "openai_compatible");
  assert.equal(migrated.interface_driver_config.private_config.model, "selected/model");
  assert.equal(migrated.interface_driver_config.private_config.reasoning_effort, "high");
  assert.equal(migrated.interface_driver_config.private_config.openai_compatible.executor, "pi");
  assert.equal(migrated.interface_driver_config.private_config.opencodex, undefined);
  const life = JSON.parse(await fs.readFile(path.join(copiedRoot, "life.json"), "utf8"));
  assert.equal(life.processes[0].bin, "interface://world_provider_openrouter/packages/bin/octopus-world-provider-openai-compatible-life");
  assert.equal((await migratePiHome(environment)).migrated, 0);
  const oldProcess = life.processes[0];
  oldProcess.inherit_env = ["PATH", "NODE_EXTRA_CA_CERTS", "PRIVATE_FIXTURE"];
  oldProcess.authority.optional_read_env_paths = ["NODE_EXTRA_CA_CERTS"];
  oldProcess.authority.sandbox_mode = "disabled";
  const lifeFile = path.join(copiedRoot, "life.json");
  await fs.writeFile(lifeFile, JSON.stringify(life));
  const existingPi = { ...environment, piHistoryAfter: undefined };
  assert.equal((await migratePiHome(existingPi)).migrated, 1);
  const refreshed = JSON.parse(await fs.readFile(lifeFile, "utf8")).processes[0];
  assert.deepEqual(refreshed.inherit_env, ["PATH", "NODE_EXTRA_CA_CERTS", "PRIVATE_FIXTURE", "LD_LIBRARY_PATH", "NODE_ICU_DATA"]);
  assert.deepEqual(refreshed.authority.optional_read_env_paths, ["NODE_EXTRA_CA_CERTS", "NODE_ICU_DATA"]);
  assert.equal(refreshed.authority.sandbox_mode, "disabled");
  assert.deepEqual(JSON.parse(await fs.readFile(copyFile, "utf8")), migrated);
  assert.equal((await migratePiHome(existingPi)).migrated, 0);
});
