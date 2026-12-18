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

//! Prints a `GET /v1/metrics` reply built by the agent's own parsers from real macOS command
//! output, for the phone's tests to read. The phone and the agent drifted apart once (the Rust
//! port renamed or dropped half the fields the phone reads, and the phone showed 100% memory
//! pressure, load 0.00 and "no battery" for seven weeks); this reply is the contract between them.

use vitruvian_remote_macagent_metrics::{
    cpu_percent_from_ticks, parse_battery, parse_df, parse_load_avg, parse_swapusage, parse_therm,
    parse_vm_stat, CpuTicks, Network, Snapshot, Timestamp, CPU,
};

const VM_STAT: &str = "Mach Virtual Memory Statistics: (page size of 16384 bytes)
Pages free:                                    50000.
Pages active:                                2695900.
Pages inactive:                              2903890.
Pages speculative:                             10000.
Pages wired down:                             543881.
Pages occupied by compressor:                 316074.
";
const SWAP: &str = "total = 9216.00M  used = 7894.38M  free = 1321.62M  (encrypted)";
const IOREG: &str = "+-o AppleSmartBattery  <class AppleSmartBattery>
    {
      \"TimeRemaining\" = 65535
      \"ExternalConnected\" = Yes
      \"Voltage\" = 12590
      \"MaxCapacity\" = 100
      \"CurrentCapacity\" = 95
      \"PowerTelemetryData\" = {\"SystemLoad\"=32140,\"SystemPowerIn\"=32140}
      \"CycleCount\" = 36
      \"FullyCharged\" = No
      \"Amperage\" = 0
      \"IsCharging\" = No
      \"Temperature\" = 3048
    }
";
const DF: &str = "Filesystem     1024-blocks      Used Available Capacity  iused      ifree %iused  Mounted on
/dev/disk3s5     971350180 819147188 115483180    88% 20093186 1154831800    2%   /System/Volumes/Data
";
const THERM: &str = "\tCPU_Scheduler_Limit \t= 100\n\tCPU_Speed_Limit \t= 72\n";
const LOADAVG: &str = "{ 9.15 7.19 7.34 }";
const MEMSIZE: i64 = 137_438_953_472;

fn main() {
    let (user, sys, idle) = cpu_percent_from_ticks(
        CpuTicks {
            user: 1000,
            system: 500,
            idle: 3000,
            nice: 0,
        },
        CpuTicks {
            user: 1280,
            system: 656,
            idle: 3562,
            nice: 2,
        },
    )
    .expect("ticks elapsed");
    let (l1, l5, l15) = parse_load_avg(LOADAVG).expect("load average");
    let mut memory = parse_vm_stat(VM_STAT, MEMSIZE);
    memory.free_percent = 89; // `sysctl -n kern.memorystatus_level`
    memory.swap_used_bytes = parse_swapusage(SWAP).expect("swap");
    let snap = Snapshot {
        sampled_at: Timestamp::from_unix_secs(1_797_633_012),
        hostname: "James-MacBook-Pro".to_string(),
        uptime_seconds: 276_437,
        cpu: CPU {
            ready: true,
            user_percent: user,
            sys_percent: sys,
            idle_percent: idle,
            busy_percent: user + sys,
            load_avg_1: l1,
            load_avg_5: l5,
            load_avg_15: l15,
        },
        memory,
        battery: parse_battery(IOREG),
        disk: parse_df(DF),
        network: Network {
            ready: true,
            interface: "en9".to_string(),
            rx_bytes: 835_945_042_519,
            tx_bytes: 56_434_020_719,
            rx_bytes_per_sec: 73_035.5,
            tx_bytes_per_sec: 18_831.7,
        },
        thermal: parse_therm(THERM),
        unavailable: vitruvian_remote_macagent::sampler::default_unavailable(),
    };
    println!("{}", snap.to_json_string());
}
