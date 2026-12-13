// Each kind of text is recognised; ordinary words and form fields are left alone.
async function selectAndRelease(page, id) {
  await page.press("Escape"); // dismiss the last card, which may cover this line
  await page.evaluate(
    `(() => { const r = document.createRange(); r.selectNodeContents(document.getElementById('${id}')); getSelection().removeAllRanges(); getSelection().addRange(r); })()`,
  );
  const { x, y } = await page.center(`#${id}`);
  await page.mouse("mouseReleased", x, y, { button: "left", clickCount: 1 });
  await page.evaluate("new Promise(r => setTimeout(r, 50))");
}
const card = "document.querySelector('[data-userkit-decode]')";
const title = (page) => page.evaluate(`${card}?.dataset.userkitDecode ?? null`);
const values = (page) =>
  page.evaluate(
    `[...${card}.shadowRoot.querySelectorAll('.r')].map(r => r.querySelector('.k').textContent + '=' + r.querySelector('.v').textContent)`,
  );

export default async function (t) {
  const page = await t.open("/");

  await selectAndRelease(page, "ts");
  t.equal(
    await title(page),
    "Unix time (seconds)",
    "a ten-digit number in range is read as Unix seconds",
  );
  t.ok(
    (await values(page)).includes("UTC=2023-11-14T22:13:20.000Z"),
    "with its UTC time",
  );
  await selectAndRelease(page, "ms");
  t.ok(
    (await values(page)).includes("UTC=2023-11-14T22:13:20.123Z"),
    "thirteen digits are milliseconds",
  );

  await selectAndRelease(page, "jwt");
  t.equal(
    await title(page),
    "JSON Web Token · signature not checked",
    "a JWT is decoded, and says it was not verified",
  );
  const jwt = await values(page);
  t.ok(
    jwt.some((v) => v.startsWith("Payload=") && v.includes('"name": "Ada"')),
    "its payload is shown as JSON",
  );
  t.ok(jwt.includes("Status=expired"), "and whether it has expired");

  await selectAndRelease(page, "b64");
  t.ok(
    (await values(page)).some(
      (v) => v.startsWith("JSON=") && v.includes('"key": "value"'),
    ),
    "Base64 that holds JSON is shown as JSON",
  );
  await selectAndRelease(page, "b64text");
  t.ok(
    (await values(page)).includes("Text=hello world from user"),
    "Base64 text is decoded",
  );

  await selectAndRelease(page, "url");
  t.ok(
    (await values(page)).includes("Text=café ✓ done"),
    "URL-encoded text is decoded",
  );

  await selectAndRelease(page, "hex");
  t.equal(
    await values(page),
    ["Hex=#3366cc", "RGB=rgb(51, 102, 204)", "HSL=hsl(220 60% 50%)"],
    "a colour is shown in other notations",
  );
  await page.evaluate(
    `${card}.shadowRoot.querySelectorAll('button')[1].click()`,
  );
  t.equal(
    await page.evaluate("__gm.clipboard"),
    "rgb(51, 102, 204)",
    "Copy copies that value",
  );

  await selectAndRelease(page, "iso");
  t.ok(
    (await values(page)).includes("Unix seconds=1709208000"),
    "an ISO date shows its Unix time",
  );

  await selectAndRelease(page, "word");
  t.equal(await title(page), null, "an ordinary word shows nothing");
  await page.evaluate("document.getElementById('field').select()");
  await page.mouse("mouseReleased", 10, 10, { button: "left", clickCount: 1 });
  t.equal(
    await title(page),
    null,
    "text selected in a form field shows nothing",
  );
}
