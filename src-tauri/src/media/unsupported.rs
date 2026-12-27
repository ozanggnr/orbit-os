//! Platforms without a media session backend (Linux in UI-3b: no MPRIS). The Music tab shows a note.

use super::{MediaBackend, MediaCommand, MediaError, SessionSink};

pub struct NoMedia;

impl MediaBackend for NoMedia {
    fn available(&self) -> bool {
        false
    }

    fn start(&self, _sink: SessionSink) -> Result<(), MediaError> {
        Err(MediaError::Unavailable)
    }

    fn stop(&self) {}

    fn command(&self, _id: &str, _command: MediaCommand) -> Result<(), MediaError> {
        Err(MediaError::Unavailable)
    }
}
