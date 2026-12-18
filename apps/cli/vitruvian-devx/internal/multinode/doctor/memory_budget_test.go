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

package doctor

import (
	"strings"
	"testing"
)

func TestHostMemoryCheckResult(t *testing.T) {
	const gib = uint64(1024 * 1024 * 1024)

	okRes := hostMemoryCheckResult("dfr", "6GiB", 16*gib)
	if !okRes.Passed || strings.Contains(okRes.Message, "WARNING") {
		t.Errorf("6GiB/16GiB should pass cleanly, got %+v", okRes)
	}

	warnRes := hostMemoryCheckResult("mbp", "20GiB", 32*gib)
	if !warnRes.Passed {
		t.Errorf("memory budget warning must remain non-fatal advisory, got %+v", warnRes)
	}
	if !strings.Contains(warnRes.Message, "WARNING:") || !strings.Contains(warnRes.Message, "12GiB") {
		t.Errorf("20GiB/32GiB should warn recommending 12GiB, got %+v", warnRes)
	}
}
