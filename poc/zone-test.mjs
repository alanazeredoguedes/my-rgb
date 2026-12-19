// Teste de diagnostico: pinta a placa MSI LED a LED com o servidor ja rodando.
// Uso: node poc/zone-test.mjs <cor JRGB1> <cor JRAINBOW1> <cor JRAINBOW2> <cor ONBOARD>
// Cada cor e um hex (FF0000) ou uma lista separada por virgula que se repete ao longo da zona.
import net from "node:net";

const sock = net.connect(6742, "127.0.0.1");
let buf = Buffer.alloc(0);
const waiters = [];
sock.on("data", (d) => {
  buf = Buffer.concat([buf, d]);
  while (buf.length >= 16) {
    const size = buf.readUInt32LE(12);
    if (buf.length < 16 + size) break;
    const pkt = { id: buf.readUInt32LE(8), data: buf.subarray(16, 16 + size) };
    buf = buf.subarray(16 + size);
    const i = waiters.findIndex((w) => w.id === pkt.id);
    if (i >= 0) waiters.splice(i, 1)[0].res(pkt);
  }
});
function send(id, dev = 0, data = Buffer.alloc(0)) {
  const h = Buffer.alloc(16);
  h.write("ORGB", 0, "ascii");
  h.writeUInt32LE(dev, 4); h.writeUInt32LE(id, 8); h.writeUInt32LE(data.length, 12);
  sock.write(Buffer.concat([h, data]));
}
const req = (id, dev, data) => new Promise((res) => { waiters.push({ id, res }); send(id, dev, data); });
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n); return b; };

await req(40, 0, u32(5));
const n = (await req(0)).data.readUInt32LE(0);
let msi = -1;
for (let i = 0; i < n; i++) {
  const d = (await req(1, i, u32(5))).data;
  const len = d.readUInt16LE(8);
  if (d.toString("utf8", 10, 10 + len - 1).includes("MSI")) msi = i;
}
if (msi < 0) { console.log("placa MSI nao encontrada"); process.exit(1); }

const sizes = [1, 36, 12, 6]; // JRGB1, JRAINBOW1 (GPU), JRAINBOW2 (hub), ONBOARD - tamanhos calibrados
const args = process.argv.slice(2);
const colors = [];
sizes.forEach((sz, z) => {
  const pat = (args[z] || "000000").split(",");
  for (let k = 0; k < sz; k++) colors.push(pat[k % pat.length]);
});
const data = Buffer.alloc(4 + 2 + 4 * colors.length);
data.writeUInt32LE(data.length, 0);
data.writeUInt16LE(colors.length, 4);
colors.forEach((c, k) => data.set([0, 2, 4].map((i) => parseInt(c.slice(i, i + 2), 16)).concat(0), 6 + 4 * k));
send(1050, msi, data);
console.log(`MSI (dispositivo ${msi}): JRGB1=${args[0]} JRAINBOW1=${args[1]} JRAINBOW2=${args[2]} ONBOARD=${args[3]}`);
setTimeout(() => sock.end(), 200);
