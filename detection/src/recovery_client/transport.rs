use std::path::Path;
use std::time::Duration;

use tonic::transport::{Certificate, Channel, ClientTlsConfig, Identity};

use crate::config::{RecoveryTls, RestoreConfig};
use crate::error::{AppError, Result};

pub(super) fn channel(cfg: &RestoreConfig, timeout: Duration) -> Result<Channel> {
    let endpoint = Channel::from_shared(cfg.endpoint.clone())
        .map_err(|_| AppError::Config("invalid recovery endpoint".into()))?
        .connect_timeout(timeout);

    let endpoint = match (endpoint.uri().scheme_str(), &cfg.tls) {
        (Some("https"), Some(tls)) => endpoint
            .tls_config(tls_config(tls)?)
            .map_err(|_| AppError::Config("invalid recovery TLS configuration".into()))?,
        (Some("https"), None) => {
            return Err(AppError::Config(
                "HTTPS recovery requires a trusted CA".into(),
            ));
        }
        (Some("http"), None) => endpoint,
        _ => {
            return Err(AppError::Config(
                "invalid recovery scheme or TLS configuration".into(),
            ));
        }
    };
    Ok(endpoint.connect_lazy())
}

fn tls_config(tls: &RecoveryTls) -> Result<ClientTlsConfig> {
    let ca = read_pem(&tls.ca_file, "CA certificate")?;
    let mut config = ClientTlsConfig::new().ca_certificate(Certificate::from_pem(ca));
    if let Some(identity) = &tls.client_identity {
        let cert = read_pem(&identity.cert_file, "client certificate")?;
        let key = read_pem(&identity.key_file, "client private key")?;
        config = config.identity(Identity::from_pem(cert, key));
    }
    Ok(config)
}

fn read_pem(path: &Path, name: &str) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|_| AppError::Config(format!("could not read recovery {name}")))
}
