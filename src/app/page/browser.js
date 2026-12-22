// Runs beside the page, and beside each page within it, in a world of its own: tells the app what is
// under the pointer and whether the keyboard types, and answers what the app asks. The page sees
// none of it.
(() => {
  let at = [0, 0];
  let said = "";
  const focused = () => {
    let e = document.activeElement;
    while (e?.shadowRoot?.activeElement) e = e.shadowRoot.activeElement;
    return e;
  };
  const under = () => {
    let e = document.elementFromPoint(...at);
    for (let inner; (inner = e?.shadowRoot?.elementFromPoint(...at)) && inner !== e; ) e = inner;
    return e;
  };
  const PRESSED = /^(button|checkbox|color|file|hidden|image|radio|range|reset|submit)$/;
  const types = (e) =>
    !!e &&
    (e.isContentEditable ||
      e.localName === "textarea" ||
      (e.localName === "input" && !PRESSED.test(e.type)) ||
      (e.localName === "select" && e.matches(":open")));
  const cursor = (e) => {
    if (!e) return "default";
    const set = getComputedStyle(e).cursor.split(",").pop().trim();
    if (set !== "auto") return set;
    if (types(e)) return "text";
    const text = document.caretPositionFromPoint(...at)?.offsetNode;
    if (text?.nodeType !== Node.TEXT_NODE) return "default";
    if (getComputedStyle(text.parentElement).userSelect === "none") return "default";
    const range = document.createRange();
    range.selectNodeContents(text);
    const over = (b) => at[0] >= b.left && at[0] <= b.right && at[1] >= b.top && at[1] <= b.bottom;
    return [...range.getClientRects()].some(over) ? "text" : "default";
  };
  // Only the frame that has the keyboard knows if a field of it does.
  const typing = () =>
    document.hasFocus() && focused()?.localName !== "iframe" ? types(focused()) : undefined;
  // After a press the app waits for the answer, also for the same one.
  const tell = (pressed) => {
    const now = JSON.stringify({ cursor: cursor(under()), typing: typing(), pressed });
    if (pressed || now !== said) rexTell((said = now));
  };
  const moved = (e) => ((at = [e.clientX, e.clientY]), tell());
  const turned = () => setTimeout(tell);
  const pressed = () => setTimeout(tell, 0, true);
  // Chrome would hand an address such as one for mail to another program. The app decides that.
  const leaves = (e) => {
    const link = e.destination.url;
    if (/^(https?|about|blob|data):/.test(link)) return;
    e.preventDefault();
    if (e.userInitiated) rexTell(JSON.stringify({ link }));
  };
  // The list of a closed select opens in a window of its own, which no picture of the page has.
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(
    "select:not([multiple], [size]), ::picker(select) { appearance: base-select !important }" +
      "* { caret-animation: manual }",
  );
  const listen = () => {
    const heard = { capture: true, passive: true };
    addEventListener("mousemove", moved, heard);
    for (const kind of ["keyup", "scroll", "focusin", "focusout"])
      addEventListener(kind, turned, heard);
    addEventListener("mouseup", pressed, heard);
    navigation.addEventListener("navigate", leaves);
    const sheets = document.adoptedStyleSheets;
    if (!sheets.includes(sheet)) sheets.push(sheet);
  };
  listen();
  // A page that writes itself anew takes all of that away, and may have given a field the keyboard
  // meanwhile. Once more changes nothing.
  new MutationObserver(() => (listen(), tell())).observe(document, { childList: true });

  const line = (text) => (text ?? "").replace(/\s+/g, " ").trim();
  const name = (e) =>
    line(e.localName === "img" ? e.alt || e.src.split("/").pop() : e.innerText) ||
    line(e.getAttribute("aria-label") ?? e.placeholder);
  // What a comment is on: the selected text, or else the smallest thing with words under the pointer.
  globalThis.rexPick = (...place) => {
    if (place.length) at = place;
    const selection = getSelection();
    let quote = line(String(selection));
    let on = quote && selection.getRangeAt(0);
    if (!quote) {
      on = under();
      while (on && on !== document.body && !(quote = name(on))) on = on.parentElement;
      if (!quote || on === document.body) return null;
    }
    const b = on.getBoundingClientRect();
    const letters = [...quote.toWellFormed()];
    if (letters.length > 100) letters.splice(99, Infinity, "…");
    return { quote: letters.join(""), box: [b.x, b.y, b.width, b.height] };
  };
  globalThis.rexCopy = () => {
    const e = focused();
    const own = types(e) && typeof e.selectionStart === "number";
    const text = own ? e.value.slice(e.selectionStart, e.selectionEnd) : String(getSelection());
    return text.toWellFormed();
  };
  globalThis.rexCut = () => {
    const text = rexCopy();
    if (text) document.execCommand("delete");
    return text;
  };
  globalThis.rexBlur = () => focused()?.blur();
})();
