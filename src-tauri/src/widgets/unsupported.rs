//! Platforms without system numbers (Linux in UI-3b). The Widgets tab still shows the world clocks.

use super::{RawStats, StatsSource, WidgetsError};

pub struct NoStats;

impl StatsSource for NoStats {
    fn available(&self) -> bool {
        false
    }

    fn read(&self) -> Result<RawStats, WidgetsError> {
        Err(WidgetsError::Unavailable)
    }
}
