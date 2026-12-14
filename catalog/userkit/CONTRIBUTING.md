# Contributing to the Userkit catalog

Thank you for sharing something you made. An item is one user script or one user style,
plus a little metadata. Anyone can propose one; a maintainer reviews it.

## 1. Make the item

Create `items/<id>/`, where `<id>` is a short lowercase name with hyphens (`reading-mode`).
In it:

| File | Needed | What it is |
| --- | --- | --- |
| `<id>.user.js` or `<id>.user.css` | yes | The script (run by Violentmonkey) or the style (run by Stylus) |
| `userkit.json` | yes | `{"tags": ["reading"]}`, and optionally `"try": "https://…"`, a page where it can be seen working |
| `test.mjs` | recommended | A browser test (below) |
| `fixture.html` (and other `fixture*` files) | with a test | The page the test opens |
| `README.md` | optional | Anything longer than the description |

Tags: `accessibility`, `appearance`, `developer`, `privacy`, `productivity`, `reading`,
`video`, `writing`. Pick one to three.

### The header

Name, description, version, author and licence come from the code's own header, so there
is one place to change them. A script:

```js
// ==UserScript==
// @name         Reading mode
// @namespace    https://vitruviansoftware.dev/userkit/catalog
// @version      1.0.0
// @description  One sentence on what it does for the person using it.
// @author       Your Name
// @license      MIT
// @match        https://example.com/*
// @grant        none
// ==/UserScript==
```

A style uses `/* ==UserStyle==` … `==/UserStyle== */` with the same fields, and says where it
applies with `@-moz-document domain("example.com") { … }`. A style with no `@-moz-document`
applies to every site. Options go in `@var` lines (`color`, `text`, `checkbox`, `select`,
`number`, `range`) and reach the CSS as `var(--name)`.

## 2. The rules

`node tools/check.mjs` checks all of these and says what to change:

- `@namespace` is `https://vitruviansoftware.dev/userkit/catalog`, and the `@name` is not
  already taken.
- `@version` is `MAJOR.MINOR.PATCH`. Raise it with every change, so installed copies update.
- `@license` is one of MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, MPL-2.0,
  GPL-3.0-or-later, CC0-1.0 or Unlicense.
- **Readable code, all in one file.** No `@require` or `@resource`, no `eval` or
  `new Function`, no strings passed to timers, no long runs of escaped characters, no
  loading code at run time, lines under 500 characters, under 64 KiB. Styles: no
  `@import`, no `url()` to the web (use `data:` URLs), no preprocessor.
- **Say where it runs.** Scripts use `@match` (not `@include`). Styles keep every rule inside
  their `@-moz-document` blocks, or have none and apply everywhere.
- **Say what it uses.** `@grant` lists what the script needs (`none` if nothing). A script
  that makes requests (`GM_xmlhttpRequest`) names every host with `@connect`, never `*`.
- No `@updateURL` or `@downloadURL`: Userkit installs from the catalog, so updates come from
  it.

Items that reach the network, read the page's JavaScript (`unsafeWindow`), open tabs, use the
clipboard or run on every site are accepted, and the Catalog tab labels them so people can
decide.

## 3. Test it

A `test.mjs` default-exports an async function that drives a real (headless) Chrome:

```js
export default async function (t) {
  const page = await t.open("/");           // fixture.html, with your item in it
  await page.press("d", { alt: true, shift: true });
  t.equal(await page.evaluate("getComputedStyle(document.body).color"), "rgb(1, 2, 3)", "it recolours the page");
}
```

`t.open(path)` serves your `fixture*` files (and any `pages` your test exports) from a local
server and injects the item the way Violentmonkey or Stylus would. Pages also give you
`press`, `type`, `click`, `mouse`, `center(selector)` and `screenshot(file)`. Look at the
items already here for examples; `video-keys` and `decode-selection` cover most of it.

Run the checks and the tests (Node 22 or later, and Chrome):

```sh
node tools/check.mjs --write          # check every item, rewrite index.json and the README list
node --test tests/catalog.test.mjs    # the rules' own tests
CHROME_BIN=google-chrome node tests/items.e2e.mjs <id>
```

## 4. Open a pull request

Commit your folder together with the updated `index.json` and `README.md`, and open a pull
request on [VitruvianSoftware/catalog-userkit](https://github.com/VitruvianSoftware/catalog-userkit).
Its `check` workflow runs the same checks. When a maintainer is happy with it, they label it
`import-to-monorepo`; within the hour it is copied into
[vitruvian-core](https://github.com/VitruvianSoftware/vitruvian-core), where it merges after the
same checks pass again. It is then published, signed, and appears in everyone's Catalog tab.

By contributing you agree that your item is released under the licence its header names.
