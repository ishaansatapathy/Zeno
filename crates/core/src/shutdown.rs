//! The one way every service learns it should stop.
//!
//! A container runtime stops a process with SIGTERM and kills it after a grace period. A service that
//! listens only for Ctrl-C (SIGINT) never hears that, so it keeps serving until it is killed with
//! requests half done. Every binary waits on [`signal`] instead.

/// Resolves when the process is asked to stop: SIGTERM or SIGINT on Unix, Ctrl-C elsewhere.
pub async fn signal() {
    let interrupt = async {
        // If the handler cannot be installed, never resolve: stopping on a failed install would
        // end a healthy service at start-up.
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = interrupt => {},
        () = terminate => {},
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::time::Duration;

    /// SIGTERM is what `docker stop` and the orchestrator send; it must end the wait.
    #[tokio::test]
    async fn sigterm_ends_the_wait() {
        let waiting = tokio::spawn(super::signal());
        // Give the task time to install its handler: a SIGTERM before that would kill the test process.
        tokio::time::sleep(Duration::from_millis(300)).await;
        let status = std::process::Command::new("kill")
            .args(["-TERM", &std::process::id().to_string()])
            .status()
            .expect("kill is available");
        assert!(status.success());
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .expect("the wait ended within five seconds")
            .expect("the task did not panic");
    }
}
