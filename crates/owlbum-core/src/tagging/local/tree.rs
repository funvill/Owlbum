//! A Local program command and everything it starts, stopped together
//! (docs/07-tagging.md, "Local program", the time limit). A wrapper (a
//! `.cmd` file, a shell script, `python script.py`) may start other
//! programs; killing only the program Owlbum started would leave those
//! running.
//!
//! - **Windows**: the program is put in a Job Object that kills every
//!   process in it when the job is closed. Its children join the job by
//!   themselves. The program is put in the job just after it starts, so a
//!   child it starts in that first instant could escape; that window is
//!   accepted.
//! - **Linux**: the program starts in a process group of its own, and the
//!   whole group is sent `SIGKILL`.
//!
//! When the tree cannot be set up (the job will not open), the program
//! alone is killed, as before.

use std::process::{Child, Command};

/// The processes of one run.
pub(super) struct Tree {
    #[cfg(windows)]
    job: Option<job::Job>,
    #[cfg(unix)]
    group: Option<i32>,
    /// Already stopped: nothing more to kill.
    stopped: bool,
}

impl Tree {
    /// Sets `cmd` up to start in a group of its own, before it is spawned.
    pub(super) fn prepare(cmd: &mut Command) {
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            cmd.process_group(0);
        }
        #[cfg(not(unix))]
        let _ = cmd;
    }

    /// The tree of `child`, just spawned from a command [`prepare`]d.
    ///
    /// [`prepare`]: Tree::prepare
    pub(super) fn of(child: &Child) -> Self {
        Self {
            #[cfg(windows)]
            job: job::Job::holding(child),
            // The group's id is its first process's id.
            #[cfg(unix)]
            group: i32::try_from(child.id()).ok(),
            stopped: false,
        }
    }

    /// Kills the program and everything it started, and waits for the
    /// program. Called while the program has not been waited for, so its
    /// id cannot have been given to another process.
    pub(super) fn kill(&mut self, child: &mut Child) {
        self.stop();
        let _ = child.kill();
        let _ = child.wait();
    }

    /// Kills every process of the tree.
    fn stop(&mut self) {
        if std::mem::replace(&mut self.stopped, true) {
            return;
        }
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.terminate();
        }
        #[cfg(unix)]
        if let Some(group) = self.group {
            group::kill(group);
        }
    }
}

impl Drop for Tree {
    /// Whatever the program left running when the run ends is stopped too.
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod job {
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };

    /// A Job Object that kills its processes when it is closed.
    pub(super) struct Job(HANDLE);

    impl Job {
        /// A new job holding `child`, or `None` when that fails.
        pub(super) fn holding(child: &Child) -> Option<Self> {
            // SAFETY: plain calls; `info` lives across the call that reads
            // it, the child's handle is valid while `child` is borrowed, and
            // the job's handle is owned by `Job` and closed once, in `Drop`.
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return None;
                }
                let job = Job(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let size = u32::try_from(std::mem::size_of_val(&info)).ok()?;
                if SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    std::ptr::from_ref(&info).cast(),
                    size,
                ) == 0
                {
                    return None;
                }
                if AssignProcessToJobObject(job.0, child.as_raw_handle()) == 0 {
                    return None;
                }
                Some(job)
            }
        }

        /// Kills every process in the job.
        pub(super) fn terminate(&self) {
            // SAFETY: the handle is open until `Drop`.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is open and closed only here. Closing it
            // kills anything still in the job.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(unix)]
#[allow(unsafe_code)]
mod group {
    /// Sends `SIGKILL` to every process of group `group`.
    pub(super) fn kill(group: i32) {
        if group <= 1 {
            return;
        }
        // SAFETY: a plain system call with no pointers.
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
    }
}
