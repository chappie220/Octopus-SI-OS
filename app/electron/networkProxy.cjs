const { lookup } = require("node:dns/promises");
const http = require("node:http");
const https = require("node:https");
const net = require("node:net");
const tls = require("node:tls");

const NATIVE_FETCH = globalThis.fetch;

const PROXY_ENV_NAMES = Object.freeze([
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
]);

function readEnv(keys, env = process.env) {
  if (!env || typeof env !== "object") return null;
  for (const key of keys) {
    const raw = env[key];
    if (typeof raw === "string" && raw.trim()) {
      return { key, value: raw.trim() };
    }
  }
  return null;
}

function parseProxyUrl(envName, raw) {
  if (typeof raw !== "string" || !raw || /[\x00-\x1f\x7f]/.test(raw)) {
    throw new Error(`Proxy environment variable '${envName}' contains invalid characters.`);
  }
  let parsed;
  try {
    parsed = new URL(raw);
  } catch {
    throw new Error(`Proxy environment variable '${envName}' is not a valid URL.`);
  }
  const scheme = parsed.protocol.slice(0, -1).toLowerCase();
  if (!["http", "https", "socks5", "socks5h"].includes(scheme)) {
    throw new Error(`Proxy environment variable '${envName}' uses unsupported scheme '${scheme}'.`);
  }
  const host = parsed.hostname.replace(/^\[|\]$/g, "");
  if (!host) {
    throw new Error(`Proxy environment variable '${envName}' has no host.`);
  }
  if ((parsed.pathname && parsed.pathname !== "/") || parsed.search || parsed.hash) {
    throw new Error(`Proxy environment variable '${envName}' must not include a path, query, or fragment.`);
  }
  const port = parsed.port
    ? Number(parsed.port)
    : scheme === "http" ? 80 : scheme === "https" ? 443 : 1080;
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error(`Proxy environment variable '${envName}' has an invalid port.`);
  }
  const hasUser = parsed.username.length > 0;
  const hasPass = parsed.password.length > 0;
  if (hasUser !== hasPass) {
    throw new Error(`Proxy environment variable '${envName}' requires both username and password when authenticating.`);
  }
  return {
    scheme,
    host,
    port,
    username: hasUser ? decodeURIComponent(parsed.username) : null,
    password: hasPass ? decodeURIComponent(parsed.password) : null,
    url: raw.replace(/\/$/, ""),
  };
}

function ipv4InCidr(ip, cidr) {
  const [network, bitsText] = cidr.split("/");
  if (!network || !bitsText || !/^\d+$/.test(bitsText) || net.isIP(network) !== 4) return false;
  const bits = Number(bitsText);
  if (bits < 0 || bits > 32) return false;
  const toInt = (value) => value.split(".").reduce((acc, part) => ((acc << 8) | Number(part)) >>> 0, 0);
  const mask = bits === 0 ? 0 : (0xffffffff << (32 - bits)) >>> 0;
  return (toInt(ip) & mask) === (toInt(network) & mask);
}

function matchesNoProxy(noProxy, host, port) {
  if (!noProxy || !host) return false;
  const hostLower = host.replace(/^\[|\]$/g, "").replace(/\.$/, "").toLowerCase();
  const hostIpVersion = net.isIP(hostLower);
  for (const raw of noProxy.split(",")) {
    const entry = raw.trim();
    if (!entry) continue;
    if (entry === "*") return true;
    if (entry.includes("/")) {
      if (hostIpVersion === 4 && ipv4InCidr(hostLower, entry)) return true;
      continue;
    }
    let patternHost = entry;
    let patternPort = null;
    if (entry.startsWith("[") && entry.includes("]")) {
      const end = entry.indexOf("]");
      patternHost = entry.slice(1, end);
      const tail = entry.slice(end + 1);
      if (tail.startsWith(":") && /^\d+$/.test(tail.slice(1))) patternPort = Number(tail.slice(1));
    } else if (entry.split(":").length === 2) {
      const [h, p] = entry.split(":");
      if (p && /^\d+$/.test(p)) {
        patternHost = h;
        patternPort = Number(p);
      }
    }
    if (patternPort !== null && patternPort !== port) continue;
    const patternLower = patternHost.replace(/\.$/, "").toLowerCase();
    if (patternLower.startsWith(".")) {
      const suffix = patternLower.slice(1);
      if (hostLower === suffix || hostLower.endsWith(`.${suffix}`)) return true;
    } else if (hostLower === patternLower || (hostIpVersion === 0 && hostLower.endsWith(`.${patternLower}`))) {
      return true;
    }
  }
  return false;
}

function resolveProxyForUrl(targetUrl, env = process.env) {
  const url = targetUrl instanceof URL ? targetUrl : new URL(String(targetUrl));
  const scheme = url.protocol.slice(0, -1).toLowerCase();
  const host = url.hostname.replace(/^\[|\]$/g, "");
  const port = url.port
    ? Number(url.port)
    : (scheme === "https" || scheme === "wss" ? 443 : 80);
  const noProxy = readEnv(["NO_PROXY", "no_proxy"], env)?.value ?? "";
  if (noProxy && matchesNoProxy(noProxy, host, port)) return null;
  let keys;
  if (scheme === "wss") {
    keys = ["WSS_PROXY", "wss_proxy", "HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"];
  } else if (scheme === "ws") {
    keys = ["WS_PROXY", "ws_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];
  } else if (scheme === "https") {
    keys = ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"];
  } else {
    keys = ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];
  }
  const hit = readEnv(keys, env);
  return hit ? parseProxyUrl(hit.key, hit.value) : null;
}

function readExact(socket, length, initial = Buffer.alloc(0)) {
  return new Promise((resolve, reject) => {
    let buffer = initial;
    if (buffer.length >= length) {
      resolve({ data: buffer.subarray(0, length), rest: buffer.subarray(length) });
      return;
    }
    const onData = (chunk) => {
      buffer = Buffer.concat([buffer, chunk]);
      if (buffer.length >= length) {
        cleanup();
        resolve({ data: buffer.subarray(0, length), rest: buffer.subarray(length) });
      }
    };
    const onError = (err) => { cleanup(); reject(err); };
    const onClose = () => { cleanup(); reject(new Error("Proxy connection closed unexpectedly.")); };
    const cleanup = () => {
      socket.off("data", onData);
      socket.off("error", onError);
      socket.off("close", onClose);
    };
    socket.on("data", onData);
    socket.on("error", onError);
    socket.on("close", onClose);
  });
}

function readHeaders(socket, maxBytes = 16384) {
  const delimiter = Buffer.from("\r\n\r\n");
  return new Promise((resolve, reject) => {
    let buffer = Buffer.alloc(0);
    const onData = (chunk) => {
      buffer = Buffer.concat([buffer, chunk]);
      const index = buffer.indexOf(delimiter);
      if (index !== -1) {
        cleanup();
        resolve({ head: buffer.subarray(0, index), rest: buffer.subarray(index + delimiter.length) });
        return;
      }
      if (buffer.length > maxBytes) {
        cleanup();
        reject(new Error("Proxy CONNECT response exceeded header limit."));
      }
    };
    const onError = (err) => { cleanup(); reject(err); };
    const onClose = () => { cleanup(); reject(new Error("Proxy closed before CONNECT response.")); };
    const cleanup = () => {
      socket.off("data", onData);
      socket.off("error", onError);
      socket.off("close", onClose);
    };
    socket.on("data", onData);
    socket.on("error", onError);
    socket.on("close", onClose);
  });
}

function encodeIpv6Socks(addr) {
  const parts = addr.split("::");
  const left = parts[0] ? parts[0].split(":").map((hex) => parseInt(hex, 16)) : [];
  const right = parts[1] ? parts[1].split(":").map((hex) => parseInt(hex, 16)) : [];
  const missing = 8 - left.length - right.length;
  const groups = [...left, ...new Array(Math.max(0, missing)).fill(0), ...right];
  const out = Buffer.alloc(17);
  out[0] = 4;
  for (let i = 0; i < 8; i++) out.writeUInt16BE(groups[i] ?? 0, 1 + i * 2);
  return out;
}

async function openSocks5Tunnel(proxy, targetHost, targetPort) {
  const socket = await new Promise((resolve, reject) => {
    const conn = net.connect(proxy.port, proxy.host, () => {
      conn.off("error", reject);
      resolve(conn);
    });
    conn.once("error", reject);
  });
  try {
    const hasAuth = proxy.username !== null && proxy.password !== null;
    socket.write(hasAuth ? Buffer.from([5, 2, 0, 2]) : Buffer.from([5, 1, 0]));
    let { data: methodReply, rest } = await readExact(socket, 2);
    if (methodReply[0] !== 5) throw new Error("Invalid SOCKS5 protocol version.");
    if (methodReply[1] === 2) {
      if (!hasAuth) throw new Error("SOCKS5 proxy requires authentication.");
      const ub = Buffer.from(proxy.username, "utf8");
      const pb = Buffer.from(proxy.password, "utf8");
      if (ub.length > 255 || pb.length > 255) throw new Error("SOCKS5 credentials exceed 255 bytes.");
      socket.write(Buffer.concat([Buffer.from([1, ub.length]), ub, Buffer.from([pb.length]), pb]));
      const auth = await readExact(socket, 2, rest);
      rest = auth.rest;
      if (auth.data[0] !== 1 || auth.data[1] !== 0) throw new Error("SOCKS5 proxy rejected credentials.");
    } else if (methodReply[1] !== 0) {
      throw new Error("SOCKS5 proxy refused offered authentication methods.");
    }

    let addrBuf;
    const ipVersion = net.isIP(targetHost);
    if (ipVersion === 4) {
      addrBuf = Buffer.from([1, ...targetHost.split(".").map(Number)]);
    } else if (ipVersion === 6) {
      addrBuf = encodeIpv6Socks(targetHost);
    } else if (proxy.scheme === "socks5h") {
      const hb = Buffer.from(targetHost, "utf8");
      if (!hb.length || hb.length > 255) throw new Error("Invalid SOCKS5 target host.");
      addrBuf = Buffer.concat([Buffer.from([3, hb.length]), hb]);
    } else {
      const resolved = await lookup(targetHost);
      addrBuf = resolved.family === 4
        ? Buffer.from([1, ...resolved.address.split(".").map(Number)])
        : encodeIpv6Socks(resolved.address);
    }
    const portBuf = Buffer.alloc(2);
    portBuf.writeUInt16BE(targetPort, 0);
    socket.write(Buffer.concat([Buffer.from([5, 1, 0]), addrBuf, portBuf]));
    const head = await readExact(socket, 4, rest);
    rest = head.rest;
    if (head.data[0] !== 5 || head.data[1] !== 0) {
      throw new Error(`SOCKS5 proxy CONNECT failed (code ${head.data[1]}).`);
    }
    const atyp = head.data[3];
    if (atyp === 1) rest = (await readExact(socket, 6, rest)).rest;
    else if (atyp === 4) rest = (await readExact(socket, 18, rest)).rest;
    else if (atyp === 3) {
      const len = await readExact(socket, 1, rest);
      rest = (await readExact(socket, len.data[0] + 2, len.rest)).rest;
    } else {
      throw new Error("SOCKS5 proxy returned an invalid address type.");
    }
    if (rest.length > 0) socket.unshift(rest);
    return socket;
  } catch (error) {
    socket.destroy();
    throw error;
  }
}

async function openHttpConnectTunnel(proxy, targetHost, targetPort) {
  const transport = proxy.scheme === "https"
    ? await new Promise((resolve, reject) => {
      const conn = tls.connect({ host: proxy.host, port: proxy.port, servername: proxy.host }, () => {
        conn.off("error", reject);
        resolve(conn);
      });
      conn.once("error", reject);
    })
    : await new Promise((resolve, reject) => {
      const conn = net.connect(proxy.port, proxy.host, () => {
        conn.off("error", reject);
        resolve(conn);
      });
      conn.once("error", reject);
    });
  try {
    const authority = targetHost.includes(":") ? `[${targetHost}]:${targetPort}` : `${targetHost}:${targetPort}`;
    const lines = [`CONNECT ${authority} HTTP/1.1`, `Host: ${authority}`];
    if (proxy.username !== null && proxy.password !== null) {
      const encoded = Buffer.from(`${proxy.username}:${proxy.password}`, "utf8").toString("base64");
      lines.push(`Proxy-Authorization: Basic ${encoded}`);
    }
    transport.write(`${lines.join("\r\n")}\r\n\r\n`);
    const { head, rest } = await readHeaders(transport);
    const statusLine = head.toString("latin1").split("\r\n", 1)[0] ?? "";
    const match = /^HTTP\/1\.[01] (\d{3})/.exec(statusLine);
    const status = match ? Number(match[1]) : 0;
    if (status < 200 || status >= 300) {
      throw new Error(`HTTP proxy refused CONNECT tunnel with status ${status || "unknown"}.`);
    }
    if (rest.length > 0) transport.unshift(rest);
    return transport;
  } catch (error) {
    transport.destroy();
    throw error;
  }
}

async function openProxyTunnel(proxy, targetHost, targetPort) {
  if (proxy.scheme === "socks5" || proxy.scheme === "socks5h") {
    return openSocks5Tunnel(proxy, targetHost, targetPort);
  }
  return openHttpConnectTunnel(proxy, targetHost, targetPort);
}

function createProxyAgent(proxy, isSecure) {
  const Base = isSecure ? https.Agent : http.Agent;
  class TunnelAgent extends Base {
    createConnection(options, callback) {
      const targetHost = (options.host || options.hostname || "").replace(/^\[|\]$/g, "");
      const targetPort = Number(options.port) || (isSecure ? 443 : 80);
      openProxyTunnel(proxy, targetHost, targetPort)
        .then((tunnel) => {
          if (!isSecure) {
            callback(null, tunnel);
            return;
          }
          const tlsSocket = tls.connect({
            socket: tunnel,
            servername: options.servername || targetHost,
          });
          tlsSocket.once("error", (err) => {
            tunnel.destroy();
            callback(err);
          });
          tlsSocket.once("secureConnect", () => {
            callback(null, tlsSocket);
          });
        })
        .catch((error) => callback(error));
    }
  }
  return new TunnelAgent({ keepAlive: false });
}

function createWebSocketAgent(targetUrl, env = process.env) {
  const url = targetUrl instanceof URL ? targetUrl : new URL(String(targetUrl));
  const proxy = resolveProxyForUrl(url, env);
  if (!proxy) return undefined;
  return createProxyAgent(proxy, url.protocol === "wss:");
}

async function proxyFetch(input, init = {}, env = process.env) {
  const url = input instanceof URL ? input : new URL(String(input));
  if (typeof globalThis.fetch === "function" && globalThis.fetch !== NATIVE_FETCH) {
    return globalThis.fetch(input, init);
  }
  const proxy = resolveProxyForUrl(url, env);
  if (!proxy) {
    return fetch(input, init);
  }
  const isSecure = url.protocol === "https:";
  const agent = createProxyAgent(proxy, isSecure);
  const method = (init.method || "GET").toUpperCase();
  const headers = {};
  if (init.headers) {
    if (init.headers instanceof Headers) {
      for (const [k, v] of init.headers.entries()) headers[k] = v;
    } else if (Array.isArray(init.headers)) {
      for (const [k, v] of init.headers) headers[k] = v;
    } else {
      Object.assign(headers, init.headers);
    }
  }
  let bodyBuffer = null;
  if (init.body !== undefined && init.body !== null) {
    if (Buffer.isBuffer(init.body)) {
      bodyBuffer = init.body;
    } else if (init.body instanceof URLSearchParams) {
      bodyBuffer = Buffer.from(init.body.toString(), "utf8");
      if (!Object.keys(headers).some((k) => k.toLowerCase() === "content-type")) {
        headers["content-type"] = "application/x-www-form-urlencoded;charset=UTF-8";
      }
    } else if (typeof init.body === "string") {
      bodyBuffer = Buffer.from(init.body, "utf8");
    } else if (init.body instanceof Uint8Array) {
      bodyBuffer = Buffer.from(init.body);
    } else {
      bodyBuffer = Buffer.from(String(init.body), "utf8");
    }
    if (!Object.keys(headers).some((k) => k.toLowerCase() === "content-length")) {
      headers["content-length"] = String(bodyBuffer.length);
    }
  }
  const client = isSecure ? https : http;
  return new Promise((resolve, reject) => {
    const req = client.request(
      url,
      { method, headers, agent },
      (res) => {
        if (init.redirect === "error" && res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
          res.resume();
          reject(new Error(`Unexpected redirect (${res.statusCode}).`));
          return;
        }
        const chunks = [];
        res.on("data", (chunk) => chunks.push(chunk));
        res.on("end", () => {
          const payload = Buffer.concat(chunks);
          const status = res.statusCode ?? 0;
          const respHeaders = new Headers();
          for (const [k, v] of Object.entries(res.headers)) {
            if (Array.isArray(v)) {
              for (const item of v) respHeaders.append(k, item);
            } else if (v !== undefined) {
              respHeaders.set(k, v);
            }
          }
          resolve({
            ok: status >= 200 && status < 300,
            status,
            statusText: res.statusMessage ?? "",
            headers: respHeaders,
            async text() { return payload.toString("utf8"); },
            async json() { return JSON.parse(payload.toString("utf8")); },
            async arrayBuffer() {
              return payload.buffer.slice(payload.byteOffset, payload.byteOffset + payload.byteLength);
            },
          });
        });
        res.on("error", reject);
      },
    );
    const onAbort = () => req.destroy(init.signal?.reason ?? new Error("Request aborted."));
    if (init.signal) {
      if (init.signal.aborted) {
        onAbort();
        return;
      }
      init.signal.addEventListener("abort", onAbort, { once: true });
      req.once("close", () => init.signal.removeEventListener("abort", onAbort));
    }
    req.once("error", reject);
    if (bodyBuffer) req.write(bodyBuffer);
    req.end();
  });
}

function electronProxyConfig(env = process.env) {
  const rules = [];
  const httpsHit = readEnv(["HTTPS_PROXY", "https_proxy"], env);
  const httpHit = readEnv(["HTTP_PROXY", "http_proxy"], env);
  const allHit = readEnv(["ALL_PROXY", "all_proxy"], env);
  const toChromiumProxy = (parsed) => {
    const scheme = parsed.scheme === "socks5h" ? "socks5" : parsed.scheme;
    const host = parsed.host.includes(":") ? `[${parsed.host}]` : parsed.host;
    return `${scheme}://${host}:${parsed.port}`;
  };
  if (httpsHit) rules.push(`https=${toChromiumProxy(parseProxyUrl(httpsHit.key, httpsHit.value))}`);
  if (httpHit) rules.push(`http=${toChromiumProxy(parseProxyUrl(httpHit.key, httpHit.value))}`);
  if (allHit) {
    const parsed = parseProxyUrl(allHit.key, allHit.value);
    if (!httpsHit && !httpHit) {
      rules.push(toChromiumProxy(parsed));
    } else {
      if (!httpsHit) rules.push(`https=${toChromiumProxy(parsed)}`);
      if (!httpHit) rules.push(`http=${toChromiumProxy(parsed)}`);
    }
  }
  if (!rules.length) return null;
  const noProxy = readEnv(["NO_PROXY", "no_proxy"], env)?.value ?? "";
  return {
    mode: "fixed_servers",
    proxyRules: rules.join(";"),
    ...(noProxy ? { proxyBypassRules: noProxy } : {}),
  };
}

function proxyEnvironmentEntries(env = process.env) {
  const out = {};
  if (!env || typeof env !== "object") return out;
  for (const key of PROXY_ENV_NAMES) {
    if (typeof env[key] === "string" && env[key].trim()) {
      out[key] = env[key].trim();
    }
  }
  return out;
}

module.exports = {
  PROXY_ENV_NAMES,
  createWebSocketAgent,
  electronProxyConfig,
  matchesNoProxy,
  parseProxyUrl,
  proxyEnvironmentEntries,
  proxyFetch,
  resolveProxyForUrl,
};
