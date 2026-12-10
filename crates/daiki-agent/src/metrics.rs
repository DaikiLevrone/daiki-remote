//! Native Windows metrics for the agent process only.
//! On-demand get_system_metrics parity; never polls workers or employee activity.
#![cfg(windows)]

use std::{ffi::c_void, mem};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FileTime {
    low: u32,
    high: u32,
}
impl FileTime {
    fn ticks(self) -> u64 { ((self.high as u64) << 32) | self.low as u64 }
}

#[repr(C)]
#[derive(Default)]
struct SystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[repr(C)]
#[derive(Default)]
struct ProcessMemoryCountersEx {
    cb: u32,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_usage: usize,
}

#[link(name = "Kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetCurrentProcessId() -> u32;
    fn GetComputerNameW(buffer: *mut u16, length: *mut u32) -> i32;
    fn GetProcessTimes(
        process: *mut c_void,
        creation: *mut FileTime,
        exit: *mut FileTime,
        kernel: *mut FileTime,
        user: *mut FileTime,
    ) -> i32;
    fn GetSystemTimePreciseAsFileTime(timestamp: *mut FileTime);
    fn FileTimeToSystemTime(filetime: *const FileTime, systemtime: *mut SystemTime) -> i32;
}
#[link(name = "Psapi")]
extern "system" {
    fn GetProcessMemoryInfo(process: *mut c_void, counters: *mut ProcessMemoryCountersEx, cb: u32) -> i32;
}

/// Called only in response to an authenticated, allowlisted metric request.
/// No background monitoring or persistent metrics files are created.
pub(crate) fn current_agent_metrics() -> Result<String, String> {
    let mut computer = [0u16; 256];
    let mut name_len = computer.len() as u32;
    // SAFETY: fixed writable buffer and a pointer to its size.
    if unsafe { GetComputerNameW(computer.as_mut_ptr(), &mut name_len) } == 0 {
        return Err("computer_name_unavailable".into());
    }
    let computer = String::from_utf16(&computer[..name_len as usize])
        .map_err(|_| "computer_name_invalid_utf16")?;

    // SAFETY: GetCurrentProcess returns the current process pseudo-handle.
    let handle = unsafe { GetCurrentProcess() };
    let mut memory = ProcessMemoryCountersEx {
        cb: mem::size_of::<ProcessMemoryCountersEx>() as u32,
        ..Default::default()
    };
    // SAFETY: the memory counters are repr(C), initialized and writable.
    let cb = memory.cb;
    if unsafe { GetProcessMemoryInfo(handle, &mut memory, cb) } == 0 {
        return Err("process_memory_unavailable".into());
    }

    let (mut created, mut exited, mut kernel, mut user) =
        (FileTime::default(), FileTime::default(), FileTime::default(), FileTime::default());
    // SAFETY: output pointers refer to valid repr(C) FileTime buffers.
    if unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) } == 0 {
        return Err("process_cpu_unavailable".into());
    }
    let cpu_ms = (kernel.ticks().saturating_add(user.ticks()) as f64) / 10_000.0;

    let mut utc_raw = FileTime::default();
    // SAFETY: valid output pointer; Windows 10/11 support this API.
    unsafe { GetSystemTimePreciseAsFileTime(&mut utc_raw) };
    let mut utc = SystemTime::default();
    // SAFETY: conversion of a valid UTC FILETIME to a SYSTEMTIME struct.
    if unsafe { FileTimeToSystemTime(&utc_raw, &mut utc) } == 0 {
        return Err("utc_time_unavailable".into());
    }
    let fractions = utc_raw.ticks() % 10_000_000;

    Ok(format!(
        "computer={}; pid={}; private_mb={:.2}; working_set_mb={:.2}; cpu_ms={:.0}; utc={:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:07}+00:00",
        computer,
        // SAFETY: parameterless OS read of the current process ID.
        unsafe { GetCurrentProcessId() },
        (memory.private_usage as f64) / 1_048_576.0,
        (memory.working_set_size as f64) / 1_048_576.0,
        cpu_ms,
        utc.year, utc.month, utc.day,
        utc.hour, utc.minute, utc.second, fractions,
    ))
}
