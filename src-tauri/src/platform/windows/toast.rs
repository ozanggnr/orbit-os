//! A Windows toast for a reminder (UI-8a, ADR-0038), through the system notification API of the `windows` crate. There is
//! no extra dependency, so the supply chain does not change.
//!
//! A toast needs an AppUserModelID. A release build registers its own under the current user's classes key (a name
//! and nothing else, no executable path), so the toast carries the name "Orbit OS" whether the NSIS installer set a
//! shortcut id or not. A debug build is not installed, so its toasts use the id of Windows PowerShell and show that
//! program's name. Text is XML-escaped: a task title can hold any character.

use windows::core::HSTRING;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

use crate::reminders::notifier::texts;
use crate::reminders::{Delivery, Notifier, NotifyError};
use crate::shell::run_key::{RunRegistry, WindowsRunRegistry};

/// The id of the packaged "Windows PowerShell" app, which every Windows 10 and 11 machine has registered.
const DEBUG_APP_ID: &str =
    r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe";
const CLASSES_SUBKEY: &str = r"Software\Classes\AppUserModelId";
const DISPLAY_NAME: &str = "Orbit OS";

pub struct WindowsToast {
    app_id: String,
}

impl WindowsToast {
    /// `identifier` is the bundle identifier of the app (`app.orbitos.shell`).
    pub fn new(identifier: &str, release: bool) -> Self {
        if !release {
            return Self {
                app_id: DEBUG_APP_ID.to_owned(),
            };
        }
        let registry = WindowsRunRegistry::new(&format!(r"{CLASSES_SUBKEY}\{identifier}"));
        if registry.set("DisplayName", DISPLAY_NAME).is_err() {
            tracing::warn!("the notification name could not be registered");
        }
        Self {
            app_id: identifier.to_owned(),
        }
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Control characters other than tab and newline are not valid in XML 1.0.
            c if (c as u32) < 0x20 && c != '\t' && c != '\n' => {}
            c => out.push(c),
        }
    }
    out
}

/// The toast document for a title and a body.
pub fn toast_xml(title: &str, body: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        escape(title),
        escape(body)
    )
}

impl Notifier for WindowsToast {
    fn show(&self, delivery: &Delivery) -> Result<(), NotifyError> {
        let (title, body) = texts(delivery);
        let document = XmlDocument::new().map_err(|_| NotifyError::Refused)?;
        document
            .LoadXml(&HSTRING::from(toast_xml(&title, &body)))
            .map_err(|_| NotifyError::Refused)?;
        let toast = ToastNotification::CreateToastNotification(&document)
            .map_err(|_| NotifyError::Refused)?;
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(self.app_id.as_str()))
            .and_then(|notifier| notifier.Show(&toast))
            .map_err(|_| NotifyError::Refused)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_so_a_title_cannot_change_the_document() {
        let xml = toast_xml("Reminder", "</text><image src=\"x\"/> & 'q' \u{1}ok");
        assert!(!xml.contains("<image"));
        assert!(
            xml.contains("&lt;/text&gt;&lt;image src=&quot;x&quot;/&gt; &amp; &apos;q&apos; ok")
        );
        assert_eq!(xml.matches("<text>").count(), 2);
    }
}
