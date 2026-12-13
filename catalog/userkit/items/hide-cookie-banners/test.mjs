// Banners are hidden, scrolling comes back, and nothing else is touched.
export default async function (t) {
  const page = await t.open("/");
  t.equal(
    await page.evaluate(
      "['onetrust-consent-sdk', 'CybotCookiebotDialog', 'sp_message_container_12345', 'didomi-host'].map(id => getComputedStyle(document.getElementById(id)).display)",
    ),
    ["none", "none", "none", "none"],
    "banners from several providers are hidden",
  );
  t.equal(
    await page.evaluate(
      "getComputedStyle(document.querySelector('.fc-consent-root')).display",
    ),
    "none",
    "class-named banners too",
  );
  t.equal(
    await page.evaluate(
      "[getComputedStyle(document.body).overflow, getComputedStyle(document.documentElement).overflow]",
    ),
    ["auto", "auto"],
    "the page scrolls again",
  );
  t.equal(
    await page.evaluate(
      "getComputedStyle(document.querySelector('.cookie-recipe')).display",
    ),
    "block",
    "content that merely mentions cookies stays",
  );
}
