// Animations and transitions are cut to an instant, and still finish.
export default async function (t) {
  const page = await t.open("/");
  t.equal(
    await page.evaluate(
      "(s => [s.animationDuration, s.animationDelay, s.animationIterationCount])(getComputedStyle(document.getElementById('spinner')))",
    ),
    ["0.001s", "0s", "1"],
    "an endless animation plays once, instantly",
  );
  t.equal(
    await page.evaluate(
      "getComputedStyle(document.documentElement).scrollBehavior",
    ),
    "auto",
    "smooth scrolling is off",
  );
  const ended = await page.evaluate(`new Promise(r => {
    const el = document.getElementById('fade');
    el.addEventListener('transitionend', () => r(getComputedStyle(el).opacity), { once: true });
    el.classList.add('in');
    setTimeout(() => r('no transitionend'), 1000);
  })`);
  t.equal(
    ended,
    "1",
    "a transition still ends (with its event) instead of taking 3.5 s",
  );
}
