// Protocol test with a stand-in for the app. Start `npm run dev` first, then `npm test`.
import assert from "node:assert/strict";
import { randomBytes } from "node:crypto";
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import WebSocket from "ws";

const base = process.env.URL ?? "http://localhost:8787";
const key = randomBytes(20).toString("hex");
const connect = async (k) => { const c = new Client({ name: "test", version: "1" }); await c.connect(new StreamableHTTPClientTransport(new URL(`${base}/mcp/${k}`))); return c; };
const app = (k, onAsk) => new Promise((ok, no) => { const w = new WebSocket(`${base.replace("http", "ws")}/app`, { headers: { Authorization: `Bearer ${k}` } }); w.on("open", () => ok(w)); w.on("error", no); w.on("message", (m) => { if (String(m) !== "pong") onAsk(JSON.parse(m), w); }); });

const c = await connect(key);
assert.deepEqual((await c.listTools()).tools.map((t) => t.name), ["get_scene", "python", "how_to", "proportions", "blueprint", "build", "screenshot", "look_around", "script", "check_model", "roblox_car", "find_sounds", "sound", "record_video", "add_reference", "see_reference", "library", "undo", "redo"]);
let r = await c.callTool({ name: "how_to", arguments: { topic: "vehicle" } });
assert.ok(!r.isError && r.content[0].text.includes("wheelbase"));
assert.ok((await c.callTool({ name: "how_to", arguments: { topic: "nope" } })).isError);
r = await c.callTool({ name: "get_scene", arguments: {} });
assert.ok(r.isError && r.content[0].text.includes("isn't connected"));

const w = await app(key, (q, w) => w.send(JSON.stringify({ id: q.id, ok: true, text: `${q.tool}:${JSON.stringify(q.args)}`, image: q.tool === "screenshot" ? "AAAA" : null })));
r = await c.callTool({ name: "build", arguments: { steps: [{ op: "add" }] } });
assert.equal(r.content[0].text, 'build:{"steps":[{"op":"add"}]}');
r = await c.callTool({ name: "screenshot", arguments: {} });
assert.equal(r.content[0].type, "image");
await Promise.all(Array.from({ length: 20 }, async (_, i) => assert.equal((await c.callTool({ name: "get_scene", arguments: { i } })).content[0].text, `get_scene:{"i":${i}}`)));

// A file reaches the app whole and in order, ahead of its request, and nothing but public https is fetched.
{
  const k = randomBytes(20).toString("hex"), pic = randomBytes(1_500_000);
  let got = Buffer.alloc(0), at;
  await app(k, (q, w) => { if (q.part) { at = q.id; got = Buffer.concat([got, Buffer.from(q.part, "base64")]); } else if (q.tool === "add_reference") w.send(JSON.stringify({ id: q.id, ok: at === q.id && got.equals(pic) && !q.args.data, text: q.args.name })); });
  const f = await connect(k);
  r = await f.callTool({ name: "add_reference", arguments: { data: `data:image/png;base64,${pic.toString("base64")}`, name: "Fox" } });
  assert.ok(!r.isError && r.content[0].text === "Fox");
  for (const url of ["http://example.com/a.png", "https://127.0.0.1/a.png", "https://[::1]/a.png", "https://localhost/a.png", "https://example.com:8443/a.png", "nope"]) assert.ok((await f.callTool({ name: "add_reference", arguments: { url } })).isError, url);
}

// The app hears who is connecting, and who each later call is from.
{
  const k = randomBytes(20).toString("hex"), seen = [];
  await app(k, (q, w) => { seen.push([q.tool, q.from]); w.send(JSON.stringify({ id: q.id, ok: true, text: "" })); });
  const n = new Client({ name: "Gemini é", version: "1" }); await n.connect(new StreamableHTTPClientTransport(new URL(`${base}/mcp/${k}`)));
  await n.callTool({ name: "undo", arguments: {} });
  assert.deepEqual(seen, [["connect", "Gemini é"], ["undo", "Gemini é"]]);
}

// Another key is another room.
const other = await connect(randomBytes(20).toString("hex"));
assert.ok((await other.callTool({ name: "get_scene", arguments: {} })).isError);

// The newest app takes over, and losing it mid-call reports straight away.
const closed = new Promise((ok) => w.on("close", ok));
await app(key, (_, w) => w.close());
await closed;
r = await c.callTool({ name: "get_scene", arguments: {} });
assert.ok(r.isError && r.content[0].text.includes("lost its connection"), r.content[0].text);

// On a phone, Real drops out while the AI's app is in front. A request made then waits for it to come back.
const late = c.callTool({ name: "get_scene", arguments: {} });
await new Promise((ok) => setTimeout(ok, 1500));
await app(key, (q, w) => w.send(JSON.stringify({ id: q.id, ok: true, text: "back" })));
assert.equal((await late).content[0].text, "back");

await assert.rejects(c.callTool({ name: "format_disk", arguments: {} }));
for (const [path, init, want] of [["/mcp/short", { method: "POST" }, 404], ["/app", {}, 404], [`/mcp/${key}`, {}, 405], [`/mcp/${key}`, { method: "POST", body: "{" }, 400], ["/", {}, 200]]) assert.equal((await fetch(base + path, init)).status, want, path);
console.log("All MCP checks passed");
process.exit(0);
