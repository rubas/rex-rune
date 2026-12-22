//! A web page that a program wrote, in a browser without a window: we draw its pictures and hand
//! it the pointer and the keys. The page's files come from its own folder on its own machine, and
//! every other request ends here. The browser has a profile of its own and ends with the page.
use crate::app::question_card::picture;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, prelude::BASE64_STANDARD};
use rune::{Key, KeyEvent, Mods, Pixels};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Where the page thinks it is. The name can never exist.
const ORIGIN: &str = "https://page.invalid";
/// How long after a press or a key the page may open a link: only the person does.
const HIS: Duration = Duration::from_secs(2);
/// The page rests once no picture came for this long.
const REST: Duration = Duration::from_millis(120);
/// How long after a sharp picture the browser may send a blurred one of the same page.
const SETTLE: Duration = Duration::from_millis(500);
const START: Duration = Duration::from_secs(20);

/// What the page tells the window.
pub(super) enum Told {
    /// Its request with this name wants this file of its folder, and [`file`] answers.
    Wants(String, String),
    /// Its first picture is there.
    Shown,
    Under {
        cursor: String,
        typing: bool,
    },
    Link(String),
    Copied(String),
    Picked(Option<Picked>),
    /// It is over, in words for the card.
    Ended(String),
}

/// What a comment is on, and where that is on the page.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Picked {
    pub quote: String,
    pub at: [f32; 4],
}

type Tell = Arc<dyn Fn(Told) + Send + Sync>;

/// The page's size in its own pixels, and how many of the screen's each one has.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

pub(super) struct Browser {
    pub pixels: Pixels,
    wire: Arc<Wire>,
    sized: flume::Sender<()>,
}

/// What the page is asked, by the number of the request.
enum Asked {
    Still,
    Copy,
    Pick,
}

/// The way into the browser. It ends when the page is dropped.
pub(super) struct Wire {
    to: flume::Sender<Option<String>>,
    /// The page within the browser, once it is there.
    session: OnceLock<String>,
    next: AtomicU64,
    asked: Mutex<HashMap<u64, Asked>>,
    /// Our own world beside the page, where its functions are.
    world: AtomicU64,
    size: Mutex<Option<Size>>,
    /// His last press or key.
    touched: Mutex<Option<Instant>>,
    /// The last thing we handed the page, a move of the pointer included.
    stirred: Mutex<Option<Instant>>,
}

impl Wire {
    fn send(&self, session: Option<&str>, method: &str, params: Value) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut message = json!({"id": id, "method": method, "params": params});
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }
        let _ = self.to.send(Some(message.to_string()));
        id
    }

    /// To the page. Before it is there, nothing on screen could have meant it.
    fn page(&self, method: &str, params: Value) {
        if let Some(session) = self.session.get() {
            self.send(Some(session), method, params);
        }
    }

    fn ask(&self, asked: Asked, method: &str, params: Value) {
        if let Some(session) = self.session.get() {
            // Held while it goes out, so its answer finds it.
            let mut waiting = self.asked.lock().expect("asked");
            waiting.insert(self.send(Some(session), method, params), asked);
        }
    }

    fn run(&self, call: &str) -> Value {
        json!({"expression": call, "contextId": self.world.load(Ordering::Relaxed),
            "returnByValue": true})
    }

    fn resize(&self) {
        if let Some(size) = *self.size.lock().expect("size") {
            let params = json!({"width": size.width, "height": size.height,
                "deviceScaleFactor": size.scale, "mobile": false});
            self.page("Emulation.setDeviceMetricsOverride", params);
        }
    }

    fn touched(&self) {
        *self.touched.lock().expect("touched") = Some(Instant::now());
    }

    /// Input for the page.
    fn input(&self, method: &str, params: Value) {
        *self.stirred.lock().expect("stirred") = Some(Instant::now());
        self.page(method, params);
    }

    fn his(&self) -> bool {
        let touched = *self.touched.lock().expect("touched");
        touched.is_some_and(|at| at.elapsed() < HIS)
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.wire.to.send(None);
    }
}

impl Browser {
    /// Opens the file `name` of the page's folder. The pictures come once [`Browser::resize`] says
    /// how large it is.
    pub fn open(name: &str, dark: bool, tell: Tell) -> Self {
        let (to, orders) = flume::unbounded();
        let (sized, size) = flume::bounded(1);
        let wire = Arc::new(Wire {
            to,
            session: OnceLock::new(),
            next: AtomicU64::new(1),
            asked: Mutex::default(),
            world: AtomicU64::new(0),
            size: Mutex::default(),
            touched: Mutex::default(),
            stirred: Mutex::default(),
        });
        let pixels = Pixels::new();
        let start = Start {
            url: address(name),
            dark,
            wire: wire.clone(),
            pixels: pixels.clone(),
            tell,
        };
        // A thread that can't start leaves the page empty, and Esc goes back to the card.
        let _ = std::thread::Builder::new()
            .name("page".into())
            .spawn(move || {
                let tell = start.tell.clone();
                if let Err(why) = start.run(orders, size) {
                    tell(Told::Ended(why.to_string()));
                }
            });
        Self {
            pixels,
            wire,
            sized,
        }
    }

    pub fn resize(&self, size: Size) {
        let before = self.wire.size.lock().expect("size").replace(size);
        if before != Some(size) {
            self.wire.resize();
            let _ = self.sized.try_send(());
        }
    }

    pub fn reload(&self) {
        self.wire.page("Page.reload", json!({}));
    }

    /// The way back for a file that [`Told::Wants`] asked for, from beside the window.
    pub fn wire(&self) -> Arc<Wire> {
        self.wire.clone()
    }

    pub fn mouse(&self, kind: &str, at: [f32; 2], mods: Mods, clicks: u32) {
        let held = matches!(kind, "mousePressed" | "mouseDragged");
        let moved = matches!(kind, "mouseMoved" | "mouseDragged");
        if !moved {
            self.wire.touched();
        }
        let params = json!({"type": if moved { "mouseMoved" } else { kind },
            "x": at[0], "y": at[1], "modifiers": modifiers(mods),
            "button": if kind == "mouseMoved" { "none" } else { "left" },
            "buttons": u8::from(held), "clickCount": clicks});
        self.wire.input("Input.dispatchMouseEvent", params);
    }

    /// Moves the content by `by`, as the fingers go.
    pub fn wheel(&self, at: [f32; 2], by: [f32; 2], mods: Mods) {
        let params = json!({"type": "mouseWheel", "x": at[0], "y": at[1],
            "deltaX": -by[0], "deltaY": -by[1], "modifiers": modifiers(mods)});
        self.wire.input("Input.dispatchMouseEvent", params);
    }

    pub fn key(&self, ev: &KeyEvent, repeat: bool) {
        self.wire.touched();
        let Some(mut key) = key(ev) else { return };
        key["modifiers"] = modifiers(ev.mods).into();
        key["autoRepeat"] = repeat.into();
        key["type"] = if key.get("text").is_some() {
            "keyDown"
        } else {
            "rawKeyDown"
        }
        .into();
        self.wire.input("Input.dispatchKeyEvent", key.clone());
        key["type"] = "keyUp".into();
        key.as_object_mut().expect("an object").remove("text");
        self.wire.input("Input.dispatchKeyEvent", key);
    }

    pub fn insert(&self, text: &str) {
        self.wire.touched();
        self.wire.input("Input.insertText", json!({"text": text}));
    }

    /// The keyboard leaves the page's field.
    pub fn blur(&self) {
        let call = self.wire.run("rexBlur()");
        self.wire.page("Runtime.evaluate", call);
    }

    /// Asks for the selected text, which [`Told::Copied`] brings.
    pub fn copy(&self) {
        let call = self.wire.run("rexCopy()");
        self.wire.ask(Asked::Copy, "Runtime.evaluate", call);
    }

    /// Asks what a comment here would be on, which [`Told::Picked`] brings.
    pub fn pick(&self) {
        let call = self.wire.run("rexPick()");
        self.wire.ask(Asked::Pick, "Runtime.evaluate", call);
    }
}

fn modifiers(mods: Mods) -> u8 {
    u8::from(mods.alt) | u8::from(mods.ctrl) << 1 | u8::from(mods.shift) << 3
}

/// A key as the browser names it: `key`, `code`, the Windows key code and the text it types.
fn key(ev: &KeyEvent) -> Option<Value> {
    let named = |key: &str, code: u32, text: Option<&str>| {
        let mut named = json!({"key": key, "code": key, "windowsVirtualKeyCode": code});
        if let Some(text) = text {
            named["text"] = text.into();
        }
        Some(named)
    };
    match &ev.key {
        Key::Enter => named("Enter", 13, Some("\r")),
        Key::Backspace => named("Backspace", 8, None),
        Key::Tab => named("Tab", 9, None),
        Key::Escape => named("Escape", 27, None),
        Key::PageUp => named("PageUp", 33, None),
        Key::PageDown => named("PageDown", 34, None),
        Key::End => named("End", 35, None),
        Key::Home => named("Home", 36, None),
        Key::Left => named("ArrowLeft", 37, None),
        Key::Up => named("ArrowUp", 38, None),
        Key::Right => named("ArrowRight", 39, None),
        Key::Down => named("ArrowDown", 40, None),
        Key::Delete => named("Delete", 46, None),
        Key::Text(text) => {
            let upper = text.chars().next()?.to_ascii_uppercase();
            let (code, number) = match upper {
                ' ' => ("Space".into(), 32),
                'A'..='Z' => (format!("Key{upper}"), upper as u32),
                '0'..='9' => (format!("Digit{upper}"), upper as u32),
                _ => (String::new(), 0),
            };
            Some(json!({"key": text, "code": code, "windowsVirtualKeyCode": number, "text": text}))
        }
        Key::Command(c) => {
            let upper = c.to_ascii_uppercase();
            let commands: &[&str] = match upper {
                'A' => &["selectAll"],
                'Z' if !ev.mods.shift => &["undo"],
                'Z' | 'Y' => &["redo"],
                _ => &[],
            };
            Some(json!({"key": c.to_string(), "code": format!("Key{upper}"),
                "windowsVirtualKeyCode": upper as u32, "commands": commands}))
        }
        _ => None,
    }
}

/// The address of a file in the page's folder.
fn address(name: &str) -> String {
    let name = percent_encoding::utf8_percent_encode(name, percent_encoding::NON_ALPHANUMERIC);
    format!("{ORIGIN}/{name}")
}

/// What becomes of a request of the page.
#[derive(Debug, PartialEq)]
enum Request {
    /// A file, by its path within the folder.
    File(String),
    /// The page itself goes elsewhere.
    Link(String),
    Refused,
}

fn request(method: &str, address: &str, document: bool) -> Request {
    let Ok(url) = url::Url::parse(address) else {
        return Request::Refused;
    };
    if url.origin().ascii_serialization() == ORIGIN {
        return match within(url.path()) {
            Some(path) if method == "GET" => Request::File(path),
            _ => Request::Refused,
        };
    }
    if document && matches!(url.scheme(), "http" | "https") {
        return Request::Link(address.into());
    }
    Request::Refused
}

/// The path of a file within the folder, or none for one that leads out of it or is hidden.
fn within(path: &str) -> Option<String> {
    let parts = path.strip_prefix('/')?.split('/').map(|part| {
        let part = percent_encoding::percent_decode_str(part)
            .decode_utf8()
            .ok()?;
        let fine =
            !part.starts_with('.') && !part.contains('/') && !part.contains(char::is_control);
        fine.then(|| part.into_owned())
    });
    let mut parts: Vec<String> = parts.collect::<Option<_>>()?;
    if let Some(last) = parts.last_mut().filter(|last| last.is_empty()) {
        *last = "index.html".into();
    }
    parts
        .iter()
        .all(|part| !part.is_empty())
        .then(|| parts.join("/"))
}

fn kind(path: &str) -> &'static str {
    let end = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match end.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "gif" => "image/gif",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wasm" => "application/wasm",
        "txt" | "md" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Hands the page a file it wanted, or says that there is none.
pub(super) fn file(wire: &Wire, request: &str, path: &str, bytes: Option<&[u8]>) {
    let header = |name: &str, value: &str| json!({"name": name, "value": value});
    let params = json!({"requestId": request,
        "responseCode": if bytes.is_some() { 200 } else { 404 },
        "responseHeaders": [header("Content-Type", kind(path)), header("Cache-Control", "no-store")],
        "body": BASE64_STANDARD.encode(bytes.unwrap_or_default())});
    wire.page("Fetch.fulfillRequest", params);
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

fn launch(profile: &Path) -> Result<Child> {
    // The browser speaks through a pipe that nothing else can open, and it ends when we do. It
    // reads the pipe as its files 3 and 4.
    let mut command = Command::new("/bin/sh");
    command
        .args([
            "-c",
            r#"exec "$0" "$@" 3<&0 4>&1 </dev/null >/dev/null 2>&1"#,
        ])
        .arg(find()?)
        .args([
            "--headless=new",
            "--remote-debugging-pipe",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-extensions",
            "--disable-sync",
            "--hide-scrollbars",
            "--mute-audio",
            // Requests are answered one by one, and what gets past that, such as a WebSocket or
            // a call, finds a way out that leads nowhere.
            "--proxy-server=http://127.0.0.1:9",
            "--proxy-bypass-list=<-loopback>",
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("about:blank")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("We couldn't start the browser.")
}

/// Hands the browser its orders. Once the page is gone the pipe closes, the browser ends, and its
/// profile goes.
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
    let _ = child.kill();
    let _ = child.wait();
    drop(profile);
}

struct Start {
    url: String,
    dark: bool,
    wire: Arc<Wire>,
    pixels: Pixels,
    tell: Tell,
}

impl Start {
    fn run(self, orders: flume::Receiver<Option<String>>, size: flume::Receiver<()>) -> Result<()> {
        let profile = tempfile::Builder::new()
            .prefix("rex-rune-page-")
            .tempdir()?;
        let mut child = launch(profile.path())?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let (stdin, stdout) = pipes.context("The browser has no pipes.")?;
        std::thread::Builder::new()
            .name("page-orders".into())
            .spawn(move || feed(child, stdin, orders, profile))?;
        let (shots, drawn) = flume::unbounded();
        let (wire, pixels, tell) = (self.wire.clone(), self.pixels, self.tell.clone());
        std::thread::Builder::new()
            .name("page-pictures".into())
            .spawn(move || draw(&wire, &drawn, &pixels, &*tell))?;
        let mut page = Reading {
            from: BufReader::with_capacity(1 << 16, stdout),
            wire: self.wire,
            tell: self.tell,
            shots,
            target: String::new(),
            there: false,
        };
        let targets = page.call("Target.getTargets", json!({}))?;
        let all = targets["targetInfos"].as_array().into_iter().flatten();
        let target = all.into_iter().find(|t| t["type"] == "page");
        page.target = text(target.context("The browser has no page.")?, "targetId");
        let attach = json!({"targetId": page.target, "flatten": true});
        let session = page.call("Target.attachToTarget", attach)?;
        let _ = page.wire.session.set(text(&session, "sessionId"));
        let wire = page.wire.clone();
        // A page of its own is closed again, and nothing is saved.
        wire.send(None, "Target.setDiscoverTargets", json!({"discover": true}));
        wire.send(
            None,
            "Browser.setDownloadBehavior",
            json!({"behavior": "deny"}),
        );
        let scheme = if self.dark { "dark" } else { "light" };
        let world = "rex";
        for (method, params) in [
            ("Fetch.enable", json!({"patterns": [{"urlPattern": "*"}]})),
            ("Page.enable", json!({})),
            ("Runtime.enable", json!({})),
            (
                "Emulation.setEmulatedMedia",
                json!({"features": [{"name": "prefers-color-scheme", "value": scheme}]}),
            ),
            (
                "Emulation.setFocusEmulationEnabled",
                json!({"enabled": true}),
            ),
            (
                "Runtime.addBinding",
                json!({"name": "rexTell", "executionContextName": world}),
            ),
            (
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source": include_str!("browser.js"), "worldName": world}),
            ),
        ] {
            wire.page(method, params);
        }
        size.recv_timeout(START).context("The page has no size.")?;
        wire.resize();
        let pictures = json!({"format": "jpeg", "quality": 90});
        wire.page("Page.startScreencast", pictures);
        wire.page("Page.navigate", json!({"url": self.url}));
        loop {
            let message = page.read()?;
            page.told(&message)?;
        }
    }
}

fn text(value: &Value, name: &str) -> String {
    value[name].as_str().unwrap_or_default().to_owned()
}

/// What the browser says, one message after another.
struct Reading {
    from: BufReader<ChildStdout>,
    wire: Arc<Wire>,
    tell: Tell,
    shots: flume::Sender<Shot>,
    target: String,
    /// The page took the place of the empty one that a browser starts with.
    there: bool,
}

impl Reading {
    fn read(&mut self) -> Result<Value> {
        let mut message = Vec::new();
        self.from.read_until(0, &mut message)?;
        ensure!(message.pop() == Some(0), "The browser closed.");
        Ok(serde_json::from_slice(&message)?)
    }

    /// Asks the browser itself, before the page is there.
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let id = self.wire.send(None, method, params);
        loop {
            let mut message = self.read()?;
            if message["id"] == id {
                ensure!(
                    message.get("error").is_none(),
                    "The browser refused {method}."
                );
                return Ok(message["result"].take());
            }
        }
    }

    fn told(&mut self, message: &Value) -> Result<()> {
        if let Some(id) = message["id"].as_u64() {
            let asked = self.wire.asked.lock().expect("asked").remove(&id);
            self.answered(asked, &message["result"]);
            return Ok(());
        }
        let params = &message["params"];
        match message["method"].as_str().unwrap_or_default() {
            "Page.screencastFrame" => {
                let ack = json!({"sessionId": params["sessionId"]});
                self.wire.page("Page.screencastFrameAck", ack);
                // Nothing shows before the page itself does.
                if self.there {
                    let _ = self.shots.send(Shot::Moving(text(params, "data")));
                }
            }
            "Fetch.requestPaused" => self.requested(params),
            "Runtime.bindingCalled" => {
                let said: Value = serde_json::from_str(&text(params, "payload"))?;
                (self.tell)(Told::Under {
                    cursor: text(&said, "cursor"),
                    typing: said["typing"] == true,
                });
            }
            "Runtime.executionContextCreated" => {
                let context = &params["context"];
                // The page's own frame has its target's name.
                if context["name"] == "rex" && context["auxData"]["frameId"] == *self.target {
                    let id = context["id"].as_u64().unwrap_or(0);
                    self.wire.world.store(id, Ordering::Relaxed);
                }
            }
            // A dialog holds the page until it is answered.
            "Page.javascriptDialogOpening" => {
                let params = json!({"accept": true});
                self.wire.page("Page.handleJavaScriptDialog", params);
            }
            "Page.frameNavigated" => self.there |= params["frame"]["id"] == *self.target,
            "Page.windowOpen" => self.link(text(params, "url")),
            "Target.targetCreated" => {
                let info = &params["targetInfo"];
                if info["type"] == "page" && info["targetId"] != *self.target {
                    let close = json!({"targetId": info["targetId"]});
                    self.wire.send(None, "Target.closeTarget", close);
                }
            }
            "Inspector.targetCrashed" => bail!("The page crashed."),
            _ => {}
        }
        Ok(())
    }

    fn answered(&self, asked: Option<Asked>, result: &Value) {
        let value = &result["result"]["value"];
        match asked {
            Some(Asked::Still) => {
                let _ = self.shots.send(Shot::Still(text(result, "data")));
            }
            Some(Asked::Copy) => {
                let copied = value.as_str().unwrap_or_default().to_owned();
                (self.tell)(Told::Copied(copied));
            }
            Some(Asked::Pick) => {
                let side = |at: usize| Some(value["box"][at].as_f64()? as f32);
                let picked = || {
                    Some(Picked {
                        quote: value["quote"].as_str()?.to_owned(),
                        at: [side(0)?, side(1)?, side(2)?, side(3)?],
                    })
                };
                (self.tell)(Told::Picked(picked()));
            }
            None => {}
        }
    }

    fn requested(&self, params: &Value) {
        let id = text(params, "requestId");
        let asks = &params["request"];
        let document = params["resourceType"] == "Document" && params["frameId"] == *self.target;
        let (method, address) = (text(asks, "method"), text(asks, "url"));
        match request(&method, &address, document) {
            Request::File(path) => (self.tell)(Told::Wants(id, path)),
            other => {
                // Aborted leaves the page as it is.
                let why = if document {
                    "Aborted"
                } else {
                    "BlockedByClient"
                };
                let params = json!({"requestId": id, "errorReason": why});
                self.wire.page("Fetch.failRequest", params);
                if let Request::Link(address) = other {
                    self.link(address);
                }
            }
        }
    }

    /// A link leads to his own browser, and one to another page of the folder leads there.
    fn link(&self, address: String) {
        let web = ["https://", "http://"]
            .iter()
            .any(|s| address.starts_with(s));
        if !web || !self.wire.his() {
            return;
        }
        if address.starts_with(&format!("{ORIGIN}/")) {
            self.wire.page("Page.navigate", json!({"url": address}));
        } else {
            (self.tell)(Told::Link(address));
        }
    }
}

enum Shot {
    /// One of the pictures that come as the page changes, at one pixel for each of the page's.
    Moving(String),
    /// The page at rest, at the screen's pixels.
    Still(String),
}

/// Draws the newest picture, and a sharp one once the page rests.
fn draw(wire: &Wire, shots: &flume::Receiver<Shot>, pixels: &Pixels, tell: &dyn Fn(Told)) {
    let (mut last, mut blurred, mut shown) = (String::new(), false, false);
    let mut stilled: Option<Instant> = None;
    loop {
        let next = if blurred {
            match shots.recv_timeout(REST) {
                Err(flume::RecvTimeoutError::Timeout) => {
                    blurred = false;
                    let params = json!({"format": "png", "optimizeForSpeed": true,
                        "captureBeyondViewport": false});
                    wire.ask(Asked::Still, "Page.captureScreenshot", params);
                    continue;
                }
                next => next.ok(),
            }
        } else {
            shots.recv().ok()
        };
        let Some(next) = next else { return };
        let width = wire.size.lock().expect("size").map_or(0, |size| size.width);
        // The browser draws the page again for a still. The next still shows if that was more.
        let stirred = *wire.stirred.lock().expect("stirred");
        let settles = stilled.is_some_and(|at| at.elapsed() < SETTLE && stirred < Some(at));
        let mut newest = None;
        for shot in std::iter::once(next).chain(shots.try_iter()) {
            match shot {
                Shot::Moving(data) if data != last => {
                    let bytes = BASE64_STANDARD.decode(&data).unwrap_or_default();
                    // One may come as large as the still.
                    if shown && picture::width(&bytes).is_none_or(|w| w > width) {
                        continue;
                    }
                    (last, blurred) = (data, true);
                    if !settles {
                        newest = Some((bytes, false));
                    }
                }
                Shot::Still(data) if !matches!(newest, Some((_, false))) => {
                    newest = Some((BASE64_STANDARD.decode(&data).unwrap_or_default(), true));
                }
                _ => {}
            }
        }
        let Some((bytes, sharp)) = newest else {
            continue;
        };
        if let Some((width, height, rgba)) = picture::rgba(&bytes, [8192; 2]) {
            pixels.set_shared(width, height, rgba.into());
            if sharp {
                stilled = Some(Instant::now());
            }
            if !std::mem::replace(&mut shown, true) {
                tell(Told::Shown);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_reads_only_its_own_folder() {
        let get = |url: &str| request("GET", url, false);
        let file = |path: &str| Request::File(path.into());
        assert_eq!(
            get("https://page.invalid/a%20b/c.png?v=2#x"),
            file("a b/c.png")
        );
        assert_eq!(get("https://page.invalid/"), file("index.html"));
        assert_eq!(get("https://page.invalid/two/"), file("two/index.html"));
        for url in [
            "https://page.invalid/%2e%2e%2fsecret",
            "https://page.invalid/a/..%2f..%2fsecret",
            "https://page.invalid/.ssh/id",
            "https://page.invalid/a//b",
            "https://page.invalid/a%00b",
            "https://example.com/a.js",
            "http://127.0.0.1:8080/",
            "file:///etc/passwd",
        ] {
            assert_eq!(get(url), Request::Refused, "{url}");
        }
        // The browser resolves the rest before it asks.
        assert_eq!(
            get("https://page.invalid/../../etc/passwd"),
            file("etc/passwd")
        );
        let post = request("POST", "https://page.invalid/a", false);
        assert_eq!(post, Request::Refused);
        let link = request("GET", "https://example.com/pull/7", true);
        assert_eq!(link, Request::Link("https://example.com/pull/7".into()));
    }
}
