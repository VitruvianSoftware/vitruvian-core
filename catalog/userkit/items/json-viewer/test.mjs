// The tree, links, copying a path, raw view, and pages that are not JSON.
const doc = {
  name: "catalog",
  "odd key": true,
  count: 3,
  items: [
    { id: "a", url: "https://example.com/a" },
    { id: "b", url: null },
  ],
  nested: { deeper: { deepest: [1, 2, 3] } },
};

export const pages = {
  "/data.json": { type: "application/json", body: JSON.stringify(doc) },
  "/plain.txt": { type: "text/plain", body: '[{"x": 1}]' },
  "/broken.json": { type: "application/json", body: '{"x": ' },
  "/page.html": {
    type: "text/html",
    body: '<pre>{"looks": "like json"}</pre>',
  },
};

export default async function (t) {
  const page = await t.open("/data.json");
  t.equal(
    await page.evaluate("document.documentElement.dataset.userkitJsonViewer"),
    "on",
    "a JSON response is shown as a tree",
  );
  t.equal(
    await page.evaluate(
      "[...document.querySelectorAll('.jv-key')].map(k => k.dataset.path).slice(0, 6)",
    ),
    [
      "$.name",
      '$["odd key"]',
      "$.count",
      "$.items",
      "$.items[0]",
      "$.items[0].id",
    ],
    "keys carry their paths, quoting keys that need it",
  );
  t.equal(
    await page.evaluate("document.querySelector('a.jv-str')?.href"),
    "https://example.com/a",
    "URL strings are links",
  );
  await page.evaluate(
    "document.querySelector('[data-path=\"$.nested.deeper\"]').click()",
  );
  t.equal(
    await page.evaluate("__gm.clipboard"),
    "$.nested.deeper",
    "clicking a key copies its path",
  );
  t.ok(
    await page.evaluate(
      "document.querySelector('[data-path=\"$.nested.deeper\"]').closest('details').open",
    ),
    "and does not fold the node",
  );

  await page.evaluate(
    "[...document.querySelectorAll('.jv-bar button')].find(b => b.textContent === 'Collapse all').click()",
  );
  t.equal(
    await page.evaluate("document.querySelectorAll('details[open]').length"),
    1,
    "Collapse all leaves only the root open",
  );
  await page.evaluate(
    "[...document.querySelectorAll('.jv-bar button')].find(b => b.textContent === 'Expand all').click()",
  );
  t.equal(
    await page.evaluate(
      "document.querySelectorAll('details:not([open])').length",
    ),
    0,
    "Expand all opens everything",
  );

  await page.evaluate(
    "[...document.querySelectorAll('.jv-bar button')].find(b => b.textContent === 'Raw').click()",
  );
  t.equal(
    await page.evaluate(
      "document.querySelector('.jv-raw').hidden || JSON.parse(document.querySelector('.jv-raw').textContent).count",
    ),
    3,
    "Raw shows the whole document as JSON",
  );

  const plain = await t.open("/plain.txt");
  t.equal(
    await plain.evaluate("document.documentElement.dataset.userkitJsonViewer"),
    "on",
    "JSON served as text/plain is shown too",
  );
  const broken = await t.open("/broken.json");
  t.equal(
    await broken.evaluate("document.body.textContent.trim()"),
    '{"x":',
    "a broken JSON response is left as it is",
  );
  const html = await t.open("/page.html");
  t.equal(
    await html.evaluate(
      "document.documentElement.dataset.userkitJsonViewer ?? 'untouched'",
    ),
    "untouched",
    "HTML pages are left alone",
  );
}
