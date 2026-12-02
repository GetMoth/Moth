//! Windows: the game Moth starts goes into a Job Object, so "is anything of the game still running"
//! asks the job, not a parent chain that breaks when a launcher stub exits. Other systems have no job
//! and answer `None`. See src-tauri/README.md "Following a launched game".

use std::collections::HashSet;

/// The process ids named in a job's process list: the first `listed` entries of `ids`.
pub fn pids_from_list(listed: usize, ids: &[usize]) -> HashSet<u32> {
    ids.iter().take(listed).filter_map(|id| u32::try_from(*id).ok()).collect()
}

#[cfg(windows)]
pub use imp::Job;

#[cfg(not(windows))]
#[derive(Debug)]
pub struct Job;

#[cfg(not(windows))]
impl Job {
    pub fn member_pids(&self) -> Option<HashSet<u32>> {
        None
    }
}

/// Puts a freshly started child into its own job. `None` when the system has no jobs or refuses.
#[cfg(windows)]
pub fn assign(child: &std::process::Child) -> Option<std::sync::Arc<Job>> {
    imp::Job::around(child).map(std::sync::Arc::new)
}

#[cfg(not(windows))]
pub fn assign(_: &std::process::Child) -> Option<std::sync::Arc<Job>> {
    None
}

#[cfg(windows)]
mod imp {
    use std::collections::HashSet;
    use std::os::windows::io::AsRawHandle;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicProcessIdList, QueryInformationJobObject};

    const SLOTS: usize = 512;
    const HEADER_BYTES: usize = 8;

    #[derive(Debug)]
    pub struct Job(HANDLE);

    // SAFETY: a job handle is a plain kernel handle, usable from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub fn around(child: &std::process::Child) -> Option<Job> {
            // SAFETY: null attributes and name are allowed; the handle is owned by the returned Job.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return None;
            }
            let job = Job(handle);
            // SAFETY: both handles are valid; the child's handle lives as long as `child`.
            let ok = unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle() as HANDLE) } != 0;
            ok.then_some(job)
        }

        pub fn member_pids(&self) -> Option<HashSet<u32>> {
            let mut buffer = vec![0u64; 1 + SLOTS];
            let bytes = (buffer.len() * 8) as u32;
            // SAFETY: the buffer is writable for `bytes` bytes and 8-byte aligned.
            let ok = unsafe { QueryInformationJobObject(self.0, JobObjectBasicProcessIdList, buffer.as_mut_ptr().cast(), bytes, std::ptr::null_mut()) } != 0;
            let base = buffer.as_ptr().cast::<u8>();
            // SAFETY: the header (two u32) is inside the buffer.
            let listed = unsafe { std::ptr::read_unaligned(base.add(4).cast::<u32>()) } as usize;
            if !ok && listed == 0 {
                return None;
            }
            let listed = listed.min(SLOTS);
            let ids: Vec<usize> = (0..listed)
                .map(|i| {
                    // SAFETY: entry i lies inside the buffer because listed <= SLOTS.
                    unsafe { std::ptr::read_unaligned(base.add(HEADER_BYTES + i * std::mem::size_of::<usize>()).cast::<usize>()) }
                })
                .collect();
            Some(super::pids_from_list(listed, &ids))
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is owned and closed once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_list_keeps_only_the_listed_entries() {
        assert_eq!(pids_from_list(2, &[10, 20, 30]), HashSet::from([10, 20]));
        assert!(pids_from_list(0, &[10]).is_empty());
        assert_eq!(pids_from_list(5, &[7]), HashSet::from([7]));
    }

    #[test]
    fn off_windows_there_is_no_job() {
        #[cfg(not(windows))]
        assert!(Job.member_pids().is_none());
    }
}
