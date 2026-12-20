import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { createInterface } from "node:readline";
import { WebSocketServer } from "ws";

const key = randomBytes(32).toString("hex");
const sockets = new WebSocketServer({ noServer: true, maxPayload: 1024 * 1024 });
const server = createServer(async (req, res) => {
  res.setHeader("Content-Security-Policy", "default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'");
  res.setHeader("Cache-Control", "no-store");
  const path = req.url === "/" ? "/index.html" : req.url;
  const asset = /^\/assets\/[\w.-]+\.(js|css|ttf)$/.exec(path);
  if (req.headers.host !== host || (!asset && path !== "/index.html")) {
    return res.writeHead(404).end();
  }
  try {
    const data = await readFile(new URL("./dist" + path, import.meta.url));
    res.setHeader("Content-Type", asset ? (asset[1] === "js" ? "text/javascript" : asset[1] === "css" ? "text/css" : "font/ttf") : "text/html");
    res.end(data);
  } catch {
    res.writeHead(404).end();
  }
});
let host;
server.on("upgrade", (req, socket, head) => {
  if (req.url !== "/terminal" || req.headers.host !== host ||
      req.headers.origin !== "http://" + host || req.headers["sec-websocket-protocol"] !== key) {
    return socket.destroy();
  }
  sockets.handleUpgrade(req, socket, head, (ws) => {
    const child = spawn("../target/debug/ptyra-browser", [], { stdio: ["pipe", "pipe", "inherit"] });
    child.on("error", () => ws.terminate());
    child.stdin.on("error", () => ws.terminate());
    child.on("close", () => ws.close());
    ws.on("close", () => child.kill());
    ws.on("error", () => child.kill());
    ws.on("message", (data, binary) => {
      if (binary || data.includes(10) || child.stdin.writableLength > 1024 * 1024) return ws.terminate();
      child.stdin.write(data + "\n");
    });
    createInterface({ input: child.stdout }).on("line", (line) => {
      if (ws.bufferedAmount > 8 * 1024 * 1024) return ws.terminate();
      ws.send(line);
    });
  });
});
server.listen(0, "127.0.0.1", () => {
  host = "127.0.0.1:" + server.address().port;
  console.log("Private terminal link (keep it secret): http://" + host + "/#" + key);
});
