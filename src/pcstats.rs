//! How busy the PC is, for the napping screen (right-click > Extras > PC stats): CPU use since the last look and
//! memory in use, both 0..1. Cheap enough to read on every 2-second poll.

#[derive(Default)]
pub struct Stats {
    /// idle, kernel (idle included) and user time at the last look, in 100 ns units
    last: Option<(u64, u64, u64)>,
    pub cpu: f32,
    pub ram: f32,
}

fn ticks(f: &windows_sys::Win32::Foundation::FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

impl Stats {
    /// A new look: CPU over the time since the last one (0 the first time), memory now.
    pub fn sample(&mut self) {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        use windows_sys::Win32::System::Threading::GetSystemTimes;
        let z = || FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut idle, mut kernel, mut user) = (z(), z(), z());
        if unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0 {
            let now = (ticks(&idle), ticks(&kernel), ticks(&user));
            if let Some((i0, k0, u0)) = self.last {
                let total = (now.1 - k0) + (now.2 - u0);
                if total > 0 {
                    self.cpu = (1.0 - (now.0 - i0) as f64 / total as f64).clamp(0.0, 1.0) as f32;
                }
            }
            self.last = Some(now);
        }
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut m) } != 0 && m.ullTotalPhys > 0 {
            self.ram = (1.0 - m.ullAvailPhys as f64 / m.ullTotalPhys as f64) as f32;
        }
    }
}
