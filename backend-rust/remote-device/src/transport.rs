use reqwest::{Certificate, Client, ClientBuilder, redirect::Policy};
use std::{env, fs, io, time::Duration};

/// Operator-provided private roots extend normal certificate and hostname verification.
/// The caller supplies Astrion's proxy-aware builder on each platform.
pub fn client(mut builder: ClientBuilder) -> io::Result<Client> {
    if let Some(path) = env::var_os("ASTRION_REMOTE_CA_FILE").filter(|v| !v.is_empty()) {
        let pem = fs::read(path)?;
        let roots = Certificate::from_pem_bundle(&pem).map_err(io::Error::other)?;
        if roots.is_empty() {
            return Err(io::Error::other("Remote CA file contains no certificates"));
        }
        for root in roots {
            builder = builder.add_root_certificate(root);
        }
    }
    builder
        .https_only(true)
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(io::Error::other)
}
