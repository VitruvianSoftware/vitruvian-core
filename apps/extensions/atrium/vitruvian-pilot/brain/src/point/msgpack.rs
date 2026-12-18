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

//! MessagePack, as Python's `msgpack` writes and reads it for the dexter
//! wire: `packb(value, use_bin_type=True)` and `unpackb(data, raw=False,
//! strict_map_key=True)`.
//!
//! Writing: the smallest integer form, every float as a float 64, text as
//! str, bytes as bin, maps in their order. Reading: every type, with
//! Python's checks: text must be UTF-8, a map key must be text or bytes, and
//! nothing may follow the one value. Extension types read as `Ext` (the
//! dexter wire has none; any field holding one is the wrong type).

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Nil,
    Bool(bool),
    /// Any integer msgpack holds: -2^63 .. 2^64-1.
    Int(i128),
    Float(f64),
    Str(String),
    Bin(Vec<u8>),
    Array(Vec<Value>),
    /// Keys in their order; a repeated key keeps its first place and its last
    /// value, as a Python dict does.
    Map(Vec<(Value, Value)>),
    Ext(i8, Vec<u8>),
}

impl Value {
    /// `dict.get` for a text key.
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(items) => items
                .iter()
                .find(|(k, _)| matches!(k, Value::Str(s) if s == key))
                .map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn map(items: Vec<(&str, Value)>) -> Value {
        Value::Map(
            items
                .into_iter()
                .map(|(k, v)| (Value::Str(k.into()), v))
                .collect(),
        )
    }
}

pub fn pack(v: &Value) -> Vec<u8> {
    let mut out = vec![];
    write(&mut out, v);
    out
}

fn write_len(out: &mut Vec<u8>, n: usize, fix: Option<(u8, usize)>, codes: [u8; 3]) {
    match fix {
        Some((base, max)) if n <= max => out.push(base | n as u8),
        _ if n <= 0xff && codes[0] != 0 => {
            out.push(codes[0]);
            out.push(n as u8);
        }
        _ if n <= 0xffff => {
            out.push(codes[1]);
            out.extend((n as u16).to_be_bytes());
        }
        _ => {
            out.push(codes[2]);
            out.extend((n as u32).to_be_bytes());
        }
    }
}

fn write(out: &mut Vec<u8>, v: &Value) {
    match v {
        Value::Nil => out.push(0xc0),
        Value::Bool(b) => out.push(if *b { 0xc3 } else { 0xc2 }),
        Value::Int(i) => {
            let i = *i;
            if (0..=0x7f).contains(&i) {
                out.push(i as u8);
            } else if (-32..0).contains(&i) {
                out.push(i as i8 as u8);
            } else if i > 0 {
                if i <= 0xff {
                    out.extend([0xcc, i as u8]);
                } else if i <= 0xffff {
                    out.push(0xcd);
                    out.extend((i as u16).to_be_bytes());
                } else if i <= 0xffff_ffff {
                    out.push(0xce);
                    out.extend((i as u32).to_be_bytes());
                } else {
                    out.push(0xcf);
                    out.extend((i as u64).to_be_bytes());
                }
            } else if i >= -0x80 {
                out.extend([0xd0, i as i8 as u8]);
            } else if i >= -0x8000 {
                out.push(0xd1);
                out.extend((i as i16).to_be_bytes());
            } else if i >= -0x8000_0000 {
                out.push(0xd2);
                out.extend((i as i32).to_be_bytes());
            } else {
                out.push(0xd3);
                out.extend((i as i64).to_be_bytes());
            }
        }
        Value::Float(f) => {
            out.push(0xcb);
            out.extend(f.to_bits().to_be_bytes());
        }
        Value::Str(s) => {
            write_len(out, s.len(), Some((0xa0, 31)), [0xd9, 0xda, 0xdb]);
            out.extend(s.as_bytes());
        }
        Value::Bin(b) => {
            write_len(out, b.len(), None, [0xc4, 0xc5, 0xc6]);
            out.extend(b);
        }
        Value::Array(items) => {
            write_len(out, items.len(), Some((0x90, 15)), [0, 0xdc, 0xdd]);
            for x in items {
                write(out, x);
            }
        }
        Value::Map(items) => {
            write_len(out, items.len(), Some((0x80, 15)), [0, 0xde, 0xdf]);
            for (k, x) in items {
                write(out, k);
                write(out, x);
            }
        }
        Value::Ext(t, data) => {
            match data.len() {
                1 => out.push(0xd4),
                2 => out.push(0xd5),
                4 => out.push(0xd6),
                8 => out.push(0xd7),
                16 => out.push(0xd8),
                n => write_len(out, n, None, [0xc7, 0xc8, 0xc9]),
            }
            out.push(*t as u8);
            out.extend(data);
        }
    }
}

/// `unpackb`: the one value `data` holds, or why it is not msgpack.
pub fn unpack(data: &[u8]) -> Result<Value, &'static str> {
    let mut r = Reader { data, at: 0 };
    let v = r.value(0)?;
    if r.at != data.len() {
        return Err("extra data");
    }
    Ok(v)
}

/// Python's msgpack gives up past this nesting.
const MAX_DEPTH: usize = 512;

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], &'static str> {
        let end = self.at.checked_add(n).ok_or("truncated")?;
        let s = self.data.get(self.at..end).ok_or("truncated")?;
        self.at = end;
        Ok(s)
    }

    fn uint(&mut self, n: usize) -> Result<u64, &'static str> {
        Ok(self
            .take(n)?
            .iter()
            .fold(0u64, |acc, b| (acc << 8) | u64::from(*b)))
    }

    fn value(&mut self, depth: usize) -> Result<Value, &'static str> {
        if depth > MAX_DEPTH {
            return Err("too deep");
        }
        let b = self.take(1)?[0];
        Ok(match b {
            0x00..=0x7f => Value::Int(i128::from(b)),
            0x80..=0x8f => self.map(usize::from(b & 0x0f), depth)?,
            0x90..=0x9f => self.array(usize::from(b & 0x0f), depth)?,
            0xa0..=0xbf => self.str(usize::from(b & 0x1f))?,
            0xc0 => Value::Nil,
            0xc2 => Value::Bool(false),
            0xc3 => Value::Bool(true),
            0xc4..=0xc6 => {
                let n = self.uint(1 << (b - 0xc4))? as usize;
                Value::Bin(self.take(n)?.to_vec())
            }
            0xc7..=0xc9 => {
                let n = self.uint(1 << (b - 0xc7))? as usize;
                let t = self.take(1)?[0] as i8;
                Value::Ext(t, self.take(n)?.to_vec())
            }
            0xca => Value::Float(f64::from(f32::from_bits(self.uint(4)? as u32))),
            0xcb => Value::Float(f64::from_bits(self.uint(8)?)),
            0xcc..=0xcf => Value::Int(i128::from(self.uint(1 << (b - 0xcc))?)),
            0xd0 => Value::Int(i128::from(self.uint(1)? as u8 as i8)),
            0xd1 => Value::Int(i128::from(self.uint(2)? as u16 as i16)),
            0xd2 => Value::Int(i128::from(self.uint(4)? as u32 as i32)),
            0xd3 => Value::Int(i128::from(self.uint(8)? as i64)),
            0xd4..=0xd8 => {
                let t = self.take(1)?[0] as i8;
                Value::Ext(t, self.take(1 << (b - 0xd4))?.to_vec())
            }
            0xd9..=0xdb => {
                let n = self.uint(1 << (b - 0xd9))? as usize;
                self.str(n)?
            }
            0xdc | 0xdd => {
                let n = self.uint(if b == 0xdc { 2 } else { 4 })? as usize;
                self.array(n, depth)?
            }
            0xde | 0xdf => {
                let n = self.uint(if b == 0xde { 2 } else { 4 })? as usize;
                self.map(n, depth)?
            }
            0xe0..=0xff => Value::Int(i128::from(b as i8)),
            0xc1 => return Err("reserved byte"),
        })
    }

    fn str(&mut self, n: usize) -> Result<Value, &'static str> {
        let bytes = self.take(n)?;
        Ok(Value::Str(
            std::str::from_utf8(bytes)
                .map_err(|_| "bad utf-8")?
                .to_string(),
        ))
    }

    fn array(&mut self, n: usize, depth: usize) -> Result<Value, &'static str> {
        // Each item takes at least one byte: a length past the data is bad.
        if n > self.data.len() - self.at {
            return Err("truncated");
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            out.push(self.value(depth + 1)?);
        }
        Ok(Value::Array(out))
    }

    fn map(&mut self, n: usize, depth: usize) -> Result<Value, &'static str> {
        if n > (self.data.len() - self.at) / 2 {
            return Err("truncated");
        }
        let mut out: Vec<(Value, Value)> = Vec::with_capacity(n);
        // Where each key already is: (is bytes, its bytes) -> index.
        let mut at: std::collections::HashMap<(bool, Vec<u8>), usize> =
            std::collections::HashMap::with_capacity(n);
        for _ in 0..n {
            let k = self.value(depth + 1)?;
            let id = match &k {
                Value::Str(s) => (false, s.as_bytes().to_vec()),
                Value::Bin(b) => (true, b.clone()),
                _ => return Err("map key is not text or bytes"),
            };
            let v = self.value(depth + 1)?;
            match at.get(&id) {
                Some(&i) => out[i].1 = v,
                None => {
                    at.insert(id, out.len());
                    out.push((k, v));
                }
            }
        }
        Ok(Value::Map(out))
    }
}
