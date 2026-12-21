//! Windows: the agent runs inside a Job Object, which ends with all its
//! processes when Freeboard closes it, even if Freeboard crashes.

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation, JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject, TerminateJobObject,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken, OpenThread, ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED, THREAD_SUSPEND_RESUME};

/// Suspended until it is in the job, so it cannot start anything outside it.
pub fn prepare(cmd: &mut tokio::process::Command) {
    cmd.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
}

pub struct Tree {
    root: u32,
    job: HANDLE,
}
// SAFETY: a job handle may be used from any thread.
unsafe impl Send for Tree {}

impl Tree {
    pub fn adopt(child: &tokio::process::Child) -> std::io::Result<Tree> {
        let (Some(root), Some(handle)) = (child.id(), child.raw_handle()) else { return Err(std::io::Error::other("the agent ended at once")) };
        // SAFETY: valid handles and correctly sized structures; `Tree` owns the job.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let t = Tree { root, job };
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(job, JobObjectExtendedLimitInformation, &info as *const _ as *const _, std::mem::size_of_val(&info) as u32) == 0 || AssignProcessToJobObject(job, handle as HANDLE) == 0 || !resume(root) {
                return Err(std::io::Error::last_os_error());
            }
            Ok(t)
        }
    }
    pub fn pid(&self) -> u32 {
        self.root
    }
    /// The job already ends with Freeboard; nothing to clean up later.
    pub fn started(&self) -> Option<u64> {
        None
    }
    pub fn refresh(&mut self) {}
    /// Windows has no polite signal for a program without a window.
    pub fn terminate(&mut self) {
        self.kill();
    }
    pub fn kill(&mut self) {
        // SAFETY: we own the job.
        unsafe {
            TerminateJobObject(self.job, 1);
        }
    }
    pub fn alive(&mut self) -> bool {
        // SAFETY: valid out-structure.
        unsafe {
            let mut i: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
            QueryInformationJobObject(self.job, JobObjectBasicAccountingInformation, &mut i as *mut _ as *mut _, std::mem::size_of_val(&i) as u32, std::ptr::null_mut()) != 0 && i.ActiveProcesses > 0
        }
    }
    pub fn sweep(&mut self) {
        self.kill();
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        // SAFETY: closed once; closing ends whatever is still inside.
        unsafe {
            CloseHandle(self.job);
        }
    }
}

/// Resume the threads of a process created suspended (it has one).
fn resume(pid: u32) -> bool {
    // SAFETY: standard toolhelp walk; every handle is closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut e: THREADENTRY32 = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let (mut more, mut ok) = (Thread32First(snap, &mut e), false);
        while more != 0 {
            if e.th32OwnerProcessID == pid {
                let t = OpenThread(THREAD_SUSPEND_RESUME, 0, e.th32ThreadID);
                if !t.is_null() {
                    ok |= ResumeThread(t) != u32::MAX;
                    CloseHandle(t);
                }
            }
            more = Thread32Next(snap, &mut e);
        }
        CloseHandle(snap);
        ok
    }
}

pub fn kill_leftover(_pid: u32, _started: u64) -> bool {
    false
}

pub fn elevated() -> bool {
    // SAFETY: valid out-pointers; the token is closed.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut e: TOKEN_ELEVATION = std::mem::zeroed();
        let mut len = 0;
        let ok = GetTokenInformation(token, TokenElevation, &mut e as *mut _ as *mut _, std::mem::size_of_val(&e) as u32, &mut len);
        CloseHandle(token);
        ok != 0 && e.TokenIsElevated != 0
    }
}

pub fn on_battery() -> bool {
    // SAFETY: valid out-pointer.
    unsafe {
        let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut s) != 0 && s.ACLineStatus == 0
    }
}
