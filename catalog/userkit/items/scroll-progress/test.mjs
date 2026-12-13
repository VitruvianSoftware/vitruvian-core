// Shows progress on long pages only.
export const pages = {
  "/short": { body: "<!doctype html><title>Short</title><p>Short page</p>" },
};
const bar = (page) =>
  page.evaluate(
    "(({ progress }, s) => ({ progress, opacity: s.opacity, events: s.pointerEvents }))(document.querySelector('[data-userkit-progress]').dataset, document.querySelector('[data-userkit-progress]').style)",
  );
const frames = (page) =>
  page.evaluate(
    "new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))",
  );

export default async function (t) {
  const page = await t.open("/");
  t.equal(
    await bar(page),
    { progress: "0.00", opacity: "1", events: "none" },
    "a long page shows the bar at 0, ignoring clicks",
  );
  await page.evaluate(
    "scrollTo(0, (document.scrollingElement.scrollHeight - innerHeight) / 2)",
  );
  await frames(page);
  t.equal((await bar(page)).progress, "0.50", "half way down, it is half full");
  await page.evaluate("scrollTo(0, document.scrollingElement.scrollHeight)");
  await frames(page);
  t.equal((await bar(page)).progress, "1.00", "at the end, it is full");

  const short = await t.open("/short");
  t.equal((await bar(short)).opacity, "0", "a short page shows no bar");
}
