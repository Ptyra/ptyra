import { describe, expect, it } from "vitest";
import { ATLAS_SIZE, AtlasPacker, fillCellText } from "./atlas.ts";

describe("AtlasPacker", () => {
  it("atlas_reset_does_not_invalidate_slots_already_in_the_batch", () => {
    const packer = new AtlasPacker();
    packer.beginFrame();

    const first = packer.place("13px mono\0A", ATLAS_SIZE - 4, ATLAS_SIZE - 4);
    expect(first).not.toBeNull();
    const batch = [{ key: "A", slot: first!, gen: first!.gen }];

    const overflow = packer.place("13px mono\0B", 16, 16);
    expect(overflow).toBeNull();
    expect(packer.overflowed).toBe(true);

    const still = packer.lookup("13px mono\0A");
    expect(still).toEqual(first);
    expect(batch[0]!.slot.x).toBe(first!.x);
    expect(batch[0]!.slot.y).toBe(first!.y);
    expect(batch[0]!.gen).toBe(packer.gen);

    packer.endFrame();
    packer.beginFrame();
    expect(packer.gen).toBeGreaterThan(first!.gen);
    const again = packer.place("13px mono\0A", ATLAS_SIZE - 4, ATLAS_SIZE - 4);
    expect(again).not.toBeNull();
    expect(again!.gen).toBe(packer.gen);
    packer.endFrame();
  });
});

describe("fillCellText", () => {
  it("stretches box and block characters to the cell and leaves letters alone", () => {
    const drawn: unknown[] = [];
    let at = [0, 0, 1, 1];
    const ctx = {
      measureText: () => ({
        fontBoundingBoxAscent: 12, fontBoundingBoxDescent: 4,
        actualBoundingBoxLeft: 1, actualBoundingBoxRight: 7, actualBoundingBoxAscent: 11, actualBoundingBoxDescent: 4,
      }),
      save() {}, beginPath() {}, rect() {}, clip() {},
      restore() { at = [0, 0, 1, 1]; },
      translate(x: number, y: number) { at = [x, y, 1, 1]; },
      scale(x: number, y: number) { at = [at[0]!, at[1]!, x, y]; },
      // Where the font's full box lands: left, top, right, bottom.
      fillText(text: string, x: number, y: number) {
        const [dx, dy, sx, sy] = at as [number, number, number, number];
        drawn.push([text, dx + (x - 1) * sx, dy + (y - 11) * sy, dx + (x + 7) * sx, dy + (y + 4) * sy]);
      },
    } as unknown as CanvasRenderingContext2D;
    for (const text of ["\u2502", "\u2588"]) {
      fillCellText(ctx, text, 20, 36, 10, 18);
      expect(drawn.pop()).toEqual([text, 19.5, 35.5, 30.5, 54.5]);
    }
    fillCellText(ctx, "i", 20, 36, 10, 18);
    expect(drawn.pop()).toEqual(["i", 19, 38, 27, 53]);
  });
});
