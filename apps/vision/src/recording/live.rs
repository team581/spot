//! One topic per socket. The client sends its topic once, then receives raw JPEG or JSON.
use axum::body::Bytes;
use futures_util::{SinkExt, StreamExt};
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::Message;

pub type Feed = broadcast::Sender<(String, Bytes)>;

pub async fn serve(feed: &Feed) -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind("[::]:5801").await?;
    loop {
        let (stream, _) = listener.accept().await?;
        let mut receiver = feed.subscribe();
        tokio::spawn(async move {
            let Ok(mut socket) = tokio_tungstenite::accept_async(stream).await else { return };
            let Some(Ok(Message::Text(topic))) = socket.next().await else { return };
            loop {
                tokio::select! {
                    incoming = socket.next() => {
                        if !matches!(incoming, Some(Ok(Message::Ping(_) | Message::Pong(_)))) {
                            break;
                        }
                    }
                    message = receiver.recv() => match message {
                        Ok((name, data)) if name == topic.as_str() => {
                            if socket.send(Message::Binary(data)).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                        _ => {}
                    }
                }
            }
        });
    }
}
