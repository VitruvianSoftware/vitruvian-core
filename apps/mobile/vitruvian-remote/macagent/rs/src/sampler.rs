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

//! Background metrics sampler, fixed tool argv builders, and screen capture helpers.

use std::collections::{BTreeMap, HashMap};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{SocketAddr, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Condvar, Mutex, OnceLock, RwLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use vitruvian_remote_macagent_metrics::{
    count_processes_named, cpu_percent_from_ticks, cwd_from_transcript, is_loopback_omlx_host,
    parse_agy_agents, parse_agy_models, parse_argo_apps, parse_battery, parse_boottime,
    parse_default_interface, parse_df, parse_docker_ps, parse_ether, parse_gh_pr_view,
    parse_gh_search_prs, parse_kubectl_nodes, parse_lima_list, parse_load_avg,
    parse_nested_battery_temperature, parse_netstat, parse_ollama_list, parse_ollama_ps,
    parse_omlx_models, parse_omlx_settings, parse_omlx_stats, parse_podman_ps, parse_processes,
    parse_swapusage, parse_therm, parse_transcript_tail, parse_vm_stat, parse_womp,
    pr_checks_verdict, project_from_dir_name, trim_runes, Antigravity, ArgoApps, Audio, Battery,
    ClaudeSession, ClaudeSessions, Containers, CpuTicks, Disk, Host, K8s, Memory, Network, Ollama,
    Omlx, PRRef, PRs, Processes, Session, Sessions, Snapshot, Thermal, Timestamp, Tool, Tools, VMs,
    PERMISSION_AFTER, PR, STATE_IDLE, STATE_WAITING_FOR_PERMISSION, STATE_WORKING,
};

use crate::http_util::{agent_log, read_client_response, CancelToken};
use crate::notify::{Notification, Notifier};

pub fn get_hostname() -> String {
    run_cmd("hostname", &["-s"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub const TOP_PROCESSES: usize = 8;
pub const SESSION_WINDOW: Duration = Duration::from_secs(30 * 60);
pub const CLAUDE_SESSION_WINDOW: Duration = Duration::from_secs(4 * 3600);
pub const TRANSCRIPT_TAIL: usize = 64 << 10;
pub const NOT_CONFIGURED_KUBE: &str = "not configured (--kube-context)";
pub const DATA_VOLUME: &str = "/System/Volumes/Data";
pub const SPEAKER_BINARY: &str =
    "/Applications/Vitruvian Speaker.app/Contents/MacOS/VitruvianSpeaker";
pub const OMLX_APP_CLI_BINARY: &str = "/Applications/oMLX.app/Contents/MacOS/omlx-cli";

pub const CMD_TIMEOUT: Duration = Duration::from_secs(10);
pub const TOOL_TIMEOUT: Duration = Duration::from_secs(5);
pub const OMLX_PROBE_TIMEOUT: Duration = Duration::from_secs(2);

pub const MIN_SCREEN_WIDTH: i32 = 200;
pub const MAX_SCREEN_WIDTH: i32 = 1600;
pub const DEFAULT_SCREEN_WIDTH: i32 = 800;
pub const MIN_SCREEN_FRACTION: f64 = 1.0 / 16.0;

pub const SCREEN_DENIED_REASON: &str =
    "Screen Recording is not granted to the agent — System Settings → Privacy & Security → Screen Recording";
pub const ERR_SCREEN_RECORDING_DENIED: &str = SCREEN_DENIED_REASON;

pub const KNOWN_TOOLS: &[&str] = &[
    "adb",
    "agy",
    "claude",
    "docker",
    "gh",
    "speaker",
    "kubectl",
    "limactl",
    "ollama",
    "omlx",
    "osascript",
    "podman",
    "shortcuts",
    "xcodebuild",
];

pub const OWN_SAMPLERS: &[&str] = &["ps"];

pub fn default_unavailable() -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert(
        "soc_temperature_c".to_string(),
        "needs root (powermetrics) or an SMC reader; the battery sensor is in battery.temperature_c"
            .to_string(),
    );
    m.insert("fan_rpm".to_string(), "needs an SMC reader".to_string());
    m.insert(
        "gpu_percent".to_string(),
        "needs root (powermetrics)".to_string(),
    );
    m.insert(
        "ane_percent".to_string(),
        "needs root (powermetrics)".to_string(),
    );
    m.insert(
        "soc_power_watts".to_string(),
        "needs root (powermetrics); tools/ops/macos-power-agent pushes this to Prometheus"
            .to_string(),
    );
    m
}

pub fn augmented_path() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let home_path = PathBuf::from(&home);
    let extra = [
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/usr/local/bin"),
        home_path.join(".local").join("bin"),
        home_path.join("bin"),
        home_path.join(".omlx").join("bin"),
        home_path
            .join("Library")
            .join("Android")
            .join("sdk")
            .join("platform-tools"),
    ];
    let cur = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".to_string());
    let have: Vec<&str> = cur.split(':').collect();
    let mut add = Vec::new();
    for p in &extra {
        let s = p.to_string_lossy().into_owned();
        if !s.is_empty() && !have.contains(&s.as_str()) && p.is_dir() {
            add.push(s);
        }
    }
    if add.is_empty() {
        cur
    } else {
        add.push(cur);
        add.join(":")
    }
}

pub fn extend_path() {
    let new_path = augmented_path();
    std::env::set_var("PATH", new_path);
}

pub fn find_executable_in_path(name: &str) -> Option<String> {
    find_executable_in_dirs(name, &augmented_path())
}

fn find_executable_in_dirs(name: &str, path_var: &str) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    if name.contains('/') {
        let p = Path::new(name);
        if is_executable_file(p) {
            return Some(name.to_string());
        }
        return None;
    }
    for dir in path_var.split(':') {
        if dir.is_empty() {
            continue;
        }
        let candidate = Path::new(dir).join(name);
        if is_executable_file(&candidate) {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

fn is_executable_file(p: &Path) -> bool {
    let Ok(meta) = fs::metadata(p) else {
        return false;
    };
    meta.is_file() && (meta.permissions().mode() & 0o111 != 0)
}

pub fn first_line(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    match s.split_once('\n') {
        Some((line, _)) => line.trim().to_string(),
        None => s.to_string(),
    }
}

pub fn run_tool_within(
    limit: Duration,
    name: &str,
    args: &[String],
    custom_env: Option<Vec<(String, String)>>,
) -> (String, String, Option<String>) {
    let mut cmd = Command::new(name);
    cmd.args(args);
    if let Some(env_vars) = custom_env {
        cmd.env_clear();
        for (k, v) in env_vars {
            cmd.env(k, v);
        }
    } else {
        cmd.env("PATH", augmented_path());
    }
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            if e.kind() == std::io::ErrorKind::NotFound {
                return (
                    String::new(),
                    String::new(),
                    Some(format!(
                        "exec: {:?}: executable file not found in $PATH",
                        name
                    )),
                );
            }
            return (String::new(), String::new(), Some(e.to_string()));
        }
    };

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    let out_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = stdout_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let err_handle = thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = stderr_pipe {
            let _ = p.read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let pid = child.id() as i32;
    let (tx, rx) = mpsc::channel();
    let wait_handle = thread::spawn(move || {
        let st = child.wait();
        let _ = tx.send(st);
    });

    let err_opt = match rx.recv_timeout(limit) {
        Ok(Ok(status)) => {
            let _ = wait_handle.join();
            if status.success() {
                None
            } else {
                let code = status.code().unwrap_or(1);
                Some(format!("exit status {}", code))
            }
        }
        Ok(Err(e)) => {
            let _ = wait_handle.join();
            Some(e.to_string())
        }
        Err(_) => {
            unsafe {
                extern "C" {
                    fn kill(pid: i32, sig: i32) -> i32;
                }
                let _ = kill(pid, 9);
            }
            let _ = wait_handle.join();
            Some(format!("{}: no answer within {}s", name, limit.as_secs()))
        }
    };

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    (stdout, stderr, err_opt)
}

/// How long the first CPU window lasts, before `cpu.ready` turns true.
pub const CPU_BASELINE: Duration = Duration::from_secs(1);

/// Reads the kernel's cumulative CPU tick counters for the whole machine
/// (`host_statistics(HOST_CPU_LOAD_INFO)`): the numbers `top` itself differences.
/// A Mach call into libSystem, so no process is spawned and nothing is walked.
/// Shared Mach host port for the lifetime of the process (each `mach_host_self()`
/// adds a port reference).
#[cfg(target_os = "macos")]
fn mach_host_port() -> u32 {
    extern "C" {
        fn mach_host_self() -> u32;
    }
    static HOST: OnceLock<u32> = OnceLock::new();
    *HOST.get_or_init(|| unsafe { mach_host_self() })
}

#[cfg(target_os = "macos")]
pub fn read_cpu_ticks() -> Option<CpuTicks> {
    // <mach/host_info.h> and <mach/machine.h>.
    const HOST_CPU_LOAD_INFO: i32 = 3;
    const CPU_STATE_MAX: u32 = 4;
    const CPU_STATE_USER: usize = 0;
    const CPU_STATE_SYSTEM: usize = 1;
    const CPU_STATE_IDLE: usize = 2;
    const CPU_STATE_NICE: usize = 3;
    const KERN_SUCCESS: i32 = 0;

    extern "C" {
        fn host_statistics(host: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
    }

    let host = mach_host_port();

    let mut ticks = [0u32; CPU_STATE_MAX as usize];
    let mut count = CPU_STATE_MAX;
    // SAFETY: `ticks` holds CPU_STATE_MAX natural_t (u32) values, which is
    // host_cpu_load_info_data_t, and `count` tells the kernel that size.
    let kr = unsafe {
        host_statistics(
            host,
            HOST_CPU_LOAD_INFO,
            ticks.as_mut_ptr().cast::<i32>(),
            &mut count,
        )
    };
    if kr != KERN_SUCCESS || count != CPU_STATE_MAX {
        return None;
    }
    Some(CpuTicks {
        user: ticks[CPU_STATE_USER],
        system: ticks[CPU_STATE_SYSTEM],
        idle: ticks[CPU_STATE_IDLE],
        nice: ticks[CPU_STATE_NICE],
    })
}

/// Off macOS (the Linux CI runner) there are no Mach counters; CPU stays not ready.
#[cfg(not(target_os = "macos"))]
pub fn read_cpu_ticks() -> Option<CpuTicks> {
    None
}

/// Reads VM page statistics in-process via `host_statistics64(HOST_VM_INFO64)`.
/// Kernel `free_count` already includes `speculative_count`, so `free_count + inactive_count`
/// matches `vm_stat`'s `Pages free + Pages inactive + Pages speculative`.
#[cfg(target_os = "macos")]
pub fn read_memory_native(total_bytes: i64) -> Option<Memory> {
    // <mach/host_info.h> & <mach/vm_statistics.h> (arm64/x86_64 macOS ABI).
    const HOST_VM_INFO64: i32 = 4;
    const HOST_VM_INFO64_COUNT: u32 = 104;
    const KERN_SUCCESS: i32 = 0;
    const IDX_FREE: usize = 0;
    const IDX_ACTIVE: usize = 1;
    const IDX_INACTIVE: usize = 2;
    const IDX_WIRE: usize = 3;
    const IDX_COMPRESSED: usize = 32; // offset 128 / 4

    extern "C" {
        fn host_page_size(host: u32, page_size: *mut usize) -> i32;
        fn host_statistics64(host: u32, flavor: i32, info: *mut i32, count: *mut u32) -> i32;
    }

    let host = mach_host_port();
    let mut ps: usize = 0;
    if unsafe { host_page_size(host, &mut ps) } != KERN_SUCCESS || ps == 0 {
        return None;
    }
    let mut stats = [0u32; HOST_VM_INFO64_COUNT as usize];
    let mut count = HOST_VM_INFO64_COUNT;
    let kr = unsafe {
        host_statistics64(
            host,
            HOST_VM_INFO64,
            stats.as_mut_ptr().cast::<i32>(),
            &mut count,
        )
    };
    if kr != KERN_SUCCESS || (count as usize) <= IDX_COMPRESSED {
        return None;
    }

    let page_size = ps as i64;
    let active = (stats[IDX_ACTIVE] as i64) * page_size;
    let wired = (stats[IDX_WIRE] as i64) * page_size;
    let compressed = (stats[IDX_COMPRESSED] as i64) * page_size;
    let free = (stats[IDX_FREE] as i64) * page_size;
    let inactive = (stats[IDX_INACTIVE] as i64) * page_size;
    let used = active + wired + compressed;

    let mut m = Memory {
        ready: true,
        total_bytes,
        used_bytes: used,
        wired_bytes: wired,
        active_bytes: active,
        compressed_bytes: compressed,
        free_bytes: free + inactive,
        swap_used_bytes: 0,
        used_percent: 0.0,
        free_percent: 0,
    };
    if total_bytes > 0 {
        m.free_bytes = (total_bytes - used).max(0);
        m.used_percent = (used as f64 / total_bytes as f64) * 100.0;
    }
    Some(m)
}

#[cfg(target_os = "macos")]
extern "C" {
    fn sysctlbyname(
        name: *const std::ffi::c_char,
        oldp: *mut std::ffi::c_void,
        oldlenp: *mut usize,
        newp: *const std::ffi::c_void,
        newlen: usize,
    ) -> i32;
}

/// The kernel's free-memory percentage, `kern.memorystatus_level`: the number `memory_pressure`
/// prints and the one app memory warnings are based on. Readable without root.
#[cfg(target_os = "macos")]
pub fn read_memory_free_percent_native() -> Option<i32> {
    let name = CString::new("kern.memorystatus_level").ok()?;
    let mut v: i32 = 0;
    let mut len = std::mem::size_of::<i32>();
    let rc = unsafe {
        sysctlbyname(
            name.as_ptr(),
            (&mut v as *mut i32).cast::<std::ffi::c_void>(),
            &mut len,
            std::ptr::null(),
            0,
        )
    };
    (rc == 0 && len == std::mem::size_of::<i32>() && (0..=100).contains(&v)).then_some(v)
}

#[cfg(not(target_os = "macos"))]
pub fn read_memory_free_percent_native() -> Option<i32> {
    None
}

/// Swap in use, from `vm.swapusage` (`struct xsw_usage`). Readable without root.
#[cfg(target_os = "macos")]
pub fn read_swap_used_native() -> Option<i64> {
    #[repr(C)]
    #[derive(Default)]
    struct XswUsage {
        total: u64,
        avail: u64,
        used: u64,
        pagesize: u32,
        encrypted: i32,
    }
    let name = CString::new("vm.swapusage").ok()?;
    let mut v = XswUsage::default();
    let mut len = std::mem::size_of::<XswUsage>();
    let rc = unsafe {
        sysctlbyname(
            name.as_ptr(),
            (&mut v as *mut XswUsage).cast::<std::ffi::c_void>(),
            &mut len,
            std::ptr::null(),
            0,
        )
    };
    (rc == 0 && len >= 24).then(|| i64::try_from(v.used).unwrap_or(i64::MAX))
}

#[cfg(not(target_os = "macos"))]
pub fn read_swap_used_native() -> Option<i64> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn read_memory_native(_total_bytes: i64) -> Option<Memory> {
    None
}

/// Reads volume usage in-process via `statvfs` + `getattrlist(ATTR_VOL_SPACEUSED)` (matching
/// APFS `df -k` `Used` without forking `df`).
#[cfg(target_os = "macos")]
pub fn read_disk_native(mount: &str) -> Option<Disk> {
    #[repr(C)]
    #[derive(Default)]
    struct Statvfs {
        f_bsize: u64,
        f_frsize: u64,
        f_blocks: u32,
        f_bfree: u32,
        f_bavail: u32,
        f_files: u32,
        f_ffree: u32,
        f_favail: u32,
        f_fsid: u64,
        f_flag: u64,
        f_namemax: u64,
    }

    #[repr(C)]
    struct AttrList {
        bitmapcount: u16,
        reserved: u16,
        commonattr: u32,
        volattr: u32,
        dirattr: u32,
        fileattr: u32,
        forkattr: u32,
    }

    #[repr(C, packed)]
    #[derive(Default)]
    struct AttrSpaceUsed {
        length: u32,
        spaceused: u64,
    }

    const ATTR_BIT_MAP_COUNT: u16 = 5;
    const ATTR_VOL_INFO: u32 = 0x8000_0000;
    const ATTR_VOL_SPACEUSED: u32 = 0x0080_0000;

    extern "C" {
        fn statvfs(path: *const std::ffi::c_char, buf: *mut Statvfs) -> i32;
        fn getattrlist(
            path: *const std::ffi::c_char,
            attrList: *const AttrList,
            attrBuf: *mut std::ffi::c_void,
            attrBufSize: usize,
            options: u64,
        ) -> i32;
    }

    let c_mount = CString::new(mount).ok()?;
    let mut st = Statvfs::default();
    if unsafe { statvfs(c_mount.as_ptr(), &mut st) } != 0 {
        return None;
    }
    let fr = if st.f_frsize > 0 {
        st.f_frsize as i64
    } else {
        st.f_bsize as i64
    };
    if st.f_blocks == 0 || fr <= 0 {
        return None;
    }
    let total = (st.f_blocks as i64).saturating_mul(fr);
    let avail = (st.f_bavail as i64).saturating_mul(fr);

    let al = AttrList {
        bitmapcount: ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: ATTR_VOL_INFO | ATTR_VOL_SPACEUSED,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    let mut attrbuf = AttrSpaceUsed::default();
    let used = if unsafe {
        getattrlist(
            c_mount.as_ptr(),
            &al,
            (&mut attrbuf as *mut AttrSpaceUsed).cast::<std::ffi::c_void>(),
            std::mem::size_of::<AttrSpaceUsed>(),
            0,
        )
    } == 0
        && attrbuf.length >= 12
    {
        attrbuf.spaceused as i64
    } else {
        total.saturating_sub((st.f_bfree as i64).saturating_mul(fr))
    };

    let used_percent = if used + avail > 0 {
        (used as f64 / (used + avail) as f64) * 100.0
    } else {
        0.0
    };
    Some(Disk {
        ready: true,
        mount: mount.to_string(),
        total_bytes: total,
        used_bytes: used,
        avail_bytes: avail,
        used_percent,
    })
}

#[cfg(not(target_os = "macos"))]
pub fn read_disk_native(_mount: &str) -> Option<Disk> {
    None
}

/// Reads and caches `CTL_KERN / KERN_BOOTTIME` once per process.
#[cfg(target_os = "macos")]
pub fn read_boottime_native(now: Timestamp) -> Option<i64> {
    const CTL_KERN: i32 = 1;
    const KERN_BOOTTIME: i32 = 21;

    extern "C" {
        fn sysctl(
            name: *const i32,
            namelen: u32,
            oldp: *mut std::ffi::c_void,
            oldlenp: *mut usize,
            newp: *const std::ffi::c_void,
            newlen: usize,
        ) -> i32;
    }

    static BOOT_SEC: OnceLock<Option<i64>> = OnceLock::new();
    let boot_sec = (*BOOT_SEC.get_or_init(|| {
        let mib = [CTL_KERN, KERN_BOOTTIME];
        let mut tv = [0i64; 2];
        let mut len = std::mem::size_of_val(&tv);
        let rc = unsafe {
            sysctl(
                mib.as_ptr(),
                2,
                tv.as_mut_ptr().cast::<std::ffi::c_void>(),
                &mut len,
                std::ptr::null(),
                0,
            )
        };
        if rc == 0 && len >= std::mem::size_of::<i64>() && tv[0] > 0 {
            Some(tv[0])
        } else {
            None
        }
    }))?;
    let now_sec = now.unix_secs();
    if now_sec < boot_sec {
        return None;
    }
    Some(now_sec - boot_sec)
}

#[cfg(not(target_os = "macos"))]
pub fn read_boottime_native(_now: Timestamp) -> Option<i64> {
    None
}

/// Reads 1/5/15m load averages in-process via `getloadavg`.
#[cfg(target_os = "macos")]
pub fn read_load_avg_native() -> Option<(f64, f64, f64)> {
    extern "C" {
        fn getloadavg(loadavg: *mut f64, nelem: i32) -> i32;
    }
    let mut avg = [0.0f64; 3];
    let n = unsafe { getloadavg(avg.as_mut_ptr(), 3) };
    if n == 3 {
        Some((avg[0], avg[1], avg[2]))
    } else {
        None
    }
}

#[cfg(not(target_os = "macos"))]
pub fn read_load_avg_native() -> Option<(f64, f64, f64)> {
    None
}

/// Reads full 64-bit `(rx_bytes, tx_bytes)` for `iface` via `sysctl(IFMIB_IFDATA)`
/// (same counters `netstat -ibn` displays, avoiding 32-bit `if_data` wrap).
#[cfg(target_os = "macos")]
pub fn read_net_counters_native(iface: &str) -> Option<(u64, u64)> {
    if iface.is_empty() {
        return None;
    }
    const CTL_NET: i32 = 4;
    const PF_LINK: i32 = 18;
    const NETLINK_GENERIC: i32 = 0;
    const IFMIB_IFDATA: i32 = 2;
    const IFDATA_GENERAL: i32 = 1;
    const IFMIBDATA_SIZE: usize = 180;
    const OFF_IBYTES: usize = 116;
    const OFF_OBYTES: usize = 124;

    extern "C" {
        fn if_nametoindex(ifname: *const std::ffi::c_char) -> u32;
        fn sysctl(
            name: *const i32,
            namelen: u32,
            oldp: *mut std::ffi::c_void,
            oldlenp: *mut usize,
            newp: *const std::ffi::c_void,
            newlen: usize,
        ) -> i32;
    }

    let c_iface = CString::new(iface).ok()?;
    let idx = unsafe { if_nametoindex(c_iface.as_ptr()) };
    if idx == 0 {
        return None;
    }
    let mib = [
        CTL_NET,
        PF_LINK,
        NETLINK_GENERIC,
        IFMIB_IFDATA,
        idx as i32,
        IFDATA_GENERAL,
    ];
    let mut buf = [0u8; IFMIBDATA_SIZE];
    let mut len = buf.len();
    let rc = unsafe {
        sysctl(
            mib.as_ptr(),
            mib.len() as u32,
            buf.as_mut_ptr().cast::<std::ffi::c_void>(),
            &mut len,
            std::ptr::null(),
            0,
        )
    };
    if rc != 0 || len < OFF_OBYTES + 8 {
        return None;
    }
    let rx = u64::from_ne_bytes(buf[OFF_IBYTES..OFF_IBYTES + 8].try_into().ok()?);
    let tx = u64::from_ne_bytes(buf[OFF_OBYTES..OFF_OBYTES + 8].try_into().ok()?);
    Some((rx, tx))
}

#[cfg(not(target_os = "macos"))]
pub fn read_net_counters_native(_iface: &str) -> Option<(u64, u64)> {
    None
}

pub const WINDOWSERVER_PORT_LIMIT: u64 = 0x4aaaa;
pub const WINDOWSERVER_PORT_WARN: u64 = 150_000;
pub const WINDOWSERVER_PORT_CRIT: u64 = 250_000;
pub const WINDOWSERVER_PORT_RESET: u64 = 100_000;
pub const WINDOWSERVER_CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortAlertLevel {
    Normal,
    Warn,
    Crit,
}

pub fn parse_top_ports(out: &str) -> Option<u64> {
    let mut saw_header = false;
    for line in out.lines() {
        let trimmed = line.trim();
        if !saw_header {
            if trimmed.contains("#PORTS") {
                saw_header = true;
            }
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        let token = trimmed.split_whitespace().last()?;
        let cleaned = token.trim_end_matches(['+', '-']);
        return cleaned.parse::<u64>().ok();
    }
    None
}

pub fn next_port_alert(
    prev: PortAlertLevel,
    ports: u64,
) -> (PortAlertLevel, Option<PortAlertLevel>) {
    if ports >= WINDOWSERVER_PORT_CRIT {
        let fire = if prev != PortAlertLevel::Crit {
            Some(PortAlertLevel::Crit)
        } else {
            None
        };
        (PortAlertLevel::Crit, fire)
    } else if ports >= WINDOWSERVER_PORT_WARN {
        if prev == PortAlertLevel::Normal {
            (PortAlertLevel::Warn, Some(PortAlertLevel::Warn))
        } else {
            (prev, None)
        }
    } else if ports < WINDOWSERVER_PORT_RESET {
        (PortAlertLevel::Normal, None)
    } else {
        (prev, None)
    }
}

#[cfg(target_os = "macos")]
pub fn read_windowserver_ports() -> Option<u64> {
    let pgrep = run_cmd("pgrep", &["-x", "WindowServer"]).ok()?;
    let pid = pgrep
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && line.chars().all(|c| c.is_ascii_digit()))?;
    let out = run_cmd("top", &["-l", "1", "-pid", pid, "-stats", "pid,ports"]).ok()?;
    parse_top_ports(&out)
}

#[cfg(not(target_os = "macos"))]
pub fn read_windowserver_ports() -> Option<u64> {
    None
}

pub fn run_cmd(name: &str, args: &[&str]) -> Result<String, String> {
    run_cmd_within(CMD_TIMEOUT, name, args)
}

pub fn run_cmd_within(limit: Duration, name: &str, args: &[&str]) -> Result<String, String> {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    let (stdout, _, err) = run_tool_within(limit, name, &owned, None);
    match err {
        Some(e) => Err(e),
        None => Ok(stdout),
    }
}

pub fn run_tool(name: &str, args: &[&str]) -> (String, String, Option<String>) {
    let owned: Vec<String> = args.iter().map(|s| (*s).to_string()).collect();
    run_tool_within(TOOL_TIMEOUT, name, &owned, None)
}

pub fn tool_reason(name: &str, stderr: &str, err: &str) -> String {
    let line = first_line(stderr);
    if !line.is_empty() {
        return line;
    }
    if err.contains("executable file not found") {
        return format!("{} is not installed", name);
    }
    format!("{}: {}", name, err)
}

pub(crate) fn find_omlx_executable(path_var: &str, home: &Path, app_cli: &Path) -> Option<String> {
    if let Some(p) = find_executable_in_dirs("omlx", path_var) {
        return Some(p);
    }
    let home_bin = home.join(".omlx").join("bin").join("omlx");
    if is_executable_file(&home_bin) {
        return Some(home_bin.to_string_lossy().into_owned());
    }
    if is_executable_file(app_cli) {
        return Some(app_cli.to_string_lossy().into_owned());
    }
    None
}

fn find_tool_executable(name: &str) -> Option<String> {
    if name == "omlx" {
        let home = std::env::var("HOME").unwrap_or_default();
        return find_omlx_executable(
            &augmented_path(),
            Path::new(&home),
            Path::new(OMLX_APP_CLI_BINARY),
        );
    }
    find_executable_in_path(name)
}

pub fn tool_presence(names: &[&str]) -> Tools {
    tool_presence_with(names, find_tool_executable)
}

pub(crate) fn tool_presence_with(
    names: &[&str],
    mut lookup: impl FnMut(&str) -> Option<String>,
) -> Tools {
    let mut tools = BTreeMap::new();
    for &n in names {
        if n == "speaker" {
            let avail = Path::new(SPEAKER_BINARY).exists();
            tools.insert(
                n.to_string(),
                Tool {
                    available: avail,
                    path: SPEAKER_BINARY.to_string(),
                },
            );
            continue;
        }
        match lookup(n) {
            Some(p) => {
                let mut avail = true;
                if n == "xcodebuild" {
                    let (_, _, err) = run_tool_within(
                        Duration::from_secs(5),
                        &p,
                        &["-version".to_string()],
                        None,
                    );
                    avail = err.is_none();
                }
                tools.insert(
                    n.to_string(),
                    Tool {
                        available: avail,
                        path: p,
                    },
                );
            }
            None => {
                tools.insert(
                    n.to_string(),
                    Tool {
                        available: false,
                        path: String::new(),
                    },
                );
            }
        }
    }
    Tools { tools }
}

pub fn split_repos(csv: &str) -> Vec<String> {
    let mut out = Vec::new();
    for r in csv.split(',') {
        let trimmed = r.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
    }
    out
}

pub fn read_tail(path: &Path, n: usize) -> String {
    let Ok(mut fh) = File::open(path) else {
        return String::new();
    };
    let Ok(meta) = fh.metadata() else {
        return String::new();
    };
    let len = meta.len();
    if len > n as u64 {
        if fh.seek(SeekFrom::End(-(n as i64))).is_err() {
            return String::new();
        }
    }
    let mut buf = Vec::new();
    if fh.take(n as u64).read_to_end(&mut buf).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&buf).into_owned()
}

pub fn gh_search_argv(author: &str) -> Vec<String> {
    vec![
        "search".to_string(),
        "prs".to_string(),
        "--author".to_string(),
        author.to_string(),
        "--state".to_string(),
        "open".to_string(),
        "--json".to_string(),
        "number,repository,title,url,updatedAt".to_string(),
        "--limit".to_string(),
        "20".to_string(),
    ]
}

pub fn gh_search_repo_argv(repo: &str) -> Vec<String> {
    vec![
        "search".to_string(),
        "prs".to_string(),
        "--repo".to_string(),
        repo.to_string(),
        "--state".to_string(),
        "open".to_string(),
        "--json".to_string(),
        "number,repository,title,url,updatedAt".to_string(),
        "--limit".to_string(),
        "20".to_string(),
    ]
}

pub fn gh_view_argv(repo: &str, number: i32) -> Vec<String> {
    vec![
        "pr".to_string(),
        "view".to_string(),
        number.to_string(),
        "--repo".to_string(),
        repo.to_string(),
        "--json".to_string(),
        "isDraft,headRefName,baseRefName,mergeStateStatus,reviewDecision,statusCheckRollup,autoMergeRequest,author".to_string(),
    ]
}

pub fn pr_action_argv(action: &str, repo: &str, number: i32) -> Result<Vec<String>, String> {
    let n = number.to_string();
    match action {
        "approve" => Ok(vec![
            "pr".to_string(),
            "review".to_string(),
            n,
            "--repo".to_string(),
            repo.to_string(),
            "--approve".to_string(),
        ]),
        "merge" => Ok(vec![
            "pr".to_string(),
            "merge".to_string(),
            n,
            "--repo".to_string(),
            repo.to_string(),
            "--merge".to_string(),
        ]),
        "auto_merge" => Ok(vec![
            "pr".to_string(),
            "merge".to_string(),
            n,
            "--repo".to_string(),
            repo.to_string(),
            "--auto".to_string(),
            "--merge".to_string(),
        ]),
        "ready" => Ok(vec![
            "pr".to_string(),
            "ready".to_string(),
            n,
            "--repo".to_string(),
            repo.to_string(),
        ]),
        other => Err(format!(
            "unknown action {:?} (want approve, merge, auto_merge or ready)",
            other
        )),
    }
}

pub fn kubectl_args(kubeconfig: &str, kube_context: &str, rest: &[&str]) -> Vec<String> {
    let mut args = Vec::new();
    if !kubeconfig.is_empty() {
        args.push("--kubeconfig".to_string());
        args.push(kubeconfig.to_string());
    }
    if !kube_context.is_empty() {
        args.push("--context".to_string());
        args.push(kube_context.to_string());
    }
    for &r in rest {
        args.push(r.to_string());
    }
    args
}

pub fn argo_sync_argv(
    kubeconfig: &str,
    kube_context: &str,
    namespace: &str,
    name: &str,
) -> Vec<String> {
    kubectl_args(
        kubeconfig,
        kube_context,
        &[
            "-n",
            namespace,
            "patch",
            "application",
            name,
            "--type",
            "merge",
            "-p",
            r#"{"operation":{"initiatedBy":{"username":"vitruvian-remote"},"sync":{}}}"#,
        ],
    )
}

pub fn resume_argv(session_id: &str, prompt: &str) -> Vec<String> {
    vec![
        "claude".to_string(),
        "--resume".to_string(),
        session_id.to_string(),
        "-p".to_string(),
        prompt.to_string(),
        "--output-format".to_string(),
        "text".to_string(),
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScreenRegion {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl ScreenRegion {
    pub fn full(&self) -> bool {
        self.w == 0.0
            || self.h == 0.0
            || (self.x <= 0.0 && self.y <= 0.0 && self.w >= 1.0 && self.h >= 1.0)
    }
}

pub fn parse_screen_region(q: &HashMap<String, String>) -> Result<ScreenRegion, String> {
    let raw = [
        q.get("x").map(|s| s.as_str()).unwrap_or(""),
        q.get("y").map(|s| s.as_str()).unwrap_or(""),
        q.get("w").map(|s| s.as_str()).unwrap_or(""),
        q.get("h").map(|s| s.as_str()).unwrap_or(""),
    ];
    let given = raw.iter().filter(|v| !v.is_empty()).count();
    if given == 0 {
        return Ok(ScreenRegion::default());
    }
    if given != 4 {
        return Err("x, y, w and h must all be given, as fractions of the display".to_string());
    }
    let mut f = [0.0f64; 4];
    for (i, v) in raw.iter().enumerate() {
        let Ok(n) = v.parse::<f64>() else {
            return Err("x, y, w and h must be numbers between 0 and 1".to_string());
        };
        if !n.is_finite() {
            return Err("x, y, w and h must be numbers between 0 and 1".to_string());
        }
        f[i] = n;
    }
    let r = ScreenRegion {
        x: f[0],
        y: f[1],
        w: f[2],
        h: f[3],
    };
    if r.w < MIN_SCREEN_FRACTION
        || r.h < MIN_SCREEN_FRACTION
        || r.w > 1.0
        || r.h > 1.0
        || r.x < 0.0
        || r.y < 0.0
        || r.x + r.w > 1.0001
        || r.y + r.h > 1.0001
    {
        return Err(format!(
            "the region must lie inside the display and be at least {} of it each way",
            MIN_SCREEN_FRACTION
        ));
    }
    Ok(r)
}

pub fn crop_box(pw: i32, ph: i32, r: ScreenRegion) -> (i32, i32, i32, i32) {
    let mut x = (r.x * (pw as f64)).round() as i32;
    let mut y = (r.y * (ph as f64)).round() as i32;
    let mut w = (r.w * (pw as f64)).round() as i32;
    let mut h = (r.h * (ph as f64)).round() as i32;
    if w < 1 {
        w = 1;
    }
    if h < 1 {
        h = 1;
    }
    if x + w > pw {
        x = pw - w;
    }
    if y + h > ph {
        y = ph - h;
    }
    if x < 0 {
        x = 0;
    }
    if y < 0 {
        y = 0;
    }
    (x, y, w, h)
}

pub fn parse_sips_pixels(out: &str) -> (i32, i32) {
    let mut w = 0;
    let mut h = 0;
    for line in out.lines() {
        let Some((k, v)) = line.trim().split_once(':') else {
            continue;
        };
        let Ok(n) = v.trim().parse::<i32>() else {
            continue;
        };
        match k.trim() {
            "pixelWidth" => w = n,
            "pixelHeight" => h = n,
            _ => {}
        }
    }
    (w, h)
}

pub fn is_screen_denied(stderr: &str) -> bool {
    let s = stderr.to_ascii_lowercase();
    s.contains("could not create image")
        || s.contains("not authorized")
        || s.contains("screen recording")
}

pub fn screenshot_jpeg(width: i32, region: ScreenRegion) -> Result<Vec<u8>, String> {
    let width = width.clamp(MIN_SCREEN_WIDTH, MAX_SCREEN_WIDTH);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "vitruvian-remote-screen-{}-{}",
        std::process::id(),
        nanos
    ));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join("screen.jpg");
    let path_str = path.to_string_lossy().into_owned();

    let result = (|| -> Result<Vec<u8>, String> {
        let (_, stderr, err) = run_tool_within(
            Duration::from_secs(15),
            "screencapture",
            &[
                "-x".to_string(),
                "-t".to_string(),
                "jpg".to_string(),
                path_str.clone(),
            ],
            None,
        );
        if let Some(e) = err {
            if is_screen_denied(&stderr) {
                return Err(ERR_SCREEN_RECORDING_DENIED.to_string());
            }
            let msg = first_line(&stderr);
            return Err(format!(
                "screencapture: {}",
                if msg.is_empty() { e } else { msg }
            ));
        }
        let Ok(meta) = fs::metadata(&path) else {
            return Err(ERR_SCREEN_RECORDING_DENIED.to_string());
        };
        if meta.len() == 0 {
            return Err(ERR_SCREEN_RECORDING_DENIED.to_string());
        }

        if !region.full() {
            let (out, stderr, err) = run_tool_within(
                Duration::from_secs(15),
                "sips",
                &[
                    "-g".to_string(),
                    "pixelWidth".to_string(),
                    "-g".to_string(),
                    "pixelHeight".to_string(),
                    path_str.clone(),
                ],
                None,
            );
            if let Some(e) = err {
                let msg = first_line(&stderr);
                return Err(format!("sips: {}", if msg.is_empty() { e } else { msg }));
            }
            let (pw, ph) = parse_sips_pixels(&out);
            if pw == 0 || ph == 0 {
                return Err("sips: could not read the capture's pixel size".to_string());
            }
            let (x, y, cw, ch) = crop_box(pw, ph, region);
            let (_, stderr, err) = run_tool_within(
                Duration::from_secs(15),
                "sips",
                &[
                    "--cropOffset".to_string(),
                    y.to_string(),
                    x.to_string(),
                    "-c".to_string(),
                    ch.to_string(),
                    cw.to_string(),
                    path_str.clone(),
                ],
                None,
            );
            if let Some(e) = err {
                let msg = first_line(&stderr);
                return Err(format!("sips: {}", if msg.is_empty() { e } else { msg }));
            }
        }

        let (_, stderr, err) = run_tool_within(
            Duration::from_secs(15),
            "sips",
            &[
                "--resampleWidth".to_string(),
                width.to_string(),
                path_str.clone(),
            ],
            None,
        );
        if let Some(e) = err {
            let msg = first_line(&stderr);
            return Err(format!("sips: {}", if msg.is_empty() { e } else { msg }));
        }
        fs::read(&path).map_err(|e| e.to_string())
    })();

    let _ = fs::remove_dir_all(&dir);
    result
}

pub const TOOLS_ACTIVE_INTERVAL: Duration = Duration::from_secs(10);
pub const TOOLS_IDLE_INTERVAL: Duration = Duration::from_secs(60);
pub const CLIENT_ACTIVE_WINDOW: Duration = Duration::from_secs(60);
pub const TOOLS_MIN_GAP: Duration = Duration::from_secs(5);
pub const SLOW_FAST_ACTIVE_INTERVAL: Duration = Duration::from_secs(10);
pub const SLOW_FAST_IDLE_INTERVAL: Duration = Duration::from_secs(30);

struct ClientWakeState {
    last_query: Option<Instant>,
    seq: u64,
}

struct FastCliCache {
    last_refresh: Option<Instant>,
    battery: Battery,
    thermal: Thermal,
    default_iface: String,
}

struct SamplerState {
    snap: Snapshot,
    host: Host,
    processes: Processes,
    vms: VMs,
    container: Containers,
    k8s: K8s,
    audio: Audio,
    sessions: Sessions,
    ollama: Ollama,
    omlx: Omlx,
    tools: Tools,
    antigravity: Antigravity,
    claude: ClaudeSessions,
    prs: PRs,
    argo: ArgoApps,
    prev_session_state: HashMap<String, String>,
    prev_pr_verdict: HashMap<String, String>,
    prev_net: Network,
    prev_at: Timestamp,
}

pub struct Sampler {
    state: RwLock<SamplerState>,
    notifier: Arc<Notifier>,
    gh_extra_repos: Vec<String>,
    interval: Duration,
    kubeconfig: String,
    kube_context: String,
    client_wake_lock: Mutex<ClientWakeState>,
    client_wake_cv: Arc<Condvar>,
    fast_cli_cache: Mutex<FastCliCache>,
}

impl Sampler {
    pub fn new(
        interval: Duration,
        kubeconfig: impl Into<String>,
        kube_context: impl Into<String>,
        gh_extra_repos: Vec<String>,
        notifier: Option<Arc<Notifier>>,
    ) -> Arc<Self> {
        let kubeconfig = kubeconfig.into();
        let kube_context = kube_context.into();
        let not_yet = "sampling";
        let kube_reason = if kube_context.is_empty() {
            NOT_CONFIGURED_KUBE
        } else {
            not_yet
        };
        let notifier = notifier.unwrap_or_else(|| Arc::new(Notifier::new("", "", "")));
        Arc::new(Self {
            state: RwLock::new(SamplerState {
                snap: Snapshot::default(),
                host: Host::default(),
                processes: Processes {
                    sampled_at: Timestamp::ZERO,
                    processes: Vec::new(),
                },
                vms: VMs {
                    available: false,
                    reason: not_yet.to_string(),
                    vms: Vec::new(),
                },
                container: Containers {
                    available: false,
                    runtime: String::new(),
                    reason: not_yet.to_string(),
                    containers: Vec::new(),
                },
                k8s: K8s {
                    available: false,
                    context: kube_context.clone(),
                    reason: kube_reason.to_string(),
                    nodes: Vec::new(),
                },
                audio: Audio::default(),
                sessions: Sessions {
                    running_processes: 0,
                    sessions: Vec::new(),
                },
                ollama: Ollama::default(),
                omlx: Omlx::default(),
                tools: Tools::default(),
                antigravity: Antigravity::default(),
                claude: ClaudeSessions {
                    running: 0,
                    sessions: Vec::new(),
                },
                prs: PRs {
                    available: false,
                    reason: not_yet.to_string(),
                    sampled_at: Timestamp::ZERO,
                    prs: Vec::new(),
                },
                argo: ArgoApps {
                    available: false,
                    reason: kube_reason.to_string(),
                    apps: Vec::new(),
                },
                prev_session_state: HashMap::new(),
                prev_pr_verdict: HashMap::new(),
                prev_net: Network::default(),
                prev_at: Timestamp::ZERO,
            }),
            notifier,
            gh_extra_repos,
            interval,
            kubeconfig,
            kube_context,
            client_wake_lock: Mutex::new(ClientWakeState {
                last_query: None,
                seq: 0,
            }),
            client_wake_cv: Arc::new(Condvar::new()),
            fast_cli_cache: Mutex::new(FastCliCache {
                last_refresh: None,
                battery: Battery::default(),
                thermal: Thermal::default(),
                default_iface: String::new(),
            }),
        })
    }

    /// Notes an HTTP client request on a `/v1/*` data endpoint so `tools_loop`
    /// wakes promptly when cold and polls at active cadence while a client is reading.
    pub fn note_client_activity(&self) {
        if let Ok(mut guard) = self.client_wake_lock.lock() {
            guard.last_query = Some(Instant::now());
            guard.seq = guard.seq.wrapping_add(1);
            self.client_wake_cv.notify_all();
        }
    }

    pub fn has_recent_client_activity(&self, window: Duration) -> bool {
        self.client_wake_lock
            .lock()
            .ok()
            .and_then(|g| g.last_query)
            .is_some_and(|t| t.elapsed() < window)
    }

    fn client_wake_seq(&self) -> u64 {
        self.client_wake_lock.lock().map(|g| g.seq).unwrap_or(0)
    }

    /// Adaptive sleep for `tools_loop`: 60s when idle, 10s when active, waking
    /// immediately on client query (debounced by `TOOLS_MIN_GAP`) or cancellation.
    fn wait_tools_interval(
        &self,
        cancel: &CancelToken,
        seq_at_start: u64,
        last_run_done: Instant,
    ) -> bool {
        let Ok(mut guard) = self.client_wake_lock.lock() else {
            return true;
        };
        let min_next = last_run_done + TOOLS_MIN_GAP;
        loop {
            if cancel.is_cancelled() {
                return true;
            }
            let now = Instant::now();
            if guard.seq != seq_at_start {
                if now >= min_next {
                    return false;
                }
                let rem = min_next.saturating_duration_since(now);
                let Ok((next, _)) = self.client_wake_cv.wait_timeout(guard, rem) else {
                    return true;
                };
                guard = next;
                continue;
            }
            let poll_interval = if guard
                .last_query
                .is_some_and(|t| now.saturating_duration_since(t) < CLIENT_ACTIVE_WINDOW)
            {
                TOOLS_ACTIVE_INTERVAL
            } else {
                TOOLS_IDLE_INTERVAL
            };
            let deadline = last_run_done + poll_interval;
            if now >= deadline {
                return false;
            }
            let rem = deadline.saturating_duration_since(now);
            let Ok((next, _)) = self.client_wake_cv.wait_timeout(guard, rem) else {
                return true;
            };
            guard = next;
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state.read().unwrap().snap.clone()
    }

    pub fn set_snapshot(&self, snap: Snapshot) {
        self.state.write().unwrap().snap = snap;
    }

    pub fn host(&self) -> Host {
        self.state.read().unwrap().host.clone()
    }

    pub fn set_host(&self, host: Host) {
        self.state.write().unwrap().host = host;
    }

    pub fn processes(&self) -> Processes {
        self.state.read().unwrap().processes.clone()
    }

    pub fn tools(&self) -> Tools {
        self.state.read().unwrap().tools.clone()
    }

    pub fn antigravity(&self) -> Antigravity {
        self.state.read().unwrap().antigravity.clone()
    }

    pub fn ollama(&self) -> Ollama {
        self.state.read().unwrap().ollama.clone()
    }

    pub fn omlx(&self) -> Omlx {
        self.state.read().unwrap().omlx.clone()
    }

    pub fn set_omlx(&self, o: Omlx) {
        self.state.write().unwrap().omlx = o;
    }

    pub fn vms(&self) -> VMs {
        self.state.read().unwrap().vms.clone()
    }

    pub fn containers(&self) -> Containers {
        self.state.read().unwrap().container.clone()
    }

    pub fn k8s(&self) -> K8s {
        self.state.read().unwrap().k8s.clone()
    }

    pub fn audio(&self) -> Audio {
        self.state.read().unwrap().audio.clone()
    }

    pub fn set_audio(&self, a: Audio) {
        self.state.write().unwrap().audio = a;
    }

    pub fn sessions(&self) -> Sessions {
        self.state.read().unwrap().sessions.clone()
    }

    pub fn claude_sessions(&self) -> ClaudeSessions {
        self.state.read().unwrap().claude.clone()
    }

    pub fn set_claude_sessions(&self, c: ClaudeSessions) {
        self.state.write().unwrap().claude = c;
    }

    pub fn prs(&self) -> PRs {
        self.state.read().unwrap().prs.clone()
    }

    pub fn set_prs(&self, p: PRs) {
        self.state.write().unwrap().prs = p;
    }

    pub fn argocd(&self) -> ArgoApps {
        self.state.read().unwrap().argo.clone()
    }

    pub fn set_argocd(&self, a: ArgoApps) {
        self.state.write().unwrap().argo = a;
    }

    pub fn notifier(&self) -> &Arc<Notifier> {
        &self.notifier
    }

    pub fn kubeconfig(&self) -> &str {
        &self.kubeconfig
    }

    pub fn kube_context(&self) -> &str {
        &self.kube_context
    }

    pub fn notify_session_transitions(&self, sessions: &ClaudeSessions) {
        if !self.notifier.configured() {
            return;
        }
        let prev = {
            let mut st = self.state.write().unwrap();
            let mut next = HashMap::with_capacity(sessions.sessions.len());
            for sess in &sessions.sessions {
                next.insert(sess.session_id.clone(), sess.state.clone());
            }
            std::mem::replace(&mut st.prev_session_state, next)
        };

        for sess in &sessions.sessions {
            let was = prev.get(&sess.session_id).map(|s| s.as_str()).unwrap_or("");
            if was == sess.state {
                continue;
            }
            let project = Path::new(&sess.project)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&sess.project);
            match sess.state.as_str() {
                STATE_WAITING_FOR_PERMISSION => {
                    let _ = self.notifier.send(&Notification {
                        kind: crate::notify::KIND_WAITING.to_string(),
                        key: format!("claude:{}:permission", sess.session_id),
                        title: "Claude Code may be waiting".to_string(),
                        body: format!("{} · {} · no result for 90 s", project, sess.last_tool),
                        priority: "high".to_string(),
                        tags: "raised_hand".to_string(),
                        click: "vitruvian-remote://sessions".to_string(),
                    });
                }
                STATE_IDLE => {
                    if was != STATE_WORKING {
                        continue;
                    }
                    let _ = self.notifier.send(&Notification {
                        kind: crate::notify::KIND_TURNS.to_string(),
                        key: format!("claude:{}:idle", sess.session_id),
                        title: "Claude Code finished a turn".to_string(),
                        body: format!("{} · {}", project, trim_runes(&sess.last_text, 120)),
                        priority: "default".to_string(),
                        tags: "white_check_mark".to_string(),
                        click: "vitruvian-remote://sessions".to_string(),
                    });
                }
                _ => {}
            }
        }
    }

    pub fn notify_pr_transitions(&self, prs: &PRs) {
        if !self.notifier.configured() || !prs.available {
            return;
        }
        let prev = {
            let mut st = self.state.write().unwrap();
            let mut next = HashMap::with_capacity(prs.prs.len());
            for pr in &prs.prs {
                next.insert(
                    format!("{}#{}", pr.repo, pr.number),
                    pr_checks_verdict(&pr.checks).to_string(),
                );
            }
            std::mem::replace(&mut st.prev_pr_verdict, next)
        };

        for pr in &prs.prs {
            let id = format!("{}#{}", pr.repo, pr.number);
            let verdict = pr_checks_verdict(&pr.checks);
            if verdict.is_empty() {
                continue;
            }
            let Some(was) = prev.get(&id) else {
                continue;
            };
            if was == verdict {
                continue;
            }
            let (title, tag, prio) = if verdict == "red" {
                (format!("PR #{} checks failed", pr.number), "x", "high")
            } else {
                (
                    format!("PR #{} checks green", pr.number),
                    "white_check_mark",
                    "default",
                )
            };
            let _ = self.notifier.send(&Notification {
                kind: crate::notify::KIND_PRS.to_string(),
                key: format!("pr:{}:{}", id, verdict),
                title,
                body: pr.title.clone(),
                priority: prio.to_string(),
                tags: tag.to_string(),
                click: "vitruvian-remote://prs".to_string(),
            });
        }
    }

    pub fn run(self: &Arc<Self>, cancel: CancelToken) {
        self.read_host();

        let s_cpu = Arc::clone(self);
        let c_cpu = cancel.clone();
        thread::spawn(move || s_cpu.cpu_loop(c_cpu));

        let s_tools = Arc::clone(self);
        let c_tools = cancel.clone();
        thread::spawn(move || s_tools.tools_loop(c_tools));

        let s_agy = Arc::clone(self);
        let c_agy = cancel.clone();
        thread::spawn(move || s_agy.agy_loop(c_agy));

        let s_claude = Arc::clone(self);
        let c_claude = cancel.clone();
        thread::spawn(move || s_claude.claude_loop(c_claude));

        let s_prs = Arc::clone(self);
        let c_prs = cancel.clone();
        thread::spawn(move || s_prs.prs_loop(c_prs));

        let s_ws = Arc::clone(self);
        let c_ws = cancel.clone();
        thread::spawn(move || s_ws.windowserver_loop(c_ws));

        let notifier = Arc::clone(&self.notifier);
        let hostname = self.host().hostname;
        thread::spawn(move || {
            let _ = notifier.send(&Notification {
                kind: crate::notify::KIND_MAC.to_string(),
                key: "agent:start".to_string(),
                title: "Agent online".to_string(),
                body: hostname,
                priority: "low".to_string(),
                tags: "computer".to_string(),
                click: "vitruvian-remote://mac".to_string(),
            });
        });

        self.fast_loop(cancel);
    }

    /// Samples CPU usage from the kernel's tick counters, in-process. It used
    /// to run `top -l 2 -n 0 -s 1` every tick, which walks every process on the
    /// Mac and cost about two CPU-seconds a run, charged to `top`.
    fn cpu_loop(&self, cancel: CancelToken) {
        let Some(mut prev) = read_cpu_ticks() else {
            agent_log("cpu: host_statistics unavailable; cpu stays not ready");
            return;
        };
        // The first window is short so `cpu.ready` turns true about a second
        // after start, as it did with `top -s 1`; later windows are one interval.
        let mut wait = CPU_BASELINE;
        while !cancel.wait_timeout(wait) {
            wait = self.interval;
            let Some(cur) = read_cpu_ticks() else {
                continue;
            };
            if let Some((u, s, i)) = cpu_percent_from_ticks(prev, cur) {
                let mut st = self.state.write().unwrap();
                st.snap.cpu.ready = true;
                st.snap.cpu.user_percent = u;
                st.snap.cpu.sys_percent = s;
                st.snap.cpu.idle_percent = i;
                st.snap.cpu.busy_percent = u + s;
            }
            prev = cur;
        }
    }

    fn fast_loop(&self, cancel: CancelToken) {
        while !cancel.is_cancelled() {
            self.read_fast();
            if cancel.wait_timeout(self.interval) {
                break;
            }
        }
    }

    fn tools_loop(&self, cancel: CancelToken) {
        cancel.register_wake_condvar(Arc::clone(&self.client_wake_cv));
        while !cancel.is_cancelled() {
            let seq_at_start = self.client_wake_seq();
            self.read_tools();
            let done = Instant::now();
            if self.wait_tools_interval(&cancel, seq_at_start, done) {
                break;
            }
        }
    }

    fn windowserver_loop(&self, cancel: CancelToken) {
        let mut level = PortAlertLevel::Normal;
        while !cancel.is_cancelled() {
            if let Some(ports) = read_windowserver_ports() {
                let (next, alert) = next_port_alert(level, ports);
                level = next;
                if let Some(kind) = alert {
                    let pct = (ports * 100) / WINDOWSERVER_PORT_LIMIT;
                    let (key, title, body, priority, tags) = match kind {
                        PortAlertLevel::Warn => (
                            "windowserver:ports:warn",
                            "WindowServer Mach ports high",
                            format!(
                                "WindowServer is using {ports} of {WINDOWSERVER_PORT_LIMIT} Mach ports ({pct}%). Save your work or log out cleanly before macOS kills WindowServer."
                            ),
                            "high",
                            "warning",
                        ),
                        PortAlertLevel::Crit => (
                            "windowserver:ports:crit",
                            "WindowServer near crash limit",
                            format!(
                                "WindowServer is using {ports} of {WINDOWSERVER_PORT_LIMIT} Mach ports ({pct}%) and is close to the kernel kill limit. Save work and log out/in now."
                            ),
                            "urgent",
                            "rotating_light",
                        ),
                        PortAlertLevel::Normal => unreachable!(),
                    };
                    let _ = self.notifier.send(&Notification {
                        kind: String::new(), // crash warning is never switched off by KIND_MAC default
                        key: key.to_string(),
                        title: title.to_string(),
                        body,
                        priority: priority.to_string(),
                        tags: tags.to_string(),
                        click: "vitruvian-remote://mac".to_string(),
                    });
                }
            }
            if cancel.wait_timeout(WINDOWSERVER_CHECK_INTERVAL) {
                break;
            }
        }
    }

    fn agy_loop(&self, cancel: CancelToken) {
        while !cancel.is_cancelled() {
            let ag = self.read_antigravity();
            self.state.write().unwrap().antigravity = ag;
            if cancel.wait_timeout(Duration::from_secs(10 * 60)) {
                break;
            }
        }
    }

    fn claude_loop(&self, cancel: CancelToken) {
        let mut cache = HashMap::new();
        while !cancel.is_cancelled() {
            let sessions = self.read_claude_sessions_cached(&mut cache);
            self.state.write().unwrap().claude = sessions.clone();
            self.notify_session_transitions(&sessions);
            if cancel.wait_timeout(Duration::from_secs(5)) {
                break;
            }
        }
    }

    fn prs_loop(&self, cancel: CancelToken) {
        while !cancel.is_cancelled() {
            let prs = self.read_prs();
            self.state.write().unwrap().prs = prs.clone();
            self.notify_pr_transitions(&prs);
            if cancel.wait_timeout(Duration::from_secs(60)) {
                break;
            }
        }
    }

    pub fn read_host(&self) {
        let mut h = Host::default();
        let get = |key: &str| -> String {
            run_cmd("sysctl", &["-n", key])
                .map(|s| s.trim().to_string())
                .unwrap_or_default()
        };
        h.chip = get("machdep.cpu.brand_string");
        h.cores = get("hw.ncpu").parse::<i32>().unwrap_or(0);
        h.memory_bytes = get("hw.memsize").parse::<i64>().unwrap_or(0);
        if let Ok(out) = run_cmd("sw_vers", &["-productVersion"]) {
            h.os_version = out.trim().to_string();
        }
        if let Ok(out) = run_cmd("hostname", &["-s"]) {
            h.hostname = out.trim().to_string();
        }
        if let Ok(out) = run_cmd("ifconfig", &["en0"]) {
            if let Ok(mac) = parse_ether(&out) {
                h.mac_address = mac;
            }
        }
        if let Ok(out) = run_cmd("pmset", &["-g"]) {
            h.wake_on_lan = parse_womp(&out);
        }
        self.state.write().unwrap().host = h;
    }

    fn read_fast(&self) {
        let now = Timestamp::now();
        let mut next = Snapshot::default();
        let mem_bytes = self.state.read().unwrap().host.memory_bytes;

        if let Some(mem) = read_memory_native(mem_bytes) {
            next.memory = mem;
        } else if let Ok(out) = run_cmd("vm_stat", &[]) {
            next.memory = parse_vm_stat(&out, mem_bytes);
        }
        if let Some(free) = read_memory_free_percent_native().or_else(|| {
            run_cmd("sysctl", &["-n", "kern.memorystatus_level"])
                .ok()
                .and_then(|out| out.trim().parse::<i32>().ok())
        }) {
            next.memory.free_percent = free;
        }
        if let Some(swap) = read_swap_used_native().or_else(|| {
            run_cmd("sysctl", &["-n", "vm.swapusage"])
                .ok()
                .and_then(|out| parse_swapusage(&out))
        }) {
            next.memory.swap_used_bytes = swap;
        }

        let disk_mount = if Path::new(DATA_VOLUME).exists() {
            DATA_VOLUME
        } else {
            "/"
        };
        if let Some(disk) = read_disk_native(disk_mount) {
            next.disk = disk;
        } else if let Ok(out) = run_cmd("df", &["-k", disk_mount]) {
            next.disk = parse_df(&out);
        }

        if let Some(up) = read_boottime_native(now) {
            next.uptime_seconds = up;
        } else if let Ok(out) = run_cmd("sysctl", &["-n", "kern.boottime"]) {
            if let Some(up) = parse_boottime(&out, now) {
                next.uptime_seconds = up;
            }
        }

        // Battery (`ioreg`), thermal (`pmset`), and default route interface (`route`)
        // change slowly and require subprocesses; throttle them to 30s idle / 10s active.
        let slow_interval = if self.has_recent_client_activity(CLIENT_ACTIVE_WINDOW) {
            SLOW_FAST_ACTIVE_INTERVAL
        } else {
            SLOW_FAST_IDLE_INTERVAL
        };
        let cached = {
            let cache = self.fast_cli_cache.lock().unwrap();
            let due = cache
                .last_refresh
                .map_or(true, |t| t.elapsed() >= slow_interval);
            if !due {
                Some((
                    cache.battery.clone(),
                    cache.thermal.clone(),
                    cache.default_iface.clone(),
                ))
            } else {
                None
            }
        };
        let (battery, thermal, iface) = if let Some(cached) = cached {
            cached
        } else {
            let batt = if let Ok(out) =
                run_cmd("ioreg", &["-r", "-c", "AppleSmartBattery", "-d", "1"])
            {
                let mut b = parse_battery(&out);
                if b.present && b.temperature_c.is_none() {
                    if let Ok(full) = run_cmd("ioreg", &["-r", "-c", "AppleSmartBattery", "-l"]) {
                        if let Some(t) = parse_nested_battery_temperature(&full) {
                            b.temperature_c = Some(t);
                        }
                    }
                }
                b
            } else {
                Battery::default()
            };
            let therm = if let Ok(out) = run_cmd("pmset", &["-g", "therm"]) {
                parse_therm(&out)
            } else {
                Thermal::default()
            };
            let iface = run_cmd("route", &["-n", "get", "default"])
                .ok()
                .map(|out| parse_default_interface(&out))
                .unwrap_or_default();
            let mut cache = self.fast_cli_cache.lock().unwrap();
            cache.last_refresh = Some(Instant::now());
            cache.battery = batt.clone();
            cache.thermal = therm.clone();
            cache.default_iface = iface.clone();
            (batt, therm, iface)
        };
        next.battery = battery;
        next.thermal = thermal;

        if !iface.is_empty() {
            let counters = read_net_counters_native(&iface).or_else(|| {
                run_cmd("netstat", &["-ibn"])
                    .ok()
                    .and_then(|out| parse_netstat(&out, &iface))
            });
            if let Some((rx, tx)) = counters {
                let mut n = Network {
                    ready: true,
                    interface: iface.clone(),
                    rx_bytes: rx,
                    tx_bytes: tx,
                    rx_bytes_per_sec: 0.0,
                    tx_bytes_per_sec: 0.0,
                };
                let mut st = self.state.write().unwrap();
                if st.prev_net.interface == iface && !st.prev_at.is_zero() {
                    let dt = now.duration_since(st.prev_at).as_secs_f64();
                    if dt > 0.0
                        && n.rx_bytes >= st.prev_net.rx_bytes
                        && n.tx_bytes >= st.prev_net.tx_bytes
                    {
                        n.rx_bytes_per_sec = ((n.rx_bytes - st.prev_net.rx_bytes) as f64) / dt;
                        n.tx_bytes_per_sec = ((n.tx_bytes - st.prev_net.tx_bytes) as f64) / dt;
                    }
                }
                st.prev_net = n.clone();
                st.prev_at = now;
                next.network = n;
            }
        }

        next.sampled_at = Timestamp::now();

        let load_avg = read_load_avg_native().or_else(|| {
            run_cmd("sysctl", &["-n", "vm.loadavg"])
                .ok()
                .and_then(|out| parse_load_avg(&out))
        });
        next.unavailable = default_unavailable();
        let mut st = self.state.write().unwrap();
        next.hostname = st.host.hostname.clone();
        next.cpu = st.snap.cpu.clone();
        if let Some((l1, l5, l15)) = load_avg {
            next.cpu.load_avg_1 = l1;
            next.cpu.load_avg_5 = l5;
            next.cpu.load_avg_15 = l15;
        }
        st.snap = next;
    }

    fn read_tools(&self) {
        let procs = self.read_processes();
        let vms = self.read_vms();
        let containers = self.read_containers();
        let k8s = self.read_k8s();
        let sessions = self.read_sessions();
        let ollama = self.read_ollama();
        let omlx = self.read_omlx();
        let argo = self.read_argocd();
        let tools = tool_presence(KNOWN_TOOLS);

        {
            let mut st = self.state.write().unwrap();
            st.tools = tools;
            if let Some(p) = procs {
                st.processes = Processes {
                    sampled_at: Timestamp::now(),
                    processes: p,
                };
            }
            st.vms = vms;
            st.container = containers;
            st.k8s = k8s;
            st.sessions = sessions;
            st.ollama = ollama;
            st.omlx = omlx;
            st.argo = argo;
        }

        if let Some(a) = crate::media::read_default_audio_native() {
            self.set_audio(a);
        }
    }

    fn read_processes(&self) -> Option<Vec<vitruvian_remote_macagent_metrics::Process>> {
        let out = run_cmd("ps", &["-Aceo", "pcpu,rss,comm", "-r"]).ok()?;
        let procs = parse_processes(&out, TOP_PROCESSES + OWN_SAMPLERS.len()).ok()?;
        let filtered: Vec<_> = procs
            .into_iter()
            .filter(|p| !OWN_SAMPLERS.contains(&p.name.as_str()))
            .take(TOP_PROCESSES)
            .collect();
        Some(filtered)
    }

    fn read_vms(&self) -> VMs {
        let (stdout, stderr, err) = run_tool("limactl", &["list", "--json"]);
        if let Some(e) = err {
            return VMs {
                available: false,
                reason: tool_reason("limactl", &stderr, &e),
                vms: Vec::new(),
            };
        }
        match parse_lima_list(&stdout) {
            Ok(vms) => VMs {
                available: true,
                reason: String::new(),
                vms,
            },
            Err(e) => VMs {
                available: false,
                reason: e,
                vms: Vec::new(),
            },
        }
    }

    fn read_containers(&self) -> Containers {
        let (docker_out, docker_stderr, docker_err) =
            run_tool("docker", &["ps", "--format", "{{json .}}"]);
        if docker_err.is_none() {
            return match parse_docker_ps(&docker_out) {
                Ok(cs) => Containers {
                    available: true,
                    runtime: "docker".to_string(),
                    reason: String::new(),
                    containers: cs,
                },
                Err(e) => Containers {
                    available: false,
                    runtime: String::new(),
                    reason: e,
                    containers: Vec::new(),
                },
            };
        }
        let (podman_out, _, podman_err) = run_tool("podman", &["ps", "--format", "json"]);
        if podman_err.is_none() {
            if let Ok(cs) = parse_podman_ps(&podman_out) {
                return Containers {
                    available: true,
                    runtime: "podman".to_string(),
                    reason: String::new(),
                    containers: cs,
                };
            }
        }
        Containers {
            available: false,
            runtime: String::new(),
            reason: tool_reason("docker", &docker_stderr, &docker_err.unwrap_or_default()),
            containers: Vec::new(),
        }
    }

    fn read_k8s(&self) -> K8s {
        if self.kube_context.is_empty() {
            return K8s {
                available: false,
                context: String::new(),
                reason: NOT_CONFIGURED_KUBE.to_string(),
                nodes: Vec::new(),
            };
        }
        let args = kubectl_args(
            &self.kubeconfig,
            &self.kube_context,
            &["get", "nodes", "-o", "json"],
        );
        let (stdout, stderr, err) = run_tool_within(TOOL_TIMEOUT, "kubectl", &args, None);
        if let Some(e) = err {
            return K8s {
                available: false,
                context: self.kube_context.clone(),
                reason: tool_reason("kubectl", &stderr, &e),
                nodes: Vec::new(),
            };
        }
        match parse_kubectl_nodes(&stdout) {
            Ok(nodes) => K8s {
                available: true,
                context: self.kube_context.clone(),
                reason: String::new(),
                nodes,
            },
            Err(e) => K8s {
                available: false,
                context: self.kube_context.clone(),
                reason: e,
                nodes: Vec::new(),
            },
        }
    }

    fn read_argocd(&self) -> ArgoApps {
        if self.kube_context.is_empty() {
            return ArgoApps {
                available: false,
                reason: NOT_CONFIGURED_KUBE.to_string(),
                apps: Vec::new(),
            };
        }
        let args = kubectl_args(
            &self.kubeconfig,
            &self.kube_context,
            &["get", "applications", "-A", "-o", "json"],
        );
        let (stdout, stderr, err) =
            run_tool_within(Duration::from_secs(20), "kubectl", &args, None);
        if let Some(e) = err {
            return ArgoApps {
                available: false,
                reason: tool_reason("kubectl", &stderr, &e),
                apps: Vec::new(),
            };
        }
        match parse_argo_apps(&stdout) {
            Ok(apps) => ArgoApps {
                available: true,
                reason: String::new(),
                apps,
            },
            Err(e) => ArgoApps {
                available: false,
                reason: e,
                apps: Vec::new(),
            },
        }
    }

    fn read_ollama(&self) -> Ollama {
        let (stdout, stderr, err) = run_tool("ollama", &["list"]);
        if let Some(e) = err {
            return Ollama {
                available: false,
                reason: tool_reason("ollama", &stderr, &e),
                models: Vec::new(),
                running: Vec::new(),
            };
        }
        let models = match parse_ollama_list(&stdout) {
            Ok(m) => m,
            Err(e) => {
                return Ollama {
                    available: false,
                    reason: e,
                    models: Vec::new(),
                    running: Vec::new(),
                };
            }
        };
        let mut running = Vec::new();
        let (ps_out, _, ps_err) = run_tool("ollama", &["ps"]);
        if ps_err.is_none() {
            if let Ok(r) = parse_ollama_ps(&ps_out) {
                running = r;
            }
        }
        Ollama {
            available: true,
            reason: String::new(),
            models,
            running,
        }
    }

    fn read_omlx(&self) -> Omlx {
        let Ok(home) = std::env::var("HOME") else {
            return Omlx {
                available: false,
                reason: "HOME is not set".to_string(),
                endpoint: String::new(),
                models: Vec::new(),
                stats: None,
            };
        };
        probe_omlx(&PathBuf::from(home).join(".omlx"), OMLX_PROBE_TIMEOUT)
    }

    fn read_antigravity(&self) -> Antigravity {
        let (ver, stderr, err) = run_tool_within(
            Duration::from_secs(30),
            "agy",
            &["--version".to_string()],
            None,
        );
        if let Some(e) = err {
            return Antigravity {
                available: false,
                version: String::new(),
                reason: tool_reason("agy", &stderr, &e),
                models: Vec::new(),
                agents: Vec::new(),
            };
        }
        let mut out = Antigravity {
            available: true,
            version: ver.trim().to_string(),
            reason: String::new(),
            models: Vec::new(),
            agents: Vec::new(),
        };
        let (mo, _, merr) = run_tool_within(
            Duration::from_secs(30),
            "agy",
            &["models".to_string()],
            None,
        );
        if merr.is_none() {
            out.models = parse_agy_models(&mo);
        }
        let (ao, _, aerr) = run_tool_within(
            Duration::from_secs(30),
            "agy",
            &["agents".to_string()],
            None,
        );
        if aerr.is_none() {
            out.agents = parse_agy_agents(&ao);
        }
        out
    }

    fn read_sessions(&self) -> Sessions {
        let mut out = Sessions {
            running_processes: 0,
            sessions: Vec::new(),
        };
        if let Ok(ps) = run_cmd("ps", &["-Axo", "comm="]) {
            out.running_processes = count_processes_named(&ps, "claude");
        }
        let Ok(home) = std::env::var("HOME") else {
            return out;
        };
        let root = Path::new(&home).join(".claude").join("projects");
        let Ok(entries) = fs::read_dir(&root) else {
            return out;
        };
        let now_sys = SystemTime::now();
        let cutoff = now_sys.checked_sub(SESSION_WINDOW).unwrap_or(UNIX_EPOCH);
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Ok(files) = fs::read_dir(&path) else {
                continue;
            };
            let mut newest: Option<SystemTime> = None;
            let mut newest_file: Option<PathBuf> = None;
            for f in files.flatten() {
                let fp = f.path();
                if fp.extension().and_then(|s| s.to_str()) != Some("jsonl") {
                    continue;
                }
                let Ok(meta) = f.metadata() else {
                    continue;
                };
                let Ok(mtime) = meta.modified() else {
                    continue;
                };
                if newest.map_or(true, |cur| mtime > cur) {
                    newest = Some(mtime);
                    newest_file = Some(fp);
                }
            }
            let (Some(newest_mtime), Some(newest_fp)) = (newest, newest_file) else {
                continue;
            };
            if newest_mtime < cutoff {
                continue;
            }
            let mut project = String::new();
            if let Ok(mut fh) = File::open(&newest_fp) {
                let mut buf = vec![0u8; 8192];
                let n = fh.read(&mut buf).unwrap_or(0);
                project = cwd_from_transcript(&String::from_utf8_lossy(&buf[..n]));
            }
            if project.is_empty() {
                let dir_name = entry.file_name().to_string_lossy().into_owned();
                project = project_from_dir_name(&dir_name);
            }
            let last_active_nanos = newest_mtime
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as i128;
            out.sessions.push(Session {
                project,
                last_active: Timestamp::from_unix_nanos(last_active_nanos),
                path: path.to_string_lossy().into_owned(),
            });
        }
        out.sessions
            .sort_by(|a, b| b.last_active.cmp(&a.last_active));
        out
    }

    fn read_claude_sessions_cached(
        &self,
        cache: &mut HashMap<PathBuf, (SystemTime, ClaudeSession)>,
    ) -> ClaudeSessions {
        let Ok(home) = std::env::var("HOME") else {
            return ClaudeSessions {
                running: 0,
                sessions: Vec::new(),
            };
        };
        let root = Path::new(&home).join(".claude").join("projects");
        read_claude_sessions_in(&root, cache, Timestamp::now())
    }

    fn read_prs(&self) -> PRs {
        let (mut refs, reason) = self.search_prs(&gh_search_argv("@me"));
        if !reason.is_empty() {
            return PRs {
                available: false,
                reason,
                sampled_at: Timestamp::ZERO,
                prs: Vec::new(),
            };
        }
        for repo in &self.gh_extra_repos {
            let (extra, _) = self.search_prs(&gh_search_repo_argv(repo));
            refs.extend(extra);
        }
        let mut seen = HashMap::new();
        let mut out = Vec::with_capacity(refs.len());
        for r in refs {
            let id = format!("{}#{}", r.repo, r.number);
            if seen.insert(id, true).is_some() {
                continue;
            }
            let mut pr = PR {
                repo: r.repo.clone(),
                number: r.number,
                title: r.title.clone(),
                url: r.url.clone(),
                updated_at: r.updated_at,
                ..Default::default()
            };
            let (stdout, _, err) = run_tool_within(
                Duration::from_secs(20),
                "gh",
                &gh_view_argv(&r.repo, r.number),
                None,
            );
            if err.is_none() {
                if let Ok(mut detail) = parse_gh_pr_view(&stdout) {
                    detail.repo = pr.repo;
                    detail.number = pr.number;
                    detail.title = pr.title;
                    detail.url = pr.url;
                    detail.updated_at = pr.updated_at;
                    pr = detail;
                }
            }
            out.push(pr);
        }
        PRs {
            available: true,
            reason: String::new(),
            sampled_at: Timestamp::now(),
            prs: out,
        }
    }

    fn search_prs(&self, args: &[String]) -> (Vec<PRRef>, String) {
        let (stdout, stderr, err) = run_tool_within(Duration::from_secs(30), "gh", args, None);
        if let Some(e) = err {
            return (Vec::new(), tool_reason("gh", &stderr, &e));
        }
        match parse_gh_search_prs(&stdout) {
            Ok(refs) => (refs, String::new()),
            Err(e) => (Vec::new(), e),
        }
    }
}

/// Walks `~/.claude/projects`, caching parsed `ClaudeSession` values by
/// transcript path + file `mtime` so idle 5s ticks skip reading/parsing unchanged `.jsonl` files.
pub fn read_claude_sessions_in(
    root: &Path,
    cache: &mut HashMap<PathBuf, (SystemTime, ClaudeSession)>,
    now_ts: Timestamp,
) -> ClaudeSessions {
    let mut out = ClaudeSessions {
        running: 0,
        sessions: Vec::new(),
    };
    let Ok(entries) = fs::read_dir(root) else {
        cache.clear();
        return out;
    };
    let now_sys = SystemTime::now();
    let cutoff = now_sys
        .checked_sub(CLAUDE_SESSION_WINDOW)
        .unwrap_or(UNIX_EPOCH);
    let mut seen_paths = HashMap::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Ok(files) = fs::read_dir(&path) else {
            continue;
        };
        let mut newest: Option<SystemTime> = None;
        let mut newest_file: Option<PathBuf> = None;
        for f in files.flatten() {
            let fp = f.path();
            if fp.extension().and_then(|s| s.to_str()) != Some("jsonl") {
                continue;
            }
            let Ok(meta) = f.metadata() else {
                continue;
            };
            let Ok(mtime) = meta.modified() else {
                continue;
            };
            if newest.map_or(true, |cur| mtime > cur) {
                newest = Some(mtime);
                newest_file = Some(fp);
            }
        }
        let (Some(newest_mtime), Some(newest_fp)) = (newest, newest_file) else {
            continue;
        };
        if newest_mtime < cutoff {
            continue;
        }
        let sess = if let Some((cached_mtime, cached_sess)) = cache.get(&newest_fp) {
            if *cached_mtime == newest_mtime {
                let mut cloned = cached_sess.clone();
                if cloned.state == STATE_WORKING
                    && !cloned.last_tool.is_empty()
                    && !cloned.updated_at.is_zero()
                    && now_ts.duration_since(cloned.updated_at) >= PERMISSION_AFTER
                {
                    cloned.state = STATE_WAITING_FOR_PERMISSION.to_string();
                }
                cloned
            } else {
                let s = parse_session_file(
                    &newest_fp,
                    newest_mtime,
                    &entry.file_name().to_string_lossy(),
                    now_ts,
                );
                cache.insert(newest_fp.clone(), (newest_mtime, s.clone()));
                s
            }
        } else {
            let s = parse_session_file(
                &newest_fp,
                newest_mtime,
                &entry.file_name().to_string_lossy(),
                now_ts,
            );
            cache.insert(newest_fp.clone(), (newest_mtime, s.clone()));
            s
        };
        if let Some((_, cached_sess)) = cache.get_mut(&newest_fp) {
            cached_sess.state = sess.state.clone();
        }
        seen_paths.insert(newest_fp, ());
        out.sessions.push(sess);
    }
    cache.retain(|k, _| seen_paths.contains_key(k));
    out.sessions.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out
}

fn parse_session_file(
    newest_fp: &Path,
    newest_mtime: SystemTime,
    dir_name: &str,
    now_ts: Timestamp,
) -> ClaudeSession {
    let tail = read_tail(newest_fp, TRANSCRIPT_TAIL);
    let mut sess = parse_transcript_tail(&tail, now_ts);
    if sess.project.is_empty() {
        sess.project = project_from_dir_name(dir_name);
    }
    if sess.updated_at.is_zero() {
        let nanos = newest_mtime
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() as i128;
        sess.updated_at = Timestamp::from_unix_nanos(nanos);
    }
    sess.session_id = newest_fp
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();
    sess
}

/// Probes a local oMLX instance configured under `omlx_dir` (`settings.json` + optional `stats.json`).
///
/// Only loopback hosts (`127.0.0.1` / `localhost` / `::1`) are probed, and connections always dial
/// `127.0.0.1:<port>` directly with a bounded connect and read/write timeout to prevent SSRF or
/// blocking the sampler.
pub(crate) fn probe_omlx(omlx_dir: &Path, timeout: Duration) -> Omlx {
    let settings_path = omlx_dir.join("settings.json");
    let settings_raw = match fs::read_to_string(&settings_path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Omlx {
                available: false,
                reason: "oMLX is not configured (~/.omlx/settings.json not found)".to_string(),
                endpoint: String::new(),
                models: Vec::new(),
                stats: None,
            };
        }
        Err(e) => {
            return Omlx {
                available: false,
                reason: format!("oMLX settings unreadable: {}", e),
                endpoint: String::new(),
                models: Vec::new(),
                stats: None,
            };
        }
    };

    let settings = match parse_omlx_settings(&settings_raw) {
        Ok(s) => s,
        Err(e) => {
            return Omlx {
                available: false,
                reason: e,
                endpoint: String::new(),
                models: Vec::new(),
                stats: None,
            };
        }
    };

    if !is_loopback_omlx_host(&settings.host) {
        return Omlx {
            available: false,
            reason: format!(
                "oMLX host {:?} is not loopback; refusing to probe",
                settings.host
            ),
            endpoint: format!("http://{}:{}", settings.host, settings.port),
            models: Vec::new(),
            stats: None,
        };
    }

    let endpoint = format!("http://127.0.0.1:{}", settings.port);
    if settings.api_key.contains('\r') || settings.api_key.contains('\n') {
        return Omlx {
            available: false,
            reason: "oMLX auth.api_key contains invalid header characters".to_string(),
            endpoint,
            models: Vec::new(),
            stats: None,
        };
    }

    let addr = SocketAddr::from(([127, 0, 0, 1], settings.port));
    let mut stream = match TcpStream::connect_timeout(&addr, timeout) {
        Ok(s) => s,
        Err(e) => {
            return Omlx {
                available: false,
                reason: format!("oMLX unreachable at {}: {}", endpoint, e),
                endpoint,
                models: Vec::new(),
                stats: None,
            };
        }
    };
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    let mut req = format!(
        "GET /v1/models HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAccept: application/json\r\nConnection: close\r\n",
        settings.port
    );
    if !settings.api_key.is_empty() {
        req.push_str(&format!("Authorization: Bearer {}\r\n", settings.api_key));
    }
    req.push_str("\r\n");

    if let Err(e) = stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.flush())
    {
        return Omlx {
            available: false,
            reason: format!("oMLX request failed: {}", e),
            endpoint,
            models: Vec::new(),
            stats: None,
        };
    }

    let resp = match read_client_response(stream) {
        Ok(r) => r,
        Err(e) => {
            return Omlx {
                available: false,
                reason: format!("oMLX response failed: {}", e),
                endpoint,
                models: Vec::new(),
                stats: None,
            };
        }
    };

    if resp.status != 200 {
        return Omlx {
            available: false,
            reason: format!("oMLX /v1/models returned HTTP {}", resp.status),
            endpoint,
            models: Vec::new(),
            stats: None,
        };
    }

    let models = match parse_omlx_models(&resp.body_string()) {
        Ok(m) => m,
        Err(e) => {
            return Omlx {
                available: false,
                reason: e,
                endpoint,
                models: Vec::new(),
                stats: None,
            };
        }
    };

    let stats = fs::read_to_string(omlx_dir.join("stats.json"))
        .ok()
        .and_then(|raw| parse_omlx_stats(&raw).ok());

    Omlx {
        available: true,
        reason: String::new(),
        endpoint,
        models,
        stats,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Mach call returns counters that move forward. Runs only on a Mac;
    /// the Linux runner has no Mach host port.
    #[cfg(target_os = "macos")]
    #[test]
    fn read_cpu_ticks_reads_advancing_counters() {
        let a = read_cpu_ticks().expect("host_statistics(HOST_CPU_LOAD_INFO) failed");
        let mut pct = None;
        for _ in 0..40 {
            thread::sleep(Duration::from_millis(50));
            let b = read_cpu_ticks().expect("host_statistics(HOST_CPU_LOAD_INFO) failed");
            if let Some(res) = cpu_percent_from_ticks(a, b) {
                pct = Some(res);
                break;
            }
        }
        let (u, s, i) = pct.expect("no ticks elapsed in 2 s");
        assert!(
            (99.9..=100.1).contains(&(u + s + i)),
            "{u} + {s} + {i} != 100"
        );
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn read_cpu_ticks_is_none_off_macos() {
        assert_eq!(read_cpu_ticks(), None);
    }

    #[test]
    fn gh_is_a_known_tool_reported_when_present_and_omitted_when_absent() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use vitruvian_remote_macagent_metrics::json::JsonValue;

        use crate::http_util::HttpRequest;
        use crate::pair::Store;
        use crate::server::Server;

        static TEST_COUNTER: AtomicUsize = AtomicUsize::new(0);

        assert!(KNOWN_TOOLS.contains(&"gh"));

        let suffix = format!(
            "macagent-gh-tool-{}-{}",
            std::process::id(),
            TEST_COUNTER.fetch_add(1, Ordering::SeqCst)
        );
        let bin_dir = std::env::temp_dir().join(format!("{suffix}-bin"));
        let store_dir = std::env::temp_dir().join(format!("{suffix}-store"));
        let _ = fs::remove_dir_all(&bin_dir);
        let _ = fs::remove_dir_all(&store_dir);
        fs::create_dir_all(&bin_dir).unwrap();
        fs::create_dir_all(&store_dir).unwrap();

        let bin_dir_str = bin_dir.to_string_lossy().into_owned();
        let sampler = Sampler::new(Duration::from_secs(60), "", "", Vec::new(), None);
        let store = Arc::new(Store::new(store_dir.clone()));
        store.ensure_token().unwrap();
        let srv = Server::new(Arc::clone(&sampler), store, "", "");

        let available_names = |tools: &Tools| -> Vec<String> {
            tools
                .tools
                .iter()
                .filter(|(_, tool)| tool.available)
                .map(|(name, _)| name.clone())
                .collect()
        };

        let fetch_tools_json = || -> JsonValue {
            let resp = srv.handle(&HttpRequest::new_test("GET", "/v1/tools", ""));
            assert_eq!(resp.status, 200);
            JsonValue::parse(&resp.body_string()).unwrap()
        };

        let reported_available_in_json = |body: &JsonValue| -> Vec<String> {
            body.get("tools")
                .and_then(|v| v.as_object())
                .unwrap()
                .iter()
                .filter(|(_, v)| v.get_bool("available"))
                .map(|(k, _)| k.clone())
                .collect()
        };

        // Absent on the injected PATH: gh is marked unavailable and omitted from available tools.
        let absent = tool_presence_with(KNOWN_TOOLS, |n| find_executable_in_dirs(n, &bin_dir_str));
        assert_eq!(
            absent.tools.get("gh"),
            Some(&Tool {
                available: false,
                path: String::new(),
            })
        );
        assert!(!available_names(&absent).iter().any(|n| n == "gh"));

        sampler.state.write().unwrap().tools = absent;
        let absent_json = fetch_tools_json();
        let absent_gh = absent_json.get("tools").unwrap().get("gh").unwrap();
        assert!(!absent_gh.get_bool("available"));
        assert_eq!(absent_gh.get_str("path"), "");
        assert!(!reported_available_in_json(&absent_json)
            .iter()
            .any(|n| n == "gh"));

        // Present on the injected PATH: gh is reported as available with its path.
        let gh_bin = bin_dir.join("gh");
        fs::write(&gh_bin, b"#!/bin/sh\nexit 0\n").unwrap();
        let mut perms = fs::metadata(&gh_bin).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&gh_bin, perms).unwrap();
        let gh_bin_str = gh_bin.to_string_lossy().into_owned();

        let present = tool_presence_with(KNOWN_TOOLS, |n| find_executable_in_dirs(n, &bin_dir_str));
        assert_eq!(
            present.tools.get("gh"),
            Some(&Tool {
                available: true,
                path: gh_bin_str.clone(),
            })
        );
        assert!(available_names(&present).iter().any(|n| n == "gh"));

        sampler.state.write().unwrap().tools = present;
        let present_json = fetch_tools_json();
        let present_gh = present_json.get("tools").unwrap().get("gh").unwrap();
        assert!(present_gh.get_bool("available"));
        assert_eq!(present_gh.get_str("path"), gh_bin_str);
        assert!(reported_available_in_json(&present_json)
            .iter()
            .any(|n| n == "gh"));

        let _ = fs::remove_dir_all(&bin_dir);
        let _ = fs::remove_dir_all(&store_dir);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn read_default_audio_native_returns_valid_range_when_available() {
        if let Some(a) = crate::media::read_default_audio_native() {
            assert!(
                (0..=100).contains(&a.volume_percent),
                "volume_percent {} out of range",
                a.volume_percent
            );
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn read_default_audio_native_is_none_off_macos() {
        assert_eq!(crate::media::read_default_audio_native(), None);
    }

    #[test]
    fn parse_top_ports_parses_sample_output() {
        let sample = "\
Processes: 1168 total, 5 running, 1163 sleeping, 8992 threads
2026/12/09 13:25:01
Load Avg: 8.80, 11.67, 22.88

PID    #PORTS
95656  4785
";
        assert_eq!(parse_top_ports(sample), Some(4785));

        let delta_sample = "\
PID    #PORTS
95656  152340+
";
        assert_eq!(parse_top_ports(delta_sample), Some(152_340));

        assert_eq!(parse_top_ports(""), None);
        assert_eq!(parse_top_ports("PID    #PORTS\n"), None);
        assert_eq!(parse_top_ports("PID    #PORTS\n95656  N/A\n"), None);
    }

    #[test]
    fn next_port_alert_enforces_thresholds_and_hysteresis() {
        assert_eq!(
            next_port_alert(PortAlertLevel::Normal, 149_999),
            (PortAlertLevel::Normal, None)
        );
        assert_eq!(
            next_port_alert(PortAlertLevel::Normal, WINDOWSERVER_PORT_WARN),
            (PortAlertLevel::Warn, Some(PortAlertLevel::Warn))
        );
        assert_eq!(
            next_port_alert(PortAlertLevel::Warn, 180_000),
            (PortAlertLevel::Warn, None)
        );
        // Hysteresis keeps Warn active above reset threshold.
        assert_eq!(
            next_port_alert(PortAlertLevel::Warn, 120_000),
            (PortAlertLevel::Warn, None)
        );
        // Escalates to Crit cleanly.
        assert_eq!(
            next_port_alert(PortAlertLevel::Warn, WINDOWSERVER_PORT_CRIT),
            (PortAlertLevel::Crit, Some(PortAlertLevel::Crit))
        );
        assert_eq!(
            next_port_alert(PortAlertLevel::Crit, 280_000),
            (PortAlertLevel::Crit, None)
        );
        // Stays Crit inside [100k, 150k) hysteresis band.
        assert_eq!(
            next_port_alert(PortAlertLevel::Crit, 110_000),
            (PortAlertLevel::Crit, None)
        );
        // Resets below 100k and re-fires on next crossing.
        assert_eq!(
            next_port_alert(PortAlertLevel::Crit, WINDOWSERVER_PORT_RESET - 1),
            (PortAlertLevel::Normal, None)
        );
        assert_eq!(
            next_port_alert(PortAlertLevel::Normal, WINDOWSERVER_PORT_WARN),
            (PortAlertLevel::Warn, Some(PortAlertLevel::Warn))
        );
    }

    #[test]
    fn omlx_is_a_known_tool_and_resolves_path_home_or_app_cli() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);

        assert!(KNOWN_TOOLS.contains(&"omlx"));

        let root = std::env::temp_dir().join(format!(
            "macagent-omlx-find-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let path_dir = root.join("pathbin");
        let home_dir = root.join("home");
        let app_dir = root.join("app");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&path_dir).unwrap();
        fs::create_dir_all(home_dir.join(".omlx").join("bin")).unwrap();
        fs::create_dir_all(&app_dir).unwrap();

        let mk_exec = |p: &Path| {
            fs::write(p, b"#!/bin/sh\nexit 0\n").unwrap();
            let mut perms = fs::metadata(p).unwrap().permissions();
            perms.set_mode(0o755);
            fs::set_permissions(p, perms).unwrap();
        };

        let app_cli = app_dir.join("omlx-cli");
        let path_str = path_dir.to_string_lossy().into_owned();

        // None present -> None
        assert_eq!(find_omlx_executable(&path_str, &home_dir, &app_cli), None);

        // App bundle CLI fallback works
        mk_exec(&app_cli);
        assert_eq!(
            find_omlx_executable(&path_str, &home_dir, &app_cli),
            Some(app_cli.to_string_lossy().into_owned())
        );

        // ~/.omlx/bin/omlx beats app bundle CLI
        let home_omlx = home_dir.join(".omlx").join("bin").join("omlx");
        mk_exec(&home_omlx);
        assert_eq!(
            find_omlx_executable(&path_str, &home_dir, &app_cli),
            Some(home_omlx.to_string_lossy().into_owned())
        );

        // PATH beats ~/.omlx/bin/omlx
        let path_omlx = path_dir.join("omlx");
        mk_exec(&path_omlx);
        assert_eq!(
            find_omlx_executable(&path_str, &home_dir, &app_cli),
            Some(path_omlx.to_string_lossy().into_owned())
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn probe_omlx_handles_live_auth_stats_ssrf_and_errors() {
        use crate::http_util::{HttpRequest, HttpResponse, TestServer};
        use std::sync::atomic::{AtomicUsize, Ordering};

        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "macagent-omlx-probe-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        // 1. Missing settings.json
        let missing = probe_omlx(&dir, Duration::from_millis(500));
        assert!(!missing.available);
        assert!(missing.reason.contains("settings.json"));
        assert!(missing.models.is_empty());
        assert!(missing.stats.is_none());

        // 2. Non-loopback host is refused (SSRF safety)
        fs::write(
            dir.join("settings.json"),
            r#"{"server":{"host":"192.168.1.99","port":8000},"auth":{"api_key":"k"}}"#,
        )
        .unwrap();
        let non_loopback = probe_omlx(&dir, Duration::from_millis(500));
        assert!(!non_loopback.available);
        assert!(non_loopback.reason.contains("not loopback"));

        // 3. Live loopback server with Bearer auth + stats.json
        let ts = TestServer::start(|req: &HttpRequest| {
            if req.path != "/v1/models" {
                return HttpResponse::new(404, b"not found");
            }
            if req.header("Authorization") != "Bearer test-secret" {
                return HttpResponse::new(401, b"unauthorized");
            }
            HttpResponse::json_str(
                200,
                r#"{"object":"list","data":[{"id":"mlx-community--Qwen3-32B-4bit","model_type":"chat","max_model_len":65536},{"id":"mlx-community--parakeet-tdt-0.6b-v3","model_type":"audio_stt","max_model_len":131072}]}"#,
            )
        });
        let port: u16 = ts.addr.rsplit(':').next().unwrap().parse().unwrap();

        // Wrong key -> HTTP 401
        fs::write(
            dir.join("settings.json"),
            format!(
                r#"{{"server":{{"host":"localhost","port":{}}},"auth":{{"api_key":"wrong"}}}}"#,
                port
            ),
        )
        .unwrap();
        let unauth = probe_omlx(&dir, Duration::from_secs(2));
        assert!(!unauth.available);
        assert!(unauth.reason.contains("401"));

        // Valid key, no stats.json -> available with stats: None
        fs::write(
            dir.join("settings.json"),
            format!(
                r#"{{"server":{{"host":"127.0.0.1","port":{}}},"auth":{{"api_key":"test-secret"}}}}"#,
                port
            ),
        )
        .unwrap();
        let ok_no_stats = probe_omlx(&dir, Duration::from_secs(2));
        assert!(ok_no_stats.available, "reason: {}", ok_no_stats.reason);
        assert_eq!(ok_no_stats.endpoint, format!("http://127.0.0.1:{}", port));
        assert_eq!(ok_no_stats.models.len(), 2);
        assert_eq!(ok_no_stats.models[0].id, "mlx-community--Qwen3-32B-4bit");
        assert_eq!(ok_no_stats.models[0].model_type, "chat");
        assert_eq!(ok_no_stats.models[0].max_model_len, 65536);
        assert!(ok_no_stats.stats.is_none());

        // Valid key + stats.json -> available with parsed stats
        fs::write(
            dir.join("stats.json"),
            r#"{"total_requests":12,"total_prompt_tokens":2000,"total_completion_tokens":500,"total_cached_tokens":1500}"#,
        )
        .unwrap();
        let ok_with_stats = probe_omlx(&dir, Duration::from_secs(2));
        assert!(ok_with_stats.available);
        let st = ok_with_stats.stats.expect("stats parsed");
        assert_eq!(st.requests, 12);
        assert_eq!(st.prompt_tokens, 2000);
        assert_eq!(st.completion_tokens, 500);
        assert!((st.cache_hit_rate - 0.75).abs() < 1e-9);

        // 4. Unreachable loopback port -> available: false with honest reason.
        // Port 1: nothing listens there and the system never hands it out. A
        // port freed a moment ago is not safe: with other tests running, one
        // of them was given it in between and the probe reached its server.
        drop(ts);
        let closed_port = 1;
        fs::write(
            dir.join("settings.json"),
            format!(
                r#"{{"server":{{"host":"127.0.0.1","port":{}}},"auth":{{"api_key":"test-secret"}}}}"#,
                closed_port
            ),
        )
        .unwrap();
        let down = probe_omlx(&dir, Duration::from_millis(500));
        assert!(!down.available);
        assert!(
            down.reason.contains("unreachable"),
            "unexpected reason: {}",
            down.reason
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_claude_sessions_mtime_cache_and_permission_promotion() {
        let dir = std::env::temp_dir().join(format!(
            "vitruvian-claude-cache-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let proj = dir.join("-Users-alice-proj");
        fs::create_dir_all(&proj).unwrap();
        let fp = proj.join("sess-1.jsonl");
        let ts = "2026-09-07T12:00:00Z";
        let working_line = format!(
            r#"{{"type":"assistant","sessionId":"sess-1","cwd":"/Users/alice/proj","timestamp":"{}","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"t1","name":"Bash","input":{{}}}}]}}}}"#,
            ts
        );
        fs::write(&fp, format!("{}\n", working_line)).unwrap();

        let mut cache = HashMap::new();
        let t0 = Timestamp::from_ymd_hms(2026, 9, 7, 12, 0, 10);
        let s0 = read_claude_sessions_in(&dir, &mut cache, t0);
        assert_eq!(s0.sessions.len(), 1);
        assert_eq!(s0.sessions[0].state, STATE_WORKING);
        assert!(cache.contains_key(&fp));

        // Unchanged mtime + elapsed >= PERMISSION_AFTER promotes working -> waiting_for_permission.
        let t1 = Timestamp::from_unix_nanos(
            t0.unix_nanos() + (PERMISSION_AFTER.as_nanos() as i128) + 1_000_000_000,
        );
        let s1 = read_claude_sessions_in(&dir, &mut cache, t1);
        assert_eq!(s1.sessions.len(), 1);
        assert_eq!(s1.sessions[0].state, STATE_WAITING_FOR_PERMISSION);

        // Changing file contents & mtime invalidates cache even when now_ts is old.
        thread::sleep(Duration::from_millis(20));
        let idle_line = r#"{"type":"assistant","sessionId":"sess-1","cwd":"/Users/alice/proj","timestamp":"2026-09-07T12:05:00Z","message":{"role":"assistant","content":[{"type":"text","text":"done"}]}}"#;
        fs::write(&fp, format!("{}\n", idle_line)).unwrap();
        let s2 = read_claude_sessions_in(&dir, &mut cache, t1);
        assert_eq!(s2.sessions.len(), 1);
        assert_eq!(s2.sessions[0].state, STATE_IDLE);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_tools_wait_wakes_on_client_activity_and_cancel() {
        let sampler = Sampler::new(Duration::from_secs(2), "", "", Vec::new(), None);
        assert!(!sampler.has_recent_client_activity(CLIENT_ACTIVE_WINDOW));

        let cancel = CancelToken::new();
        cancel.register_wake_condvar(Arc::clone(&sampler.client_wake_cv));

        let s_wake = Arc::clone(&sampler);
        let c_wake = cancel.clone();
        let seq0 = sampler.client_wake_seq();
        // Fake a previous run > TOOLS_MIN_GAP ago so wakeup returns immediately.
        let past_done = Instant::now() - Duration::from_secs(10);
        let handle = thread::spawn(move || {
            let start = Instant::now();
            let cancelled = s_wake.wait_tools_interval(&c_wake, seq0, past_done);
            (cancelled, start.elapsed())
        });
        thread::sleep(Duration::from_millis(30));
        sampler.note_client_activity();
        let (cancelled, elapsed) = handle.join().unwrap();
        assert!(!cancelled);
        assert!(
            elapsed < Duration::from_secs(2),
            "expected prompt client wakeup, waited {:?}",
            elapsed
        );
        assert!(sampler.has_recent_client_activity(CLIENT_ACTIVE_WINDOW));

        // Cancellation wakes wait_tools_interval promptly even during active window.
        let s_cancel = Arc::clone(&sampler);
        let c_cancel = cancel.clone();
        let seq1 = sampler.client_wake_seq();
        let done_now = Instant::now();
        let handle2 = thread::spawn(move || {
            let start = Instant::now();
            let cancelled = s_cancel.wait_tools_interval(&c_cancel, seq1, done_now);
            (cancelled, start.elapsed())
        });
        thread::sleep(Duration::from_millis(30));
        cancel.cancel();
        let (cancelled2, elapsed2) = handle2.join().unwrap();
        assert!(cancelled2);
        assert!(
            elapsed2 < Duration::from_secs(2),
            "expected prompt cancel wakeup, waited {:?}",
            elapsed2
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn test_native_samplers_parity_with_cli() {
        let mem_bytes: i64 = run_cmd("/usr/sbin/sysctl", &["-n", "hw.memsize"])
            .ok()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(0);
        assert!(mem_bytes > 0);
        // Memory in use moves between the two reads: with other tests
        // running it moved 544 MB while vm_stat started. Read back to back
        // the two agree within a few MB, so take a fresh pair until they
        // agree; a parsing mistake disagrees every time.
        let mut seen = Vec::new();
        for attempt in 0..10 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(500));
            }
            let native_mem = read_memory_native(mem_bytes).expect("native vm_statistics64");
            assert!(native_mem.ready);
            assert!(native_mem.used_bytes > 0);
            let vm_out = run_cmd("/usr/bin/vm_stat", &[]).expect("vm_stat");
            let parsed_mem = parse_vm_stat(&vm_out, mem_bytes);
            seen.push((native_mem.used_bytes, parsed_mem.used_bytes));
            if (native_mem.used_bytes - parsed_mem.used_bytes).abs() < 512 * 1024 * 1024 {
                break;
            }
        }
        let (native_used, parsed_used) = *seen.last().unwrap();
        assert!(
            (native_used - parsed_used).abs() < 512 * 1024 * 1024,
            "native vs vm_stat used_bytes diverged every time (native, vm_stat): {seen:?}"
        );

        let disk_mount = if Path::new(DATA_VOLUME).exists() {
            DATA_VOLUME
        } else {
            "/"
        };
        let native_disk = read_disk_native(disk_mount).expect("native statvfs");
        let df_out = run_cmd("/bin/df", &["-k", disk_mount]).expect("df");
        let parsed_disk = parse_df(&df_out);
        assert_eq!(native_disk.total_bytes, parsed_disk.total_bytes);
        assert!((native_disk.avail_bytes - parsed_disk.avail_bytes).abs() < 64 * 1024 * 1024);
        assert!((native_disk.used_bytes - parsed_disk.used_bytes).abs() < 256 * 1024 * 1024);

        let now = Timestamp::now();
        let native_up = read_boottime_native(now).expect("native kern.boottime");
        let boot_out =
            run_cmd("/usr/sbin/sysctl", &["-n", "kern.boottime"]).expect("sysctl boottime");
        let parsed_up = parse_boottime(&boot_out, now).expect("parsed boottime");
        assert!((native_up - parsed_up).abs() <= 1);

        let (l1, l5, l15) = read_load_avg_native().expect("native getloadavg");
        assert!(l1 >= 0.0 && l5 >= 0.0 && l15 >= 0.0);

        let iface = run_cmd("/sbin/route", &["-n", "get", "default"])
            .ok()
            .map(|o| parse_default_interface(&o))
            .unwrap_or_default();
        if !iface.is_empty() {
            let (nrx, ntx) = read_net_counters_native(&iface).expect("native net counters");
            let net_out = run_cmd("/usr/sbin/netstat", &["-ibn"]).expect("netstat");
            let (prx, ptx) = parse_netstat(&net_out, &iface).expect("parsed netstat");
            assert!(
                nrx.abs_diff(prx) < 100 * 1024 * 1024 && ntx.abs_diff(ptx) < 100 * 1024 * 1024,
                "64-bit net counter mismatch: native=({}, {}) netstat=({}, {})",
                nrx,
                ntx,
                prx,
                ptx
            );
        }
    }
}
