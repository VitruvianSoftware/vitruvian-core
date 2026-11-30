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
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/x509"
	"encoding/pem"
	"errors"
	"fmt"
	"os"
)

// EnsureKeyPair makes the command-signing key pair if it does not exist yet,
// and reports whether it made one. The private key is the car key: whoever has
// it can unlock the car once it is paired, so it is written user-only and is
// never overwritten.
func EnsureKeyPair(p Paths) (created bool, err error) {
	if _, err := os.Stat(p.PrivateKey()); err == nil {
		if _, err := os.Stat(p.PublicKey()); err == nil {
			return false, nil
		}
		// The public half went missing: rebuild it from the private key.
		return false, writePublicKey(p)
	} else if !errors.Is(err, os.ErrNotExist) {
		return false, err
	}
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		return false, err
	}
	der, err := x509.MarshalECPrivateKey(key)
	if err != nil {
		return false, err
	}
	if err := WritePrivate(p.PrivateKey(), pem.EncodeToMemory(&pem.Block{Type: "EC PRIVATE KEY", Bytes: der})); err != nil {
		return false, err
	}
	return true, writePublicKey(p)
}

func readPrivateKey(p Paths) (*ecdsa.PrivateKey, error) {
	data, err := os.ReadFile(p.PrivateKey())
	if err != nil {
		return nil, err
	}
	block, _ := pem.Decode(data)
	if block == nil {
		return nil, fmt.Errorf("%s is not a PEM file", p.PrivateKey())
	}
	return x509.ParseECPrivateKey(block.Bytes)
}

// PublicKeyPEM is the text that must be served at Config.PublicKeyURL.
func PublicKeyPEM(p Paths) ([]byte, error) {
	key, err := readPrivateKey(p)
	if err != nil {
		return nil, err
	}
	der, err := x509.MarshalPKIXPublicKey(&key.PublicKey)
	if err != nil {
		return nil, err
	}
	return pem.EncodeToMemory(&pem.Block{Type: "PUBLIC KEY", Bytes: der}), nil
}

func writePublicKey(p Paths) error {
	pub, err := PublicKeyPEM(p)
	if err != nil {
		return err
	}
	// Public by design, but kept in the private directory with the rest.
	return WritePrivate(p.PublicKey(), pub)
}
