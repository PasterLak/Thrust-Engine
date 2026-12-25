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
const finished = new Promise((resolve) => (finish = resolve));
const lines = new Map();
const heard = (level, text) => {
  const line = `${level}: ${text}`;
  if (lines.has(line) || lines.size < 40) lines.set(line, (lines.get(line) ?? 0) + 1);
  if (/^report /.test(text)) finish(true);
  if (level === "error" || level === "exception") setTimeout(() => finish(false), 1000);
};
setTimeout(() => finish(false), Number(seconds) * 1000);

let passed = false;
try {
  let shot;
  if (firefox) {
    await send("session.new", { capabilities: {} });
    const { contexts } = await send("browsingContext.getTree");
    const context = contexts[0].context;
    listeners.add(({ method, params }) => {
      if (method === "log.entryAdded") heard(params.level, params.text ?? "");
    });
    await send("session.subscribe", { events: ["log.entryAdded"] });
    await send("browsingContext.setViewport", { context, viewport: { width: 1280, height: 720 } });
    await send("browsingContext.navigate", { context, url: page, wait: "none" });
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
    await send("Page.navigate", { url: page }, sessionId);
    shot = async () => (await send("Page.captureScreenshot", { format: "png" }, sessionId)).data;
  }
  passed = await finished;
  await writeFile(picture, Buffer.from(await shot(), "base64"));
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
