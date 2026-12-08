const assert = require("node:assert/strict");
const http = require("node:http");
const net = require("node:net");
const { test } = require("node:test");
const {
  createWebSocketAgent,
  electronProxyConfig,
  matchesNoProxy,
  parseProxyUrl,
  proxyFetch,
  resolveProxyForUrl,
} = require("../electron/networkProxy.cjs");

function listen(server) {
  return new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      server.off("error", reject);
      resolve(server.address().port);
    });
  });
}

function closeServer(server) {
  return new Promise((resolve) => server.close(resolve));
}

function startSocks5Server({ expectedUser, expectedPass }) {
  const seenTargets = [];
  const server = net.createServer((client) => {
    let stage = 0;
    let buf = Buffer.alloc(0);
    let remote = null;
    const step = () => {
      if (stage === 0) {
        if (buf.length < 2) return;
        const nmethods = buf[1];
        if (buf.length < 2 + nmethods) return;
        const methods = buf.subarray(2, 2 + nmethods);
        buf = buf.subarray(2 + nmethods);
        if (expectedUser !== undefined && methods.includes(2)) {
          client.write(Buffer.from([5, 2]));
          stage = 1;
        } else {
          client.write(Buffer.from([5, 0]));
          stage = 2;
        }
        step();
      } else if (stage === 1) {
        if (buf.length < 2) return;
        const ulen = buf[1];
        if (buf.length < 3 + ulen) return;
        const user = buf.subarray(2, 2 + ulen).toString("utf8");
        const plen = buf[2 + ulen];
        if (buf.length < 3 + ulen + plen) return;
        const pass = buf.subarray(3 + ulen, 3 + ulen + plen).toString("utf8");
        buf = buf.subarray(3 + ulen + plen);
        if (user !== expectedUser || pass !== expectedPass) {
          client.end(Buffer.from([1, 1]));
          return;
        }
        client.write(Buffer.from([1, 0]));
        stage = 2;
        step();
      } else if (stage === 2) {
        if (buf.length < 4) return;
        const atyp = buf[3];
        let host;
        let offset;
        if (atyp === 1) {
          if (buf.length < 10) return;
          host = `${buf[4]}.${buf[5]}.${buf[6]}.${buf[7]}`;
          offset = 8;
        } else if (atyp === 3) {
          if (buf.length < 5) return;
          const len = buf[4];
          if (buf.length < 5 + len + 2) return;
          host = buf.subarray(5, 5 + len).toString("utf8");
          offset = 5 + len;
        } else {
          client.end(Buffer.from([5, 8, 0, 1, 0, 0, 0, 0, 0, 0]));
          return;
        }
        const port = buf.readUInt16BE(offset);
        buf = buf.subarray(offset + 2);
        seenTargets.push({ atyp, host, port });
        const dialHost = host === "proxy-test.example" ? "127.0.0.1" : host;
        stage = 3;
        remote = net.connect(port, dialHost, () => {
          client.write(Buffer.from([5, 0, 0, 1, 127, 0, 0, 1, 0, 0]));
          if (buf.length > 0) remote.write(buf);
          client.pipe(remote);
          remote.pipe(client);
        });
        remote.on("error", () => client.destroy());
      }
    };
    client.on("data", (chunk) => {
      if (stage === 3) return;
      buf = Buffer.concat([buf, chunk]);
      step();
    });
    client.on("error", () => remote?.destroy());
  });
  return { server, seenTargets };
}

test("resolves HTTP, HTTPS, WS, WSS, ALL_PROXY, and NO_PROXY with fail-closed validation", () => {
  const env = {
    HTTP_PROXY: "http://http-proxy.local:8080",
    HTTPS_PROXY: "https://user%40org:p%40ss@https-proxy.local:8443",
    WS_PROXY: "http://ws-proxy.local:8081",
    WSS_PROXY: "socks5h://127.0.0.1:1080",
    ALL_PROXY: "socks5://127.0.0.1:1081",
    NO_PROXY: "localhost,127.0.0.1,.corp.local,10.0.0.0/8,api.direct.test:9000",
  };

  assert.equal(resolveProxyForUrl("http://api.openai.com/v1", env).host, "http-proxy.local");
  const httpsProxy = resolveProxyForUrl("https://api.openai.com/v1", env);
  assert.equal(httpsProxy.scheme, "https");
  assert.equal(httpsProxy.username, "user@org");
  assert.equal(httpsProxy.password, "p@ss");
  assert.equal(resolveProxyForUrl("ws://realtime.example/v1", env).host, "ws-proxy.local");
  const wssProxy = resolveProxyForUrl("wss://api.openai.com/v1/realtime", env);
  assert.equal(wssProxy.scheme, "socks5h");
  assert.equal(wssProxy.port, 1080);

  const allOnly = { all_proxy: "socks5h://127.0.0.1:1085" };
  assert.equal(resolveProxyForUrl("https://api.openai.com/v1", allOnly).scheme, "socks5h");
  assert.equal(resolveProxyForUrl("wss://api.openai.com/v1/realtime", allOnly).port, 1085);

  assert.equal(resolveProxyForUrl("https://svc.corp.local/v1", env), null);
  assert.equal(resolveProxyForUrl("http://10.42.1.2/v1", env), null);
  assert.equal(resolveProxyForUrl("https://api.direct.test:9000/v1", env), null);
  assert.notEqual(resolveProxyForUrl("https://api.direct.test:443/v1", env), null);
  assert.equal(matchesNoProxy("*", "any.example", 443), true);

  assert.throws(() => parseProxyUrl("ALL_PROXY", "ftp://proxy.local:21"), /unsupported scheme/);
  assert.throws(() => parseProxyUrl("HTTPS_PROXY", "https://onlyuser@proxy.local:8443"), /both username and password/);

  const electronCfg = electronProxyConfig({
    HTTPS_PROXY: "https://proxy.local:8443",
    ALL_PROXY: "socks5h://127.0.0.1:1080",
    NO_PROXY: "localhost,.internal",
  });
  assert.deepEqual(electronCfg, {
    mode: "fixed_servers",
    proxyRules: "https=https://proxy.local:8443;http=socks5://127.0.0.1:1080",
    proxyBypassRules: "localhost,.internal",
  });
});

test("proxyFetch tunnels HTTP requests through authenticated HTTP CONNECT and SOCKS5H proxies", async () => {
  const target = http.createServer((req, res) => {
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ ok: true, path: req.url, method: req.method }));
  });
  const targetPort = await listen(target);

  const connectAuth = [];
  const connectProxy = http.createServer();
  connectProxy.on("connect", (req, clientSocket, head) => {
    connectAuth.push(req.headers["proxy-authorization"]);
    const [host, portText] = req.url.split(":");
    const remote = net.connect(Number(portText), host, () => {
      clientSocket.write("HTTP/1.1 200 Connection Established\r\n\r\n");
      if (head.length) remote.write(head);
      remote.pipe(clientSocket);
      clientSocket.pipe(remote);
    });
    remote.on("error", () => clientSocket.destroy());
  });
  const connectPort = await listen(connectProxy);

  const socks = startSocks5Server({ expectedUser: "alice", expectedPass: "s3cret" });
  const socksPort = await listen(socks.server);

  try {
    const viaConnect = await proxyFetch(`http://127.0.0.1:${targetPort}/connect-check`, { method: "POST", body: "hi" }, {
      HTTP_PROXY: `http://bob:pw@127.0.0.1:${connectPort}`,
    });
    assert.equal(viaConnect.ok, true);
    assert.deepEqual(await viaConnect.json(), { ok: true, path: "/connect-check", method: "POST" });
    assert.equal(connectAuth[0], `Basic ${Buffer.from("bob:pw").toString("base64")}`);

    const viaSocks = await proxyFetch(`http://proxy-test.example:${targetPort}/socks-check`, {}, {
      ALL_PROXY: `socks5h://alice:s3cret@127.0.0.1:${socksPort}`,
    });
    assert.equal(viaSocks.ok, true);
    assert.deepEqual(await viaSocks.json(), { ok: true, path: "/socks-check", method: "GET" });
    assert.equal(socks.seenTargets[0].atyp, 3);
    assert.equal(socks.seenTargets[0].host, "proxy-test.example");
    assert.equal(socks.seenTargets[0].port, targetPort);

    const agent = createWebSocketAgent(`ws://proxy-test.example:${targetPort}/ws`, {
      WS_PROXY: `socks5h://alice:s3cret@127.0.0.1:${socksPort}`,
    });
    assert.ok(agent);
    const tunneled = await new Promise((resolve, reject) => {
      agent.createConnection({ host: "proxy-test.example", port: targetPort }, (err, sock) => {
        if (err) reject(err);
        else resolve(sock);
      });
    });
    tunneled.destroy();
    assert.equal(socks.seenTargets.length, 2);
  } finally {
    await Promise.all([closeServer(target), closeServer(connectProxy), closeServer(socks.server)]);
  }
});
