import { channel } from "node:diagnostics_channel";
import { createInterface } from "node:readline";
import activate, { deactivate } from "../worker/main.mjs";

const { HOME, XDG_RUNTIME_DIR } = process.env;
if (!HOME?.startsWith("/tmp/po-") || XDG_RUNTIME_DIR !== HOME) {
  throw new Error("The test host requires an isolated scenario home");
}

const send = message => process.stdout.write(JSON.stringify(message) + "\n");
const handlers = new Map();

// Identical posts are coalesced. Count actual attach attempts without forwarding secrets.
if (process.env.PTYRA_PANE_ID) {
  channel("net.client.socket").subscribe(({ socket }) => {
    socket.once("connect", () => {
      const write = socket.write;
      socket.write = function (chunk, ...args) {
        if (String(chunk).includes('"method":"view.attach"')) send({ attach: true });
        return write.call(this, chunk, ...args);
      };
    });
  });
}

const input = createInterface({ input: process.stdin, terminal: false });
for (const signal of ["SIGTERM", "SIGHUP"]) process.once(signal, () => input.close());
try {
  await activate({
    log: console.error,
    panels: {
      handle(name, fn) { handlers.set(name, fn); },
      post(name, payload) {
        send({ name, payload, time: performance.now(), bytes: Buffer.byteLength(JSON.stringify(payload)) });
      },
    },
  });
  for await (const line of input) {
    try {
      const { name, input } = JSON.parse(line);
      send({ result: await handlers.get(name)(input) });
    } catch (error) {
      send({ error: error.message });
    }
  }
} finally {
  await deactivate();
}
