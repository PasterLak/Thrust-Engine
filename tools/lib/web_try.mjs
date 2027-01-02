import { spawn } from "node:child_process";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { serve } from "./web_serve.mjs";

const PLACES = {
  chrome: "C:/Program Files/Google/Chrome/Application/chrome.exe",
  edge: "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
  firefox: "C:/Program Files/Mozilla Firefox/firefox.exe",
};
const [folder, name, query, picture, seconds = "40"] = process.argv.slice(2);
const place = PLACES[name];
const profile = await mkdtemp(join(tmpdir(), "thrust-web-"));
const server = await serve(folder, 0);
const page = `http://localhost:${server.address().port}/?${query}`;
const firefox = name === "firefox";
const flags = firefox
  ? ["--headless", "--no-remote", "--profile", profile, "--remote-debugging-port", "0", "--width", "1280", "--height", "720", "about:blank"]
  : ["--headless=new", `--user-data-dir=${profile}`, "--remote-debugging-port=0", "--no-first-run", "--no-default-browser-check", "--disable-extensions", "--disable-background-networking", "--disable-sync", "--mute-audio", "--use-angle=d3d11", "--window-size=1280,720", "about:blank"];
const browser = spawn(place, flags, { stdio: ["ignore", "ignore", "pipe"] });
const ended = new Promise((resolve) => browser.once("exit", resolve));

const address = await new Promise((resolve, reject) => {
  let heard = "";
  browser.stderr.on("data", (data) => {
    heard += data;
    const found = heard.match(/(?:DevTools|WebDriver BiDi) listening on (ws:\S+)/);
    if (found) resolve(found[1]);
  });
  browser.once("exit", () => reject(new Error("the browser closed early")));
  setTimeout(() => reject(new Error("the browser does not answer")), 20000);
});

const socket = new WebSocket(firefox ? `${address}/session` : address);
await new Promise((resolve) => socket.addEventListener("open", resolve));
let last = 0;
const waiting = new Map();
const listeners = new Set();
socket.addEventListener("message", ({ data }) => {
  const message = JSON.parse(data);
  const answer = waiting.get(message.id);
  if (answer) {
    waiting.delete(message.id);
    if (message.error) answer.reject(new Error(JSON.stringify(message)));
    else answer.resolve(message.result);
  } else {
    listeners.forEach((listener) => listener(message));
  }
});
const send = (method, params = {}, sessionId) =>
  new Promise((resolve, reject) => {
    waiting.set(++last, { resolve, reject });
    socket.send(JSON.stringify({ id: last, method, params, sessionId }));
  });

let finish;
let finished;
const expect = () => (finished = new Promise((resolve) => {
  finish = resolve;
  setTimeout(() => resolve(false), Number(seconds) * 1000);
}));
expect();
const pause = (time) => new Promise((resolve) => setTimeout(resolve, time));
const lines = new Map();
let losing = false;
const heard = (told, text) => {
  const level = losing && text.includes("took the graphics c") ? "expected" : told;
  const line = `${level}: ${text}`;
  if (lines.has(line) || lines.size < 40) lines.set(line, (lines.get(line) ?? 0) + 1);
  if (/^report /.test(text)) finish(true);
  if (!losing && (level === "error" || level === "exception")) setTimeout(() => finish(false), 1000);
};

let passed = false;
try {
  let shot, size, keys, touch, evaluate, load;
  if (firefox) {
    await send("session.new", { capabilities: {} });
    let context;
    for (let tries = 0; !context && tries < 100; tries++) {
      context = (await send("browsingContext.getTree")).contexts[0]?.context;
      if (!context) await pause(100);
    }
    listeners.add(({ method, params }) => {
      if (method === "log.entryAdded") heard(params.level, params.text ?? "");
    });
    await send("session.subscribe", { events: ["log.entryAdded"] });
    await send("browsingContext.setViewport", { context, viewport: { width: 1280, height: 720 } });
    load = () => send("browsingContext.navigate", { context, url: page, wait: "none" });
    size = (width, height) => send("browsingContext.setViewport", { context, viewport: { width, height } });
    keys = async (value) => {
      const act = (actions) => send("input.performActions", { context, actions: [{ type: "key", id: "keys", actions }] });
      await act([{ type: "keyDown", value }]);
      await pause(1000);
      await act([{ type: "keyUp", value }]);
    };
    touch = (from, to) => send("input.performActions", { context, actions: [{ type: "pointer", id: "finger", parameters: { pointerType: "touch" }, actions: [
      { type: "pointerMove", x: from[0], y: from[1] },
      { type: "pointerDown", button: 0 },
      { type: "pointerMove", x: to[0], y: to[1], duration: 300 },
      { type: "pointerUp", button: 0 },
    ] }] });
    evaluate = async (expression) => (await send("script.evaluate", { expression, target: { context }, awaitPromise: false })).result.value;
    shot = async () => (await send("browsingContext.captureScreenshot", { context })).data;
  } else {
    const { targetInfos } = await send("Target.getTargets");
    const { targetId } = targetInfos.find((target) => target.type === "page");
    const { sessionId } = await send("Target.attachToTarget", { targetId, flatten: true });
    listeners.add(({ method, params }) => {
      if (method === "Runtime.consoleAPICalled") heard(params.type, params.args.map((part) => part.value ?? part.description).join(" "));
      if (method === "Runtime.exceptionThrown") heard("exception", params.exceptionDetails.exception?.description ?? params.exceptionDetails.text);
      if (method === "Log.entryAdded") heard(params.entry.level, `${params.entry.text} ${params.entry.url ?? ""}`);
    });
    await send("Runtime.enable", {}, sessionId);
    await send("Log.enable", {}, sessionId);
    await send("Emulation.setDeviceMetricsOverride", { width: 1280, height: 720, deviceScaleFactor: 1, mobile: false }, sessionId);
    load = () => send("Page.navigate", { url: page }, sessionId);
    size = (width, height) => send("Emulation.setDeviceMetricsOverride", { width, height, deviceScaleFactor: 1, mobile: false }, sessionId);
    keys = async (key) => {
      const press = (type) => send("Input.dispatchKeyEvent", { type, key, code: `Key${key.toUpperCase()}`, windowsVirtualKeyCode: key.toUpperCase().charCodeAt(0) }, sessionId);
      await press("keyDown");
      await pause(1000);
      await press("keyUp");
    };
    touch = async (from, to) => {
      const move = (type, points) => send("Input.dispatchTouchEvent", { type, touchPoints: points.map(([x, y]) => ({ x, y })) }, sessionId);
      await move("touchStart", [from]);
      await move("touchMove", [to]);
      await pause(200);
      await move("touchEnd", []);
    };
    evaluate = async (expression) => (await send("Runtime.evaluate", { expression }, sessionId)).result.value;
    shot = async () => (await send("Page.captureScreenshot", { format: "png" }, sessionId)).data;
  }
  await load();
  passed = await finished;
  let before = await shot();
  await writeFile(picture, Buffer.from(before, "base64"));
  const changed = async (what) => {
    await pause(300);
    const after = await shot();
    lines.set(`${what}: the picture ${after === before ? "stays" : "changes"}`, 1);
    before = after;
  };
  if (passed) {
    for (const expected of ["save kept true"])
      if (![...lines.keys()].some((line) => line.endsWith(expected))) lines.set(`missing: ${expected}`, 1);
    await changed("nothing");
    await keys("w");
    await changed("key W");
    if (![...lines.keys()].some((line) => /: sound /.test(line))) lines.set("no sound was mixed after a key", 1);
    await evaluate(`(() => {
      const button = (place) => ({ pressed: place === 0, touched: place === 0, value: place === 0 ? 1 : 0 });
      const vibrationActuator = { playEffect: (kind, { weakMagnitude }) => (console.log("shakes " + kind + " " + weakMagnitude.toFixed(1)), Promise.resolve("complete")) };
      const pad = { index: 0, connected: true, mapping: "standard", axes: [0, -1, 0, 0], buttons: Array.from({ length: 17 }, (_, place) => button(place)), vibrationActuator };
      navigator.getGamepads = () => [pad, null, null, null];
      setTimeout(() => (pad.buttons[0] = button(1)), 400);
      setTimeout(() => (navigator.getGamepads = () => [null, null, null, null]), 700);
    })()`);
    await pause(900);
    for (const expected of ["gamepad button, stick [0.0, 1.0]", "shakes dual-rumble 0.4", "shakes dual-rumble 0.0"])
      if (![...lines.keys()].some((line) => line.endsWith(expected))) lines.set(`missing: ${expected}`, 1);
    await touch([900, 400], [1000, 400]);
    await changed("finger");
    await size(900, 600);
    await pause(500);
    lines.set(`canvas after a resize to 900x600: ${await evaluate("(({ width, height }) => `${width}x${height}`)(document.getElementById('thrust'))")}`, 1);
    await size(1280, 720);
    lines.set("second visit", 1);
    expect();
    await load();
    passed = await finished;
    if (passed) {
      lines.set("the graphics card is taken away", 1);
      losing = true;
      expect();
      await evaluate("globalThis.thrustGpu ? thrustGpu.device.destroy() : document.getElementById('thrust').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext()");
      passed = await finished;
      lines.set(passed ? "the page started again" : "the page did not start again", 1);
    }
  }
} finally {
  for (const [line, count] of lines) console.log(count > 1 ? `${count} x ${line}` : line);
  await Promise.race([
    send(firefox ? "browser.close" : "Browser.close").catch(() => {}),
    new Promise((resolve) => setTimeout(resolve, 2000)),
  ]);
  await Promise.race([ended, new Promise((resolve) => setTimeout(resolve, 5000))]);
  browser.kill();
  server.close();
  server.closeAllConnections();
  await rm(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }).catch(() => {});
}
process.exit(passed ? 0 : 1);
