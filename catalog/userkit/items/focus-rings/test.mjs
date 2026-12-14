// Keyboard focus gets the ring; a mouse click does not.
const ring = (page, id) =>
  page.evaluate(
    `(s => [s.outlineStyle, s.outlineWidth, s.outlineColor])(getComputedStyle(document.getElementById('${id}')))`,
  );

export default async function (t) {
  const page = await t.open("/");
  await page.press("Tab");
  t.equal(
    await page.evaluate("document.activeElement.id"),
    "first",
    "(Tab focused the first button)",
  );
  t.equal(
    await ring(page, "first"),
    ["solid", "3px", "rgb(31, 111, 235)"],
    "keyboard focus shows the ring, over the site's outline: none",
  );
  await page.press("Tab");
  t.equal((await ring(page, "link"))[0], "solid", "on links too");
  await page.click(...Object.values(await page.center("#first")));
  t.equal(
    (await ring(page, "first"))[0],
    "none",
    "a mouse click shows no ring",
  );
}
