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
 * Monorepo Vite entry: upstream's standalone config with a Bazel-safe Cesium
 * asset copy. (Upstream's file is a two-line re-export of the same config.)
 *
 * vite-plugin-cesium copies Build/Cesium into dist with fs-extra, which
 * lstat/readlinks every file. Under Bazel the rules_js node fs patches reject
 * that walk with EINVAL on the pnpm-store symlinks, the plugin logs "copy
 * failed" and the bundle ships without dist/cesium. Its closeBundle is replaced
 * with a dereferencing fs.cp of the same five targets; :cesium_assets_test
 * (scripts/verify-cesium-assets.sh) checks the result.
 */
import fs from 'node:fs';
import { promises as fsp } from 'node:fs';
import { createRequire } from 'node:module';
import path from 'node:path';
import { promisify } from 'node:util';
import {
  brotliCompress as brotliCompressCb,
  constants as zlibConstants,
  gzip as gzipCb,
} from 'node:zlib';
import standalone from './server/standalone/vite.config.js';

const brotliCompress = promisify(brotliCompressCb);
const gzip = promisify(gzipCb);

const CESIUM_TARGETS = [
  'Assets',
  'ThirdParty',
  'Workers',
  'Widgets',
  'Cesium.js',
];

function cesiumBuildDir() {
  const local = path.resolve('node_modules/cesium/Build/Cesium');
  if (fs.existsSync(local)) return local;
  const cesiumDir = path.dirname(
    createRequire(import.meta.url).resolve('cesium/package.json'),
  );
  return path.join(cesiumDir, 'Build', 'Cesium');
}

function bazelSafeCesiumPlugin(base) {
  let resolvedConfig;
  return {
    ...base,
    configResolved(config) {
      resolvedConfig = config;
      if (config.command === 'build' && process.env.BAZEL_BINDIR) {
        const htmlPath = path.resolve(config.root, 'index.html');
        try {
          const content = fs.readFileSync(htmlPath);
          fs.unlinkSync(htmlPath);
          fs.writeFileSync(htmlPath, content);
        } catch {
          /* ignore if read-only */
        }
      }
      return base.configResolved?.(config);
    },
    async closeBundle() {
      if (resolvedConfig?.command !== 'build') return;
      const outDir = path.resolve(
        resolvedConfig.root,
        resolvedConfig.build?.outDir || 'dist',
      );
      const outCesiumDir = path.join(outDir, 'cesium');
      const buildDir = cesiumBuildDir();
      if (!fs.existsSync(buildDir)) {
        throw new Error(`Cesium build directory not found at ${buildDir}`);
      }
      await fsp.mkdir(outCesiumDir, { recursive: true });
      for (const target of CESIUM_TARGETS) {
        const src = path.join(buildDir, target);
        if (!fs.existsSync(src))
          throw new Error(`Required Cesium asset not found: ${src}`);
        await fsp.cp(src, path.join(outCesiumDir, target), {
          recursive: true,
          dereference: true,
        });
      }
      await precompressDist(outDir);
    },
  };
}

/**
 * Extensions worth compressing: text, and the binary formats that still shrink
 * (wasm, glb). Images, fonts and other already-compressed files are left alone.
 */
const PRECOMPRESS_EXTENSIONS = new Set([
  '.js',
  '.mjs',
  '.css',
  '.html',
  '.json',
  '.geojson',
  '.geojsonl',
  '.svg',
  '.webmanifest',
  '.txt',
  '.wasm',
  '.glb',
  '.gltf',
]);
const PRECOMPRESS_MIN_BYTES = 1024;
const PRECOMPRESS_CONCURRENCY = 8;

async function* walkFiles(dir) {
  for (const entry of await fsp.readdir(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) yield* walkFiles(full);
    else if (entry.isFile()) yield full;
  }
}

/**
 * Writes `<file>.br` and `<file>.gz` beside every compressible file in `outDir`,
 * keeping a variant only when it is smaller. server.mjs serves them by
 * Accept-Encoding, so the ~60 MB of JSON data packs cross the wire at a
 * fraction of their size. The raw files stay, for clients that send no
 * Accept-Encoding and for the Node tests. Brotli runs at quality 9: within a
 * few percent of 11 on these files, at a tenth of the build time.
 *
 * Called at the end of the Cesium plugin's closeBundle, once dist/cesium
 * exists, so the Cesium assets are covered and the plugin list is unchanged.
 */
export async function precompressDist(outDir) {
  const pending = new Set();
  const compress = async (file) => {
    const raw = await fsp.readFile(file);
    if (raw.length < PRECOMPRESS_MIN_BYTES) return;
    const brotliOptions = {
      params: {
        [zlibConstants.BROTLI_PARAM_QUALITY]: 9,
        [zlibConstants.BROTLI_PARAM_SIZE_HINT]: raw.length,
      },
    };
    for (const [suffix, packed] of [
      ['.br', await brotliCompress(raw, brotliOptions)],
      ['.gz', await gzip(raw, { level: 9 })],
    ]) {
      if (packed.length < raw.length) await fsp.writeFile(file + suffix, packed);
    }
  };
  for await (const file of walkFiles(outDir)) {
    if (!PRECOMPRESS_EXTENSIONS.has(path.extname(file).toLowerCase())) continue;
    const task = compress(file).finally(() => pending.delete(task));
    pending.add(task);
    if (pending.size >= PRECOMPRESS_CONCURRENCY) await Promise.race(pending);
  }
  await Promise.all(pending);
}

export default function config(env) {
  const resolved = standalone(env);
  resolved.plugins = resolved.plugins.map((plugin) =>
    plugin?.name === 'vite-plugin-cesium'
      ? bazelSafeCesiumPlugin(plugin)
      : plugin,
  );
  return resolved;
}
