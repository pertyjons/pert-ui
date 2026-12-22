import init, { GalleryHandle } from "./pkg/pert_ui_web_gallery.js";

const APPS = {
  gallery: "Component gallery",
  "interval-editor": "Interval editor",
  "diagram-editor": "Diagram editor",
  "text-editor": "Text editor",
  "tone-curve": "Tone curve",
  "plot-records": "Plot records",
  inventory: "Inventory table",
  "live-mixer": "Live mixer",
  "log-explorer": "Log explorer",
};

const RENDERERS = new Set(["auto", "webgpu", "cpu"]);

const stage = document.getElementById("stage");
const overlay = document.getElementById("overlay");
const overlayTitle = document.getElementById("overlay-title");
const overlayDetail = document.getElementById("overlay-detail");
const spinner = document.getElementById("spinner");
const pill = document.getElementById("renderer-pill");
const statsEl = document.getElementById("frame-stats");
const appSelect = document.getElementById("app-select");
const rendererSelect = document.getElementById("renderer-select");

let cachedSansFont = null;
let cachedMonoFont = null;
let currentHandle = null;
let mountGeneration = 0;

function readStateFromUrl() {
  const params = new URLSearchParams(window.location.search);
  const rawApp = (params.get("app") || "gallery").toLowerCase();
  const app = Object.hasOwn(APPS, rawApp) ? rawApp : "gallery";
  const rawRenderer = (params.get("renderer") || "auto").toLowerCase();
  const renderer = RENDERERS.has(rawRenderer) ? rawRenderer : "auto";
  const page = app === "gallery" ? params.get("page") : null;
  if (params.get("embed") === "1") {
    document.body.classList.add("embed");
  }
  return { app, renderer, page };
}

function updateUrl(app, renderer, push) {
  const next = new URL(window.location.href);
  if (app === "gallery") {
    next.searchParams.delete("app");
  } else {
    next.searchParams.set("app", app);
    next.searchParams.delete("page");
  }
  if (renderer === "auto") {
    next.searchParams.delete("renderer");
  } else {
    next.searchParams.set("renderer", renderer);
  }
  if (push) {
    window.history.pushState({ app, renderer }, "", next.toString());
  } else {
    window.history.replaceState({ app, renderer }, "", next.toString());
  }
}

function showLoading(title, detail) {
  spinner.classList.remove("hidden");
  overlay.classList.remove("hidden");
  overlayTitle.textContent = title;
  overlayDetail.textContent = detail;
  pill.textContent = "Initializing…";
  pill.className = "pill";
}

function showError(title, detail) {
  spinner.classList.add("hidden");
  overlay.classList.remove("hidden");
  overlayTitle.textContent = title;
  overlayDetail.textContent = detail;
  pill.textContent = "Error";
  pill.className = "pill error";
}

function updateStats(renderer, frameMs, renderMs, width, height, scale) {
  pill.textContent = renderer;
  pill.className = `pill ${renderer.toLowerCase()}`;
  statsEl.textContent =
    `${frameMs.toFixed(1)} ms (render ${renderMs.toFixed(1)} ms) · ` +
    `${width}×${height} @${scale.toFixed(2)}x`;
}

function replaceCanvas(label) {
  const oldCanvas = document.getElementById("pert-canvas");
  const fresh = document.createElement("canvas");
  fresh.id = "pert-canvas";
  fresh.tabIndex = 0;
  fresh.setAttribute("aria-label", `pert-ui ${label}`);
  if (oldCanvas) {
    oldCanvas.replaceWith(fresh);
  } else {
    stage.prepend(fresh);
  }
  return fresh;
}

async function fetchFontBytes(url) {
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`Failed to fetch font ${url} (HTTP ${response.status})`);
  }
  return new Uint8Array(await response.arrayBuffer());
}

async function mountShowcase(app, renderer, page) {
  const generation = ++mountGeneration;
  const label = APPS[app] || APPS.gallery;
  appSelect.value = app;
  rendererSelect.value = renderer;
  document.title = `pert-ui — ${label} (Web)`;
  statsEl.textContent = "";

  if (currentHandle) {
    try {
      currentHandle.shutdown();
    } catch (error) {
      console.warn("Error shutting down previous showcase session:", error);
    }
    currentHandle = null;
  }

  showLoading(`Loading ${label}…`, "Initializing renderer and mounting application…");
  const canvas = replaceCanvas(label);

  try {
    const handle = await GalleryHandle.start(
      canvas,
      app,
      renderer,
      page,
      cachedSansFont.slice(),
      cachedMonoFont.slice(),
      updateStats,
    );
    if (generation !== mountGeneration) {
      handle.shutdown();
      return;
    }
    currentHandle = handle;
    overlay.classList.add("hidden");
    const active = handle.active_renderer;
    pill.textContent = active;
    pill.className = `pill ${active.toLowerCase()}`;
    canvas.focus();
  } catch (error) {
    if (generation !== mountGeneration) {
      return;
    }
    console.error(`Failed to start ${label}:`, error);
    showError(`Could not start ${label}`, String(error));
  }
}

appSelect.addEventListener("change", () => {
  const app = appSelect.value;
  const renderer = rendererSelect.value;
  updateUrl(app, renderer, true);
  if (cachedSansFont && cachedMonoFont) {
    void mountShowcase(app, renderer, null);
  }
});

rendererSelect.addEventListener("change", () => {
  const app = appSelect.value;
  const renderer = rendererSelect.value;
  updateUrl(app, renderer, true);
  if (cachedSansFont && cachedMonoFont) {
    void mountShowcase(app, renderer, null);
  }
});

window.addEventListener("popstate", () => {
  if (!cachedSansFont || !cachedMonoFont) {
    return;
  }
  const { app, renderer, page } = readStateFromUrl();
  void mountShowcase(app, renderer, page);
});

const resizeObserver = new ResizeObserver(() => {
  if (currentHandle) {
    currentHandle.sync_size();
  }
});
resizeObserver.observe(stage);

window.addEventListener("beforeunload", () => {
  resizeObserver.disconnect();
  if (currentHandle) {
    currentHandle.shutdown();
    currentHandle = null;
  }
});

async function main() {
  const { app, renderer, page } = readStateFromUrl();
  appSelect.value = app;
  rendererSelect.value = renderer;
  document.title = `pert-ui — ${APPS[app]} (Web)`;

  try {
    showLoading(
      `Loading ${APPS[app]}…`,
      "Fetching WebAssembly module and Noto fonts in parallel…",
    );
    const [, sansFont, monoFont] = await Promise.all([
      init(),
      fetchFontBytes("../assets/fonts/NotoSans.ttf"),
      fetchFontBytes("../assets/fonts/NotoSansMono.ttf"),
    ]);
    cachedSansFont = sansFont;
    cachedMonoFont = monoFont;
    await mountShowcase(app, renderer, page);
  } catch (error) {
    console.error("Failed to initialize pert-ui web showcase:", error);
    showError("Could not start pert-ui showcase", String(error));
  }
}

main();
