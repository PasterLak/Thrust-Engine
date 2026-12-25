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

canvas.addEventListener("webglcontextlost", (event) => {
  event.preventDefault();
  fail("The browser took the graphics context away. Load the page again.");
});
canvas.addEventListener("contextmenu", (event) => event.preventDefault());

canvas.focus();
const wasm = fetch("program.wasm");
try {
  const { default: start } = await import("./program.js");
  await start({ module_or_path: wasm });
} catch (error) {
  if (!String(error).includes("Using exceptions for control flow")) {
    console.error(error);
    fail(error);
  }
}
