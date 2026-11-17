// Minimal Chrome DevTools Protocol driver for the Serux WebView2 window.
// No dependencies: Node 22 has a built-in WebSocket client. WebView2 exposes
// the protocol when it is started with --remote-debugging-port, which
// e2e/run.mjs sets for the window it launches (and only for that window).

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Attach to the page the Serux window shows, waiting until it is up. */
export async function connect(port, timeoutMs = 90000) {
  const end = Date.now() + timeoutMs;
  let target = null;
  while (Date.now() < end && target === null) {
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
      target = list.find((t) => t.type === "page" && t.url.includes("localhost:1420")) ?? null;
    } catch {
      // The window is not up yet.
    }
    if (target === null) await sleep(500);
  }
  if (target === null) throw new Error(`no page target on port ${port}`);

  const ws = new WebSocket(target.webSocketDebuggerUrl);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = () => reject(new Error("websocket error"));
  });
  let nextId = 0;
  const pending = new Map();
  ws.onmessage = (event) => {
    const message = JSON.parse(event.data);
    const waiter = message.id === undefined ? undefined : pending.get(message.id);
    if (waiter === undefined) return;
    pending.delete(message.id);
    if (message.error) waiter.reject(new Error(message.error.message));
    else waiter.resolve(message.result);
  };
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = ++nextId;
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });

  const js = async (expression) => {
    const r = await send("Runtime.evaluate", {
      expression,
      returnByValue: true,
      awaitPromise: true,
    });
    if (r.exceptionDetails) {
      throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    }
    return r.result.value;
  };

  const waitFor = async (expression, what, ms = 15000) => {
    const stop = Date.now() + ms;
    while (Date.now() < stop) {
      if (await js(expression)) return;
      await sleep(150);
    }
    throw new Error(`timed out waiting for: ${what}`);
  };

  // A button is found by its aria-label or its visible text.
  const buttonExpr = (label, exact) =>
    `(()=>{const L=${JSON.stringify(label)};return [...document.querySelectorAll('button')].find(b=>{const t=(b.getAttribute('aria-label')||b.textContent||'').trim();return ${
      exact ? "t===L" : "t.includes(L)"
    };});})()`;
  const hasButton = (label, exact = true) => js(`!!${buttonExpr(label, exact)}`);
  const click = async (label, exact = true) => {
    await waitFor(`!!${buttonExpr(label, exact)}`, `button ${label}`);
    await js(`${buttonExpr(label, exact)}.click(), true`);
  };

  // Typing goes through the browser's input path, so React sees real input events.
  const type = async (focusExpr, text) => {
    await js(`(()=>{const e=${focusExpr};e.focus();e.select&&e.select();return true})()`);
    await send("Input.insertText", { text });
  };
  const inputByLabel = (startsWith) =>
    `(()=>{const l=[...document.querySelectorAll('label')].find(l=>l.textContent.trim().startsWith(${JSON.stringify(
      startsWith,
    )}));return l?document.getElementById(l.htmlFor):null;})()`;

  const shot = async (file) => {
    const r = await send("Page.captureScreenshot", { format: "png" });
    (await import("node:fs")).writeFileSync(file, Buffer.from(r.data, "base64"));
  };

  return {
    send,
    js,
    waitFor,
    click,
    hasButton,
    type,
    inputByLabel,
    shot,
    text: () => js("document.body.innerText"),
    close: () => ws.close(),
  };
}
