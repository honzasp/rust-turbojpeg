use std::ffi::CStr;
use crate::common::{Result, Error};
use crate::raw;

#[derive(Debug)]
pub struct Handle {
    ptr: raw::tjhandle,
}

impl Handle {
    pub fn new(init: raw::TJINIT) -> Result<Self> {
        let ptr = unsafe { raw::tj3Init(init as libc::c_int) };
        let mut this = Self { ptr };
        if this.ptr.is_null() {
            return Err(this.get_error())
        }
        Ok(this)
    }

    pub fn get_error(&mut self) -> Error {
        Error::TurboJpegError(self.get_error_message())
    }

    pub fn get_error_message(&mut self) -> String {
        let msg = unsafe { CStr::from_ptr(raw::tj3GetErrorStr(self.ptr)) };
        msg.to_string_lossy().into_owned()
    }

    /// Whether the last error was a warning. TurboJPEG before 3.2.2 also reports a fatal error as a
    /// warning when a warning preceded it.
    pub fn error_is_warning(&mut self) -> bool {
        let code = unsafe { raw::tj3GetErrorCode(self.ptr) };
        code == raw::TJERR_TJERR_WARNING as libc::c_int
    }

    pub fn get(&mut self, param: raw::TJPARAM) -> libc::c_int {
        unsafe { raw::tj3Get(self.ptr, param as libc::c_int) }
    }

    pub fn set(&mut self, param: raw::TJPARAM, value: libc::c_int) -> Result<()> {
        let res = unsafe { raw::tj3Set(self.ptr, param as libc::c_int, value) };
        if res != 0 {
            return Err(self.get_error())
        }
        Ok(())
    }

    pub fn set_max_memory(&mut self, max_bytes: Option<usize>) -> Result<()> {
        let max_memory: i32 = match max_bytes {
            Some(max_bytes) => {
                let max_mib = max_bytes.div_ceil(1024 * 1024).max(1);
                // if the memory limit in MiB overflows `i32`, it is so large that we can just set
                // no limit
                max_mib.try_into().unwrap_or(0)
            },
            None => 0,
        };
        self.set(raw::TJPARAM_TJPARAM_MAXMEMORY, max_memory)
    }

    pub fn set_scaling_factor(&mut self, scaling_factor: raw::tjscalingfactor) -> Result<()> {
        let res = unsafe { raw::tj3SetScalingFactor(self.ptr, scaling_factor) };
        if res != 0 {
            return Err(self.get_error())
        }
        Ok(())
    }

    pub unsafe fn as_ptr(&mut self) -> raw::tjhandle {
        self.ptr
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { raw::tj3Destroy(self.ptr); }
    }
}
