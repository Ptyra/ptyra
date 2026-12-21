import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { WslSetup } from "./WslSetup.tsx";

afterEach(cleanup);

it("refreshes missing WSL and asks before installing in the chosen distribution", async () => {
  const setup = vi.fn().mockResolvedValueOnce(["Debian","Ubuntu"]).mockResolvedValueOnce(["Ubuntu"]).mockResolvedValueOnce(null);
  const ready = vi.fn();
  const user = userEvent.setup();
  render(<WslSetup initial={[]} setup={setup} ready={ready} />);
  expect(screen.getByText("wsl --install")).toBeInTheDocument();
  await user.click(screen.getByText("Refresh"));
  await user.selectOptions(screen.getByRole("combobox"), "Ubuntu");
  await user.click(screen.getByText("Connect"));
  expect(setup).toHaveBeenLastCalledWith("Ubuntu", false);
  expect(ready).not.toHaveBeenCalled();
  await user.click(screen.getByText("Install Ptyra"));
  expect(setup).toHaveBeenLastCalledWith("Ubuntu", true);
  expect(ready).toHaveBeenCalledOnce();
});

it("lets the user back out of installation and connect to an existing server", async () => {
  const setup = vi.fn().mockResolvedValueOnce(["Debian"]).mockResolvedValueOnce(null);
  const ready = vi.fn();
  const user = userEvent.setup();
  render(<WslSetup initial={["Debian", "Ubuntu"]} setup={setup} ready={ready} />);
  await user.click(screen.getByText("Connect"));
  await user.click(screen.getByText("Back"));
  await user.selectOptions(screen.getByRole("combobox"), "Ubuntu");
  await user.click(screen.getByText("Connect"));
  expect(setup.mock.calls).toEqual([["Debian",false],["Ubuntu",false]]);
  expect(ready).toHaveBeenCalledOnce();
});
