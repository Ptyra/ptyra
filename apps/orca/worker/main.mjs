import { createBridge, location } from "./bridge.mjs";

let bridge;

export default async function activate(orca) {
  bridge = createBridge({
    location: location(),
    post: (name, state) => orca.panels.post(name, state),
    log: orca.log,
  });
  for (const name of ["hello", "select", "answer", "search", "openApp"]) {
    orca.panels.handle(name, input => bridge.handle(name, input));
  }
  bridge.start();
}

export async function deactivate() {
  await bridge.stop();
}
