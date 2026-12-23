//! The recorder never writes the microphone to the filesystem.
pub const SUPPORTED: bool = cfg!(target_os = "linux");

/// Dropping this cancels capture. Only an explicit finish may return audio.
pub struct Recorder(Box<dyn FnOnce() + Send + Sync>);

impl Recorder {
    pub fn finish(self) {
        (self.0)();
    }
}

type Finished = Box<dyn FnOnce(Option<Vec<u8>>) + Send + Sync>;

/// Records with `program`, which takes the arguments of FFmpeg and becomes it.
#[cfg(all(target_os = "linux", not(test)))]
pub fn start(program: &str, finished: Finished) -> std::io::Result<Recorder> {
    use std::{process::Stdio, time::Duration};
    use tokio::{io::AsyncWriteExt, process::Command, sync::oneshot, time::timeout};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let guard = runtime.enter();
    let mut command = Command::new(program);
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
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().expect("piped stdin");
    drop(guard);
    let (finish, stop) = oneshot::channel::<()>();
    std::thread::Builder::new()
        .name("voice-note".into())
        .spawn(move || {
            let bytes = runtime.block_on(async {
                let output = child.wait_with_output();
                tokio::pin!(output);
                // A stalled input can leave FFmpeg blocked in a read even after q.
                // Dropping the output future kills this child on cancel or timeout.
                tokio::select! {
                    _ = &mut output => return None,
                    result = stop => result.ok()?,
                }
                input.write_all(b"q\n").await.ok()?;
                let output = timeout(Duration::from_secs(2), output).await.ok()?.ok()?;
                (output.status.success() && !output.stdout.is_empty()).then_some(output.stdout)
            });
            finished(bytes);
        })?;
    Ok(Recorder(Box::new(move || {
        let _ = finish.send(());
    })))
}

#[cfg(test)]
pub fn start(_: &str, finished: Finished) -> std::io::Result<Recorder> {
    Ok(Recorder(Box::new(move || {
        finished(Some(b"ID3 test fixture".to_vec()))
    })))
}

#[cfg(all(not(target_os = "linux"), not(test)))]
pub fn start(_: &str, _: Finished) -> std::io::Result<Recorder> {
    Err(std::io::ErrorKind::Unsupported.into())
}
