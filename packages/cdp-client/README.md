# cdp-client

## What it gives you

A small [Chrome DevTools Protocol](https://chromedevtools.github.io/devtools-protocol/) client for browser tests, using only Node's built-ins (`fetch`, `WebSocket`; Node 22+). `launch()` starts headless Chrome, optionally with an unpacked extension. Pages it opens can run `init` scripts before their own scripts, evaluate code, and take real keyboard and mouse input (`press`, `type`, `click`), plus screenshots.

## When to use it

- Testing user scripts, user styles or a Chrome extension against real pages, where a test needs a real browser but not a test framework.
- Anywhere a Playwright dependency would be more than the test needs (no npm install, no lockfile entry).

## When not to use it

- Full web-app suites with fixtures, retries and reporters: use Playwright (`rules_playwright`, as `apps/suites/vitruvian-tabs/extension` does).

## Example

From `catalog/userkit/tests/items.e2e.mjs`:

```js
import { launch } from "../../../packages/cdp-client/src/cdp.mjs";

const chrome = await launch();
const page = await chrome.open(url, { init: [gmShim, script] });
await page.press("]");
const rate = await page.evaluate("document.querySelector('video').playbackRate");
chrome.close();
```

Under Bazel, point `CHROME_BIN` at the repo's pinned Chrome for Testing (`@playwright//:chromium`, see `catalog/userkit/BUILD`).
