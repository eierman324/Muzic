//! Kindprozesse (Deno, cloudflared …) dürfen die App nicht überleben, auch
//! nicht nach einem Absturz. Unter Windows hängen sie deshalb an einem
//! Job-Objekt, das beim Prozessende alle Mitglieder beendet. Unter macOS/Linux
//! reicht `kill_on_drop` beim normalen Beenden.

use tokio::process::Child;

#[cfg(windows)]
mod job {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    struct Job(HANDLE);
    // Das Handle wird nur gelesen und lebt bis zum Prozessende.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    fn job() -> Option<HANDLE> {
        static JOB: OnceLock<Option<Job>> = OnceLock::new();
        JOB.get_or_init(|| unsafe {
            let h = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if h.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            (ok != 0).then_some(Job(h))
        })
        .as_ref()
        .map(|j| j.0)
    }

    pub fn assign(child: &tokio::process::Child) {
        if let (Some(j), Some(h)) = (job(), child.raw_handle()) {
            unsafe {
                AssignProcessToJobObject(j, h as HANDLE);
            }
        }
    }
}

/// Bindet den Prozess an die Lebensdauer der App.
pub fn tie_to_app(child: &Child) {
    #[cfg(windows)]
    job::assign(child);
    #[cfg(not(windows))]
    let _ = child;
}
