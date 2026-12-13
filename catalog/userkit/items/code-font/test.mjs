export default async function (t) {
  const page = await t.open("/");
  const style = (sel) =>
    page.evaluate(
      `(s => [s.fontFamily.split(',')[0], s.fontVariantLigatures, s.tabSize])(getComputedStyle(document.querySelector('${sel}')))`,
    );
  t.equal(
    await style("#inline"),
    ['"JetBrains Mono"', "normal", "4"],
    "inline code uses the chosen font and tab width",
  );
  t.equal(
    await style("#block"),
    ['"JetBrains Mono"', "normal", "4"],
    "so do code blocks",
  );
  t.equal(
    (await style(".tok"))[0],
    '"JetBrains Mono"',
    "including highlighted tokens inside them",
  );
  t.equal(
    await page.evaluate(
      "getComputedStyle(document.body).fontFamily.includes('JetBrains')",
    ),
    false,
    "ordinary text keeps the site's font",
  );
}
