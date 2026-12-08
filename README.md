# Laravel Readiness Probe Client

Check a single deployment-configured readiness endpoint using Laravel Rust 0.2's HTTP client. The client accepts the plain-text protocol used by [Laravel Health Check](https://github.com/byteminus/laravel-health-check), with a bounded response body and a deadline covering the request and body.

| HTTP status | Response body | Result |
| --- | --- | --- |
| 200 | `ready` | `Readiness::Ready` |
| 503 | `not ready` | `Readiness::Unavailable` |

Other statuses, mismatched bodies, deadlines, and transport failures return errors.

## Install

```toml
[dependencies]
laravel-readiness-probe-client = { git = "https://github.com/byteminus/laravel-readiness-probe-client", tag = "v1.0.0" }
```

## Check a deployment endpoint

```rust
use laravel_readiness_probe_client::{ProbeError, Readiness, ReadinessClient};
use std::time::Duration;

async fn check_deployment(client: &ReadinessClient) -> Result<bool, ProbeError> {
    Ok(client.check().await? == Readiness::Ready)
}

let readiness = ReadinessClient::new(
    "https://service.example.com/ready",
    Duration::from_secs(2),
)?;
```

Call the check inside a Laravel application context, such as a handler, command, or `Application::scope`. Construct the client at startup from trusted deployment configuration and reuse it. It sends requests to the configured URL, rejects URL credentials, queries, and fragments, and treats redirect statuses as unexpected responses.

```sh
READINESS_URL=https://your-service.example/ready cargo run --example probe
```

For callers that already own an HTTP transport, `parse_readiness` validates status and body without network access.

## Develop

```sh
cargo fmt --check
cargo test --locked --all-targets
```

MIT licensed. This is an independent ByteMinus package for Laravel Rust.
