use std::time::Duration;

use http::StatusCode;
use laravel_readiness_probe_client::{ProbeError, Readiness, ReadinessClient, parse_readiness};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const DEADLINE: Duration = Duration::from_secs(2);

#[test]
fn parses_status_and_body_together() {
    assert_eq!(
        parse_readiness(StatusCode::OK, b"ready\n"),
        Ok(Readiness::Ready)
    );
    assert_eq!(
        parse_readiness(StatusCode::SERVICE_UNAVAILABLE, b"not ready"),
        Ok(Readiness::Unavailable)
    );
    assert_eq!(
        parse_readiness(StatusCode::OK, b"not ready"),
        Err(ProbeError::InvalidBody)
    );
    assert_eq!(
        parse_readiness(StatusCode::OK, &[b' '; 65]),
        Err(ProbeError::BodyTooLarge)
    );
    assert_eq!(
        parse_readiness(StatusCode::NOT_FOUND, b"ready"),
        Err(ProbeError::UnexpectedStatus(StatusCode::NOT_FOUND))
    );
}

#[test]
fn validates_endpoint_and_timeout_before_sending() {
    for url in [
        "ftp://localhost",
        "/ready",
        "https://user:pass@localhost",
        "https://localhost?x=1",
        "https://localhost#ready",
    ] {
        assert!(matches!(
            ReadinessClient::new(url, DEADLINE),
            Err(ProbeError::InvalidEndpoint)
        ));
    }
    assert!(matches!(
        ReadinessClient::new("https://localhost", Duration::ZERO),
        Err(ProbeError::InvalidTimeout)
    ));
}

async fn check(client: &ReadinessClient) -> Result<Readiness, ProbeError> {
    let app = laravel::Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .create();
    app.scope(|| client.check()).await
}

#[tokio::test]
async fn reports_missing_application_context() {
    let client = ReadinessClient::new("https://localhost", DEADLINE).unwrap();
    assert_eq!(client.check().await, Err(ProbeError::MissingContext));
}

async fn serve_once(response: Vec<u8>, delay: Duration) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let url = format!("http://{}/ready", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") && request.len() < 2_048 {
            request.push(stream.read_u8().await.unwrap());
        }
        assert!(request.starts_with(b"GET /ready HTTP/1.1\r\n"));
        tokio::time::sleep(delay).await;
        stream.write_all(&response).await.unwrap();
    });
    (url, task)
}

#[tokio::test]
async fn gets_readiness_from_the_fixed_endpoint() {
    let (url, server) = serve_once(
        b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 9\r\n\r\nnot ready".to_vec(),
        Duration::ZERO,
    )
    .await;
    let client = ReadinessClient::new(&url, DEADLINE).unwrap();
    assert_eq!(check(&client).await, Ok(Readiness::Unavailable));
    server.await.unwrap();
}

#[tokio::test]
async fn rejects_large_streamed_bodies() {
    let mut response = b"HTTP/1.1 200 OK\r\nContent-Length: 65\r\n\r\n".to_vec();
    response.extend_from_slice(&[b'x'; 65]);
    let (url, server) = serve_once(response, Duration::ZERO).await;
    let client = ReadinessClient::new(&url, DEADLINE).unwrap();
    assert_eq!(check(&client).await, Err(ProbeError::BodyTooLarge));
    server.await.unwrap();
}

#[tokio::test]
async fn returns_redirect_status_without_following_it() {
    let (url, server) = serve_once(
        b"HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n".to_vec(),
        Duration::ZERO,
    )
    .await;
    let client = ReadinessClient::new(&url, DEADLINE).unwrap();
    assert_eq!(
        check(&client).await,
        Err(ProbeError::UnexpectedStatus(StatusCode::FOUND))
    );
    server.await.unwrap();
}

#[tokio::test]
async fn stops_when_the_deadline_expires() {
    let (url, server) = serve_once(Vec::new(), Duration::from_secs(10)).await;
    let client = ReadinessClient::new(&url, Duration::from_millis(100)).unwrap();
    assert_eq!(check(&client).await, Err(ProbeError::Timeout));
    server.abort();
}
