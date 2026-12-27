//! Backends for platforms without Quick Controls (Linux for now). They report "not available" and do nothing,
//! so the island hides the controls instead of showing buttons that cannot work.

use super::{
    ControlsError, LaunchTarget, Launcher, PowerAction, PowerBackend, PowerSupport, VolumeBackend,
    VolumeState,
};

pub struct NoPower;
pub struct NoVolume;
pub struct NoLauncher;

impl PowerBackend for NoPower {
    fn support(&self) -> PowerSupport {
        PowerSupport::Unsupported
    }
    fn run(&self, _action: PowerAction) -> Result<(), ControlsError> {
        Err(ControlsError::Unavailable)
    }
}

impl VolumeBackend for NoVolume {
    fn available(&self) -> bool {
        false
    }
    fn read(&self) -> Result<VolumeState, ControlsError> {
        Err(ControlsError::Unavailable)
    }
    fn set_level(&self, _percent: u8) -> Result<(), ControlsError> {
        Err(ControlsError::Unavailable)
    }
    fn set_muted(&self, _muted: bool) -> Result<(), ControlsError> {
        Err(ControlsError::Unavailable)
    }
}

impl Launcher for NoLauncher {
    fn available(&self) -> bool {
        false
    }
    fn open(&self, _target: LaunchTarget) -> Result<(), ControlsError> {
        Err(ControlsError::Unavailable)
    }
}
