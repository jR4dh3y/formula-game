// Custom-domain gateway for the Render server. WebSocket frames pass through unchanged.
export default {
  async fetch(request) {
    const url = new URL(request.url);
    if (request.method !== "GET" || !["/ws", "/health"].includes(url.pathname)) {
      return new Response("Not found", { status: 404 });
    }
    url.protocol = "https:";
    url.hostname = "f1-racecraft.onrender.com";
    url.port = "";
    url.search = "";
    return globalThis.fetch(new Request(url, request), { redirect: "manual" });
  },
};
