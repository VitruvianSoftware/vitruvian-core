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

/**
 * Unit tests have no network: a connection to anywhere but this machine
 * fails at once, as offline, and says which address the test reached for.
 * A test answers its fetches itself (a stub, or a fixture), so what it sees
 * never depends on a service being up, and it never waits on one that is
 * slow. `npm test` loads this into every test process
 * (scripts/run-unit-tests.mjs).
 */
import net from 'node:net';

const LOCAL = /^(localhost|127\.\d+\.\d+\.\d+|::1|\[::1\])$/i;

/** Whether a host is this machine. */
export const isLocalHost = (host) =>
  host == null || host === '' || LOCAL.test(String(host));

const connect = net.Socket.prototype.connect;
net.Socket.prototype.connect = function connectLocally(...args) {
  const options =
    typeof args[0] === 'object' && args[0] !== null
      ? args[0]
      : { port: args[0], host: args[1] };
  if (options.path || isLocalHost(options.host))
    return connect.apply(this, args);
  const error = Object.assign(
    new Error(`unit tests have no network: ${options.host}:${options.port}`),
    { code: 'ECONNREFUSED' },
  );
  process.nextTick(() => this.destroy(error));
  return this;
};
