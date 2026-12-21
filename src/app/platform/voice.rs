//! The recorder never writes the microphone to the filesystem.
pub const SUPPORTED: bool = cfg!(target_os = "linux");

pub struct Recorder(Option<Box<dyn FnOnce() + Send + Sync>>);

impl Drop for Recorder {
    fn drop(&mut self) {
        self.0.take().expect("recorder stopped once")();
    }
}

type Finished = Box<dyn FnOnce(Option<Vec<u8>>) + Send + Sync>;

#[cfg(all(target_os = "linux", not(test)))]
pub fn start(finished: Finished) -> std::io::Result<Recorder> {
    use std::{
        io::Write,
        os::unix::process::CommandExt,
        process::{Command, Stdio},
    };
    let mut command = Command::new("ffmpeg");
    // Rex can exit without running destructors. Never leave its microphone on.
    // SAFETY: the child only asks the kernel for a parent-death signal before exec.
    unsafe {
        command.pre_exec(|| {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = command
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "pulse",
            "-i",
            "default",
        ])
        .args([
            "-ac", "1", "-ar", "24000", "-b:a", "48k", "-f", "mp3", "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().expect("piped stdin");
    std::thread::spawn(move || {
        let bytes = child
            .wait_with_output()
            .ok()
            .filter(|o| o.status.success() && !o.stdout.is_empty())
            .map(|o| o.stdout);
        finished(bytes);
    });
    Ok(Recorder(Some(Box::new(move || {
        let _ = input.write_all(b"q\n");
    }))))
}

#[cfg(test)]
pub fn start(finished: Finished) -> std::io::Result<Recorder> {
    Ok(Recorder(Some(Box::new(move || {
        finished(Some(b"ID3 test fixture".to_vec()))
    }))))
}

#[cfg(all(not(target_os = "linux"), not(test)))]
pub fn start(_: Finished) -> std::io::Result<Recorder> {
    Err(std::io::ErrorKind::Unsupported.into())
}
