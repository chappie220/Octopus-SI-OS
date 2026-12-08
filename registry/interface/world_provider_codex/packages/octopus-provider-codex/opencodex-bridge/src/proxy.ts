import { randomBytes, timingSafeEqual } from "node:crypto";
import { lookup } from "node:dns/promises";
import { createServer, isIP, Socket, type Server } from "node:net";

type ProxyScheme = "http" | "https" | "socks5" | "socks5h";

type ParsedProxy = {
  scheme: ProxyScheme;
  host: string;
  port: number;
  username?: string;
  password?: string;
  url: string;
};

type SocksBridgeEntry = {
  proxyUrl: string;
  server: Server;
};

const socksBridges = new Map<string, Promise<SocksBridgeEntry>>();

function readEnv(keys: readonly string[], env: NodeJS.ProcessEnv = process.env): { key: string; value: string } | null {
  for (const key of keys) {
    const value = env[key]?.trim();
    if (value) return { key, value };
  }
  return null;
}

export function parseProxyUrl(envName: string, raw: string): ParsedProxy {
  if (/[\x00-\x1f\x7f]/.test(raw)) {
    throw new Error(`proxy env var '${envName}' contains control characters`);
  }
  let parsed: URL;
  try {
    parsed = new URL(raw);
  } catch {
    throw new Error(`proxy env var '${envName}' is not a valid proxy URL`);
  }
  const scheme = parsed.protocol.slice(0, -1).toLowerCase();
  if (scheme !== "http" && scheme !== "https" && scheme !== "socks5" && scheme !== "socks5h") {
    throw new Error(`proxy env var '${envName}' uses unsupported scheme '${scheme}'`);
  }
  const host = parsed.hostname.replace(/^\[|\]$/g, "");
  if (!host) throw new Error(`proxy env var '${envName}' has no host`);
  if ((parsed.pathname && parsed.pathname !== "/") || parsed.search || parsed.hash) {
    throw new Error(`proxy env var '${envName}' must not include a path, query, or fragment`);
  }
  const port = parsed.port
    ? Number(parsed.port)
    : scheme === "http" ? 80 : scheme === "https" ? 443 : 1080;
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    throw new Error(`proxy env var '${envName}' has an invalid port`);
  }
  const hasUser = parsed.username.length > 0;
  const hasPass = parsed.password.length > 0;
  if (hasUser !== hasPass) {
    throw new Error(`proxy env var '${envName}' requires both username and password when authenticating`);
  }
  return {
    scheme,
    host,
    port,
    username: hasUser ? decodeURIComponent(parsed.username) : undefined,
    password: hasPass ? decodeURIComponent(parsed.password) : undefined,
    url: raw.replace(/\/$/, ""),
  };
}

export function matchesNoProxy(noProxy: string, host: string, port: number): boolean {
  const hostLower = host.replace(/^\[|\]$/g, "").replace(/\.$/, "").toLowerCase();
  const hostIpVersion = isIP(hostLower);
  for (const raw of noProxy.split(",")) {
    const entry = raw.trim();
    if (!entry) continue;
    if (entry === "*") return true;
    if (entry.includes("/")) {
      if (hostIpVersion === 4 && ipv4InCidr(hostLower, entry)) return true;
      continue;
    }
    let patternHost = entry;
    let patternPort: number | undefined;
    if (entry.startsWith("[") && entry.includes("]")) {
      const end = entry.indexOf("]");
      patternHost = entry.slice(1, end);
      const rest = entry.slice(end + 1);
      if (rest.startsWith(":") && /^\d+$/.test(rest.slice(1))) patternPort = Number(rest.slice(1));
    } else if (entry.split(":").length === 2) {
      const [h, p] = entry.split(":");
      if (p && /^\d+$/.test(p)) {
        patternHost = h!;
        patternPort = Number(p);
      }
    }
    if (patternPort !== undefined && patternPort !== port) continue;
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

function ipv4InCidr(ip: string, cidr: string): boolean {
  const [net, bitsStr] = cidr.split("/");
  if (!net || !bitsStr || !/^\d+$/.test(bitsStr) || isIP(net) !== 4) return false;
  const bits = Number(bitsStr);
  if (bits < 0 || bits > 32) return false;
  const toInt = (addr: string) => addr.split(".").reduce((acc, part) => ((acc << 8) | Number(part)) >>> 0, 0);
  const mask = bits === 0 ? 0 : (0xffffffff << (32 - bits)) >>> 0;
  return (toInt(ip) & mask) === (toInt(net) & mask);
}

export function resolveEnvProxyForUrl(target: URL, env: NodeJS.ProcessEnv = process.env): ParsedProxy | null {
  const host = target.hostname.replace(/^\[|\]$/g, "");
  const scheme = target.protocol.slice(0, -1).toLowerCase();
  const port = target.port
    ? Number(target.port)
    : scheme === "https" || scheme === "wss" ? 443 : 80;
  const noProxy = readEnv(["NO_PROXY", "no_proxy"], env)?.value ?? "";
  if (noProxy && matchesNoProxy(noProxy, host, port)) return null;
  const keys = scheme === "wss"
    ? ["WSS_PROXY", "wss_proxy", "HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
    : scheme === "ws"
      ? ["WS_PROXY", "ws_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"]
      : scheme === "https"
        ? ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"]
        : ["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"];
  const hit = readEnv(keys, env);
  return hit ? parseProxyUrl(hit.key, hit.value) : null;
}

async function getSocksLoopbackProxyUrl(proxy: ParsedProxy): Promise<string> {
  let pending = socksBridges.get(proxy.url);
  if (!pending) {
    pending = startSocksLoopbackBridge(proxy);
    socksBridges.set(proxy.url, pending);
  }
  return (await pending).proxyUrl;
}

async function startSocksLoopbackBridge(proxy: ParsedProxy): Promise<SocksBridgeEntry> {
  const token = randomBytes(16).toString("hex");
  const expectedAuth = Buffer.from(`Basic ${Buffer.from(`octopus:${token}`).toString("base64")}`);
  const server = createServer((client) => {
    void handleBridgeSocket(client, proxy, expectedAuth).catch(() => client.destroy());
  });
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      server.off("error", reject);
      resolve();
    });
  });
  server.unref();
  const address = server.address();
  if (!address || typeof address === "string") {
    server.close();
    throw new Error("SOCKS5 loopback bridge failed to bind");
  }
  return {
    proxyUrl: `http://octopus:${token}@127.0.0.1:${address.port}`,
    server,
  };
}

function readUntil(socket: Socket, delimiter: Buffer, maxBytes: number): Promise<{ head: Buffer; rest: Buffer }> {
  return new Promise((resolve, reject) => {
    let buffer = Buffer.alloc(0);
    const onData = (chunk: Buffer) => {
      buffer = Buffer.concat([buffer, chunk]);
      const idx = buffer.indexOf(delimiter);
      if (idx !== -1) {
        cleanup();
        resolve({ head: buffer.subarray(0, idx), rest: buffer.subarray(idx + delimiter.length) });
        return;
      }
      if (buffer.length > maxBytes) {
        cleanup();
        reject(new Error("proxy request headers exceed limit"));
      }
    };
    const onError = (err: Error) => { cleanup(); reject(err); };
    const onClose = () => { cleanup(); reject(new Error("proxy connection closed early")); };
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

function readExact(socket: Socket, length: number, initial: Buffer = Buffer.alloc(0)): Promise<{ data: Buffer; rest: Buffer }> {
  return new Promise((resolve, reject) => {
    let buffer = initial;
    if (buffer.length >= length) {
      resolve({ data: buffer.subarray(0, length), rest: buffer.subarray(length) });
      return;
    }
    const onData = (chunk: Buffer) => {
      buffer = Buffer.concat([buffer, chunk]);
      if (buffer.length >= length) {
        cleanup();
        resolve({ data: buffer.subarray(0, length), rest: buffer.subarray(length) });
      }
    };
    const onError = (err: Error) => { cleanup(); reject(err); };
    const onClose = () => { cleanup(); reject(new Error("SOCKS5 connection closed early")); };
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

async function openSocks5Socket(proxy: ParsedProxy, targetHost: string, targetPort: number): Promise<Socket> {
  const sock = new Socket();
  await new Promise<void>((resolve, reject) => {
    sock.once("error", reject);
    sock.connect(proxy.port, proxy.host, () => {
      sock.off("error", reject);
      resolve();
    });
  });
  try {
    const hasAuth = proxy.username !== undefined && proxy.password !== undefined;
    sock.write(hasAuth ? Buffer.from([5, 2, 0, 2]) : Buffer.from([5, 1, 0]));
    let { data: methodReply, rest } = await readExact(sock, 2);
    if (methodReply[0] !== 5) throw new Error("invalid SOCKS5 version");
    if (methodReply[1] === 2) {
      if (!hasAuth) throw new Error("SOCKS5 proxy requires authentication");
      const ub = Buffer.from(proxy.username!, "utf8");
      const pb = Buffer.from(proxy.password!, "utf8");
      if (ub.length > 255 || pb.length > 255) throw new Error("SOCKS5 credentials too long");
      sock.write(Buffer.concat([Buffer.from([1, ub.length]), ub, Buffer.from([pb.length]), pb]));
      const auth = await readExact(sock, 2, rest);
      rest = auth.rest;
      if (auth.data[0] !== 1 || auth.data[1] !== 0) throw new Error("SOCKS5 authentication rejected");
    } else if (methodReply[1] !== 0) {
      throw new Error("SOCKS5 proxy refused authentication methods");
    }
    let addrBuf: Buffer;
    const ipVer = isIP(targetHost);
    if (ipVer === 4) {
      addrBuf = Buffer.from([1, ...targetHost.split(".").map(Number)]);
    } else if (ipVer === 6) {
      addrBuf = encodeIpv6Socks(targetHost);
    } else if (proxy.scheme === "socks5h") {
      const hb = Buffer.from(targetHost, "utf8");
      if (hb.length === 0 || hb.length > 255) throw new Error("invalid SOCKS5 target host");
      addrBuf = Buffer.concat([Buffer.from([3, hb.length]), hb]);
    } else {
      const resolved = await lookup(targetHost);
      addrBuf = resolved.family === 4
        ? Buffer.from([1, ...resolved.address.split(".").map(Number)])
        : encodeIpv6Socks(resolved.address);
    }
    const portBuf = Buffer.alloc(2);
    portBuf.writeUInt16BE(targetPort, 0);
    sock.write(Buffer.concat([Buffer.from([5, 1, 0]), addrBuf, portBuf]));
    const head = await readExact(sock, 4, rest);
    rest = head.rest;
    if (head.data[0] !== 5 || head.data[1] !== 0) {
      throw new Error(`SOCKS5 connect failed (code ${head.data[1]})`);
    }
    const atyp = head.data[3];
    if (atyp === 1) {
      rest = (await readExact(sock, 6, rest)).rest;
    } else if (atyp === 4) {
      rest = (await readExact(sock, 18, rest)).rest;
    } else if (atyp === 3) {
      const len = await readExact(sock, 1, rest);
      rest = (await readExact(sock, len.data[0]! + 2, len.rest)).rest;
    } else {
      throw new Error("SOCKS5 reply returned invalid address type");
    }
    if (rest.length > 0) sock.unshift(rest);
    return sock;
  } catch (error) {
    sock.destroy();
    throw error;
  }
}

function encodeIpv6Socks(addr: string): Buffer {
  const parts = addr.split("::");
  const left = parts[0] ? parts[0].split(":").map((h) => parseInt(h, 16)) : [];
  const right = parts[1] ? parts[1].split(":").map((h) => parseInt(h, 16)) : [];
  const missing = 8 - left.length - right.length;
  const groups = [...left, ...new Array<number>(Math.max(0, missing)).fill(0), ...right];
  const out = Buffer.alloc(17);
  out[0] = 4;
  for (let i = 0; i < 8; i++) out.writeUInt16BE(groups[i] ?? 0, 1 + i * 2);
  return out;
}

async function handleBridgeSocket(client: Socket, proxy: ParsedProxy, expectedAuth: Buffer): Promise<void> {
  const { head, rest } = await readUntil(client, Buffer.from("\r\n\r\n"), 16384);
  const lines = head.toString("latin1").split("\r\n");
  const [method = "", target = "", version = "HTTP/1.1"] = (lines[0] ?? "").split(" ");
  let authorized = false;
  const headers: string[] = [];
  for (const line of lines.slice(1)) {
    const colon = line.indexOf(":");
    if (colon < 0) continue;
    const name = line.slice(0, colon).trim().toLowerCase();
    const value = line.slice(colon + 1).trim();
    if (name === "proxy-authorization") {
      const actual = Buffer.from(value);
      if (actual.length === expectedAuth.length && timingSafeEqual(actual, expectedAuth)) {
        authorized = true;
      }
      continue;
    }
    if (name === "proxy-connection") continue;
    headers.push(line);
  }
  if (!authorized) {
    client.end("HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    return;
  }
  if (method.toUpperCase() === "CONNECT") {
    let host = target;
    let port = 443;
    if (target.startsWith("[")) {
      const end = target.indexOf("]");
      host = target.slice(1, end);
      port = Number(target.slice(end + 2)) || 443;
    } else {
      const idx = target.lastIndexOf(":");
      if (idx > 0) {
        host = target.slice(0, idx);
        port = Number(target.slice(idx + 1)) || 443;
      }
    }
    const remote = await openSocks5Socket(proxy, host, port);
    client.write("HTTP/1.1 200 Connection Established\r\n\r\n");
    if (rest.length > 0) remote.write(rest);
    client.pipe(remote);
    remote.pipe(client);
    client.on("error", () => remote.destroy());
    remote.on("error", () => client.destroy());
    return;
  }
  const url = new URL(target);
  const host = url.hostname.replace(/^\[|\]$/g, "");
  const port = url.port ? Number(url.port) : 80;
  const remote = await openSocks5Socket(proxy, host, port);
  const path = `${url.pathname || "/"}${url.search}`;
  remote.write(`${method} ${path} ${version}\r\n${headers.join("\r\n")}\r\n\r\n`);
  if (rest.length > 0) remote.write(rest);
  client.pipe(remote);
  remote.pipe(client);
  client.on("error", () => remote.destroy());
  remote.on("error", () => client.destroy());
}

export async function proxyFetch(target: URL, init: RequestInit): Promise<Response> {
  const proxy = resolveEnvProxyForUrl(target);
  if (!proxy) return fetch(target, init);
  const proxyUrl = proxy.scheme === "socks5" || proxy.scheme === "socks5h"
    ? await getSocksLoopbackProxyUrl(proxy)
    : proxy.url;
  return fetch(target, { ...init, proxy: proxyUrl } as RequestInit);
}
