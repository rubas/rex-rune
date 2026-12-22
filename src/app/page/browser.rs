//! The browser that draws our pages: one without a window for all of them, in a profile of its own.
//! It speaks through a pipe that nothing else can open, finds no way to the network, and ends with
//! us or once no page is left.
use super::tab::{self, Answer, Tab};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

pub(super) struct Browser {
    pipe: Arc<Pipe>,
}

/// The way into the browser, which its pages share.
pub(super) struct Pipe {
    to: flume::Sender<Option<String>>,
    next: AtomicU64,
    asked: Mutex<HashMap<u64, Asked>>,
    tabs: Mutex<Vec<Arc<Tab>>>,
    over: AtomicBool,
    /// The screen has more pixels than points.
    fine: bool,
    /// The graphics card draws, so a page can move at all of the screen's pixels.
    quick: AtomicBool,
}

/// What an answer of the browser is about.
pub(super) enum Asked {
    Graphics,
    /// The storage of a page of its own.
    Context(Arc<Tab>),
    Opened(Arc<Tab>),
    Page(Arc<Tab>, Answer),
}

impl Browser {
    pub fn start(fine: bool) -> Self {
        let (to, orders) = flume::unbounded();
        let pipe = Arc::new(Pipe {
            to,
            next: AtomicU64::new(1),
            asked: Mutex::default(),
            tabs: Mutex::default(),
            over: AtomicBool::new(false),
            fine,
            quick: AtomicBool::new(true),
        });
        // A page waits until we are ready for its first request.
        pipe.send(
            None,
            "Target.setAutoAttach",
            json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true,
                "filter": [{"type": "page"}]}),
        );
        if fine {
            pipe.ask(Asked::Graphics, None, "SystemInfo.getInfo", json!({}));
        }
        let reading = pipe.clone();
        // A thread that can't start leaves the pages empty, and he goes on to the terminal.
        let _ = std::thread::Builder::new()
            .name("page-browser".into())
            .spawn(move || {
                if let Err(why) = run(&reading, orders) {
                    reading.end(&why.to_string());
                }
            });
        Self { pipe }
    }

    /// Whether its pages can move at more than one pixel a point.
    pub fn is_fine(&self) -> bool {
        self.pipe.fine
    }

    pub fn is_over(&self) -> bool {
        self.pipe.over.load(Ordering::Relaxed)
    }

    pub fn pipe(&self) -> &Arc<Pipe> {
        &self.pipe
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.pipe.to.send(None);
    }
}

pub(super) fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().expect("no thread of a page panics")
}

pub(super) fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_owned()
}

/// The same without a copy, for a picture.
pub(super) fn taken(value: &mut Value, name: &str) -> String {
    match value[name].take() {
        Value::String(text) => text,
        _ => String::new(),
    }
}

impl Pipe {
    pub fn send(&self, session: Option<&str>, method: &str, params: Value) {
        self.order(self.number(), session, method, params);
    }

    pub fn ask(&self, asked: Asked, session: Option<&str>, method: &str, params: Value) {
        let id = self.number();
        lock(&self.asked).insert(id, asked);
        self.order(id, session, method, params);
    }

    fn number(&self) -> u64 {
        self.next.fetch_add(1, Ordering::Relaxed)
    }

    fn order(&self, id: u64, session: Option<&str>, method: &str, params: Value) {
        let mut message = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }
        let _ = self.to.send(Some(message.to_string()));
    }

    /// How many pixels a point of a moving page has.
    pub fn moving(&self, scale: f32) -> f32 {
        if self.fine && self.quick.load(Ordering::Relaxed) {
            scale
        } else {
            1.
        }
    }

    /// Opens an empty page, with storage that no other page sees.
    pub fn open(&self, tab: &Arc<Tab>) {
        lock(&self.tabs).push(tab.clone());
        let asked = Asked::Context(tab.clone());
        self.ask(asked, None, "Target.createBrowserContext", json!({}));
        // It ended before the page was there to hear of it.
        if self.over.load(Ordering::Relaxed) {
            self.end("The browser closed.");
        }
    }

    pub fn forget(&self, tab: &Arc<Tab>) {
        lock(&self.tabs).retain(|other| !Arc::ptr_eq(other, tab));
    }

    fn end(&self, why: &str) {
        self.over.store(true, Ordering::Relaxed);
        lock(&self.asked).clear();
        for tab in std::mem::take(&mut *lock(&self.tabs)) {
            tab.end(why);
        }
    }

    fn told(&self, mut message: Value) {
        if let Some(id) = message["id"].as_u64() {
            let asked = lock(&self.asked).remove(&id);
            if let Some(asked) = asked {
                self.answered(asked, message);
            }
            return;
        }
        let params = message["params"].take();
        let method = message["method"].as_str().unwrap_or_default();
        if method == "Target.attachedToTarget" {
            return self.attached(&params);
        }
        let Some(session) = message["sessionId"].as_str() else {
            return;
        };
        let mut tabs = lock(&self.tabs).clone().into_iter();
        if let Some(tab) = tabs.find(|tab| tab.is(session)) {
            tab.told(method, params);
        }
    }

    fn answered(&self, asked: Asked, mut message: Value) {
        let (result, refused) = (message["result"].take(), message.get("error").is_some());
        match asked {
            Asked::Graphics => {
                let gpu = &result["gpu"];
                let name = text(&gpu["auxAttributes"], "glRenderer");
                let card = gpu["featureStatus"]["gpu_compositing"] == "enabled"
                    && !["llvmpipe", "softpipe", "SwiftShader"]
                        .iter()
                        .any(|software| name.contains(software));
                if !card {
                    self.quick.store(false, Ordering::Relaxed);
                    lock(&self.tabs).iter().for_each(|tab| tab.draw_again());
                }
            }
            Asked::Context(tab) | Asked::Opened(tab) if refused => {
                tab.end("The browser couldn't open the page.");
            }
            Asked::Context(tab) => tab.create(text(&result, "browserContextId")),
            Asked::Opened(_) => {}
            Asked::Page(tab, answer) => tab.answered(answer, result),
        }
    }

    fn attached(&self, params: &Value) {
        let (session, info) = (text(params, "sessionId"), &params["targetInfo"]);
        let (context, target) = (text(info, "browserContextId"), text(info, "targetId"));
        let mut tabs = lock(&self.tabs).clone().into_iter();
        if tabs.any(|tab| tab.attach(&context, &session, &target)) {
            return;
        }
        // A page opened a window of its own. The page stands still until that runs, so it runs
        // with nothing to load, and closes.
        let session = Some(session.as_str());
        self.send(session, "Fetch.enable", tab::every_request());
        self.send(session, "Runtime.runIfWaitingForDebugger", json!({}));
        self.send(None, "Target.closeTarget", json!({"targetId": target}));
    }
}

fn run(pipe: &Pipe, orders: flume::Receiver<Option<String>>) -> Result<()> {
    let profile = rex_rune::platform::dirs::scratch("rex-rune-page-")?;
    let mut child = launch(profile.path(), pipe.fine)?;
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (stdin, stdout) = pipes.context("The browser has no pipes.")?;
    std::thread::Builder::new()
        .name("page-orders".into())
        .spawn(move || feed(child, stdin, orders, profile))?;
    let mut from = BufReader::with_capacity(1 << 16, stdout);
    loop {
        let mut message = Vec::new();
        from.read_until(0, &mut message)?;
        ensure!(message.pop() == Some(0), "The browser closed.");
        // A page can put half a character into a message, which is no JSON then.
        if let Ok(message) = serde_json::from_slice(&message) {
            pipe.told(message);
        }
    }
}

/// The browsers we can use, the quickest to start first.
fn find() -> Result<PathBuf> {
    let names = [
        "chrome-headless-shell",
        "chromium",
        "chromium-browser",
        "google-chrome-stable",
        "google-chrome",
        "microsoft-edge-stable",
        "brave-browser",
        "brave",
    ];
    let folders = std::env::var_os("PATH").unwrap_or_default();
    let folders: Vec<PathBuf> = std::env::split_paths(&folders).collect();
    let on_path = names
        .iter()
        .flat_map(|name| folders.iter().map(move |folder| folder.join(name)));
    let applications = [
        "Google Chrome",
        "Chromium",
        "Microsoft Edge",
        "Brave Browser",
    ]
    .map(|name| Path::new("/Applications").join(format!("{name}.app/Contents/MacOS/{name}")));
    on_path
        .chain(applications)
        .find(|path| path.is_file())
        .context("This page needs Chromium or Chrome on this machine.")
}

fn launch(profile: &Path, fine: bool) -> Result<Child> {
    // It reads the pipe as its files 3 and 4. The shell stays, so the profile goes also when we
    // end first.
    let mut command = Command::new("/bin/sh");
    command
        .args([
            "-c",
            r#""$@" 3<&0 4>&1 </dev/null >/dev/null 2>&1; rm -rf -- "$0""#,
        ])
        .arg(profile)
        .arg(find()?)
        .args([
            "--headless=new",
            "--remote-debugging-pipe",
            "--no-startup-window",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-extensions",
            "--disable-sync",
            "--hide-scrollbars",
            "--mute-audio",
            // Requests are answered one by one, and what gets past that, such as a WebSocket or
            // a call, finds a way out that leads nowhere. A system that starts its browser
            // with flags of its own can switch the first off, and no name is found then.
            "--proxy-server=http://127.0.0.1:9",
            "--proxy-bypass-list=<-loopback>",
            "--host-resolver-rules=MAP * ~NOTFOUND",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
            // A page within the page would get a process of its own, whose requests we don't see.
            "--disable-features=IsolateSandboxedIframes",
        ]);
    if fine {
        // The most pixels that a point of a moving page can have. Each page sets its own.
        command.arg("--force-device-scale-factor=4");
        // Only a graphics card is quick enough for them, and on Linux a browser without a
        // window uses none unless it is told to.
        if cfg!(target_os = "linux") {
            command.args([
                "--ignore-gpu-blocklist",
                "--enable-gpu-rasterization",
                "--use-angle=vulkan",
                "--enable-features=Vulkan",
            ]);
        }
    }
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    command
        .arg(format!("--user-data-dir={}", profile.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("We couldn't start the browser.")
}

/// Hands the browser its orders. After the last one the pipe closes, and the browser ends.
fn feed(
    mut child: Child,
    mut stdin: ChildStdin,
    orders: flume::Receiver<Option<String>>,
    profile: tempfile::TempDir,
) {
    while let Ok(Some(order)) = orders.recv() {
        let sent = stdin
            .write_all(order.as_bytes())
            .and_then(|()| stdin.write_all(b"\0"))
            .and_then(|()| stdin.flush());
        if sent.is_err() {
            break;
        }
    }
    drop(stdin);
    for _ in 0..60 {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    #[cfg(unix)]
    if matches!(child.try_wait(), Ok(None)) {
        // SAFETY: only sends a signal, to the group that this child leads. Nobody has waited
        // for the child yet, so the number is still its own.
        unsafe { libc::killpg(child.id() as libc::pid_t, libc::SIGKILL) };
    }
    let _ = child.wait();
    drop(profile);
}
