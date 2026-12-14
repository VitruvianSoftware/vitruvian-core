// Off by default; Alt+Shift+V lifts the blocks for the site and is remembered.
const blocked = (page) =>
  page.evaluate(`({
    paste: !document.getElementById("code").dispatchEvent(new ClipboardEvent("paste", { bubbles: true, cancelable: true })),
    copy: !document.getElementById("text").dispatchEvent(new ClipboardEvent("copy", { bubbles: true, cancelable: true })),
    menu: !document.body.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true })),
    ctrlV: !document.getElementById("code").dispatchEvent(new KeyboardEvent("keydown", { code: "KeyV", ctrlKey: true, bubbles: true, cancelable: true })),
    select: getComputedStyle(document.getElementById("text")).userSelect,
  })`);

export default async function (t) {
  let page = await t.open("/");
  t.equal(
    await blocked(page),
    { paste: true, copy: true, menu: true, ctrlV: true, select: "none" },
    "off by default: the site's blocks work",
  );

  await page.press("v", { alt: true, shift: true });
  t.equal(
    await blocked(page),
    { paste: false, copy: false, menu: false, ctrlV: false, select: "text" },
    "Alt+Shift+V lifts every block",
  );
  t.ok(
    await page.evaluate(
      "[...document.querySelectorAll('[popover]')].some(p => p.textContent.includes('allowed'))",
    ),
    "and says so",
  );

  await page.close();
  page = await t.open("/");
  t.equal(
    (await blocked(page)).paste,
    false,
    "the choice is remembered for the site",
  );
  await page.press("v", { alt: true, shift: true });
  t.equal(
    await blocked(page),
    { paste: true, copy: true, menu: true, ctrlV: true, select: "none" },
    "pressing it again restores the site's rules",
  );
  t.equal(
    await page.evaluate(
      "typeof __gm.menu['Allow copy and paste on this site (Alt+Shift+V)']",
    ),
    "function",
    "it has a menu command",
  );
}
