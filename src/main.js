const { invoke } = window.__TAURI__.core;

// Which of the three windows is this?
const name = window.__TAURI__.window.getCurrentWindow().label;
const pill = document.querySelector(`[data-pill="${name}"]`);
pill.hidden = false;
invoke("frosted").then((on) => document.body.classList.toggle("frosted", on)).catch(console.error);

// Spatial click: panned by where the icon sits across the screen
let audio;
function tick(element) {
  audio ??= new AudioContext();
  const x = window.screenX + element.getBoundingClientRect().left;
  const pan = Math.max(-1, Math.min(1, (x / window.screen.width) * 2 - 1));
  const osc = audio.createOscillator();
  const gain = audio.createGain();
  const panner = new StereoPannerNode(audio, { pan });
  osc.frequency.setValueAtTime(880, audio.currentTime);
  osc.frequency.exponentialRampToValueAtTime(440, audio.currentTime + 0.06);
  gain.gain.setValueAtTime(0.12, audio.currentTime);
  gain.gain.exponentialRampToValueAtTime(0.001, audio.currentTime + 0.08);
  osc.connect(gain).connect(panner).connect(audio.destination);
  osc.start();
  osc.stop(audio.currentTime + 0.09);
}

// What the weather button shows without weather
let plainWeather = [...document.querySelector('[data-id="widgets"]').childNodes];

for (const button of pill.querySelectorAll("button[data-id]")) {
  button.addEventListener("click", () => {
    tick(button);
    if (button.dataset.id === "search") return openSearch();
    const box = button.getBoundingClientRect();
    invoke("open", { id: button.dataset.id, x: window.screenX + box.left + box.width / 2 }).catch(console.error);
  });

  // Custom icon: src/icons/<id>.svg replaces the built-in one
  if (!["quick", "calendar"].includes(button.dataset.id)) {
    const img = new Image();
    img.alt = "";
    img.onload = () => {
      if (button.dataset.id === "widgets") plainWeather = [img];
      if (!button.classList.contains("live")) button.replaceChildren(img);
    };
    img.src = `icons/${button.dataset.id}.svg`;
  }
}

// Pinned and open apps, sent by the backend
const ICON_FILES = { explorer: "files", chrome: "chrome", brave: "brave", code: "vscode", applemusic: "music", claude: "claude" };
const PILL_PADDING = 8;
const appList = document.getElementById("apps");
const appButtons = new Map();

function loadImage(src) {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.alt = "";
    img.onload = () => resolve(img);
    img.onerror = reject;
    img.src = src;
  });
}

// A custom icon wins, then the app's own; the letter stays if there is neither
async function setIcon(button, app) {
  const exe = app.exe?.split("\\").pop().replace(/\.exe$/i, "").toLowerCase();
  const custom = ICON_FILES[exe];
  try {
    if (custom) return button.replaceChildren(await loadImage(`icons/${custom}.svg`));
  } catch {}
  try {
    const own = await invoke("app_icon", { key: app.key });
    if (own) button.replaceChildren(await loadImage(own));
  } catch (error) {
    console.error(error);
  }
}

function makeAppButton(app) {
  const button = document.createElement("button");
  const letter = document.createElement("span");
  letter.className = "letter";
  letter.textContent = [...app.name][0]?.toUpperCase() ?? "?";
  button.dataset.key = app.key;
  button.append(letter);
  button.addEventListener("click", () => {
    tick(button);
    invoke("activate", { key: app.key }).catch(console.error);
  });
  setIcon(button, app);
  return button;
}

function drawApps(apps) {
  const keys = new Set(apps.map((app) => app.key));
  for (const [key, button] of appButtons) {
    if (keys.has(key)) continue;
    button.remove();
    appButtons.delete(key);
  }
  appList.querySelector(".sep")?.remove();

  apps.forEach((app, i) => {
    let button = appButtons.get(app.key);
    if (!button) appButtons.set(app.key, (button = makeAppButton(app)));
    const open = app.windows.length > 0;
    button.className = `b app${open ? " open" : ""}${app.active ? " active" : ""}`;
    button.title = app.name;
    button.setAttribute("aria-label", open ? `${app.name}, open` : app.name);
    // Moving a button only when needed keeps its icon and hover steady
    if (appList.children[i] !== button) appList.insertBefore(button, appList.children[i] ?? null);
  });

  const pinned = apps.filter((app) => app.pinned).length;
  if (pinned > 0 && pinned < apps.length) {
    const line = document.createElement("span");
    line.className = "sep";
    appList.insertBefore(line, appList.children[pinned]);
  }
  // The hidden list has no size; closing search measures it again
  if (document.body.classList.contains("searching")) return;
  measureApps();
}

function measureApps() {
  const before = appList.offsetLeft - pill.querySelector("button").offsetLeft;
  invoke("resize_center", { width: before + appList.scrollWidth + PILL_PADDING * 2 });
}

if (name === "center") {
  // Listen before asking, so no change slips in between
  window.__TAURI__.event.listen("apps", (event) => drawApps(event.payload))
    .then(() => invoke("list_apps")).then(drawApps).catch(console.error);
  appList.addEventListener("wheel", (e) => {
    appList.scrollLeft += e.deltaY || e.deltaX;
  }, { passive: true });
}

// Search. The center page takes the typing; the results page only draws
const { listen, emitTo } = window.__TAURI__.event;
const queryBox = document.getElementById("query");
const ROW_HEIGHT = 48;
const RESULTS_PADDING = 16;
let rows = [];
let selected = 0;
let lastSearch = 0;
let pickingCity = false;

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function openSearch(forCity = false) {
  pickingCity = forCity;
  document.body.classList.add("searching");
  queryBox.value = "";
  queryBox.placeholder = forCity ? "Type a city for the weather" : "Search apps, files, web";
  queryBox.setAttribute("aria-label", queryBox.placeholder);
  showRows([]);
  invoke("open_search").then(() => queryBox.focus()).then(() => forCity && search()).catch((error) => {
    console.error(error);
    invoke("close_search");
    collapseSearch();
  });
}

function collapseSearch() {
  lastSearch++;
  document.body.classList.remove("searching");
  measureApps();
}

function showRows(next) {
  rows = next;
  selected = 0;
  emitTo("results", "results", { rows, selected });
  invoke("size_results", { height: rows.length ? rows.length * ROW_HEIGHT + RESULTS_PADDING : 0 });
}

function runRow({ kind, key, name, query }) {
  if (kind === "note") return;
  const picks = kind === "city" || kind === "noweather";
  invoke(picks ? "pick_city" : "run_result", { kind, key, name, query }).catch(console.error);
}

async function search() {
  const mine = ++lastSearch;
  const query = queryBox.value;
  if (pickingCity && query) {
    // Enter must not hit "Turn off" while the cities are on their way
    if (rows[0]?.kind === "noweather") showRows([]);
    // Ask online once the typing pauses, not for every letter
    await wait(300);
    if (mine !== lastSearch) return;
  }
  const found = await invoke(pickingCity ? "find_city" : "find", { query });
  // A slower, older answer must not replace a newer one
  if (mine === lastSearch) showRows(found);
}

if (name === "center") {
  listen("search_closed", collapseSearch);
  document.getElementById("close-search").addEventListener("click", () => invoke("close_search"));
  listen("pick_city", () => openSearch(true));
  queryBox.addEventListener("input", () => search().catch(console.error));
  queryBox.addEventListener("keydown", (e) => {
    if (e.isComposing) return;
    if (e.key === "Escape") invoke("close_search");
    else if (e.key === "Enter" && rows.length) runRow(rows[selected]);
    else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && rows.length) {
      selected = (selected + (e.key === "ArrowDown" ? 1 : rows.length - 1)) % rows.length;
      emitTo("results", "results", { rows, selected });
    } else return;
    e.preventDefault();
  });
}

const resultIcons = new Map();
function resultIcon(key) {
  if (!resultIcons.has(key)) resultIcons.set(key, invoke("app_icon", { key }).catch(() => null));
  return resultIcons.get(key);
}

function drawResults({ rows, selected }) {
  pill.replaceChildren(...rows.map((row, i) => {
    const line = document.createElement("button");
    line.className = `row${i === selected ? " selected" : ""}`;
    line.setAttribute("role", "option");
    line.setAttribute("aria-selected", i === selected);
    const icon = document.createElement("span");
    icon.className = "icon";
    const label = document.createElement("span");
    label.className = "name";
    label.textContent = row.name;
    line.append(icon, label);
    if (row.kind === "app") {
      icon.textContent = [...row.name][0].toUpperCase();
      resultIcon(row.key).then((src) => src && loadImage(src)).then((img) => img && icon.replaceChildren(img)).catch(console.error);
    } else if (row.kind === "files" || row.kind === "web") {
      icon.append(document.querySelector("#finder svg").cloneNode(true));
    } else {
      icon.append(drawing(row.kind === "city" ? PLACE : SKIES.cloudy, 20));
    }
    line.addEventListener("click", () => {
      tick(line);
      runRow(row);
    });
    return line;
  }));
}
if (name === "results") listen("results", (event) => drawResults(event.payload));

// Weather, in the left pill
const PLACE = '<path d="M12 21s-6.500-6-6.500-11a6.500 6.500 0 0 1 13 0c0 5-6.500 11-6.500 11z"/><circle cx="12" cy="10" r="2.300"/>';
const LOW_CLOUD = '<path d="M8 15h9a3.800 3.800 0 0 0 .5-7.600 5.800 5.800 0 0 0-11 1.500A3.100 3.100 0 0 0 8 15z"/>';
const SUN = '<circle cx="12" cy="12" r="4"/><path d="M12 3v2M12 19v2M3 12h2M19 12h2M5.600 5.600L7 7M17 17l1.400 1.400M18.400 5.600L17 7M7 17l-1.400 1.400"/>';
const MOON = '<path d="M19.500 14.500A8 8 0 0 1 9.500 4.500a8 8 0 1 0 10 10z"/>';
const FRONT_CLOUD = '<path d="M9 19.500h7.500a3.300 3.300 0 0 0 .4-6.600 5 5 0 0 0-9.500 1.300A2.700 2.700 0 0 0 9 19.500z"/>';
const SKIES = {
  clear: SUN,
  partly: '<path d="M8 3v1.500M3 8h1.500M4.400 4.400l1.100 1.100M11.600 4.400l-1.100 1.100M5.300 11.200A3.500 3.500 0 1 1 11 7"/>' + FRONT_CLOUD,
  cloudy: '<path d="M8 18h9a4 4 0 0 0 .5-8 6 6 0 0 0-11.300 1.500A3.300 3.300 0 0 0 8 18z"/>',
  fog: LOW_CLOUD + '<path d="M5 18.500h14M7.500 21.500h9"/>',
  rain: LOW_CLOUD + '<path d="M9 18l-1 3M13 18l-1 3M17 18l-1 3"/>',
  snow: LOW_CLOUD + '<path d="M8.500 18.500v.01M12.500 18.500v.01M16.500 18.500v.01M10.500 21.500v.01M14.500 21.500v.01" stroke-width="2.200"/>',
  storm: LOW_CLOUD + '<path d="M13 15l-2.500 3.500h3L11 22"/>',
};
const NIGHT_SKIES = { clear: MOON, partly: '<path d="M4.700 11.500A4.500 4.500 0 0 1 8.500 3.500a3.700 3.700 0 0 0 4 4.800"/>' + FRONT_CLOUD };
const SKY_NAMES = { clear: "Clear", partly: "Partly cloudy", cloudy: "Cloudy", fog: "Fog", rain: "Rain", snow: "Snow", storm: "Thunderstorm" };

// Only for the fixed drawings above
function drawing(paths, size) {
  const holder = document.createElement("template");
  holder.innerHTML = `<svg aria-hidden="true" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${paths}</svg>`;
  return holder.content.firstChild;
}

function drawWeather(weather) {
  const button = pill.querySelector('[data-id="widgets"]');
  button.classList.toggle("live", Boolean(weather));
  if (!weather) {
    button.replaceChildren(...plainWeather);
    button.title = "Weather and widgets";
    button.setAttribute("aria-label", button.title);
    return;
  }
  const { city, sky, night, degrees, unit, read_at } = weather;
  const label = document.createElement("span");
  label.textContent = `${degrees}\u00b0`;
  button.replaceChildren(drawing((night && NIGHT_SKIES[sky]) || SKIES[sky], 22), label);
  const at = new Date(read_at).toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  button.title = `${city}\n${SKY_NAMES[sky]}, ${degrees} \u00b0${unit}\nUpdated ${at}, Open-Meteo.com`;
  button.setAttribute("aria-label", `Weather in ${city}: ${SKY_NAMES[sky]}, ${degrees} \u00b0${unit}`);
}
if (name === "left") {
  listen("weather", (event) => drawWeather(event.payload))
    .then(() => invoke("weather_now")).then(drawWeather).catch(console.error);
}

// Network, volume and battery, in the right pill
const LEVEL_WIDTH = 13;
function drawNetwork({ kind, arcs, internet, name }) {
  const icon = document.getElementById("network");
  icon.setAttribute("class", kind + (kind !== "none" && !internet ? " offline" : ""));
  icon.querySelectorAll(".arc").forEach((arc, i) => arc.classList.toggle("dim", i >= arcs));
  if (kind === "none") return "Not connected";
  return (name || (kind === "wifi" ? "Wi-Fi" : "Network")) + (internet ? "" : ", no internet");
}
function drawVolume(volume) {
  const icon = document.getElementById("volume");
  const waves = volume ? volume.waves : 0;
  icon.classList.toggle("silent", waves === 0);
  icon.querySelectorAll(".wave").forEach((wave, i) => wave.classList.toggle("dim", i >= waves));
  if (!volume) return "No speakers";
  return volume.muted ? "Volume muted" : `Volume ${volume.percent}%`;
}
function drawBattery(battery) {
  const icon = document.getElementById("battery");
  icon.classList.toggle("none", !battery);
  if (!battery) return "";
  const { percent, plugged_in, charging } = battery;
  icon.classList.toggle("plugged", plugged_in);
  document.getElementById("battery-level").setAttribute("width", (LEVEL_WIDTH * percent) / 100);
  return `Battery ${percent}%${charging ? ", charging" : plugged_in ? ", plugged in" : ""}`;
}
function drawStatus({ network, volume, battery }) {
  const lines = ["Quick settings", drawNetwork(network), drawVolume(volume), drawBattery(battery)].filter(Boolean);
  const button = document.getElementById("network").closest("button");
  button.title = lines.join("\n");
  button.setAttribute("aria-label", lines.join(", "));
}
if (name === "right") {
  listen("status", (event) => drawStatus(event.payload))
    .then(() => invoke("status_now")).then(drawStatus).catch(console.error);
}

// Music island
let track = null;
let heardAt = 0;
let coverShown = 0;
const noCover = document.getElementById("cover").firstElementChild;

const minutes = (seconds) => `${Math.floor(seconds / 60)}:${String(Math.floor(seconds % 60)).padStart(2, "0")}`;

function drawTrack(next) {
  if (!next) return;
  track = next;
  heardAt = performance.now();
  document.getElementById("title").textContent = track.title;
  document.getElementById("artist").textContent = track.artist;
  pill.classList.toggle("playing", track.playing);
  const toggle = document.getElementById("toggle");
  toggle.title = track.playing ? "Pause" : "Play";
  toggle.setAttribute("aria-label", toggle.title);
  document.getElementById("next").disabled = !track.next;
  document.getElementById("previous").disabled = !track.previous;
  document.getElementById("progress").classList.toggle("none", track.length === null);
  drawProgress();
  if (track.cover !== coverShown) drawCover(track.cover);
}

async function drawCover(number) {
  coverShown = number;
  let picture = noCover;
  try {
    const src = await invoke("cover");
    if (src) picture = await loadImage(src);
  } catch {}
  // The song may have changed while the picture loaded
  if (number === coverShown) document.getElementById("cover").replaceChildren(picture);
}

function drawProgress() {
  if (!track || track.length === null) return;
  const since = track.playing ? (performance.now() - heardAt) / 1000 : 0;
  const position = Math.min(track.position + since, track.length);
  document.getElementById("position").textContent = minutes(position);
  document.getElementById("length").textContent = minutes(track.length);
  document.getElementById("played").style.transform = `scaleX(${position / track.length})`;
}

if (name === "island") {
  listen("track", (event) => drawTrack(event.payload))
    .then(() => invoke("now_playing")).then(drawTrack).catch(console.error);
  setInterval(drawProgress, 250);
  for (const action of ["previous", "toggle", "next"]) {
    document.getElementById(action).addEventListener("click", () => invoke("control_music", { action }).catch(console.error));
  }
  document.getElementById("cover").addEventListener("click", () => invoke("show_player").catch(console.error));
}

// Right-click: Start and apps get what Windows shows for them, with Trillume's options below
document.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  const { id, key } = e.target.closest("button")?.dataset ?? {};
  invoke("menu", { start: id === "start", key }).catch(console.error);
});

function clock() {
  const now = new Date();
  const time = document.getElementById("time");
  if (!time) return;
  time.textContent = now.toLocaleTimeString("en-US", { hour: "numeric", minute: "2-digit" });
  document.getElementById("date").textContent = now.toLocaleDateString("en-US");
}
clock();
setInterval(clock, 1000);
