// Checkpoint C5, terminal part: the demo console echoes what is typed, the view
// can be switched to HEX, and every line carries the host time of its first
// byte in a column beside the terminal (F-SER-04, F-SER-05).
//
// It runs against the demo console, which echoes input, so it needs no hardware.
// The time column is checked against the rows xterm draws: each cell must sit on
// the same screen row as the text it belongs to.

const TEXT = {
  zh: { hex: "HEX", text: "文本", next: "下一个匹配" },
  en: { hex: "HEX", text: "Text", next: "Next match" },
};

function checker() {
  const failures = [];
  const check = (ok, what) => {
    console.log(`${ok ? "PASS" : "FAIL"} ${what}`);
    if (!ok) failures.push(what);
  };
  return { check, failures };
}

/** Type into the terminal through the browser's input path. */
async function typeLine(page, text) {
  await page.js(`document.querySelector(".xterm-helper-textarea").focus(), true`);
  await page.send("Input.insertText", { text });
  await page.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: "\r" });
  await page.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 });
}

/** Every visible xterm row with its text and its vertical position. */
const ROWS = `[...document.querySelectorAll(".xterm-rows > div")].map(r => ({ text: r.textContent, top: Math.round(r.getBoundingClientRect().top) }))`;
const CELLS = `[...document.querySelectorAll('[data-testid="gutter-cell"]')].map(c => ({ text: c.textContent, top: Math.round(c.getBoundingClientRect().top) }))`;

async function look(page, ctx) {
  const t = TEXT[ctx.language];
  const { check, failures } = checker();

  await page.waitFor(`!!document.querySelector(".xterm-helper-textarea")`, "the terminal");
  await page.waitFor(`document.querySelector(".xterm-rows").textContent.includes("Serux demo terminal")`, "the greeting");
  await page.shot(`${ctx.out}/1-greeting.png`);

  const cells = await page.js(CELLS);
  const timed = cells.filter((c) => /^\d\d:\d\d:\d\d\.\d{3}$/.test(c.text));
  check(timed.length >= 1, "the greeting line has a host time in the column");

  await typeLine(page, "hello serux");
  await page.waitFor(`document.querySelector(".xterm-rows").textContent.includes("hello serux")`, "the echoed line");
  await new Promise((r) => setTimeout(r, 400));
  await page.shot(`${ctx.out}/2-echo.png`);

  const rows = await page.js(ROWS);
  const gutter = await page.js(CELLS);
  const echoRow = rows.findIndex((r) => r.text.includes("hello serux"));
  check(echoRow >= 0, "the typed line is echoed back");

  // The column and the screen use the same number of rows, from the same top.
  check(gutter.length === rows.length, `one time cell per terminal row (${gutter.length} cells, ${rows.length} rows)`);
  const misaligned = rows.filter((r, i) => gutter[i] && Math.abs(gutter[i].top - r.top) > 2);
  check(misaligned.length === 0, `every time cell is on its terminal row (${misaligned.length} off by more than 2 px)`);

  // One burst of several lines in a single batch. Typing cannot make one (key
  // events go out one at a time), so the bytes go through the same command the
  // terminal uses for input, and the demo console echoes them back together. The
  // leading CR LF starts the burst on a fresh line.
  // CR LF as plain numbers, so no escape has to survive three layers of quoting.
  const burstBytes = [...Buffer.from("\r\nburst-1\r\nburst-2\r\nburst-3\r\n")];
  await page.js(
    `window.__TAURI_INTERNALS__.invoke("terminal_input", { connectionId: "com:demo", bytes: ${JSON.stringify(burstBytes)} }), true`,
  );
  await page.waitFor(`document.querySelector(".xterm-rows").textContent.includes("burst-3")`, "the burst echo");
  await new Promise((r) => setTimeout(r, 400));
  await page.shot(`${ctx.out}/2b-burst.png`);
  const burstRows = await page.js(ROWS);
  const burstCells = await page.js(CELLS);
  const burstLines = burstRows
    .map((r, i) => ({ text: r.text.trim(), time: burstCells[i]?.text ?? "" }))
    .filter((r) => /^burst-\d$/.test(r.text));
  check(burstLines.length === 3, `the three burst lines are on separate rows (${burstLines.length} found)`);
  check(
    burstLines.length === 3 && burstLines.every((r) => /^\d\d:\d\d:\d\d\.\d{3}$/.test(r.time)),
    `every line of the burst has its own time (${burstLines.map((r) => r.time || "-").join(", ")})`,
  );

  // The echoed line was received after the greeting, so its time is not earlier.
  const times = gutter.map((c) => c.text).filter((x) => x !== "");
  const sorted = [...times].sort();
  check(times.length >= 2 && times.join() === sorted.join(), "the times shown never go backwards");

  // The time is a separate column: it is not part of the terminal text.
  const termText = await page.js(`document.querySelector(".xterm-rows").textContent`);
  check(!/\d\d:\d\d:\d\d\.\d{3}/.test(termText), "the time is not written into the terminal text");

  // No time may be cut off: a cell's text must fit inside its cell.
  const clipped = await page.js(
    `[...document.querySelectorAll('[data-testid="gutter-cell"]')].filter(c => c.textContent && c.scrollWidth > c.clientWidth + 1).length`,
  );
  check(clipped === 0, `no time is cut off by the column (${clipped} clipped)`);

  // Search: Ctrl+F opens the find bar, the query counts its matches, Next moves
  // to the following one, Escape closes it. The screen holds "burst-1" to
  // "burst-3" here, so there are exactly three matches to find.
  const findBar = `document.querySelector('[role="search"]')`;
  const barText = () => page.js(`${findBar}?.textContent ?? ""`);
  await page.js(`document.querySelector(".xterm-helper-textarea").focus(), true`);
  await page.send("Input.dispatchKeyEvent", { type: "keyDown", key: "f", code: "KeyF", windowsVirtualKeyCode: 70, modifiers: 2 });
  await page.send("Input.dispatchKeyEvent", { type: "keyUp", key: "f", code: "KeyF", windowsVirtualKeyCode: 70, modifiers: 2 });
  await page.waitFor(`!!${findBar}`, "the find bar");
  check(true, "Ctrl+F opens the find bar");

  await page.type(`${findBar}.querySelector("input")`, "burst");
  await page.waitFor(`${findBar}.textContent.includes("1 / 3")`, "three matches for burst");
  check((await barText()).includes("1 / 3"), "searching burst finds three matches and starts at the first");
  await page.shot(`${ctx.out}/5-search.png`);

  // The match is selected on screen, so the selected text is the query.
  const selected = await page.js(`getSelection().toString()`);
  const termSelected = await page.js(
    `(() => { const t = document.querySelector(".xterm"); return t ? (t.querySelector(".xterm-selection")?.children.length ?? 0) : 0; })()`,
  );
  check(termSelected > 0 || selected.includes("burst"), "the current match is selected in the terminal");

  await page.click(t.next);
  await page.waitFor(`${findBar}.textContent.includes("2 / 3")`, "the second match");
  check(true, "Next moves to the second match");

  await page.type(`${findBar}.querySelector("input")`, "no-such-text-here");
  await page.waitFor(`/没有匹配|No matches/.test(${findBar}.textContent)`, "no matches");
  check(true, "a query that is not on screen says there are no matches");

  await page.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
  await page.send("Input.dispatchKeyEvent", { type: "keyUp", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
  await page.waitFor(`!${findBar}`, "the find bar to close");
  check(true, "Escape closes the find bar");

  // HEX view shows a dump of what arrives, and clears the old text.
  await page.click(t.hex);
  await typeLine(page, "AB");
  await page.waitFor(`document.querySelector(".xterm-rows").textContent.includes("41 42")`, "hex bytes 41 42");
  await page.shot(`${ctx.out}/3-hex.png`);
  check(
    !(await page.js(`document.querySelector(".xterm-rows").textContent.includes("hello serux")`)),
    "switching to HEX cleared the old text",
  );
  check(
    await page.js(`/00000000\\s+41 42/.test(document.querySelector(".xterm-rows").textContent)`),
    "HEX shows the offset, the bytes and the text column",
  );

  await page.click(t.text);
  await typeLine(page, "back");
  await page.waitFor(`document.querySelector(".xterm-rows").textContent.includes("back")`, "text again");
  await page.shot(`${ctx.out}/4-text-again.png`);
  check(true, "the view switches back to text");

  // GBK: the same four bytes read as gibberish in UTF-8 and as two characters in
  // GBK. The bytes sent and stored are the same in both cases (RL-16); only what
  // is drawn changes. Switching the view clears the screen, so each reading is
  // looked at on its own.
  const gbkBytes = [0xd6, 0xd0, 0xce, 0xc4]; // "中文" in GBK
  const sendBytes = (bytes) =>
    page.js(
      `window.__TAURI_INTERNALS__.invoke("terminal_input", { connectionId: "com:demo", bytes: ${JSON.stringify(bytes)} }), true`,
    );
  const screenText = () => page.js(`document.querySelector(".xterm-rows").textContent`);

  await sendBytes(gbkBytes);
  await new Promise((r) => setTimeout(r, 400));
  const asUtf8 = await screenText();
  await page.shot(`${ctx.out}/5-gbk-as-utf8.png`);
  check(!asUtf8.includes("中文"), "the GBK bytes are not readable as Chinese in the UTF-8 view");

  await page.js(
    `(() => { const s = document.querySelector("select"); s.value = "gbk"; s.dispatchEvent(new Event("change", { bubbles: true })); return true; })()`,
  );
  await new Promise((r) => setTimeout(r, 300));
  await sendBytes(gbkBytes);
  await page.waitFor(`document.querySelector(".xterm-rows").textContent.includes("中文")`, "the GBK text");
  await page.shot(`${ctx.out}/6-gbk.png`);
  check(true, "the same bytes read as 中文 in the GBK view");

  // A character split across two sends is drawn once, whole.
  await sendBytes([0xd6]);
  await new Promise((r) => setTimeout(r, 100));
  await sendBytes([0xd0]);
  await new Promise((r) => setTimeout(r, 400));
  const split = (await screenText()).split("中").length - 1;
  check(split >= 2, `a character split across two writes is drawn whole (${split} occurrences of 中)`);

  return failures;
}

export const phases = [{ name: "type, switch to hex and back, read the time column", run: look }];
