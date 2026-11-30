import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import { join } from "node:path";
import { createHash } from "node:crypto";
import { test } from "node:test";

const runner = process.env.OCTOPUS_PI_TEST_RUNNER ?? fileURLToPath(new URL("./turn.mjs", import.meta.url));
const input = { model: "test/pi", messages: [{ role: "system", content: "Octopus instruction" }, { role: "user", content: "Hello" }] };
const tool = { type: "function", function: { name: "authorized_tool", description: "An authorized tool", parameters: { type: "object", properties: {} } } };

async function fixture(t, answer, request = input, { resourceRoot, approved } = {}) {
  const calls = [];
  const server = createServer(async (req, res) => {
    let body = "";
    for await (const chunk of req) body += chunk;
    calls.push({ path: req.url, key: req.headers.authorization, body: JSON.parse(body) });
    res.writeHead(200, { "Content-Type": "text/event-stream" });
    answer(res, calls.length);
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  t.after(() => server.close());
  const processInput = { request, apiKey: "test-key", baseUrl: `http://127.0.0.1:${server.address().port}/v1` };
  const child = spawn(process.execPath, [runner], {
    stdio: ["pipe", "pipe", "pipe"],
    env: { ...process.env, OCTOPUS_PI_RESOURCE_ROOT: resourceRoot ?? "" },
  });
  t.after(() => child.kill());
  child.stdin.write(JSON.stringify(processInput) + "\n");
  if (approved === undefined) child.stdin.end();
  const output = [];
  const errors = [];
  let pending = "";
  child.stdout.on("data", chunk => {
    output.push(chunk);
    if (approved === undefined) return;
    pending += chunk.toString();
    let newline;
    while ((newline = pending.indexOf("\n")) >= 0) {
      const event = JSON.parse(pending.slice(0, newline));
      pending = pending.slice(newline + 1);
      if (event.kind === "confirmation") child.stdin.end(JSON.stringify({ id: event.id, approved }) + "\n");
    }
  });
  child.stderr.on("data", chunk => errors.push(chunk));
  const [status] = await once(child, "close");
  assert.equal(status, 0, Buffer.concat(errors).toString());
  const [ready, ...events] = Buffer.concat(output).toString().trim().split("\n").map(line => JSON.parse(line));
  assert.deepEqual(ready, { kind: "ready", engine: "pi" });
  return { events, calls };
}

function chunk(res, delta, finish = null) {
  const event = { id: "chatcmpl-test", object: "chat.completion.chunk", model: "test/pi", choices: [{ index: 0, delta, finish_reason: finish }] };
  res.write(`data: ${JSON.stringify(event)}\n\n`);
}

test("Pi sends the OpenRouter request and streams its actual response", async t => {
  const { events, calls } = await fixture(t, res => {
    chunk(res, { role: "assistant", content: "Hello " });
    chunk(res, { content: "from Pi" });
    chunk(res, {}, "stop");
    res.end("data: [DONE]\n\n");
  });
  assert.equal(calls.length, 1, JSON.stringify(events));
  assert.equal(calls[0].path, "/v1/chat/completions");
  assert.equal(calls[0].key, "Bearer test-key");
  assert.match(calls[0].body.messages[0].content, /^Octopus instruction/);
  assert.doesNotMatch(calls[0].body.messages[0].content, /project_instructions/);
  assert.equal(calls[0].body.stream, true);
  assert.deepEqual(events.filter(event => event.kind === "delta").map(event => event.text), ["Hello ", "from Pi"]);
  assert.equal(events.at(-1).response.choices[0].message.content, "Hello from Pi");
});

test("Pi returns the authorized tool proposal without executing or continuing it", async t => {
  const { events, calls } = await fixture(t, res => {
    chunk(res, { role: "assistant", tool_calls: [{ index: 0, id: "call_test", type: "function", function: { name: "authorized_tool", arguments: "{}" } }] });
    chunk(res, {}, "tool_calls");
    res.end("data: [DONE]\n\n");
  }, { ...input, tools: [tool] });
  assert.equal(calls.length, 1, JSON.stringify(events));
  assert.equal(calls[0].body.tools[0].function.name, "authorized_tool");
  assert.equal(events.at(-1).kind, "complete", JSON.stringify(events));
  assert.equal(events.at(-1).response.choices[0].message.tool_calls[0].id, "call_test");
});

test("Pi resumes with the admitted tool result", async t => {
  const { events, calls } = await fixture(t, res => {
    chunk(res, { role: "assistant", content: "Continued" });
    chunk(res, {}, "stop");
    res.end("data: [DONE]\n\n");
  }, { ...input, tools: [tool], messages: [...input.messages, {
    role: "assistant", content: null, tool_calls: [{ ...tool, id: "call_test", function: { name: "authorized_tool", arguments: "{}" } }],
  }, { role: "tool", content: "RESULT", tool_call_id: "call_test" }] });
  assert.equal(calls.length, 1, JSON.stringify(events));
  assert.equal(calls[0].body.messages.at(-1).tool_call_id, "call_test");
  assert.equal(events.at(-1).response.choices[0].message.content, "Continued");
});

test("Pi retains deltas and reports an interrupted upstream stream once", async t => {
  const { events, calls } = await fixture(t, res => {
    chunk(res, { role: "assistant", content: "Partial output" });
    setTimeout(() => res.destroy(), 80);
  });
  assert.equal(calls.length, 1, JSON.stringify(events));
  assert.equal(events[0].text, "Partial output");
  assert.equal(events.at(-1).kind, "error");
});

test("approved Pi extension commands ask for confirmation and publish a notification", async t => {
  const root = await mkdtemp(join(tmpdir(), "octopus-pi-resources-"));
  t.after(() => rm(root, { recursive: true, force: true }));
  const extension = `export default function (pi) {
    pi.registerCommand("check", {
      description: "Check confirmation",
      handler: async (_input, ctx) => {
        const yes = await ctx.ui.confirm("Run workflow?", "A test extension requests confirmation");
        ctx.ui.notify(yes ? "Workflow approved" : "Workflow declined");
      }
    });
  };`;
  await writeFile(join(root, "extension.mjs"), extension);
  await writeFile(join(root, "resources.json"), JSON.stringify({
    schema_version: 1,
    extensions: [{ path: "extension.mjs", sha256: createHash("sha256").update(extension).digest("hex") }],
  }));
  const { events, calls } = await fixture(t, res => res.end(), {
    ...input, messages: [{ role: "user", content: "/check" }],
  }, { resourceRoot: root, approved: true });
  assert.equal(calls.length, 0, JSON.stringify(events));
  assert.equal(events.find(event => event.kind === "confirmation")?.title, "Run workflow?", JSON.stringify(events));
  assert.equal(events.find(event => event.kind === "notice")?.text, "Workflow approved");
});
