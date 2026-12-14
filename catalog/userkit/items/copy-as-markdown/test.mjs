// A rich selection, a selection inside a code block, and no selection.
const EXPECTED = (origin) => `## What's new

Version **2.0** adds *offline mode* and a [new CLI](${origin}/docs/cli).  
Upgrade soon.

- Faster sync
- Fixes:
  1. Login loop
  2. Crash on \`--help\`

> It just works.

\`\`\`sh
npm i -g tool
tool --version
\`\`\`

| Plan | Price |
| --- | --- |
| Free | $0 |`;

const select = (page, js) =>
  page.evaluate(
    `(() => { const r = document.createRange(); ${js}; getSelection().removeAllRanges(); getSelection().addRange(r); })()`,
  );

export default async function (t) {
  const page = await t.open("/");
  const origin = t.url("");

  await select(page, "r.selectNodeContents(document.getElementById('post'))");
  await page.press("c", { alt: true, shift: true });
  t.equal(
    await page.evaluate("__gm.clipboard"),
    EXPECTED(origin),
    "a selection becomes Markdown with headings, links, lists, quotes, code and tables",
  );

  await select(
    page,
    "const t = document.getElementById('snippet').firstChild; r.setStart(t, 6); r.setEnd(t, 21)",
  );
  await page.press("c", { alt: true, shift: true });
  t.equal(
    await page.evaluate("__gm.clipboard"),
    "```\nanswer = 42;\nco\n```",
    "part of a code block keeps its fences",
  );

  await page.evaluate("getSelection().removeAllRanges()");
  await page.press("c", { alt: true, shift: true });
  t.equal(
    await page.evaluate("__gm.clipboard"),
    `[Release notes draft](${origin}/)`,
    "with nothing selected, it copies a link to the page",
  );
}
