//! The port of the web server with every connection it accepted: they end together. A server started with
//! other settings (address, login) would otherwise leave pages connected to the one before.
use axum::extract::connect_info::Connected;
use axum::serve::IncomingStream;
use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::task::{Context, Poll};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

/// The listening port; dropped, its connections read their end. Example: the server task aborted ->
/// each open WebSocket closes.
pub(super) struct Port {
    /// The socket it accepts on.
    listener: TcpListener,
    /// Dropped with the port, which every connection watches.
    alive: watch::Sender<()>,
}

impl Port {
    /// Take over `listener`. Example: bound to 0.0.0.0:20050 -> its port.
    pub(super) fn new(listener: TcpListener) -> Self {
        Self {
            listener,
            alive: watch::Sender::new(()),
        }
    }
}

impl axum::serve::Listener for Port {
    type Io = Connection;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        let (stream, address) = axum::serve::Listener::accept(&mut self.listener).await;
        let mut alive = self.alive.subscribe();
        let gone = Box::pin(async move { while alive.changed().await.is_ok() {} });
        let connection = Connection {
            stream,
            gone: Some(gone),
        };
        (connection, address)
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}

/// The address a request comes from, e.g. 192.168.1.7, also when it came in over IPv6 as
/// ::ffff:192.168.1.7.
#[derive(Clone, Copy)]
pub(super) struct Peer(pub IpAddr);

impl Connected<IncomingStream<'_, Port>> for Peer {
    /// Example: a connection from 192.168.1.7:50123 -> 192.168.1.7.
    fn connect_info(stream: IncomingStream<'_, Port>) -> Self {
        Self(stream.remote_addr().ip().to_canonical())
    }
}

/// One accepted connection, at its end once its port is gone.
pub(super) struct Connection {
    /// The socket.
    stream: TcpStream,
    /// Done when the port is dropped; None after that.
    gone: Option<Pin<Box<dyn Future<Output = ()> + Send>>>,
}

impl AsyncRead for Connection {
    /// Read from the socket, or nothing more (the end) without the port.
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let gone = self.gone.as_mut();
        if gone.is_none_or(|gone| gone.as_mut().poll(cx).is_ready()) {
            self.gone = None;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.stream).poll_read(cx, buffer)
    }
}

impl AsyncWrite for Connection {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, bytes)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}
