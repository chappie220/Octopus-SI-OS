const fs = require("node:fs");
const path = require("node:path");
const { createRuntimePackager } = require("./runtime-package.cjs");

function packageNativeWindowsRuntime(appRoot, output) {
  const repoRoot = path.dirname(appRoot);
  const stage = fs.mkdtempSync(path.join(path.dirname(output), ".windows-runtime-"));
  let previous;
  try {
    const packager = createRuntimePackager({ repoRoot, appRoot, outputRoot: stage });
    const registry = path.join(repoRoot, "registry");
    packager.copyRegistryBaseline(registry, path.join(stage, "registry"),
      path.join(appRoot, "distribution", "system-baseline.json"));
    fs.cpSync(path.join(stage, "registry"), path.join(stage, "local-packages", "registry"), { recursive: true });
    for (const directory of ["bin", "local-packages/packs", "local-packages/packages"]) {
      fs.mkdirSync(path.join(stage, directory), { recursive: true });
    }
    fs.copyFileSync(path.join(repoRoot, "target", "release", "octopus.exe"), path.join(stage, "bin", "octopus.exe"));
    fs.cpSync(path.join(repoRoot, "schemas"), path.join(stage, "schemas"), { recursive: true });
    if (fs.existsSync(output)) {
      previous = fs.mkdtempSync(path.join(path.dirname(output), ".runtime-previous-"));
      fs.renameSync(output, path.join(previous, "runtime"));
    }
    try { fs.renameSync(stage, output); }
    catch (error) {
      if (previous) fs.renameSync(path.join(previous, "runtime"), output);
      throw error;
    }
  } finally {
    if (fs.existsSync(stage)) fs.rmSync(stage, { recursive: true });
    if (previous) {
      const old = path.join(previous, "runtime");
      if (fs.existsSync(output) && fs.existsSync(old)) fs.rmSync(old, { recursive: true });
      if (!fs.existsSync(old)) fs.rmdirSync(previous);
    }
  }
}

module.exports = { packageNativeWindowsRuntime };
