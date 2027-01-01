const root = document.documentElement;
const text = document.querySelector("output");
const canvas = document.getElementById("thrust");

const show = () => {
  if (root.dataset.thrust === "failed") text.textContent = root.dataset.text;
};
new MutationObserver(show).observe(root, { attributeFilter: ["data-thrust"] });

const fail = (error) => {
  root.dataset.text = String(error?.message ?? error);
  root.dataset.thrust = "failed";
};

const PATIENCE = 30000;
const startAgain = (reason) => {
  const last = Number(sessionStorage.getItem("thrust-started-again") ?? -PATIENCE);
  if (Date.now() - last < PATIENCE) {
    fail(`The browser took the graphics card away. Load the page again. ${reason}`);
    return;
  }
  const load = () => {
    if (document.visibilityState !== "visible") return;
    sessionStorage.setItem("thrust-started-again", String(Date.now()));
    location.reload();
  };
  document.addEventListener("visibilitychange", load);
  load();
};
canvas.addEventListener("webglcontextlost", (event) => {
  event.preventDefault();
  startAgain("");
});
canvas.addEventListener("contextmenu", (event) => event.preventDefault());

const findGpu = async () => {
  const adapter = await navigator.gpu?.requestAdapter({ powerPreference: "high-performance" });
  if (!adapter) return;
  const wanted = ["texture-compression-bc", "texture-compression-etc2", "timestamp-query"];
  const device = await adapter.requestDevice({ requiredFeatures: wanted.filter((name) => adapter.features.has(name)) });
  const { vendor, architecture, description } = adapter.info;
  const name = description || `${vendor} ${architecture}`;
  const found = { device, format: navigator.gpu.getPreferredCanvasFormat(), name, problems: 0 };
  device.addEventListener("uncapturederror", ({ error }) => {
    if (found.problems++ < 20) console.error(error.message);
  });
  device.lost.then(({ message }) => startAgain(message));
  globalThis.thrustGpu = found;
};

canvas.focus();
const wasm = fetch("program.wasm");
try {
  const { default: start, wants_webgpu: wantsGpu } = await import("./program.js");
  if (wantsGpu) await findGpu().catch((error) => console.warn(String(error)));
  await start({ module_or_path: wasm });
} catch (error) {
  if (!String(error).includes("Using exceptions for control flow")) {
    console.error(error);
    fail(error);
  }
}
