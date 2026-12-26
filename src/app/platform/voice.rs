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
/// How many levels a second has.
pub const RATE: usize = 60;
/// Gets each level, the peak in dB, which is -inf for digital silence.
type Heard = Box<dyn Fn(f32) + Send + Sync>;

/// The level goes to a second output, so the MP3 is the same as without it. FFmpeg's pulse input
/// always delivers 48 kHz.
#[cfg(all(target_os = "linux", not(test)))]
const LEVEL: &str = "asetnsamples=n=800:p=0,\
    astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=Peak_level,\
    ametadata=mode=print:key=lavfi.astats.Overall.Peak_level:file=pipe\\\\:2:direct=1";

/// The level in a line of the recorder's stderr, which also has the errors of its programs.
#[cfg(target_os = "linux")]
fn peak(line: &[u8]) -> Option<f32> {
    let level = line.strip_prefix(b"lavfi.astats.Overall.Peak_level=")?;
    let level: f32 = std::str::from_utf8(level).ok()?.trim_end().parse().ok()?;
    (!level.is_nan()).then_some(level)
}

/// Records with `program`, which takes the arguments of FFmpeg and becomes it.
#[cfg(all(target_os = "linux", not(test)))]
pub fn start(program: &str, finished: Finished, heard: Heard) -> std::io::Result<Recorder> {
    use std::{process::Stdio, time::Duration};
    use tokio::{
        io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
        process::Command,
        sync::oneshot,
        time::timeout,
    };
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
            // 20 ms, so that the levels come evenly.
            "-fragment_size",
            "3840",
            "-i",
            "default",
        ])
        .args([
            "-ac", "1", "-ar", "24000", "-b:a", "48k", "-f", "mp3", "pipe:1",
        ])
        .args(["-af", LEVEL, "-f", "null", "-"])
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().expect("piped stdin");
    let mut lines = BufReader::new(child.stderr.take().expect("piped stderr")).split(b'\n');
    // Reads on until the recorder has ended, so it never waits for us.
    runtime.spawn(async move {
        while let Ok(Some(line)) = lines.next_segment().await {
            if let Some(peak) = peak(&line) {
                heard(peak);
            }
        }
    });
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

/// Hears one level. The program "broken" ends by itself. At the end, "empty" has nothing to hand
/// over and "slow" never does.
#[cfg(test)]
pub fn start(program: &str, finished: Finished, heard: Heard) -> std::io::Result<Recorder> {
    heard(-20.);
    if program == "broken" {
        finished(None);
        return Ok(Recorder(Box::new(|| ())));
    }
    let program = program.to_owned();
    Ok(Recorder(Box::new(move || match program.as_str() {
        "slow" => {}
        "empty" => finished(None),
        _ => finished(Some(b"ID3 test fixture".to_vec())),
    })))
}

#[cfg(all(not(target_os = "linux"), not(test)))]
pub fn start(_: &str, _: Finished, _: Heard) -> std::io::Result<Recorder> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn only_lines_with_a_level_count() {
    let level = |value: &str| peak(format!("lavfi.astats.Overall.Peak_level={value}").as_bytes());
    assert_eq!(level("-25.577988"), Some(-25.577988));
    assert_eq!(level("-inf"), Some(f32::NEG_INFINITY));
    assert_eq!([level("nan"), level("")], [None; 2]);
    for other in [
        "frame:0    pts:0       pts_time:0",
        "default: Input/output error",
    ] {
        assert_eq!(peak(other.as_bytes()), None);
    }
}
