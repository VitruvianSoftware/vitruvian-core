// The address bar and links lose tracking tags and keep everything else.
const href = (page, id) =>
  page.evaluate(`document.getElementById('${id}').getAttribute('href')`);

async function hover(page, id) {
  const { x, y } = await page.center(`#${id}`);
  await page.mouse("mouseMoved", x, y);
}

export default async function (t) {
  const page = await t.open("/?utm_source=x&id=5&fbclid=abc#top");
  t.equal(
    await page.evaluate("location.search + location.hash"),
    "?id=5#top",
    "the address bar loses tracking tags, keeps the rest",
  );

  t.equal(
    await href(page, "tracked"),
    "https://example.com/p?utm_source=news&q=shoes&gclid=xyz&UTM_Medium=e#reviews",
    "links are untouched until used",
  );
  for (const id of ["tracked", "all", "plain", "si", "yt", "mail"])
    await hover(page, id);
  t.equal(
    await href(page, "tracked"),
    "https://example.com/p?q=shoes#reviews",
    "a hovered link loses its tracking tags, in any letter case",
  );
  t.equal(
    await href(page, "all"),
    "https://example.com/p",
    "with nothing left, the ? goes too",
  );
  t.equal(
    await href(page, "plain"),
    "https://example.com/p?q=1&ref=home",
    "a link without tracking tags is not rewritten",
  );
  t.equal(
    await href(page, "si"),
    "https://example.com/p?si=keep",
    "si is kept on sites where it is not a share tracker",
  );
  t.equal(
    await href(page, "yt"),
    "https://www.youtube.com/watch?v=abc",
    "and removed on YouTube",
  );
  t.equal(
    await href(page, "mail"),
    "mailto:a@example.com?subject=utm_source",
    "non-web links are left alone",
  );

  // A single-page app's navigation: intercepted, so the document stays.
  await page.evaluate(
    "window.marker = 1; navigation.addEventListener('navigate', (e) => e.intercept({ handler: async () => {} }))",
  );
  await page.evaluate(
    "navigation.navigate('/next?utm_campaign=z&page=3').finished",
  );
  t.equal(await page.evaluate("window.marker"), 1, "(the page did not reload)");
  t.equal(
    await page.evaluate("location.pathname + location.search"),
    "/next?page=3",
    "in-page navigations are cleaned too",
  );
}
