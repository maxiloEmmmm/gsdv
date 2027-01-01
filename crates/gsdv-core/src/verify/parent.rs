//! The process that started `gsdv verify run`, for a run that has to end with it.
//!
//! Linux sends the signal of `PR_SET_PDEATHSIG` when the *thread* that started the child ends. An
//! agent program starts its commands on a pool of threads and lets some of them go while it works
//! on, which would stop a run of half an hour for nothing. So the run takes the signal off and
//! looks for the end of the process itself.

/// A parent that wants its children to end with it.
pub(super) struct Parent {
    /// Its process id, e.g. 812.
    pub(super) pid: i32,
}

impl Parent {
    /// Take over the wish of the parent, when it has it.
    /// Example: started with `PR_SET_PDEATHSIG` SIGTERM by 812 -> Some(812), the signal is off;
    /// started by a shell, also with nohup -> None.
    #[cfg(target_os = "linux")]
    pub(super) fn take_over() -> Option<Self> {
        let mut signal: libc::c_int = 0;
        // SAFETY: the kernel writes one int into `signal`; getppid has no arguments.
        let pid = unsafe {
            if libc::prctl(libc::PR_GET_PDEATHSIG, &mut signal) != 0 || signal == 0 {
                return None;
            }
            libc::getppid()
        };
        // SAFETY: plain integers; 0 takes the signal off.
        unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, 0) };
        Some(Self { pid })
    }

    /// Elsewhere there is no such signal. Example: macOS -> None.
    #[cfg(not(target_os = "linux"))]
    pub(super) fn take_over() -> Option<Self> {
        None
    }

    /// Whether it has ended: the kernel then gives its children another parent.
    /// Example: 812 was killed -> true; one of its threads ended -> false.
    pub(super) fn gone(&self) -> bool {
        #[cfg(unix)]
        // SAFETY: no arguments, cannot fail.
        return unsafe { libc::getppid() } != self.pid;
        #[cfg(not(unix))]
        false
    }
}
