const fs = require("node:fs");
const path = require("node:path");

if (process.platform !== "win32") throw new Error("Build the Windows desktop client on Windows.");

const appRoot = path.resolve(__dirname, "..");
const electron = require("electron");
const { name, version, main } = require("../package.json");
const buildRoot = path.join(appRoot, "build");
fs.mkdirSync(buildRoot, { recursive: true });
const output = fs.mkdtempSync(path.join(buildRoot, `Octopus-win32-${process.arch}-`));

const runtime = path.dirname(electron);
for (const entry of fs.readdirSync(runtime)) {
  if (entry === path.basename(electron) || entry === "resources") continue;
  fs.cpSync(path.join(runtime, entry), path.join(output, entry), { recursive: true });
}
const executable = path.join(output, "Octopus.exe");
fs.copyFileSync(electron, executable);

const resources = path.join(output, "resources");
const bundledApp = path.join(resources, "app");
fs.mkdirSync(bundledApp, { recursive: true });
for (const entry of fs.readdirSync(path.join(runtime, "resources"))) {
  if (entry === "default_app.asar") continue;
  fs.cpSync(path.join(runtime, "resources", entry), path.join(resources, entry), { recursive: true });
}
fs.writeFileSync(path.join(bundledApp, "package.json"), JSON.stringify({ name, productName: "Octopus", version, main }, null, 2) + "\n");
for (const relativePath of [
  main,
  "electron/agentServerWindow.cjs",
  "electron/agentServerConnection.html",
  "electron/agentServerPreload.cjs",
  "electron/turnstile.cjs",
  "public/octopus-app-icon.png",
]) {
  const destination = path.join(bundledApp, relativePath);
  fs.mkdirSync(path.dirname(destination), { recursive: true });
  fs.copyFileSync(path.join(appRoot, relativePath), destination);
}
console.log(executable);
