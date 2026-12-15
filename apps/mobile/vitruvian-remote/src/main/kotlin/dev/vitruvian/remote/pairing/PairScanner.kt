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

package dev.vitruvian.remote.pairing

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import com.google.android.gms.common.moduleinstall.InstallStatusListener
import com.google.android.gms.common.moduleinstall.ModuleInstall
import com.google.android.gms.common.moduleinstall.ModuleInstallClient
import com.google.android.gms.common.moduleinstall.ModuleInstallRequest
import com.google.android.gms.common.moduleinstall.ModuleInstallStatusUpdate
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScanner
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import dev.vitruvian.remote.state.RemoteState

/**
 * Scans the Mac's pairing QR code with Google's code scanner.
 *
 * The scanner is Play services' own screen: it asks for nothing, opens the camera itself and hands
 * back only the text it read, so this app needs no camera permission and holds no camera code. It
 * only reads QR codes; what the text means is [dev.vitruvian.remote.state.DeepLink.pairingScan]'s
 * call.
 */
public object PairScanner {
  /** What a scan ended in. */
  public sealed interface Result {
    public data class Read(val text: String) : Result

    /** The person backed out. Not an error: nothing to say. */
    public data object Cancelled : Result

    /** Play services cannot fetch the scanner on this phone (no Play Store, usually). */
    public data object Unavailable : Result

    public data class Failed(val reason: String) : Result
  }

  /**
   * Opens the scanner, fetching it first if this phone does not have it yet.
   *
   * Play services downloads the scanner the first time an app asks, and a scan started before that
   * finishes fails with "waiting for the module to be downloaded". So this asks first, and when the
   * scanner is missing it starts the download, calls [onPreparing], and opens the scanner by itself
   * once the download completes -- one tap either way.
   */
  public fun scan(context: Context, onPreparing: () -> Unit, onResult: (Result) -> Unit) {
    val options =
        GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
    val scanner = GmsBarcodeScanning.getClient(context, options)
    val installer = ModuleInstall.getClient(context)
    installer
        .areModulesAvailable(scanner)
        .addOnSuccessListener { availability ->
          if (availability.areModulesAvailable()) {
            start(scanner, onResult)
          } else {
            onPreparing()
            install(installer, scanner, onResult)
          }
        }
        // Asking failed; let the scanner itself say what is wrong.
        .addOnFailureListener { start(scanner, onResult) }
  }

  private fun install(
      installer: ModuleInstallClient,
      scanner: GmsBarcodeScanner,
      onResult: (Result) -> Unit,
  ) {
    val listener =
        object : InstallStatusListener {
          override fun onInstallStatusUpdated(update: ModuleInstallStatusUpdate) {
            when (update.installState) {
              ModuleInstallStatusUpdate.InstallState.STATE_COMPLETED -> {
                installer.unregisterListener(this)
                start(scanner, onResult)
              }
              ModuleInstallStatusUpdate.InstallState.STATE_FAILED,
              ModuleInstallStatusUpdate.InstallState.STATE_CANCELED -> {
                installer.unregisterListener(this)
                onResult(Result.Unavailable)
              }
              else -> Unit
            }
          }
        }
    val request = ModuleInstallRequest.newBuilder().addApi(scanner).setListener(listener).build()
    installer
        .installModules(request)
        .addOnSuccessListener { response ->
          if (response.areModulesAlreadyInstalled()) {
            installer.unregisterListener(listener)
            start(scanner, onResult)
          }
        }
        .addOnFailureListener {
          installer.unregisterListener(listener)
          onResult(Result.Unavailable)
        }
  }

  private fun start(scanner: GmsBarcodeScanner, onResult: (Result) -> Unit) {
    scanner
        .startScan()
        .addOnSuccessListener { barcode ->
          val text = barcode.rawValue
          onResult(
              if (text.isNullOrBlank()) Result.Failed("the code held no text")
              else Result.Read(text))
        }
        .addOnCanceledListener { onResult(Result.Cancelled) }
        .addOnFailureListener { error ->
          onResult(Result.Failed(error.message ?: error.javaClass.simpleName))
        }
  }
}

/** A "Scan QR code" action that hands what it read to [RemoteState]. */
@Composable
public fun rememberPairScan(state: RemoteState): () -> Unit {
  val context = LocalContext.current
  return remember(context, state) {
    {
      state.onPairScanStarted()
      PairScanner.scan(context, onPreparing = state::onPairScanPreparing) { result ->
        when (result) {
          is PairScanner.Result.Read -> state.onPairScanText(result.text)
          PairScanner.Result.Cancelled -> state.onPairScanCancelled()
          PairScanner.Result.Unavailable -> state.onPairScanUnavailable()
          is PairScanner.Result.Failed -> state.onPairScanFailed(result.reason)
        }
      }
    }
  }
}
