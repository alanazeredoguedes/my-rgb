// Prova de conceito: fala o protocolo SDK do OpenRGB (porta 6742) sem dependencias.
// Uso: node poc/sdk-test.mjs [HEXCOR]   -> lista dispositivos e pinta a zona da GPU (MSI JRAINBOW1)
import net from "node:net";

const PKT = {
  REQUEST_CONTROLLER_COUNT: 0,
  REQUEST_CONTROLLER_DATA: 1,
  REQUEST_PROTOCOL_VERSION: 40,
  SET_CLIENT_NAME: 50,
  UPDATEZONELEDS: 1051,
};
const CLIENT_PROTOCOL = 5;

const sock = net.connect(6742, "127.0.0.1");
let buf = Buffer.alloc(0);
const waiters = [];

sock.on("data", (d) => {
  buf = Buffer.concat([buf, d]);
  while (buf.length >= 16) {
    const size = buf.readUInt32LE(12);
    if (buf.length < 16 + size) break;
    const pkt = { dev: buf.readUInt32LE(4), id: buf.readUInt32LE(8), data: buf.subarray(16, 16 + size) };
    buf = buf.subarray(16 + size);
    waiters.shift()?.(pkt);
  }
});

function send(id, dev = 0, data = Buffer.alloc(0)) {
  const h = Buffer.alloc(16);
  h.write("ORGB", 0, "ascii");
  h.writeUInt32LE(dev, 4);
  h.writeUInt32LE(id, 8);
  h.writeUInt32LE(data.length, 12);
  sock.write(Buffer.concat([h, data]));
}
const request = (id, dev, data) => new Promise((res) => { waiters.push(res); send(id, dev, data); });
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };

// Le so o que precisamos do bloco de dados do controlador: nome e zonas.
function parseController(d, proto) {
  let o = 4; // data_size
  const type = d.readInt32LE(o); o += 4;
  const str = () => { const n = d.readUInt16LE(o); o += 2; const s = d.toString("utf8", o, o + n - 1); o += n; return s; };
  const name = str();
  if (proto >= 1) str(); // vendor
  str(); str(); str(); str(); // description, version, serial, location
  const numModes = d.readUInt16LE(o); o += 2;
  o += 4; // active mode
  for (let i = 0; i < numModes; i++) {
    str(); o += 4; o += 4; // name, value, flags
    o += 4 * 2; // speed min/max
    if (proto >= 3) o += 4 * 2; // brightness min/max
    o += 4 * 2; // colors min/max
    o += 4; if (proto >= 3) o += 4; // speed, brightness
    o += 4 * 2; // direction, color_mode
    const nc = d.readUInt16LE(o); o += 2 + nc * 4;
  }
  const numZones = d.readUInt16LE(o); o += 2;
  const zones = [];
  for (let i = 0; i < numZones; i++) {
    const zname = str();
    o += 4; // type
    o += 4; o += 4; // leds_min, leds_max
    const count = d.readUInt32LE(o); o += 4;
    const mlen = d.readUInt16LE(o); o += 2 + mlen;
    if (proto >= 4) { const ns = d.readUInt16LE(o); o += 2; for (let s = 0; s < ns; s++) { str(); o += 4 * 3; } }
    if (proto >= 5) o += 4; // zone flags
    zones.push({ name: zname, count });
  }
  return { type, name, zones };
}

const hex = (process.argv[2] || "FFFFFF").replace("#", "");
const [r, g, b] = [0, 2, 4].map((i) => parseInt(hex.slice(i, i + 2), 16));

const t0 = Date.now();
const ver = await request(PKT.REQUEST_PROTOCOL_VERSION, 0, u32(CLIENT_PROTOCOL));
const proto = Math.min(CLIENT_PROTOCOL, ver.data.readUInt32LE(0));
send(PKT.SET_CLIENT_NAME, 0, Buffer.from("MyRGB-poc\0"));
const count = (await request(PKT.REQUEST_CONTROLLER_COUNT)).data.readUInt32LE(0);
console.log(`servidor: protocolo ${ver.data.readUInt32LE(0)}, usando ${proto}; ${count} dispositivos`);

let target = null;
for (let i = 0; i < count; i++) {
  const c = parseController((await request(PKT.REQUEST_CONTROLLER_DATA, i, u32(proto))).data, proto);
  console.log(`  ${i}: ${c.name}  zonas: ${c.zones.map((z) => `${z.name}(${z.count})`).join(" ")}`);
  const zi = c.zones.findIndex((z) => z.name === "JRAINBOW1");
  if (zi >= 0) target = { dev: i, zone: zi, count: c.zones[zi].count };
}

if (target) {
  const data = Buffer.alloc(4 + 4 + 2 + 4 * target.count);
  data.writeUInt32LE(data.length, 0);
  data.writeUInt32LE(target.zone, 4);
  data.writeUInt16LE(target.count, 8);
  for (let k = 0; k < target.count; k++) data.set([r, g, b, 0], 10 + 4 * k);
  send(PKT.UPDATEZONELEDS, target.dev, data);
  console.log(`GPU (dispositivo ${target.dev}, zona ${target.zone}, ${target.count} LEDs) -> #${hex}`);
}
setTimeout(() => { sock.end(); console.log(`tempo total: ${Date.now() - t0} ms`); }, 200);
