/**
 * Copyright (c) 2026 VitruvianSoftware
 *
 * Permission is hereby granted, free of charge, to any person obtaining a copy
 * of this software and associated documentation files (the "Software"), to deal
 * in the Software without restriction, including without limitation the rights
 * to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 * copies of the Software, and to permit persons to whom the Software is
 * furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice shall be included in
 * all copies or substantial portions of the Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
 * AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
 * OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
 * SOFTWARE.
 */

import { nextTick } from 'vue';
import { listCardMemory } from './kit/ContextListCard.vue';

// How a card was left, for Back to hand back: More details open or closed,
// how far the panel holding it was scrolled, the page each of its lists was
// on, and whether it was open.

export function scrollerOf(el) {
  const sheet = el?.closest('body.mobile-shell #right-context-rail');
  return sheet ?? el?.closest('.global-context-panel-inner') ?? null;
}

/**
 * @param {?Element} card The card's root element.
 * @returns {?{moreOpen: boolean, scrollTop: number,
 *   pages: Object<string, {page: number, pageKey: *, open: (boolean|undefined)}>}}
 */
export function readCardView(card) {
  const scroller = scrollerOf(card);
  if (!scroller) return null;
  return {
    moreOpen: Boolean(card.querySelector('.entity-card__more')?.open),
    scrollTop: scroller.scrollTop,
    pages: Object.fromEntries(
      [...card.querySelectorAll('[data-list-memory]')].map((el) => {
        const { page, pageKey, open } = listCardMemory(el.dataset.listMemory);
        return [el.dataset.listMemory, { page, pageKey, open }];
      }),
    ),
  };
}

/**
 * Put a card back as `view` read it, once the card has rendered.
 * @param {() => ?Element} getCard
 * @param {{moreOpen?: boolean, scrollTop?: number,
 *   pages?: Object<string, {page: number, pageKey: *, open: (boolean|undefined)}>}} view
 */
export async function applyCardView(getCard, view) {
  await nextTick();
  let card = getCard();
  if (!card || !view) return;
  // Each list goes back to open or folded as it was; one still showing the
  // same rows goes back to the page it was on.
  for (const [id, saved] of Object.entries(view.pages ?? {})) {
    const memory = listCardMemory(id);
    memory.open = saved.open;
    if (memory.pageKey === saved.pageKey) memory.page = saved.page;
  }
  await nextTick();
  card = getCard();
  if (!card) return;
  const more = card.querySelector('.entity-card__more');
  if (more) more.open = view.moreOpen;
  const scroller = scrollerOf(card);
  if (scroller && Number.isFinite(view.scrollTop))
    scroller.scrollTop = view.scrollTop;
}
