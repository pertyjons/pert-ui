import init, { GalleryHandle } from "./pkg/pert_ui_web_gallery.js";

const params = new URLSearchParams(window.location.search);
const rendererParam = params.get("renderer") || "auto";
const pageParam = params.get("page");
if (params.get("embed") === "1") {
  document.body.classList.add("embed");
}

const canvas = document.getElementById("pert-canvas");
const overlay = document.getElementById("overlay");
const overlayTitle = document.getElementById("overlay-title");
const overlayDetail = document.getElementById("overlay-detail");
const spinner = document.getElementById("spinner");
const pill = document.getElementById("renderer-pill");
const statsEl = document.getElementById("frame-stats");
const select = document.getElementById("renderer-select");

select.value = ["auto", "webgpu", "cpu"].includes(rendererParam) ? rendererParam : "auto";
select.addEventListener("change", () => {
  const next = new URL(window.location.href);
  if (select.value === "auto") {
    next.searchParams.delete("renderer");
  } else {
    next.searchParams.set("renderer", select.value);
  }
  window.location.href = next.toString();
});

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

async function fetchFontBytes(url) {
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`Failed to fetch font ${url} (HTTP ${response.status})`);
  }
  return new Uint8Array(await response.arrayBuffer());
}

async function main() {
  try {
    overlayDetail.textContent = "Fetching WebAssembly module and Noto fonts in parallel…";
    const [, sansFont, monoFont] = await Promise.all([
      init(),
      fetchFontBytes("../assets/fonts/NotoSans.ttf"),
      fetchFontBytes("../assets/fonts/NotoSansMono.ttf"),
    ]);

    overlayDetail.textContent = "Initializing renderer and mounting gallery…";
    const handle = await GalleryHandle.start(
      canvas,
      select.value,
      pageParam,
      sansFont,
      monoFont,
      updateStats,
    );
    overlay.classList.add("hidden");
    const active = handle.active_renderer;
    pill.textContent = active;
    pill.className = `pill ${active.toLowerCase()}`;

    const observer = new ResizeObserver(() => handle.sync_size());
    observer.observe(document.getElementById("stage"));

    window.addEventListener("beforeunload", () => {
      observer.disconnect();
      handle.shutdown();
    });
  } catch (error) {
    console.error("Failed to start pert-ui web gallery:", error);
    showError("Could not start pert-ui web gallery", String(error));
  }
}

main();
