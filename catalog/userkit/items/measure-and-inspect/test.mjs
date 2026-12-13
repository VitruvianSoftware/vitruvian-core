// The overlay measures what is under the pointer; a click copies a selector instead of following links.
const overlay =
  "[...document.querySelectorAll('[popover]')].find(p => p.dataset.size)";

async function hover(page, sel) {
  const { x, y } = await page.center(sel);
  await page.mouse("mouseMoved", x, y);
  await page.evaluate(
    "new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))",
  );
}

export default async function (t) {
  const page = await t.open("/");
  await page.press("m", { alt: true, shift: true });
  await hover(page, "#card");
  t.equal(
    await page.evaluate(`${overlay}?.dataset.size`),
    "218 × 94",
    "it measures the border box (200+14+4 by 80+10+4)",
  );
  const text = await page.evaluate(`${overlay}.dataset.text`);
  t.ok(text.includes("div#card.card"), `it names the element (${text})`);
  t.ok(text.includes("font 14px/20px Arial 600"), "it shows the font");
  t.ok(
    text.includes("color #123456 on #fafafa"),
    `it shows the text colour and the background behind it (${text})`,
  );
  t.ok(
    text.includes("margin 10  padding 5 7 5 7"),
    "it shows margin and padding",
  );

  await hover(page, ".pick");
  await page.click(...Object.values(await page.center(".pick")));
  const sel = await page.evaluate("__gm.clipboard");
  t.equal(
    await page.evaluate(
      `document.querySelectorAll(${JSON.stringify(sel)}).length === 1 && document.querySelector(${JSON.stringify(sel)}).textContent`,
    ),
    "two",
    `a click copies a selector that finds only that element (${sel})`,
  );

  await hover(page, "#link");
  await page.click(...Object.values(await page.center("#link")));
  t.equal(
    await page.evaluate("location.hash"),
    "",
    "while measuring, clicking a link does not follow it",
  );
  t.equal(
    await page.evaluate("__gm.clipboard"),
    "#link",
    "an element with a unique id is copied by its id",
  );

  await page.press("Escape");
  t.equal(await page.evaluate(`!${overlay}`), true, "Esc stops measuring");
  await page.click(...Object.values(await page.center("#link")));
  t.equal(
    await page.evaluate("location.hash"),
    "#clicked",
    "and the page behaves normally again",
  );
}
