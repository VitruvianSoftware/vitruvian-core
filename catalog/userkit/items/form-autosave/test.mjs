// Typed text survives a reload; sending or dismissing forgets it.
const TEXT = "This is a long comment I really do not want to lose.";
const chip = (sel) =>
  `document.querySelector('${sel}').nextElementSibling?.shadowRoot`;

async function typeInto(page, t, sel, text) {
  const { x, y } = await page.center(sel);
  await page.click(x, y);
  await page.type(text);
  await t.sleep(600); // the save waits for a pause in typing
}

export default async function (t) {
  let page = await t.open("/");
  await typeInto(page, t, "textarea[name=comment]", TEXT);
  await page.close();

  page = await t.open("/");
  t.ok(
    await page.evaluate(`!!${chip("textarea[name=comment]")}`),
    "after a reload, a Restore prompt sits under the box",
  );
  t.ok(
    (
      await page.evaluate(
        `${chip("textarea[name=comment]")}.querySelector('span').textContent`,
      )
    ).startsWith("You typed 12 words here"),
    "it says how much was typed",
  );
  await page.evaluate(
    `${chip("textarea[name=comment]")}.querySelector('.restore').click()`,
  );
  t.equal(
    await page.evaluate(
      "document.querySelector('textarea[name=comment]').value",
    ),
    TEXT,
    "Restore puts the text back",
  );
  t.ok(
    await page.evaluate(`!${chip("textarea[name=comment]")}`),
    "and the prompt goes away",
  );

  await page.evaluate("document.getElementById('f').requestSubmit()");
  await page.close();
  page = await t.open("/");
  t.ok(
    await page.evaluate(`!${chip("textarea[name=comment]")}`),
    "after the form is sent, there is nothing to restore",
  );

  // Short text is not kept.
  await typeInto(page, t, "textarea[name=comment]", "ok");
  await page.close();
  page = await t.open("/");
  t.ok(
    await page.evaluate(`!${chip("textarea[name=comment]")}`),
    "a few characters are not kept",
  );

  // A chat box that empties itself on Enter: the message was sent.
  await typeInto(page, t, "#chat", TEXT);
  await page.press("Enter");
  await t.sleep(400);
  await page.close();
  page = await t.open("/");
  t.ok(
    await page.evaluate(`!${chip("#chat")}`),
    "a chat message sent with Enter is forgotten",
  );

  // Dismissing forgets the draft.
  await typeInto(page, t, "#chat", TEXT);
  await page.close();
  page = await t.open("/");
  await page.evaluate(`${chip("#chat")}.querySelector('.x').click()`);
  await page.close();
  page = await t.open("/");
  t.ok(
    await page.evaluate(`!${chip("#chat")}`),
    "a dismissed draft does not come back",
  );
}
