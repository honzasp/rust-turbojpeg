use std::{ptr, slice};
use std::convert::{AsRef, AsMut};
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use crate::common::{Error, Result};
use crate::handle::Handle;
use crate::raw;

/// Owned buffer with JPEG data.
///
/// This represents a memory slice which is owned by TurboJPEG and can be automatically resized
/// when used as an output buffer. You can get a `&[u8]` or `&mut [u8]` from this type, or you can
/// convert it into [`OutputBuf`] using `.into()`.
// TODO: split `len` and `cap`, to allow allocating the buffer without zeroing the bytes.
#[derive(Debug)]
pub struct OwnedBuf {
    ptr: *mut u8,
    len: usize,
}

impl Deref for OwnedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] { unsafe { deref(self.ptr, self.len) } }
}
impl DerefMut for OwnedBuf {
    fn deref_mut(&mut self) -> &mut [u8] { unsafe { deref_mut(self.ptr, self.len) } }
}
impl AsRef<[u8]> for OwnedBuf {
    fn as_ref(&self) -> &[u8] { self.deref() }
}
impl AsMut<[u8]> for OwnedBuf {
    fn as_mut(&mut self) -> &mut [u8] { self.deref_mut() }
}

impl Default for OwnedBuf {
    fn default() -> Self {
        Self::new()
    }
}

impl OwnedBuf {
    /// Creates an empty buffer.
    pub fn new() -> OwnedBuf {
        OwnedBuf { ptr: ptr::null_mut(), len: 0 }
    }

    /// Allocates a buffer with given length.
    ///
    /// Panics if `len` overflows or if the memory cannot be allocated.
    ///
    /// Note that to uphold Rust safety guarantees, we have to zero the allocated memory. This will
    /// be fixed in version 2.0 of this crate.
    pub fn allocate(len: usize) -> OwnedBuf {
        let ptr = unsafe { raw::tj3Alloc(len) };
        assert!(!ptr.is_null(), "tj3Alloc() returned null");
        let mut this = OwnedBuf { ptr: ptr as *mut u8, len };
        this.as_mut().fill(0);
        this
    }

    /// Creates a new buffer copied from a slice.
    pub fn copy_from_slice(data: &[u8]) -> OwnedBuf {
        let buf = Self::allocate(data.len());
        unsafe { ptr::copy_nonoverlapping(data.as_ptr(), buf.ptr, data.len()) }
        buf
    }

    /// Returns the length of the buffer.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Drop for OwnedBuf {
    fn drop(&mut self) {
        unsafe { raw::tj3Free(self.ptr as *mut libc::c_void) };
    }
}



/// Output buffer for JPEG data (borrowed or owned).
///
/// When compressing or transforming images, we need a memory buffer to store the compressed JPEG
/// data. This buffer comes in two variants, which are similar to `Cow::Borrowed` and `Cow::Owned`
/// from the standard library:
///
/// - Borrowed buffer wraps a `&mut [u8]`, preallocated slice of fixed size provided by you. When
///   using a borrowed buffer, TurboJPEG cannot resize the buffer, so the operation will fail if the
///   output does not fit into the buffer.
///
/// - Owned buffer wraps an [`OwnedBuf`], owned memory buffer allocated by TurboJPEG. We will
///   automatically reallocate the buffer to the size of the compressed data, so you don't have to
///   worry about its size.
///
/// The lifetime parameter `'a` tracks the lifetime of the borrowed slice. In the case of owned
/// buffer, the lifetime can be `'static`.
///
/// Due to [a bug][issue-51] in TurboJPEG 3.0, if the length of the borrowed buffer is smaller than
/// the maximum possible length of the JPEG data, we have to allocate an owned buffer and then copy
/// its contents into the borrowed buffer, even if the actual JPEG data would in fact fit into the
/// borrowed buffer.
///
/// [issue-51]: https://github.com/honzasp/rust-turbojpeg/issues/51
#[derive(Debug)]
pub struct OutputBuf<'a> {
    ptr: *mut u8,
    len: usize,
    is_owned: bool,
    _phantom: PhantomData<&'a mut [u8]>,
}

impl<'a> Deref for OutputBuf<'a> {
    type Target = [u8];
    fn deref(&self) -> &[u8] { unsafe { deref(self.ptr, self.len) } }
}
impl<'a> DerefMut for OutputBuf<'a> {
    fn deref_mut(&mut self) -> &mut [u8] { unsafe { deref_mut(self.ptr, self.len) } }
}
impl<'a> AsRef<[u8]> for OutputBuf<'a> {
    fn as_ref(&self) -> &[u8] { self.deref() }
}
impl<'a> AsMut<[u8]> for OutputBuf<'a> {
    fn as_mut(&mut self) -> &mut [u8] { self.deref_mut() }
}


impl<'a> OutputBuf<'a> {
    /// Converts a slice into a borrowed `OutputBuf`.
    pub fn borrowed(slice: &'a mut [u8]) -> OutputBuf<'a> {
        OutputBuf {
            ptr: slice.as_mut_ptr(),
            len: slice.len(),
            is_owned: false,
            _phantom: PhantomData,
        }
    }

    /// Converts an `OwnedBuf` into an owned `OutputBuf`.
    pub fn owned(mut buf: OwnedBuf) -> OutputBuf<'a> {
        let OwnedBuf { ptr, len } = buf;
        buf.ptr = ptr::null_mut(); // do not free the pointer in the OwnedBuf destructor
        OutputBuf {
            ptr,
            len,
            is_owned: true,
            _phantom: PhantomData,
        }
    }

    /// Creates an empty owned buffer.
    // TODO: rename this to `empty()` or `new()`
    pub fn new_owned() -> OutputBuf<'a> {
        Self::owned(OwnedBuf::new())
    }

    /// Allocates an owned buffer with given length.
    ///
    /// # Note
    ///
    /// Due to questionable API design in TurboJPEG, we cannot safely use a preallocated owned
    /// buffer as an output for JPEG data, so this function is almost always useless.
    ///
    /// Due to questionable API design of this crate, we have to zero the allocated memory.
    ///
    /// Both these issues will be fixed in version 2.0 of this crate.
    pub fn allocate_owned(len: usize) -> OutputBuf<'a> {
        Self::owned(OwnedBuf::allocate(len))
    }

    /// Returns the length of the buffer.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Converts this buffer into an owned buffer.
    ///
    /// If `self` is owned, this is a trivial operation, otherwise we must copy the data from the
    /// borrowed slice into a new owned buffer.
    pub fn into_owned(mut self) -> OwnedBuf {
        let OutputBuf { ptr, len, is_owned, .. } = self;
        if is_owned {
            self.ptr = ptr::null_mut(); // do not free the pointer in destructor of `self`
            OwnedBuf { ptr, len }
        } else {
            OwnedBuf::copy_from_slice(self.as_ref())
        }
    }
}

impl<'a> Drop for OutputBuf<'a> {
    fn drop(&mut self) {
        if self.is_owned {
            unsafe { raw::tj3Free(self.ptr as *mut libc::c_void) };
        }
    }
}

impl<'a> From<&'a mut [u8]> for OutputBuf<'a> {
    fn from(slice: &'a mut [u8]) -> OutputBuf<'a> {
        OutputBuf::borrowed(slice)
    }
}

impl From<OwnedBuf> for OutputBuf<'static> {
    fn from(buf: OwnedBuf) -> OutputBuf<'static> {
        OutputBuf::owned(buf)
    }
}

unsafe fn deref<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len != 0 {
        debug_assert!(!ptr.is_null());
        slice::from_raw_parts(ptr, len)
    } else {
        &[]
    }
}

unsafe fn deref_mut<'a>(ptr: *mut u8, len: usize) -> &'a mut [u8] {
    if len != 0 {
        debug_assert!(!ptr.is_null());
        slice::from_raw_parts_mut(ptr, len)
    } else {
        &mut []
    }
}

pub unsafe fn with_output_buf(
    handle: &mut Handle,
    max_output_len: usize,
    output: &mut OutputBuf,
    f: impl FnOnce(raw::tjhandle, *mut *mut u8, *mut usize) -> libc::c_int,
) -> Result<()> {
    // see:
    // - https://github.com/honzasp/rust-turbojpeg/issues/50
    // - https://github.com/honzasp/rust-turbojpeg/issues/51
    let res =
        if !output.is_owned && output.len >= max_output_len {
            // we can safely let TurboJPEG encode into the passed buffer with NOREALLOC=1
            handle.set(raw::TJPARAM_TJPARAM_NOREALLOC, 1)?;
            assert!(!output.ptr.is_null());
            let mut output_ptr = output.ptr;
            let mut output_len = output.len;
            let res = f(handle.as_ptr(), &mut output_ptr, &mut output_len);

            assert!(
                output.ptr == output_ptr,
                "TurboJPEG changed the output pointer (jpegBuf), even though TJPARAM_NOREALLOC was set to 1",
            );
            assert!(
                output_len <= output.len,
                "TurboJPEG wrote more bytes into the output buffer than it should have",
            );
            output.len = output_len;

            res
        } else {
            // we have to ignore any buffer that was passed, we need to let TurboJPEG allocate a
            // new output buffer instead
            handle.set(raw::TJPARAM_TJPARAM_NOREALLOC, 0)?;
            let mut output_ptr = ptr::null_mut();
            let mut output_len = 0;
            let res = f(handle.as_ptr(), &mut output_ptr, &mut output_len);

            assert!(
                output_len == 0 || !output_ptr.is_null(),
                "TurboJPEG reported nonzero output length but the output buffer is null",
            );
            let actual_output = OwnedBuf { ptr: output_ptr, len: output_len };

            if res == 0 {
                if output.is_owned {
                    // replace the owned buffer with another owned buffer
                    *output = OutputBuf::owned(actual_output);
                } else if output.len >= actual_output.len {
                    // copy from actual to desired output
                    output[..actual_output.len()].copy_from_slice(&actual_output);
                    output.len = actual_output.len;
                } else {
                    // fpr backward compatiblity, return the same error that TurboJPEG >3.0.x would
                    // return if the output buffer is not large enough
                    // TODO: change this to a new variant of the `Error` enum
                    return Err(Error::TurboJpegError("Buffer passed to JPEG library is too small".to_owned()))
                }
            }
            res
        };

    if res != 0 {
        output.len = 0;
        return Err(handle.get_error())
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_owned_output_into_owned() {
        // create an owned `OutputBuf`
        let mut output_buf = OutputBuf::allocate_owned(1000);
        for i in 0..1000 {
            output_buf[i] = (i * 13) as u8;
        }

        // check that `.into_owned()` keeps the buffer unchanged
        let owned_buf = output_buf.into_owned();
        assert_eq!(owned_buf.len(), 1000);
        for i in 0..1000 {
            assert_eq!(owned_buf[i], (i * 13) as u8);
        }
    }

    #[test]
    fn test_borrowed_output_into_owned() {
        // generate some data
        let mut data = (0..1000).map(|i| (i * 17) as u8).collect::<Vec<u8>>();

        // create a borrowed output buf and turn it into an owned buf
        let output_buf = OutputBuf::borrowed(&mut data);
        let owned_buf = output_buf.into_owned();

        // check that the owned buf has the same data
        assert_eq!(owned_buf.as_ref(), data.as_slice());
    }
}
