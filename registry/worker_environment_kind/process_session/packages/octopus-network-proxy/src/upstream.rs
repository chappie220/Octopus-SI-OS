use crate::connect_policy::TargetCheckedTcpConnector;
use crate::rustls_provider::ensure_rustls_crypto_provider;
use crate::state::NetworkProxyState;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use rama_core::Layer;
use rama_core::Service;
use rama_core::error::BoxError;
use rama_core::error::ErrorExt as _;
use rama_core::error::OpaqueError;
use rama_core::extensions::Extensions;
use rama_core::extensions::ExtensionsMut;
use rama_core::extensions::ExtensionsRef;
use rama_core::service::BoxService;
use rama_http::Body;
use rama_http::Request;
use rama_http::Response;
use rama_http::header;
use rama_http::layer::version_adapter::RequestVersionAdapter;
use rama_http_backend::client::HttpClientService;
use rama_http_backend::client::HttpConnector;
use rama_http_backend::client::proxy::layer::HttpProxyConnectorLayer;
use rama_net::address::ProxyAddress;
use rama_net::client::EstablishedClientConnection;
use rama_net::http::RequestContext;
use rama_net::stream::Socket;
use rama_net::transport::TryRefIntoTransportContext;
use rama_tls_rustls::client::TlsConnectorDataBuilder;
use rama_tls_rustls::client::TlsConnectorLayer;
use std::fmt;
use std::future::poll_fn;
use std::io;
use std::io::Read as _;
use std::io::Write as _;
use std::net::IpAddr;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::Context;
use std::task::Poll;
use std::time::Instant;
use tokio::io::AsyncRead;
use tokio::io::AsyncReadExt as _;
use tokio::io::AsyncWrite;
use tokio::io::AsyncWriteExt as _;
use tokio::io::ReadBuf;
use tracing::info;
use tracing::warn;
use url::Url;

#[cfg(target_os = "macos")]
use rama_unix::client::UnixConnector;

const MAX_CONNECT_HEADER_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UpstreamProxyScheme {
    Http,
    Https,
    Socks5 { remote_dns: bool },
}

#[derive(Clone, Debug)]
pub(crate) struct UpstreamProxy {
    pub(crate) scheme: UpstreamProxyScheme,
    pub(crate) host: String,
    pub(crate) port: u16,
    pub(crate) username: Option<String>,
    pub(crate) password: Option<String>,
    pub(crate) http_proxy_address: Option<ProxyAddress>,
}

impl UpstreamProxy {
    pub(crate) fn display_target(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

#[derive(Clone, Debug, Default)]
struct ProxyConfig {
    http: Option<UpstreamProxy>,
    https: Option<UpstreamProxy>,
    ws: Option<UpstreamProxy>,
    wss: Option<UpstreamProxy>,
    all: Option<UpstreamProxy>,
    no_proxy: Option<String>,
}

impl ProxyConfig {
    fn from_env() -> Self {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    fn from_lookup<F>(lookup: F) -> Self
    where
        F: Fn(&str) -> Option<String>,
    {
        let http = read_proxy_env(&lookup, &["HTTP_PROXY", "http_proxy"]);
        let https = read_proxy_env(&lookup, &["HTTPS_PROXY", "https_proxy"]);
        let ws = read_proxy_env(&lookup, &["WS_PROXY", "ws_proxy"]);
        let wss = read_proxy_env(&lookup, &["WSS_PROXY", "wss_proxy"]);
        let all = read_proxy_env(&lookup, &["ALL_PROXY", "all_proxy"]);
        let no_proxy = read_plain_env(&lookup, &["NO_PROXY", "no_proxy"]);
        Self {
            http,
            https,
            ws,
            wss,
            all,
            no_proxy,
        }
    }

    fn is_bypassed(&self, host: &str, port: u16) -> bool {
        self.no_proxy
            .as_deref()
            .is_some_and(|list| matches_no_proxy(list, host, port))
    }

    fn proxy_for_http(
        &self,
        is_secure: bool,
        is_websocket: bool,
        host: &str,
        port: u16,
    ) -> Option<UpstreamProxy> {
        if self.is_bypassed(host, port) {
            return None;
        }
        if is_websocket {
            if is_secure {
                self.wss
                    .clone()
                    .or_else(|| self.https.clone())
                    .or_else(|| self.all.clone())
            } else {
                self.ws
                    .clone()
                    .or_else(|| self.http.clone())
                    .or_else(|| self.all.clone())
            }
        } else if is_secure {
            self.https
                .clone()
                .or_else(|| self.http.clone())
                .or_else(|| self.all.clone())
        } else {
            self.http.clone().or_else(|| self.all.clone())
        }
    }

    fn proxy_for_connect(&self, host: &str, port: u16) -> Option<UpstreamProxy> {
        if self.is_bypassed(host, port) {
            return None;
        }
        self.https
            .clone()
            .or_else(|| self.http.clone())
            .or_else(|| self.all.clone())
    }

    fn proxy_for_socks5(&self, host: &str, port: u16) -> Option<UpstreamProxy> {
        if self.is_bypassed(host, port) {
            return None;
        }
        self.all
            .clone()
            .or_else(|| self.https.clone())
            .or_else(|| self.http.clone())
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

fn read_proxy_env<F>(lookup: &F, keys: &[&str]) -> Option<UpstreamProxy>
where
    F: Fn(&str) -> Option<String>,
{
    for key in keys {
        let Some(raw) = lookup(key) else {
            continue;
        };
        let value = raw.trim();
        if value.is_empty() {
            continue;
        }
        match parse_upstream_proxy(value) {
            Ok(proxy) => return Some(proxy),
            Err(err) => {
                warn!("ignoring {key}: {err}");
            }
        }
    }
    None
}

fn parse_upstream_proxy(raw: &str) -> Result<UpstreamProxy, String> {
    if raw.chars().any(|ch| ch.is_control()) {
        return Err("proxy address contains control characters".to_string());
    }
    let normalized = if raw.contains("://") {
        raw.to_string()
    } else {
        format!("http://{raw}")
    };
    let url = Url::parse(&normalized).map_err(|err| format!("invalid proxy URL ({err})"))?;
    let scheme = match url.scheme() {
        "http" => UpstreamProxyScheme::Http,
        "https" => UpstreamProxyScheme::Https,
        "socks5" => UpstreamProxyScheme::Socks5 { remote_dns: false },
        "socks5h" => UpstreamProxyScheme::Socks5 { remote_dns: true },
        other => return Err(format!("unsupported proxy scheme '{other}'")),
    };
    let host = url
        .host_str()
        .ok_or_else(|| "proxy URL missing host".to_string())?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if host.is_empty() {
        return Err("proxy URL has empty host".to_string());
    }
    let port = match url.port() {
        Some(0) => return Err("proxy URL port cannot be 0".to_string()),
        Some(port) => port,
        None => match scheme {
            UpstreamProxyScheme::Http => 80,
            UpstreamProxyScheme::Https => 443,
            UpstreamProxyScheme::Socks5 { .. } => 1080,
        },
    };
    let username = if url.username().is_empty() {
        None
    } else {
        Some(percent_decode(url.username()).map_err(|_| "invalid proxy username encoding")?)
    };
    let password = match url.password() {
        Some(pass) => {
            Some(percent_decode(pass).map_err(|_| "invalid proxy password encoding")?)
        }
        None => None,
    };
    let http_proxy_address = if scheme == UpstreamProxyScheme::Http {
        ProxyAddress::try_from(normalized.as_str()).ok()
    } else {
        None
    };
    Ok(UpstreamProxy {
        scheme,
        host,
        port,
        username,
        password,
        http_proxy_address,
    })
}

pub(crate) fn proxy_for_connect(host: &str, port: u16) -> Option<UpstreamProxy> {
    ProxyConfig::from_env().proxy_for_connect(host, port)
}

pub(crate) fn proxy_for_socks5(host: &str, port: u16) -> Option<UpstreamProxy> {
    ProxyConfig::from_env().proxy_for_socks5(host, port)
}

#[derive(Clone, Debug)]
struct UpstreamTunnelTarget {
    proxy: UpstreamProxy,
    target_host: String,
    target_port: u16,
}

pub(crate) struct RustlsClientStream {
    stream: tokio::net::TcpStream,
    conn: rustls::ClientConnection,
    close_sent: bool,
    eof: bool,
}

impl fmt::Debug for RustlsClientStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RustlsClientStream")
            .field("peer", &self.stream.peer_addr().ok())
            .finish()
    }
}

struct SyncAdapter<'a, 'b> {
    stream: Pin<&'a mut tokio::net::TcpStream>,
    cx: &'a mut Context<'b>,
}

impl io::Read for SyncAdapter<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut read_buf = ReadBuf::new(buf);
        match self.stream.as_mut().poll_read(self.cx, &mut read_buf) {
            Poll::Ready(Ok(())) => Ok(read_buf.filled().len()),
            Poll::Ready(Err(err)) => Err(err),
            Poll::Pending => Err(io::Error::from(io::ErrorKind::WouldBlock)),
        }
    }
}

impl io::Write for SyncAdapter<'_, '_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self.stream.as_mut().poll_write(self.cx, buf) {
            Poll::Ready(Ok(n)) => Ok(n),
            Poll::Ready(Err(err)) => Err(err),
            Poll::Pending => Err(io::Error::from(io::ErrorKind::WouldBlock)),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self.stream.as_mut().poll_flush(self.cx) {
            Poll::Ready(Ok(())) => Ok(()),
            Poll::Ready(Err(err)) => Err(err),
            Poll::Pending => Err(io::Error::from(io::ErrorKind::WouldBlock)),
        }
    }
}

impl RustlsClientStream {
    async fn connect(
        stream: tokio::net::TcpStream,
        config: Arc<rustls::ClientConfig>,
        host: &str,
    ) -> Result<Self, BoxError> {
        let server_name = rustls::pki_types::ServerName::try_from(host.to_string())
            .map_err(|_| OpaqueError::from_display("invalid HTTPS proxy server name").into_boxed())?;
        let conn = rustls::ClientConnection::new(config, server_name)
            .map_err(|err| OpaqueError::from_display(format!("HTTPS proxy TLS init failed: {err}")).into_boxed())?;
        let mut tls_stream = Self {
            stream,
            conn,
            close_sent: false,
            eof: false,
        };
        poll_fn(|cx| tls_stream.poll_handshake(cx))
            .await
            .map_err(|err| OpaqueError::from_display(format!("HTTPS proxy TLS handshake failed: {err}")).into_boxed())?;
        Ok(tls_stream)
    }

    fn drain_writes(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        while self.conn.wants_write() {
            let mut adapter = SyncAdapter {
                stream: Pin::new(&mut self.stream),
                cx,
            };
            match self.conn.write_tls(&mut adapter) {
                Ok(0) => {
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::WriteZero,
                        "HTTPS proxy TLS write returned zero bytes",
                    )));
                }
                Ok(_) => {}
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Poll::Pending,
                Err(err) => return Poll::Ready(Err(err)),
            }
        }
        Poll::Ready(Ok(()))
    }

    fn poll_handshake(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        loop {
            match self.drain_writes(cx) {
                Poll::Ready(Ok(())) => {}
                Poll::Ready(Err(err)) => return Poll::Ready(Err(err)),
                Poll::Pending => return Poll::Pending,
            }
            if !self.conn.is_handshaking() {
                return Poll::Ready(Ok(()));
            }
            if !self.conn.wants_read() {
                continue;
            }
            let mut adapter = SyncAdapter {
                stream: Pin::new(&mut self.stream),
                cx,
            };
            match self.conn.read_tls(&mut adapter) {
                Ok(0) => {
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "HTTPS proxy closed during TLS handshake",
                    )));
                }
                Ok(_) => {
                    self.conn
                        .process_new_packets()
                        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Poll::Pending,
                Err(err) => return Poll::Ready(Err(err)),
            }
        }
    }
}

impl AsyncRead for RustlsClientStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        loop {
            match this.conn.reader().read(buf.initialize_unfilled()) {
                Ok(0) if this.eof => return Poll::Ready(Ok(())),
                Ok(0) => {}
                Ok(n) => {
                    buf.advance(n);
                    return Poll::Ready(Ok(()));
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {}
                Err(err) => return Poll::Ready(Err(err)),
            }
            if this.conn.wants_write()
                && let Poll::Ready(Err(err)) = this.drain_writes(cx)
            {
                return Poll::Ready(Err(err));
            }
            let mut adapter = SyncAdapter {
                stream: Pin::new(&mut this.stream),
                cx,
            };
            match this.conn.read_tls(&mut adapter) {
                Ok(0) => {
                    this.eof = true;
                    this.conn
                        .process_new_packets()
                        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
                    match this.conn.reader().read(buf.initialize_unfilled()) {
                        Ok(n) => {
                            buf.advance(n);
                            return Poll::Ready(Ok(()));
                        }
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            return Poll::Ready(Ok(()));
                        }
                        Err(err) => return Poll::Ready(Err(err)),
                    }
                }
                Ok(_) => {
                    this.conn
                        .process_new_packets()
                        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => return Poll::Pending,
                Err(err) => return Poll::Ready(Err(err)),
            }
        }
    }
}

impl AsyncWrite for RustlsClientStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let this = self.get_mut();
        let written = this.conn.writer().write(buf)?;
        match this.drain_writes(cx) {
            Poll::Ready(Ok(())) | Poll::Pending => Poll::Ready(Ok(written)),
            Poll::Ready(Err(err)) => Poll::Ready(Err(err)),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        this.conn.writer().flush()?;
        match this.drain_writes(cx) {
            Poll::Ready(Ok(())) => Pin::new(&mut this.stream).poll_flush(cx),
            Poll::Ready(Err(err)) => Poll::Ready(Err(err)),
            Poll::Pending => Poll::Pending,
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        if !this.close_sent {
            this.conn.send_close_notify();
            this.close_sent = true;
        }
        match this.drain_writes(cx) {
            Poll::Ready(Ok(())) => Pin::new(&mut this.stream).poll_shutdown(cx),
            Poll::Ready(Err(err)) => Poll::Ready(Err(err)),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[derive(Debug)]
pub(crate) enum UpstreamTunnelStream {
    Direct(rama_tcp::TcpStream),
    Tcp {
        stream: tokio::net::TcpStream,
        extensions: Extensions,
    },
    Tls {
        stream: Box<RustlsClientStream>,
        extensions: Extensions,
    },
}

impl AsyncRead for UpstreamTunnelStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Direct(stream) => Pin::new(stream).poll_read(cx, buf),
            Self::Tcp { stream, .. } => Pin::new(stream).poll_read(cx, buf),
            Self::Tls { stream, .. } => Pin::new(stream.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for UpstreamTunnelStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Direct(stream) => Pin::new(stream).poll_write(cx, buf),
            Self::Tcp { stream, .. } => Pin::new(stream).poll_write(cx, buf),
            Self::Tls { stream, .. } => Pin::new(stream.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Direct(stream) => Pin::new(stream).poll_flush(cx),
            Self::Tcp { stream, .. } => Pin::new(stream).poll_flush(cx),
            Self::Tls { stream, .. } => Pin::new(stream.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Direct(stream) => Pin::new(stream).poll_shutdown(cx),
            Self::Tcp { stream, .. } => Pin::new(stream).poll_shutdown(cx),
            Self::Tls { stream, .. } => Pin::new(stream.as_mut()).poll_shutdown(cx),
        }
    }
}

impl Socket for UpstreamTunnelStream {
    fn local_addr(&self) -> io::Result<SocketAddr> {
        match self {
            Self::Direct(stream) => stream.local_addr(),
            Self::Tcp { stream, .. } => stream.local_addr(),
            Self::Tls { stream, .. } => stream.stream.local_addr(),
        }
    }

    fn peer_addr(&self) -> io::Result<SocketAddr> {
        match self {
            Self::Direct(stream) => stream.peer_addr(),
            Self::Tcp { stream, .. } => stream.peer_addr(),
            Self::Tls { stream, .. } => stream.stream.peer_addr(),
        }
    }
}

impl ExtensionsRef for UpstreamTunnelStream {
    fn extensions(&self) -> &Extensions {
        match self {
            Self::Direct(stream) => stream.extensions(),
            Self::Tcp { extensions, .. } | Self::Tls { extensions, .. } => extensions,
        }
    }
}

impl ExtensionsMut for UpstreamTunnelStream {
    fn extensions_mut(&mut self) -> &mut Extensions {
        match self {
            Self::Direct(stream) => stream.extensions_mut(),
            Self::Tcp { extensions, .. } | Self::Tls { extensions, .. } => extensions,
        }
    }
}

fn proxy_tls_config() -> Result<Arc<rustls::ClientConfig>, BoxError> {
    ensure_rustls_crypto_provider();
    let mut roots = rustls::RootCertStore::empty();
    let native = rustls_native_certs::load_native_certs();
    let _ = roots.add_parsable_certificates(native.certs);
    if roots.is_empty() {
        return Err(OpaqueError::from_display("no usable native trust roots for HTTPS proxy").into_boxed());
    }
    let config = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|err| OpaqueError::from_display(format!("HTTPS proxy TLS setup failed: {err}")).into_boxed())?
    .with_root_certificates(roots)
    .with_no_client_auth();
    Ok(Arc::new(config))
}

pub(crate) async fn dial_through_upstream_proxy(
    proxy: &UpstreamProxy,
    target_host: &str,
    target_port: u16,
) -> Result<UpstreamTunnelStream, BoxError> {
    let tcp = tokio::net::TcpStream::connect((proxy.host.as_str(), proxy.port))
        .await
        .map_err(|err| {
            OpaqueError::from_display(format!(
                "connect upstream proxy {}: {err}",
                proxy.display_target()
            ))
            .into_boxed()
        })?;
    match proxy.scheme {
        UpstreamProxyScheme::Http => {
            let mut stream = tcp;
            http_connect_tunnel(&mut stream, proxy, target_host, target_port).await?;
            Ok(UpstreamTunnelStream::Tcp {
                stream,
                extensions: Extensions::new(),
            })
        }
        UpstreamProxyScheme::Https => {
            let tls_cfg = proxy_tls_config()?;
            let mut tls = RustlsClientStream::connect(tcp, tls_cfg, &proxy.host).await?;
            http_connect_tunnel(&mut tls, proxy, target_host, target_port).await?;
            Ok(UpstreamTunnelStream::Tls {
                stream: Box::new(tls),
                extensions: Extensions::new(),
            })
        }
        UpstreamProxyScheme::Socks5 { remote_dns } => {
            let mut stream = tcp;
            socks5_connect(&mut stream, proxy, target_host, target_port, remote_dns).await?;
            Ok(UpstreamTunnelStream::Tcp {
                stream,
                extensions: Extensions::new(),
            })
        }
    }
}

async fn http_connect_tunnel<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    proxy: &UpstreamProxy,
    target_host: &str,
    target_port: u16,
) -> Result<(), BoxError> {
    let authority = if target_host.contains(':') {
        format!("[{target_host}]:{target_port}")
    } else {
        format!("{target_host}:{target_port}")
    };
    let mut req = format!("CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n");
    if let (Some(user), Some(pass)) = (&proxy.username, &proxy.password) {
        let encoded = BASE64_STANDARD.encode(format!("{user}:{pass}"));
        req.push_str(&format!("Proxy-Authorization: Basic {encoded}\r\n"));
    }
    req.push_str("\r\n");
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|err| OpaqueError::from_display(format!("proxy CONNECT write failed: {err}")).into_boxed())?;
    stream
        .flush()
        .await
        .map_err(|err| OpaqueError::from_display(format!("proxy CONNECT flush failed: {err}")).into_boxed())?;

    let mut buf = Vec::new();
    let mut byte = [0_u8; 1];
    loop {
        let count = stream.read(&mut byte).await.map_err(|err| {
            OpaqueError::from_display(format!("proxy CONNECT read failed: {err}")).into_boxed()
        })?;
        if count == 0 {
            return Err(
                OpaqueError::from_display("upstream proxy closed before CONNECT response")
                    .into_boxed(),
            );
        }
        buf.push(byte[0]);
        if buf.ends_with(b"\r\n\r\n") {
            break;
        }
        if buf.len() > MAX_CONNECT_HEADER_BYTES {
            return Err(
                OpaqueError::from_display("upstream proxy CONNECT response exceeded limit")
                    .into_boxed(),
            );
        }
    }
    let head = std::str::from_utf8(&buf)
        .map_err(|_| OpaqueError::from_display("upstream proxy CONNECT response is not UTF-8").into_boxed())?;
    let status_line = head
        .split("\r\n")
        .next()
        .ok_or_else(|| OpaqueError::from_display("empty proxy CONNECT response").into_boxed())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| OpaqueError::from_display("malformed proxy CONNECT status").into_boxed())?;
    if !(200..300).contains(&status) {
        return Err(OpaqueError::from_display(format!(
            "upstream proxy refused CONNECT tunnel with HTTP {status}"
        ))
        .into_boxed());
    }
    Ok(())
}

async fn socks5_connect(
    stream: &mut tokio::net::TcpStream,
    proxy: &UpstreamProxy,
    target_host: &str,
    target_port: u16,
    remote_dns: bool,
) -> Result<(), BoxError> {
    let has_auth = proxy.username.is_some() && proxy.password.is_some();
    let greeting: &[u8] = if has_auth {
        &[0x05, 0x02, 0x00, 0x02]
    } else {
        &[0x05, 0x01, 0x00]
    };
    stream
        .write_all(greeting)
        .await
        .map_err(|err| OpaqueError::from_display(format!("SOCKS5 greeting failed: {err}")).into_boxed())?;
    let mut reply = [0_u8; 2];
    stream
        .read_exact(&mut reply)
        .await
        .map_err(|err| OpaqueError::from_display(format!("SOCKS5 method reply failed: {err}")).into_boxed())?;
    if reply[0] != 0x05 {
        return Err(OpaqueError::from_display("invalid SOCKS5 server version").into_boxed());
    }
    match reply[1] {
        0x00 => {}
        0x02 => {
            let (Some(user), Some(pass)) = (&proxy.username, &proxy.password) else {
                return Err(
                    OpaqueError::from_display("upstream SOCKS5 proxy requires credentials")
                        .into_boxed(),
                );
            };
            let ub = user.as_bytes();
            let pb = pass.as_bytes();
            if ub.len() > 255 || pb.len() > 255 {
                return Err(
                    OpaqueError::from_display("upstream SOCKS5 credentials exceed 255 bytes")
                        .into_boxed(),
                );
            }
            let mut auth = Vec::with_capacity(3 + ub.len() + pb.len());
            auth.push(0x01);
            auth.push(ub.len() as u8);
            auth.extend_from_slice(ub);
            auth.push(pb.len() as u8);
            auth.extend_from_slice(pb);
            stream
                .write_all(&auth)
                .await
                .map_err(|err| OpaqueError::from_display(format!("SOCKS5 auth write failed: {err}")).into_boxed())?;
            let mut auth_reply = [0_u8; 2];
            stream
                .read_exact(&mut auth_reply)
                .await
                .map_err(|err| OpaqueError::from_display(format!("SOCKS5 auth reply failed: {err}")).into_boxed())?;
            if auth_reply[0] != 0x01 || auth_reply[1] != 0x00 {
                return Err(
                    OpaqueError::from_display("upstream SOCKS5 proxy rejected credentials")
                        .into_boxed(),
                );
            }
        }
        _ => {
            return Err(OpaqueError::from_display(
                "upstream SOCKS5 proxy refused offered authentication methods",
            )
            .into_boxed());
        }
    }

    let mut req = Vec::with_capacity(32);
    req.extend_from_slice(&[0x05, 0x01, 0x00]);
    if let Ok(ip) = target_host.parse::<IpAddr>() {
        append_socks_ip(&mut req, ip);
    } else if remote_dns {
        let hb = target_host.as_bytes();
        if hb.is_empty() || hb.len() > 255 {
            return Err(OpaqueError::from_display("invalid SOCKS5 target host").into_boxed());
        }
        req.push(0x03);
        req.push(hb.len() as u8);
        req.extend_from_slice(hb);
    } else {
        let resolved = tokio::net::lookup_host((target_host, target_port))
            .await
            .map_err(|err| OpaqueError::from_display(format!("SOCKS5 DNS lookup failed: {err}")).into_boxed())?
            .next()
            .ok_or_else(|| OpaqueError::from_display("SOCKS5 DNS lookup returned no addresses").into_boxed())?;
        append_socks_ip(&mut req, resolved.ip());
    }
    req.extend_from_slice(&target_port.to_be_bytes());
    stream
        .write_all(&req)
        .await
        .map_err(|err| OpaqueError::from_display(format!("SOCKS5 CONNECT write failed: {err}")).into_boxed())?;
    let mut head = [0_u8; 4];
    stream
        .read_exact(&mut head)
        .await
        .map_err(|err| OpaqueError::from_display(format!("SOCKS5 CONNECT reply failed: {err}")).into_boxed())?;
    if head[0] != 0x05 || head[1] != 0x00 {
        return Err(OpaqueError::from_display(format!(
            "upstream SOCKS5 CONNECT failed with code {}",
            head[1]
        ))
        .into_boxed());
    }
    match head[3] {
        0x01 => {
            let mut rest = [0_u8; 6];
            stream.read_exact(&mut rest).await.map_err(BoxError::from)?;
        }
        0x04 => {
            let mut rest = [0_u8; 18];
            stream.read_exact(&mut rest).await.map_err(BoxError::from)?;
        }
        0x03 => {
            let mut len = [0_u8; 1];
            stream.read_exact(&mut len).await.map_err(BoxError::from)?;
            let mut rest = vec![0_u8; usize::from(len[0]) + 2];
            stream.read_exact(&mut rest).await.map_err(BoxError::from)?;
        }
        _ => {
            return Err(
                OpaqueError::from_display("upstream SOCKS5 returned invalid address type")
                    .into_boxed(),
            );
        }
    }
    Ok(())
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

#[derive(Clone)]
struct UpstreamTransportService {
    inner: TargetCheckedTcpConnector,
}

impl<Input> Service<Input> for UpstreamTransportService
where
    Input: TryRefIntoTransportContext + Send + ExtensionsMut + 'static,
    Input::Error: Into<BoxError> + Send + Sync + 'static,
{
    type Output = EstablishedClientConnection<UpstreamTunnelStream, Input>;
    type Error = BoxError;

    async fn serve(&self, input: Input) -> Result<Self::Output, Self::Error> {
        if let Some(tunnel) = input.extensions().get::<UpstreamTunnelTarget>().cloned() {
            let conn = dial_through_upstream_proxy(
                &tunnel.proxy,
                &tunnel.target_host,
                tunnel.target_port,
            )
            .await?;
            return Ok(EstablishedClientConnection { input, conn });
        }
        let EstablishedClientConnection { input, conn } = self.inner.serve(input).await?;
        Ok(EstablishedClientConnection {
            input,
            conn: UpstreamTunnelStream::Direct(conn),
        })
    }
}

#[derive(Clone)]
pub(crate) struct UpstreamClient {
    connector: BoxService<
        Request<Body>,
        EstablishedClientConnection<HttpClientService<Body>, Request<Body>>,
        BoxError,
    >,
    proxy_config: ProxyConfig,
}

impl UpstreamClient {
    pub(crate) fn direct(state: Arc<NetworkProxyState>) -> Self {
        Self::new(
            ProxyConfig::default(),
            TargetCheckedTcpConnector::new(state),
        )
    }

    pub(crate) fn from_env_proxy(state: Arc<NetworkProxyState>) -> Self {
        Self::new(
            ProxyConfig::from_env(),
            TargetCheckedTcpConnector::new(state),
        )
    }

    pub(crate) fn direct_with_allow_local_binding(allow_local_binding: bool) -> Self {
        Self::new(
            ProxyConfig::default(),
            TargetCheckedTcpConnector::from_allow_local_binding(allow_local_binding),
        )
    }

    pub(crate) fn from_env_proxy_with_allow_local_binding(allow_local_binding: bool) -> Self {
        Self::new(
            ProxyConfig::from_env(),
            TargetCheckedTcpConnector::from_allow_local_binding(allow_local_binding),
        )
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn unix_socket(path: &str) -> Self {
        let connector = build_unix_connector(path);
        Self {
            connector,
            proxy_config: ProxyConfig::default(),
        }
    }

    fn new(proxy_config: ProxyConfig, transport: TargetCheckedTcpConnector) -> Self {
        let connector = build_http_connector(transport);
        Self {
            connector,
            proxy_config,
        }
    }
}

impl Service<Request<Body>> for UpstreamClient {
    type Output = Response;
    type Error = OpaqueError;

    async fn serve(&self, mut req: Request<Body>) -> Result<Self::Output, Self::Error> {
        let request_context = RequestContext::try_from(&req).ok();
        let (target_host, target_port, authority, is_secure) = match request_context.as_ref() {
            Some(ctx) => {
                let hwp = ctx.host_with_port();
                let host = hwp
                    .host
                    .to_string()
                    .trim_start_matches('[')
                    .trim_end_matches(']')
                    .to_string();
                let port = hwp.port;
                (host, port, hwp.to_string(), ctx.protocol.is_secure())
            }
            None => (String::new(), 80, "<unknown>".to_string(), false),
        };
        let is_websocket = req
            .headers()
            .get(header::UPGRADE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.eq_ignore_ascii_case("websocket"));
        let proxy = self
            .proxy_config
            .proxy_for_http(is_secure, is_websocket, &target_host, target_port);
        match proxy.as_ref() {
            Some(proxy) => info!(
                "HTTP upstream route selected (target={authority}, route=upstream_proxy, proxy={})",
                proxy.display_target()
            ),
            None => info!("HTTP upstream route selected (target={authority}, route=direct)"),
        }
        if let Some(proxy) = proxy {
            if proxy.scheme == UpstreamProxyScheme::Http
                && let Some(addr) = proxy.http_proxy_address.clone()
            {
                req.extensions_mut().insert(addr);
            } else {
                req.extensions_mut().insert(UpstreamTunnelTarget {
                    proxy,
                    target_host,
                    target_port,
                });
            }
        }

        let uri = req.uri().clone();
        let connect_started_at = Instant::now();
        let EstablishedClientConnection {
            input: mut req,
            conn: http_connection,
        } = match self.connector.serve(req).await {
            Ok(connection) => {
                info!(
                    "HTTP upstream connection established (target={authority}, elapsed_ms={})",
                    connect_started_at.elapsed().as_millis()
                );
                connection
            }
            Err(err) => {
                warn!(
                    "HTTP upstream connection failed (target={authority}, elapsed_ms={})",
                    connect_started_at.elapsed().as_millis()
                );
                return Err(OpaqueError::from_boxed(err));
            }
        };

        req.extensions_mut()
            .extend(http_connection.extensions().clone());

        let request_started_at = Instant::now();
        match http_connection.serve(req).await {
            Ok(resp) => {
                info!(
                    "HTTP upstream response headers received (target={authority}, elapsed_ms={})",
                    request_started_at.elapsed().as_millis()
                );
                Ok(resp)
            }
            Err(err) => {
                warn!(
                    "HTTP upstream response headers failed (target={authority}, elapsed_ms={})",
                    request_started_at.elapsed().as_millis()
                );
                Err(OpaqueError::from_boxed(err)
                    .context(format!("http request failure for uri: {uri}")))
            }
        }
    }
}

fn build_http_connector(
    transport: TargetCheckedTcpConnector,
) -> BoxService<
    Request<Body>,
    EstablishedClientConnection<HttpClientService<Body>, Request<Body>>,
    BoxError,
> {
    ensure_rustls_crypto_provider();
    let transport = UpstreamTransportService { inner: transport };
    let proxy = HttpProxyConnectorLayer::optional().into_layer(transport);
    let tls_config = TlsConnectorDataBuilder::new()
        .with_alpn_protocols_http_auto()
        .build();
    let tls = TlsConnectorLayer::auto()
        .with_connector_data(tls_config)
        .into_layer(proxy);
    let tls = RequestVersionAdapter::new(tls);
    let connector = HttpConnector::new(tls);
    connector.boxed()
}

#[cfg(target_os = "macos")]
fn build_unix_connector(
    path: &str,
) -> BoxService<
    Request<Body>,
    EstablishedClientConnection<HttpClientService<Body>, Request<Body>>,
    BoxError,
> {
    let transport = UnixConnector::fixed(path);
    let connector = HttpConnector::new(transport);
    connector.boxed()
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

fn matches_no_proxy(no_proxy: &str, host: &str, port: u16) -> bool {
    let host_lower = host.trim_end_matches('.').to_ascii_lowercase();
    let host_ip = host_lower.parse::<IpAddr>().ok();
    for raw_entry in no_proxy.split(',') {
        let entry = raw_entry.trim();
        if entry.is_empty() {
            continue;
        }
        if entry == "*" {
            return true;
        }
        if let Some((cidr_ip, prefix)) = parse_cidr(entry) {
            if let Some(ip) = host_ip
                && ip_in_cidr(ip, cidr_ip, prefix)
            {
                return true;
            }
            continue;
        }
        let (pattern_host, pattern_port) = split_no_proxy_entry(entry);
        if let Some(expected_port) = pattern_port
            && expected_port != port
        {
            continue;
        }
        let pattern_lower = pattern_host.trim_end_matches('.').to_ascii_lowercase();
        if let Some(suffix) = pattern_lower.strip_prefix('.') {
            if host_lower == suffix || host_lower.ends_with(&format!(".{suffix}")) {
                return true;
            }
        } else if host_lower == pattern_lower
            || (host_ip.is_none() && host_lower.ends_with(&format!(".{pattern_lower}")))
        {
            return true;
        }
    }
    false
}

fn split_no_proxy_entry(entry: &str) -> (&str, Option<u16>) {
    if let Some(rest) = entry.strip_prefix('[')
        && let Some((host, tail)) = rest.split_once(']')
    {
        let port = tail.strip_prefix(':').and_then(|p| p.parse::<u16>().ok());
        return (host, port);
    }
    if entry.matches(':').count() == 1
        && let Some((host, port_str)) = entry.rsplit_once(':')
        && let Ok(port) = port_str.parse::<u16>()
    {
        return (host, Some(port));
    }
    (entry, None)
}

fn parse_cidr(entry: &str) -> Option<(IpAddr, u8)> {
    let (ip_str, prefix_str) = entry.split_once('/')?;
    let ip = ip_str.parse::<IpAddr>().ok()?;
    let prefix = prefix_str.parse::<u8>().ok()?;
    let max_bits = match ip {
        IpAddr::V4(_) => 32,
        IpAddr::V6(_) => 128,
    };
    (prefix <= max_bits).then_some((ip, prefix))
}

fn ip_in_cidr(ip: IpAddr, net: IpAddr, prefix: u8) -> bool {
    match (ip, net) {
        (IpAddr::V4(ip), IpAddr::V4(net)) => {
            if prefix == 0 {
                return true;
            }
            let mask = u32::MAX << (32 - prefix);
            (u32::from(ip) & mask) == (u32::from(net) & mask)
        }
        (IpAddr::V6(ip), IpAddr::V6(net)) => {
            if prefix == 0 {
                return true;
            }
            let mask = u128::MAX << (128 - prefix);
            (u128::from(ip) & mask) == (u128::from(net) & mask)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn proxy_config_supports_https_ws_wss_all_socks5_and_no_proxy() {
        let env = BTreeMap::from([
            ("HTTPS_PROXY", "https://user:pass@https-proxy.example:8443"),
            ("WS_PROXY", "http://ws-proxy.example:8080"),
            ("WSS_PROXY", "socks5h://127.0.0.1:1080"),
            ("ALL_PROXY", "socks5://127.0.0.1:1081"),
            ("NO_PROXY", "localhost,127.0.0.1,.corp.local,10.0.0.0/8"),
        ]);
        let cfg = ProxyConfig::from_lookup(|k| env.get(k).map(|v| (*v).to_string()));

        let https = cfg.proxy_for_http(true, false, "api.openai.com", 443).unwrap();
        assert_eq!(https.scheme, UpstreamProxyScheme::Https);
        assert_eq!(https.host, "https-proxy.example");
        assert_eq!(https.port, 8443);

        let ws = cfg.proxy_for_http(false, true, "api.example.com", 80).unwrap();
        assert_eq!(ws.scheme, UpstreamProxyScheme::Http);
        assert_eq!(ws.host, "ws-proxy.example");

        let wss = cfg.proxy_for_http(true, true, "api.openai.com", 443).unwrap();
        assert_eq!(wss.scheme, UpstreamProxyScheme::Socks5 { remote_dns: true });
        assert_eq!(wss.port, 1080);

        let socks = cfg.proxy_for_socks5("api.openai.com", 443).unwrap();
        assert_eq!(socks.scheme, UpstreamProxyScheme::Socks5 { remote_dns: false });
        assert_eq!(socks.port, 1081);

        assert!(cfg.proxy_for_http(true, false, "svc.corp.local", 443).is_none());
        assert!(cfg.proxy_for_socks5("10.1.2.3", 443).is_none());
    }
}
