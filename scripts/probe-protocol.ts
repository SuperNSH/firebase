
const raw = fetch;
globalThis.fetch = ((url, init = {}) => raw(url, { ...init, keepalive: false, headers: { ...(init.headers ?? {}), Connection: "close" } })) as typeof fetch;
const base = "http://127.0.0.1:18080";
const db = "projects/demo-nsh/databases/(default)";
const channel = base + "/google.firestore.v1.Firestore/Write/channel?database=" + encodeURIComponent(db) + "&VER=8";
const headers = { Authorization: "Bearer owner", "google-cloud-resource-prefix": db };
const lines = Object.entries(headers).map(([k, v]) => k + ":" + v + "\r\n").join("");
function parse(text) {
  const out = [];
  for (;;) {
    text = text.replace(/^\s+/, "");
    const nl = text.indexOf("\n");
    if (nl < 0) return out;
    const size = Number(text.slice(0, nl));
    out.push(...JSON.parse(text.slice(nl + 1, nl + 1 + size)));
    text = text.slice(nl + 1 + size);
  }
}
const body = (messages, ofs) => "count=" + messages.length + "&ofs=" + ofs + messages.map((m, i) => "&req" + i + "___data__=" + encodeURIComponent(JSON.stringify(m))).join("");
async function open(first) {
  const s = { rid: 1000, ofs: 1, aid: 0, inbox: [] };
  const res = await fetch(channel + "&RID=" + s.rid++ + "&CVER=22&zx=a&t=1", { method: "POST", headers: { ...headers, "Content-Type": "application/x-www-form-urlencoded" }, body: "headers=" + encodeURIComponent(lines) + "&" + body([first], 0) });
  const text = await res.text();
  console.log("HANDSHAKE", res.status, JSON.stringify(text));
  for (const [id, p] of parse(text)) { s.aid = Math.max(s.aid, id); if (p[0] === "c") s.sid = p[1]; else s.inbox.push(p); }
  return s;
}
async function poll(s) {
  const controller = new AbortController();
  setTimeout(() => controller.abort(), 4000);
  try {
    const res = await fetch(channel + "&RID=rpc&SID=" + s.sid + "&AID=" + s.aid + "&CI=1&TYPE=xmlhttp&zx=b&t=1", { signal: controller.signal });
    const text = await res.text();
    console.log("POLL", res.status, JSON.stringify(text));
    for (const [id, p] of parse(text)) { if (id <= s.aid) continue; s.aid = id; s.inbox.push(p); }
  } catch (error) { console.log("POLL", String(error)); }
}
async function next(s) {
  for (let i = 0; i < 4 && s.inbox.length === 0; i++) await poll(s);
  const item = s.inbox.shift();
  console.log("GOT", JSON.stringify(item));
  return item;
}
async function send(s, message) {
  const res = await fetch(channel + "&SID=" + s.sid + "&RID=" + s.rid++ + "&AID=" + s.aid + "&zx=c&t=1", { method: "POST", headers: { "Content-Type": "application/x-www-form-urlencoded" }, body: body([message], s.ofs++) });
  console.log("SEND", res.status, JSON.stringify(await res.text()));
}
const name = db + "/documents/probe/counter" + Date.now();
const inc = { update: { name, fields: {} }, updateMask: { fieldPaths: [] }, updateTransforms: [{ fieldPath: "n", increment: { integerValue: "1" } }] };
const read = async () => console.log("COUNT", JSON.stringify((await (await fetch(base + "/v1/" + name, { headers })).json()).fields));
console.log("== fresh stream");
const a = await open({ database: db });
const hello = (await next(a))[0];
await send(a, { streamToken: hello.streamToken, writes: [inc] });
await new Promise((r) => setTimeout(r, 1000));
await read();
console.log("== resume with the handshake token, the reply unread");
const b = await open({ database: db, streamId: hello.streamId, streamToken: hello.streamToken });
const one = await next(b);
const two = await next(b);
await read();
console.log("== send again on the resumed stream");
const last = (two?.[0] ?? one?.[0])?.streamToken;
await send(b, { streamToken: last, writes: [inc] });
const three = await next(b);
await read();
console.log("== resume after reading that reply");
const c = await open({ database: db, streamId: hello.streamId, streamToken: three?.[0]?.streamToken });
await next(c);
await next(c);
await read();
console.log("== resume an unknown stream");
const d = await open({ database: db, streamId: "nope", streamToken: hello.streamToken });
await next(d);
console.log("== refused writes");
for (const write of [{ update: { name: db + "/documents/private-fs/someone", fields: {} } }, { update: { name: name + "x", fields: {} }, currentDocument: { exists: true } }]) {
  const e = await open({ database: db });
  const h = (await next(e))[0];
  await send(e, { streamToken: h.streamToken, writes: [write] });
  await next(e);
  await next(e);
}
console.log("== refused with a user token");
const f = await open({ database: db });
await next(f);
console.log("== database long polling");
const lp = await fetch("http://127.0.0.1:19000/.lp?start=t&ser=12345&cb=1&v=5&ns=demo-nsh");
const started = await lp.text();
console.log("LP", lp.status, JSON.stringify(started.slice(0, 4000)));
const m = started.match(/pLPCommand\(['"]start['"],\s*['"]?([^'",)]+)['"]?,\s*['"]?([^'",)]+)/);
console.log("LP match", JSON.stringify(m && m.slice(1)));
if (m) {
  const q = "http://127.0.0.1:19000/.lp?ns=demo-nsh&id=" + m[1] + "&pw=" + encodeURIComponent(m[2]);
  const first = fetch(q + "&ser=12346").then((r) => r.text());
  console.log("LP poll1", JSON.stringify((await first).slice(0, 4000)));
  const data = btoa(JSON.stringify({ t: "d", d: { r: 1, a: "q", b: { p: "/probe", h: "" } } })).replace(/\+/g, "-").replace(/\//g, "_");
  const poll2 = fetch(q + "&ser=12347&seg0=0&ts0=1&d0=" + data).then((r) => r.text());
  console.log("LP poll2", JSON.stringify((await poll2).slice(0, 4000)));
  console.log("LP poll3", JSON.stringify((await (await fetch(q + "&ser=12348")).text()).slice(0, 4000)));
  console.log("LP gone", JSON.stringify((await (await fetch(q + "&dframe=t&disconn=t")).text()).slice(0, 500)));
}
process.exit(0);
