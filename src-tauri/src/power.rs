//! Cross-platform RAII guard to prevent system idle sleep during long scans or cleanups.
//! Automatically releases the OS power assertion when dropped (on completion, cancel, or panic).

#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::process::{Child, Command, Stdio};

pub struct AwakeGuard {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    child: Option<Child>,
    active: bool,
}

impl AwakeGuard {
    pub fn acquire(reason: &str) -> Self {
        #[cfg(target_os = "macos")]
        {
            let _ = reason;
            let pid = std::process::id().to_string();
            // -i: prevent system idle sleep
            // -d: prevent display sleep
            // -m: prevent disk idle sleep (important for external USB/SD drives)
            // -w <pid>: automatically exit if VisualCleanup terminates unexpectedly
            let child = Command::new("/usr/bin/caffeinate")
                .args(["-i", "-d", "-m", "-w", &pid])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok();
            let active = child.is_some();
            return Self { child, active };
        }

        #[cfg(target_os = "windows")]
        {
            let _ = reason;
            const ES_CONTINUOUS: u32 = 0x8000_0000;
            const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
            const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;
            extern "system" {
                fn SetThreadExecutionState(es_flags: u32) -> u32;
            }
            let prev = unsafe {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED)
            };
            return Self { active: prev != 0 };
        }

        #[cfg(target_os = "linux")]
        {
            let child = Command::new("systemd-inhibit")
                .args([
                    "--what=idle",
                    "--who=VisualCleanup",
                    &format!("--why={reason}"),
                    "--mode=block",
                    "cat",
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok();
            let active = child.is_some();
            return Self { child, active };
        }

        #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
        {
            let _ = reason;
            Self { active: false }
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }
}

impl Drop for AwakeGuard {
    fn drop(&mut self) {
        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            if let Some(mut child) = self.child.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }

        #[cfg(target_os = "windows")]
        {
            const ES_CONTINUOUS: u32 = 0x8000_0000;
            extern "system" {
                fn SetThreadExecutionState(es_flags: u32) -> u32;
            }
            unsafe {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        }
    }
}
