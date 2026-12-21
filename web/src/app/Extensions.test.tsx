import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";
import { stubSource } from "../stub-source.ts";
import { App } from "./App.tsx";

afterEach(() => cleanup());

describe("Extensions page", () => {
  it("lists catalog rows and installs from the page", async () => {
    const calls: string[] = [];
    const source = stubSource({
      subscribe(listener) {
        listener({
          tree: [{ workspace: "local", tabs: [{ id: "t1", title: "1", panes: [{ id: "p1" }] }] }],
          asks: [],
          status: { lease: null, server: "running" },
          shown: "p1",
        });
        return () => {};
      },
      async extensions() {
        return {
          extensions: [{
            name: "hello",
            version: "0.1.0",
            description: "Greets",
            kind: "service",
            state: calls.includes("install") ? "running" : "not installed",
            enabled: calls.includes("install"),
            installed: calls.includes("install"),
            methods: ["hello.greet"],
            claimed: calls.includes("install") ? ["hello.greet"] : [],
            log: "started",
          }],
        };
      },
      async extension(action, name) {
        calls.push(`${action}:${name}`);
      },
    });
    render(<App source={source} />);
    await userEvent.click(screen.getByLabelText("Extensions"));
    expect(await screen.findByRole("heading", { name: "Extensions" })).toBeInTheDocument();
    expect(await screen.findByTestId("extension-hello")).toHaveTextContent("not installed");
    await userEvent.click(screen.getByRole("button", { name: "Install" }));
    expect(calls).toContain("install:hello");
    await userEvent.click(screen.getByText("hello"));
    expect(await screen.findByTestId("extension-detail")).toHaveTextContent("started");
  });

  it("updates from the extensions stream and warns before disabling the browser page", async () => {
    let state = "running";
    const source = stubSource({
      subscribe(listener) {
        listener({
          tree: [{ workspace: "local", tabs: [{ id: "t1", title: "1", panes: [{ id: "p1" }] }] }],
          asks: [],
          status: { lease: null, server: "running" },
          shown: "p1",
        });
        return () => {};
      },
      async extensions() {
        return {
          extensions: [{
            name: "browser",
            version: "0.1.0",
            description: "Browser",
            kind: "view",
            state,
            enabled: state !== "disabled",
            installed: true,
            methods: [],
            claimed: [],
            log: "",
          }],
        };
      },
      async extensionEvents(since) {
        if (since === undefined) {
          return {
            cursor: 1,
            snapshot: {
              extensions: [{
                name: "browser",
                version: "0.1.0",
                description: "Browser",
                kind: "view",
                state,
                enabled: true,
                installed: true,
                methods: [],
                claimed: [],
                log: "",
              }],
            },
          };
        }
        return { cursor: 2, events: state === "disabled" ? [{ id: 2 }] : [] };
      },
      async extension(action) {
        if (action === "disable") state = "disabled";
      },
    });
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
    render(<App source={source} />);
    await userEvent.click(screen.getByLabelText("Extensions"));
    expect(await screen.findByTestId("extension-browser")).toHaveTextContent("running");
    await userEvent.click(screen.getByRole("button", { name: "Disable" }));
    expect(confirm).toHaveBeenCalled();
    expect(screen.getByTestId("extension-browser")).toHaveTextContent("running");
    confirm.mockReturnValue(true);
    await userEvent.click(screen.getByRole("button", { name: "Disable" }));
    expect(await screen.findByTestId("extension-browser")).toHaveTextContent("disabled");
    confirm.mockRestore();
  });
});
