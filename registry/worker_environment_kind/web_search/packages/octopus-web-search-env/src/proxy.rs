use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use reqwest::{ClientBuilder, NoProxy, Proxy, Url};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const SOCKS_IO_TIMEOUT: Duration = Duration::from_secs(30);

static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProxyScheme {
    Http,
    Https,
    Socks5 { remote_dns: bool },
}

#[derive(Clone, Debug)]
struct ParsedProxy {
    scheme: ProxyScheme,
    host: String,
    port: u16,
    username: Option<String>,
    password: Option<String>,
    sanitized_url: String,
}

#[derive(Clone, Debug, Default)]
struct EnvProxyConfig {
    http: Option<ParsedProxy>,
    https: Option<ParsedProxy>,
    all: Option<ParsedProxy>,
    no_proxy: Option<String>,
}

pub(crate) struct ProxyGuard {
    _bridges: Vec<SocksLoopbackBridge>,
}

struct SocksLoopbackBridge {
    addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
}

impl Drop for SocksLoopbackBridge {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(100));
    }
}

pub(crate) fn configure_reqwest_client_builder(
    builder: ClientBuilder,
) -> Result<(ClientBuilder, Option<Arc<ProxyGuard>>), String> {
    let config = EnvProxyConfig::from_env()?;
    configure_reqwest_client_builder_with_config(builder, &config)
}

pub(crate) fn configure_reqwest_client_builder_with_override(
    builder: ClientBuilder,
    override_env: Option<&str>,
) -> Result<(ClientBuilder, Option<Arc<ProxyGuard>>), String> {
    if let Some(env_name) = override_env.map(str::trim).filter(|value| !value.is_empty()) {
        if env_name
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
        {
            return Err("web provider proxy_env is malformed".to_string());
        }
        if let Some(raw) = std::env::var(env_name)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
        {
            let parsed = parse_proxy_url(env_name, &raw)?;
            let no_proxy = read_plain_env(&|key| std::env::var(key).ok(), &["NO_PROXY", "no_proxy"]);
            let config = EnvProxyConfig {
                http: None,
                https: None,
                all: Some(parsed),
                no_proxy,
            };
            return configure_reqwest_client_builder_with_config(builder, &config);
        }
    }
    configure_reqwest_client_builder(builder)
}

fn configure_reqwest_client_builder_with_config(
    builder: ClientBuilder,
    config: &EnvProxyConfig,
) -> Result<(ClientBuilder, Option<Arc<ProxyGuard>>), String> {
    let mut builder = builder.no_proxy();
    let mut bridges = Vec::new();
    let no_proxy = config.no_proxy.as_deref();

    if let Some(proxy) = &config.https {
        let reqwest_proxy = build_reqwest_proxy(proxy, ProxyScope::Https, no_proxy, &mut bridges)?;
        builder = builder.proxy(reqwest_proxy);
    }
    if let Some(proxy) = &config.http {
        let reqwest_proxy = build_reqwest_proxy(proxy, ProxyScope::Http, no_proxy, &mut bridges)?;
        builder = builder.proxy(reqwest_proxy);
    }
    if let Some(proxy) = &config.all {
        if config.https.is_none() && config.http.is_none() {
            let reqwest_proxy =
                build_reqwest_proxy(proxy, ProxyScope::All, no_proxy, &mut bridges)?;
            builder = builder.proxy(reqwest_proxy);
        } else {
            if config.https.is_none() {
                let reqwest_proxy =
                    build_reqwest_proxy(proxy, ProxyScope::Https, no_proxy, &mut bridges)?;
                builder = builder.proxy(reqwest_proxy);
            }
            if config.http.is_none() {
                let reqwest_proxy =
                    build_reqwest_proxy(proxy, ProxyScope::Http, no_proxy, &mut bridges)?;
                builder = builder.proxy(reqwest_proxy);
            }
        }
    }

    let guard = if bridges.is_empty() {
        None
    } else {
        Some(Arc::new(ProxyGuard { _bridges: bridges }))
    };
    Ok((builder, guard))
}

#[derive(Clone, Copy)]
enum ProxyScope {
    Http,
    Https,
    All,
}

fn build_reqwest_proxy(
    parsed: &ParsedProxy,
    scope: ProxyScope,
    no_proxy: Option<&str>,
    bridges: &mut Vec<SocksLoopbackBridge>,
) -> Result<Proxy, String> {
    let mut proxy = match parsed.scheme {
        ProxyScheme::Http | ProxyScheme::Https => {
            let mut proxy = make_scoped_proxy(scope, &parsed.sanitized_url)?;
            if let (Some(user), Some(pass)) = (&parsed.username, &parsed.password) {
                proxy = proxy.basic_auth(user, pass);
            }
            proxy
        }
        ProxyScheme::Socks5 { .. } => {
            let (bridge, token) = SocksLoopbackBridge::start(parsed.clone())?;
            let url = format!("http://{}", bridge.addr);
            bridges.push(bridge);
            make_scoped_proxy(scope, &url)?.basic_auth("octopus", &token)
        }
    };
    if let Some(list) = no_proxy {
        proxy = proxy.no_proxy(NoProxy::from_string(list));
    }
    Ok(proxy)
}

fn make_scoped_proxy(scope: ProxyScope, url: &str) -> Result<Proxy, String> {
    let result = match scope {
        ProxyScope::Http => Proxy::http(url),
        ProxyScope::Https => Proxy::https(url),
        ProxyScope::All => Proxy::all(url),
    };
    result.map_err(|error| format!("proxy configuration failed: {error}"))
}

impl EnvProxyConfig {
    fn from_env() -> Result<Self, String> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    fn from_lookup<F>(lookup: F) -> Result<Self, String>
    where
        F: Fn(&str) -> Option<String>,
    {
        let http = read_proxy_env(&lookup, &["HTTP_PROXY", "http_proxy"])?;
        let https = read_proxy_env(&lookup, &["HTTPS_PROXY", "https_proxy"])?;
        let all = read_proxy_env(&lookup, &["ALL_PROXY", "all_proxy"])?;
        let no_proxy = read_plain_env(&lookup, &["NO_PROXY", "no_proxy"]);
        Ok(Self {
            http,
            https,
            all,
            no_proxy,
        })
    }
}

fn read_plain_env<F>(lookup: &F, keys: &[&str]) -> Option<String>
where
    F: Fn(&str) -> Option<String>,
{
    for key in keys {
        if let Some(value) = lookup(key) {
            let trimmed = value.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn read_proxy_env<F>(lookup: &F, keys: &[&str]) -> Result<Option<ParsedProxy>, String>
where
    F: Fn(&str) -> Option<String>,
{
    for key in keys {
        let Some(raw) = lookup(key) else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        return parse_proxy_url(key, trimmed).map(Some);
    }
    Ok(None)
}

fn parse_proxy_url(env_name: &str, raw: &str) -> Result<ParsedProxy, String> {
    if raw.chars().any(|ch| ch.is_control()) {
        return Err(format!(
            "proxy env var '{env_name}' contains control characters"
        ));
    }
    let mut url = Url::parse(raw)
        .map_err(|_| format!("proxy env var '{env_name}' is not a valid proxy URL"))?;
    let scheme = match url.scheme() {
        "http" => ProxyScheme::Http,
        "https" => ProxyScheme::Https,
        "socks5" => ProxyScheme::Socks5 { remote_dns: false },
        "socks5h" => ProxyScheme::Socks5 { remote_dns: true },
        other => {
            return Err(format!(
                "proxy env var '{env_name}' uses unsupported scheme '{other}' (expected http, https, socks5, or socks5h)"
            ));
        }
    };
    let host = url
        .host_str()
        .ok_or_else(|| format!("proxy env var '{env_name}' has no host"))?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if host.is_empty() {
        return Err(format!("proxy env var '{env_name}' has an empty host"));
    }
    if !matches!(url.path(), "" | "/") || url.query().is_some() || url.fragment().is_some() {
        return Err(format!(
            "proxy env var '{env_name}' must not include a path, query, or fragment"
        ));
    }
    let port = match url.port() {
        Some(0) => return Err(format!("proxy env var '{env_name}' has invalid port 0")),
        Some(port) => port,
        None => match scheme {
            ProxyScheme::Http => 80,
            ProxyScheme::Https => 443,
            ProxyScheme::Socks5 { .. } => 1080,
        },
    };
    let username = if url.username().is_empty() {
        None
    } else {
        Some(percent_decode(url.username()).map_err(|_| {
            format!("proxy env var '{env_name}' has malformed percent-encoded username")
        })?)
    };
    let password = match url.password() {
        Some(pass) => Some(percent_decode(pass).map_err(|_| {
            format!("proxy env var '{env_name}' has malformed percent-encoded password")
        })?),
        None => None,
    };
    if username.is_some() != password.is_some() {
        return Err(format!(
            "proxy env var '{env_name}' requires both username and password when authenticating"
        ));
    }
    url.set_username("")
        .map_err(|_| format!("proxy env var '{env_name}' could not clear username"))?;
    url.set_password(None)
        .map_err(|_| format!("proxy env var '{env_name}' could not clear password"))?;
    let sanitized_url = url.as_str().trim_end_matches('/').to_string();
    Ok(ParsedProxy {
        scheme,
        host,
        port,
        username,
        password,
        sanitized_url,
    })
}

impl SocksLoopbackBridge {
    fn start(upstream: ParsedProxy) -> Result<(Self, String), String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|error| format!("SOCKS5 loopback bridge bind failed: {error}"))?;
        let addr = listener
            .local_addr()
            .map_err(|error| format!("SOCKS5 loopback bridge address lookup failed: {error}"))?;
        let token = generate_bridge_token();
        let expected_auth = format!("Basic {}", base64_encode(format!("octopus:{token}").as_bytes()));
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = Arc::clone(&shutdown);
        std::thread::Builder::new()
            .name("octopus-socks5-bridge".to_string())
            .spawn(move || {
                for incoming in listener.incoming() {
                    if thread_shutdown.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(stream) = incoming else {
                        continue;
                    };
                    let upstream = upstream.clone();
                    let expected_auth = expected_auth.clone();
                    let _ = std::thread::Builder::new()
                        .name("octopus-socks5-conn".to_string())
                        .spawn(move || {
                            let _ = handle_bridge_client(stream, &upstream, &expected_auth);
                        });
                }
            })
            .map_err(|error| format!("SOCKS5 loopback bridge thread spawn failed: {error}"))?;
        Ok((Self { addr, shutdown }, token))
    }
}

fn handle_bridge_client(
    mut client: TcpStream,
    upstream: &ParsedProxy,
    expected_auth: &str,
) -> io::Result<()> {
    let _ = client.set_read_timeout(Some(SOCKS_IO_TIMEOUT));
    let _ = client.set_write_timeout(Some(SOCKS_IO_TIMEOUT));
    let (header_bytes, leftover) = read_http_head(&mut client)?;
    let head = std::str::from_utf8(&header_bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid HTTP proxy header"))?;
    let mut lines = head.split("\r\n");
    let request_line = lines
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "empty proxy request"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing HTTP method"))?;
    let target = parts
        .next()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing HTTP target"))?;
    let version = parts.next().unwrap_or("HTTP/1.1");

    let mut authorized = false;
    let mut forwarded_headers = Vec::new();
    for line in lines {
        if line.is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("proxy-authorization") {
            if constant_time_eq(value.trim().as_bytes(), expected_auth.as_bytes()) {
                authorized = true;
            }
            continue;
        }
        if name.eq_ignore_ascii_case("proxy-connection") {
            continue;
        }
        forwarded_headers.push(line);
    }
    if !authorized {
        let _ = client.write_all(
            b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"octopus\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
        return Ok(());
    }

    if method.eq_ignore_ascii_case("CONNECT") {
        let (target_host, target_port) = split_authority(target, 443)?;
        let remote = match socks5_connect(upstream, &target_host, target_port) {
            Ok(stream) => stream,
            Err(_) => {
                let _ = client.write_all(
                    b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
                return Ok(());
            }
        };
        client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
        client.flush()?;
        let _ = client.set_read_timeout(None);
        let _ = client.set_write_timeout(None);
        let _ = remote.set_read_timeout(None);
        let _ = remote.set_write_timeout(None);
        relay_streams(client, remote, &leftover)?;
        return Ok(());
    }

    let parsed_target = Url::parse(target)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid proxy target URL"))?;
    let target_host = parsed_target
        .host_str()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "proxy target missing host"))?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    let target_port = parsed_target.port_or_known_default().unwrap_or(80);
    let mut origin_path = parsed_target.path().to_string();
    if origin_path.is_empty() {
        origin_path.push('/');
    }
    if let Some(query) = parsed_target.query() {
        origin_path.push('?');
        origin_path.push_str(query);
    }
    let mut remote = match socks5_connect(upstream, &target_host, target_port) {
        Ok(stream) => stream,
        Err(_) => {
            let _ = client.write_all(
                b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            return Ok(());
        }
    };
    let mut rewritten = format!("{method} {origin_path} {version}\r\n");
    for header in forwarded_headers {
        rewritten.push_str(header);
        rewritten.push_str("\r\n");
    }
    rewritten.push_str("\r\n");
    remote.write_all(rewritten.as_bytes())?;
    let _ = client.set_read_timeout(None);
    let _ = client.set_write_timeout(None);
    let _ = remote.set_read_timeout(None);
    let _ = remote.set_write_timeout(None);
    relay_streams(client, remote, &leftover)?;
    Ok(())
}

fn read_http_head(stream: &mut TcpStream) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let count = stream.read(&mut chunk)?;
        if count == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "connection closed before end of proxy headers",
            ));
        }
        buffer.extend_from_slice(&chunk[..count]);
        if let Some(pos) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let rest = buffer.split_off(pos + 4);
            return Ok((buffer, rest));
        }
        if buffer.len() > MAX_HEADER_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "proxy headers exceed limit",
            ));
        }
    }
}

fn split_authority(authority: &str, default_port: u16) -> io::Result<(String, u16)> {
    if let Some(rest) = authority.strip_prefix('[') {
        let Some((host, port_part)) = rest.split_once(']') else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "malformed IPv6 authority",
            ));
        };
        let port = if let Some(port_str) = port_part.strip_prefix(':') {
            port_str
                .parse::<u16>()
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid authority port"))?
        } else {
            default_port
        };
        return Ok((host.to_string(), port));
    }
    if let Some((host, port_str)) = authority.rsplit_once(':') {
        let port = port_str
            .parse::<u16>()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid authority port"))?;
        return Ok((host.to_string(), port));
    }
    Ok((authority.to_string(), default_port))
}

fn socks5_connect(
    upstream: &ParsedProxy,
    target_host: &str,
    target_port: u16,
) -> io::Result<TcpStream> {
    let remote_dns = matches!(upstream.scheme, ProxyScheme::Socks5 { remote_dns: true });
    let mut stream = connect_host_port(&upstream.host, upstream.port, SOCKS_IO_TIMEOUT)?;
    let _ = stream.set_read_timeout(Some(SOCKS_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKS_IO_TIMEOUT));

    let has_auth = upstream.username.is_some() && upstream.password.is_some();
    if has_auth {
        stream.write_all(&[0x05, 0x02, 0x00, 0x02])?;
    } else {
        stream.write_all(&[0x05, 0x01, 0x00])?;
    }
    let mut method_reply = [0_u8; 2];
    stream.read_exact(&mut method_reply)?;
    if method_reply[0] != 0x05 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid SOCKS5 version",
        ));
    }
    match method_reply[1] {
        0x00 => {}
        0x02 => {
            let (Some(user), Some(pass)) = (&upstream.username, &upstream.password) else {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "SOCKS5 proxy requires authentication",
                ));
            };
            let user_bytes = user.as_bytes();
            let pass_bytes = pass.as_bytes();
            if user_bytes.len() > 255 || pass_bytes.len() > 255 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "SOCKS5 credentials exceed 255 bytes",
                ));
            }
            let mut auth_req = Vec::with_capacity(3 + user_bytes.len() + pass_bytes.len());
            auth_req.push(0x01);
            auth_req.push(user_bytes.len() as u8);
            auth_req.extend_from_slice(user_bytes);
            auth_req.push(pass_bytes.len() as u8);
            auth_req.extend_from_slice(pass_bytes);
            stream.write_all(&auth_req)?;
            let mut auth_reply = [0_u8; 2];
            stream.read_exact(&mut auth_reply)?;
            if auth_reply[0] != 0x01 || auth_reply[1] != 0x00 {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "SOCKS5 authentication rejected",
                ));
            }
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "SOCKS5 proxy refused offered authentication methods",
            ));
        }
    }

    let mut request = Vec::with_capacity(32);
    request.extend_from_slice(&[0x05, 0x01, 0x00]);
    if let Ok(ip) = target_host.parse::<IpAddr>() {
        append_socks_ip(&mut request, ip);
    } else if remote_dns {
        let host_bytes = target_host.as_bytes();
        if host_bytes.is_empty() || host_bytes.len() > 255 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid SOCKS5 domain target",
            ));
        }
        request.push(0x03);
        request.push(host_bytes.len() as u8);
        request.extend_from_slice(host_bytes);
    } else {
        let resolved = (target_host, target_port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "could not resolve target"))?;
        append_socks_ip(&mut request, resolved.ip());
    }
    request.extend_from_slice(&target_port.to_be_bytes());
    stream.write_all(&request)?;

    let mut reply_head = [0_u8; 4];
    stream.read_exact(&mut reply_head)?;
    if reply_head[0] != 0x05 || reply_head[1] != 0x00 {
        return Err(io::Error::new(
            io::ErrorKind::ConnectionRefused,
            format!("SOCKS5 connect failed with code {}", reply_head[1]),
        ));
    }
    match reply_head[3] {
        0x01 => {
            let mut buf = [0_u8; 6];
            stream.read_exact(&mut buf)?;
        }
        0x04 => {
            let mut buf = [0_u8; 18];
            stream.read_exact(&mut buf)?;
        }
        0x03 => {
            let mut len = [0_u8; 1];
            stream.read_exact(&mut len)?;
            let mut buf = vec![0_u8; usize::from(len[0]) + 2];
            stream.read_exact(&mut buf)?;
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "SOCKS5 reply returned invalid address type",
            ));
        }
    }
    Ok(stream)
}

fn append_socks_ip(out: &mut Vec<u8>, ip: IpAddr) {
    match ip {
        IpAddr::V4(v4) => {
            out.push(0x01);
            out.extend_from_slice(&v4.octets());
        }
        IpAddr::V6(v6) => {
            out.push(0x04);
            out.extend_from_slice(&v6.octets());
        }
    }
}

fn connect_host_port(host: &str, port: u16, timeout: Duration) -> io::Result<TcpStream> {
    let mut last_error = None;
    for addr in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(stream) => return Ok(stream),
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| {
        io::Error::new(io::ErrorKind::NotFound, "no addresses resolved for proxy")
    }))
}

fn relay_streams(
    mut client: TcpStream,
    mut remote: TcpStream,
    initial_client_bytes: &[u8],
) -> io::Result<()> {
    if !initial_client_bytes.is_empty() {
        remote.write_all(initial_client_bytes)?;
        remote.flush()?;
    }
    let mut client_writer = client.try_clone()?;
    let mut remote_reader = remote.try_clone()?;
    let backward = std::thread::spawn(move || {
        let _ = io::copy(&mut remote_reader, &mut client_writer);
        let _ = client_writer.shutdown(std::net::Shutdown::Write);
    });
    let _ = io::copy(&mut client, &mut remote);
    let _ = remote.shutdown(std::net::Shutdown::Write);
    let _ = backward.join();
    Ok(())
}

fn generate_bridge_token() -> String {
    let mut bytes = [0_u8; 16];
    let counter = TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = std::process::id();
    for chunk in bytes.chunks_mut(8) {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(counter);
        hasher.write_u128(now);
        hasher.write_u32(pid);
        chunk.copy_from_slice(&hasher.finish().to_le_bytes());
    }
    let mut hex = String::with_capacity(32);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0_u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn percent_decode(input: &str) -> Result<String, ()> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(());
            }
            let hi = hex_nibble(bytes[i + 1]).ok_or(())?;
            let lo = hex_nibble(bytes[i + 2]).ok_or(())?;
            out.push((hi << 4) | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| ())
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn parses_http_https_and_socks5_env_proxies() {
        let map = BTreeMap::from([
            ("HTTPS_PROXY", "https://user%40org:p%40ss@proxy.example:8443"),
            ("all_proxy", "socks5h://127.0.0.1:1080"),
            ("no_proxy", "localhost,127.0.0.1,.internal"),
        ]);
        let config = EnvProxyConfig::from_lookup(|k| map.get(k).map(|v| (*v).to_string())).unwrap();
        let https = config.https.as_ref().unwrap();
        assert_eq!(https.scheme, ProxyScheme::Https);
        assert_eq!(https.host, "proxy.example");
        assert_eq!(https.port, 8443);
        assert_eq!(https.username.as_deref(), Some("user@org"));
        assert_eq!(https.password.as_deref(), Some("p@ss"));
        assert_eq!(https.sanitized_url, "https://proxy.example:8443");

        let all = config.all.as_ref().unwrap();
        assert_eq!(all.scheme, ProxyScheme::Socks5 { remote_dns: true });
        assert_eq!(all.host, "127.0.0.1");
        assert_eq!(all.port, 1080);
        assert_eq!(config.no_proxy.as_deref(), Some("localhost,127.0.0.1,.internal"));
    }

    #[test]
    fn fails_closed_on_malformed_or_unsupported_proxy_env() {
        let bad_scheme = BTreeMap::from([("ALL_PROXY", "ftp://proxy.example:21")]);
        assert!(EnvProxyConfig::from_lookup(|k| bad_scheme.get(k).map(|v| (*v).to_string())).is_err());

        let half_auth = BTreeMap::from([("HTTPS_PROXY", "https://onlyuser@proxy.example:8443")]);
        assert!(EnvProxyConfig::from_lookup(|k| half_auth.get(k).map(|v| (*v).to_string())).is_err());
    }
}
