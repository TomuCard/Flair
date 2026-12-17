//! WinRT toasts.
//!
//! An unpackaged application may only show toasts when a Start menu shortcut
//! carries its identity (AUMID): `install.rs` writes it. Without it (portable
//! mode, `cargo run` without an installed Flair), nothing is sent.
//!
//! A click, even from the notification center, opens `flair:notice/<n>`: the
//! protocol, registered by `install.rs`, runs `flair --notice <uri>`, which
//! hands the number over to the running instance. Nothing is listened to.
//!
//! The calls run on a short-lived thread, in order: the notification platform
//! may take a while to answer, and the interface must not wait.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use flair_core::notice::Notice;
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{
    NotificationSetting, ToastNotification, ToastNotificationManager,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::core::HSTRING;

use super::{Callback, Event, Notifier};
use crate::install::APP_USER_MODEL_ID;

/// Tag and group of the only notification: a new one replaces it.
const TAG: &str = "flair";

enum Job {
    Send(Notice, u64),
    Withdraw,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    /// A thread is emptying the queue.
    running: bool,
    /// Something was sent since the last withdrawal.
    sent: bool,
}

pub struct Windows {
    callback: Callback,
    queue: Arc<Mutex<Queue>>,
}

impl Windows {
    pub fn new(callback: Callback) -> Self {
        Self {
            callback,
            queue: Arc::default(),
        }
    }

    fn push(&self, job: Job) {
        let Ok(mut queue) = self.queue.lock() else {
            return;
        };
        match job {
            Job::Send(..) => queue.sent = true,
            Job::Withdraw if !queue.sent => return,
            Job::Withdraw => queue.sent = false,
        }
        queue.jobs.push_back(job);
        if queue.running {
            return;
        }
        let (shared, callback) = (Arc::clone(&self.queue), Arc::clone(&self.callback));
        let spawned = std::thread::Builder::new()
            .name("notify".into())
            .spawn(move || run(&shared, &callback));
        match spawned {
            Ok(_) => queue.running = true,
            Err(error) => {
                tracing::error!(%error, "cannot start the notification thread");
                queue.jobs.clear();
            }
        }
    }
}

impl Notifier for Windows {
    fn send(&self, notice: &Notice, n: u64) {
        self.push(Job::Send(notice.clone(), n));
    }

    fn withdraw(&self) {
        self.push(Job::Withdraw);
    }
}

fn run(queue: &Mutex<Queue>, callback: &Callback) {
    // SAFETY: COM is initialized for this thread, and uninitialized below
    // once every object created by the jobs is dropped.
    let init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    loop {
        let job = {
            let Ok(mut queue) = queue.lock() else { break };
            match queue.jobs.pop_front() {
                Some(job) => job,
                None => {
                    queue.running = false;
                    break;
                }
            }
        };
        match job {
            Job::Send(notice, n) => match show(&notice, n) {
                Ok(()) => {
                    tracing::info!(kind = ?notice.kind, "notification sent");
                    callback(Event::Sent(n));
                }
                Err(reason) => {
                    tracing::warn!(kind = ?notice.kind, %reason, "notification not sent");
                    callback(Event::Unsent(n));
                }
            },
            // An error means it is already gone.
            Job::Withdraw => {
                let _ = withdraw();
            }
        }
    }
    if init.is_ok() {
        // SAFETY: balances the successful initialization above.
        unsafe { CoUninitialize() };
    }
}

fn show(notice: &Notice, n: u64) -> Result<(), String> {
    if !crate::install::has_identity() {
        return Err("no Start menu shortcut with Flair's identity".into());
    }
    toast(notice, n).map_err(|e| e.to_string())?
}

fn toast(notice: &Notice, n: u64) -> windows::core::Result<Result<(), String>> {
    let notifier =
        ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_USER_MODEL_ID))?;
    // An error here only means that Flair never showed a notification yet.
    if let Ok(setting) = notifier.Setting()
        && setting != NotificationSetting::Enabled
    {
        return Ok(Err(format!("turned off in Windows ({})", setting.0)));
    }
    let xml = XmlDocument::new()?;
    xml.LoadXml(&HSTRING::from(content(notice, n)))?;
    let toast = ToastNotification::CreateToastNotification(&xml)?;
    toast.SetTag(&HSTRING::from(TAG))?;
    toast.SetGroup(&HSTRING::from(TAG))?;
    notifier.Show(&toast)?;
    Ok(Ok(()))
}

fn withdraw() -> windows::core::Result<()> {
    let tag = HSTRING::from(TAG);
    ToastNotificationManager::History()?.RemoveGroupedTagWithId(
        &tag,
        &tag,
        &HSTRING::from(APP_USER_MODEL_ID),
    )
}

/// The toast: title, text, no sound, and the click.
fn content(notice: &Notice, n: u64) -> String {
    let body = notice
        .body
        .as_deref()
        .map(|body| format!("<text>{}</text>", escape(body)))
        .unwrap_or_default();
    format!(
        "<toast activationType=\"protocol\" launch=\"{}\">\
         <visual><binding template=\"ToastGeneric\"><text>{}</text>{body}</binding></visual>\
         <audio silent=\"true\"/></toast>",
        super::uri(n),
        escape(&notice.title),
    )
}

/// Text of an XML element; the control characters XML refuses are dropped.
fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            c if c.is_control() && !matches!(c, '\n' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use flair_core::notice::NoticeKind;

    #[test]
    fn the_toast_is_valid_and_silent() {
        let notice = Notice {
            kind: NoticeKind::Test,
            title: "a < b & \"c\"".into(),
            body: Some("config.toml\u{1}\nété".into()),
            target: None,
        };
        let xml = XmlDocument::new().expect("document");
        xml.LoadXml(&HSTRING::from(content(&notice, 42)))
            .expect("valid XML");
        let texts = xml
            .GetElementsByTagName(&HSTRING::from("text"))
            .expect("texts");
        assert_eq!(texts.Length().expect("length"), 2);
        let text = |i| texts.Item(i).expect("item").InnerText().expect("text");
        assert_eq!(text(0), "a < b & \"c\"");
        assert_eq!(text(1), "config.toml\nété");
        let root = xml.DocumentElement().expect("root");
        let attribute = |name: &str| root.GetAttribute(&HSTRING::from(name)).expect("attribute");
        assert_eq!(attribute("launch"), "flair:notice/42");
        assert_eq!(attribute("activationType"), "protocol");
    }
}
