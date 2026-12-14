// Outlines appear, differ by depth, and go away again.
const outlines = (page) =>
  page.evaluate(
    "['a', 'b', 'c', 'd'].map(id => getComputedStyle(document.getElementById(id)).outlineColor)",
  );

export default async function (t) {
  const page = await t.open("/");
  const before = await outlines(page);
  await page.press("o", { alt: true, shift: true });
  const on = await outlines(page);
  t.ok(
    on.every((c, i) => c !== before[i]),
    `Alt+Shift+O outlines every element (${on.join(", ")})`,
  );
  t.equal(new Set(on).size, 4, "each nesting level has its own colour");
  t.equal(
    await page.evaluate(
      "getComputedStyle(document.getElementById('d')).outlineStyle",
    ),
    "solid",
    "as a solid line",
  );
  await page.press("o", { alt: true, shift: true });
  t.equal(
    await page.evaluate(
      "getComputedStyle(document.getElementById('d')).outlineStyle",
    ),
    "none",
    "pressing again removes them",
  );
}
