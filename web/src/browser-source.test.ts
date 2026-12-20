import { expect, it, vi } from "vitest";
import { createBrowserSource } from "./browser-source.ts";

it("shares one connection and replays pending input when a pane remounts", () => {
  const sockets: Socket[] = [];
  class Socket {
    constructor() { sockets.push(this); }
    onmessage?: (event: { data: string }) => void;
    close = vi.fn();
  }
  vi.stubGlobal("WebSocket", Socket);
  try {
    const source = createBrowserSource("key");
    const stop = source.subscribe(vi.fn());
    const unmount = source.subscribe(vi.fn());
    const update = { pane: "p14", shown: "p14", editor: "pwd" };
    sockets[0].onmessage?.({ data: JSON.stringify({ update }) });
    unmount();
    const paint = vi.fn();
    const close = source.subscribe(paint);
    expect(sockets).toHaveLength(1);
    expect(paint).toHaveBeenCalledWith(expect.objectContaining({ pane: "p14", editor: "pwd" }));
    stop();
    expect(sockets[0].close).not.toHaveBeenCalled();
    close();
    expect(sockets[0].close).toHaveBeenCalledOnce();
  } finally {
    vi.unstubAllGlobals();
  }
});
