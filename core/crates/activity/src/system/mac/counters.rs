//! The computer as a whole.

use std::time::{Duration, SystemTime};

use objc2_foundation::{NSProcessInfo, NSProcessInfoThermalState};

use super::{calls, iokit};
use crate::meters::{Core, Counters, Pressure, Thermal, Transfer};
use crate::system::bytes::Record;

pub fn read() -> Option<Counters> {
    let (pages, page) = calls::memory()?;
    let bytes = |pages: u32| u64::from(pages) * page;
    let swap = calls::sysctl_named::<32>(c"vm.swapusage");
    let swap = |at| swap.as_ref().map(|swap| Record(swap).u64(at));
    let kinds = calls::number(c"hw.nperflevels").filter(|kinds| *kinds > 1).and_then(|_| {
        let cores = |name| calls::number(name).map(|cores| cores as usize);
        Some((cores(c"hw.perflevel0.logicalcpu")?, cores(c"hw.perflevel1.logicalcpu")?))
    });
    let info = NSProcessInfo::processInfo();
    Some(Counters {
        cores: calls::cores().unwrap_or_default().into_iter().map(core).collect(),
        kinds,
        memory: calls::sysctl_named(c"hw.memsize").map(u64::from_ne_bytes)?,
        // What programs asked for, but what the system may take back.
        app: bytes(pages.internal_page_count.saturating_sub(pages.purgeable_count)),
        wired: Some(bytes(pages.wire_count)),
        compressed: Some(bytes(pages.compressor_page_count)),
        cached: bytes(pages.external_page_count) + bytes(pages.purgeable_count),
        pressure: match calls::number(c"kern.memorystatus_vm_pressure_level") {
            Some(1) => Some(Pressure::Normal),
            Some(2) => Some(Pressure::Warning),
            Some(4) => Some(Pressure::Critical),
            _ => None,
        },
        swap: swap(0),
        swap_used: swap(16),
        load: calls::load(),
        up: up(),
        thermal: Some(match info.thermalState() {
            NSProcessInfoThermalState::Nominal => Thermal::Nominal,
            NSProcessInfoThermalState::Fair => Thermal::Fair,
            NSProcessInfoThermalState::Serious => Thermal::Serious,
            _ => Thermal::Critical,
        }),
        low_power: Some(info.isLowPowerModeEnabled()),
        network: network(),
        disk: iokit::disks(),
    })
}

fn core([program, system, idle, nice]: [u32; 4]) -> Core {
    let busy = u64::from(program) + u64::from(system) + u64::from(nice);
    Core { busy, all: busy + u64::from(idle) }
}

fn up() -> Option<Duration> {
    let started = calls::sysctl_named::<16>(c"kern.boottime")?;
    let started = Record(&started);
    let started =
        Duration::from_secs(started.u64(0)) + Duration::from_micros(started.u32(8).into());
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).ok()?.checked_sub(started)
}

/// Every interface's bytes, one `if_msghdr2` each.
fn network() -> Option<Transfer<u64>> {
    const INTERFACE: u8 = 18;
    const LENGTH: usize = 160;
    const TO_ITSELF: u32 = 8;
    let name = [libc::CTL_NET, libc::PF_ROUTE, 0, 0, libc::NET_RT_IFLIST2, 0];
    let needed = calls::sysctl(&name, None).ok()?;
    // With room for one that comes meanwhile.
    let mut found = vec![0; needed + needed / 8];
    let filled = calls::sysctl(&name, Some(&mut found)).ok()?;
    let mut rest = found.get(..filled)?;
    let mut sum = Transfer::<u64>::default();
    while !rest.is_empty() {
        let message = Record(rest);
        let length = usize::from(message.u16(0));
        if length == 0 || length > rest.len() {
            break;
        }
        let is_interface = message.u8(3) == INTERFACE && length >= LENGTH;
        if is_interface && message.u32(8) & TO_ITSELF == 0 {
            sum.into = sum.into.wrapping_add(message.u64(96));
            sum.out = sum.out.wrapping_add(message.u64(104));
        }
        rest = &rest[length..];
    }
    Some(sum)
}
