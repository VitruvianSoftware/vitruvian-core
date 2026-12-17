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

//! Which dylibs a Mach-O program loads, and whether each load is weak.
//!
//! A framework newer than the app's oldest macOS may only be used behind an
//! availability check, so it must be a weak load (`LC_LOAD_WEAK_DYLIB`): a
//! plain load stops the program from starting at all on an older Mac.

const LC_LOAD_DYLIB: u32 = 0xc;
const LC_LOAD_WEAK_DYLIB: u32 = 0x8000_0018;
const MH_MAGIC_64: u32 = 0xfeed_facf;
const FAT_MAGIC: u32 = 0xcafe_babe;
const FAT_MAGIC_64: u32 = 0xcafe_babf;

fn bytes<const N: usize>(d: &[u8], at: usize) -> Result<[u8; N], String> {
    d.get(at..at + N)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| format!("Mach-O is cut short at byte {at}"))
}

fn le32(d: &[u8], at: usize) -> Result<u32, String> {
    bytes::<4>(d, at).map(u32::from_le_bytes)
}

fn be32(d: &[u8], at: usize) -> Result<u32, String> {
    bytes::<4>(d, at).map(u32::from_be_bytes)
}

fn be64(d: &[u8], at: usize) -> Result<u64, String> {
    bytes::<8>(d, at).map(u64::from_be_bytes)
}

/// Every thin image in a thin or universal (fat) Mach-O.
pub fn thin_images(data: &[u8]) -> Result<Vec<&[u8]>, String> {
    let magic = be32(data, 0)?;
    if magic != FAT_MAGIC && magic != FAT_MAGIC_64 {
        return Ok(vec![data]);
    }
    let wide = magic == FAT_MAGIC_64;
    let count = be32(data, 4)? as usize;
    let entry = if wide { 32 } else { 20 };
    let mut images = Vec::with_capacity(count);
    for i in 0..count {
        let base = 8 + i * entry;
        let (offset, size) = if wide {
            (
                be64(data, base + 8)? as usize,
                be64(data, base + 16)? as usize,
            )
        } else {
            (
                be32(data, base + 8)? as usize,
                be32(data, base + 12)? as usize,
            )
        };
        let image = data
            .get(offset..offset.saturating_add(size))
            .ok_or_else(|| format!("fat entry {i} points past the end of the file"))?;
        images.push(image);
    }
    Ok(images)
}

/// Each loaded dylib's path and whether its load is weak, for one 64-bit
/// thin image.
pub fn dylib_loads(image: &[u8]) -> Result<Vec<(String, bool)>, String> {
    if le32(image, 0)? != MH_MAGIC_64 {
        return Err("bin/tool slice is not a 64-bit Mach-O".to_string());
    }
    let ncmds = le32(image, 16)? as usize;
    let mut at = 32;
    let mut loads = Vec::new();
    for _ in 0..ncmds {
        let cmd = le32(image, at)?;
        let size = le32(image, at + 4)? as usize;
        if size == 0 {
            return Err(format!("load command at byte {at} has size 0"));
        }
        if cmd == LC_LOAD_DYLIB || cmd == LC_LOAD_WEAK_DYLIB {
            let name_at = at + le32(image, at + 8)? as usize;
            let raw = image
                .get(name_at..at + size)
                .ok_or_else(|| format!("dylib name at byte {name_at} is out of range"))?;
            let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
            loads.push((
                String::from_utf8_lossy(&raw[..end]).into_owned(),
                cmd == LC_LOAD_WEAK_DYLIB,
            ));
        }
        at += size;
    }
    Ok(loads)
}

/// Paths of every strong (non-weak) load of a framework whose path contains
/// one of `frameworks`, across every image in `data`.
pub fn strong_loads_of(data: &[u8], frameworks: &[&str]) -> Result<Vec<String>, String> {
    let mut strong = Vec::new();
    for image in thin_images(data)? {
        for (path, weak) in dylib_loads(image)? {
            if !weak && frameworks.iter().any(|f| path.contains(f)) {
                strong.push(path);
            }
        }
    }
    Ok(strong)
}

/// Reads the program at `TOOL_PATH` and panics if it loads any of
/// `frameworks` strongly.
pub fn assert_weak_loads_from_env(frameworks: &[&str]) {
    assert_weak_loads_with_env(frameworks, &|key| std::env::var(key).ok())
}

/// [`assert_weak_loads_from_env`], reading `TOOL_PATH` through `env` instead
/// of the process environment. Tests use this: Rust runs a crate's tests as
/// threads of one process, so setting a real variable would change it for
/// every other test running at the same time.
pub fn assert_weak_loads_with_env(frameworks: &[&str], env: &dyn Fn(&str) -> Option<String>) {
    let tool = env("TOOL_PATH").unwrap_or_else(|| panic!("TOOL_PATH must be set"));
    let data = std::fs::read(&tool).expect("read bin/tool");
    let strong = strong_loads_of(&data, frameworks).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        strong.is_empty(),
        "bin/tool loads {} strongly; it must be weak (-weak_framework)",
        strong.join(", ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dylib_command(cmd: u32, path: &str) -> Vec<u8> {
        let mut name = path.as_bytes().to_vec();
        name.push(0);
        while (24 + name.len()) % 8 != 0 {
            name.push(0);
        }
        let size = (24 + name.len()) as u32;
        let mut c = Vec::new();
        c.extend(cmd.to_le_bytes());
        c.extend(size.to_le_bytes());
        c.extend(24u32.to_le_bytes()); // name offset
        c.extend([0u8; 12]); // timestamp, current and compatibility version
        c.extend(name);
        c
    }

    /// A thin 64-bit Mach-O with one load command per `(weak, path)`.
    fn thin(loads: &[(bool, &str)]) -> Vec<u8> {
        let cmds: Vec<u8> = loads
            .iter()
            .flat_map(|(weak, path)| {
                dylib_command(
                    if *weak {
                        LC_LOAD_WEAK_DYLIB
                    } else {
                        LC_LOAD_DYLIB
                    },
                    path,
                )
            })
            .collect();
        let mut image = Vec::new();
        image.extend(MH_MAGIC_64.to_le_bytes());
        image.extend(0x0100_000cu32.to_le_bytes()); // cputype arm64
        image.extend(0u32.to_le_bytes()); // cpusubtype
        image.extend(2u32.to_le_bytes()); // MH_EXECUTE
        image.extend((loads.len() as u32).to_le_bytes());
        image.extend((cmds.len() as u32).to_le_bytes());
        image.extend(0u32.to_le_bytes()); // flags
        image.extend(0u32.to_le_bytes()); // reserved
        image.extend(cmds);
        image
    }

    fn fat(images: &[Vec<u8>], wide: bool) -> Vec<u8> {
        let entry = if wide { 32 } else { 20 };
        let mut offset = 8 + entry * images.len();
        let mut out = Vec::new();
        out.extend((if wide { FAT_MAGIC_64 } else { FAT_MAGIC }).to_be_bytes());
        out.extend((images.len() as u32).to_be_bytes());
        for image in images {
            out.extend([0u8; 8]); // cputype, cpusubtype
            if wide {
                out.extend((offset as u64).to_be_bytes());
                out.extend((image.len() as u64).to_be_bytes());
                out.extend([0u8; 8]); // align, reserved
            } else {
                out.extend((offset as u32).to_be_bytes());
                out.extend((image.len() as u32).to_be_bytes());
                out.extend([0u8; 4]); // align
            }
            offset += image.len();
        }
        for image in images {
            out.extend(image);
        }
        out
    }

    const FM: &str =
        "/System/Library/Frameworks/FoundationModels.framework/Versions/A/FoundationModels";
    const FOUNDATION: &str =
        "/System/Library/Frameworks/Foundation.framework/Versions/C/Foundation";

    #[test]
    fn dylib_loads_reads_paths_and_weakness() {
        let image = thin(&[(false, FOUNDATION), (true, FM)]);
        assert_eq!(
            dylib_loads(&image).unwrap(),
            [(FOUNDATION.to_string(), false), (FM.to_string(), true)]
        );
    }

    #[test]
    fn thin_images_of_a_thin_file_is_itself() {
        let image = thin(&[(false, FOUNDATION)]);
        assert_eq!(thin_images(&image).unwrap(), [image.as_slice()]);
    }

    #[test]
    fn thin_images_splits_fat_and_fat64_files() {
        let a = thin(&[(true, FM)]);
        let b = thin(&[(false, FM), (false, FOUNDATION)]);
        for wide in [false, true] {
            let data = fat(&[a.clone(), b.clone()], wide);
            assert_eq!(
                thin_images(&data).unwrap(),
                [a.as_slice(), b.as_slice()],
                "wide={wide}"
            );
        }
    }

    #[test]
    fn strong_loads_of_finds_only_strong_listed_frameworks() {
        let frameworks = ["/FoundationModels.framework/"];
        let weak = fat(&[thin(&[(false, FOUNDATION), (true, FM)])], false);
        assert!(strong_loads_of(&weak, &frameworks).unwrap().is_empty());
        let strong = fat(&[thin(&[(true, FM)]), thin(&[(false, FM)])], true);
        assert_eq!(strong_loads_of(&strong, &frameworks).unwrap(), [FM]);
    }

    #[test]
    fn malformed_files_are_errors_not_panics() {
        assert!(dylib_loads(&[0u8; 4]).is_err());
        let mut short = thin(&[(false, FM)]);
        short.truncate(40);
        assert!(dylib_loads(&short).is_err());
        let mut bad_fat = fat(&[thin(&[])], false);
        bad_fat.truncate(30);
        assert!(thin_images(&bad_fat).is_err());
        assert!(thin_images(&[0xca]).is_err());
        let mut zero = thin(&[(false, FM)]);
        zero[36..40].copy_from_slice(&0u32.to_le_bytes());
        assert!(dylib_loads(&zero).is_err());
    }

    #[test]
    fn assert_weak_loads_reads_tool_path() {
        let dir = crate::test_support::scratch_dir("weak_env");
        let path = dir.join("tool");
        std::fs::write(&path, thin(&[(true, FM)])).unwrap();
        // A stand-in environment, so the test never touches the process
        // environment the other tests share.
        let tool_path = path.to_str().unwrap().to_string();
        let env = |key: &str| (key == "TOOL_PATH").then(|| tool_path.clone());
        assert_weak_loads_with_env(&["/FoundationModels.framework/"], &env);
        std::fs::write(&path, thin(&[(false, FM)])).unwrap();
        let result = std::panic::catch_unwind(|| {
            assert_weak_loads_with_env(&["/FoundationModels.framework/"], &env)
        });
        assert!(result.is_err());
    }
}
