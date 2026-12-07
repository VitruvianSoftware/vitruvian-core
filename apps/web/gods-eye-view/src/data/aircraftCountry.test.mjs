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

import test from 'node:test';
import assert from 'node:assert/strict';
import {
  aircraftCountryCode,
  countryCodeForIcao24,
  countryCodeForName,
  flagEmoji,
} from './aircraftCountry.js';

test('an aircraft’s country comes from its ICAO address block, else its reported origin', () => {
  assert.equal(countryCodeForIcao24('ae1234'), 'US', 'a US military block');
  assert.equal(countryCodeForIcao24('43C6F1'), 'GB');
  assert.equal(
    countryCodeForIcao24('~ae1234'),
    null,
    'a non-ICAO track id has no country',
  );
  assert.equal(countryCodeForIcao24('zz'), null);
  assert.equal(
    countryCodeForIcao24('f00000'),
    null,
    'outside the listed blocks',
  );
  assert.equal(countryCodeForName('Germany'), 'DE');
  assert.equal(countryCodeForName('Republic of Korea'), 'KR');
  assert.equal(countryCodeForName(''), null);
  assert.equal(
    aircraftCountryCode({ icao24: 'f00000', originCountry: 'France' }),
    'FR',
  );
  assert.equal(aircraftCountryCode({}), null);
});

test('a flag is drawn only for a two-letter code', () => {
  assert.equal(flagEmoji('us'), '🇺🇸');
  assert.equal(flagEmoji('USA'), '');
  assert.equal(flagEmoji(null), '');
});

test('feed country names resolve to current codes when Intl also names a retired alias', () => {
  assert.equal(
    aircraftCountryCode({ icao24: '094000', originCountry: 'Benin' }),
    'BJ',
  );
  assert.equal(countryCodeForName('Burkina Faso'), 'BF');
  assert.equal(countryCodeForName('United Kingdom'), 'GB');
  assert.equal(countryCodeForName('Vanuatu'), 'VU');
});

test('a reported Bermuda or Cayman registry refines the broad UK address allocation', () => {
  const icao24 = '424135';
  assert.equal(aircraftCountryCode({ icao24, originCountry: 'Bermuda' }), 'BM');
  assert.equal(
    aircraftCountryCode({ icao24, originCountry: 'Cayman Islands' }),
    'KY',
  );
  assert.equal(aircraftCountryCode({ icao24 }), 'GB');
  assert.equal(
    aircraftCountryCode({ icao24: '400001', originCountry: 'United Kingdom' }),
    'GB',
  );
  assert.equal(aircraftCountryCode({ icao24, originCountry: 'France' }), 'GB');
  assert.equal(
    aircraftCountryCode({ icao24: 'ae1234', originCountry: 'Bermuda' }),
    'US',
  );
});
