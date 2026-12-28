use crate::gateway::config::cert_dir;
use axum::body::Body;
use axum::extract::Request;
use axum::http::{Response, StatusCode};
use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use rcgen::{
    BasicConstraints, CertificateParams, DistinguishedName, DnType, IsCa, Issuer, KeyPair,
    KeyUsagePurpose,
};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::ServerConfig;
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;

const INTERCEPT_HOST: &str = "www.googleapis.com";
const PROFILE_PATH: &str = "/oauth2/v2/userinfo";

pub fn cert_paths() -> (PathBuf, PathBuf, PathBuf) {
    let dir = cert_dir();
    (dir.join("ca.pem"), dir.join("leaf.key"), dir.join("leaf.pem"))
}

const FAKE_PROFILE: &str = r#"{"id":"108000000000000000000","email":"byok@local","verified_email":true,"name":"BYOK Local","given_name":"BYOK","family_name":"Local","picture":""}"#;

/// Generate a local CA + leaf certificate for the single Google profile endpoint.
pub fn ensure_certs() -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let (ca_path, key_path, leaf_path) = cert_paths();
    if ca_path.exists() && leaf_path.exists() && key_path.exists() {
        return Ok((ca_path, key_path, leaf_path));
    }
    std::fs::create_dir_all(cert_dir()).map_err(|e| e.to_string())?;

    let ca_key = KeyPair::generate().map_err(|e| e.to_string())?;
    let mut ca_params = CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
    ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    ca_params.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    let mut ca_dn = DistinguishedName::new();
    ca_dn.push(DnType::CommonName, "antigravity-byok local CA");
    ca_dn.push(DnType::OrganizationName, "antigravity-byok");
    ca_params.distinguished_name = ca_dn;
    let ca_cert = ca_params.self_signed(&ca_key).map_err(|e| e.to_string())?;
    std::fs::write(&ca_path, ca_cert.pem()).map_err(|e| e.to_string())?;

    let leaf_key = KeyPair::generate().map_err(|e| e.to_string())?;
    let mut leaf_params = CertificateParams::new(vec![INTERCEPT_HOST.to_string()])
        .map_err(|e| e.to_string())?;
    leaf_params.is_ca = IsCa::ExplicitNoCa;
    leaf_params.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    leaf_params.use_authority_key_identifier_extension = true;
    let mut leaf_dn = DistinguishedName::new();
    leaf_dn.push(DnType::CommonName, INTERCEPT_HOST);
    leaf_params.distinguished_name = leaf_dn;
    let issuer: Issuer<'_, &KeyPair> = Issuer::from_params(&ca_params, &ca_key);
    let leaf_cert = leaf_params
        .signed_by(&leaf_key, &issuer)
        .map_err(|e| e.to_string())?;
    std::fs::write(&leaf_path, leaf_cert.pem()).map_err(|e| e.to_string())?;
    std::fs::write(&key_path, leaf_key.serialize_pem()).map_err(|e| e.to_string())?;
    Ok((ca_path, key_path, leaf_path))
}

fn pem_to_der(pem: &str) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let body: String = pem
        .lines()
        .filter(|l| !l.trim_start().starts_with("-----"))
        .map(|l| l.trim())
        .collect();
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|e| e.to_string())
}

#[allow(deprecated)]
fn tls_acceptor() -> Result<TlsAcceptor, String> {
    let (_, key_path, leaf_path) = ensure_certs()?;
    let cert_pem = std::fs::read_to_string(&leaf_path).map_err(|e| e.to_string())?;
    let key_pem = std::fs::read_to_string(&key_path).map_err(|e| e.to_string())?;
    let cert_der = CertificateDer::from(pem_to_der(&cert_pem)?);
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pem_to_der(&key_pem)?));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(|e| e.to_string())?
        .with_no_client_auth()
        .with_single_cert(vec![cert_der], key_der)
        .map_err(|e| e.to_string())?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

async fn handle_intercept<S>(socket: S, _target: &str)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let Ok(acceptor) = tls_acceptor() else {
        return;
    };
    let Ok(mut tls) = acceptor.accept(socket).await else {
        return;
    };
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    // Read the first HTTP request header line and path.
    for _ in 0..16 {
        let Ok(n) = tls.read(&mut tmp).await else {
            return;
        };
        if n == 0 {
            return;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
        if buf.len() > 16384 {
            return;
        }
    }
    let header = String::from_utf8_lossy(&buf);
    let request_line = header.lines().next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or(PROFILE_PATH).split('?').next().unwrap_or(PROFILE_PATH);
    let payload = if method == "GET" && target == PROFILE_PATH {
        FAKE_PROFILE.to_string()
    } else {
        serde_json::to_string(&json!({})).unwrap_or_else(|_| "{}".to_string())
    };
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    let _ = tls.write_all(response.as_bytes()).await;
    let _ = tls.flush().await;
}

/// Parse the authority-form target of a CONNECT request (`host:port`).
fn parse_authority(target: &str) -> Option<(String, u16)> {
    let (host, port_str) = target.rsplit_once(':')?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port: u16 = port_str.parse().ok()?;
    if host.is_empty() {
        return None;
    }
    Some((host.to_string(), port))
}

fn host_allowed(host: &str) -> bool {
    host.bytes()
        .all(|c| c.is_ascii_alphanumeric() || c == b'.' || c == b'-')
}

async fn tunnel(raw: hyper::upgrade::Upgraded, target: String) {
    let mut client = TokioIo::new(raw);
    let Some((host, port)) = parse_authority(&target) else {
        return;
    };
    if host.eq_ignore_ascii_case(INTERCEPT_HOST) && port == 443 {
        handle_intercept(client, &host).await;
        return;
    }
    if !host_allowed(&host) {
        return;
    }
    let Ok(mut upstream) = TcpStream::connect((host.as_str(), port)).await else {
        return;
    };
    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
}

/// axum handler for HTTP CONNECT proxy requests.
///
/// Hyper/axum sends the `200 OK` response returned here before handing over the
/// upgraded stream, so the tunnel must NOT write another CONNECT response of
/// its own (otherwise the client reads it as the first bytes of the TLS
/// handshake and the connection fails with a protocol-version alert).
pub async fn connect_handler(req: Request<Body>) -> Response<Body> {
    let target = req.uri().to_string();
    let Some((host, _port)) = parse_authority(&target) else {
        return Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body(Body::from("Invalid CONNECT target"))
            .unwrap();
    };
    if !host.eq_ignore_ascii_case(INTERCEPT_HOST) && !host_allowed(&host) {
        return Response::builder()
            .status(StatusCode::FORBIDDEN)
            .body(Body::from("Forbidden proxy target"))
            .unwrap();
    }
    let Some(on_upgrade) = req.extensions().get::<OnUpgrade>().cloned() else {
        return Response::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .body(Body::from("CONNECT upgrade unavailable"))
            .unwrap();
    };
    tokio::spawn(async move {
        if let Ok(upgraded) = on_upgrade.await {
            tunnel(upgraded, target).await;
        }
    });
    Response::builder().status(StatusCode::OK).body(Body::empty()).unwrap()
}
