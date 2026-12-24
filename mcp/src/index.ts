// MCP server for Real. ChatGPT, Claude, Gemini or any other MCP client calls /mcp/<key>; the app holds a WebSocket open on /app with the same key.
// The key is made by the app, 160 random bits, and picks the room the two meet in.
import { GUIDES } from "./guides";
import { DurableObject } from "cloudflare:workers";
import { INSTRUCTIONS, TOOLS } from "./tools";

interface Env { ROOMS: DurableObjectNamespace<Room> }
type Reply = { ok: boolean; text: string; image?: string };
type Rpc = { jsonrpc?: string; id?: string | number | null; method?: string; params?: any };

const KEY = /^[0-9a-f]{40}$/;
const VERSIONS = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_BODY = 8_000_000;
// Real answers within 40 seconds, even if only to say it is still busy. Many AIs give up at 60.
const WAIT = 50_000;
const MAX_FILE = 25_000_000;
// A phone may freeze Real while another app is in front, if building in the background is off. Give people time to switch back.
const BACK = 25_000;
const RECENT = 60 * 60_000;

export default {
  async fetch(req, env): Promise<Response> {
    const path = new URL(req.url).pathname;
    // Pasting this code into the dashboard leaves out its storage, and nothing works without it.
    if (!env.ROOMS) return new Response("This Worker is missing its ROOMS binding. Deploy it from the GitHub repository, which adds it for you. The steps are in mcp/README.md.\n", { status: 500 });
    const viaLink = path.match(/^\/mcp\/([^/]+)\/?$/);
    const key = viaLink ? viaLink[1] : path === "/app" ? (req.headers.get("Authorization") ?? "").replace(/^Bearer /, "") : "";
    if (!KEY.test(key)) return new Response("Not found\n", { status: 404 });
    return env.ROOMS.get(env.ROOMS.idFromName(key)).fetch(req);
  },
} satisfies ExportedHandler<Env>;

export class Room extends DurableObject<Env> {
  private waiting = new Map<string, (r: Reply) => void>();
  private arrivals = new Set<() => void>();

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    // Answered without waking the room, so an idle app costs nothing.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  async fetch(req: Request): Promise<Response> {
    if (new URL(req.url).pathname === "/app") {
      if (req.headers.get("Upgrade") !== "websocket") return new Response("Expected a WebSocket\n", { status: 426 });
      // One app per key: the newest wins.
      for (const old of this.ctx.getWebSockets()) old.close(4000, "Real connected from another window");
      const { 0: client, 1: server } = new WebSocketPair();
      this.ctx.acceptWebSocket(server);
      for (const go of [...this.arrivals]) go();
      return new Response(null, { status: 101, webSocket: client });
    }
    if (req.method !== "POST") return new Response(null, { status: 405, headers: { Allow: "POST" } });
    const body = await req.text();
    if (body.length > MAX_BODY) return new Response("Too large\n", { status: 413 });
    const from = caller(req);
    let msg: Rpc | Rpc[];
    try { msg = JSON.parse(body); } catch { return Response.json(fail(null, -32700, "Invalid JSON"), { status: 400 }); }
    const out = (await Promise.all((Array.isArray(msg) ? msg : [msg]).map((m) => this.rpc(m, from)))).filter((r) => r !== null);
    // Notifications and responses get no body.
    if (!out.length) return new Response(null, { status: 202 });
    // The session id carries the AI's name, so later calls say who they are from and nothing needs storing.
    const hello = Array.isArray(msg) ? undefined : msg.method === "initialize" ? msg : undefined;
    return Response.json(Array.isArray(msg) ? out : out[0], hello && { headers: { "Mcp-Session-Id": `${crypto.randomUUID()}.${pack(named(hello))}` } });
  }

  private async rpc(m: Rpc, from: string): Promise<object | null> {
    if (!m || typeof m !== "object" || typeof m.method !== "string") return m && typeof m === "object" && ("result" in m || "error" in m) ? null : fail(null, -32600, "Invalid request");
    if (m.id === undefined || m.id === null) return null;
    const ok = (result: object) => ({ jsonrpc: "2.0", id: m.id, result });
    switch (m.method) {
      case "initialize": {
        const v = m.params?.protocolVersion;
        // Real shows its Approve notification now, but the answer can take a while, so the AI isn't kept waiting for it here.
        this.tell({ id: crypto.randomUUID(), tool: "connect", args: {}, from: named(m) });
        return ok({ protocolVersion: VERSIONS.includes(v) ? v : VERSIONS[0], capabilities: { tools: {} }, serverInfo: { name: "real", title: "Real", version: "1.0.8" }, instructions: INSTRUCTIONS });
      }
      case "ping": return ok({});
      case "tools/list": return ok({ tools: TOOLS });
      case "tools/call": {
        const name = m.params?.name;
        if (!TOOLS.some((t) => t.name === name)) return fail(m.id, -32602, `Unknown tool: ${name}`);
        const args = m.params?.arguments ?? {};
        if (name === "how_to") { const g = GUIDES[String((args as any).topic)]; return ok({ content: [{ type: "text", text: g ?? `There is no guide for that. There are: ${Object.keys(GUIDES).join(", ")}` }], isError: !g }); }
        const r = name === "add_reference" ? await this.reference(args, from) : await this.ask(name, args, from);
        const content: object[] = [{ type: "text", text: r.text }];
        if (r.image) content.unshift({ type: "image", data: r.image, mimeType: "image/jpeg" });
        return ok({ content, isError: !r.ok });
      }
      default: return fail(m.id, -32601, `Unknown method: ${m.method}`);
    }
  }

  private app() { return this.ctx.getWebSockets().filter((w) => w.readyState === WebSocket.OPEN).at(-1); }
  private tell(m: object) { try { this.app()?.send(JSON.stringify(m)); } catch { /* it asks again at the first tool call */ } }
  /** Fetches the file here, so the user's own device never opens an address an AI chose. */
  private async reference(a: any, from: string): Promise<Reply> {
    const no = (text: string) => ({ ok: false, text });
    let file: Uint8Array | string, name = typeof a?.name === "string" ? a.name : "";
    if (typeof a?.data === "string" && a.data) {
      file = a.data.slice(a.data.lastIndexOf(",") + 1).replace(/\s/g, "");
      if (!/^[A-Za-z0-9+/]+=*$/.test(file as string)) return no("data must be the file in base64.");
    } else {
      let u: URL;
      try { u = new URL(String(a?.url ?? "")); } catch { return no("Give the https address of a picture or video, or the picture itself as data."); }
      if (u.protocol !== "https:" || u.port || u.username || !/\.[a-z][a-z0-9-]*$/i.test(u.hostname)) return no("url must be a public https address.");
      let r: Response;
      try { r = await fetch(u, { headers: { Accept: "image/*,video/*", "User-Agent": "Real/1.0" }, signal: AbortSignal.timeout(20_000) }); } catch { return no("That address didn't answer."); }
      if (!r.ok || !r.body) return no(`That address answered with error ${r.status}. Try another copy of the file.`);
      if (/html|json|xml|text/.test(r.headers.get("Content-Type") ?? "")) return no("That address leads to a page, not to a file. Use the address of the picture or video itself.");
      const parts: Uint8Array[] = [];
      let n = 0;
      try { for await (const p of r.body as unknown as AsyncIterable<Uint8Array>) { n += p.length; if (n > MAX_FILE) { return no("That file is over 25 MB."); } parts.push(p); } } catch { return no("The download broke off."); }
      const all = new Uint8Array(n);
      n = 0;
      for (const p of parts) { all.set(p, n); n += p.length; }
      file = all;
      if (!name) try { name = decodeURIComponent(u.pathname.split("/").pop() ?? ""); } catch { /* left without a name */ }
    }
    return this.ask("add_reference", { name: name.slice(0, 60) || "Reference" }, from, file);
  }
  private async ask(tool: string, args: unknown, from: string, file?: Uint8Array | string): Promise<Reply> {
    if (!this.app() && Date.now() - ((await this.ctx.storage.get<number>("left")) ?? 0) < RECENT) await new Promise<void>((done) => {
      const end = () => { clearTimeout(t); this.arrivals.delete(end); done(); };
      const t = setTimeout(end, BACK);
      this.arrivals.add(end);
      if (this.app()) end();
    });
    const ws = this.app();
    if (!ws) return { ok: false, text: "Real isn't connected. Ask the user to open Real, tap Connect AI and turn it on. On a phone it goes on working in the background if Build in the background is on there, for up to an hour between requests." };
    const id = crypto.randomUUID();
    return new Promise((done) => {
      const end = (r: Reply) => { clearTimeout(t); this.waiting.delete(id); done(r); };
      const t = setTimeout(() => end({ ok: false, text: "Real didn't answer in time. Its window may be minimized or busy. The change may still go through, so check the scene before trying again." }), WAIT);
      this.waiting.set(id, end);
      try {
        // A file goes first, in pieces that each make sense as base64.
        if (typeof file === "string") for (let i = 0; i < file.length; i += 600_000) ws.send(JSON.stringify({ id, part: file.slice(i, i + 600_000) }));
        else if (file) for (let i = 0; i < file.length; i += 450_000) ws.send(JSON.stringify({ id, part: base64(file.subarray(i, i + 450_000)) }));
        ws.send(JSON.stringify({ id, tool, args, from }));
      } catch { end({ ok: false, text: "Real just disconnected. Try again in a moment." }); }
    });
  }

  webSocketMessage(_ws: WebSocket, data: string | ArrayBuffer) {
    if (typeof data !== "string") return;
    try { const r = JSON.parse(data); this.waiting.get(r.id)?.({ ok: r.ok === true, text: String(r.text ?? ""), image: typeof r.image === "string" ? r.image : undefined }); } catch { /* not ours */ }
  }
  webSocketClose(ws: WebSocket) {
    if (this.ctx.getWebSockets().some((w) => w !== ws && w.readyState === WebSocket.OPEN)) return;
    void this.ctx.storage.put("left", Date.now());
    for (const end of [...this.waiting.values()]) end({ ok: false, text: "Real was closed or lost its connection." });
  }
  webSocketError(ws: WebSocket) { this.webSocketClose(ws); }
}

function base64(b: Uint8Array) { let s = ""; for (let i = 0; i < b.length; i += 8192) s += String.fromCharCode(...b.subarray(i, i + 8192)); return btoa(s); }
const named = (m: Rpc) => String(m.params?.clientInfo?.title ?? m.params?.clientInfo?.name ?? "").slice(0, 60);
const pack = (s: string) => [...new TextEncoder().encode(s)].map((b) => b.toString(16).padStart(2, "0")).join("");
/** The name given when this session began, or failing that whatever the client calls itself. */
function caller(req: Request): string {
  const hex = (req.headers.get("Mcp-Session-Id") ?? "").match(/^[0-9a-f-]{36}\.((?:[0-9a-f]{2})+)$/)?.[1];
  return hex ? new TextDecoder().decode(new Uint8Array(hex.match(/../g)!.map((h) => parseInt(h, 16)))) : (req.headers.get("User-Agent") ?? "").slice(0, 60);
}
const fail = (id: Rpc["id"], code: number, message: string) => ({ jsonrpc: "2.0", id: id ?? null, error: { code, message } });
