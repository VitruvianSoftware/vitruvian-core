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

package agents

import (
	"encoding/json"
	"errors"
	"fmt"
	"strings"
)

// removeJSONCMember deletes one object member from a JSON-with-comments
// document and leaves every other byte alone, so the user's comments and
// layout survive. path names the member, e.g. "mcp", "servers", "x". Comment
// lines directly above the member go with it. It reports false, unchanged, when
// the member is not there, and an error when the document cannot be read.
func removeJSONCMember(doc string, path ...string) (string, bool, error) {
	if len(path) == 0 {
		return doc, false, errors.New("empty path")
	}
	root, err := parseJSONC(doc)
	if err != nil {
		return doc, false, err
	}
	obj := root
	for _, key := range path[:len(path)-1] {
		i := obj.index(key)
		if i < 0 || obj.members[i].obj == nil {
			return doc, false, nil
		}
		obj = obj.members[i].obj
	}
	idx := obj.index(path[len(path)-1])
	if idx < 0 {
		return doc, false, nil
	}
	m := obj.members[idx]
	bound := obj.open + 1 // nothing before this belongs to the member
	if idx > 0 {
		bound = obj.members[idx-1].valueEnd
		if c := obj.members[idx-1].comma; c >= 0 {
			bound = c + 1
		}
	}
	start, lineStart := leadingStart(doc, m.keyStart, bound)

	var out string
	switch {
	case m.comma >= 0:
		// "key": value,  -> drop through the comma and the rest of its line.
		out = doc[:start] + doc[trailingEnd(doc, m.comma+1):]
	case idx > 0:
		// Last member: drop the comma before it, then the member itself and
		// any comment after it, keeping the line break that closes the object.
		prevComma := obj.members[idx-1].comma
		from := start
		if lineStart && from > prevComma+1 {
			from-- // the newline before the member's first line
			if from > prevComma+1 && doc[from-1] == '\r' {
				from--
			}
		}
		out = doc[:prevComma] + doc[prevComma+1:from] + doc[lineRestEnd(doc, m.valueEnd):]
	default:
		// The only member: its comment lines and the rest of its line go with
		// it; comments elsewhere in the object stay.
		out = doc[:start] + doc[trailingEnd(doc, m.valueEnd):]
	}

	// Never hand back something that no longer reads, or still has the member.
	check, err := parseJSONC(out)
	if err != nil {
		return doc, false, fmt.Errorf("the edit would break the file: %w", err)
	}
	if check.lookup(path...) {
		return doc, false, errors.New("the entry is listed more than once")
	}
	return out, true, nil
}

// leadingStart walks back from a key over its indentation and any whole
// comment lines above it, never past bound. It reports whether the result is
// the start of a line.
func leadingStart(doc string, keyStart, bound int) (int, bool) {
	ls := strings.LastIndexByte(doc[:keyStart], '\n') + 1
	if ls < bound || strings.TrimSpace(doc[ls:keyStart]) != "" {
		return keyStart, false
	}
	for ls > bound {
		prev := strings.LastIndexByte(doc[:ls-1], '\n') + 1
		if prev < bound || !strings.HasPrefix(strings.TrimSpace(doc[prev:ls-1]), "//") {
			break
		}
		ls = prev
	}
	return ls, true
}

// lineRestEnd extends past spaces and a trailing // comment, stopping before
// the line break.
func lineRestEnd(doc string, i int) int {
	j := i
	for j < len(doc) && (doc[j] == ' ' || doc[j] == '\t') {
		j++
	}
	if strings.HasPrefix(doc[j:], "//") {
		for j < len(doc) && doc[j] != '\n' && doc[j] != '\r' {
			j++
		}
	}
	return j
}

// trailingEnd extends past spaces and a trailing // comment to the end of the
// line, newline included, when nothing else follows on that line.
func trailingEnd(doc string, i int) int {
	j := i
	for j < len(doc) && (doc[j] == ' ' || doc[j] == '\t') {
		j++
	}
	if strings.HasPrefix(doc[j:], "//") {
		if nl := strings.IndexByte(doc[j:], '\n'); nl >= 0 {
			j += nl
		} else {
			j = len(doc)
		}
	}
	switch {
	case j == len(doc):
		return j
	case doc[j] == '\n':
		return j + 1
	case strings.HasPrefix(doc[j:], "\r\n"):
		return j + 2
	}
	return j
}

type jsoncObject struct {
	open    int
	members []jsoncMember
}

type jsoncMember struct {
	key      string
	keyStart int
	valueEnd int
	comma    int          // -1 when no comma follows
	obj      *jsoncObject // set when the value is an object
}

func (o *jsoncObject) index(key string) int {
	for i, m := range o.members {
		if m.key == key {
			return i
		}
	}
	return -1
}

func (o *jsoncObject) lookup(path ...string) bool {
	for i, key := range path {
		j := o.index(key)
		if j < 0 {
			return false
		}
		if i == len(path)-1 {
			return true
		}
		if o = o.members[j].obj; o == nil {
			return false
		}
	}
	return false
}

func parseJSONC(doc string) (*jsoncObject, error) {
	p := &jsoncParser{s: doc}
	if err := p.space(); err != nil {
		return nil, err
	}
	if p.i >= len(p.s) || p.s[p.i] != '{' {
		return nil, errors.New("the file is not a JSON object")
	}
	obj, err := p.value()
	if err != nil {
		return nil, err
	}
	if err := p.space(); err != nil {
		return nil, err
	}
	if p.i != len(p.s) {
		return nil, fmt.Errorf("unexpected text at byte %d", p.i)
	}
	return obj, nil
}

type jsoncParser struct {
	s string
	i int
}

func (p *jsoncParser) space() error {
	for p.i < len(p.s) {
		switch rest := p.s[p.i:]; {
		case rest[0] == ' ' || rest[0] == '\t' || rest[0] == '\n' || rest[0] == '\r':
			p.i++
		case strings.HasPrefix(rest, "//"):
			if nl := strings.IndexByte(rest, '\n'); nl >= 0 {
				p.i += nl + 1
			} else {
				p.i = len(p.s)
			}
		case strings.HasPrefix(rest, "/*"):
			end := strings.Index(rest[2:], "*/")
			if end < 0 {
				return errors.New("unterminated comment")
			}
			p.i += end + 4
		default:
			return nil
		}
	}
	return nil
}

func (p *jsoncParser) value() (*jsoncObject, error) {
	if err := p.space(); err != nil {
		return nil, err
	}
	if p.i >= len(p.s) {
		return nil, errors.New("unexpected end of file")
	}
	switch c := p.s[p.i]; c {
	case '{':
		return p.object()
	case '[':
		return nil, p.array()
	case '"':
		_, err := p.str()
		return nil, err
	default:
		start := p.i
		for p.i < len(p.s) && !strings.ContainsRune(",]}/ \t\r\n", rune(p.s[p.i])) {
			p.i++
		}
		if p.i == start {
			return nil, fmt.Errorf("unexpected %q at byte %d", c, p.i)
		}
		return nil, nil
	}
}

func (p *jsoncParser) str() (string, error) {
	start := p.i
	for p.i++; p.i < len(p.s); p.i++ {
		switch p.s[p.i] {
		case '\\':
			p.i++
		case '"':
			p.i++
			var out string
			if err := json.Unmarshal([]byte(p.s[start:p.i]), &out); err != nil {
				return "", fmt.Errorf("bad string at byte %d: %w", start, err)
			}
			return out, nil
		}
	}
	return "", errors.New("unterminated string")
}

func (p *jsoncParser) expect(c byte) error {
	if err := p.space(); err != nil {
		return err
	}
	if p.i >= len(p.s) || p.s[p.i] != c {
		return fmt.Errorf("expected %q at byte %d", c, p.i)
	}
	p.i++
	return nil
}

func (p *jsoncParser) object() (*jsoncObject, error) {
	o := &jsoncObject{open: p.i}
	p.i++
	for {
		if err := p.space(); err != nil {
			return nil, err
		}
		if p.i < len(p.s) && p.s[p.i] == '}' {
			p.i++
			return o, nil
		}
		if p.i >= len(p.s) || p.s[p.i] != '"' {
			return nil, fmt.Errorf("expected a key at byte %d", p.i)
		}
		m := jsoncMember{keyStart: p.i, comma: -1}
		key, err := p.str()
		if err != nil {
			return nil, err
		}
		m.key = key
		if err := p.expect(':'); err != nil {
			return nil, err
		}
		if m.obj, err = p.value(); err != nil {
			return nil, err
		}
		m.valueEnd = p.i
		if err := p.space(); err != nil {
			return nil, err
		}
		if p.i < len(p.s) && p.s[p.i] == ',' {
			m.comma = p.i
			p.i++
		}
		o.members = append(o.members, m)
		if m.comma < 0 {
			if err := p.expect('}'); err != nil {
				return nil, err
			}
			return o, nil
		}
	}
}

func (p *jsoncParser) array() error {
	p.i++
	for {
		if err := p.space(); err != nil {
			return err
		}
		if p.i < len(p.s) && p.s[p.i] == ']' {
			p.i++
			return nil
		}
		if _, err := p.value(); err != nil {
			return err
		}
		if err := p.space(); err != nil {
			return err
		}
		if p.i < len(p.s) && p.s[p.i] == ',' {
			p.i++
			continue
		}
		return p.expect(']')
	}
}
