//! Metrics for every Zeno service: one recorder per process, rendered in the Prometheus text format and served on an
//! internal address.
//!
//! Rules the rest of the code follows, because they are what keeps this safe to run:
//! - A label holds a route *template* (`/v1/workspaces/:id`), a fixed word or a status code, never an id, an address, a
//!   name or anything a caller chooses. Unbounded labels make a metrics store fall over and can leak personal data.
//! - The endpoint is for the operator's network only. It is off unless `METRICS_ADDR` is set, and it answers nothing but
//!   `GET /metrics`. Never publish it through the public proxy.

use std::io;
use std::net::SocketAddr;
use std::sync::OnceLock;
use std::time::Duration;

use metrics_exporter_prometheus::{Matcher, PrometheusBuilder, PrometheusHandle};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static HANDLE: OnceLock<PrometheusHandle> = OnceLock::new();

/// Bucket bounds in seconds, from a few milliseconds (a request) to ten minutes (a transcode).
const SECONDS: &[f64] = &[
    0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 120.0, 600.0,
];

/// Installs this process's recorder, once, and returns its handle. Every call after the first returns the same handle,
/// so a test binary and the real service can both call it.
pub fn install(service: &'static str) -> PrometheusHandle {
    HANDLE
        .get_or_init(|| {
            let recorder = PrometheusBuilder::new()
                .add_global_label("service", service)
                .set_buckets_for_metric(Matcher::Suffix("_seconds".into()), SECONDS)
                .expect("the bucket bounds are valid")
                .build_recorder();
            let handle = recorder.handle();
            // If something else already set a recorder (it can only be one of ours, in a test), keep that one's output.
            let _ = metrics::set_global_recorder(recorder);
            metrics::gauge!("zeno_build_info", "version" => env!("CARGO_PKG_VERSION")).set(1.0);
            handle
        })
        .clone()
}

/// What the process has recorded so far, or `None` before `install`.
pub fn render() -> Option<String> {
    HANDLE.get().map(PrometheusHandle::render)
}

/// The address to serve metrics on (`METRICS_ADDR`, for example `10.0.0.5:9100`), or `None` when it is not set.
pub fn addr_from_env() -> Result<Option<SocketAddr>, String> {
    match std::env::var("METRICS_ADDR") {
        Ok(raw) if !raw.trim().is_empty() => raw
            .trim()
            .parse()
            .map(Some)
            .map_err(|err| format!("METRICS_ADDR is not an address: {err}")),
        _ => Ok(None),
    }
}

/// Installs the recorder and, when an address is given, starts serving `GET /metrics` on it in the background. Fails
/// if the address cannot be bound, so a typo is a startup error and not a silent absence of metrics.
pub async fn start(
    service: &'static str,
    addr: Option<SocketAddr>,
) -> io::Result<Option<SocketAddr>> {
    let handle = install(service);
    let Some(addr) = addr else { return Ok(None) };
    let listener = TcpListener::bind(addr).await?;
    let bound = listener.local_addr()?;
    tokio::spawn(upkeep(handle.clone()));
    tokio::spawn(serve(listener, handle));
    Ok(Some(bound))
}

/// Lets the exporter fold finished histogram samples, so its memory stays flat on a long run.
async fn upkeep(handle: PrometheusHandle) {
    let mut ticker = tokio::time::interval(Duration::from_secs(5));
    loop {
        ticker.tick().await;
        handle.run_upkeep();
    }
}

/// Answers each connection on `listener` with the metrics or a refusal. One request per connection.
pub async fn serve(listener: TcpListener, handle: PrometheusHandle) {
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            continue;
        };
        let handle = handle.clone();
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(5), answer(stream, handle)).await;
        });
    }
}

async fn answer(mut stream: TcpStream, handle: PrometheusHandle) -> io::Result<()> {
    let mut buffer = [0u8; 2048];
    let read = stream.read(&mut buffer).await?;
    let head = String::from_utf8_lossy(&buffer[..read]);
    let (status, content_type, body) = match head
        .lines()
        .next()
        .map(|line| line.split(' ').collect::<Vec<_>>())
    {
        Some(parts)
            if parts.len() >= 2
                && parts[0] == "GET"
                && (parts[1] == "/metrics" || parts[1].starts_with("/metrics?")) =>
        {
            (
                "200 OK",
                "text/plain; version=0.0.4; charset=utf-8",
                handle.render(),
            )
        }
        Some(parts) if parts.first() != Some(&"GET") => (
            "405 Method Not Allowed",
            "text/plain",
            "only GET /metrics\n".to_owned(),
        ),
        _ => (
            "404 Not Found",
            "text/plain",
            "only GET /metrics\n".to_owned(),
        ),
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.shutdown().await
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn get(addr: SocketAddr, request: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut out = String::new();
        stream.read_to_string(&mut out).await.unwrap();
        out
    }

    #[tokio::test]
    async fn the_endpoint_serves_what_was_recorded_and_nothing_else() {
        let addr = start("test", Some("127.0.0.1:0".parse().unwrap()))
            .await
            .unwrap()
            .unwrap();
        metrics::counter!("zeno_test_total", "kind" => "one").increment(3);
        metrics::histogram!("zeno_test_seconds").record(0.2);

        let page = get(addr, "GET /metrics HTTP/1.1\r\nHost: x\r\n\r\n").await;
        assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
        assert!(
            page.contains("zeno_test_total{service=\"test\",kind=\"one\"} 3"),
            "{page}"
        );
        assert!(
            page.contains("zeno_test_seconds_bucket{service=\"test\",le=\"0.25\"} 1"),
            "histograms come out as buckets: {page}"
        );
        assert!(page.contains("zeno_build_info"), "{page}");

        for (request, status) in [
            ("GET / HTTP/1.1\r\n\r\n", "404"),
            ("GET /metrics/../secret HTTP/1.1\r\n\r\n", "404"),
            ("POST /metrics HTTP/1.1\r\n\r\n", "405"),
            ("garbage", "405"),
        ] {
            let answer = get(addr, request).await;
            assert!(
                answer.starts_with(&format!("HTTP/1.1 {status}")),
                "{request:?} -> {answer}"
            );
            assert!(
                !answer.contains("zeno_test_total"),
                "a refusal shows no metrics"
            );
        }
    }

    #[test]
    fn an_address_must_parse_and_unset_means_off() {
        std::env::remove_var("METRICS_ADDR");
        assert_eq!(addr_from_env(), Ok(None));
        std::env::set_var("METRICS_ADDR", "  ");
        assert_eq!(addr_from_env(), Ok(None));
        std::env::set_var("METRICS_ADDR", "127.0.0.1:9100");
        assert_eq!(addr_from_env(), Ok(Some("127.0.0.1:9100".parse().unwrap())));
        std::env::set_var("METRICS_ADDR", "not an address");
        assert!(addr_from_env().is_err());
        std::env::remove_var("METRICS_ADDR");
    }
}
