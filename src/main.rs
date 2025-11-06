use anyhow::Result;
use rmcp::{ServiceExt, transport::stdio};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

mod bear_service;
use bear_service::BearService;

#[tokio::main]
async fn main() -> Result<()> {
  // Initialize tracing to stderr with EnvFilter defaulting to info
  tracing_subscriber::registry()
    .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
    .with(
      tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false) // Disable ANSI color codes
        .compact(),
    )
    .init();

  tracing::info!("Starting Bear MCP server");

  // Create and serve the Bear service over stdio
  let service = BearService::new().serve(stdio()).await?;

  tracing::info!("Bear MCP server ready");

  // Wait for shutdown
  service.waiting().await?;

  tracing::info!("Bear MCP server shutting down");
  Ok(())
}
