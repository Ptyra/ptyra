import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { createMockSource } from "../mock-source.ts";
import { CellCanvas } from "./CellCanvas.tsx";

const originalGetContext = HTMLCanvasElement.prototype.getContext;
const originalDpr = Object.getOwnPropertyDescriptor(window, "devicePixelRatio");
const originalClientWidth = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
const originalClientHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientHeight");

function stubContext(): CanvasRenderingContext2D {
  const ctx = {
    canvas: null as unknown as HTMLCanvasElement,
    fillStyle: "",
    strokeStyle: "",
    font: "",
    textBaseline: "alphabetic",
    textAlign: "start",
    globalAlpha: 1,
    lineWidth: 1,
    fillRect() {},
    fillText() {},
    clearRect() {},
    drawImage() {},
    setTransform() {},
    save() {},
    restore() {},
    beginPath() {},
    closePath() {},
    moveTo() {},
    lineTo() {},
    stroke() {},
    strokeRect() {},
    rect() {},
    clip() {},
    setLineDash() {},
    measureText(text: string) {
      return { width: text.length * 8 };
    },
  };
  return ctx as unknown as CanvasRenderingContext2D;
}

afterEach(() => {
  cleanup();
  HTMLCanvasElement.prototype.getContext = originalGetContext;
  if (originalDpr) {
    Object.defineProperty(window, "devicePixelRatio", originalDpr);
  }
  if (originalClientWidth) {
    Object.defineProperty(HTMLElement.prototype, "clientWidth", originalClientWidth);
  }
  if (originalClientHeight) {
    Object.defineProperty(HTMLElement.prototype, "clientHeight", originalClientHeight);
  }
});

describe("CellCanvas", () => {
  it("hidpi_backing_store_is_device_pixel_ratio_times_css_size", async () => {
    Object.defineProperty(window, "devicePixelRatio", { configurable: true, value: 2 });
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 400 });
    Object.defineProperty(HTMLElement.prototype, "clientHeight", { configurable: true, get: () => 240 });
    HTMLCanvasElement.prototype.getContext = function getContext(this: HTMLCanvasElement, kind: string) {
      if (kind !== "2d") {
        return null;
      }
      const ctx = stubContext();
      Object.defineProperty(ctx, "canvas", { configurable: true, value: this });
      return ctx;
    } as typeof HTMLCanvasElement.prototype.getContext;

    render(<CellCanvas source={createMockSource()} />);
    const canvas = (await screen.findByTestId("pane-canvas")) as HTMLCanvasElement;
    await waitFor(() => {
      expect(canvas.style.width).not.toBe("");
    });
    const cssWidth = parseFloat(canvas.style.width);
    expect(cssWidth).toBeGreaterThan(0);
    expect(canvas.width).toBe(cssWidth * 2);
  });

  it("lost_gpu_context_gets_a_fresh_painted_canvas", async () => {
    HTMLCanvasElement.prototype.getContext = function getContext(this: HTMLCanvasElement, kind: string) {
      if (kind !== "2d") {
        return null;
      }
      const ctx = stubContext();
      Object.defineProperty(ctx, "canvas", { configurable: true, value: this });
      return ctx;
    } as typeof HTMLCanvasElement.prototype.getContext;

    render(<CellCanvas source={createMockSource()} />);
    const first = (await screen.findByTestId("pane-canvas")) as HTMLCanvasElement;
    await waitFor(() => expect(first.style.width).not.toBe(""));
    const lost = new Event("webglcontextlost", { cancelable: true });
    act(() => {
      first.dispatchEvent(lost);
    });
    expect(lost.defaultPrevented).toBe(true);
    const second = (await screen.findByTestId("pane-canvas")) as HTMLCanvasElement;
    expect(second).not.toBe(first);
    await waitFor(() => expect(second.style.width).not.toBe(""));
  });
});
