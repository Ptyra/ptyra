import type { PtyraSource, Updates } from "./source.ts";

export function stubUpdates(): Updates {
  let autoCheck = true;
  return {
    async status() { return { app: "1.0.0", server: "1.0.0", autoCheck, canInstall: true, canRestart: true }; },
    async setAutoCheck(enabled) { autoCheck = enabled; },
    async check() { return null; },
    async install() {},
    async restartServer() {},
  };
}

export function stubSource(partial: Partial<PtyraSource> = {}): PtyraSource {
  return {
    updates: stubUpdates(),
    subscribe() {
      return () => {};
    },
    async openTile() {},
    async closeTile() {},
    async sendKeys() {},
    async paste() {},
    async answer() {},
    async focus() {},
    async resize() {},
    async split() {
      return "";
    },
    async closePane() {},
    async zoom() {},
    async recentDestinations() {
      return [];
    },
    async rememberDestination() {},
    async createTab() { return "p1"; },
    async searchBlocks() {
      return [];
    },
    async paneReply() { throw new Error("NoReply"); },
    async paneRemote() {},
    ...partial,
  };
}
