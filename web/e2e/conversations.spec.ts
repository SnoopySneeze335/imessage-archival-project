// The conversation list and view on the demo archive (invented data only).
// Screenshots go to the test output for review (CI keeps them as artifacts).
import { expect, test, type Page, type TestInfo } from "@playwright/test";
import { existsSync } from "node:fs";
import { demoData, startServer, type Server } from "./server";

test.skip(!existsSync(`${demoData}/.demo-ready`), "run scripts/demo.sh --prepare first");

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

async function signIn(page: Page, url: string) {
  await page.goto(url);
  await page.getByLabel("Password").fill("demo1234");
  await page.getByRole("button", { name: "Sign in" }).click();
  await expect(page.getByTestId("conversation-row").first()).toBeVisible();
}

/** The row whose title is exactly `title`. */
function row(page: Page, title: string) {
  return page
    .getByTestId("conversation-row")
    .filter({ has: page.locator(".row-title", { hasText: new RegExp(`^${title.replace(/[()]/g, "\\$&")}$`) }) });
}

async function shot(page: Page, info: TestInfo, name: string) {
  await page.screenshot({ path: info.outputPath(`${name}-${info.project.name}.png`) });
}

/** The id of the demo's 25,000-message conversation, from the API. */
async function largeConversation(page: Page): Promise<string> {
  const res = await page.request.get(`${server.url}/api/conversations`);
  const list = (await res.json()) as { conversations: { id: string; items: number }[] };
  const big = list.conversations.find((c) => c.items >= 20_000);
  if (!big) throw new Error("the demo has no large conversation; run scripts/demo.sh --prepare");
  return big.id;
}

const rows = (page: Page) => page.getByTestId("conversation-row");
const isPhone = (info: TestInfo) => info.project.name === "iphone";

let server: Server;
test.beforeEach(async () => {
  server = await startServer({ data: demoData, demo: true });
});
test.afterEach(async () => server.stop());

test("list: recent and A–Z, search by name or number", async ({ page }, info) => {
  const others = recordOrigins(page, server.url);
  await signIn(page, server.url);
  const count = await rows(page).count();
  expect(count).toBeGreaterThan(10);
  await shot(page, info, "list");

  // Newest first, as the server sorted them.
  const api = (await (await page.request.get(`${server.url}/api/conversations`)).json()) as {
    conversations: { id: string; last: { sent_at: number } }[];
  };
  const ids = await rows(page).evaluateAll((els) => els.map((e) => e.getAttribute("data-id")));
  expect(ids).toEqual(api.conversations.map((c) => c.id));
  const times = api.conversations.map((c) => c.last.sent_at);
  expect(times).toEqual([...times].sort((a, b) => b - a));

  await page.getByRole("button", { name: "A–Z" }).click();
  const titles = await page.locator(".row-title").allTextContents();
  const named = titles.filter((t) => t !== "Unfiled");
  expect(named).toEqual([...named].sort((a, b) => a.localeCompare(b, "en", { sensitivity: "base", numeric: true })));
  expect(titles[titles.length - 1]).toBe("Unfiled");

  const search = page.getByLabel("Search conversations");
  await search.fill("kinds");
  await expect(rows(page)).toHaveCount(2);
  // Digits match a number however it is written: the last seven digits of
  // the large conversation's (invented) number find it, and only it.
  const largeId = await largeConversation(page);
  await search.fill("5550121");
  await expect(rows(page)).toHaveCount(1);
  await expect(rows(page).first()).toHaveAttribute("data-id", largeId);
  await search.fill("nobody-matches-this");
  await expect(page.getByText("No conversations match.")).toBeVisible();
  await search.fill("");
  await expect(rows(page)).toHaveCount(count);
  expect(others).toEqual([]);
});

test("a conversation: bubbles, runs, separators and events", async ({ page }, info) => {
  const others = recordOrigins(page, server.url);
  await signIn(page, server.url);
  await row(page, "All message kinds (group)").click();
  const view = page.getByTestId("conversation");
  await expect(view.getByRole("heading", { name: "All message kinds (group)" })).toBeVisible();
  await expect(page).toHaveURL(/\/c\/\d+$/);
  // Opens at the newest message.
  await expect(view.getByText("That is every group event.")).toBeInViewport();
  await expect(view.getByTestId("event").first()).toBeVisible();
  await expect(view.locator(".sender").first()).toBeVisible();
  await expect(view.locator(".bubble.tail").first()).toBeVisible();
  await shot(page, info, "group");

  // The 1:1 kinds chat: separators, blue, green and gray bubbles.
  if (isPhone(info)) await page.getByRole("button", { name: "Back to conversations" }).click();
  await row(page, "All message kinds").click();
  await expect(view.getByRole("heading", { name: "All message kinds", exact: true })).toBeVisible();
  await expect(view.getByText("That is every kind.")).toBeInViewport();
  await expect(view.locator(".bubble.me").first()).toBeVisible();
  await expect(view.locator(".bubble.them").first()).toBeVisible();
  await shot(page, info, "kinds");
  // Tapping a bubble shows its exact time.
  await view.getByText("That is every kind.").click();
  await expect(view.locator("time.exact")).toBeVisible();
  expect(others).toEqual([]);
});

test("the 25,000-message conversation scrolls to the top and back", async ({ page }, info) => {
  test.setTimeout(120_000);
  const others = recordOrigins(page, server.url);
  await signIn(page, server.url);
  await rows(page)
    .and(page.locator(`[data-id="${await largeConversation(page)}"]`))
    .click();
  const transcript = page.getByTestId("transcript");
  await expect(transcript).toHaveAttribute("data-total", /^2\d{4}$/);
  // The newest message is #25000.
  await expect(transcript.getByText("(#25000)")).toBeInViewport();
  // Only a window of rows exists in the page.
  expect(await transcript.locator(".row").count()).toBeLessThan(200);
  await shot(page, info, "large-bottom");

  // Scroll up a long way in steps, as a reader would, then jump to the top.
  for (let i = 0; i < 5; i++) {
    await transcript.evaluate((el) => el.scrollBy(0, -4000));
    await page.waitForTimeout(150);
  }
  await expect(page.getByRole("button", { name: "Jump to the newest message" })).toBeVisible();
  await transcript.evaluate((el) => (el.scrollTop = 0));
  await expect(transcript.getByText("(#1)", { exact: false }).first()).toBeVisible({ timeout: 15_000 });
  await expect(transcript.getByText(/\(#1\)$/)).toBeInViewport();
  await shot(page, info, "large-top");

  // The middle loads too.
  await transcript.evaluate((el) => (el.scrollTop = el.scrollHeight / 2));
  await expect(transcript.locator(".bubble").first()).toBeVisible({ timeout: 15_000 });
  await expect(transcript.locator(".placeholder")).toHaveCount(0, { timeout: 15_000 });

  await page.getByRole("button", { name: "Jump to the newest message" }).click();
  await expect(transcript.getByText("(#25000)")).toBeInViewport({ timeout: 15_000 });
  expect(others).toEqual([]);
});

test("theme: light, dark and back to the system", async ({ page }, info) => {
  await signIn(page, server.url);
  const theme = page.getByLabel("Theme");
  const bg = () => page.evaluate(() => getComputedStyle(document.body).backgroundColor);
  await theme.selectOption("dark");
  expect(await bg()).toBe("rgb(0, 0, 0)");
  await row(page, "All message kinds (group)").click();
  await expect(page.getByTestId("bubble").first()).toBeVisible();
  await shot(page, info, "dark");
  // Kept across a reload.
  await page.reload();
  await expect(page.getByTestId("conversation")).toBeVisible();
  expect(await bg()).toBe("rgb(0, 0, 0)");
  if (isPhone(info)) await page.getByRole("button", { name: "Back to conversations" }).click();
  await page.getByLabel("Theme").selectOption("light");
  expect(await bg()).toBe("rgb(255, 255, 255)");
  await page.getByLabel("Theme").selectOption("system");
  expect(await page.evaluate(() => document.documentElement.dataset.theme)).toBeUndefined();
});

test("phone: the list slides into a conversation and Back returns", async ({ page }, info) => {
  test.skip(!isPhone(info), "phone layout only");
  await signIn(page, server.url);
  const list = page.getByTestId("conversation-list");
  await expect(list).toBeInViewport();
  await row(page, "All message kinds (group)").click();
  const view = page.getByTestId("conversation");
  await expect(view).toBeInViewport();
  await expect(list).not.toBeInViewport();
  // The browser's Back closes the conversation.
  await page.goBack();
  await expect(list).toBeInViewport();
  await expect(page).toHaveURL(/\/$/);
  // And the in-app Back button does too.
  await row(page, "All message kinds (group)").click();
  await expect(view).toBeInViewport();
  await page.getByRole("button", { name: "Back to conversations" }).click();
  await expect(list).toBeInViewport();
});
