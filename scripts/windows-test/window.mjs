// RecovMe's own window, used from outside: real mouse presses and keys, sent
// through the debugging port of the window's web view (WebView2). The installed
// app itself isn't changed; the port is only opened by this test.
import fs from "node:fs";
import path from "node:path";

export const wait = (ms) => new Promise((done) => setTimeout(done, ms));

/** Asks again and again until `what` answers with something. */
export async function until(what, { seconds = 20, every = 150, why = "something" } = {}) {
  const end = Date.now() + seconds * 1000;
  let last;
  for (;;) {
    try {
      const v = await what();
      if (v) return v;
    } catch (e) {
      last = e;
    }
    if (Date.now() > end) throw new Error(`Waited ${seconds} s for ${why}${last ? ` (${last.message})` : ""}`);
    await wait(every);
  }
}

export class Window {
  #socket; #next = 1; #open = new Map();
  errors = [];

  static async connect(port, seconds = 60) {
    const page = await until(async () => {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      return list.find((p) => p.type === "page" && p.webSocketDebuggerUrl && !p.url.startsWith("devtools:"));
    }, { seconds, every: 400, why: "RecovMe's window" });
    const w = new Window();
    w.#socket = new WebSocket(page.webSocketDebuggerUrl);
    await new Promise((ok, no) => {
      w.#socket.onopen = ok;
      w.#socket.onerror = () => no(new Error("The window refused the connection"));
    });
    w.#socket.onmessage = (m) => w.#news(JSON.parse(m.data));
    w.#socket.onclose = () => {
      for (const { no } of w.#open.values()) no(new Error("The window has closed"));
      w.#open.clear();
    };
    await w.send("Runtime.enable");
    await w.send("Page.enable");
    // The web view starts with an empty page; only RecovMe's own page counts.
    await until(() => w.ask("location.hostname === 'tauri.localhost' && document.readyState === 'complete' && !!window.__TAURI__?.event"), { seconds: 40, why: "RecovMe's page" });
    return w;
  }

  #news(m) {
    if (m.id) {
      const waiting = this.#open.get(m.id);
      this.#open.delete(m.id);
      if (waiting) m.error ? waiting.no(new Error(m.error.message)) : waiting.ok(m.result);
    } else if (m.method === "Runtime.exceptionThrown") {
      const d = m.params.exceptionDetails;
      this.errors.push(d.exception?.description || d.text);
    } else if (m.method === "Runtime.consoleAPICalled" && m.params.type === "error") {
      this.errors.push(m.params.args.map((a) => a.value ?? a.description).join(" "));
    }
  }

  send(method, params = {}) {
    if (this.#socket.readyState !== 1) return Promise.reject(new Error("The window has closed"));
    const id = this.#next++;
    return new Promise((ok, no) => {
      const late = setTimeout(() => {
        this.#open.delete(id);
        no(new Error(`${method}: no answer for 30 s`));
      }, 30_000);
      const end = (f) => (v) => { clearTimeout(late); f(v); };
      this.#open.set(id, { ok: end(ok), no: end(no) });
      this.#socket.send(JSON.stringify({ id, method, params }));
    });
  }

  close() { this.#socket.close(); }

  /** The value of an expression inside the page. */
  async ask(expression) {
    const r = await this.send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description || r.exceptionDetails.text);
    return r.result.value;
  }
  text(css) { return this.ask(`document.querySelector(${JSON.stringify(css)})?.innerText?.trim() ?? null`); }
  shown(css) {
    return this.ask(`(() => { const e = document.querySelector(${JSON.stringify(css)}); return !!e && e.getClientRects().length > 0; })()`);
  }

  /** Scrolls to a thing, waits until it stands still and nothing covers it, then presses the mouse on it. */
  async click(css, { button = "left", seconds = 15 } = {}) {
    const spot = await until(async () => {
      const look = () => this.ask(`(() => {
        const e = document.querySelector(${JSON.stringify(css)});
        if (!e || e.disabled || !e.getClientRects().length || e.closest(".forming")) return null;
        const r = e.getBoundingClientRect();
        const x = r.left + r.width / 2, y = r.top + r.height / 2;
        const top = document.elementFromPoint(x, y);
        return { x, y, free: !!top && (e.contains(top) || top.contains(e) && top.tagName === "LABEL") };
      })()`);
      await this.ask(`document.querySelector(${JSON.stringify(css)})?.scrollIntoView({ block: "center" })`);
      const a = await look();
      await wait(120);
      const b = await look();
      return a && b && b.free && Math.abs(a.x - b.x) < 1 && Math.abs(a.y - b.y) < 1 && b;
    }, { seconds, why: `“${css}” to be free to click` });
    const at = { x: spot.x, y: spot.y, button, clickCount: 1 };
    await this.send("Input.dispatchMouseEvent", { ...at, type: "mouseMoved", button: "none" });
    await this.send("Input.dispatchMouseEvent", { ...at, type: "mousePressed" });
    await this.send("Input.dispatchMouseEvent", { ...at, type: "mouseReleased" });
  }

  async key(key, code, { ctrl = false } = {}) {
    const k = { key, code: key.length === 1 ? `Key${key.toUpperCase()}` : key, windowsVirtualKeyCode: code, modifiers: ctrl ? 2 : 0 };
    await this.send("Input.dispatchKeyEvent", { ...k, type: "rawKeyDown" });
    await this.send("Input.dispatchKeyEvent", { ...k, type: "keyUp" });
  }

  async picture(file) {
    const { data } = await this.send("Page.captureScreenshot", { format: "png" });
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, Buffer.from(data, "base64"));
  }

  /** What sticks out of the window or is cut off, in words. Empty when all is well. */
  misfits() {
    return this.ask(`(() => {
      const bad = [], W = innerWidth, H = innerHeight;
      if (document.documentElement.scrollWidth > W + 1) bad.push("the page is wider than the window");
      const live = (e) => e.getClientRects().length && !e.closest(".hidden, .forming, [aria-hidden=true]");
      const name = (e) => (e.innerText || e.getAttribute("aria-label") || e.id || e.tagName).trim().slice(0, 40);
      for (const e of document.querySelectorAll(".app button, .modal:not(.hidden) button")) {
        if (!live(e)) continue;
        const r = e.getBoundingClientRect();
        if (r.left < -1 || r.right > W + 1) bad.push("a button sticks out: " + name(e));
        if (e.scrollWidth > e.clientWidth + 2 && getComputedStyle(e).overflowX !== "visible") bad.push("text is cut off in: " + name(e));
      }
      for (const e of document.querySelectorAll("#bar button")) {
        if (live(e) && e.getBoundingClientRect().bottom > H + 1) bad.push("below the window: " + name(e));
      }
      return bad;
    })()`);
  }
}
