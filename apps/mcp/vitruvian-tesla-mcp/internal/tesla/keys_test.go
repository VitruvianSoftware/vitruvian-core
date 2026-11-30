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

package tesla

import (
	"bytes"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/x509"
	"encoding/pem"
	"os"
	"testing"

	"github.com/teslamotors/vehicle-command/pkg/protocol"
)

func TestEnsureKeyPairMakesAKeyTeslasLibraryLoads(t *testing.T) {
	p := Paths{Dir: t.TempDir()}
	created, err := EnsureKeyPair(p)
	if err != nil || !created {
		t.Fatalf("created=%v err=%v", created, err)
	}
	assertMode(t, p.PrivateKey(), 0o600)

	// The signing code loads the key with Tesla's own loader, so the format
	// must be one it accepts.
	if _, err := protocol.LoadPrivateKey(p.PrivateKey()); err != nil {
		t.Fatalf("Tesla's LoadPrivateKey rejects the key: %v", err)
	}
	pubFromTesla, err := protocol.LoadPublicKey(p.PublicKey())
	if err != nil {
		t.Fatalf("Tesla's LoadPublicKey rejects the public key: %v", err)
	}

	pemBytes, _ := os.ReadFile(p.PublicKey())
	block, _ := pem.Decode(pemBytes)
	if block == nil || block.Type != "PUBLIC KEY" {
		t.Fatalf("public key file is not a PUBLIC KEY PEM: %q", pemBytes)
	}
	pub, err := x509.ParsePKIXPublicKey(block.Bytes)
	if err != nil {
		t.Fatal(err)
	}
	ecPub, ok := pub.(*ecdsa.PublicKey)
	if !ok || ecPub.Curve != elliptic.P256() {
		t.Fatalf("public key is %T, want a P-256 key", pub)
	}
	asECDH, err := ecPub.ECDH()
	if err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(asECDH.Bytes(), pubFromTesla.Bytes()) {
		t.Fatal("the hosted public key does not match what Tesla's library reads")
	}
}

func TestEnsureKeyPairNeverReplacesAKey(t *testing.T) {
	p := Paths{Dir: t.TempDir()}
	if _, err := EnsureKeyPair(p); err != nil {
		t.Fatal(err)
	}
	before, _ := os.ReadFile(p.PrivateKey())
	created, err := EnsureKeyPair(p)
	if err != nil || created {
		t.Fatalf("second call: created=%v err=%v", created, err)
	}
	after, _ := os.ReadFile(p.PrivateKey())
	if !bytes.Equal(before, after) {
		t.Fatal("the private key changed; a paired car would stop accepting commands")
	}

	// A lost public key is rebuilt from the private one, not regenerated.
	pub1, _ := os.ReadFile(p.PublicKey())
	_ = os.Remove(p.PublicKey())
	if _, err := EnsureKeyPair(p); err != nil {
		t.Fatal(err)
	}
	pub2, _ := os.ReadFile(p.PublicKey())
	if !bytes.Equal(pub1, pub2) {
		t.Fatal("rebuilt public key differs")
	}
}
