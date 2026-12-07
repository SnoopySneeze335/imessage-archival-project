import { expect, test, type Page } from "@playwright/test";
import { existsSync } from "node:fs";
import { demoData, emptyData, setupCode, startServer, type Server } from "./server";

/** The widths the sign-in card is checked at: a desktop window and a phone. */
const WIDTHS = [
  { name: "desktop", width: 1280, height: 800 },
  { name: "phone", width: 390, height: 844 },
];

/**
 * The card's contents form one column: every block (title, notices, each
 * field, the button, the "Forgot it?" line) starts below the one before it
 * and lies wholly inside the card.
 */
async function expectStacked(page: Page, expected: string[]) {
  const card = page.getByTestId("auth-card");
  await expect(card).toBeVisible();
  const boxes = await card.evaluate((el) => {
    const blocks: Element[] = [];
    for (const child of Array.from(el.children)) {
      if (child.tagName === "FORM") blocks.push(...Array.from(child.children));
      else blocks.push(child);
    }
    const r = (e: Element) => {
      const b = e.getBoundingClientRect();
      return { top: b.top, bottom: b.bottom, left: b.left, right: b.right };
    };
    return {
      card: r(el),
      blocks: blocks.map((b) => ({ text: (b.textContent ?? "").trim().slice(0, 30), ...r(b) })),
    };
  });
  const texts = boxes.blocks.map((b) => b.text);
  for (const e of expected) expect(texts.some((t) => t.startsWith(e)), `${e} in ${texts.join(" | ")}`).toBe(true);
  const slack = 1;
  for (const [i, b] of boxes.blocks.entries()) {
    expect(b.left, `${b.text} left`).toBeGreaterThanOrEqual(boxes.card.left - slack);
    expect(b.right, `${b.text} right`).toBeLessThanOrEqual(boxes.card.right + slack);
    expect(b.bottom, `${b.text} bottom`).toBeLessThanOrEqual(boxes.card.bottom + slack);
    expect(b.top, `${b.text} top`).toBeGreaterThanOrEqual(boxes.card.top - slack);
    const prev = boxes.blocks[i - 1];
    if (prev) expect(b.top, `${b.text} below ${prev.text}`).toBeGreaterThanOrEqual(prev.bottom - slack);
  }
}

/** Every request the page makes must go to the app itself. */
function recordOrigins(page: Page, app: string): string[] {
  const others: string[] = [];
  page.on("request", (r) => {
    const u = new URL(r.url());
    if (u.protocol === "data:" || u.protocol === "blob:") return;
    if (u.origin !== app) others.push(u.origin);
  });
  return others;
}

test.describe("first run", () => {
  let server: Server;
  test.beforeEach(async () => {
    server = await startServer({ data: emptyData(), cleanup: true });
  });
  test.afterEach(async () => server.stop());

  test("set the password with the setup code, then sign out and in", async ({ page }) => {
    const others = recordOrigins(page, server.url);
    await page.goto(server.url);
    await expect(page.getByRole("heading", { name: "Set a password" })).toBeVisible();
    // Plain HTTP on a non-localhost name would show the notice; 127.0.0.1 is
    // a secure context, so it must not block anything either way.
    await page.getByLabel("Setup code").fill("WRNG-CODE");
    await page.getByLabel("Password", { exact: true }).fill("a fine password");
    await page.getByLabel("Password again").fill("a fine password");
    await page.getByRole("button", { name: "Set password" }).click();
    await expect(page.getByRole("alert")).toContainText("setup code is not right");

    await page.getByLabel("Setup code").fill(setupCode(server.log()).toLowerCase());
    await page.getByRole("button", { name: "Set password" }).click();
    await expect(page.getByTestId("no-archive")).toBeVisible();
    expect(server.log()).not.toContain("a fine password");

    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByRole("button", { name: "Sign in" })).toBeVisible();
    await page.getByLabel("Password").fill("not the password");
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByRole("alert")).toHaveText("Wrong password.");
    await page.getByLabel("Password").fill("a fine password");
    await page.getByRole("button", { name: "Sign in" }).click();
    await expect(page.getByTestId("no-archive")).toBeVisible();

    // The session survives a reload.
    await page.reload();
    await expect(page.getByTestId("no-archive")).toBeVisible();
    expect(others).toEqual([]);
  });
});

test.describe("sign-in layout", () => {
  test.skip(!existsSync(`${demoData}/.demo-ready`), "run scripts/demo.sh --prepare first");
  let server: Server;
  test.beforeEach(async ({ page }) => {
    server = await startServer({ data: demoData, demo: true });
    // 127.0.0.1 is a secure context; pretend it is not, so the HTTPS notice
    // is drawn and checked too.
    await page.addInitScript(() => Object.defineProperty(window, "isSecureContext", { value: false }));
  });
  test.afterEach(async () => server.stop());

  for (const size of WIDTHS) {
    test(`the sign-in card is one column (${size.name})`, async ({ page }, info) => {
      await page.setViewportSize({ width: size.width, height: size.height });
      await page.goto(server.url);
      await expectStacked(page, ["imessage-ap", "Demo archive", "Password", "Sign in", "Forgot it?", "This page is not using HTTPS"]);
      await page.screenshot({ path: info.outputPath(`sign-in-${size.name}-${info.project.name}.png`) });
    });
  }
});

test.describe("first-run layout", () => {
  let server: Server;
  test.beforeEach(async ({ page }) => {
    server = await startServer({ data: emptyData(), cleanup: true });
    await page.addInitScript(() => Object.defineProperty(window, "isSecureContext", { value: false }));
  });
  test.afterEach(async () => server.stop());

  for (const size of WIDTHS) {
    test(`the setup card is one column (${size.name})`, async ({ page }) => {
      await page.setViewportSize({ width: size.width, height: size.height });
      await page.goto(server.url);
      await expectStacked(page, ["Set a password", "Setup code", "Password", "Password again", "Set password", "This page is not using HTTPS"]);
    });
  }
});

test.describe("demo archive", () => {
  test.skip(!existsSync(`${demoData}/.demo-ready`), "run scripts/demo.sh --prepare first");
  let server: Server;
  test.beforeEach(async () => {
    server = await startServer({ data: demoData, demo: true });
  });
  test.afterEach(async () => server.stop());

  test("sign in to the demo and see its conversations", async ({ page }, info) => {
    const others = recordOrigins(page, server.url);
    await page.goto(server.url);
    await expect(page.getByTestId("demo-notice")).toBeVisible();
    await page.screenshot({ path: info.outputPath(`sign-in-${info.project.name}.png`) });
    await page.getByLabel("Password").fill("demo1234");
    await page.getByRole("button", { name: "Sign in" }).click();
    const list = page.getByTestId("conversation-list");
    await expect(list).toBeVisible();
    await expect(list).toContainText("All message kinds");
    await page.screenshot({ path: info.outputPath(`home-${info.project.name}.png`) });
    await page.getByRole("button", { name: "Sign out" }).click();
    await expect(page.getByRole("button", { name: "Sign in" })).toBeVisible();
    expect(others).toEqual([]);
  });
});
