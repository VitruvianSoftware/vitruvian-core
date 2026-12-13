// The button appears on hover, copies the block's text, skips blocks that
// have their own, and covers blocks added after load.
const buttonOf = (sel) =>
  `document.querySelector('${sel} > span')?.shadowRoot?.querySelector('button')`;

export default async function (t) {
  const page = await t.open("/");
  t.ok(
    await page.evaluate(`!!${buttonOf("#one")}`),
    "a code block gets a Copy button",
  );
  t.ok(
    await page.evaluate(`!${buttonOf("#own")}`),
    "a block with the site's own copy button is skipped",
  );
  t.ok(
    await page.evaluate(`!${buttonOf("#empty")}`),
    "an empty block is skipped",
  );

  const { x, y } = await page.center("#one");
  await page.mouse("mouseMoved", x, y);
  t.equal(
    await page.evaluate("document.querySelector('#one > span').style.opacity"),
    "1",
    "it shows when the pointer is over the block",
  );
  const r = await page.evaluate(
    `(() => { const b = ${buttonOf("#one")}.getBoundingClientRect(); return {x: b.x + b.width / 2, y: b.y + b.height / 2}; })()`,
  );
  await page.click(r.x, r.y);
  t.equal(
    await page.evaluate("__gm.clipboard"),
    'npm install --save left-pad\nleft-pad "hi" 5',
    "clicking copies the block's text, not the button's",
  );
  t.equal(
    await page.evaluate(`${buttonOf("#one")}.textContent`),
    "Copied",
    "and says so",
  );

  await page.evaluate(
    "document.querySelector('#later').innerHTML = '<pre id=\"late\">make test</pre>'",
  );
  await t.waitFor(() => page.evaluate(`!!${buttonOf("#late")}`), {
    timeout: 2000,
  });
  t.ok(
    await page.evaluate(`!!${buttonOf("#late")}`),
    "a block added later gets a button too",
  );
}
