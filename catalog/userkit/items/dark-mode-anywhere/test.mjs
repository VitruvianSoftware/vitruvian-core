// Toggle, media kept real, remembered per site with the style in place before the page draws.
const filters = (page) =>
  page.evaluate(`({
    html: getComputedStyle(document.documentElement).filter,
    photo: getComputedStyle(document.getElementById("photo")).filter,
    banner: getComputedStyle(document.getElementById("banner")).filter,
  })`);

export default async function (t) {
  let page = await t.open("/");
  t.equal((await filters(page)).html, "none", "off by default");
  await page.press("d", { alt: true, shift: true });
  const on = await filters(page);
  t.ok(
    on.html.startsWith("invert(1) hue-rotate(180deg)"),
    `Alt+Shift+D inverts the page (${on.html})`,
  );
  t.ok(
    on.photo.startsWith("invert(1)") && on.banner.startsWith("invert(1)"),
    "images and background images are turned back",
  );

  await page.close();
  page = await t.open("/");
  t.ok(
    (await filters(page)).html.startsWith("invert(1)"),
    "the choice is remembered for the site",
  );
  // The init script runs before the page; the style must be there by the time <body> is parsed.
  t.ok(
    await page.evaluate(
      "document.querySelector('style[data-userkit-dark-mode]').compareDocumentPosition(document.body) & Node.DOCUMENT_POSITION_FOLLOWING",
    ),
    "the dark style is in place before the page's body (no white flash)",
  );
  await page.press("d", { alt: true, shift: true });
  t.equal((await filters(page)).html, "none", "pressing it again turns it off");
}
