use daisy_server::app::{serve, Config};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "daisy_server=info,tower_http=info".into()),
        )
        .init();
    let config = Config::from_env()?;
    serve(config).await
}
