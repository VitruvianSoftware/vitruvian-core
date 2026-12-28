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

import { setResultPresenter } from '../voice/resultDisplay.js';
import { setAnswerSlots } from '../ui/answerSlots.js';

/**
 * An application's own hooks on the answers (createApplicationTools'
 * `voice.answerHost`): `presentResult(name, result, args, card)` looks at each
 * tool result before its card is shown (see `setResultPresenter`);
 * `cardBodies` maps a card's `kind` to a component drawn in place of the
 * card's title, chips, lines and notes, with `{ card, surface }`;
 * `replyFooter` is a component drawn under each reply, with `{ results,
 * surface }` (`surface` is 'chat' or 'voice'); `attachmentsNote` is a
 * component drawn over the chat draft's attachments, while there are any,
 * with `{ count }`. `destroy` takes them all away.
 */
export function installAnswerHost({
  presentResult = null,
  cardBodies = {},
  replyFooter = null,
  attachmentsNote = null,
} = {}) {
  setResultPresenter(presentResult);
  setAnswerSlots({ cardBodies, replyFooter, attachmentsNote });
  return {
    destroy() {
      setResultPresenter(null);
      setAnswerSlots(null);
    },
  };
}
