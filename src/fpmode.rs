//! Every thread Plume starts computes like the thread that started it.
//!
//! On Windows with the GNU toolchain, `f64::powf` and `f64::exp` come from MinGW's maths library,
//! which uses x87 instructions, and those round to the precision set in the thread's x87 control
//! word. Windows starts the main thread at extended precision but every other thread at double
//! precision, so the same `x.powf(y)` could differ in its last bit depending on which thread ran
//! it. A thread Plume starts therefore takes its starter's control words first thing; then no
//! result depends on how work is split across threads. Everywhere else (MSVC, Linux, macOS) the
//! maths does not depend on the thread, and this compiles to nothing.

/// The floating-point mode of a thread: on Windows-GNU x86, its x87 control word and the control
/// bits of its SSE control register.
#[derive(Clone, Copy)]
pub struct FpMode {
    #[cfg(all(windows, target_env = "gnu", any(target_arch = "x86_64", target_arch = "x86")))]
    x87: u16,
    #[cfg(all(windows, target_env = "gnu", any(target_arch = "x86_64", target_arch = "x86")))]
    sse: u32,
}

/// The calling thread's mode, to hand to a thread it starts.
#[cfg(all(windows, target_env = "gnu", any(target_arch = "x86_64", target_arch = "x86")))]
pub fn current() -> FpMode {
    let (mut x87, mut sse) = (0u16, 0u32);
    // SAFETY: both instructions only store a control register to the given local.
    unsafe {
        std::arch::asm!("fnstcw [{}]", in(reg) &mut x87, options(nostack, preserves_flags));
        std::arch::asm!("stmxcsr [{}]", in(reg) &mut sse, options(nostack, preserves_flags));
    }
    // Leave out the sticky exception flags: only the control bits are the mode.
    FpMode { x87, sse: sse & !0x3F }
}

#[cfg(not(all(windows, target_env = "gnu", any(target_arch = "x86_64", target_arch = "x86"))))]
pub fn current() -> FpMode {
    FpMode {}
}

impl FpMode {
    /// Makes the calling thread compute in this mode.
    #[cfg(all(windows, target_env = "gnu", any(target_arch = "x86_64", target_arch = "x86")))]
    pub fn apply(self) {
        // SAFETY: loads control words read by `current` on another thread of this program; they
        // set rounding and precision only, and keep every exception masked as it was there.
        unsafe {
            std::arch::asm!("fldcw [{}]", in(reg) &self.x87, options(nostack, readonly, preserves_flags));
            std::arch::asm!("ldmxcsr [{}]", in(reg) &self.sse, options(nostack, readonly, preserves_flags));
        }
    }

    #[cfg(not(all(windows, target_env = "gnu", any(target_arch = "x86_64", target_arch = "x86"))))]
    pub fn apply(self) {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_started_thread_computes_like_its_starter() {
        let sums = || (1..20000u32).map(|i| f64::from(i) * 0.000123 + 0.37).fold(0u64, |h, x| h.wrapping_mul(1_000_003).wrapping_add(x.powf(1.25).to_bits() ^ x.exp().to_bits()));
        #[cfg(all(windows, target_env = "gnu", any(target_arch = "x86_64", target_arch = "x86")))]
        {
            // Test threads start at double precision: switch to extended, as a main thread has it,
            // and make sure a thread that does not take the mode really computes differently.
            super::FpMode { x87: 0x037F, ..super::current() }.apply();
            let plain = std::thread::spawn(sums).join().unwrap();
            assert_ne!(sums(), plain, "pow and exp did not depend on the thread: this test would show nothing");
        }
        let here = sums();
        let mode = super::current();
        let there = std::thread::spawn(move || {
            mode.apply();
            sums()
        })
        .join()
        .unwrap();
        assert_eq!(here, there);
    }
}
