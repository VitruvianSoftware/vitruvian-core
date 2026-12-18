// Toggle per page, configurable interval (default 10s), reloads automatically,
// pauses while typing, and leaves other pages on the same site alone.
export const pages = {
  "/other": {
    body: "<!doctype html><meta charset='utf-8'><title>Other</title><body><p>Other page</p></body>",
  },
};

const pill =
  "document.querySelector('[data-userkit-auto-refresh]')?.shadowRoot?.querySelector('.pill')";
const panel =
  "document.querySelector('[data-userkit-auto-refresh]')?.shadowRoot?.querySelector('.panel')";

export default async function (t) {
  const page = await t.open("/");
  t.equal(await page.evaluate(`!!${pill}`), false, "off by default");

  // Alt+Shift+R turns it on at the default 10s interval.
  await page.press("r", { alt: true, shift: true });
  const initial = await page.evaluate(
    `({ shown: !!${pill}, sec: ${pill}?.dataset.seconds, state: ${pill}?.dataset.state })`,
  );
  t.equal(initial.shown, true, "Alt+Shift+R shows the countdown pill");
  t.equal(initial.sec, "10", "default interval is 10 seconds");
  t.equal(initial.state, "running", "countdown is running");

  // Other pages on the same origin are not affected (specific page only).
  const other = await t.open("/other");
  t.equal(
    await other.evaluate(`!!${pill}`),
    false,
    "other pages on the same site stay off",
  );
  await other.close();

  // Clicking the pill opens the settings dialog; setting 1s reloads the page.
  await page.evaluate(`${pill}.click()`);
  t.equal(
    await page.evaluate(`!${panel}.hidden`),
    true,
    "clicking the pill opens the interval controls",
  );
  await page.evaluate(`(() => {
    const r = document.querySelector('[data-userkit-auto-refresh]').shadowRoot;
    r.querySelector('.sec').value = '1';
    r.querySelector('.custom').requestSubmit();
  })()`);
  t.equal(
    await page.evaluate(`${pill}?.dataset.seconds`),
    "1",
    "custom interval is saved and applied",
  );

  // Wait for an automatic reload (loads increments from 1 -> 2+).
  const reloaded = await t.waitFor(
    () => page.evaluate("Number(document.getElementById('loads')?.textContent) >= 2"),
    { timeout: 6000 },
  );
  t.ok(reloaded, "page reloads automatically at the configured interval");

  // After reload, the timer resumes automatically at the configured 1s interval.
  const afterReload = await t.waitFor(
    () => page.evaluate(`${pill}?.dataset.seconds`),
    { timeout: 4000 },
  );
  t.equal(afterReload, "1", "interval persists across reloads");

  // Focusing a textarea pauses the countdown so typing is never interrupted.
  await page.evaluate("document.getElementById('note').focus()");
  t.equal(
    await page.evaluate(`${pill}?.dataset.state`),
    "typing",
    "pauses while typing in a form field",
  );
  const loadsWhileTyping = await page.evaluate(
    "Number(document.getElementById('loads').textContent)",
  );
  await t.sleep(1500);
  t.equal(
    await page.evaluate("Number(document.getElementById('loads').textContent)"),
    loadsWhileTyping,
    "does not reload while typing",
  );

  // Stopping removes the pill and clears the timer so no more reloads happen.
  await page.evaluate("document.getElementById('note').blur()");
  await page.press("r", { alt: true, shift: true });
  t.equal(await page.evaluate(`!!${pill}`), false, "Alt+Shift+R turns it off");
  await t.sleep(1500);
  t.equal(
    await page.evaluate("Number(document.getElementById('loads').textContent)"),
    loadsWhileTyping,
    "no reloads after stopping",
  );
}
