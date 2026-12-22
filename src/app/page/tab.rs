//! One page in the browser: we draw its pictures and hand it the pointer and the keys. Its files
//! come from its own folder on its own machine, and every other request ends here.
use super::{
    browser::{Asked, Browser, Pipe, lock, taken, text},
    pictures::{self, Shot},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use rex_rune::download::display_text;
use rune::{Key, KeyEvent, Mods, Pixels};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

/// Where a page thinks it is. The name can never exist.
const ORIGIN: &str = "https://page.invalid";
/// How long after a click or Enter the page may open a link: only the person does.
const HIS: Duration = Duration::from_secs(2);
/// What each file says to the browser: no script fetches a file, as in a page that a browser opens
/// from the disk, so a link that he clicks takes little along but what is in the page itself.
/// [`Picture::folder`](rex_rune::connection::questions::Picture::folder) keeps it in its folder.
/// The sandbox keeps a frame from leading the whole page elsewhere, which `browser.js` can't see.
const POLICY: &str = "default-src https://page.invalid data: blob: 'unsafe-inline' 'unsafe-eval'; \
    connect-src data: blob:; object-src 'none'; \
    sandbox allow-scripts allow-forms allow-modals allow-popups";
/// What a page within the page lacks, so it stays apart, or the page would read it there.
const OWN: &str = " allow-same-origin";
/// Our functions beside the page have a world of their own.
const WORLD: &str = "rex";

/// What the page tells the window.
pub(super) enum Told {
    Wants(Wanted),
    /// Its picture has this size now, in points.
    Drawn(Pixels, [f32; 2]),
    Under {
        cursor: String,
        /// Whether a field has the keyboard. The one frame that has it says so.
        typing: Option<bool>,
        /// It says so after a press.
        pressed: bool,
    },
    Link(String),
    Copied(String),
    Picked(Option<Picked>),
    /// It is over, in words for the card.
    Ended(String),
}

/// A file of its folder that it asks for, and [`Tab::hand`] answers.
#[derive(Clone)]
pub(super) struct Wanted {
    request: String,
    /// Its path within the folder.
    pub path: String,
    pub role: Role,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Role {
    /// The next page that shows.
    Page,
    /// A page within the page.
    Inner,
    Part,
}

/// What a comment is on, and where that is on the page.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Picked {
    pub quote: String,
    pub at: [f32; 4],
}

type Tell = Arc<dyn Fn(Told) + Send + Sync>;

/// The page's size in points, and how many of the screen's pixels each one has.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

impl Size {
    pub fn of([width, height]: [f32; 2], scale: f32) -> Self {
        Self {
            width: width.round() as u32,
            height: height.round() as u32,
            scale,
        }
    }
}

/// The page. It closes when this goes.
pub(super) struct Page(Arc<Tab>);

pub(super) struct Tab {
    pipe: Arc<Pipe>,
    url: String,
    dark: bool,
    tell: Tell,
    shots: flume::Sender<Shot>,
    context: OnceLock<String>,
    session: OnceLock<String>,
    target: OnceLock<String>,
    gone: AtomicBool,
    /// The page itself is asked for, after the empty one that the browser starts with.
    asked: AtomicBool,
    /// Something of it is drawn. Until then a picture is empty.
    drawn: AtomicBool,
    /// A link led to another page of its folder.
    strayed: AtomicBool,
    /// Our own world beside the page.
    world: AtomicU64,
    /// The one that has the keyboard, beside a page within the page or the same.
    keys: AtomicU64,
    size: Mutex<Size>,
    /// His last click or Enter, until a link opened with it.
    touched: Mutex<Option<Instant>>,
    /// The last thing we handed the page, a move of the pointer included.
    stirred: Mutex<Option<Instant>>,
}

/// What the page was asked.
pub(super) enum Answer {
    Still,
    Copy,
    Pick,
}

pub(super) fn every_request() -> Value {
    json!({"patterns": [{"urlPattern": "*"}]})
}

impl Page {
    /// Opens the file `name` of the page's folder. Until [`Page::look`] it stands still once it is
    /// drawn, as if in a tab behind another.
    pub fn open(browser: &Browser, name: &str, dark: bool, size: Size, tell: Tell) -> Self {
        let (shots, taken) = flume::unbounded();
        let tab = Arc::new(Tab {
            pipe: browser.pipe().clone(),
            url: address(name),
            dark,
            tell,
            shots,
            context: OnceLock::new(),
            session: OnceLock::new(),
            target: OnceLock::new(),
            gone: AtomicBool::new(false),
            asked: AtomicBool::new(false),
            drawn: AtomicBool::new(false),
            strayed: AtomicBool::new(false),
            world: AtomicU64::new(0),
            keys: AtomicU64::new(0),
            size: Mutex::new(size),
            touched: Mutex::default(),
            stirred: Mutex::default(),
        });
        let drawn = tab.clone();
        // A thread that can't start leaves the page empty, and he goes on to the terminal.
        let _ = std::thread::Builder::new()
            .name("page-pictures".into())
            .spawn(move || pictures::draw(&drawn, &taken));
        browser.pipe().open(&tab);
        Self(tab)
    }

    /// He sees it, or sees it no longer.
    pub fn look(&self, looks: bool) {
        self.0.shot(Shot::Look(looks));
    }

    pub fn resize(&self, size: Size) {
        if std::mem::replace(&mut *lock(&self.0.size), size) != size {
            self.0.resize();
            self.0.draw_again();
        }
    }

    pub fn reload(&self) {
        self.0.send("Page.reload", json!({}));
        self.0.draw_again();
    }

    /// Loads its own file again, wherever his clicks led since. Where he scrolled to stays only
    /// if they led nowhere.
    pub fn start_over(&self) {
        if !self.0.strayed.load(Ordering::Relaxed) {
            return self.reload();
        }
        self.0.send("Page.navigate", json!({"url": self.0.url}));
        self.0.draw_again();
    }

    /// The way back for a file that [`Told::Wants`] asked for, from beside the window.
    pub fn tab(&self) -> Arc<Tab> {
        self.0.clone()
    }

    pub fn mouse(&self, kind: &str, at: [f32; 2], mods: Mods, clicks: u32) {
        let held = matches!(kind, "mousePressed" | "mouseDragged");
        let moved = matches!(kind, "mouseMoved" | "mouseDragged");
        if kind == "mouseReleased" {
            self.touched();
        }
        let params = json!({"type": if moved { "mouseMoved" } else { kind },
            "x": at[0], "y": at[1], "modifiers": modifiers(mods),
            "button": if kind == "mouseMoved" { "none" } else { "left" },
            "buttons": u8::from(held), "clickCount": clicks});
        self.input("Input.dispatchMouseEvent", params);
    }

    /// Moves the content by `by`, as the fingers go.
    pub fn wheel(&self, at: [f32; 2], by: [f32; 2], mods: Mods) {
        let params = json!({"type": "mouseWheel", "x": at[0], "y": at[1],
            "deltaX": -by[0], "deltaY": -by[1], "modifiers": modifiers(mods)});
        self.input("Input.dispatchMouseEvent", params);
    }

    pub fn key(&self, ev: &KeyEvent, repeat: bool) {
        if ev.key == Key::Enter && !repeat {
            self.touched();
        }
        let Some(mut key) = key(ev) else { return };
        key["modifiers"] = modifiers(ev.mods).into();
        key["autoRepeat"] = repeat.into();
        key["type"] = if key.get("text").is_some() {
            "keyDown"
        } else {
            "rawKeyDown"
        }
        .into();
        self.input("Input.dispatchKeyEvent", key.clone());
        key["type"] = "keyUp".into();
        key.as_object_mut().expect("an object").remove("text");
        self.input("Input.dispatchKeyEvent", key);
    }

    pub fn insert(&self, text: &str) {
        self.input("Input.insertText", json!({"text": text}));
    }

    /// The keyboard leaves the page's field.
    pub fn blur(&self) {
        let call = self.0.call(&self.0.keys, "rexBlur()");
        self.0.send("Runtime.evaluate", call);
    }

    /// Asks for the selected text, which [`Told::Copied`] brings.
    pub fn copy(&self) {
        let call = self.0.call(&self.0.keys, "rexCopy()");
        self.0.ask(Answer::Copy, "Runtime.evaluate", call);
    }

    /// The same, and the text goes from its field.
    pub fn cut(&self) {
        let call = self.0.call(&self.0.keys, "rexCut()");
        self.0.ask(Answer::Copy, "Runtime.evaluate", call);
    }

    /// Asks what a comment there, or else under the pointer, would be on, which [`Told::Picked`]
    /// brings.
    pub fn pick(&self, at: Option<[f32; 2]>) {
        let place = at.map_or(String::new(), |[x, y]| format!("{x}, {y}"));
        let call = self.0.call(&self.0.world, &format!("rexPick({place})"));
        self.0.ask(Answer::Pick, "Runtime.evaluate", call);
    }

    fn touched(&self) {
        *lock(&self.0.touched) = Some(Instant::now());
    }

    fn input(&self, method: &str, params: Value) {
        *lock(&self.0.stirred) = Some(Instant::now());
        self.0.send(method, params);
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.0.gone.store(true, Ordering::SeqCst);
        self.0.shot(Shot::Over);
        self.0.pipe.forget(&self.0);
        self.0.dispose();
    }
}

impl Tab {
    /// To the page. Before it is there, nothing on screen could have meant it.
    pub fn send(&self, method: &str, params: Value) {
        if let Some(session) = self.session.get() {
            self.pipe.send(Some(session), method, params);
        }
    }

    fn ask(self: &Arc<Self>, answer: Answer, method: &str, params: Value) {
        if let Some(session) = self.session.get() {
            let asked = Asked::Page(self.clone(), answer);
            self.pipe.ask(asked, Some(session), method, params);
        }
    }

    fn call(&self, world: &AtomicU64, function: &str) -> Value {
        json!({"expression": function, "contextId": world.load(Ordering::Relaxed),
            "returnByValue": true})
    }

    pub fn size(&self) -> Size {
        *lock(&self.size)
    }

    pub fn stirred(&self) -> Option<Instant> {
        *lock(&self.stirred)
    }

    fn resize(&self) {
        let size = self.size();
        let params = json!({"width": size.width, "height": size.height,
            "deviceScaleFactor": size.scale, "mobile": false});
        self.send("Emulation.setDeviceMetricsOverride", params);
    }

    /// Whether the page moves and sends its pictures, or stands still with its timers and its
    /// workers. It keeps what is in it.
    pub fn run(&self, runs: bool) {
        let state = |state: &str| self.send("Page.setWebLifecycleState", json!({"state": state}));
        self.send("Page.stopScreencast", json!({}));
        // A page with the focus never freezes, and one that a picture woke counts as frozen until
        // it is active again.
        self.send(
            "Emulation.setFocusEmulationEnabled",
            json!({"enabled": runs}),
        );
        state("active");
        if !runs {
            return state("frozen");
        }
        let [width, height] = self.pixels(self.size(), false);
        let pictures = json!({"format": "jpeg", "quality": 90,
            "maxWidth": width, "maxHeight": height});
        self.send("Page.startScreencast", pictures);
    }

    /// How large a picture of this size is, a sharp one or one of the page as it moves.
    pub fn pixels(&self, size: Size, sharp: bool) -> [u32; 2] {
        let scale = if sharp {
            size.scale
        } else {
            self.pipe.moving(size.scale)
        };
        [size.width, size.height].map(|side| (side as f32 * scale).round() as u32)
    }

    /// Asks for a picture at the screen's pixels.
    pub fn still(self: &Arc<Self>) {
        let params = json!({"format": "png", "optimizeForSpeed": true,
            "captureBeyondViewport": false});
        self.ask(Answer::Still, "Page.captureScreenshot", params);
    }

    pub fn tell(&self, told: Told) {
        (self.tell)(told);
    }

    fn shot(&self, shot: Shot) {
        let _ = self.shots.send(shot);
    }

    /// Its size, its content or the way it is drawn changed.
    pub fn draw_again(&self) {
        self.shot(Shot::Changed);
    }

    pub fn end(&self, why: &str) {
        self.tell(Told::Ended(why.to_owned()));
    }

    pub fn is(&self, session: &str) -> bool {
        self.session.get().is_some_and(|own| own == session)
    }

    fn dispose(&self) {
        if let Some(context) = self.context.get() {
            let context = json!({"browserContextId": context});
            self.pipe
                .send(None, "Target.disposeBrowserContext", context);
        }
    }

    /// Its storage is there, and now it opens.
    pub fn create(self: &Arc<Self>, context: String) {
        let _ = self.context.set(context.clone());
        // It may go at any moment, so either this or its end sees both.
        if self.gone.load(Ordering::SeqCst) {
            return self.dispose();
        }
        let deny = json!({"behavior": "deny", "browserContextId": context});
        self.pipe.send(None, "Browser.setDownloadBehavior", deny);
        let size = self.size();
        // Chrome sends the first request of a new page before we can answer it, so that one is
        // for an empty page.
        let page = json!({"url": "about:blank", "browserContextId": context,
            "width": size.width, "height": size.height});
        let opened = Asked::Opened(self.clone());
        self.pipe.ask(opened, None, "Target.createTarget", page);
    }

    /// The page is there and waits. True when this is the one.
    pub fn attach(&self, context: &str, session: &str, target: &str) -> bool {
        let own = self.context.get().is_some_and(|own| own == context);
        if !own || self.target.set(target.to_owned()).is_err() {
            return false;
        }
        let _ = self.session.set(session.to_owned());
        let scheme = if self.dark { "dark" } else { "light" };
        for (method, params) in [
            ("Fetch.enable", every_request()),
            ("Page.enable", json!({})),
            ("Page.setLifecycleEventsEnabled", json!({"enabled": true})),
            ("Runtime.enable", json!({})),
            (
                "Emulation.setEmulatedMedia",
                json!({"features": [{"name": "prefers-color-scheme", "value": scheme}]}),
            ),
            (
                "Runtime.addBinding",
                json!({"name": "rexTell", "executionContextName": WORLD}),
            ),
            (
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source": include_str!("browser.js"), "worldName": WORLD}),
            ),
        ] {
            self.send(method, params);
        }
        self.resize();
        self.run(true);
        self.send("Runtime.runIfWaitingForDebugger", json!({}));
        true
    }

    pub fn told(&self, method: &str, mut params: Value) {
        match method {
            "Page.screencastFrame" => {
                let ack = json!({"sessionId": params["sessionId"]});
                self.send("Page.screencastFrameAck", ack);
                if self.drawn.load(Ordering::Relaxed) {
                    self.shot(Shot::Moving(taken(&mut params, "data")));
                }
            }
            "Fetch.requestPaused" => self.requested(&params),
            "Runtime.bindingCalled" => {
                let said = serde_json::from_str(&text(&params, "payload"));
                let said: Value = said.unwrap_or_default();
                if said["link"].is_string() {
                    return self.link(text(&said, "link"));
                }
                let typing = said["typing"].as_bool();
                if let Some(id) = params["executionContextId"]
                    .as_u64()
                    .filter(|_| typing.is_some())
                {
                    self.keys.store(id, Ordering::Relaxed);
                }
                self.tell(Told::Under {
                    cursor: text(&said, "cursor"),
                    typing,
                    pressed: said["pressed"] == true,
                });
            }
            "Runtime.executionContextCreated" => {
                let context = &params["context"];
                if context["name"] == WORLD && self.is_whole(&context["auxData"]["frameId"]) {
                    let id = context["id"].as_u64().unwrap_or(0);
                    self.world.store(id, Ordering::Relaxed);
                    self.keys.store(id, Ordering::Relaxed);
                }
            }
            // A dialog holds the page until it is answered.
            "Page.javascriptDialogOpening" => {
                self.send("Page.handleJavaScriptDialog", json!({"accept": true}));
            }
            "Page.windowOpen" => self.link(text(&params, "url")),
            "Page.frameStartedLoading" if self.is_whole(&params["frameId"]) => {
                self.shot(Shot::Loads(true));
            }
            "Page.frameStoppedLoading" if self.is_whole(&params["frameId"]) => {
                if self.asked.swap(true, Ordering::Relaxed) {
                    self.shot(Shot::Loads(false));
                } else {
                    self.send("Page.navigate", json!({"url": self.url}));
                }
            }
            "Page.frameNavigated" if self.is_whole(&params["frame"]["id"]) => {
                self.drawn.store(false, Ordering::Relaxed);
                self.went(&params["frame"]);
            }
            "Page.navigatedWithinDocument" if self.is_whole(&params["frameId"]) => {
                self.went(&params);
            }
            "Page.lifecycleEvent"
                if params["name"] == "firstPaint" && self.is_whole(&params["frameId"]) =>
            {
                self.drawn.store(true, Ordering::Relaxed);
                self.draw_again();
            }
            "Inspector.targetCrashed" => self.end("The page crashed."),
            _ => {}
        }
    }

    /// Whether this frame is the page itself: that one has the name of its target.
    fn is_whole(&self, frame: &Value) -> bool {
        self.target.get().is_some_and(|target| *frame == **target)
    }

    pub fn answered(&self, answer: Answer, mut result: Value) {
        let value = &result["result"]["value"];
        match answer {
            Answer::Still => self.shot(Shot::Still(taken(&mut result, "data"))),
            Answer::Copy => {
                let copied = value.as_str().unwrap_or_default().to_owned();
                self.tell(Told::Copied(copied));
            }
            Answer::Pick => {
                let side = |at: usize| Some(value["box"][at].as_f64()? as f32);
                let picked = || {
                    // It stands between quotation marks behind his answer, as the page's words
                    // and not his.
                    let quote = display_text(value["quote"].as_str()?).replace('"', "'");
                    Some(Picked {
                        quote,
                        at: [side(0)?, side(1)?, side(2)?, side(3)?],
                    })
                };
                self.tell(Told::Picked(picked()));
            }
        }
    }

    fn requested(&self, params: &Value) {
        let id = text(params, "requestId");
        let asks = &params["request"];
        let role = if params["resourceType"] != "Document" {
            Role::Part
        } else if self.is_whole(&params["frameId"]) {
            Role::Page
        } else {
            Role::Inner
        };
        let (method, address) = (text(asks, "method"), text(asks, "url"));
        match request(&method, &address, role == Role::Page) {
            Request::File(path) => self.tell(Told::Wants(Wanted {
                request: id,
                path,
                role,
            })),
            other => {
                // Aborted leaves the page as it is.
                let why = if role == Role::Page {
                    "Aborted"
                } else {
                    "BlockedByClient"
                };
                let params = json!({"requestId": id, "errorReason": why});
                self.send("Fetch.failRequest", params);
                if let Request::Link(address) = other {
                    self.link(address);
                }
            }
        }
    }

    /// The page has another address now.
    fn went(&self, to: &Value) {
        let address = text(to, "url");
        let own = address.split('#').next() == Some(&*self.url);
        self.strayed.store(!own, Ordering::Relaxed);
    }

    /// Hands the page a file it wanted, or says that there is none.
    pub fn hand(&self, wanted: &Wanted, bytes: Option<&[u8]>) {
        let header = |name: &str, value: &str| json!({"name": name, "value": value});
        let own = if wanted.role == Role::Inner { "" } else { OWN };
        let policy = format!("{POLICY}{own}");
        let params = json!({"requestId": wanted.request,
            "responseCode": if bytes.is_some() { 200 } else { 404 },
            "responseHeaders": [header("Content-Type", kind(&wanted.path)),
                header("Cache-Control", "no-store"),
                header("Content-Security-Policy", &policy),
                // Only a file that is a script by its name runs as one.
                header("X-Content-Type-Options", "nosniff"),
                // A page within the page still gets its fonts and its scripts.
                header("Access-Control-Allow-Origin", "*")],
            "body": BASE64_STANDARD.encode(bytes.unwrap_or_default())});
        self.send("Fetch.fulfillRequest", params);
    }

    /// A link leads to his own browser or mail program, and one to another page of the folder
    /// leads there. One click opens one, and none starts another app.
    fn link(&self, address: String) {
        let opens = ["https://", "http://", "mailto:"];
        if !opens.iter().any(|start| address.starts_with(start)) {
            return;
        }
        let touched = lock(&self.touched).take();
        if touched.is_none_or(|at| at.elapsed() > HIS) {
            return;
        }
        if address.starts_with(&format!("{ORIGIN}/")) {
            self.send("Page.navigate", json!({"url": address}));
        } else {
            self.tell(Told::Link(address));
        }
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
        let leads_out = |c: char| matches!(c, '/' | '\\') || c.is_control();
        (!part.starts_with('.') && !part.contains(leads_out)).then(|| part.into_owned())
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
            "https://page.invalid/a%5C..%5C..%5Csecret",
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
