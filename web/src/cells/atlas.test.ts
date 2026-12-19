import { describe, expect, it } from "vitest";
import { ATLAS_SIZE, AtlasPacker } from "./atlas.ts";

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
