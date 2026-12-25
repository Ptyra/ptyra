import type { PtyraSource } from "./source.ts";

export function stubSource(partial: Partial<PtyraSource> = {}): PtyraSource {
  return {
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
    ...partial,
  };
}
