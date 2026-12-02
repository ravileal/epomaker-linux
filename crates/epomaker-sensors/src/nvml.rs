//! NVIDIA GPU telemetry through NVML, loaded at runtime with `dlopen`.
//!
//! Compiled only with the `nvml` feature. The library is opened with
//! `RTLD_NOW` when a sample is taken, so a machine without an NVIDIA driver
//! builds and runs fine: [`read`] returns `None` and the JSON report says the
//! GPU is unavailable instead of inventing a temperature.
//!
//! These values do **not** go into the `0x22` frame. The vendor layout has no
//! GPU field; the panel byte 17 is the CPU package temperature. NVML is here
//! so callers can display or forward GPU data separately.

#![allow(unsafe_code)]

use std::ffi::{c_char, c_int, c_uint, c_void, CString};

use serde::Serialize;

/// NVML return code for success.
const NVML_SUCCESS: c_int = 0;
/// `NVML_TEMPERATURE_GPU`.
const NVML_TEMPERATURE_GPU: c_int = 0;
/// Library names, most specific first.
const LIB_NAMES: [&str; 2] = ["libnvidia-ml.so.1", "libnvidia-ml.so"];

/// `nvmlUtilization_t`.
#[repr(C)]
#[derive(Debug, Default, Clone, Copy)]
struct RawUtilization {
    gpu: c_uint,
    memory: c_uint,
}

/// One GPU reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Gpu {
    /// Device index passed to NVML.
    pub index: u32,
    /// GPU die temperature, °C.
    pub temperature_c: u8,
    /// SM utilization, percent.
    pub utilization_percent: u8,
}

type Init = unsafe extern "C" fn() -> c_int;
type Shutdown = unsafe extern "C" fn() -> c_int;
type GetHandle = unsafe extern "C" fn(c_uint, *mut *mut c_void) -> c_int;
type GetTemperature = unsafe extern "C" fn(*mut c_void, c_int, *mut c_uint) -> c_int;
type GetUtilization = unsafe extern "C" fn(*mut c_void, *mut RawUtilization) -> c_int;

/// Symbols resolved from the driver library.
struct Api {
    init: Init,
    shutdown: Shutdown,
    get_handle: GetHandle,
    get_temperature: GetTemperature,
    get_utilization: GetUtilization,
}

impl Drop for Api {
    fn drop(&mut self) {
        // Best effort: a failed shutdown must not panic on a normal exit path.
        // SAFETY: `shutdown` was resolved from the same library that `init`
        // came from, and is called at most once per successful `init`.
        unsafe {
            let _ = (self.shutdown)();
        }
    }
}

/// A loaded `libnvidia-ml`.
struct Library(*mut c_void);

impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: the handle came from `dlopen` and is closed exactly once.
        unsafe {
            libc::dlclose(self.0);
        }
    }
}

/// Read device `index`, or `None` when NVML is missing or refuses to talk.
pub fn read(index: u32) -> Option<Gpu> {
    let library = Library::open(LIB_NAMES)?;
    let api = library.api()?;
    // SAFETY: signatures come from the NVML headers; each call is checked.
    unsafe {
        if (api.init)() != NVML_SUCCESS {
            return None;
        }
        let mut device: *mut c_void = std::ptr::null_mut();
        if (api.get_handle)(index, &mut device) != NVML_SUCCESS || device.is_null() {
            return None;
        }
        let mut temperature: c_uint = 0;
        if (api.get_temperature)(device, NVML_TEMPERATURE_GPU, &mut temperature) != NVML_SUCCESS {
            return None;
        }
        let mut utilization = RawUtilization::default();
        if (api.get_utilization)(device, &mut utilization) != NVML_SUCCESS {
            return None;
        }
        Some(Gpu {
            index,
            temperature_c: temperature.min(u32::from(u8::MAX)) as u8,
            utilization_percent: utilization.gpu.min(100) as u8,
        })
    }
}

impl Library {
    fn open(names: [&str; 2]) -> Option<Self> {
        for name in names {
            let c_name = CString::new(name).ok()?;
            // SAFETY: valid C string; the returned handle is owned by `Library`.
            let handle =
                unsafe { libc::dlopen(c_name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
            if !handle.is_null() {
                return Some(Library(handle));
            }
        }
        None
    }

    fn api(&self) -> Option<Api> {
        Some(Api {
            init: self.symbol("nvmlInit_v2")?,
            shutdown: self.symbol("nvmlShutdown")?,
            get_handle: self.symbol("nvmlDeviceGetHandleByIndex_v2")?,
            get_temperature: self.symbol("nvmlDeviceGetTemperature")?,
            get_utilization: self.symbol("nvmlDeviceGetUtilizationRates")?,
        })
    }

    fn symbol<T: Copy>(&self, name: &str) -> Option<T> {
        let c_name = CString::new(name).ok()?;
        // SAFETY: `dlsym` with a NUL-terminated name; the caller asserts the
        // symbol's C signature when naming `T` at each call site above.
        let ptr = unsafe { libc::dlsym(self.0, c_name.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        debug_assert_eq!(
            std::mem::size_of::<T>(),
            std::mem::size_of::<*mut c_char>(),
            "function pointers and data pointers share a size on every target this crate supports"
        );
        // SAFETY: the symbol exists and is a function with the declared ABI.
        Some(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_none_not_a_panic() {
        assert!(
            Library::open(["libnvidia-ml-that-does-not-exist.so", "also-missing.so"]).is_none()
        );
    }

    #[test]
    fn reading_a_machine_without_nvml_is_honest() {
        // On a GPU host this returns Some; either way it must not panic and
        // must never fabricate values.
        if let Some(gpu) = read(0) {
            assert!(gpu.temperature_c <= 130, "{gpu:?}");
            assert!(gpu.utilization_percent <= 100);
        }
    }
}
