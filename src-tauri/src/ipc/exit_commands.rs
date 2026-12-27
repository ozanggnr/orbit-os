//! IPC commands of "Exit Orbit OS" (UI-8b, ADR-0039). Only the main window and the island may call them; the
//! capability files list them for those two, and each command repeats the check with the window guard.
//!
//! Two steps, like the power actions: `app_exit_request` returns a one-time token (valid five seconds, bound to
//! the calling window), `app_exit_confirm` spends it. No argument but the opaque token comes from the frontend.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use super::guard;
use super::types::IpcError;
use crate::shell::exit::{ExitOutcome, ExitService};

/// The answer reaches the webview before the shutdown starts.
const EXIT_DELAY: Duration = Duration::from_millis(150);

fn service<R: Runtime>(app: &AppHandle<R>) -> Option<Arc<ExitService>> {
    app.try_state::<Arc<ExitService>>()
        .map(|state| Arc::clone(&state))
}

/// First step: hands out a token.
#[tauri::command]
pub async fn app_exit_request<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
) -> Result<ExitOutcome, IpcError> {
    guard::require(&caller, &[guard::MAIN, guard::ISLAND])?;
    let Some(service) = service(&app) else {
        return Ok(ExitOutcome::Invalid);
    };
    Ok(service.request(caller.label(), Instant::now()))
}

/// Second step: the token from `app_exit_request`, from the same window, within five seconds, once.
#[tauri::command]
pub async fn app_exit_confirm<R: Runtime>(
    caller: WebviewWindow<R>,
    app: AppHandle<R>,
    token: String,
) -> Result<ExitOutcome, IpcError> {
    guard::require(&caller, &[guard::MAIN, guard::ISLAND])?;
    let Some(service) = service(&app) else {
        return Ok(ExitOutcome::Invalid);
    };
    let outcome = service.confirm(&token, caller.label(), Instant::now());
    if outcome == ExitOutcome::Exiting {
        tracing::info!("exit confirmed");
        std::thread::spawn(move || {
            std::thread::sleep(EXIT_DELAY);
            service.run_now();
        });
    }
    Ok(outcome)
}
