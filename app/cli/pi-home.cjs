const { createHash } = require("node:crypto");
const fs = require("node:fs/promises");
const path = require("node:path");

async function migratePiHome(environment) {
  const state = await environment.status();
  if (state.runtimeReady || state.pid) throw new Error("Stop this Home's Agent Server and runtime before upgrading Pi.");
  const registry = path.join(environment.home, "registry");
  const interfaces = path.join(registry, "interface");
  const provider = "world_provider_openrouter";
  const sourceFile = path.join(interfaces, provider, "interface.json");
  const source = JSON.parse(await fs.readFile(sourceFile, "utf8"));
  const sourceConfig = source.interface_driver_config;
  if (source.id !== provider || sourceConfig?.private_config?.openai_compatible?.executor !== "pi") {
    throw new Error("Repair the Pi / OpenRouter Application from the new bundle before migrating the Home.");
  }
  const sourceLife = JSON.parse(await fs.readFile(path.join(interfaces, provider, "life.json"), "utf8"));
  const destinationBin = sourceLife.processes?.[0]?.bin;
  if (sourceLife.processes?.length !== 1 || !destinationBin?.startsWith("owner://")) {
    throw new Error("The installed Pi / OpenRouter package does not declare its packaged executable.");
  }
  sourceLife.processes[0].bin = `interface://${provider}/${destinationBin.slice("owner://".length)}`;
  const oldBin = "interface://world_provider_codex/packages/octopus-provider-codex/life-bin/octopus-provider-opencodex-life";
  const writes = [];
  let migrated = 0;
  for (const entry of await fs.readdir(interfaces, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const file = path.join(interfaces, entry.name, "interface.json");
    const bytes = await fs.readFile(file).catch(error => {
      if (error.code === "ENOENT") return null;
      throw error;
    });
    if (!bytes) continue;
    const descriptor = JSON.parse(bytes);
    if (descriptor.copy_of !== provider) continue;
    if (descriptor.id !== entry.name || !["codex_app_server", source.interface_driver_ref].includes(descriptor.interface_driver_ref)) {
      throw new Error(`Cannot migrate OpenRouter interface '${entry.name}' with a different identity or driver.`);
    }
    const lifeFile = path.join(interfaces, entry.name, "life.json");
    const lifeBytes = await fs.readFile(lifeFile).catch(error => {
      if (error.code === "ENOENT") return null;
      throw error;
    });
    const life = lifeBytes ? JSON.parse(lifeBytes) : null;
    const currentBin = life?.processes?.[0]?.bin;
    if (life && (life.processes?.length !== 1 || ![oldBin, sourceLife.processes[0].bin].includes(currentBin))) {
      throw new Error(`OpenRouter interface '${entry.name}' has a private executable override. Review it before migrating.`);
    }
    const alreadyPi = descriptor.interface_driver_ref === source.interface_driver_ref;
    if (alreadyPi && currentBin === sourceLife.processes[0].bin) {
      const process = life.processes[0];
      const template = sourceLife.processes[0];
      const names = ["LD_LIBRARY_PATH", "NODE_ICU_DATA"];
      const inherit = names.filter(name => template.inherit_env.includes(name) && !process.inherit_env?.includes(name));
      const reads = names.filter(name => template.authority.optional_read_env_paths?.includes(name)
        && !process.authority?.optional_read_env_paths?.includes(name));
      if (inherit.length || reads.length) {
        process.inherit_env = [...(process.inherit_env ?? []), ...inherit];
        process.authority ??= {};
        process.authority.optional_read_env_paths = [...(process.authority.optional_read_env_paths ?? []), ...reads];
        writes.push({
          tag: `pi-life:${entry.name}`,
          filePath: lifeFile,
          expectedBeforeHash: createHash("sha256").update(lifeBytes).digest("hex"),
          content: `${JSON.stringify(life, null, 2)}\n`,
        });
        migrated++;
      }
      continue;
    }
    if (!alreadyPi && !/^\d+$/.test(environment.piHistoryAfter ?? "")) {
      throw new Error("Set OCTOPUS_PI_HISTORY_AFTER in this Home's .env to the last pre-upgrade ledger sequence.");
    }

    if (currentBin !== sourceLife.processes[0].bin) {
      const next = structuredClone(sourceLife);
      const sandbox = life?.processes?.[0]?.authority?.sandbox_mode;
      if (sandbox) next.processes[0].authority.sandbox_mode = sandbox;
      writes.push({
        tag: `pi-life:${entry.name}`,
        filePath: lifeFile,
        expectedBeforeHash: lifeBytes ? createHash("sha256").update(lifeBytes).digest("hex") : null,
        content: `${JSON.stringify(next, null, 2)}\n`,
      });
    }
    const config = descriptor.interface_driver_config ?? {};
    delete config.residual_ambient;
    const privateConfig = config.private_config ?? {};
    delete privateConfig.opencodex;
    for (const key of ["openai_compatible", "openai_compatible_retry", "openai_compatible_transport_defaults", "reasoning_effort_map", "context_output_labels", "client_projection_output_labels", "session_snapshot_labels"]) {
      privateConfig[key] = sourceConfig.private_config[key];
    }
    descriptor.interface_driver_ref = source.interface_driver_ref;
    descriptor.interface_driver_config = {
      ...config,
      private_config: privateConfig,
      ...(config.transport ? { transport: { ...config.transport, wire: sourceConfig.transport.wire } } : {}),
    };
    migrated++;
    writes.push({
      tag: `pi-provider:${entry.name}`,
      filePath: file,
      expectedBeforeHash: createHash("sha256").update(bytes).digest("hex"),
      content: `${JSON.stringify(descriptor, null, 2)}\n`,
    });
  }

  const publication = require(path.join(interfaces, "world_operator_chat", "client", "publication.cjs"));
  await publication.commitClientWrites(writes, {
    installationRoot: () => environment.installationRoot,
    registryRoot: () => registry,
  });
  return { migrated, provider };
}

module.exports = { migratePiHome };
