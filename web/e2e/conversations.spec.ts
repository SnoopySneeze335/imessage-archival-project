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

test("desktop: the list hides so the conversation fills the window, and stays hidden", async ({ page }, info) => {
  test.skip(isPhone(info), "desktop layout only");
  await signIn(page, server.url);
  await row(page, "All message kinds (group)").click();
  const view = page.getByTestId("conversation");
  const list = page.getByTestId("conversation-list");
  await expect(view).toBeVisible();
  const before = (await view.boundingBox())!.width;

  await page.getByTestId("sidebar-hide").click();
  await expect(list).toBeHidden();
  const width = page.viewportSize()!.width;
  await expect.poll(async () => (await view.boundingBox())!.width).toBeGreaterThan(before);
  expect((await view.boundingBox())!.width).toBeGreaterThan(width - 4);
  await shot(page, info, "sidebar-hidden");

  // Kept in this browser across a reload, like the theme.
  await page.reload();
  await expect(view).toBeVisible();
  await expect(list).toBeHidden();

  // With no conversation open, the button is still there to bring it back.
  await page.goto(server.url);
  await expect(page.getByTestId("sidebar-show")).toBeVisible();
  await page.getByTestId("sidebar-show").click();
  await expect(list).toBeVisible();
  await row(page, "All message kinds (group)").click();
  await expect(page.getByTestId("sidebar-show")).toHaveCount(0);
  await page.reload();
  await expect(list).toBeVisible();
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
  // A list hidden on a desktop has no effect here, and there is no button.
  await page.evaluate(() => localStorage.setItem("imessage-ap.sidebar", "hidden"));
  await page.reload();
  await expect(list).toBeInViewport();
  await expect(page.getByTestId("sidebar-hide")).toBeHidden();
  await row(page, "All message kinds (group)").click();
  await expect(view).toBeInViewport();
  // The phone layout draws no list button, whatever is stored.
  await expect(page.getByTestId("sidebar-show")).toBeHidden();
});

/** The transcript line holding a bubble with exactly `text`. */
function lineWith(page: Page, text: string) {
  return page
    .getByTestId("transcript")
    .getByTestId("bubble-line")
    .filter({ has: page.getByTestId("bubble").getByText(text, { exact: true }) });
}

/** Scrolls the transcript up from the newest message until `text` is drawn. */
async function scrollUpTo(page: Page, text: string) {
  const transcript = page.getByTestId("transcript");
  const target = transcript.getByText(text, { exact: true }).first();
  // The virtualized list redraws when a window of items loads, which can
  // detach the element just found: look again until it holds still.
  for (let i = 0; i < 80; i++) {
    if ((await target.count()) > 0) {
      try {
        await target.scrollIntoViewIfNeeded({ timeout: 2000 });
        await page.waitForTimeout(100);
        if ((await target.count()) > 0) return target;
      } catch {
        // Detached mid-scroll; try again.
      }
    } else {
      await transcript.evaluate((el) => el.scrollBy(0, -500));
    }
    await page.waitForTimeout(60);
  }
  await target.scrollIntoViewIfNeeded();
  return target;
}

test("message kinds: parts, reactions, quotes, threads, edits and placeholders", async ({ page }, info) => {
  const others = recordOrigins(page, server.url);
  await signIn(page, server.url);
  await row(page, "All message kinds").click();
  const view = page.getByTestId("conversation");
  await expect(view.getByText("That is every kind.")).toBeInViewport();

  // Placeholders: a blank message, a file with no record, a reply whose
  // original is gone, a recovered message.
  await expect(await scrollUpTo(page, "Blank message")).toBeVisible();
  await expect(await scrollUpTo(page, "Attachment not in the backup")).toBeVisible();
  await scrollUpTo(page, "Replying to a message that is not in the archive");
  await expect(lineWith(page, "Replying to a message that is not in the archive").getByTestId("quote")).toHaveText(
    "Message not available",
  );
  await scrollUpTo(page, "This one was deleted, then recovered");
  await expect(lineWith(page, "This one was deleted, then recovered").getByTestId("recovered")).toBeVisible();
  await shot(page, info, "kinds-placeholders");

  // "3 replies" opens the thread; Show in conversation highlights the reply.
  await scrollUpTo(page, "Who is bringing the stove?");
  await lineWith(page, "Who is bringing the stove?").getByTestId("thread-link").click();
  const thread = page.getByTestId("thread");
  await expect(thread.getByRole("heading", { name: "3 replies" })).toBeVisible();
  await expect(thread.getByText("I can bring mine")).toBeVisible();
  await shot(page, info, "kinds-thread");
  await thread
    .getByRole("button", { name: /Show in conversation/ })
    .last()
    .click();
  await expect(thread).toBeHidden();
  await expect(view.locator(".row.focused").getByText("Perfect", { exact: true })).toBeInViewport();

  // A message in three parts, with a heart on the photo (part 1), and a
  // reply below quoting the photo.
  await scrollUpTo(page, "Trailhead map");
  const line = lineWith(page, "Trailhead map");
  await expect(line.getByTestId("bubble")).toHaveCount(3);
  const photo = line.locator(".part").nth(1);
  await photo.getByTestId("reactions").click();
  await expect(page.getByTestId("reaction-list")).toContainText("You");
  await page.keyboard.press("Escape");
  await expect(page.getByTestId("reaction-list")).toBeHidden();
  const reply = lineWith(page, "Saved the map, thanks");
  await expect(reply.getByTestId("quote")).toContainText("Photo");
  await shot(page, info, "kinds-parts");

  // A part unsent; an edit whose original is one tap away.
  await expect(await scrollUpTo(page, "You unsent part of this message")).toBeVisible();
  await scrollUpTo(page, "Bring two headlamps");
  const edited = lineWith(page, "Bring two headlamps");
  await edited.getByRole("button", { name: "Edited" }).click();
  await expect(edited.getByTestId("edit-history")).toContainText("Bring a headlamp");

  expect(others).toEqual([]);
});

/** Asserts that `list` is the topmost element across its own box, and that
 * some other message overlaps that box, so the check means something. */
async function expectTopmost(list: ReturnType<Page["getByTestId"]>) {
  const result = await list.evaluate((el) => {
    const r = el.getBoundingClientRect();
    const inset = 4;
    const points: [number, number][] = [
      [r.left + inset, r.top + inset],
      [r.right - inset, r.top + inset],
      [r.left + inset, r.bottom - inset],
      [r.right - inset, r.bottom - inset],
      [(r.left + r.right) / 2, (r.top + r.bottom) / 2],
    ];
    const covered = points.filter(([x, y]) => {
      const hit = document.elementFromPoint(x, y);
      return !hit || !el.contains(hit);
    });
    const overlaps = Array.from(document.querySelectorAll('[data-testid="bubble-line"]')).some((line) => {
      const b = line.getBoundingClientRect();
      return b.left < r.right && b.right > r.left && b.top < r.bottom && b.bottom > r.top;
    });
    return { covered: covered.length, overlaps };
  });
  expect(result.overlaps, "the reaction list should sit over other messages").toBe(true);
  expect(result.covered, "points of the reaction list drawn under something else").toBe(0);
}

test("reactions: badge colour follows who reacted; the list is drawn above everything", async ({ page }, info) => {
  const others = recordOrigins(page, server.url);
  await signIn(page, server.url);
  await row(page, "All message kinds (group)").click();
  await expect(page.getByTestId("conversation")).toBeVisible();

  // Blue only when one of the reactions is mine, whoever sent the message.
  const badge = async (text: string) => {
    await scrollUpTo(page, text);
    return lineWith(page, text).getByTestId("reactions");
  };
  await expect(await badge("A reaction with no sender")).toHaveAttribute("data-mine", "false");
  await expect(await badge("Only Rowan reacted to mine")).toHaveAttribute("data-mine", "false");
  await expect(await badge("Only I reacted to this one")).toHaveAttribute("data-mine", "true");
  const gray = await badge("Only Avery reacted to this one");
  await expect(gray).toHaveAttribute("data-mine", "false");
  const blue = lineWith(page, "Only I reacted to this one").getByTestId("reactions");
  const bg = (l: typeof gray) => l.evaluate((el) => getComputedStyle(el).backgroundColor);
  expect(await bg(gray)).not.toEqual(await bg(blue));

  // Three reactions on someone else's message: a blue badge, since one is mine.
  const several = await badge("React if you're coming Saturday");
  await expect(several).toHaveAttribute("data-mine", "true");

  // The list of who reacted sits above every neighbouring message, inside
  // the virtualized transcript, on desktop and phone alike.
  await several.click();
  const list = page.getByTestId("reaction-list");
  await expect(list).toBeVisible();
  await expect(list.locator("li")).toHaveCount(3);
  await expect(list).toContainText("You");
  await expectTopmost(list);
  await shot(page, info, "reaction-list");

  // Tapping inside keeps it open. Scrolling a little moves it with its
  // badge, still on top; scrolling the badge away or tapping elsewhere
  // closes it.
  await list.locator("li").first().click();
  await expect(list).toBeVisible();
  const before = (await list.boundingBox())?.y ?? 0;
  await page.getByTestId("transcript").evaluate((el) => el.scrollBy(0, -40));
  await expect.poll(async () => (await list.boundingBox())?.y ?? 0).toBeGreaterThan(before + 20);
  await expectTopmost(list);
  await page.getByTestId("transcript").evaluate((el) => el.scrollTo(0, el.scrollHeight));
  await expect(list).toBeHidden();
  await (await badge("React if you're coming Saturday")).click();
  await expect(list).toBeVisible();
  // (The title opens the details now, so tap the transcript's edge.)
  await page.getByTestId("transcript").click({ position: { x: 4, y: 4 } });
  await expect(list).toBeHidden();

  // The reaction with no sender is listed as from Someone.
  await (await badge("A reaction with no sender")).click();
  await expect(list).toContainText("Someone");

  expect(others).toEqual([]);
});

test("link previews, app balloons and effects, from stored data only", async ({ page }, info) => {
  const others = recordOrigins(page, server.url);
  await signIn(page, server.url);
  await row(page, "All message kinds").click();
  await expect(page.getByTestId("conversation")).toBeVisible();
  const card = (text: string) => page.getByTestId("card").filter({ hasText: text }).first();

  // Effects, newest first. A bubble effect replays on the bubble; a screen
  // effect plays over the page once, then is gone.
  await scrollUpTo(page, "quiet, the deer are out");
  await expect(lineWith(page, "quiet, the deer are out").getByTestId("bubble")).toHaveClass(/fx-b-gentle/);
  await scrollUpTo(page, "We made it to the top");
  const slam = lineWith(page, "We made it to the top");
  await expect(slam.getByTestId("effect-note")).toContainText("Sent with Slam");
  await slam.getByRole("button", { name: "Replay" }).click();
  await expect(slam.getByTestId("bubble")).toHaveClass(/fx-play-slam/);
  await scrollUpTo(page, "Happy birthday!");
  await lineWith(page, "Happy birthday!").getByRole("button", { name: "Replay" }).click();
  await expect(page.getByTestId("screen-effect")).toBeVisible();
  await shot(page, info, "effect-confetti");
  await expect(page.getByTestId("screen-effect")).toBeHidden({ timeout: 6000 });

  // Spotlight lights the message it was sent with, not the middle of the page.
  await scrollUpTo(page, "This one has spotlight");
  const lit = lineWith(page, "This one has spotlight");
  await lit.getByRole("button", { name: "Replay" }).click();
  const fx = page.getByTestId("screen-effect");
  await expect(fx).toHaveClass(/fx-spotlight/);
  const centre = await fx.evaluate((el) => {
    const st = (el as HTMLElement).style;
    return { x: parseFloat(st.getPropertyValue("--fx-x")), y: parseFloat(st.getPropertyValue("--fx-y")) };
  });
  const box = await lit.getByTestId("bubble").boundingBox();
  if (!box) throw new Error("no bubble box");
  expect(Math.abs(centre.x - (box.x + box.width / 2))).toBeLessThan(3);
  expect(Math.abs(centre.y - (box.y + box.height / 2))).toBeLessThan(3);
  await shot(page, info, "effect-spotlight");
  // Scrolling while it plays moves the light with the message.
  await page.getByTestId("transcript").evaluate((el) => el.scrollBy(0, -60));
  await expect
    .poll(async () => {
      const y = await fx.evaluate((el) => parseFloat((el as HTMLElement).style.getPropertyValue("--fx-y")));
      const b = await lit.getByTestId("bubble").boundingBox();
      return b ? Math.abs(y - (b.y + b.height / 2)) : 999;
    })
    .toBeLessThan(3);
  await expect(fx).toBeHidden({ timeout: 6000 });

  // Invisible ink stays hidden until tapped.
  await scrollUpTo(page, "Surprise: the cabin is booked");
  const ink = lineWith(page, "Surprise: the cabin is booked").getByTestId("bubble");
  await expect(ink).toHaveAttribute("data-ink", "true");
  await ink.click();
  await expect(ink).not.toHaveAttribute("data-ink", "true");

  // App balloons, from the bottom up.
  await scrollUpTo(page, "Digital Touch message (the drawing isn't shown yet)");
  await scrollUpTo(page, "Handwritten message (the drawing isn't shown yet)");
  await scrollUpTo(page, "Next weekend");
  const poll = page.getByTestId("poll");
  await expect(poll.locator("li")).toHaveCount(3);
  await expect(poll.locator("li").first()).toContainText("Saturday");
  await expect(poll.locator("li").first().locator(".poll-votes")).toHaveText("2");
  // Who voted for what: Rowan's address and you; nobody on the others.
  const voters = poll.locator("li").first().getByTestId("poll-voters");
  await expect(voters).toContainText("You");
  await expect(voters).toContainText(", ");
  await expect(poll.locator("li").nth(1).getByTestId("poll-voters")).toHaveCount(0);
  await scrollUpTo(page, "Check In");
  await expect(page.locator('[data-testid="card"][data-kind="check_in"]')).toContainText("Expected around");
  await scrollUpTo(page, "$12 sent");
  await expect(card("$12 sent")).toHaveAttribute("data-kind", "apple_pay");
  await scrollUpTo(page, "Your move");
  await expect(card("Your move")).toContainText("Fixture Chess");
  await expect(card("Your move")).toContainText("Move 12");
  await shot(page, info, "cards-apps");

  // Link previews: what was stored, or the URL alone. A link opens in a new
  // tab only when tapped, and nothing is fetched for it.
  await scrollUpTo(page, "Preview couldn't be read");
  await scrollUpTo(page, "Preview not saved");
  await expect(card("Preview not saved")).toContainText("maps.example.net/trailhead");
  await scrollUpTo(page, "Ridge Loop Trailhead");
  await expect(card("Ridge Loop Trailhead")).toHaveAttribute("data-kind", "place");
  await scrollUpTo(page, "Switchback Song");
  const music = card("Switchback Song");
  await expect(music).toHaveAttribute("data-kind", "music");
  await expect(music).toContainText("The Example Trio");
  await scrollUpTo(page, "Ridge Loop conditions");
  const link = card("Ridge Loop conditions");
  await expect(link).toHaveAttribute("href", "https://trails.example.org/ridge-loop");
  await expect(link).toHaveAttribute("target", "_blank");
  await expect(link).toHaveAttribute("rel", "noopener noreferrer");
  await expect(link).toContainText("Example Trails");
  await shot(page, info, "cards-links");

  expect(others).toEqual([]);
});

test("reduced motion: no Replay, and GIFs hold still", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await signIn(page, server.url);
  await row(page, "All message kinds").click();
  await scrollUpTo(page, "We made it to the top");
  const slam = lineWith(page, "We made it to the top");
  await expect(slam.getByTestId("effect-note")).toContainText("Sent with Slam");
  await expect(slam.getByRole("button", { name: "Replay" })).toBeHidden();
  await scrollUpTo(page, "▶ attachment:animated: an animated GIF, moving inline from its animated copy (still with reduce motion)");
  const gif = page.getByRole("button", { name: "Open trail-dance.gif" }).locator("img");
  await expect(gif).toHaveJSProperty("complete", true);
  expect(await gif.evaluate((i: HTMLImageElement) => i.currentSrc)).toMatch(/\/thumb$/);
});

test("animated GIFs move inline from their animated copy; still GIFs keep the thumbnail", async ({ page }, info) => {
  const others = recordOrigins(page, server.url);
  const files: string[] = [];
  page.on("request", (r) => {
    const m = /\/api\/files\/[0-9a-f]{64}\/(\w+)/.exec(r.url());
    if (m?.[1]) files.push(m[1]);
  });
  await signIn(page, server.url);
  await row(page, "All message kinds").click();
  await scrollUpTo(page, "▶ attachment:animated: an animated GIF, moving inline from its animated copy (still with reduce motion)");
  const gif = page.getByRole("button", { name: "Open trail-dance.gif" }).locator("img");
  await expect(gif).toHaveJSProperty("complete", true);
  expect(await gif.evaluate((i: HTMLImageElement) => i.currentSrc)).toMatch(/\/anim$/);
  expect(await gif.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);
  const still = page.getByRole("button", { name: "Open still.gif" }).locator("img");
  await expect(still).toHaveAttribute("src", /\/thumb$/);
  await shot(page, info, "media-gifs");
  // Drawing them read no original.
  expect(files).toContain("anim");
  expect(files).not.toContain("original");
  expect(others).toEqual([]);
});

test("attachments: thumbnails inline, originals only when opened", async ({ page }, info) => {
  const others = recordOrigins(page, server.url);
  // Every file request, by variant.
  const files: string[] = [];
  page.on("request", (r) => {
    const m = /\/api\/files\/[0-9a-f]{64}\/(\w+)/.exec(r.url());
    if (m?.[1]) files.push(m[1]);
  });
  await signIn(page, server.url);
  await row(page, "All message kinds").click();
  await expect(page.getByTestId("conversation")).toBeVisible();

  // A document downloads under its name; nothing is fetched to draw it.
  await scrollUpTo(page, "▶ media:other: a PDF, offered for download");
  const pdf = page.getByTestId("file-download").filter({ hasText: "Itinerary.pdf" });
  await expect(pdf).toHaveAttribute("href", /\/original\?download$/);
  await expect(pdf).toContainText("PDF");

  // A missing file: a placeholder with its name and type.
  await scrollUpTo(page, "▶ file:missing: a photo the backup did not hold: placeholder");
  const missing = page.getByTestId("file-placeholder").filter({ hasText: "IMG_2401.HEIC" });
  await expect(missing).toContainText("Photo · HEIC · Not in the backup");

  // Players have no source until Play (Safari ignores preload="none").
  await scrollUpTo(page, "▶ audio_message: a voice message");
  const voice = page.getByTestId("media-audio").first();
  await expect(voice).not.toHaveAttribute("src", /./);
  expect(files).not.toContain("audio");
  expect(files).not.toContain("original");

  // A video shows its thumbnail; the video loads only after Play.
  await scrollUpTo(page, "▶ media:video: a video");
  const video = page.getByTestId("media-video");
  await expect(video).toHaveAttribute("poster", /\/thumb$/);
  await expect(video).not.toHaveAttribute("src", /./);
  await expect.poll(() => files.includes("thumb")).toBe(true);
  expect(files).not.toContain("video");
  await page.getByRole("button", { name: "Play IMG_2301.MP4" }).click();
  await expect(video).toHaveAttribute("src", /\/video$/);
  await expect.poll(() => video.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThan(0);
  expect(files).toContain("video");
  await shot(page, info, "media-video");

  // Playing a voice message loads its conversion, not the CAF.
  await scrollUpTo(page, "▶ audio_message: a voice message");
  await page.getByRole("button", { name: "Play Voice message" }).first().click();
  await expect(page.getByTestId("media-audio").first()).toHaveAttribute("src", /\/audio$/);
  await expect.poll(() => files.includes("audio")).toBe(true);
  expect(files).not.toContain("original");

  // A HEIC photo opens its preview, never the HEIC itself.
  await scrollUpTo(page, "▶ media:image: a HEIC photo, shown through its preview");
  const heic = page.getByRole("button", { name: "Open IMG_2201.HEIC" });
  await expect(heic.locator("img")).toHaveAttribute("src", /\/thumb$/);
  await heic.click();
  const viewer = page.getByTestId("viewer");
  await expect(viewer.locator("img")).toHaveAttribute("src", /\/preview$/);
  await expect(viewer.locator("img")).toHaveJSProperty("complete", true);
  await expect(viewer.getByTestId("viewer-download")).toHaveAttribute("href", /\/original\?download$/);
  await shot(page, info, "media-viewer");
  await page.keyboard.press("Escape");
  await expect(viewer).toBeHidden();

  // A PNG is drawn from its thumbnail at its size; nothing so far has read
  // an original.
  await scrollUpTo(page, "▶ media:web_image: a PNG, shown as it is");
  const png = page.getByRole("button", { name: "Open IMG_2001.PNG" }).locator("img");
  await expect(png).toHaveAttribute("src", /\/thumb$/);
  await expect(png).toHaveJSProperty("complete", true);
  expect(await png.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBeGreaterThan(0);
  await shot(page, info, "media-images");
  expect(files).toContain("thumb");
  expect(files).not.toContain("original");
  // Opening it reads the original: browsers show a PNG as it is.
  await page.getByRole("button", { name: "Open IMG_2001.PNG" }).click();
  await expect(page.getByTestId("viewer").locator("img")).toHaveAttribute("src", /\/original$/);
  await expect.poll(() => files.includes("original")).toBe(true);
  await page.keyboard.press("Escape");

  expect(others).toEqual([]);
});

test("stickers and link previews draw their images from the archive", async ({ page }, info) => {
  const others = recordOrigins(page, server.url);
  await signIn(page, server.url);
  await row(page, "All message kinds").click();
  await expect(page.getByTestId("conversation")).toBeVisible();

  await scrollUpTo(page, "Put a sticker on this");
  const badge = lineWith(page, "Put a sticker on this").getByTestId("reactions");
  await expect(badge.locator("img.sticker-glyph")).toHaveAttribute("src", /\/thumb$/);
  await badge.click();
  await expect(page.getByTestId("reaction-list").locator("img.sticker-glyph")).toBeVisible();
  await page.keyboard.press("Escape");

  await scrollUpTo(page, "Ridge Loop in autumn");
  const typed = page.getByTestId("card").filter({ hasText: "Ridge Loop in autumn" });
  await expect(typed.getByTestId("card-image")).toHaveAttribute("src", /\/thumb$/);
  // An image iOS stored without a type was typed by its bytes at import
  // (decision 0016) and is drawn like any other.
  await scrollUpTo(page, "Ridge Loop in winter");
  const untyped = page.getByTestId("card").filter({ hasText: "Ridge Loop in winter" });
  await expect(untyped.getByTestId("card-image")).toHaveAttribute("src", /\/thumb$/);
  await shot(page, info, "media-cards");
  expect(others).toEqual([]);
});

test("viewer and gallery: move through a conversation's media, zoom, close outside, show in conversation", async ({
  page,
}, info) => {
  const others = recordOrigins(page, server.url);
  const files: string[] = [];
  page.on("request", (r) => {
    const m = /\/api\/files\/[0-9a-f]{64}\/(\w+)/.exec(r.url());
    if (m?.[1]) files.push(m[1]);
  });
  await signIn(page, server.url);
  const id = await largeConversation(page);
  const res = await page.request.get(`${server.url}/api/conversations/${id}/media`);
  const { total, media } = (await res.json()) as {
    total: number;
    media: { index: number; guid: string; media: string }[];
  };
  expect(total).toBeGreaterThan(50);
  await page.locator(`[data-testid="conversation-row"][data-id="${id}"]`).click();
  const view = page.getByTestId("conversation");
  await expect(view).toBeVisible();

  // The title opens the details: who is in it, and the photos by month,
  // newest first, drawn from thumbnails only.
  await page.getByTestId("conversation-info-open").click();
  const panel = page.getByTestId("info-panel");
  await expect(panel.getByTestId("info-people").locator("li")).toHaveCount(1);
  await expect(panel.getByTestId("gallery-month").first()).toBeVisible();
  expect(await panel.getByTestId("gallery-month").count()).toBeGreaterThan(1);
  await expect(panel).toContainText(`Photos and videos · ${total}`);
  await expect(panel.getByTestId("gallery-tile").first().locator("img")).toHaveJSProperty("complete", true);
  await shot(page, info, "gallery");
  expect(files.length).toBeGreaterThan(0);
  expect(files.every((f) => f === "thumb")).toBe(true);

  // The first tile is the newest; the viewer moves back through them all.
  await panel.getByTestId("gallery-tile").first().click();
  const viewer = page.getByTestId("viewer");
  const meta = viewer.getByTestId("viewer-meta");
  await expect(meta).toContainText(`${total} of ${total}`);
  if (!isPhone(info)) {
    await page.keyboard.press("ArrowLeft");
    await expect(meta).toContainText(`${total - 1} of ${total}`);
    await viewer.getByTestId("viewer-prev").click();
    await expect(meta).toContainText(`${total - 2} of ${total}`);
    await viewer.getByTestId("viewer-next").click();
    await expect(meta).toContainText(`${total - 1} of ${total}`);
  }
  // Find a photo to zoom (videos are not zoomed).
  for (let i = 0; i < 10 && (await viewer.getByTestId("viewer-image").count()) === 0; i++) {
    await page.keyboard.press("ArrowLeft");
  }
  const img = viewer.getByTestId("viewer-image");
  await expect(img).toHaveJSProperty("complete", true);
  // The photo is fitted to the screen; its box is the photo itself.
  const stage = viewer.getByTestId("viewer-stage");
  const sb = await stage.boundingBox();
  const ib = await img.boundingBox();
  if (!sb || !ib) throw new Error("no viewer boxes");
  expect(Math.abs(ib.width - sb.width) < 2 || Math.abs(ib.height - sb.height) < 2).toBe(true);
  await shot(page, info, "viewer");

  // A double-click (double-tap) zooms in and back out.
  const scale = () =>
    img.evaluate((el) => {
      const m = /scale\(([\d.]+)\)/.exec((el as HTMLElement).style.transform);
      return m ? parseFloat(m[1] ?? "1") : 1;
    });
  const cx = ib.x + ib.width / 2;
  const cy = ib.y + ib.height / 2;
  if (isPhone(info)) {
    await page.touchscreen.tap(cx, cy);
    await page.touchscreen.tap(cx, cy);
  } else {
    await page.mouse.dblclick(cx, cy);
  }
  await expect.poll(scale).toBeGreaterThan(1.5);
  await expect(stage).toHaveClass(/zoomed/);
  if (isPhone(info)) {
    await page.waitForTimeout(400);
    await page.touchscreen.tap(cx, cy);
    await page.touchscreen.tap(cx, cy);
  } else {
    await page.mouse.dblclick(cx, cy);
  }
  await expect.poll(scale).toBe(1);
  if (!isPhone(info)) {
    // The wheel zooms too; a drag with no zoom moves to the next photo.
    await page.mouse.move(cx, cy);
    await page.mouse.wheel(0, -400);
    await expect.poll(scale).toBeGreaterThan(1);
    await page.mouse.dblclick(cx, cy);
    await expect.poll(scale).toBe(1);
    const before = await meta.textContent();
    await page.mouse.move(cx, cy);
    await page.mouse.down();
    await page.mouse.move(cx - 60, cy, { steps: 4 });
    await page.mouse.move(cx - 140, cy, { steps: 4 });
    await page.mouse.up();
    await expect(meta).not.toHaveText(before ?? "");
  }

  // A click or tap anywhere but the photo closes the viewer.
  const box = await stage.boundingBox();
  if (!box) throw new Error("no stage box");
  const ib2 = await viewer.locator(".viewer-media").first().boundingBox();
  if (!ib2) throw new Error("no media box");
  // A point on the stage beside or below the photo.
  const outside =
    ib2.x - box.x > 20
      ? { x: box.x + 8, y: box.y + box.height / 2 + 40 }
      : { x: box.x + box.width / 2, y: box.y + box.height - 8 };
  if (isPhone(info)) await page.touchscreen.tap(outside.x, outside.y);
  else await page.mouse.click(outside.x, outside.y);
  await expect(viewer).toBeHidden();

  // "Show in conversation" scrolls to the message and highlights it.
  await panel.getByTestId("gallery-tile").first().click();
  await expect(meta).toContainText(`${total} of ${total}`);
  await viewer.getByTestId("viewer-show").click();
  await expect(viewer).toBeHidden();
  await expect(panel).toBeHidden();
  const newest = media[media.length - 1];
  if (!newest) throw new Error("no media");
  const focused = page.locator(`.row.focused[data-index="${newest.index}"]`);
  await expect(focused).toBeInViewport();

  // A photo opened from its bubble moves through the same list.
  await focused
    .getByRole("button", { name: /^Open / })
    .first()
    .click();
  await expect(meta).toContainText(` of ${total}`);
  await page.keyboard.press("Escape");
  await expect(viewer).toBeHidden();
  expect(others).toEqual([]);
});
