use astrion_relay::{Registry, router_with_android};
use std::{
    env, io,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!(
            "astrion-relay bootstrap DATA_DIR\nastrion-relay serve DATA_DIR HTTPS_ORIGIN [LOOPBACK_PORT]"
        );
        return Ok(());
    }
    match args.as_slice() {
        [command, dir] if command == "bootstrap" => {
            let code = Registry::open(&PathBuf::from(dir))?.bootstrap()?;
            println!("{code}");
        }
        [command, dir, origin, ..] if command == "serve" && args.len() <= 4 => {
            let port = args.get(3).map(|s| s.parse()).transpose()?.unwrap_or(8142);
            let signing_cert = match env::var("ASTRION_REMOTE_ANDROID_CERT_SHA256") {
                Ok(value) => Some(value),
                Err(env::VarError::NotPresent) => None,
                Err(error) => return Err(error.into()),
            };
            let service = router_with_android(
                Registry::open(&PathBuf::from(dir))?,
                origin,
                signing_cert.as_deref(),
            )?;
            let listener = tokio::net::TcpListener::bind(SocketAddr::new(
                IpAddr::V4(Ipv4Addr::LOCALHOST),
                port,
            ))
            .await?;
            axum::serve(listener, service)
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
        }
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Run astrion-relay --help for usage",
            )
            .into());
        }
    }
    Ok(())
}
