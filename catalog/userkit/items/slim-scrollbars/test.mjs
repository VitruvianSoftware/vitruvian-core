export default async function (t) {
  const page = await t.open("/");
  t.equal(
    await page.evaluate(
      "(s => [s.scrollbarWidth, s.scrollbarColor])(getComputedStyle(document.getElementById('box')))",
    ),
    ["thin", "rgb(139, 148, 158) rgba(0, 0, 0, 0)"],
    "scrolling boxes get thin scrollbars in the chosen colour",
  );
  t.equal(
    await page.evaluate(
      "getComputedStyle(document.documentElement).scrollbarWidth",
    ),
    "thin",
    "so does the page",
  );
}
