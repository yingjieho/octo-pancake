//! Keeps macOS from sleeping or slowing the app down while a test runs.
#[cfg(target_os = "macos")]
mod mac {
    use objc2_foundation::{NSActivityOptions, NSObjectProtocol, NSProcessInfo, NSString};

    pub struct Awake(objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn NSObjectProtocol>>);

    // SAFETY: the token is only handed back to NSProcessInfo, whose activity calls work from any thread.
    unsafe impl Send for Awake {}

    impl Awake {
        pub fn start() -> Self {
            let reason = NSString::from_str("Running a load test");
            Awake(NSProcessInfo::processInfo().beginActivityWithOptions_reason(NSActivityOptions::UserInitiated, &reason))
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            // SAFETY: the token came from beginActivityWithOptions_reason and is ended once.
            unsafe { NSProcessInfo::processInfo().endActivity(&self.0) }
        }
    }
}
#[cfg(target_os = "macos")]
pub use mac::Awake;

#[cfg(not(target_os = "macos"))]
pub struct Awake;
#[cfg(not(target_os = "macos"))]
impl Awake {
    pub fn start() -> Self {
        Awake
    }
}
