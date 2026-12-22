//! Programs that run as children of the app, without a window of their own.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A command without the console window Windows would flash for it.
pub(crate) fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// The same for one that works for long: the other programs go first.
pub(crate) fn background(program: &Path) -> Command {
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    command
}

/// A child process with all it starts. They end when this is dropped, also when Media Desk crashes.
pub(crate) struct Family(OwnedHandle);

impl Family {
    /// Takes in the process with this handle, if it still runs.
    pub(crate) fn of(process: Option<RawHandle>) -> windows::core::Result<Self> {
        let process = process.ok_or_else(windows::core::Error::from_thread)?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: the handles are open, and `limits` is what this class of information takes.
        unsafe {
            let job = Family(OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0));
            SetInformationJobObject(
                job.handle(),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                size_of_val(&limits) as u32,
            )?;
            AssignProcessToJobObject(job.handle(), HANDLE(process))?;
            Ok(job)
        }
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    /// Ends them all now.
    pub(crate) fn end(&self) {
        // SAFETY: the handle is open while `self` lives.
        let _ = unsafe { TerminateJobObject(self.handle(), 1) };
    }
}
