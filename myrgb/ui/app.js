const { invoke } = window.__TAURI__.core;

const SWATCHES = [
  ["FFFFFF", "Branco"], ["FFD9A8", "Branco quente"], ["FF1E1E", "Vermelho"], ["FF7A00", "Laranja"],
  ["FFD400", "Amarelo"], ["2BFF4A", "Verde"], ["00E1FF", "Ciano"], ["2047FF", "Azul"],
  ["8A2BFF", "Roxo"], ["FF2BB4", "Rosa"],
];

const GROUPS = [
  { id: "ram", name: "Memória RAM", sub: "Corsair Vengeance RGB Pro SL" },
  { id: "gabinete", name: "Gabinete", sub: "Fans e watercooler" },
  { id: "gpu", name: "Placa de vídeo", sub: "Palit RTX 5070 Ti" },
  { id: "teclado", name: "Teclado", sub: "Teclado USB" },
];

// Efeitos (id igual ao do backend em effects.rs). usesColor: o efeito usa a cor escolhida.
const EFFECTS = [
  { id: "static", name: "Fixo", usesColor: true },
  { id: "breathing", name: "Respirar", usesColor: true },
  { id: "color_wave", name: "Onda de cor", usesColor: true },
  { id: "spin", name: "Giro", usesColor: true },
  { id: "flash", name: "Piscar", usesColor: true },
  { id: "rainbow", name: "Arco-íris", usesColor: false },
  { id: "wave", name: "Onda arco-íris", usesColor: false },
];

let state = null;
const editors = [];

/* ---------- cores ---------- */
const clamp = (v, a, b) => Math.min(b, Math.max(a, v));
const toHex = (r, g, b) => [r, g, b].map((v) => Math.round(v).toString(16).padStart(2, "0")).join("").toUpperCase();
const fromHex = (h) => [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16));

function rgbToHs([r, g, b]) {
  r /= 255; g /= 255; b /= 255;
  const max = Math.max(r, g, b), min = Math.min(r, g, b), d = max - min;
  let h = 0;
  if (d) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
    h = (h * 60 + 360) % 360;
  }
  return [h, max ? (d / max) * 100 : 0];
}

function hsToHex(h, s) {
  s /= 100;
  const f = (n) => { const k = (n + h / 60) % 6; return 255 * (1 - s * Math.max(0, Math.min(k, 4 - k, 1))); };
  return toHex(f(5), f(3), f(1));
}

function scaled(hex, brightness) {
  const k = brightness / 100;
  return "#" + toHex(...fromHex(hex).map((v) => v * k));
}

/* ---------- envio para o backend ---------- */
let busy = false, dirty = false;
async function push() {
  if (busy) { dirty = true; return; }
  busy = true;
  try {
    const info = await invoke("update", { cfg: state });
    updateDetected(info);
    setStatus("ok", "conectado");
  } catch (e) {
    setStatus("err", "erro");
    console.error(e);
  }
  busy = false;
  if (dirty) { dirty = false; push(); }
}

function changed() {
  refreshAll();
  push();
}

/* ---------- editor de cor reutilizavel ---------- */
function makeEditor(getLight) {
  const el = document.createElement("div");
  el.className = "editor";
  el.innerHTML = `
    <div class="preview"></div>
    <div class="effects">${EFFECTS.map((e) => `<button class="fx" data-fx="${e.id}">${e.name}</button>`).join("")}</div>
    <div class="row speed-row"><label>Velocidade</label><input type="range" class="spd" min="1" max="100" /><span class="val v-spd"></span></div>
    <div class="color-part">
      <div class="swatches">${SWATCHES.map(([c, n]) => `<button class="swatch" title="${n}" data-c="${c}" style="background:#${c}"></button>`).join("")}</div>
      <div class="row"><label>Cor</label><input type="range" class="hue" min="0" max="359" /><span class="val v-hue"></span></div>
      <div class="row"><label>Saturação</label><input type="range" class="sat" min="0" max="100" /><span class="val v-sat"></span></div>
      <div class="row"><label>Hex</label><input class="hex" maxlength="7" spellcheck="false" /><span></span></div>
    </div>
    <div class="row"><label>Brilho</label><input type="range" class="bri" min="0" max="100" /><span class="val v-bri"></span></div>`;

  const $ = (s) => el.querySelector(s);
  const hue = $(".hue"), sat = $(".sat"), bri = $(".bri"), hex = $(".hex"), spd = $(".spd");
  let lastHue = 0; // guarda o tom quando a saturacao vai a 0 (branco)

  const fromSliders = () => {
    lastHue = +hue.value;
    getLight().color = hsToHex(+hue.value, +sat.value);
    changed();
  };
  hue.addEventListener("input", fromSliders);
  sat.addEventListener("input", fromSliders);
  bri.addEventListener("input", () => { getLight().brightness = +bri.value; changed(); });
  spd.addEventListener("input", () => { getLight().speed = +spd.value; changed(); });
  el.querySelectorAll(".fx").forEach((b) =>
    b.addEventListener("click", () => {
      const l = getLight();
      l.effect = b.dataset.fx;
      if (l.brightness === 0) l.brightness = 100;
      changed();
    }));
  hex.addEventListener("change", () => {
    const v = hex.value.replace("#", "").trim();
    if (/^[0-9a-fA-F]{6}$/.test(v)) { getLight().color = v.toUpperCase(); changed(); } else refresh();
  });
  el.querySelectorAll(".swatch").forEach((b) =>
    b.addEventListener("click", () => {
      const l = getLight();
      l.color = b.dataset.c;
      if (l.brightness === 0) l.brightness = 100;
      changed();
    }));

  function refresh() {
    const l = getLight();
    let [h, s] = rgbToHs(fromHex(l.color));
    if (s === 0) h = lastHue; else lastHue = h;
    if (document.activeElement !== hue) hue.value = Math.round(h);
    if (document.activeElement !== sat) sat.value = Math.round(s);
    bri.value = l.brightness;
    if (document.activeElement !== hex) hex.value = "#" + l.color;
    $(".v-hue").textContent = Math.round(h) + "°";
    $(".v-sat").textContent = Math.round(s) + "%";
    $(".v-bri").textContent = l.brightness + "%";
    const fx = EFFECTS.find((e) => e.id === l.effect) || EFFECTS[0];
    el.querySelectorAll(".fx").forEach((b) => b.classList.toggle("active", b.dataset.fx === fx.id));
    $(".speed-row").hidden = fx.id === "static";
    $(".color-part").hidden = !fx.usesColor;
    if (document.activeElement !== spd) spd.value = l.speed;
    $(".v-spd").textContent = l.speed + "%";
    sat.style.background = `linear-gradient(90deg, #fff, #${hsToHex(h, 100)})`;
    bri.style.background = `linear-gradient(90deg, #000, #${l.color})`;
    const shown = scaled(l.color, l.brightness);
    const p = $(".preview");
    p.dataset.fx = fx.id;
    // duracao da animacao da previa acompanha a velocidade (aprox. a do hardware)
    p.style.setProperty("--dur", (8.5 - 7.5 * (l.speed / 100)).toFixed(2) + "s");
    p.style.setProperty("--c", shown);
    p.style.background = fx.usesColor ? shown : "";
    p.style.boxShadow = `0 0 ${10 + l.brightness / 4}px -4px ${shown}`;
    el.querySelectorAll(".swatch").forEach((b) => b.classList.toggle("active", b.dataset.c === l.color));
  }

  return { el, refresh };
}

/* ---------- montagem ---------- */
function build(info) {
  state = info.state;

  const g = makeEditor(() => state.global);
  document.getElementById("global-editor").append(g.el);
  editors.push(g.refresh);

  const box = document.getElementById("groups");
  for (const grp of GROUPS) {
    const card = document.createElement("section");
    card.className = "card";
    card.innerHTML = `
      <div class="card-head">
        <div class="title-row">
          <span class="dot"></span>
          <div><h2>${grp.name}</h2><p class="sub" data-sub="${grp.id}"></p></div>
        </div>
        <label class="toggle">Seguir global <input type="checkbox" /><span class="track"></span></label>
      </div>`;
    const ed = makeEditor(() => state[grp.id]);
    card.append(ed.el);
    const chk = card.querySelector("input[type=checkbox]");
    chk.addEventListener("change", () => {
      const s = state[grp.id];
      s.follow_global = chk.checked;
      if (!chk.checked) Object.assign(s, { ...state.global, follow_global: false });
      changed();
    });
    editors.push(() => {
      const s = state[grp.id];
      chk.checked = s.follow_global;
      ed.el.classList.toggle("disabled", s.follow_global);
      const src = s.follow_global ? state.global : s;
      card.querySelector(".dot").style.background = scaled(src.color, src.brightness);
      ed.refresh();
    });
    box.append(card);
  }

  document.querySelectorAll("[data-preset]").forEach((b) =>
    b.addEventListener("click", () => {
      const p = b.dataset.preset;
      const all = GROUPS.map((x) => state[x.id]);
      if (p === "apagar") {
        state.global.brightness = 0;
        all.forEach((s) => (s.brightness = 0));
      } else {
        state.global = { ...state.global, color: p === "quente" ? "FFD9A8" : "FFFFFF", brightness: 100, effect: "static" };
        all.forEach((s) => (s.follow_global = true));
      }
      changed();
    }));

  updateDetected(info);
  refreshAll();
}

function updateDetected(info) {
  for (const grp of GROUPS) {
    const el = document.querySelector(`[data-sub="${grp.id}"]`);
    const leds = info.groups.find((x) => x.id === grp.id)?.leds ?? 0;
    if (el) el.textContent = grp.sub + (leds ? "" : " · não detectado");
  }
}

function refreshAll() {
  editors.forEach((r) => r());
  document.documentElement.style.setProperty("--accent", scaled(state.global.color, state.global.brightness));
}

function setStatus(kind, text) {
  const s = document.getElementById("status");
  s.className = "status " + kind;
  s.textContent = text;
}

async function start() {
  const loading = document.getElementById("loading");
  const retry = document.getElementById("retry");
  loading.classList.remove("error");
  retry.hidden = true;
  document.getElementById("loading-text").textContent = "Conectando ao serviço do MyRGB…";
  setStatus("", "conectando");
  try {
    const info = await invoke("connect");
    if (!state) build(info);
    loading.hidden = true;
    document.getElementById("app").hidden = false;
    setStatus("ok", "conectado");
  } catch (e) {
    loading.classList.add("error");
    document.getElementById("loading-text").textContent = "Não consegui falar com o serviço do MyRGB: " + e;
    retry.hidden = false;
    setStatus("err", "desconectado");
  }
}

document.getElementById("retry").addEventListener("click", start);
start();
