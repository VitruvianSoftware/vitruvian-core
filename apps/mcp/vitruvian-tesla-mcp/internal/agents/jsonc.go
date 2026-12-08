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
	"reflect"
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

type jsoncPut int

const (
	jsoncAdded jsoncPut = iota
	jsoncReplaced
	jsoncUnchanged
)

func hasJSONCMember(doc string, path ...string) (bool, error) {
	if len(path) == 0 {
		return false, errors.New("empty path")
	}
	root, err := parseJSONC(doc)
	if err != nil {
		return false, err
	}
	return root.lookup(path...), nil
}

func jsoncMemberValue(doc string, path ...string) (any, bool, error) {
	if len(path) == 0 {
		return nil, false, errors.New("empty path")
	}
	root, err := parseJSONC(doc)
	if err != nil {
		return nil, false, err
	}
	obj := root
	for _, key := range path[:len(path)-1] {
		i := obj.index(key)
		if i < 0 || obj.members[i].obj == nil {
			return nil, false, nil
		}
		obj = obj.members[i].obj
	}
	idx := obj.index(path[len(path)-1])
	if idx < 0 {
		return nil, false, nil
	}
	m := obj.members[idx]
	var v any
	if err := json.Unmarshal([]byte(stripJSONC(doc[m.valueStart:m.valueEnd])), &v); err != nil {
		return nil, true, nil
	}
	return v, true, nil
}

func stripJSONC(text string) string {
	const (
		inCode = iota
		inStr
		inLine
		inBlock
	)
	var noComments strings.Builder
	noComments.Grow(len(text))
	state := inCode
	for i := 0; i < len(text); i++ {
		c := text[i]
		var next byte
		if i+1 < len(text) {
			next = text[i+1]
		}
		switch state {
		case inCode:
			switch {
			case c == '"':
				state = inStr
				noComments.WriteByte(c)
			case c == '/' && next == '/':
				state = inLine
				i++
			case c == '/' && next == '*':
				state = inBlock
				noComments.WriteByte(' ')
				i++
			default:
				noComments.WriteByte(c)
			}
		case inStr:
			noComments.WriteByte(c)
			if c == '\\' && i+1 < len(text) {
				noComments.WriteByte(next)
				i++
			} else if c == '"' {
				state = inCode
			}
		case inLine:
			if c == '\n' {
				state = inCode
				noComments.WriteByte(c)
			}
		case inBlock:
			if c == '*' && next == '/' {
				state = inCode
				i++
			}
		}
	}
	clean := noComments.String()
	var out strings.Builder
	out.Grow(len(clean))
	inString := false
	for i := 0; i < len(clean); i++ {
		c := clean[i]
		if inString {
			out.WriteByte(c)
			if c == '\\' && i+1 < len(clean) {
				out.WriteByte(clean[i+1])
				i++
			} else if c == '"' {
				inString = false
			}
			continue
		}
		if c == '"' {
			inString = true
			out.WriteByte(c)
			continue
		}
		if c == ',' {
			rest := strings.TrimLeft(clean[i+1:], " \t\r\n")
			if strings.HasPrefix(rest, "}") || strings.HasPrefix(rest, "]") {
				continue
			}
		}
		out.WriteByte(c)
	}
	return out.String()
}

func putJSONCMember(doc string, parents []string, key string, value any) (string, jsoncPut, error) {
	if strings.TrimSpace(doc) == "" {
		inner := map[string]any{key: value}
		for i := len(parents) - 1; i >= 0; i-- {
			inner = map[string]any{parents[i]: inner}
		}
		text, err := prettyJSONC(inner, "  ", 0, "\n")
		if err != nil {
			return doc, jsoncUnchanged, err
		}
		return text + "\n", jsoncAdded, nil
	}
	root, err := parseJSONC(doc)
	if err != nil {
		return doc, jsoncUnchanged, err
	}
	obj := root
	depth := 0
	var missing []string
	for i, p := range parents {
		j := obj.index(p)
		if j < 0 {
			missing = parents[i:]
			break
		}
		if obj.members[j].obj == nil {
			return doc, jsoncUnchanged, fmt.Errorf("%q is not an object", p)
		}
		obj = obj.members[j].obj
		depth++
	}
	unit := indentUnitJSONC(doc, root)
	nl := "\n"
	if strings.Contains(doc, "\r\n") {
		nl = "\r\n"
	}
	var out string
	var put jsoncPut
	if len(missing) == 0 {
		if idx := obj.index(key); idx >= 0 {
			m := obj.members[idx]
			normVal, err := normalizeJSONValue(value)
			if err != nil {
				return doc, jsoncUnchanged, err
			}
			var existing any
			if json.Unmarshal([]byte(doc[m.valueStart:m.valueEnd]), &existing) == nil && reflect.DeepEqual(existing, normVal) {
				return doc, jsoncUnchanged, nil
			}
			text, err := prettyJSONC(value, unit, depth+1, nl)
			if err != nil {
				return doc, jsoncUnchanged, err
			}
			out = doc[:m.valueStart] + text + doc[m.valueEnd:]
			put = jsoncReplaced
		} else {
			out, err = addJSONCMember(doc, obj, key, value, unit, depth, nl)
			if err != nil {
				return doc, jsoncUnchanged, err
			}
			put = jsoncAdded
		}
	} else {
		inner := map[string]any{key: value}
		for i := len(missing) - 1; i >= 1; i-- {
			inner = map[string]any{missing[i]: inner}
		}
		out, err = addJSONCMember(doc, obj, missing[0], inner, unit, depth, nl)
		if err != nil {
			return doc, jsoncUnchanged, err
		}
		put = jsoncAdded
	}
	check, err := parseJSONC(out)
	if err != nil {
		return doc, jsoncUnchanged, fmt.Errorf("the edit would break the file: %w", err)
	}
	full := append(append([]string(nil), parents...), key)
	if !check.lookup(full...) {
		return doc, jsoncUnchanged, errors.New("the edit did not leave the entry in the file")
	}
	return out, put, nil
}

func normalizeJSONValue(v any) (any, error) {
	b, err := json.Marshal(v)
	if err != nil {
		return nil, err
	}
	var out any
	if err := json.Unmarshal(b, &out); err != nil {
		return nil, err
	}
	return out, nil
}

func indentUnitJSONC(doc string, root *jsoncObject) string {
	if len(root.members) == 0 {
		return "  "
	}
	keyStart := root.members[0].keyStart
	ls := strings.LastIndexByte(doc[:keyStart], '\n') + 1
	lead := doc[ls:keyStart]
	if lead != "" && strings.TrimSpace(lead) == "" {
		return lead
	}
	return "  "
}

func prettyJSONC(value any, unit string, depth int, nl string) (string, error) {
	b, err := json.MarshalIndent(value, "", unit)
	if err != nil {
		return "", err
	}
	pad := strings.Repeat(unit, depth)
	return strings.ReplaceAll(string(b), "\n", nl+pad), nil
}

func addJSONCMember(doc string, obj *jsoncObject, key string, value any, unit string, depth int, nl string) (string, error) {
	keyBytes, err := json.Marshal(key)
	if err != nil {
		return "", err
	}
	keyJSON := string(keyBytes)
	innerPad := strings.Repeat(unit, depth+1)
	outerPad := strings.Repeat(unit, depth)
	prettyVal, err := prettyJSONC(value, unit, depth+1, nl)
	if err != nil {
		return "", err
	}
	member := keyJSON + ": " + prettyVal
	oneLine := !strings.Contains(doc[obj.open:obj.close], "\n")
	if len(obj.members) == 0 {
		between := doc[obj.open+1 : obj.close]
		if strings.TrimSpace(between) == "" {
			return doc[:obj.open+1] + nl + innerPad + member + nl + outerPad + doc[obj.close:], nil
		}
		return doc[:obj.open+1] + nl + innerPad + member + doc[obj.open+1:], nil
	}
	last := obj.members[len(obj.members)-1]
	if oneLine {
		compactBytes, err := json.Marshal(value)
		if err != nil {
			return "", err
		}
		compact := keyJSON + ": " + string(compactBytes)
		at := last.valueEnd
		sep := ", "
		if last.comma >= 0 {
			at = last.comma + 1
			sep = " "
		}
		return doc[:at] + sep + compact + doc[at:], nil
	}
	if last.comma >= 0 {
		at := lineRestEnd(doc, last.comma+1)
		return doc[:at] + nl + innerPad + member + "," + doc[at:], nil
	}
	at := lineRestEnd(doc, last.valueEnd)
	return doc[:last.valueEnd] + "," + doc[last.valueEnd:at] + nl + innerPad + member + doc[at:], nil
}

type jsoncObject struct {
	open    int
	close   int
	members []jsoncMember
}

type jsoncMember struct {
	key        string
	keyStart   int
	valueStart int
	valueEnd   int
	comma      int          // -1 when no comma follows
	obj        *jsoncObject // set when the value is an object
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
	start := 0
	if strings.HasPrefix(doc, "\ufeff") {
		start = 3
	}
	p := &jsoncParser{s: doc, i: start}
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
			o.close = p.i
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
		if err := p.space(); err != nil {
			return nil, err
		}
		m.valueStart = p.i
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
			o.close = p.i - 1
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
