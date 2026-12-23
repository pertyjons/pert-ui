// Drives the checks application in installed browsers over their own remote
// protocols (Chrome DevTools, WebDriver BiDi), so the input is the browser's.
// Node 22 or later is the only requirement. `scripts/gate.sh web-browser`
// builds the application and calls this with the served directory.
//
//   node run.mjs <directory> [chrome|firefox] [name filter]
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { extname, join, normalize } from "node:path";

const [directory, browser = "chrome", filter = ""] = process.argv.slice(2);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function connect(url) {
  const socket = new WebSocket(url);
  const pending = new Map();
  let serial = 0;
  socket.onmessage = ({ data }) => {
    const reply = JSON.parse(data);
    const call = pending.get(reply.id);
    if (!call) return;
    pending.delete(reply.id);
    if (reply.error) call.reject(new Error(`${call.method}: ${JSON.stringify(reply)}`));
    else call.resolve(reply.result);
  };
  socket.onclose = () => {
    for (const call of pending.values()) call.reject(new Error(`${call.method}: the browser is gone`));
    pending.clear();
  };
  const send = (method, params = {}, extra = {}) =>
    new Promise((resolve, reject) => {
      const id = ++serial;
      const timer = setTimeout(() => {
        pending.delete(id);
        reject(new Error(`${method}: no reply`));
      }, 20000);
      const settled = (f) => (value) => { clearTimeout(timer); f(value); };
      pending.set(id, { method, resolve: settled(resolve), reject: settled(reject) });
      socket.send(JSON.stringify({ id, method, params, ...extra }));
    });
  return new Promise((resolve, reject) => {
    socket.onopen = () => resolve({ send, close: () => socket.close() });
    socket.onerror = () => reject(new Error(`cannot connect to ${url}`));
  });
}

let started;
/** Starts a browser and resolves with the address it announces on stderr. */
function launch(command, args, pattern) {
  const child = spawn(command, args, { stdio: ["ignore", "ignore", "pipe"] });
  started = child;
  const address = new Promise((resolve, reject) => {
    let output = "";
    const timer = setTimeout(() => reject(new Error(`${command} did not start:\n${output}`)), 30000);
    child.on("error", reject);
    child.on("exit", () => reject(new Error(`${command} exited:\n${output}`)));
    child.stderr.on("data", (data) => {
      output += data;
      const match = output.match(pattern);
      if (match) {
        clearTimeout(timer);
        resolve(match[1]);
      }
    });
  });
  return address;
}

const BUTTONS = ["left", "middle", "right"];
const MASKS = [1, 4, 2];

async function chrome(profile) {
  const address = launch(
    process.env.CHROME ?? "google-chrome",
    ["--headless=new", "--remote-debugging-port=0", `--user-data-dir=${profile}`, "--no-first-run", "about:blank"],
    /DevTools listening on (ws:\S+)/,
  );
  const { send, close } = await connect(await address);
  const { targetId } = await send("Target.createTarget", { url: "about:blank" });
  const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
  const page = (method, params) => send(method, params, { sessionId });
  await page("Page.enable");
  let mask = 0;
  let modifiers = 0;
  const flags = { Alt: 1, Control: 2, Meta: 4, Shift: 8 };
  return {
    close,
    focus: true,
    open: (url) => { mask = 0; modifiers = 0; return page("Page.navigate", { url }); },
    async evaluate(expression) {
      const { result, exceptionDetails } = await page("Runtime.evaluate", {
        expression, awaitPromise: true, returnByValue: true, userGesture: true,
      });
      if (exceptionDetails) throw new Error(result.description ?? String(result.value));
      return result.value;
    },
    move: (x, y) => page("Input.dispatchMouseEvent", { type: "mouseMoved", x, y, buttons: mask }),
    button(down, x, y, button) {
      if (down) mask |= MASKS[button];
      else mask &= ~MASKS[button];
      return page("Input.dispatchMouseEvent", {
        type: down ? "mousePressed" : "mouseReleased", x, y, button: BUTTONS[button], buttons: mask, clickCount: 1,
      });
    },
    key(down, key, code) {
      if (flags[key]) modifiers = down ? modifiers | flags[key] : modifiers & ~flags[key];
      const text = key.length === 1 && !(modifiers & 6) ? key : undefined;
      const windowsVirtualKeyCode = /^(Key|Digit)/.test(code) ? code.at(-1).charCodeAt(0) : { Control: 17, Shift: 16, Meta: 91, End: 35 }[key];
      return page("Input.dispatchKeyEvent", {
        type: down ? (text ? "keyDown" : "rawKeyDown") : "keyUp", key, code, text, modifiers, windowsVirtualKeyCode,
      });
    },
    compose: (text) => page("Input.imeSetComposition", { text, selectionStart: text.length, selectionEnd: text.length }),
    commit: (text) => page("Input.insertText", { text }),
  };
}

async function firefox(profile) {
  const address = launch(
    process.env.FIREFOX ?? "firefox",
    ["--headless", "--no-remote", "--remote-debugging-port=0", "--profile", profile, "about:blank"],
    /WebDriver BiDi listening on (ws:\S+)/,
  );
  const { send, close } = await connect(`${await address}/session`);
  await send("session.new", { capabilities: {} });
  const { contexts } = await send("browsingContext.getTree");
  const { context } = contexts[0];
  const special = { End: "\uE010", Control: "\uE009", Shift: "\uE008", Meta: "\uE03D" };
  const perform = (id, type, action) =>
    send("input.performActions", { context, actions: [{ type, id, actions: [action] }] });
  // Its headless page never has focus, and BiDi has no composition input, so
  // the checks that need them are skipped.
  return {
    close,
    async open(url) {
      await send("input.releaseActions", { context });
      await send("browsingContext.navigate", { context, url, wait: "complete" });
    },
    async evaluate(expression) {
      // JSON keeps the protocol's typed values out of the checks.
      const { result, exceptionDetails } = await send("script.evaluate", {
        expression: `(async () => JSON.stringify(await (${expression})) ?? "null")()`,
        target: { context }, awaitPromise: true, userActivation: true,
      });
      if (exceptionDetails) throw new Error(exceptionDetails.text);
      return JSON.parse(result.value);
    },
    move: (x, y) => perform("mouse", "pointer", { type: "pointerMove", x: Math.round(x), y: Math.round(y) }),
    async button(down, x, y, button) {
      await this.move(x, y);
      await perform("mouse", "pointer", { type: down ? "pointerDown" : "pointerUp", button });
    },
    key: (down, key) => perform("keys", "key", { type: down ? "keyDown" : "keyUp", value: special[key] ?? key }),
  };
}

const TYPES = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".ttf": "font/ttf" };
const server = createServer(async (request, response) => {
  const path = normalize(new URL(request.url, "http://localhost").pathname);
  try {
    const body = await readFile(join(directory, path));
    response.writeHead(200, { "content-type": TYPES[extname(path)] ?? "application/octet-stream" });
    response.end(body);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
const profile = await mkdtemp(join(tmpdir(), "pert-ui-web-"));

let driver;
const evaluate = (expression) => driver.evaluate(expression);
async function until(expression, what = expression) {
  for (let tries = 0; tries < 200; tries += 1) {
    if (await evaluate(expression)) return;
    await sleep(25);
  }
  throw new Error(`timed out waiting for ${what}`);
}
/** Two frames, enough for input to be handled and presented. */
const settle = () => evaluate("new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r(true))))");
/** The host's hidden input element, which goes when the session ends. */
const IME = `document.querySelector("textarea[aria-hidden]")`;

/** Exactly one error was logged, the one of a cleanup that fails in `end`. */
async function onlyCleanupError() {
  const errors = await evaluate("errors.splice(0)");
  if (errors.length !== 1 || !errors[0].includes("(shutdown)")) {
    throw new Error(JSON.stringify(errors));
  }
}

async function equal(expression, expected) {
  await settle();
  const actual = JSON.stringify(await evaluate(expression));
  if (actual !== JSON.stringify(expected)) {
    throw new Error(`${expression}: expected ${JSON.stringify(expected)}, got ${actual}`);
  }
}
async function press(key, code) {
  await driver.key(true, key, code);
  await driver.key(false, key, code);
}
async function click(name) {
  const [x, y] = await evaluate(`Array.from(app.center("${name}"))`);
  await driver.button(true, x, y, 0);
  await driver.button(false, x, y, 0);
  await settle();
}
/** Pastes through a constructed event: the system clipboard stays untouched. */
const paste = (fill) => evaluate(`(() => {
  const data = new DataTransfer();
  ${fill}
  const event = new ClipboardEvent("paste", { bubbles: true, cancelable: true });
  // Firefox drops the data a page passes to the constructor.
  Object.defineProperty(event, "clipboardData", { value: data });
  document.activeElement.dispatchEvent(event);
  return true;
})()`);
const pointer = (type, init) => evaluate(`(() => {
  const [x, y] = app.center("probe");
  document.getElementById("canvas").dispatchEvent(new PointerEvent("${type}", {
    pointerId: 1, pointerType: "mouse", isPrimary: true, clientX: x, clientY: y, bubbles: true, ...${JSON.stringify(init)},
  }));
  return true;
})()`);
const showPage = (visible) => evaluate(`(() => {
  Object.defineProperty(document, "hidden", { value: ${!visible}, configurable: true });
  document.dispatchEvent(new Event("visibilitychange"));
  return true;
})()`);
const TEXTS = "app.texts()";

const checks = [
  ["typed text reaches the focused field", async () => {
    await click("first");
    await press("a", "KeyA");
    await equal(TEXTS, ["a", ""]);
  }],
  ["a shortcut that focuses a field does not type into it", async () => {
    await press("k", "KeyK");
    await equal("app.focused()", "first");
    await equal(TEXTS, ["", ""]);
    await press("b", "KeyB");
    await equal(TEXTS, ["b", ""]);
  }],
  ["a composition commits once", async () => {
    await click("first");
    await driver.compose("k");
    await driver.compose("か");
    await equal(TEXTS, ["", ""]);
    await driver.commit("か");
    await equal(TEXTS, ["か", ""]);
    await press("a", "KeyA");
    await equal(TEXTS, ["かa", ""]);
  }, "compose"],
  ["an emptied composition still commits", async () => {
    await click("first");
    await driver.compose("k");
    await driver.compose("");
    await driver.compose("さ");
    await driver.commit("さ");
    await equal(TEXTS, ["さ", ""]);
  }, "compose"],
  ["a composition never follows focus to another field", async () => {
    await click("first");
    await driver.compose("か");
    await evaluate(`app.focus("second")`);
    await until(`app.focused() === "second"`);
    await equal(TEXTS, ["", ""]);
    await press("b", "KeyB");
    await equal(TEXTS, ["", "b"]);
    await driver.compose("さ");
    await driver.commit("さ");
    await equal(TEXTS, ["", "bさ"]);
  }, "compose"],
  ["a composition ends when its field loses focus to nothing", async () => {
    await click("first");
    await driver.compose("か");
    await click("probe");
    await click("second");
    await press("c", "KeyC");
    await equal("app.texts()[1]", "c");
  }, "compose"],
  ["a hidden page (simulated) ends its composition and restores focus when shown", async () => {
    await click("second");
    await driver.compose("か");
    await showPage(false);
    await showPage(true);
    await equal("app.focused()", "second");
    await equal(TEXTS, ["", ""]);
    await press("d", "KeyD");
    await equal(TEXTS, ["", "d"]);
  }, "compose"],
  ["focus returns to the field after the page loses it", async () => {
    await click("second");
    await evaluate(`document.getElementById("outside").focus()`);
    await equal("app.focused()", "");
    await evaluate(`document.getElementById("canvas").focus()`);
    await equal("app.focused()", "second");
    await press("e", "KeyE");
    await equal(TEXTS, ["", "e"]);
  }, "focus"],
  ["buttons pressed and released together are each reported", async () => {
    const [x, y] = await evaluate(`Array.from(app.center("probe"))`);
    await driver.move(x, y);
    await driver.button(true, x, y, 0);
    await driver.button(true, x, y, 2);
    await driver.button(false, x, y, 0);
    await driver.button(false, x, y, 2);
    await equal("app.log()", ["+Primary", "+Secondary", "-Primary", "-Secondary"]);
  }],
  ["a repeated Command shortcut runs each time on macOS", async () => {
    // macOS browsers send no keyup for a key released while Command is held.
    await driver.key(true, "Meta", "MetaLeft");
    for (let run = 0; run < 2; run += 1) {
      await evaluate(`document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "j", code: "KeyJ", metaKey: true, bubbles: true, cancelable: true }))`);
    }
    await equal("app.holds_j()", true);
    await driver.key(false, "Meta", "MetaLeft");
    await equal("app.runs()", 2);
    await equal("app.holds_j()", false);
    await click("first");
    await press("j", "KeyJ");
    await equal(TEXTS, ["j", ""]);
  }, null, "?platform=MacIntel"],
  ["a shifted digit matches its shortcut", async () => {
    await evaluate(`document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "!", code: "Digit1", ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }))`);
    await equal("app.runs()", 1);
  }],
  ["pasting an image does not paste earlier text", async () => {
    await click("first");
    await paste(`data.setData("text/plain", "old");`);
    await equal(TEXTS, ["old", ""]);
    await paste(`data.items.add(new File(["x"], "x.png", { type: "image/png" }));`);
    await equal(TEXTS, ["old", ""]);
  }],
  ["paste works while V is still held for another shortcut", async () => {
    await click("first");
    await evaluate(`document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "v", code: "KeyV", metaKey: true, shiftKey: true, bubbles: true, cancelable: true }))`);
    await equal("app.runs()", 1);
    await paste(`data.setData("text/plain", "new");`);
    await equal(TEXTS, ["new", ""]);
  }, null, "?platform=MacIntel"],
  ["text copied here pastes while the browser's clipboard is empty", async () => {
    await click("first");
    await press("a", "KeyA");
    await driver.key(true, "Control", "ControlLeft");
    await press("a", "KeyA");
    await press("c", "KeyC");
    await driver.key(false, "Control", "ControlLeft");
    await press("End", "End");
    await paste("");
    await equal(TEXTS, ["aa", ""]);
  }],
  ["a hook may flush ahead of the host's clock", async () => {
    await evaluate("app.run_ahead()");
    await settle();
    await evaluate(`app.focus("first")`);
    await settle();
  }],
  ...["update", "paint"].map((step) => [`a failing ${step} is retried with pauses and recovers`, async () => {
    const [failedBefore, drawn, framesBefore] = await evaluate("[...app.paints(), requested]");
    await evaluate(`app.fail("${step}")`);
    await sleep(1000);
    const [failed, , frames] = await evaluate("[...app.paints(), requested]");
    if (failed - failedBefore < 2 || failed - failedBefore > 10) throw new Error(`${failed - failedBefore} attempts in a second`);
    if (frames - framesBefore > 20) throw new Error(`${frames - framesBefore} frames in a second`);
    await evaluate(`(app.fail(""), errors.splice(0).length)`);
    await until(`app.paints()[1] > ${drawn}`, "a finished paint");
  }]),
  ["timers keep running while a paint fails", async () => {
    await evaluate(`app.fail("paint")`);
    await sleep(800); // The next attempt is then more than 700 ms away.
    await evaluate("app.start_ticks()");
    await sleep(500);
    const ticks = await evaluate("app.ticks()");
    if (ticks < 5) throw new Error(`${ticks} ticks in half a second`);
    await evaluate(`(app.fail(""), errors.splice(0).length)`);
  }],
  ["a value sent from outside wakes the page", async () => {
    await evaluate("(app.send(1), app.send(2), true)");
    await until("app.received() === 3", "both values");
    await evaluate("app.send_inside(4)");
    await until("app.received() === 7", "the third value");
    await evaluate("Promise.resolve().then(() => { app.send(8); return true; })");
    await until("app.received() === 15", "the fourth value");
  }],
  ["a hidden page keeps the application's work going without drawing", async () => {
    await showPage(false);
    const painted = await evaluate("app.paints()[1]");
    // Nothing else is due, so only the send can wake the page.
    await evaluate("app.send(1)");
    await until("app.received() === 1", "the value");
    await evaluate("app.start_ticks()");
    await until("app.ticks() >= 5", "the ticks");
    await evaluate(`app.fail("")`);
    await equal("app.paints()[1]", painted);
    await showPage(true);
    await evaluate(`app.fail("paint")`);
    await until("app.paints()[0] > 0", "a paint once shown");
    await evaluate(`(app.fail(""), errors.splice(0).length)`);
  }],
  ["an ended session returns or logs what its cleanup reported", async () => {
    const reported = await evaluate(`app.end("")`);
    if (reported.length !== 1) throw new Error(JSON.stringify(reported));
    await equal("errors", []);
    if (!(await evaluate("(() => { try { app.send(1); return false; } catch { return true; } })()"))) {
      throw new Error("an ended session accepts values");
    }
  }],
  ["a dropped session logs what its cleanup reported", async () => {
    await evaluate(`app.end("outside")`);
    await onlyCleanupError();
  }],
  ["a session dropped inside its own frame still ends", async () => {
    await evaluate(`app.end("inside")`);
    await until("errors.length > 0", "the cleanup's error");
    await onlyCleanupError();
    if (!(await evaluate("(() => { try { app.send(1); return false; } catch { return true; } })()"))) {
      throw new Error("an ended session accepts values");
    }
  }],
  ["a runtime the application shut down is not flushed again and again", async () => {
    await evaluate("app.close_runtime()");
    await until(`!${IME}`, "the session's end");
    await sleep(500);
    await equal("errors", []);
  }],
  ["a runtime shut down while the page is hidden ends its session", async () => {
    await showPage(false);
    await equal(`Boolean(${IME})`, true);
    await evaluate("app.send(1000)");
    await until(`!${IME}`, "the session's end");
    await equal("errors", []);
  }],
  ["a refused animation frame is requested again", async () => {
    await sleep(200);
    await evaluate(`(() => {
      const request = window.requestAnimationFrame;
      window.requestAnimationFrame = () => {
        throw new Error("refused");
      };
      app.send(1);
      setTimeout(() => app.request_frame(), 100);
      setTimeout(() => { window.requestAnimationFrame = request; }, 200);
    })()`);
    await until("app.received() === 1", "the value");
    const errors = await evaluate("errors.splice(0)");
    if (errors.length !== 1 || !errors[0].includes("requestAnimationFrame")) {
      throw new Error(JSON.stringify(errors));
    }
  }],
  ["a page control keeps its focus when the application moves its own", async () => {
    await click("probe");
    await evaluate(`document.getElementById("outside").focus()`);
    await evaluate(`app.focus("first")`);
    await equal("app.focused()", "first");
    await equal("document.activeElement.id", "outside");
    await evaluate(`document.getElementById("canvas").focus()`);
    await settle();
    await press("f", "KeyF");
    await equal(TEXTS, ["f", ""]);
  }, "focus"],
  ["a press into the canvas chooses the focus itself", async () => {
    await click("first");
    await evaluate(`document.getElementById("outside").focus()`);
    await click("probe");
    await equal("app.focused()", "");
  }, "focus"],
  ["dictation while a key is held is inserted", async () => {
    await click("first");
    await driver.key(true, " ", "Space");
    await evaluate(`(() => {
      document.activeElement.value = "said";
      document.activeElement.dispatchEvent(new InputEvent("input", { inputType: "insertText", data: "said", bubbles: true }));
      return true;
    })()`);
    await driver.key(false, " ", "Space");
    await equal(TEXTS, [" said", ""]);
  }],
  ["a press after an interrupted one is reported", async () => {
    await pointer("pointerdown", { button: 0, buttons: 1 });
    await pointer("pointercancel", {});
    await pointer("pointerdown", { button: 0, buttons: 1 });
    await pointer("pointerup", { button: 0, buttons: 0 });
    await equal("app.log()", ["+Primary", "+Primary", "-Primary"]);
    await pointer("pointerdown", { button: 0, buttons: 1 });
    await evaluate(`window.dispatchEvent(new FocusEvent("blur"))`);
    await pointer("pointerdown", { button: 0, buttons: 1 });
    await pointer("pointerup", { button: 0, buttons: 0 });
    await equal("app.log()", ["+Primary", "+Primary", "-Primary"]);
  }],
  ["another pointer does not end a held press", async () => {
    await pointer("pointerdown", { button: 0, buttons: 1 });
    await pointer("pointermove", { pointerId: 9, pointerType: "pen", button: -1, buttons: 0 });
    await equal("app.log()", ["+Primary"]);
    await pointer("pointerup", { button: 0, buttons: 0 });
    await equal("app.log()", ["-Primary"]);
  }],
  ["a canvas past a renderer's limits is drawn at a lower scale", async () => {
    const size = `[document.getElementById("canvas").width, document.getElementById("canvas").height]`;
    const resize = (width, height) => evaluate(`(() => {
      Object.assign(document.getElementById("canvas").style, { width: "${width}px", height: "${height}px" });
      app.sync_size();
      return true;
    })()`);
    await resize(20000, 100);
    await equal(size, [16384, 81]);
    await until("app.presented().join() === '16384,81'", "the frame");
    // Rounded first, this one would keep one row of pixels too many.
    await resize(3900.25, 4302.25);
    await equal(`(([w, h]) => w * h <= 4096 * 4096 && w * h > 4090 * 4090)(${size})`, true);
  }],
];

let failures = 0;
await readFile(join(directory, "pkg/app_bg.wasm")); // fail early when not built
try {
  driver = await { chrome, firefox }[browser](profile);
  for (const [name, run, needs, query = ""] of checks) {
    if (!name.includes(filter)) continue;
    if (needs && !driver[needs]) {
      console.log(`skip  ${name} (no ${needs} in headless ${browser})`);
      continue;
    }
    try {
      await driver.open(`${origin}/index.html${query}`);
      await until("Boolean(window.app || window.failed)", "the application");
      const failed = await evaluate("window.failed ?? null");
      if (failed) throw new Error(failed);
      await settle();
      await run();
      await equal("errors", []);
      console.log(`ok    ${name}`);
    } catch (error) {
      failures += 1;
      console.log(`FAIL  ${name}\n      ${error.message}`);
      const errors = await evaluate("window.errors ?? []").catch(() => []);
      for (const line of errors.slice(0, 3)) console.log(`      console: ${line}`);
    }
  }
} finally {
  driver?.close();
  if (started?.exitCode === null && started.pid) {
    const exited = new Promise((resolve) => started.once("exit", resolve));
    started.kill();
    await exited;
  }
  server.close();
  await rm(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
console.log(`${browser}: ${failures} failed`);
process.exit(failures ? 1 : 0);
