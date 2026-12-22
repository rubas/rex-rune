// Runs beside the page in a world of its own: tells the app what is under the pointer and whether
// the keyboard types, and answers what the app asks. The page sees none of it.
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
  const tell = () => {
    const now = JSON.stringify({ cursor: cursor(under()), typing: types(focused()) });
    if (now !== said) rexTell((said = now));
  };
  const heard = { capture: true, passive: true };
  addEventListener("mousemove", (e) => ((at = [e.clientX, e.clientY]), tell()), heard);
  for (const kind of ["focusin", "focusout", "mouseup", "keyup", "scroll"])
    addEventListener(kind, () => setTimeout(tell), heard);

  const line = (text) => (text ?? "").replace(/\s+/g, " ").trim();
  const name = (e) =>
    line(e.localName === "img" ? e.alt || e.src.split("/").pop() : e.innerText) ||
    line(e.getAttribute("aria-label") ?? e.placeholder);
  // What a comment is on: the selected text, or else the smallest thing with words under the pointer.
  globalThis.rexPick = () => {
    const selection = getSelection();
    let quote = line(String(selection));
    let on = quote && selection.getRangeAt(0);
    if (!quote) {
      on = under();
      while (on && on !== document.body && !(quote = name(on))) on = on.parentElement;
      if (!quote || on === document.body) return null;
    }
    const b = on.getBoundingClientRect();
    if (quote.length > 100) quote = quote.slice(0, 99).trimEnd() + "…";
    return { quote, box: [b.x, b.y, b.width, b.height] };
  };
  globalThis.rexCopy = () => {
    const e = focused();
    const own = types(e) && typeof e.selectionStart === "number";
    return own ? e.value.slice(e.selectionStart, e.selectionEnd) : String(getSelection());
  };
  globalThis.rexBlur = () => focused()?.blur();

  // The list of a closed select opens in a window of its own, which no picture of the page has.
  const sheet = new CSSStyleSheet();
  sheet.replaceSync(
    "select:not([multiple], [size]), ::picker(select) { appearance: base-select !important }" +
      "* { caret-animation: manual }",
  );
  document.adoptedStyleSheets.push(sheet);
})();
