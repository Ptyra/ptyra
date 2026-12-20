import { readFileSync } from "node:fs";
import { expect, type Page } from "@intendedjs/playwright";
import { artifactPath, intent, steps } from "intended";
import { dashboard } from "./browser.ts";

intent("the panel lists panes and history, and search narrows it")
  .given(dashboard)
  .when("two commands finish", async ({ run, page, pane }) => {
    await run("echo apples");
    await run("echo pears");
    await expect(page.getByRole("complementary").getByRole("button", { name: pane })).toBeVisible();
    const history = page.getByTestId("history").locator(".cmd");
    await expect(history).toHaveText(["echo apples", "echo pears"]);
    return { history, search: page.getByPlaceholder("Search history") };
  })
  .and("the user searches for part of the second command", async ({ search, history }) => {
    await search.pressSequentially("pear");
    await expect(history).toHaveText(["echo pears"]);
  })
  .and("the user clears the search", ({ search }) => search.clear())
  .then("both commands return", ({ history }) => expect(history).toHaveText(["echo apples", "echo pears"]));

const ask = steps("a visible ask", it => it.given(dashboard)
  .and("a command finishes and the pane asks for a decision", async ({ run, call, pane, page }) => {
    const command = "echo preparing the workspace for the next step";
    await run(command);
    const choices = [{ label: "yes", keys: ": e2e-yes\r" }, { label: "no", keys: ": e2e-no\r" }];
    const { id }: { id: string } = await call("ask.open", { pane, prompt: "Proceed?", choices });
    const prompt = page.getByText("Proceed?", { exact: true });
    const history = page.getByText(command, { exact: true });
    await expect(history).toBeVisible();
    await expect(prompt).toBeVisible();
    for (const { label } of choices) {
      await expect(page.getByRole("button", { name: label, exact: true })).toBeVisible();
    }
    return { id, prompt, history };
  }));

intent("only an ask's button answers it, once")
  .given(ask)
  .when("the user clicks the prompt, pane and history row", async ({ prompt, page, history, pane, call }) => {
    await prompt.click();
    await page.getByRole("button", { name: new RegExp(pane) }).click();
    await history.click();
    const answers = async () => {
      const blocks: { command_typed: string }[] = await call("block.list", { pane });
      return blocks.map(b => b.command_typed).filter(command => command?.startsWith(": e2e-"));
    };
    return { answers };
  })
  .and("the ask remains open through the next worker update", async ({ call, id, prompt, answers, page, pane }) => {
    // An open ask refuses block.run in its pane, so a new pane forces the next post instead.
    const { id: split }: { id: string } = await call("pane.split", { pane, direction: "right" });
    await expect(page.getByTestId("navigator")).toContainText(split);
    await expect(prompt).toBeVisible();
    expect(await call("ask.list")).toMatchObject([{ id, state: "open" }]);
    expect(await answers()).toEqual([]);
  })
  .and("the user clicks yes", ({ page }) => page.getByRole("button", { name: "yes" }).click())
  .then("the ask disappears and only yes runs once", async ({ prompt, page, answers }) => {
    await expect(prompt).toHaveCount(0);
    await expect(page.getByText("No open asks")).toBeVisible();
    await expect.poll(answers).toEqual([": e2e-yes"]);
  });

intent("an ask answered in another view leaves the panel")
  .given(ask)
  .when("a second view answers no", async ({ call, loc, id }) => {
    const { id: client, token } = await call("view.attach", { secret: readFileSync(loc.secretPath(), "utf8") });
    await call("view.answer", { client, token, id, choice: "no" });
  })
  .then("the open asks list empties", async ({ page, prompt }) => {
    await expect(page.getByText("No open asks")).toBeVisible();
    await expect(prompt).toHaveCount(0);
  });

intent("an agent that has not reported shows unknown")
  .given(dashboard)
  .when.catching("the agent does not report before the deadline", ({ call, pane }) =>
    call("occupant.start", { pane, name: "quiet", command: "sleep 10", timeout: 50 }))
  .then("the navigator marks quiet as unknown", async ({ page, error }) => {
    expect(String(error)).toBe("Error: Timeout");
    const mark = page.getByTestId("agent-state-quiet");
    await expect(mark).toBeVisible();
    await expect(mark).toHaveText("unknown");
    await expect(mark).toHaveAttribute("data-state", "unknown");
    await expect(page.getByRole("button", { name: /quiet/ })).not.toContainText("idle");
  });

intent("a stopped server shows only its status, and comes back")
  .given(dashboard)
  .when("the server stops", ({ stop }) => stop())
  .and("the user sees only the status and clicks Open ptyra", async ({ page, openApp }) => {
    await expect(page.getByText("ptyra is not running")).toBeVisible();
    const sections = ["Open asks", "Workspaces", /^History ·/].map(name => page.getByText(name, { exact: true }));
    for (const section of sections) await expect(section).toHaveCount(0);
    await page.getByRole("button", { name: "Open ptyra" }).click();
    await expect.poll(() => openApp.mock.callCount()).toBe(1);
    return { sections };
  })
  .and("the server restarts", async ({ start }) => { await start(); })
  .then("the same page shows all three sections again", async ({ page, sections, openApp }) => {
    await expect(page.getByText("ptyra is running")).toBeVisible();
    for (const section of sections) await expect(section).toBeVisible();
    expect(openApp.mock.callCount()).toBe(1);
  });

async function checkTheme(page: Page, theme: string) {
  const overflow = await page.getByTestId("orca-panel").evaluate(panel =>
    [panel, ...panel.querySelectorAll("*")]
      .filter(el => el.clientWidth && (el.scrollWidth > el.clientWidth || el.scrollHeight > el.clientHeight))
      .map(el => ({ element: el.className, text: el.textContent, width: el.clientWidth, needed: el.scrollWidth })));
  expect(overflow, `clipped or overflowing elements in ${theme}`).toEqual([]);

  for (const [selector, locator] of [
    [".btn.g", page.getByRole("button", { name: "no", exact: true })],
    [".badge", page.getByRole("complementary").getByText("ask", { exact: true })],
  ] as const) {
    const colors = await page.evaluate(selector => {
      const rules = Array.from(document.styleSheets).flatMap(sheet => Array.from(sheet.cssRules));
      function colorsFor(prefix: string) {
        // The minifier may merge identical rules into one selector list.
        const rule = rules.find(r => r instanceof CSSStyleRule && r.selectorText.split(",").map(s => s.trim()).includes(prefix + selector));
        if (!(rule instanceof CSSStyleRule)) throw new Error(`missing theme rule for ${prefix}${selector}`);
        return { color: rule.style.color, background: rule.style.backgroundColor };
      }
      return { dark: colorsFor(""), light: colorsFor("html.light .orca-panel ") };
    }, selector);
    expect(colors.light.color).not.toBe(colors.dark.color);
    expect(colors.light.background).not.toBe(colors.dark.background);
    const expected = theme === "light" ? colors.light : colors.dark;
    await expect(locator).toHaveCSS("color", expected.color);
    await expect(locator).toHaveCSS("background-color", expected.background);
  }
}

intent("the panel fits Orca's width in light and dark")
  .given(ask)
  .then("the banner, tree, history and status fit in both themes", async ({ page }, t) => {
    for (const theme of ["dark", "light"]) {
      if (theme === "light") {
        await page.evaluate(() => {
          document.documentElement.classList.replace("dark", "light");
          window.dispatchEvent(new CustomEvent("theme", { detail: "light" }));
        });
      }
      await expect(page.locator("html")).toHaveClass(theme);
      const path = artifactPath(t, `${theme}.png`);
      await page.screenshot({ path, fullPage: true });
      t.attach(theme, path, "image/png");
      await checkTheme(page, theme);
    }
  });
