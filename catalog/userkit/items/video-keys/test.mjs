// Speed keys, the remembered speed, frame steps, and keys while typing.
const rate = (page) =>
  page.evaluate("document.querySelector('#v').playbackRate");
const time = (page) =>
  page.evaluate("document.querySelector('#v').currentTime");

export default async function (t) {
  let page = await t.open("/");
  await t.waitFor(() =>
    page.evaluate("document.querySelector('#v').readyState >= 1"),
  );

  await page.press("]");
  await page.press("]");
  t.equal(await rate(page), 1.5, "] twice speeds the biggest video up to 1.5×");
  t.equal(
    await page.evaluate("document.querySelector('#small').playbackRate"),
    1,
    "the smaller video is left alone",
  );
  t.equal(
    await page.evaluate(
      "[...document.querySelectorAll('[popover]')].map(p => p.dataset.text).join()",
    ),
    "Speed 1.5×",
    "a notice shows the new speed",
  );
  for (let i = 0; i < 12; i++) await page.press("[");
  t.equal(await rate(page), 0.25, "[ slows down, but not below 0.25×");
  await page.press("\\");
  t.equal(await rate(page), 1, "\\ resets the speed");
  await page.press("]");

  // Typing in a field must not move the video.
  await page.click(...Object.values(await page.center("#search")));
  await page.press("]");
  t.equal(await rate(page), 1.25, "keys typed into a text field are ignored");
  t.equal(
    await page.evaluate("document.querySelector('#search').value"),
    "]",
    "and still reach the field",
  );
  await page.evaluate("document.activeElement.blur()");

  // Frame steps pause the video and move by one frame.
  await page.evaluate("document.querySelector('#v').currentTime = 1");
  await t.waitFor(() => page.evaluate("!document.querySelector('#v').seeking"));
  await page.press(".");
  const forward = await time(page);
  t.ok(
    Math.abs(forward - (1 + 1 / 30)) < 0.002,
    `. steps forward one frame (at ${forward})`,
  );
  await page.press(",");
  await page.press(",");
  const back = await time(page);
  t.ok(
    Math.abs(back - (1 - 1 / 30)) < 0.002,
    `, steps back one frame (at ${back})`,
  );
  t.ok(
    await page.evaluate("document.querySelector('#v').paused"),
    "stepping leaves the video paused",
  );

  // The speed is remembered for the site and put back when a video plays.
  await page.close();
  page = await t.open("/");
  await page.evaluate("document.querySelector('#v').play().catch(() => {})");
  await t.waitFor(async () => (await rate(page)) === 1.25, { timeout: 3000 });
  t.equal(
    await rate(page),
    1.25,
    "the site's speed comes back when a video plays",
  );
}
