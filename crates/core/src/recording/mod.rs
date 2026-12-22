//! The recording engine.

mod manager;
mod pause;
mod pipeline;
mod recovery;
mod session;

pub use manager::{audio_inputs, prepare, start, Prepared, Region};
pub use pipeline::{AudioInput, AudioKind, CameraInput, RecordingPlan, Rect, VideoInput};
pub use recovery::{finalize, leftovers, partial_path, Leftover};
pub use session::{Event, Recorder};
