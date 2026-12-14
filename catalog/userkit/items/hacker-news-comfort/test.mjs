// Bigger type, a bounded column, and a dark theme when the system is dark.
const css = (page, sel, prop) =>
  page.evaluate(
    `getComputedStyle(document.querySelector(${JSON.stringify(sel)}))[${JSON.stringify(prop)}]`,
  );

export default async function (t) {
  const page = await t.open("/");
  t.equal(
    await css(page, ".commtext", "fontSize"),
    "15px",
    "comments are larger",
  );
  t.equal(
    await css(page, ".commtext", "lineHeight"),
    "24px",
    "with room between lines",
  );
  t.equal(await css(page, ".titleline", "fontSize"), "15px", "so are titles");
  t.ok(
    (await css(page, "#hnmain", "width")) !== "85%" &&
      parseFloat(await css(page, "#hnmain", "width")) <= 1040,
    "the page is a readable column",
  );
  t.equal(
    await css(page, "#hnmain", "backgroundColor"),
    "rgb(246, 246, 239)",
    "the light theme is kept when the system is light",
  );

  await page.send("Emulation.setEmulatedMedia", {
    features: [{ name: "prefers-color-scheme", value: "dark" }],
  });
  t.equal(
    await css(page, "#hnmain", "backgroundColor"),
    "rgb(20, 20, 20)",
    "a dark system gets a dark page",
  );
  t.equal(
    await css(page, ".commtext", "color"),
    "rgb(212, 212, 212)",
    "with light text",
  );
  t.equal(
    await css(page, "td[bgcolor='#ff6600']", "backgroundColor"),
    "rgb(255, 102, 0)",
    "the orange header stays",
  );
}
