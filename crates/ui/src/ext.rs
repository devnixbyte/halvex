//! Delivers events from background threads (the engine, the tray, the command socket)
//! into the interface as messages.

use crate::app::Message;
use iced::{futures::SinkExt, Subscription};
use std::sync::{Mutex, OnceLock};
use tokio::sync::mpsc;

static SENDER: OnceLock<mpsc::UnboundedSender<Message>> = OnceLock::new();
static RECEIVER: Mutex<Option<mpsc::UnboundedReceiver<Message>>> = Mutex::new(None);

/// Call once, before the interface starts.
pub fn init() {
    let (tx, rx) = mpsc::unbounded_channel();
    let _ = SENDER.set(tx);
    *RECEIVER.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(rx);
}

/// Sends a message to the interface from any thread.
pub fn emit(message: Message) {
    if let Some(tx) = SENDER.get() {
        let _ = tx.send(message);
    }
}

pub fn subscription() -> Subscription<Message> {
    Subscription::run(|| {
        iced::stream::channel(64, async |mut out| {
            let rx = RECEIVER.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
            let Some(mut rx) = rx else {
                std::future::pending::<()>().await;
                return;
            };
            while let Some(message) = rx.recv().await {
                if out.send(message).await.is_err() {
                    break;
                }
            }
        })
    })
}
