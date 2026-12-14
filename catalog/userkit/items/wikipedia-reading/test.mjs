const css = (page, sel, prop) =>
  page.evaluate(
    `getComputedStyle(document.querySelector(${JSON.stringify(sel)}))[${JSON.stringify(prop)}]`,
  );

export default async function (t) {
  const page = await t.open("/");
  t.equal(
    await css(page, "#lead", "fontSize"),
    "18px",
    "article text is larger",
  );
  t.ok(
    (await css(page, "#lead", "fontFamily")).startsWith("Charter"),
    "and set in a serif",
  );
  t.equal(
    await css(page, "#lead", "lineHeight"),
    "30.6px",
    "with generous line spacing",
  );
  t.equal(
    await css(page, "#lead", "maxWidth"),
    "720px",
    "and a comfortable line length (40em)",
  );
  t.equal(await css(page, "#item", "fontSize"), "18px", "lists match");
  t.equal(
    await css(page, "#infobox", "fontSize"),
    "14px",
    "infoboxes and tables keep their size",
  );
}
