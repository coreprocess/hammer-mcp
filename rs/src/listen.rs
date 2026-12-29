//! Accepts connections and serves them.
//!
//! `axum::serve` gives a client all the time it wants to send the head of a request, so somebody who never
//! finishes one keeps a connection for good. Here the head has a limit. Only HTTP/1 is spoken: HTTP/2 has no such
//! limit, and what stands in front of Hammer does not need it.

use std::{io, pin::pin, time::Duration};

use axum::{Router, body::Body, extract::Request};
use hyper::{body::Incoming, server::conn::http1::Builder};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::graceful::GracefulShutdown,
    service::TowerToHyperService,
};
use tokio::net::TcpListener;
use tower::ServiceExt;

/// When the system has no room for another connection, asking again at once does not help.
const ROOM_COMES: Duration = Duration::from_secs(1);

/// Serves until `over` resolves, and then until the requests that are under way are answered. A connection that
/// does not send the head of a request within `head_takes` is closed, also one that waits between two requests.
pub async fn serve(
    listener: TcpListener,
    app: Router,
    head_takes: Duration,
    over: impl Future<Output = ()>,
) {
    let mut builder = Builder::new();
    builder
        .timer(TokioTimer::new())
        .header_read_timeout(head_takes);
    let open = GracefulShutdown::new();
    let mut over = pin!(over);
    loop {
        let accepted = tokio::select! {
            accepted = listener.accept() => accepted,
            () = &mut over => break,
        };
        let stream = match accepted {
            Ok((stream, _)) => stream,
            Err(error) if is_of_one_connection(&error) => continue,
            Err(error) => {
                tracing::error!(%error, "no connection was accepted");
                tokio::time::sleep(ROOM_COMES).await;
                continue;
            }
        };
        let with_body = |request: Request<Incoming>| request.map(Body::new);
        let service = TowerToHyperService::new(app.clone().map_request(with_body));
        let connection = builder.serve_connection(TokioIo::new(stream), service);
        let connection = open.watch(connection);
        tokio::spawn(async move {
            if let Err(error) = connection.await {
                tracing::debug!(%error, "a connection ended early");
            }
        });
    }
    drop(listener);
    open.shutdown().await;
}

/// Whether only the connection that was to be accepted failed, so the next one can be.
fn is_of_one_connection(error: &io::Error) -> bool {
    use io::ErrorKind::{ConnectionAborted, ConnectionRefused, ConnectionReset};
    matches!(
        error.kind(),
        ConnectionAborted | ConnectionRefused | ConnectionReset
    )
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;

    use axum::routing::get;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
        sync::oneshot,
        task::JoinHandle,
    };

    use super::*;

    const HEAD_TAKES: Duration = Duration::from_millis(200);
    const PATIENCE: Duration = Duration::from_secs(5);

    /// A server with one slow page. It stops when the sender is used or dropped.
    async fn start() -> (SocketAddr, oneshot::Sender<()>, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
        let address = listener.local_addr().expect("an address");
        let slow = get(|| async {
            tokio::time::sleep(2 * HEAD_TAKES).await;
            "done"
        });
        let app = Router::new().route("/slow", slow);
        let (stop, stopped) = oneshot::channel::<()>();
        let over = async { drop(stopped.await) };
        let server = tokio::spawn(serve(listener, app, HEAD_TAKES, over));
        (address, stop, server)
    }

    /// Sends this and returns what comes back until the server closes the connection.
    async fn exchange(address: SocketAddr, sent: &str) -> String {
        let mut stream = TcpStream::connect(address).await.expect("a connection");
        stream.write_all(sent.as_bytes()).await.expect("sent");
        let mut answer = String::new();
        let closed = stream.read_to_string(&mut answer);
        let closed = tokio::time::timeout(PATIENCE, closed).await;
        closed.expect("the server closes it").expect("an answer");
        answer
    }

    #[tokio::test]
    async fn a_head_that_does_not_end_does_not_keep_a_connection() {
        let (address, _stop, _server) = start().await;
        // nothing at all, and a request without its end: the server closes both, which `exchange` waits for
        assert_eq!(exchange(address, "").await, "");
        let unfinished = exchange(address, "GET /slow HTTP/1.1\r\nHost: here\r\n").await;
        assert!(!unfinished.contains("done"), "{unfinished}");
        // a whole request is answered, however long the answer takes, and then the connection waits no longer
        let whole = exchange(address, "GET /slow HTTP/1.1\r\nHost: here\r\n\r\n").await;
        assert!(whole.starts_with("HTTP/1.1 200"), "{whole}");
        assert!(whole.ends_with("done"), "{whole}");
    }

    #[tokio::test]
    async fn http2_is_not_spoken() {
        let (address, _stop, _server) = start().await;
        // what a client sends that takes HTTP/2 for granted: the preface and its settings, and then nothing
        let preface = "PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n\0\0\0\u{4}\0\0\0\0\0";
        // the server says nothing, not even its own settings, and closes the connection
        assert_eq!(exchange(address, preface).await, "");
        // the beginning of a preface is a request no server of HTTP/1 understands
        let refused = exchange(address, "PRI * HTTP/2.0\r\n").await;
        assert!(refused.starts_with("HTTP/1.1 400"), "{refused:?}");
    }

    #[tokio::test]
    async fn what_is_under_way_is_answered_before_the_server_ends() {
        let (address, stop, server) = start().await;
        let request = "GET /slow HTTP/1.1\r\nHost: here\r\n\r\n";
        let answer = tokio::spawn(exchange(address, request));
        tokio::time::sleep(HEAD_TAKES / 2).await;
        stop.send(()).expect("the server runs");
        let answer = answer.await.expect("no panic");
        assert!(answer.ends_with("done"), "{answer}");
        tokio::time::timeout(PATIENCE, server)
            .await
            .expect("the server ends")
            .expect("no panic");
        assert!(TcpStream::connect(address).await.is_err());
    }
}
