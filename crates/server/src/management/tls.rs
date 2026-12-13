use std::io::{ErrorKind, Read};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::sync::Arc;

use rustls::{ServerConfig, ServerConnection, StreamOwned};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use super::keystore::{self, KeystoreError};
use crate::log;
use crate::remote::generic::current_thread;

const PASSWORD_VARIABLE: &str = "MINECRAFT_MANAGEMENT_TLS_KEYSTORE_PASSWORD";
const FAILED: &str = "java.lang.IllegalStateException: Failed to configure TLS for the server management protocol";
const INSTRUCTIONS: [&str; 6] = [
    "To use TLS for the management server, please follow these steps:",
    "1. Set the server property 'management-server-tls-enabled' to 'true' to enable TLS",
    "2. Create a keystore file of type PKCS12 containing your server certificate and private key",
    "3. Set the server property 'management-server-tls-keystore' to the path of your keystore file",
    "4. Set the keystore password via the environment variable 'MINECRAFT_MANAGEMENT_TLS_KEYSTORE_PASSWORD', or system property 'management.tls.keystore.password', or server property 'management-server-tls-keystore-password'",
    "5. Restart the server to apply the changes.",
];

pub fn server_config(keystore: &str, password: &str, caller: &str) -> Result<Arc<ServerConfig>, String> {
    load(keystore, password).map_err(|causes| {
        for line in INSTRUCTIONS {
            log::info_from(caller, line);
        }
        let mut lines = vec![FAILED.to_owned()];
        lines.extend(causes.into_iter().map(|cause| format!("Caused by: {cause}")));
        lines.join("\n")
    })
}

fn load(keystore: &str, configured_password: &str) -> Result<Arc<ServerConfig>, Vec<String>> {
    if keystore.is_empty() {
        return Err(vec!["java.lang.IllegalArgumentException: TLS is enabled but keystore is not configured".to_owned()]);
    }
    let path = Path::new(keystore);
    if !path.is_file() {
        return Err(vec![format!("java.lang.IllegalArgumentException: Supplied keystore is not a file or does not exist: '{keystore}'")]);
    }
    let password = std::env::var(PASSWORD_VARIABLE).unwrap_or_else(|_| configured_password.to_owned());
    let bytes = std::fs::read(path).map_err(|error| vec![format!("java.io.IOException: {error}")])?;
    let entry = keystore::read(&bytes, &password).map_err(|error| match error {
        KeystoreError::WrongPassword(cause) => vec!["java.io.IOException: keystore password was incorrect".to_owned(), cause],
        KeystoreError::Invalid(message) => vec![format!("java.io.IOException: {message}")],
    })?;
    let certificates = entry.certificates.into_iter().map(CertificateDer::from).collect();
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(entry.key));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .and_then(|builder| builder.with_no_client_auth().with_single_cert(certificates, key))
        .map_err(|error| vec![format!("java.security.KeyStoreException: {error}")])?;
    Ok(Arc::new(config))
}

const RECORD_HEADER: usize = 5;
const NOT_TLS: &str = "io.netty.handler.ssl.NotSslRecordException: not an SSL/TLS record: ";
const TAIL_WARNING: &str = "An exceptionCaught() event was fired, and it reached at the tail of the pipeline. It usually means the last handler in the pipeline did not handle the exception.";
const NOT_TLS_FRAMES: &str = "\t... 16 more";

pub fn accept(config: Arc<ServerConfig>, mut stream: TcpStream, waiting: &dyn Fn() -> bool) -> Option<StreamOwned<ServerConnection, TcpStream>> {
    let mut first = Vec::new();
    let mut chunk = [0u8; 4096];
    while first.len() < RECORD_HEADER {
        if !waiting() {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(read) => first.extend_from_slice(&chunk[..read]),
            Err(error) if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return None,
        }
    }
    if !encrypted(&first) {
        let hex: String = first.iter().map(|byte| format!("{byte:02x}")).collect();
        let cause = format!("{NOT_TLS}{hex}");
        log::warn_from(&current_thread(), &format!("{TAIL_WARNING}\nio.netty.handler.codec.DecoderException: {cause}\nCaused by: {cause}\n{NOT_TLS_FRAMES}"));
        let _ = stream.shutdown(Shutdown::Both);
        return None;
    }
    let mut connection = ServerConnection::new(config).ok()?;
    let mut fed: &[u8] = &first;
    while !fed.is_empty() {
        connection.read_tls(&mut fed).ok()?;
        connection.process_new_packets().ok()?;
    }
    Some(StreamOwned::new(connection, stream))
}

fn encrypted(header: &[u8]) -> bool {
    let tls_type = (20..=24).contains(&header[0]);
    let version = u16::from_be_bytes([header[1], header[2]]);
    let length = usize::from(u16::from_be_bytes([header[3], header[4]])) + RECORD_HEADER;
    if tls_type && (header[1] == 3 || version == 0xfeff || version == 0x0101) && length > RECORD_HEADER {
        return true;
    }
    let header_length = if header[0] & 0x80 != 0 { 2 } else { 3 };
    header.get(header_length + 1).is_some_and(|major| *major == 2 || *major == 3)
}
