use std::process::ExitCode;
use std::time::Duration;

use laravel_readiness_probe_client::{Readiness, ReadinessClient};

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let endpoint = match std::env::var("READINESS_URL") {
        Ok(endpoint) => endpoint,
        Err(_) => {
            eprintln!("Set READINESS_URL to your deployment's configured readiness endpoint.");
            return ExitCode::FAILURE;
        }
    };
    let client = match ReadinessClient::new(&endpoint, Duration::from_secs(2)) {
        Ok(client) => client,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };

    let app = laravel::Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .create();
    match app.scope(|| client.check()).await {
        Ok(Readiness::Ready) => ExitCode::SUCCESS,
        Ok(Readiness::Unavailable) => {
            eprintln!("not ready");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
