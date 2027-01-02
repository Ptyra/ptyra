import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import { App } from "./App.tsx";

const defaults = { disk: "block", delete: "ask", push: "ask", discard: "ask" };
const labels = ["Erase a disk", "Delete files outside the project folder", "Force push", "Throw away uncommitted work"];
const note = "These catch mistakes. They do not contain an agent: a command inside a script is not seen. Codex cannot ask, so Ask me blocks there. Codex has no guardrails until you trust ptyra's hooks. Grok needs its hooks saved again.";
afterEach(cleanup);

async function setup(older = false) {
  const source = createMockSource({ asks: [] });
  const guards = vi.fn(async (save?: typeof defaults) => {
    if (older) throw new Error("unknown method guard.get");
    return save ?? defaults;
  });
  Object.assign(source, { guards });
  const user = userEvent.setup();
  render(<App source={source} />);
  await user.click(screen.getByRole("button", { name: "Settings" }));
  return { user, guards };
}

it("shows the four rules with their settings", async () => {
  const { user } = await setup();
  await user.click(await screen.findByRole("button", { name: "Guardrails" }));
  labels.forEach((label, i) => {
    const select = screen.getByRole("combobox", { name: label });
    expect(select).toHaveValue(i === 0 ? "block" : "ask");
    expect(within(select).getAllByRole("option").map(o => o.textContent)).toEqual(["Block", "Ask me", "Allow"]);
  });
});
it("saves a changed rule", async () => {
  const { user, guards } = await setup();
  await user.click(await screen.findByRole("button", { name: "Guardrails" }));
  await user.selectOptions(screen.getByLabelText("Force push"), "allow");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(guards.mock.calls.filter(c => c[0])).toEqual([[{ ...defaults, push: "allow" }]]));
});
it("cancel changes nothing", async () => {
  const { user, guards } = await setup();
  await user.click(await screen.findByRole("button", { name: "Guardrails" }));
  await user.selectOptions(screen.getByLabelText("Erase a disk"), "allow");
  await user.click(screen.getByRole("button", { name: "Cancel" }));
  expect(guards.mock.calls.filter(c => c[0])).toEqual([]);
});
it("saving other settings does not touch guardrails", async () => {
  const { user, guards } = await setup();
  await screen.findByRole("button", { name: "Guardrails" });
  await user.click(screen.getByRole("button", { name: "Panels" }));
  await user.selectOptions(screen.getByLabelText("Left"), "History");
  await user.click(screen.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(screen.queryByRole("dialog", { name: "Settings" })).toBeNull());
  expect(guards.mock.calls.filter(c => c[0])).toEqual([]);
});
it("an older server hides the page", async () => {
  const { guards } = await setup(true);
  await waitFor(() => expect(guards).toHaveBeenCalled());
  expect(screen.queryByRole("button", { name: "Guardrails" })).toBeNull();
});
it("says what it does not catch", async () => {
  const { user } = await setup();
  await user.click(await screen.findByRole("button", { name: "Guardrails" }));
  expect(screen.getByText(note)).toBeVisible();
});
