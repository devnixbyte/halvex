//! `org.freedesktop.portal.ScreenCast` session handling.

use ashpd::desktop::{
    screencast::{
        CursorMode, OpenPipeWireRemoteOptions, Screencast, SelectSourcesOptions, SourceType,
        StartCastOptions,
    },
    CreateSessionOptions, PersistMode, ResponseError,
};
use futures::StreamExt;
use std::{
    os::fd::OwnedFd,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, OnceLock,
    },
};
use tokio::sync::oneshot;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Monitor,
    Window,
    /// Several monitors at once, for "entire display".
    AllMonitors,
}

#[derive(Clone, Copy, Debug)]
pub struct CaptureStream {
    pub node: u32,
    /// Logical position and size in the compositor layout, when reported.
    pub position: Option<(i32, i32)>,
    pub size: Option<(i32, i32)>,
}

#[derive(Debug)]
pub enum CaptureError {
    Denied,
    Failed(String),
}

impl std::fmt::Display for CaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CaptureError::Denied => f.write_str("screen capture was cancelled or denied"),
            CaptureError::Failed(e) => write!(f, "screen capture portal failed: {e}"),
        }
    }
}

impl std::error::Error for CaptureError {}

impl From<ashpd::Error> for CaptureError {
    fn from(e: ashpd::Error) -> Self {
        match e {
            ashpd::Error::Response(ResponseError::Cancelled) => CaptureError::Denied,
            other => CaptureError::Failed(other.to_string()),
        }
    }
}

/// A live capture session. Dropping it closes the portal session.
pub struct Capture {
    pub fd: OwnedFd,
    pub streams: Vec<CaptureStream>,
    pub restore_token: Option<String>,
    ended: Arc<AtomicBool>,
    close: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Capture {
    /// True once the compositor or portal ended the session on its own.
    pub fn has_ended(&self) -> bool {
        self.ended.load(Ordering::SeqCst)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Some(close) = self.close.take() {
            let _ = close.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

type Opened = (OwnedFd, Vec<CaptureStream>, Option<String>);

/// One shared runtime: zbus caches its connection, which must outlive sessions. Anything else in the
/// process that talks to a portal (the global shortcuts) must run on this runtime too, or the cached
/// connection dies with the other runtime and every later portal call hangs.
pub fn runtime() -> Result<&'static tokio::runtime::Runtime, CaptureError> {
    static RUNTIME: OnceLock<Option<tokio::runtime::Runtime>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .ok()
        })
        .as_ref()
        .ok_or_else(|| CaptureError::Failed("could not start the async runtime".into()))
}

/// Asks the portal for a capture session. Blocks while the permission dialog is open,
/// so call it from a worker thread.
pub fn open(
    kind: Kind,
    cursor: bool,
    restore_token: Option<String>,
) -> Result<Capture, CaptureError> {
    let runtime = runtime()?;
    let (result_tx, result_rx) = mpsc::channel();
    let (close_tx, close_rx) = oneshot::channel();
    let ended = Arc::new(AtomicBool::new(false));
    let ended_in_thread = ended.clone();
    let thread = std::thread::Builder::new()
        .name("portal".into())
        .spawn(move || {
            runtime.block_on(session(
                kind,
                cursor,
                restore_token,
                result_tx,
                close_rx,
                ended_in_thread,
            ));
        })
        .map_err(|e| CaptureError::Failed(e.to_string()))?;
    let (fd, streams, restore_token) = result_rx
        .recv()
        .map_err(|_| CaptureError::Failed("portal thread ended early".into()))??;
    Ok(Capture {
        fd,
        streams,
        restore_token,
        ended,
        close: Some(close_tx),
        thread: Some(thread),
    })
}

async fn session(
    kind: Kind,
    cursor: bool,
    restore_token: Option<String>,
    result: mpsc::Sender<Result<Opened, CaptureError>>,
    close: oneshot::Receiver<()>,
    ended: Arc<AtomicBool>,
) {
    let proxy = match Screencast::new().await {
        Ok(proxy) => proxy,
        Err(e) => {
            let _ = result.send(Err(e.into()));
            return;
        }
    };
    let session = match proxy.create_session(CreateSessionOptions::default()).await {
        Ok(session) => session,
        Err(e) => {
            let _ = result.send(Err(e.into()));
            return;
        }
    };
    // Subscribed before Start so a close during setup is not missed.
    let closed = session.receive_closed().await;
    let setup = async {
        let cursor_mode = if cursor {
            CursorMode::EMBEDDED
        } else {
            CursorMode::HIDDEN
        };
        let source = match kind {
            Kind::Window => SourceType::WINDOW,
            Kind::Monitor | Kind::AllMonitors => SourceType::MONITOR,
        };
        // A remembered window would silently replace the window picker.
        let persist = if kind == Kind::Window {
            PersistMode::DoNot
        } else {
            PersistMode::ExplicitlyRevoked
        };
        proxy
            .select_sources(
                &session,
                SelectSourcesOptions::default()
                    .set_cursor_mode(cursor_mode)
                    .set_sources(source)
                    .set_multiple(kind == Kind::AllMonitors)
                    .set_persist_mode(persist)
                    .set_restore_token(restore_token.as_deref()),
            )
            .await?
            .response()?;
        let response = proxy
            .start(&session, None, StartCastOptions::default())
            .await?
            .response()?;
        let streams: Vec<CaptureStream> = response
            .streams()
            .iter()
            .map(|s| CaptureStream {
                node: s.pipe_wire_node_id(),
                position: s.position(),
                size: s.size(),
            })
            .collect();
        if streams.is_empty() {
            return Err(CaptureError::Failed("the portal returned no stream".into()));
        }
        let token = response.restore_token().map(str::to_string);
        let fd = proxy
            .open_pipe_wire_remote(&session, OpenPipeWireRemoteOptions::default())
            .await?;
        Ok::<_, CaptureError>((fd, streams, token))
    };

    let opened = match setup.await {
        Ok(ok) => ok,
        Err(e) => {
            // ashpd does not close sessions on drop.
            let _ = session.close().await;
            let _ = result.send(Err(e));
            return;
        }
    };
    let _ = result.send(Ok(opened));
    let mut close = close;
    match closed {
        Ok(closed) => {
            let mut closed = std::pin::pin!(closed);
            tokio::select! {
                _ = &mut close => {}
                _ = closed.next() => {
                    ended.store(true, Ordering::SeqCst);
                    let _ = close.await;
                }
            }
        }
        Err(e) => {
            tracing::warn!("cannot watch the portal session: {e}");
            let _ = close.await;
        }
    }
    if let Err(e) = session.close().await {
        tracing::debug!("closing portal session: {e}");
    }
}
