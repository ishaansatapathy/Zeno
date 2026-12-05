//! A container health check that needs no shell and no `curl`.
//!
//! The api and key server images have neither, so each binary can check itself: `api --healthcheck` asks
//! the process already running in the container (same address, same network namespace) for its health
//! endpoint and exits 0 only on a `200`. The check is local on purpose: it says "this process answers",
//! and leaves "can it reach the database" to the readiness endpoint and to monitoring.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// `GET path` on `addr` and whether the answer is a `200`. A listener bound to every address is asked on loopback.
pub async fn http_ok(addr: SocketAddr, path: &str) -> bool {
    let target = match addr.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => {
            SocketAddr::new(Ipv4Addr::LOCALHOST.into(), addr.port())
        }
        IpAddr::V6(ip) if ip.is_unspecified() => {
            SocketAddr::new(Ipv6Addr::LOCALHOST.into(), addr.port())
        }
        _ => addr,
    };
    let ask = async {
        let mut stream = TcpStream::connect(target).await.ok()?;
        let request =
            format!("GET {path} HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await.ok()?;
        let mut head = [0u8; 12];
        stream.read_exact(&mut head).await.ok()?;
        // "HTTP/1.1 200": the status code is the second word of the first line.
        Some(head.starts_with(b"HTTP/1.") && &head[8..12] == b" 200")
    };
    tokio::time::timeout(Duration::from_secs(3), ask)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    async fn serve_once(status_line: &'static str) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0u8; 256];
                let _ = stream.read(&mut buffer).await;
                let _ = stream
                    .write_all(format!("{status_line}\r\ncontent-length: 2\r\n\r\nok").as_bytes())
                    .await;
            }
        });
        addr
    }

    #[tokio::test]
    async fn only_a_200_is_healthy() {
        assert!(http_ok(serve_once("HTTP/1.1 200 OK").await, "/health").await);
        assert!(
            !http_ok(
                serve_once("HTTP/1.1 503 Service Unavailable").await,
                "/health"
            )
            .await
        );
        assert!(!http_ok(serve_once("HTTP/1.1 404 Not Found").await, "/health").await);
    }

    #[tokio::test]
    async fn nothing_listening_is_unhealthy() {
        let free = {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            listener.local_addr().unwrap()
        };
        assert!(!http_ok(free, "/health").await);
    }

    #[tokio::test]
    async fn an_unspecified_address_is_asked_on_loopback() {
        let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut stream, _)) = listener.accept().await {
                let mut buffer = [0u8; 256];
                let _ = stream.read(&mut buffer).await;
                let _ = stream
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                    .await;
            }
        });
        assert!(http_ok(SocketAddr::from(([0, 0, 0, 0], port)), "/health").await);
    }
}
