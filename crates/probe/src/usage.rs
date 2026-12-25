use std::time::{Duration, Instant};

use anyhow::Result;
use shadowcut_capture::{Display, GpuDevice};
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::Graphics::Dxgi::{
    DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIDevice,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessHandleCount, GetProcessTimes,
};
use windows::core::Interface;

/// Measures the CPU time and memory of this process.
pub struct UsageMeter {
    started: Instant,
    cpu_at_start: Duration,
}

pub struct Usage {
    /// Share of the whole processor, across all cores.
    pub cpu_percent: f64,
    pub working_set_mb: f64,
    /// The figure Task Manager shows.
    pub private_mb: f64,
}

impl UsageMeter {
    pub fn start() -> Result<Self> {
        Ok(Self {
            started: Instant::now(),
            cpu_at_start: cpu_time()?,
        })
    }

    pub fn read(&self) -> Result<Usage> {
        let cores = std::thread::available_parallelism()?.get() as f64;
        let busy = cpu_time()?.saturating_sub(self.cpu_at_start);
        let memory = memory_counters()?;

        Ok(Usage {
            cpu_percent: busy.as_secs_f64() / self.started.elapsed().as_secs_f64() / cores * 100.0,
            working_set_mb: megabytes(memory.WorkingSetSize),
            private_mb: megabytes(memory.PrivateWorkingSetSize),
        })
    }
}

/// Resources this process still holds.
pub struct Leftovers {
    pub video_memory_mb: f64,
    pub threads: u32,
    pub handles: u32,
    pub private_mb: f64,
}

impl Leftovers {
    pub fn read(display: &Display) -> Result<Self> {
        let mut handles = 0;
        unsafe { GetProcessHandleCount(GetCurrentProcess(), &mut handles) }?;
        Ok(Self {
            video_memory_mb: video_memory_mb(display)?,
            threads: thread_count()?,
            handles,
            private_mb: megabytes(memory_counters()?.PrivateWorkingSetSize),
        })
    }
}

/// Video memory used by this process alone.
fn video_memory_mb(display: &Display) -> Result<f64> {
    let device: IDXGIDevice = GpuDevice::for_display(display)?.device.cast()?;
    let adapter: IDXGIAdapter3 = unsafe { device.GetAdapter() }?.cast()?;
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    unsafe { adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) }?;
    Ok(info.CurrentUsage as f64 / (1024.0 * 1024.0))
}

fn thread_count() -> Result<u32> {
    let own_process = unsafe { GetCurrentProcessId() };
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }?;
    let mut entry = THREADENTRY32 {
        dwSize: size_of::<THREADENTRY32>() as u32,
        ..Default::default()
    };
    let mut count = 0;
    let mut found = unsafe { Thread32First(snapshot, &mut entry) };
    while found.is_ok() {
        count += u32::from(entry.th32OwnerProcessID == own_process);
        found = unsafe { Thread32Next(snapshot, &mut entry) };
    }
    unsafe { CloseHandle(snapshot) }?;
    Ok(count)
}

fn memory_counters() -> Result<PROCESS_MEMORY_COUNTERS_EX2> {
    let mut memory = PROCESS_MEMORY_COUNTERS_EX2::default();
    unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            (&raw mut memory).cast::<PROCESS_MEMORY_COUNTERS>(),
            size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32,
        )
    }?;
    Ok(memory)
}

fn cpu_time() -> Result<Duration> {
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    }?;
    Ok(to_duration(kernel) + to_duration(user))
}

fn to_duration(time: FILETIME) -> Duration {
    let ticks = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Duration::from_nanos(ticks * 100)
}

fn megabytes(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}
