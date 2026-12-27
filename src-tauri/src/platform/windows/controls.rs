//! Windows backends of the island's Quick Controls (ADR-0035): power actions, the default speaker volume and
//! the two fixed launchers.
//!
//! The power calls are compiled only into release builds (`cfg(not(debug_assertions))`); a debug build gets a
//! backend that reports "development build" and calls nothing. None of them is ever forced, so an app that has
//! unsaved work can still ask the user. The volume writer refuses in a debug build unless the owner sets
//! `ORBIT_ALLOW_VOLUME_WRITE=1` for a manual check. All Core Audio calls run on one dedicated thread that owns
//! its COM apartment.
#![deny(clippy::undocumented_unsafe_blocks)]

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};

use crate::controls::{
    percent_to_scalar, scalar_to_percent, ControlsError, LaunchTarget, Launcher, PowerAction,
    PowerBackend, PowerSupport, VolumeBackend, VolumeState,
};

/// How long a caller waits for the audio thread before giving up.
const AUDIO_REPLY_TIMEOUT: Duration = Duration::from_secs(2);

// ---------------------------------------------------------------------------------------------- launchers

pub struct ShellLauncher;

impl Launcher for ShellLauncher {
    fn available(&self) -> bool {
        true
    }

    fn open(&self, target: LaunchTarget) -> Result<(), ControlsError> {
        // `uri()` is one of two fixed strings; nothing from the frontend is ever passed on.
        super::com::open(target.uri()).map_err(|_| ControlsError::Refused)
    }
}

// ---------------------------------------------------------------------------------------------------- volume

enum Request {
    Read,
    SetLevel(u8),
    SetMuted(bool),
}

type Reply = Result<VolumeState, ControlsError>;

struct Job {
    request: Request,
    reply: Sender<Reply>,
}

/// The default speaker. The thread starts on the first use and ends when this value is dropped.
pub struct AudioEndpoint {
    jobs: Mutex<Option<Sender<Job>>>,
}

impl AudioEndpoint {
    pub fn new() -> Self {
        Self {
            jobs: Mutex::new(None),
        }
    }

    fn ask(&self, request: Request) -> Reply {
        let (reply, answer) = mpsc::channel();
        {
            let mut jobs = self.jobs.lock().unwrap_or_else(PoisonError::into_inner);
            if jobs.is_none() {
                let (tx, rx) = mpsc::channel::<Job>();
                thread::Builder::new()
                    .name("orbit-audio".to_owned())
                    .spawn(move || audio_thread(&rx))
                    .map_err(|_| ControlsError::Unavailable)?;
                *jobs = Some(tx);
            }
            let sender = jobs.as_ref().ok_or(ControlsError::Unavailable)?;
            if sender.send(Job { request, reply }).is_err() {
                *jobs = None;
                return Err(ControlsError::Unavailable);
            }
        }
        answer
            .recv_timeout(AUDIO_REPLY_TIMEOUT)
            .unwrap_or(Err(ControlsError::Unavailable))
    }
}

impl Default for AudioEndpoint {
    fn default() -> Self {
        Self::new()
    }
}

/// Writes change the machine's volume, so a debug build needs the owner's explicit switch for them.
fn volume_writes_allowed() -> bool {
    !cfg!(debug_assertions)
        || std::env::var_os("ORBIT_ALLOW_VOLUME_WRITE").is_some_and(|v| v == "1")
}

impl VolumeBackend for AudioEndpoint {
    fn available(&self) -> bool {
        true
    }

    fn read(&self) -> Result<VolumeState, ControlsError> {
        self.ask(Request::Read)
    }

    fn set_level(&self, percent: u8) -> Result<(), ControlsError> {
        if !volume_writes_allowed() {
            return Err(ControlsError::Refused);
        }
        self.ask(Request::SetLevel(percent)).map(|_| ())
    }

    fn set_muted(&self, muted: bool) -> Result<(), ControlsError> {
        if !volume_writes_allowed() {
            return Err(ControlsError::Refused);
        }
        self.ask(Request::SetMuted(muted)).map(|_| ())
    }
}

/// Leaves the apartment of the audio thread when the thread ends.
struct Apartment(bool);

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: balances the successful `CoInitializeEx` of this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn audio_thread(jobs: &mpsc::Receiver<Job>) {
    // SAFETY: no pointers. Balanced by `Apartment::drop`.
    let entered = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let _apartment = Apartment(entered);
    while let Ok(job) = jobs.recv() {
        let reply = handle(&job.request);
        let _ = job.reply.send(reply);
    }
}

/// The endpoint is looked up again for every request, so a changed default device is followed.
fn endpoint() -> Result<IAudioEndpointVolume, ControlsError> {
    let unavailable = |_| ControlsError::Unavailable;
    // SAFETY: plain COM calls on interfaces owned by this function; the apartment is held by the caller.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(unavailable)?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eMultimedia)
            .map_err(unavailable)?;
        device
            .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
            .map_err(unavailable)
    }
}

fn handle(request: &Request) -> Reply {
    let volume = endpoint()?;
    let refused = |_| ControlsError::Refused;
    // SAFETY: `volume` is a live interface; the null event context means "no originator".
    unsafe {
        match request {
            Request::Read => {}
            Request::SetLevel(percent) => volume
                .SetMasterVolumeLevelScalar(percent_to_scalar(*percent), std::ptr::null())
                .map_err(refused)?,
            Request::SetMuted(muted) => {
                volume.SetMute(*muted, std::ptr::null()).map_err(refused)?
            }
        }
        Ok(VolumeState {
            level: scalar_to_percent(volume.GetMasterVolumeLevelScalar().map_err(refused)?),
            muted: volume.GetMute().map_err(refused)?.as_bool(),
        })
    }
}

// ------------------------------------------------------------------------------------------------------ power

/// The backend of this build: the real one in release, a stand-in in debug.
pub fn power() -> Arc<dyn PowerBackend> {
    #[cfg(not(debug_assertions))]
    {
        Arc::new(real_power::SystemPower)
    }
    #[cfg(debug_assertions)]
    {
        Arc::new(DevPower)
    }
}

/// Debug builds never touch the power state of the machine.
#[cfg(debug_assertions)]
struct DevPower;

#[cfg(debug_assertions)]
impl PowerBackend for DevPower {
    fn support(&self) -> PowerSupport {
        PowerSupport::DevBuild
    }
    fn run(&self, _action: PowerAction) -> Result<(), ControlsError> {
        Err(ControlsError::Unavailable)
    }
}

#[cfg(not(debug_assertions))]
mod real_power {
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
    use windows::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED,
        TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows::Win32::System::Power::SetSuspendState;
    use windows::Win32::System::Shutdown::{
        ExitWindowsEx, LockWorkStation, EWX_LOGOFF, EWX_REBOOT, EWX_SHUTDOWN, EXIT_WINDOWS_FLAGS,
        SHTDN_REASON_FLAG_PLANNED,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    use super::{ControlsError, PowerAction, PowerBackend, PowerSupport};

    pub struct SystemPower;

    /// Restart and shut down need the shutdown privilege switched on in the process token.
    fn enable_shutdown_privilege() -> Result<(), ControlsError> {
        let refused = |_| ControlsError::Refused;
        let mut token = HANDLE::default();
        let mut luid = LUID::default();
        // SAFETY: the out parameters are locals that live for the calls; the token handle is closed below.
        unsafe {
            OpenProcessToken(
                GetCurrentProcess(),
                TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
                &mut token,
            )
            .map_err(refused)?;
            let result = LookupPrivilegeValueW(None, w!("SeShutdownPrivilege"), &mut luid)
                .map_err(refused)
                .and_then(|()| {
                    let privileges = TOKEN_PRIVILEGES {
                        PrivilegeCount: 1,
                        Privileges: [LUID_AND_ATTRIBUTES {
                            Luid: luid,
                            Attributes: SE_PRIVILEGE_ENABLED,
                        }],
                    };
                    AdjustTokenPrivileges(token, false, Some(&privileges), 0, None, None)
                        .map_err(refused)
                });
            let _ = CloseHandle(token);
            result
        }
    }

    /// No `EWX_FORCE`: applications may still ask to save their work.
    fn exit_windows(flags: EXIT_WINDOWS_FLAGS) -> Result<(), ControlsError> {
        // SAFETY: plain value arguments.
        unsafe { ExitWindowsEx(flags, SHTDN_REASON_FLAG_PLANNED) }
            .map_err(|_| ControlsError::Refused)
    }

    impl PowerBackend for SystemPower {
        fn support(&self) -> PowerSupport {
            PowerSupport::Available
        }

        fn run(&self, action: PowerAction) -> Result<(), ControlsError> {
            match action {
                PowerAction::Lock => {
                    // SAFETY: no arguments.
                    unsafe { LockWorkStation() }.map_err(|_| ControlsError::Refused)
                }
                PowerAction::Sleep => {
                    // Not hibernate, not forced, wake events stay enabled.
                    // SAFETY: plain value arguments.
                    if unsafe { SetSuspendState(false, false, false) } {
                        Ok(())
                    } else {
                        Err(ControlsError::Refused)
                    }
                }
                PowerAction::SignOut => exit_windows(EWX_LOGOFF),
                PowerAction::Restart => {
                    enable_shutdown_privilege()?;
                    exit_windows(EWX_REBOOT)
                }
                PowerAction::ShutDown => {
                    enable_shutdown_privilege()?;
                    exit_windows(EWX_SHUTDOWN)
                }
            }
        }
    }
}
