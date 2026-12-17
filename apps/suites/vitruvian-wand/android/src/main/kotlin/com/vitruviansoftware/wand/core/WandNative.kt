// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

package com.vitruviansoftware.wand.core

/**
 * JNI declarations for `libvitruvian_wand_jni.so` (`apps/suites/vitruvian-wand/android/jni`).
 *
 * All functions operate on an opaque native handle (`Long`, backed by `Box<Mutex<Option<Bridge>>>`
 * in Rust) and never throw or unwind across the JNI boundary.
 */
object WandNative {
  const val PLATFORM_DESKTOP: Int = 0
  const val PLATFORM_ANDROID: Int = 1
  const val PLATFORM_ANDROID_TV: Int = 2

  val isLoaded: Boolean =
      try {
        System.loadLibrary("vitruvian_wand_jni")
        true
      } catch (e: UnsatisfiedLinkError) {
        Log.w("VitruvianWand", "Failed to load libvitruvian_wand_jni.so", e)
        false
      }

  @JvmStatic external fun nativeCreate(platform: Int, configJson: String): Long

  @JvmStatic external fun nativeDestroy(handle: Long)

  @JvmStatic external fun nativeDefaultConfig(platform: Int): String

  @JvmStatic external fun nativeFeed(handle: Long, packet: ByteArray, timestampUs: Long): String

  @JvmStatic external fun nativeTick(handle: Long, timestampUs: Long): String

  @JvmStatic external fun nativeReleaseAll(handle: Long): String

  @JvmStatic external fun nativeSetConfig(handle: Long, configJson: String): String

  @JvmStatic external fun nativeGetConfig(handle: Long): String

  @JvmStatic external fun nativeSetTestMode(handle: Long, enabled: Boolean)

  @JvmStatic external fun nativeRecalibrate(handle: Long)

  @JvmStatic external fun nativeLastSample(handle: Long): String

  @JvmStatic external fun nativeBatteryLow(level: Int): Boolean
}
