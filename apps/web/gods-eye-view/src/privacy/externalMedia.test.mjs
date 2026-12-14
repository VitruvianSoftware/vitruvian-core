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

// src/privacy/externalMedia.test.mjs — a host's say over third-party embeds:
// everything loads without a policy; with one, a provider loads once the
// policy allows it or the viewer pressed Load or Always allow.
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  allowExternalMedia,
  configureExternalMedia,
  externalMediaAllowed,
  externalMediaRemembers,
  onExternalMediaChange,
} from './externalMedia.js';
import { fakeExternalMediaHost } from '../testSupport/fakeExternalMediaHost.mjs';

test('without a policy every provider loads, as before', () => {
  for (const provider of ['youtube', 'facebook', 'x', 'google'])
    assert.equal(externalMediaAllowed(provider), true);
});

test('a policy decides, and its release allows everything again', () => {
  const host = fakeExternalMediaHost({ allowed: ['x'] });
  const release = configureExternalMedia(host.policy);
  try {
    assert.equal(externalMediaAllowed('youtube'), false);
    assert.equal(externalMediaAllowed('x'), true);
  } finally {
    release();
  }
  assert.equal(externalMediaAllowed('youtube'), true);
  assert.equal(host.listening(), 0, 'the release unsubscribes from the host');
});

test('Load allows the provider for this page only; the host remembers nothing', async () => {
  const host = fakeExternalMediaHost();
  const release = configureExternalMedia(host.policy);
  try {
    await allowExternalMedia('youtube');
    assert.equal(externalMediaAllowed('youtube'), true);
    assert.equal(externalMediaAllowed('facebook'), false);
    assert.deepEqual(host.remembered, []);
  } finally {
    release();
  }
  const again = configureExternalMedia(fakeExternalMediaHost().policy);
  try {
    assert.equal(
      externalMediaAllowed('youtube'),
      false,
      'a page-only Load goes with the policy it was given under',
    );
  } finally {
    again();
  }
});

test('only a host that can remember gets Always allow', () => {
  assert.equal(externalMediaRemembers(), false, 'no policy');
  const release = configureExternalMedia(fakeExternalMediaHost().policy);
  try {
    assert.equal(externalMediaRemembers(), true);
  } finally {
    release();
  }
  const forgetful = configureExternalMedia({ allowed: () => false });
  try {
    assert.equal(externalMediaRemembers(), false, 'no allowAlways');
  } finally {
    forgetful();
  }
});

test('Always allow asks the host to remember the provider', async () => {
  const host = fakeExternalMediaHost();
  const release = configureExternalMedia(host.policy);
  try {
    await allowExternalMedia('google', { always: true });
    assert.deepEqual(host.remembered, ['google']);
    assert.equal(externalMediaAllowed('google'), true);
  } finally {
    release();
  }
});

test('after Always allow the host decides: its withdrawal holds on this page', async () => {
  const host = fakeExternalMediaHost();
  const release = configureExternalMedia(host.policy);
  try {
    await allowExternalMedia('youtube', { always: true });
    assert.equal(externalMediaAllowed('youtube'), true);
    host.change('youtube', false);
    assert.equal(
      externalMediaAllowed('youtube'),
      false,
      'withdrawn at the host, refused from then on',
    );
  } finally {
    release();
  }
});

test("the host's latest word withdraws a Load given on this page", async () => {
  const host = fakeExternalMediaHost();
  const release = configureExternalMedia(host.policy);
  try {
    await allowExternalMedia('youtube');
    await allowExternalMedia('x');
    host.change('x', true);
    assert.equal(externalMediaAllowed('youtube'), false, 'the host refuses it');
    assert.equal(externalMediaAllowed('x'), true, 'the host allows it');
  } finally {
    release();
  }
});

test('a host that cannot remember still lets this page load the provider', async () => {
  const release = configureExternalMedia({
    allowed: () => false,
    allowAlways: () => Promise.reject(new Error('storage refused')),
  });
  try {
    await allowExternalMedia('facebook', { always: true });
    assert.equal(externalMediaAllowed('facebook'), true);
  } finally {
    release();
  }
});

test('embeds hear every change: a policy, an allow, the host changing its mind', async () => {
  const host = fakeExternalMediaHost();
  let heard = 0;
  const off = onExternalMediaChange(() => (heard += 1));
  const release = configureExternalMedia(host.policy);
  try {
    assert.equal(heard, 1, 'a new policy');
    host.change('youtube', true);
    assert.equal(heard, 2, 'the host allowed a provider');
    assert.equal(externalMediaAllowed('youtube'), true);
    await allowExternalMedia('x');
    assert.equal(heard, 3, 'the viewer allowed one');
  } finally {
    release();
    off();
  }
  assert.equal(heard, 4, 'the policy went');
});

test('a policy that throws refuses; an unknown provider cannot be allowed', async () => {
  const release = configureExternalMedia({
    allowed: () => {
      throw new Error('broken');
    },
  });
  try {
    assert.equal(externalMediaAllowed('youtube'), false);
    await assert.rejects(allowExternalMedia('vimeo'), TypeError);
  } finally {
    release();
  }
  assert.throws(() => configureExternalMedia({}), TypeError);
});

test("a host's notice during Always allow withdraws no other Load", async () => {
  const host = fakeExternalMediaHost();
  // A host that keeps consent per provider tells its listeners as it remembers.
  const allowAlways = host.policy.allowAlways;
  host.policy.allowAlways = (provider) => {
    allowAlways(provider);
    host.change(provider, true);
  };
  const release = configureExternalMedia(host.policy);
  try {
    await allowExternalMedia('youtube');
    await allowExternalMedia('x', { always: true });
    assert.equal(externalMediaAllowed('youtube'), true, 'Load holds');
    host.change('x', true);
    assert.equal(
      externalMediaAllowed('youtube'),
      false,
      'a plain notice still has the last word',
    );
  } finally {
    release();
  }
});
