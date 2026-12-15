//! Opt-in diagnostic. HEAD only, no credentials, redirects or model generation.
use std::time::{Duration, Instant};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), reqwest::Error> {
    let args: Vec<_> = std::env::args().collect();
    let native = args.iter().any(|s| s == "native");
    let proxy = args.iter().any(|s| s == "proxy");
    let pooled = args.iter().any(|s| s == "pool");
    let builder = reqwest::Client::builder()
        .no_proxy()
        .http1_only()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10));
    let builder = if native {
        builder.use_native_tls()
    } else {
        builder.use_rustls_tls()
    };
    let builder = if proxy {
        builder.proxy(reqwest::Proxy::all("http://127.0.0.1:7897")?)
    } else {
        builder
    };
    let client = builder.build()?;
    for _ in 0..if pooled { 3 } else { 1 } {
        let start = Instant::now();
        let result = client
            .head("https://chatgpt.com/backend-api/codex/responses")
            .send()
            .await;
        let outcome = match result {
            Ok(response) => response.status().as_u16().to_string(),
            Err(error) if error.is_timeout() => "timeout".into(),
            Err(error) if error.is_connect() => "connect_error".into(),
            Err(_) => "send_error".into(),
        };
        println!("{outcome} {}", start.elapsed().as_millis());
    }
    Ok(())
}
