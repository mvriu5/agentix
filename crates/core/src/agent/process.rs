//! Child processes that never outlive the run they belong to.

use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// All processes of one run, including those the CLI starts itself.
pub struct Tree {
    stopped: AtomicBool,
    finished: AtomicBool,
    group: Group,
}

impl Tree {
    pub fn new() -> io::Result<Tree> {
        Ok(Tree {
            stopped: AtomicBool::new(false),
            finished: AtomicBool::new(false),
            group: Group::new()?,
        })
    }

    /// Starts a child without a console window and with piped output.
    pub fn spawn(&self, command: &mut Command) -> io::Result<Child> {
        Group::prepare(command);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Err(error) = self.group.add(&child) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        // `stop` may have run just before the child was added.
        if self.stopped() {
            self.group.kill();
        }
        Ok(child)
    }

    /// Kills everything, unless the reply is complete and the CLI is only saving its session.
    pub fn stop(&self) {
        if !self.finished.load(Ordering::SeqCst) {
            self.stopped.store(true, Ordering::SeqCst);
            self.group.kill();
        }
    }

    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    pub fn finish(&self) {
        self.finished.store(true, Ordering::SeqCst);
    }

    /// Lets the child exit by itself for a while, then kills what is left.
    pub fn close(&self, child: &mut Child, grace: Duration) {
        drop(child.stdin.take());
        wait(child, grace);
        self.group.kill();
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn wait(child: &mut Child, limit: Duration) -> bool {
    let start = Instant::now();
    while matches!(child.try_wait(), Ok(None)) {
        if start.elapsed() >= limit {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Reads a pipe on its own thread, so that the child never blocks on it. Keeps the end.
pub fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<String> {
    const KEEP: usize = 64 * 1024;
    thread::spawn(move || {
        let mut all = Vec::new();
        let mut chunk = [0; 4096];
        while let Ok(n @ 1..) = pipe.read(&mut chunk) {
            all.extend_from_slice(&chunk[..n]);
            if all.len() > 2 * KEEP {
                all.drain(..all.len() - KEEP);
            }
        }
        String::from_utf8_lossy(&all).into_owned()
    })
}

/// Runs a short command and returns its exit success, stdout and stderr.
pub fn capture(command: &mut Command, limit: Duration) -> io::Result<(bool, String, String)> {
    capture_request(command, limit, b"")
}

/// One small control message followed by EOF, without an interactive session.
pub fn capture_request(
    command: &mut Command,
    limit: Duration,
    request: &[u8],
) -> io::Result<(bool, String, String)> {
    let tree = Tree::new()?;
    let mut child = tree.spawn(command)?;
    let out = child.stdout.take().map(drain);
    let err = child.stderr.take().map(drain);
    if let Some(mut stdin) = child.stdin.take()
        && let Err(error) = stdin.write_all(request)
    {
        tree.close(&mut child, Duration::ZERO);
        return Err(error);
    }
    let in_time = wait(&mut child, limit);
    tree.close(&mut child, Duration::ZERO);
    if !in_time {
        return Err(io::ErrorKind::TimedOut.into());
    }
    let text = |reader: Option<thread::JoinHandle<String>>| {
        reader
            .and_then(|reader| reader.join().ok())
            .unwrap_or_default()
    };
    Ok((child.wait()?.success(), text(out), text(err)))
}

#[cfg(windows)]
use windows::Group;

#[cfg(windows)]
mod windows {
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};
    use windows_sys::Win32::System::JobObjects::*;
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    /// A job object. Windows also kills its processes if Agentix itself dies.
    pub struct Group(OwnedHandle);

    impl Group {
        pub fn new() -> io::Result<Group> {
            // SAFETY: an unnamed job, owned by the returned handle.
            let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if raw.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: `raw` was just created and has no other owner.
            let job = unsafe { OwnedHandle::from_raw_handle(raw) };
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: `limits` matches the information class and lives through the call.
            let ok = unsafe {
                SetInformationJobObject(
                    raw,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of_val(&limits) as u32,
                )
            };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(Group(job))
            }
        }

        pub fn prepare(command: &mut Command) {
            command.creation_flags(CREATE_NO_WINDOW);
        }

        pub fn add(&self, child: &Child) -> io::Result<()> {
            // SAFETY: both handles are open for the duration of the call.
            let ok =
                unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }

        pub fn kill(&self) {
            // SAFETY: the job handle is open.
            unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) };
        }
    }
}

#[cfg(unix)]
use unix::Group;

#[cfg(unix)]
mod unix {
    use std::io;
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};
    use std::sync::Mutex;

    /// The process group of the latest child.
    pub struct Group(Mutex<Option<u32>>);

    impl Group {
        pub fn new() -> io::Result<Group> {
            Ok(Group(Mutex::new(None)))
        }

        pub fn prepare(command: &mut Command) {
            command.process_group(0);
        }

        pub fn add(&self, child: &Child) -> io::Result<()> {
            *self.0.lock().unwrap() = Some(child.id());
            Ok(())
        }

        pub fn kill(&self) {
            // Taken, because the id can be reused once the child was waited for.
            if let Some(id) = self.0.lock().unwrap().take() {
                let _ = Command::new("/bin/kill")
                    .args(["-KILL", "--", &format!("-{id}")])
                    .output();
            }
        }
    }
}
