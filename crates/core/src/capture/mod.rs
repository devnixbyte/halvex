//! Screen capture: the desktop portal grants access, PipeWire delivers frames.

mod pipewire;
mod portal;

pub use pipewire::Feed;
pub use portal::{open, runtime, Capture, CaptureError, CaptureStream, Kind};
