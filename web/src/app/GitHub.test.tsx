import { cleanup, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import { createMockSource } from "../mock-source.ts";
import type { ExtensionRow } from "../source.ts";
import { App } from "./App.tsx";
import type { GitHubStatus } from "./GitHub.tsx";

afterEach(cleanup);

const status: GitHubStatus = { repo: "team/app", branch: "fix", head: "abc", base: "main", refused: null,
  commits: ["Fix it"], changed: 0, pr: null };
const pr = { number: 12, title: "Fix", url: "https://github.com/team/app/pull/12", head: "abc", base: "main", draft: false,
  checks: "passing" as const, failed: [], review: null, blocked: null, methods: ["squash", "rebase"] };

async function open(replies: Record<string, unknown>) {
  const source = createMockSource({ shown: "p1", asks: [], blocks: [],
    panes: [{ id: "p1", cwd: "/tmp", lines: ["p1"] }], tiles: { dir: "right", groups: [["p1"]] } });
  const row = { name: "github", claimed: ["github.status"] } as unknown as ExtensionRow;
  source.extensionEvents = async () => ({ cursor: 1, snapshot: { extensions: [row] } });
  const github = vi.fn(async (action: string) => {
    const reply = replies[action];
    if (reply instanceof Error) throw reply;
    return structuredClone(reply);
  });
  source.github = github as unknown as typeof source.github;
  source.paste = vi.fn(async () => {});
  source.sendKeys = vi.fn(async () => {});
  render(<App source={source} />);
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "GitHub" }));
  const dialog = within(screen.getByRole("dialog", { name: "GitHub" }));
  return { source, github, user, dialog };
}

it("creates a pull request only when its button is pressed", async () => {
  const replies: Record<string, unknown> = { status, create: { url: pr.url } };
  const { github, user, dialog } = await open(replies);
  const title = await dialog.findByLabelText("Title");
  expect(title).toHaveValue("Fix it");
  expect(github).toHaveBeenCalledTimes(1);
  await user.type(title, " now");
  await user.click(dialog.getByLabelText("Draft"));
  replies.status = { ...status, pr };
  await user.click(dialog.getByRole("button", { name: "Push and create" }));
  expect(github).toHaveBeenCalledWith("create", { pane: "p1", branch: "fix", head: "abc", title: "Fix it now", body: "", base: "main", draft: true });
  expect(await dialog.findByText("Pull request created.")).toBeVisible();
  expect(dialog.getByRole("link", { name: "#12 Fix" })).toHaveAttribute("href", pr.url);
});

it("merges the commit it showed, and offers nothing while the pull request is not ready", async () => {
  const replies: Record<string, unknown> = { status: { ...status, pr }, merge: new Error("The pull request changed on GitHub.") };
  const { github, user, dialog } = await open(replies);
  await user.selectOptions(await dialog.findByLabelText("How to merge"), "Rebase and merge");
  await user.click(dialog.getByRole("button", { name: "Merge into main" }));
  expect(github).toHaveBeenCalledWith("merge", { pane: "p1", branch: "fix", head: "abc", number: 12, pr_head: "abc", pr_base: "main", method: "rebase" });
  expect(await dialog.findByRole("alert")).toHaveTextContent("changed on GitHub");
  replies.status = { ...status, pr: { ...pr, checks: "pending", blocked: "Its checks have not finished." } };
  await user.click(dialog.getByRole("button", { name: "Refresh" }));
  expect(await dialog.findByText("Not ready to merge. Its checks have not finished.")).toBeVisible();
  expect(dialog.queryByRole("button", { name: /Merge/ })).toBeNull();
});

it("puts failed checks in Chat without sending them", async () => {
  const { source, user, dialog } = await open({
    status: { ...status, pr: { ...pr, checks: "failing", failed: ["test"], blocked: "Its checks are failing." } },
    failures: { text: "login failed" },
  });
  await user.click(await dialog.findByRole("button", { name: "Show what failed" }));
  expect(await dialog.findByText("login failed")).toBeVisible();
  await user.click(dialog.getByRole("button", { name: "Add to Chat" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByLabelText("Message")).toHaveValue("```\nlogin failed\n```\n");
  expect(source.paste).not.toHaveBeenCalled();
});

it("opens an issue in a worktree pane and leaves its text unsent", async () => {
  const { source, user, dialog } = await open({
    status, issues: [{ number: 7, title: "Login" }, { number: 8, title: "Other" }],
    issue: { branch: "issue-7-login", base: "origin/main", text: "Issue #7: Login" },
  });
  const split = vi.spyOn(source, "split");
  await dialog.findByLabelText("Title");
  await user.click(dialog.getByRole("button", { name: "Issues" }));
  await user.type(await dialog.findByLabelText("Find an issue"), "log");
  expect(dialog.queryByRole("button", { name: "#8 Other" })).toBeNull();
  await user.click(dialog.getByRole("button", { name: "#7 Login" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(split).toHaveBeenCalledWith("p1", "right", undefined, "issue-7-login", "origin/main");
  expect(screen.getByLabelText("Message")).toHaveValue("```\nIssue #7: Login\n```\n");
  expect(source.paste).not.toHaveBeenCalled();
  expect(source.sendKeys).not.toHaveBeenCalled();
});
