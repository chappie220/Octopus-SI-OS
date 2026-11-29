const { ipcRenderer } = require("electron");

window.addEventListener("DOMContentLoaded", () => {
  const form = document.querySelector("form");
  const address = document.querySelector("#server-address");
  const submit = document.querySelector("button");
  const error = document.querySelector("#connection-error");
  const chinese = /^zh(?:-|$)/i.test(navigator.language);
  const connectLabel = chinese ? "连接" : "Connect";
  if (chinese) {
    document.documentElement.lang = "zh-CN";
    document.title = "连接 Agent Server";
    form.querySelector("label").textContent = "Agent Server 地址";
    submit.textContent = connectLabel;
  }
  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    submit.disabled = true;
    submit.textContent = chinese ? "正在连接…" : "Connecting…";
    error.textContent = "";
    try {
      await ipcRenderer.invoke("octopus:connect-agent-server", address.value);
    } catch (failure) {
      error.textContent = failure.message.replace(/^Error invoking remote method '[^']+': (?:Error|TypeError): /, "");
      submit.disabled = false;
      submit.textContent = connectLabel;
    }
  });
});
