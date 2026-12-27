//! Windows' calls, each as a function that can't be used wrongly.

use std::ffi::c_void;

use windows::Wdk::System::SystemInformation::{NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, FILETIME, HANDLE,
    STATUS_INFO_LENGTH_MISMATCH, WAIT_OBJECT_0,
};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetExtendedTcpTable, GetExtendedUdpTable, GetIfTable2, MIB_IF_TABLE2,
    TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenUser};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, OpenProcessToken, PROCESS_ACCESS_RIGHTS,
    PROCESS_CREATION_FLAGS, PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, PROCESS_VM_READ, QueryFullProcessImageNameW, SetPriorityClass,
    TerminateProcess, WaitForSingleObject,
};
use windows::Win32::System::WindowsProgramming::{
    GetUserNameW, QueryInterruptTime, QueryUnbiasedInterruptTime,
};
use windows::core::PWSTR;
use zeroize::Zeroizing;

use super::record::{Block, Table};
use crate::sockets::Protocol;

/// Of a process or a token, and closed when it is dropped.
pub struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: it was opened here, and nobody else has it. That it can't be
        // closed would leave it open, and nothing else.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// What a process is opened for, and no more than that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rights {
    /// Its times, its file, whose it is, its command line.
    Ask,
    /// Where its environment lies, and that.
    Read,
    End,
    SetPriority,
}

impl Rights {
    fn number(self) -> PROCESS_ACCESS_RIGHTS {
        let ask = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        match self {
            Self::Ask => ask,
            Self::Read => ask | PROCESS_QUERY_INFORMATION | PROCESS_VM_READ,
            Self::End => ask | PROCESS_TERMINATE,
            Self::SetPriority => ask | PROCESS_SET_INFORMATION,
        }
    }
}

pub fn open(pid: u32, rights: Rights) -> Option<Handle> {
    // SAFETY: no pointer is passed, and the new handle is nobody else's.
    unsafe { OpenProcess(rights.number(), false, pid) }.ok().map(Handle)
}

/// What a call filled: whole eights, as the structures want them.
pub struct Filled {
    room: Zeroizing<Vec<u64>>,
    length: usize,
}

impl Filled {
    fn new(length: usize) -> Self {
        Self { room: Zeroizing::new(vec![0; length.div_ceil(8)]), length }
    }

    fn start(&mut self) -> *mut c_void {
        self.room.as_mut_ptr().cast()
    }

    pub fn block(&self) -> Block<'_> {
        let from = self.room.as_ptr().cast::<u8>();
        let length = self.length.min(self.room.len() * 8);
        // SAFETY: the bytes of the numbers, all of which were set, and no more
        // of them than there are.
        let bytes = unsafe { std::slice::from_raw_parts(from, length) };
        Block { bytes, base: from as u64 }
    }
}

pub const PROCESSES: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(5);
pub const CORES: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(8);
pub const PAGE_FILES: SYSTEM_INFORMATION_CLASS = SYSTEM_INFORMATION_CLASS(18);

/// No answer is longer: a hundred thousand threads take 8 MB.
const LONGEST: usize = 64 << 20;

/// Asks until there is room for the whole answer. `ask` fills what it is given
/// and says how long the answer is, and whether it didn't fit.
fn grown(first: usize, ask: impl Fn(&mut Filled, &mut u32) -> Option<bool>) -> Option<Filled> {
    let mut room = first;
    for _ in 0..6 {
        let mut found = Filled::new(room);
        let mut length = room as u32;
        if ask(&mut found, &mut length)? {
            found.length = length as usize;
            return Some(found);
        }
        // More may have come by the next time.
        room = (length as usize).max(room) + room / 4;
        if room > LONGEST {
            break;
        }
    }
    None
}

pub fn system(what: SYSTEM_INFORMATION_CLASS) -> Option<Filled> {
    grown(if what == PROCESSES { 1 << 20 } else { 16 << 10 }, |found, length| {
        let room = *length;
        // SAFETY: room as long as is said, and a number to be set.
        let status = unsafe { NtQuerySystemInformation(what, found.start(), room, length) };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            return Some(false);
        }
        status.is_ok().then_some(true)
    })
}

pub fn sockets(table: Table) -> Option<Filled> {
    let family = u32::from(if table.is_v6 { AF_INET6.0 } else { AF_INET.0 });
    grown(64 << 10, |found, length| {
        let into = Some(found.start());
        // SAFETY: room as long as is said, which is set to what is needed.
        let answer = unsafe {
            match table.protocol {
                Protocol::Tcp => {
                    GetExtendedTcpTable(into, length, false, family, TCP_TABLE_OWNER_PID_ALL, 0)
                }
                Protocol::Udp => {
                    GetExtendedUdpTable(into, length, false, family, UDP_TABLE_OWNER_PID, 0)
                }
            }
        };
        if answer == ERROR_INSUFFICIENT_BUFFER.0 {
            return Some(false);
        }
        (answer == ERROR_SUCCESS.0).then_some(true)
    })
}

/// When it was started, in tenths of a microsecond since 1601.
pub fn started(process: &Handle) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [created, ended, system, programs] = &mut times;
    // SAFETY: four places to be filled.
    unsafe {
        GetProcessTimes(
            process.0,
            &raw mut *created,
            &raw mut *ended,
            &raw mut *system,
            &raw mut *programs,
        )
    }
    .ok()?;
    Some(u64::from(times[0].dwHighDateTime) << 32 | u64::from(times[0].dwLowDateTime))
}

/// Its number is nobody else's while the handle is open.
pub fn has_ended(process: &Handle) -> bool {
    // SAFETY: the handle is open, with the right to wait for it.
    unsafe { WaitForSingleObject(process.0, 0) == WAIT_OBJECT_0 }
}

pub fn path(process: &Handle) -> Option<String> {
    let mut name = vec![0; 32 << 10];
    let mut length = name.len() as u32;
    let into = PWSTR(name.as_mut_ptr());
    // SAFETY: room as long as is said, and the length that was written.
    unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, into, &raw mut length) }
        .ok()?;
    Some(String::from_utf16_lossy(name.get(..length as usize)?))
}

fn about(process: &Handle, what: i32, length: usize) -> Option<Filled> {
    let mut found = Filled::new(length);
    let mut filled = 0;
    let what = PROCESSINFOCLASS(what);
    // SAFETY: room as long as is said, and a number to be set.
    let status = unsafe {
        NtQueryInformationProcess(process.0, what, found.start(), length as u32, &raw mut filled)
    };
    status.is_ok().then(|| {
        found.length = length.min(filled as usize);
        found
    })
}

/// `PROCESS_BASIC_INFORMATION`, six numbers: the second is where the system's
/// notes on the process are, the last who started it.
fn basics(process: &Handle) -> Option<[u64; 6]> {
    let found = about(process, 0, 48)?;
    found.room.as_slice().first_chunk().copied()
}

/// The number of what started it, whoever has that by now.
pub fn parent(process: &Handle) -> Option<u32> {
    basics(process).map(|basics| basics[5] as u32)
}

pub fn command_line(process: &Handle) -> Option<Zeroizing<Vec<u16>>> {
    const COMMAND_LINE: i32 = 60;
    // A length and an address, and at most 64 KB behind them.
    let found = about(process, COMMAND_LINE, 16 + (64 << 10))?;
    Some(found.block().wide(0))
}

/// As it is now. It is wiped when it is dropped.
pub fn environment(process: &Handle) -> Option<Zeroizing<Vec<u16>>> {
    const PARAMETERS: u64 = 0x20;
    const ENVIRONMENT: u64 = 0x80;
    const ITS_LENGTH: u64 = 0x3f0;
    /// In letters: a megabyte.
    const LONGEST: usize = 512 << 10;
    let number = |at: u64| {
        let mut number = [0_u64];
        read(process, at, &mut number).then_some(number[0]).filter(|number| *number != 0)
    };
    let notes = basics(process)?[1];
    let parameters = number(notes.checked_add(PARAMETERS)?)?;
    let at = number(parameters.checked_add(ENVIRONMENT)?)?;
    let length = number(parameters.checked_add(ITS_LENGTH)?)?;
    let length = usize::try_from(length / 2).ok()?.min(LONGEST);
    let mut found = Zeroizing::new(vec![0_u16; length]);
    read(process, at, &mut found).then_some(found)
}

/// Fills `into` from another process's memory, or says no.
fn read<T: Number>(process: &Handle, at: u64, into: &mut [T]) -> bool {
    let length = size_of_val(into);
    let mut filled = 0;
    // SAFETY: numbers, which any bytes are, and as many as there is room for.
    // The address is the other process's: a wrong one is an error.
    let read = unsafe {
        ReadProcessMemory(
            process.0,
            at as *const c_void,
            into.as_mut_ptr().cast(),
            length,
            Some(&raw mut filled),
        )
    };
    read.is_ok() && filled == length
}

/// Whatever bytes are one.
trait Number {}
impl Number for u16 {}
impl Number for u64 {}

/// Whose it is, by the system's identifier.
pub fn user(process: &Handle) -> Option<Vec<u8>> {
    let mut token = HANDLE::default();
    // SAFETY: the handle is open, and the new one is nobody else's.
    unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &raw mut token) }.ok()?;
    let token = Handle(token);
    // An identifier has 68 bytes at most.
    let mut found = Filled::new(128);
    let mut filled = 0;
    let (room, into) = (found.length as u32, found.start());
    // SAFETY: room as long as is said, and a number to be set.
    unsafe { GetTokenInformation(token.0, TokenUser, Some(into), room, &raw mut filled) }.ok()?;
    found.length = found.length.min(filled as usize);
    found.block().user()
}

/// Whose this process is.
pub fn own_user() -> Option<Vec<u8>> {
    // SAFETY: it says no more than a number that means this process.
    let process = unsafe { GetCurrentProcess() };
    // Not one to be closed.
    user(&std::mem::ManuallyDrop::new(Handle(process)))
}

pub fn user_name() -> Option<String> {
    let mut name = [0; 257];
    let mut length = name.len() as u32;
    // SAFETY: room as long as is said, and the length that was written, with
    // the NUL behind it.
    unsafe { GetUserNameW(Some(PWSTR(name.as_mut_ptr())), &raw mut length) }.ok()?;
    let name = name.get(..(length as usize).checked_sub(1)?)?;
    (!name.is_empty()).then(|| String::from_utf16_lossy(name))
}

/// Nanoseconds that the computer was awake since it started.
pub fn awake() -> u64 {
    let mut time = 0;
    // SAFETY: a number to be set.
    let _ = unsafe { QueryUnbiasedInterruptTime(&raw mut time) };
    time * 100
}

/// Nanoseconds since the computer started, asleep or not.
pub fn since_start() -> u64 {
    // SAFETY: it only gives a number.
    unsafe { QueryInterruptTime() * 100 }
}

pub struct Memory {
    pub all: u64,
    pub free: u64,
    pub cached: u64,
    pub page: u64,
}

pub fn memory() -> Option<Memory> {
    let mut found = PERFORMANCE_INFORMATION::default();
    let length = size_of_val(&found) as u32;
    // SAFETY: a structure of the length that is said.
    if !unsafe { K32GetPerformanceInfo(&raw mut found, length) }.as_bool() {
        return None;
    }
    let bytes = |pages: usize| (pages * found.PageSize) as u64;
    Some(Memory {
        all: bytes(found.PhysicalTotal),
        free: bytes(found.PhysicalAvailable),
        cached: bytes(found.SystemCache),
        page: found.PageSize as u64,
    })
}

pub fn saves_power() -> Option<bool> {
    let mut found = SYSTEM_POWER_STATUS::default();
    // SAFETY: a structure to be filled.
    unsafe { GetSystemPowerStatus(&raw mut found) }.ok()?;
    Some(found.SystemStatusFlag == 1)
}

/// What every network card received and sent.
pub fn network() -> Option<(u64, u64)> {
    const IS_HARDWARE: u8 = 1;
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: a pointer to be set.
    if unsafe { GetIfTable2(&raw mut table) } != ERROR_SUCCESS || table.is_null() {
        return None;
    }
    // SAFETY: the table is there until it is given back below, with as many
    // rows as it says behind its count.
    let sum = unsafe {
        let rows = (&raw const (*table).Table).cast();
        let rows: &[windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2] =
            std::slice::from_raw_parts(rows, (*table).NumEntries as usize);
        // The rest are filters and tunnels, over which the same bytes go.
        let cards =
            rows.iter().filter(|row| row.InterfaceAndOperStatusFlags._bitfield & IS_HARDWARE != 0);
        cards.fold((0_u64, 0_u64), |sum, row| {
            (sum.0.wrapping_add(row.InOctets), sum.1.wrapping_add(row.OutOctets))
        })
    };
    // SAFETY: it is the system's, and nothing refers to it any more.
    unsafe { FreeMibTable(table.cast_const().cast()) };
    Some(sum)
}

/// As a shell says it of what was killed: 128 and 9.
const KILLED: u32 = 137;

pub fn end(process: &Handle) -> Result<(), i32> {
    // SAFETY: the handle is open, with the right to do this.
    unsafe { TerminateProcess(process.0, KILLED) }.map_err(|error| error.code().0)
}

pub fn set_priority(process: &Handle, class: PROCESS_CREATION_FLAGS) -> Result<(), i32> {
    // SAFETY: the handle is open, with the right to do this.
    unsafe { SetPriorityClass(process.0, class) }.map_err(|error| error.code().0)
}
