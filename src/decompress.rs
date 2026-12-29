use std::convert::TryInto as _;
use std::fmt;
use crate::{Image, YuvImage, raw};
use crate::common::{PixelFormat, Subsamp, Colorspace, Result, Error};
use crate::handle::Handle;
use crate::image_internal::yuv_pixels_len;

/// Decompresses JPEG data into raw pixels.
#[derive(Debug)]
#[doc(alias = "tjhandle")]
pub struct Decompressor {
    handle: Handle,
    scaling_factor: ScalingFactor,
    accept_warnings: bool,
    warning: Option<String>,
}

unsafe impl Send for Decompressor {}

/// JPEG header that describes the compressed image.
///
/// The header can be obtained without decompressing the image by calling
/// [`Decompressor::read_header()`] or [`read_header()`][crate::read_header].
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct DecompressHeader {
    /// Width of the image in pixels (number of columns).
    #[doc(alias = "TJPARAM_JPEGWIDTH")]
    pub width: usize,

    /// Height of the image in pixels (number of rows).
    #[doc(alias = "TJPARAM_JPEGHEIGHT")]
    pub height: usize,

    /// Chrominance subsampling that is used in the compressed image.
    #[doc(alias = "TJPARAM_SUBSAMP")]
    pub subsamp: Subsamp,

    /// Colorspace of the compressed image.
    #[doc(alias = "TJPARAM_COLORSPACE")]
    pub colorspace: Colorspace,

    /// Is the image lossless JPEG?
    #[doc(alias = "TJPARAM_LOSSLESS")]
    pub is_lossless: bool,

    /// Is the image a progressive JPEG?
    #[doc(alias = "TJPARAM_PROGRESSIVE")]
    pub is_progressive: bool,

    /// Does the image use arithmetic entropy coding (`true`) or Huffman entropy coding (`false`)?
    #[doc(alias = "TJPARAM_ARITHMETIC")]
    pub is_arithmetic: bool,
}

/// Fractional scaling factor.
///
/// TurboJPEG can efficiently scale a JPEG image when decompressing. The scaling is implemented in
/// the DCT algorithm, so scaling factors are limited to multiples of 1/8. Use
/// [`Decompressor::supported_scaling_factors()`] to get the list of all scaling factors supported
/// by the decompressor.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[doc(alias = "tjscalingfactor")]
pub struct ScalingFactor {
    num: usize,
    denom: usize,
}

impl ScalingFactor {
    /// 1x scaling (no effect).
    pub const ONE: Self = Self { num: 1, denom: 1 };
    /// 1/2x scaling factor.
    pub const ONE_HALF: Self = Self { num: 1, denom: 2 };
    /// 1/4x scaling factor.
    pub const ONE_QUARTER: Self = Self { num: 1, denom: 4 };
    /// 1/8x scaling factor.
    pub const ONE_EIGHTH: Self = Self { num: 1, denom: 8 };
    /// 2x scaling factor.
    pub const TWO: Self = Self { num: 2, denom: 1 };

    /// Create a scaling factor from `num`-erator and `denom`-inator.
    ///
    /// We will simplify the fraction, so the numerator and denominator of the resulting fraction
    /// might be different from what you pass.
    ///
    /// # Example
    ///
    /// ```
    /// let s = turbojpeg::ScalingFactor::new(12, 8);
    /// assert_eq!(s.num(), 3);
    /// assert_eq!(s.denom(), 2);
    /// ```
    pub fn new(num: usize, denom: usize) -> Self {
        let gcd = gcd::binary_usize(num, denom);
        Self { num: num / gcd, denom: denom / gcd }
    }

    /// Get the numerator (the "3" in "3/4").
    pub fn num(&self) -> usize {
        self.num
    }

    /// Get the denominator (the "4" in "3/4").
    pub fn denom(&self) -> usize {
        self.denom
    }

    /// Compute the value of `dimension` scaled by this scaling factor.
    ///
    /// # Example
    ///
    /// ```
    /// assert_eq!(turbojpeg::ScalingFactor::ONE_QUARTER.scale(400), 100);
    /// assert_eq!(turbojpeg::ScalingFactor::ONE_QUARTER.scale(5), 2);
    /// assert_eq!(turbojpeg::ScalingFactor::new(7, 8).scale(20), 18);
    /// ```
    #[doc(alias = "TJSCALED")]
    pub fn scale(&self, dimension: usize) -> usize {
        (dimension * self.num).div_ceil(self.denom)
    }
}

impl fmt::Display for ScalingFactor {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/{}", self.num, self.denom)
    }
}

impl DecompressHeader {
    /// Scale the image size (width, height) in the header by the scaling factor.
    ///
    /// # Example
    ///
    /// ```
    /// // read JPEG header from file
    /// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
    /// let header = turbojpeg::read_header(&jpeg_data)?;
    /// assert_eq!((header.width, header.height), (384, 256));
    ///
    /// // scale the header
    /// let scale_factor = turbojpeg::ScalingFactor::ONE_HALF;
    /// let scaled_header = header.scaled(scale_factor);
    /// assert_eq!((scaled_header.width, scaled_header.height), (192, 128));
    ///
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[doc(alias = "TJSCALED")]
    pub fn scaled(&self, factor: ScalingFactor) -> Self {
        Self {
            width: factor.scale(self.width),
            height: factor.scale(self.height),
            .. *self
        }
    }
}

impl Decompressor {
    /// Create a new decompressor instance.
    #[doc(alias = "tj3Init")]
    pub fn new() -> Result<Decompressor> {
        let handle = Handle::new(raw::TJINIT_TJINIT_DECOMPRESS)?;
        Ok(Self { handle, scaling_factor: ScalingFactor::ONE, accept_warnings: false, warning: None })
    }

    /// Accept JPEG data that decodes with warnings, such as truncated or slightly corrupt files.
    ///
    /// By default (`false`), any warning from TurboJPEG makes [`read_header()`][Self::read_header],
    /// [`decompress()`][Self::decompress] and [`decompress_to_yuv()`][Self::decompress_to_yuv]
    /// return an error. When enabled, these methods succeed if TurboJPEG only warned, and
    /// [`warning()`][Self::warning] returns the first warning so that the caller can decide whether
    /// the output is usable. Fatal errors are still returned as errors.
    ///
    /// TurboJPEG reports only the first warning of each call, so later warnings in the same data are
    /// not visible. TurboJPEG also reports a fatal error that follows a warning as a warning, with
    /// the fatal error's message. `read_header()` detects this because no header was read, but the
    /// decompression functions then succeed with incomplete output. It is up to the caller to
    /// examine the warning message and decide whether the data is usable or not.
    ///
    /// # Example
    ///
    /// ```
    /// // read JPEG data from file and cut off its end
    /// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
    /// let truncated = &jpeg_data[..jpeg_data.len() / 2];
    ///
    /// let mut decompressor = turbojpeg::Decompressor::new()?;
    /// let header = decompressor.read_header(truncated)?;
    /// let mut image = turbojpeg::Image {
    ///     pixels: vec![0; 3 * header.width * header.height],
    ///     width: header.width,
    ///     pitch: 3 * header.width,
    ///     height: header.height,
    ///     format: turbojpeg::PixelFormat::RGB,
    /// };
    /// assert!(decompressor.decompress(truncated, image.as_deref_mut()).is_err());
    ///
    /// // with warnings accepted, the visible part of the image is decoded
    /// decompressor.set_accept_warnings(true);
    /// decompressor.decompress(truncated, image.as_deref_mut())?;
    /// assert_eq!(decompressor.warning(), Some("Premature end of JPEG file"));
    ///
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[doc(alias = "tj3GetErrorCode")]
    pub fn set_accept_warnings(&mut self, accept_warnings: bool) {
        self.accept_warnings = accept_warnings;
    }

    /// The first warning of the last successful call when warnings are accepted.
    ///
    /// See [`set_accept_warnings()`][Self::set_accept_warnings].
    #[doc(alias = "tj3GetErrorStr")]
    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    /// Run a TurboJPEG function that returns 0 on success, applying the warning policy.
    fn run(&mut self, call: impl FnOnce(&mut Handle) -> libc::c_int) -> Result<()> {
        self.warning = None;
        let res = call(&mut self.handle);
        self.warning = check_warning(&mut self.handle, res, self.accept_warnings)?;
        Ok(())
    }

    /// Read the JPEG header without decompressing the image.
    ///
    /// # Example
    ///
    /// ```
    /// // read JPEG data from file
    /// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
    ///
    /// // initialize a decompressor
    /// let mut decompressor = turbojpeg::Decompressor::new()?;
    ///
    /// // read the JPEG header
    /// let header = decompressor.read_header(&jpeg_data)?;
    /// assert_eq!((header.width, header.height), (384, 256));
    ///
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[doc(alias = "tj3DecompressHeader")]
    pub fn read_header(&mut self, jpeg_data: &[u8]) -> Result<DecompressHeader> {
        let jpeg_data_len = jpeg_data.len().try_into()
            .map_err(|_| Error::IntegerOverflow("jpeg_data.len()"))?;

        // Always use a new handle, because `tj3DecompressHeader()` is not safe to call repeatedly:
        //
        // - It can return without updating the parameters in the handle, and we cannot always tell
        // from the returned value. We would then return the header of a previous image.
        // - Before TurboJPEG 3.2.1, it does not reset the handle after a fatal error, so the next call
        // would continue in the middle of the invalid header.
        //
        // https://github.com/honzasp/rust-turbojpeg/issues/55
        self.warning = None;
        let mut handle = Handle::new(raw::TJINIT_TJINIT_DECOMPRESS)?;
        let res = unsafe {
            raw::tj3DecompressHeader(handle.as_ptr(), jpeg_data.as_ptr(), jpeg_data_len)
        };
        self.warning = check_warning(&mut handle, res, self.accept_warnings)?;

        // The width in a new handle is -1 until a header is read.
        let width = handle.get(raw::TJPARAM_TJPARAM_JPEGWIDTH);
        if width <= 0 {
            return Err(match self.warning.take() {
                // a fatal error after an accepted warning leaves its message in the warning
                Some(message) => Error::TurboJpegError(message),
                None => Error::NoImage,
            })
        }
        let width = width.try_into().map_err(|_| Error::IntegerOverflow("width"))?;
        let height = handle.get(raw::TJPARAM_TJPARAM_JPEGHEIGHT)
            .try_into().map_err(|_| Error::IntegerOverflow("height"))?;
        let subsamp = Subsamp::from_int(handle.get(raw::TJPARAM_TJPARAM_SUBSAMP))?;
        let colorspace = Colorspace::from_int(handle.get(raw::TJPARAM_TJPARAM_COLORSPACE))?;
        let is_lossless = handle.get(raw::TJPARAM_TJPARAM_LOSSLESS) != 0;
        let is_progressive = handle.get(raw::TJPARAM_TJPARAM_PROGRESSIVE) != 0;
        let is_arithmetic = handle.get(raw::TJPARAM_TJPARAM_ARITHMETIC) != 0;
        Ok(DecompressHeader {
            width, height, subsamp, colorspace,
            is_lossless, is_progressive, is_arithmetic,
        })
    }

    /// Set scaling factor for subsequent decompression operations.
    ///
    /// Only the scaling factors returned by
    /// [`supported_scaling_factors()`][Self::supported_scaling_factors()] are supported, and a
    /// scaling factor can only be used when decompressing lossy JPEG images.
    ///
    /// # Example
    ///
    /// ```
    /// // read JPEG data from file
    /// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
    ///
    /// // initialize a decompressor with the scaling factor
    /// let mut decompressor = turbojpeg::Decompressor::new()?;
    /// let scaling = turbojpeg::ScalingFactor::ONE_HALF;
    /// decompressor.set_scaling_factor(scaling);
    ///
    /// // read the JPEG header and downscale the width and height
    /// let scaled_header = decompressor.read_header(&jpeg_data)?.scaled(scaling);
    ///
    /// // initialize the image (Image<Vec<u8>>)
    /// let mut image = turbojpeg::Image {
    ///     pixels: vec![0; 4 * scaled_header.width * scaled_header.height],
    ///     width: scaled_header.width,
    ///     pitch: 4 * scaled_header.width, // size of one image row in memory
    ///     height: scaled_header.height,
    ///     format: turbojpeg::PixelFormat::RGBA,
    /// };
    ///
    /// // decompress the JPEG into the image
    /// // (we use as_deref_mut() to convert from &mut Image<Vec<u8>> into Image<&mut [u8]>)
    /// decompressor.decompress(&jpeg_data, image.as_deref_mut())?;
    /// assert_eq!(&image.pixels[0..5], &[125, 121, 92, 255, 127]);
    ///
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[doc(alias = "tj3SetScalingFactor")]
    pub fn set_scaling_factor(&mut self, scaling_factor: ScalingFactor) -> Result<()> {
        let num: libc::c_int = scaling_factor.num.try_into()
            .map_err(|_| Error::IntegerOverflow("num"))?;
        let denom: libc::c_int = scaling_factor.denom.try_into()
            .map_err(|_| Error::IntegerOverflow("denom"))?;
        self.handle.set_scaling_factor(raw::tjscalingfactor { num, denom })?;
        self.scaling_factor = scaling_factor;
        Ok(())
    }

    /// Get the scaling factor set by [`set_scaling_factor()`][Self::set_scaling_factor()].
    pub fn scaling_factor(&self) -> ScalingFactor {
        self.scaling_factor
    }

    /// Enable/disable the faster chrominance upsampling algorithm.
    ///
    /// When disabled (default), the decompressor uses smooth upsampling when decompressing an image
    /// that was encoded with chrominance subsampling. This reduces upsampling artifacts in the
    /// output image.
    ///
    /// When enabled, the decompressor will use the fastest available upsampling algorithm.
    #[doc(alias = "TJPARAM_FASTUPSAMPLE")]
    pub fn set_fast_upsample(&mut self, fast_upsample: bool) -> Result<()> {
        self.handle.set(raw::TJPARAM_TJPARAM_FASTUPSAMPLE, fast_upsample as libc::c_int)
    }

    /// Set the limit on the number of allowed progressive scans in the decoded image.
    ///
    /// The primary purpose of this method is to guard against an exploit of progressive JPEG
    /// encoding described in [this
    /// report](https://libjpeg-turbo.org/pmwiki/uploads/About/TwoIssueswiththeJPEGStandard.pdf)
    ///
    /// The default value is 0, which means no limit.
    ///
    /// # Example
    ///
    /// ```
    /// // compress an image with progressive encoding
    /// let mut image = turbojpeg::Image::mandelbrot(1000, 1000, turbojpeg::PixelFormat::RGB);
    /// let mut compressor = turbojpeg::Compressor::new()?;
    /// compressor.set_progressive(true)?;
    /// compressor.set_quality(99)?;
    /// let jpeg_data = compressor.compress_to_vec(image.as_deref())?;
    ///
    /// // decompressing with low scan limit fails
    /// let mut decompressor = turbojpeg::Decompressor::new()?;
    /// decompressor.set_scan_limit(1)?;
    /// assert!(decompressor.decompress(&jpeg_data, image.as_deref_mut()).is_err());
    ///
    /// // but it succeeds when the scan limit is sufficient
    /// decompressor.set_scan_limit(100)?;
    /// assert!(decompressor.decompress(&jpeg_data, image.as_deref_mut()).is_ok());
    ///
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    // TODO: change this method to accept `Option<u32>` instead of treating 0 as no limit
    #[doc(alias = "TJPARAM_SCANLIMIT")]
    pub fn set_scan_limit(&mut self, scan_limit: u32) -> Result<()> {
        let scan_limit = scan_limit.try_into().map_err(|_| Error::IntegerOverflow("scan limit"))?;
        self.handle.set(raw::TJPARAM_TJPARAM_SCANLIMIT, scan_limit)
    }

    /// Set the memory limit for intermediate buffers.
    ///
    /// This limits the size of intermediate memory buffers that TurboJPEG will use for progressive
    /// JPEG decoding.
    ///
    /// The memory limit is passed as bytes, but this function will round it up to an integer
    /// multiple of 1 MiB (1024 * 1024 bytes) to pass it to TurboJPEG. The minimum limit is 1 MiB.
    /// If set to `None`, no limit is applied (default).
    ///
    /// # Example
    ///
    /// ```
    /// // compress an image with progressive encoding
    /// let mut image = turbojpeg::Image::mandelbrot(500, 500, turbojpeg::PixelFormat::RGB);
    /// let mut compressor = turbojpeg::Compressor::new()?;
    /// compressor.set_progressive(true)?;
    /// let jpeg_data = compressor.compress_to_vec(image.as_deref())?;
    ///
    /// // decompressing with low memory limit fails
    /// let mut decompressor = turbojpeg::Decompressor::new()?;
    /// decompressor.set_max_memory(Some(1024 * 1024))?;
    /// assert!(decompressor.decompress(&jpeg_data, image.as_deref_mut()).is_err());
    ///
    /// // but it succeeds when the memory limit is high enough
    /// decompressor.set_max_memory(Some(10 * 1024 * 1024))?;
    /// assert!(decompressor.decompress(&jpeg_data, image.as_deref_mut()).is_ok());
    ///
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[doc(alias = "TJPARAM_MAXMEMORY")]
    pub fn set_max_memory(&mut self, max_bytes: Option<usize>) -> Result<()> {
        self.handle.set_max_memory(max_bytes)
    }

    /// Decompress a JPEG image in `jpeg_data` into `output`.
    ///
    /// The decompressed image is stored in the pixel data of the given `output` image, which must
    /// be fully initialized by the caller. Use [`read_header()`](Decompressor::read_header) to
    /// determine the image size before calling this method.
    ///
    /// # Example
    ///
    /// ```
    /// // read JPEG data from file
    /// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
    ///
    /// // initialize a decompressor
    /// let mut decompressor = turbojpeg::Decompressor::new()?;
    ///
    /// // read the JPEG header
    /// let header = decompressor.read_header(&jpeg_data)?;
    ///
    /// // initialize the image (Image<Vec<u8>>)
    /// let mut image = turbojpeg::Image {
    ///     pixels: vec![0; 4 * header.width * header.height],
    ///     width: header.width,
    ///     pitch: 4 * header.width, // size of one image row in memory
    ///     height: header.height,
    ///     format: turbojpeg::PixelFormat::RGBA,
    /// };
    ///
    /// // decompress the JPEG into the image
    /// // (we use as_deref_mut() to convert from &mut Image<Vec<u8>> into Image<&mut [u8]>)
    /// decompressor.decompress(&jpeg_data, image.as_deref_mut())?;
    /// assert_eq!(&image.pixels[0..4], &[122, 118, 89, 255]);
    ///
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[doc(alias = "tj3Decompress8")]
    pub fn decompress(&mut self, jpeg_data: &[u8], output: Image<&mut [u8]>) -> Result<()> {
        output.assert_valid(output.pixels.len());
        let Image { pixels, width, pitch, height, format } = output;
        let width: libc::c_int = width.try_into().map_err(|_| Error::IntegerOverflow("width"))?;
        let pitch: libc::c_int = pitch.try_into().map_err(|_| Error::IntegerOverflow("pitch"))?;
        let height: libc::c_int = height.try_into().map_err(|_| Error::IntegerOverflow("height"))?;
        let jpeg_data_len: raw::size_t = jpeg_data.len().try_into()
            .map_err(|_| Error::IntegerOverflow("jpeg_data.len()"))?;

        self.check_output_size(jpeg_data, width, height, None)?;

        self.run(|handle| unsafe {
            raw::tj3Decompress8(
                handle.as_ptr(),
                jpeg_data.as_ptr(), jpeg_data_len,
                pixels.as_mut_ptr(), pitch, format as i32,
            )
        })
    }

    /// Decompress a JPEG image in `jpeg_data` into `output` as YUV without changing color space.
    ///
    /// The decompressed image is stored in the pixel data of the given `output` image, which must
    /// be fully initialized by the caller. Use [`read_header()`](Decompressor::read_header) to
    /// determine the image size before calling this method.
    ///
    /// Due to a bug in TurboJPEG versions prior to 3.2.2, images with 4:1:1 subsampling that are at
    /// most 8 pixels wide cannot be decompressed with scaling factor 1/8, this returns
    /// [`Error::CannotScaleNarrowYuv`].
    ///
    /// # Example
    ///
    /// ```
    /// // read JPEG data from file
    /// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
    ///
    /// // initialize a decompressor
    /// let mut decompressor = turbojpeg::Decompressor::new()?;
    ///
    /// // read the JPEG header
    /// let header = decompressor.read_header(&jpeg_data)?;
    /// // calculate YUV pixels length
    /// let align = 4;
    /// let yuv_pixels_len = turbojpeg::yuv_pixels_len(header.width, align, header.height, header.subsamp);
    ///
    /// // initialize the image (YuvImage<Vec<u8>>)
    /// let mut image = turbojpeg::YuvImage {
    ///     pixels: vec![0; yuv_pixels_len.unwrap()],
    ///     width: header.width,
    ///     align,
    ///     height: header.height,
    ///     subsamp: header.subsamp,
    /// };
    ///
    /// // decompress the JPEG into the image
    /// // (we use as_deref_mut() to convert from &mut YuvImage<Vec<u8>> into YuvImage<&mut [u8]>)
    /// decompressor.decompress_to_yuv(&jpeg_data, image.as_deref_mut())?;
    /// assert_eq!(&image.pixels[0..4], &[116, 117, 118, 119]);
    ///
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    #[doc(alias = "tj3DecompressToYUV8")]
    pub fn decompress_to_yuv(&mut self, jpeg_data: &[u8], output: YuvImage<&mut [u8]>) -> Result<()> {
        output.assert_valid(output.pixels.len());
        let YuvImage { pixels, width, align, height, subsamp } = output;
        let width: libc::c_int = width.try_into().map_err(|_| Error::IntegerOverflow("width"))?;
        let align: libc::c_int = align.try_into().map_err(|_| Error::IntegerOverflow("align"))?;
        let height: libc::c_int = height.try_into().map_err(|_| Error::IntegerOverflow("height"))?;
        let jpeg_data_len: raw::size_t = jpeg_data.len().try_into()
            .map_err(|_| Error::IntegerOverflow("jpeg_data.len()"))?;

        let header = self.check_output_size(jpeg_data, width, height, Some(subsamp))?;
        if cannot_scale_narrow_yuv(&header, self.scaling_factor) {
            return Err(Error::CannotScaleNarrowYuv)
        }

        let res = self.run(|handle| unsafe {
            raw::tj3DecompressToYUV8(
                handle.as_ptr(),
                jpeg_data.as_ptr(), jpeg_data_len,
                pixels.as_mut_ptr(), align,
            )
        });
        // do this even if we return an error: TurboJPEG reports warnings after it has written the
        // output
        fill_yuv_padding(pixels, &header, self.scaling_factor, align as usize);
        res
    }

    fn check_output_size(
        &mut self,
        jpeg_data: &[u8],
        width: libc::c_int,
        height: libc::c_int,
        subsamp: Option<Subsamp>
    ) -> Result<DecompressHeader> {
        let header = self.read_header(jpeg_data)?;

        if header.is_lossless && self.scaling_factor != ScalingFactor::ONE {
            return Err(Error::CannotScaleLossless)
        }
        let scaled_width = self.scaling_factor.scale(header.width);
        let scaled_height = self.scaling_factor.scale(header.height);

        if width < scaled_width as i32 || height < scaled_height as i32 {
            return Err(Error::OutputTooSmall(scaled_width as i32, scaled_height as i32))
        }

        if let Some(subsamp) = subsamp {
            if subsamp != header.subsamp {
                return Err(Error::SubsampleMismatch(subsamp, header.subsamp))
            }
        }

        Ok(header)
    }

    /// Get the list of scaling factors supported for decompression.
    ///
    /// At the time of this writing, TurboJPEG supports all multiples of 1/8 between 1/8 and 2 as
    /// scaling factors, but it's unclear whether this is guaranteed to continue to be the case in
    /// all future versions.
    ///
    /// # Example
    ///
    /// ```
    /// let factors = turbojpeg::Decompressor::supported_scaling_factors();
    /// for num in 1..16 {
    ///     let multiple_of_8 = turbojpeg::ScalingFactor::new(num, 8);
    ///     assert!(factors.iter().find(|&f| *f == multiple_of_8).is_some());
    /// }
    /// ```
    #[doc(alias = "tj3GetScalingFactors")]
    pub fn supported_scaling_factors() -> Vec<ScalingFactor> {
        let mut count: libc::c_int = 0;
        let ptr: *const raw::tjscalingfactor = unsafe {
            raw::tj3GetScalingFactors(&mut count as *mut _)
        };
        let count: usize = count.try_into()
            .expect("tj3GetScalingFactors() returned a number that cannot be converted to usize");

        let mut list = Vec::with_capacity(count);
        for i in 0..count {
            let factor = unsafe { ptr.add(i).read() };
            let num: usize = factor.num.try_into()
                .expect("Numerator of a tjscalingfactor cannot be converted to usize");
            let denom: usize = factor.denom.try_into()
                .expect("Denominator of a tjscalingfactor cannot be converted to usize");
            list.push(ScalingFactor { num, denom });
        }
        list
    }
}

/// Check the value returned from a TurboJPEG function, which is 0 on success, applying the warning
/// policy. Returns the accepted warning, if any.
fn check_warning(
    handle: &mut Handle,
    res: libc::c_int,
    accept_warnings: bool,
) -> Result<Option<String>> {
    if res == 0 {
        Ok(None)
    } else if accept_warnings && handle.error_is_warning() {
        Ok(Some(handle.get_error_message()))
    } else {
        Err(handle.get_error())
    }
}

/// Would `tj3DecompressToYUV8()` read past the end of its temporary buffer?
///
/// See <https://github.com/honzasp/rust-turbojpeg/issues/52>
fn cannot_scale_narrow_yuv(header: &DecompressHeader, scaling_factor: ScalingFactor) -> bool {
    header.subsamp == Subsamp::Sub4x1 && header.width <= 8 && scaled_dct_size(scaling_factor) == 1
}

/// Fill the part of the Y plane that was not decoded by `tj3DecompressToYUV8()`.
///
/// The size of the Y plane is padded to a multiple of the subsampling factor, so with a scaling
/// factor other than 1, it can be larger than the decoded DCT blocks. TurboJPEG before 3.2.2 then
/// fills the rest of the plane with unrelated pixels or with uninitialized memory, which we must
/// not expose. We replace it with the nearest decoded pixels. The U and V planes are never larger
/// than the decoded blocks.
///
/// `header` must be the unscaled header of the JPEG image: TurboJPEG uses it to lay out the planes,
/// even if the output image is larger.
///
/// See <https://github.com/honzasp/rust-turbojpeg/issues/52>
fn fill_yuv_padding(
    pixels: &mut [u8],
    header: &DecompressHeader,
    scaling_factor: ScalingFactor,
    align: usize,
) {
    let scaled = header.scaled(scaling_factor);
    let plane_width = scaled.width.next_multiple_of(header.subsamp.width());
    let plane_height = scaled.height.next_multiple_of(header.subsamp.height());
    let stride = plane_width.next_multiple_of(align);

    let dct_size = scaled_dct_size(scaling_factor);
    let decoded_width = plane_width.min(header.width.div_ceil(8) * dct_size);
    let decoded_height = plane_height.min(header.height.div_ceil(8) * dct_size);

    if decoded_width < plane_width {
        for row in pixels.chunks_mut(stride).take(decoded_height) {
            let last_pixel = row[decoded_width - 1];
            row[decoded_width..plane_width].fill(last_pixel);
        }
    }

    let last_row = (decoded_height - 1) * stride;
    for y in decoded_height..plane_height {
        pixels.copy_within(last_row..last_row + plane_width, y * stride);
    }
}

/// Size of a decoded DCT block (which has size 8 in the JPEG) after scaling.
fn scaled_dct_size(scaling_factor: ScalingFactor) -> usize {
    8 * scaling_factor.num / scaling_factor.denom
}

/// Decompress a JPEG image.
///
/// Returns a newly allocated image with the given pixel `format`. If you have specific
/// requirements regarding memory layout or allocations, please see [`Decompressor`].
///
/// # Example
///
/// ```
/// // read JPEG data from file
/// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
///
/// // decompress the JPEG into RGB image
/// let image = turbojpeg::decompress(&jpeg_data, turbojpeg::PixelFormat::RGB)?;
/// assert_eq!(image.format, turbojpeg::PixelFormat::RGB);
/// assert_eq!((image.width, image.height), (384, 256));
/// assert_eq!(image.pixels.len(), 384 * 256 * 3);
///
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn decompress(jpeg_data: &[u8], format: PixelFormat) -> Result<Image<Vec<u8>>> {
    let mut decompressor = Decompressor::new()?;
    let header = decompressor.read_header(jpeg_data)?;

    let pitch = header.width * format.size();
    let mut image = Image {
        pixels: vec![0; header.height * pitch],
        width: header.width,
        pitch,
        height: header.height,
        format,
    };
    decompressor.decompress(jpeg_data, image.as_deref_mut())?;

    Ok(image)
}

/// Decompress a JPEG image to YUV.
///
/// Returns a newly allocated YUV image with row alignment of 4. If you have specific requirements
/// regarding memory layout or allocations, please see [`Decompressor`].
///
/// # Example
///
/// ```
/// // read JPEG data from file
/// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
///
/// // decompress the JPEG into YUV image
/// let image = turbojpeg::decompress_to_yuv(&jpeg_data)?;
/// assert_eq!((image.width, image.height), (384, 256));
/// assert_eq!(image.pixels.len(), 294912);
///
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn decompress_to_yuv(jpeg_data: &[u8]) -> Result<YuvImage<Vec<u8>>> {
    let mut decompressor = Decompressor::new()?;
    let header = decompressor.read_header(jpeg_data)?;
    let align = 4;
    let yuv_pixels_len = yuv_pixels_len(
        header.width,
        align,
        header.height,
        header.subsamp,
    )?;

    let mut yuv_image = YuvImage {
        pixels: vec![0; yuv_pixels_len],
        width: header.width,
        align,
        height: header.height,
        subsamp: header.subsamp,
    };
    decompressor.decompress_to_yuv(jpeg_data, yuv_image.as_deref_mut())?;

    Ok(yuv_image)
}

/// Read the JPEG header without decompressing the image.
///
/// # Example
///
/// ```
/// // read JPEG data from file
/// let jpeg_data = std::fs::read("examples/parrots.jpg")?;
///
/// // read the JPEG header
/// let header = turbojpeg::read_header(&jpeg_data)?;
/// assert_eq!((header.width, header.height), (384, 256));
///
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub fn read_header(jpeg_data: &[u8]) -> Result<DecompressHeader> {
    let mut decompressor = Decompressor::new()?;
    decompressor.read_header(jpeg_data)
}

#[cfg(test)]
mod tests {
    use crate::{Compressor, yuv_pixels_len};
    use super::*;

    // https://github.com/honzasp/rust-turbojpeg/issues/54
    #[test]
    fn test_decompress_to_yuv_subsamp_mismatch() {
        let (w, h) = (32usize, 16usize);
        let mut c = Compressor::new().unwrap();
        c.set_subsamp(Subsamp::None).unwrap(); // 4:4:4 JPEG
        c.set_quality(90).unwrap();
        let img = Image::mandelbrot(w, h, PixelFormat::RGB);
        let jpeg = c.compress_to_vec(img.as_deref()).unwrap();

        let len444 = yuv_pixels_len(w, 4, h, Subsamp::None).unwrap();
        let len420 = yuv_pixels_len(w, 4, h, Subsamp::Sub2x2).unwrap();
        println!("len444={len444} len420={len420} delta={}", len444 - len420);

        const GUARD: usize = 1024;
        let mut buf = vec![0xA5u8; len420 + GUARD];
        let yuv = YuvImage {
            pixels: &mut buf[..len420],
            width: w, align: 4, height: h,
            subsamp: Subsamp::Sub2x2, // declared smaller than the real 4:4:4
        };
        let mut d = Decompressor::new().unwrap();
        let res = d.decompress_to_yuv(&jpeg, yuv);
        println!("decompress_to_yuv -> {res:?}");

        let guard = &buf[len420..];
        let corrupted = guard.iter().filter(|&&b| b != 0xA5).count();
        let last = guard.iter().rposition(|&b| b != 0xA5);
        println!("guard corrupted: {corrupted} bytes, last at +{last:?}");
        assert!(corrupted == 0);
    }

    // https://github.com/honzasp/rust-turbojpeg/issues/52
    #[test]
    fn test_decompress_to_yuv_scaled_fills_padding() {
        const FILL: u8 = 0xa5;
        let scale = ScalingFactor::ONE_EIGHTH;
        let align = 8;

        // every 8x8 block is decoded into one pixel, so the decoded part of the Y plane is `w`x`h`,
        // and the rest is padding
        for (subsamp, w, h) in [
            (Subsamp::Sub2x1, 3, 2),
            (Subsamp::Sub2x2, 1, 1),
            (Subsamp::Sub2x2, 3, 5),
            (Subsamp::Sub1x2, 2, 3),
            (Subsamp::Sub4x1, 5, 3),
            (Subsamp::Sub1x4, 2, 5),
        ] {
            let image = Image::mandelbrot(8 * w, 8 * h, PixelFormat::RGB);
            let mut compressor = Compressor::new().unwrap();
            compressor.set_subsamp(subsamp).unwrap();
            let jpeg_data = compressor.compress_to_vec(image.as_deref()).unwrap();

            let mut decompressor = Decompressor::new().unwrap();
            decompressor.set_scaling_factor(scale).unwrap();
            let mut gray = Image {
                pixels: vec![0; w * h],
                width: w, pitch: w, height: h,
                format: PixelFormat::GRAY,
            };
            decompressor.decompress(&jpeg_data, gray.as_deref_mut()).unwrap();
            let mut yuv = YuvImage {
                pixels: vec![FILL; yuv_pixels_len(w, align, h, subsamp).unwrap()],
                width: w, align, height: h, subsamp,
            };
            decompressor.decompress_to_yuv(&jpeg_data, yuv.as_deref_mut()).unwrap();

            let plane_width = w.next_multiple_of(subsamp.width());
            for y in 0..yuv.y_height() {
                for x in 0..yuv.y_width() {
                    let expected = if x < plane_width {
                        gray.pixels[y.min(h - 1) * w + x.min(w - 1)]
                    } else {
                        FILL // row alignment is not touched
                    };
                    assert_eq!(yuv.pixels[y * yuv.y_width() + x], expected,
                        "wrong pixel at ({x}, {y}) for {subsamp:?} and size {w}x{h}");
                }
            }
        }
    }

    // A JPEG datastream without an image ("tables-only") is valid, but it has no header that we could
    // return. `tj3DecompressHeader()` succeeds and keeps the parameters from the previous image.
    //
    // https://github.com/honzasp/rust-turbojpeg/issues/55
    #[test]
    fn test_read_header_tables_only_after_image() {
        let tables_only = [0xff, 0xd8, 0xff, 0xd9]; // SOI, EOI
        let image = Image::mandelbrot(32, 16, PixelFormat::RGB);
        let jpeg_data = Compressor::new().unwrap().compress_to_vec(image.as_deref()).unwrap();

        // without a previous image, this is an error
        let mut decompressor = Decompressor::new().unwrap();
        let result = decompressor.read_header(&tables_only);
        assert!(matches!(result, Err(Error::NoImage)), "returned {:?} from a new decompressor", result);

        // a previous image must not change that
        decompressor.read_header(&jpeg_data).unwrap();
        let result = decompressor.read_header(&tables_only);
        assert!(matches!(result, Err(Error::NoImage)), "returned {:?} after reading an image", result);
    }

    // An accepted warning that is followed by a fatal error must not hide the error, even when the
    // decompressor still has the parameters from the previous image.
    //
    // https://github.com/honzasp/rust-turbojpeg/issues/55
    #[test]
    fn test_read_header_fatal_error_after_warning_after_image() {
        let bad_jpeg_data = [
            0xff, 0xd8, // SOI
            0x00, 0x00, // extraneous bytes (warning)
            0xff, 0xc5, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0, // SOF5, not supported (fatal error)
        ];
        let image = Image::mandelbrot(32, 16, PixelFormat::RGB);
        let jpeg_data = Compressor::new().unwrap().compress_to_vec(image.as_deref()).unwrap();

        let mut decompressor = Decompressor::new().unwrap();
        decompressor.set_accept_warnings(true);
        decompressor.read_header(&jpeg_data).unwrap();
        let result = decompressor.read_header(&bad_jpeg_data);
        assert!(result.is_err(), "returned {:?} after reading an image", result);
    }

    // After an error in the header, the decompressor must be able to read other images.
    //
    // https://github.com/honzasp/rust-turbojpeg/issues/55
    #[test]
    fn test_reuse_after_header_error() {
        let bad_jpeg_datas: [&[u8]; 3] = [
            // SOI, SOF5 (not supported)
            &[0xff, 0xd8, 0xff, 0xc5, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0],
            // SOI, SOF0 with size 1x1, EOI (no image data)
            &[0xff, 0xd8, 0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0, 0xff, 0xd9],
            // not a JPEG
            b"hello",
        ];
        let image = Image::mandelbrot(32, 16, PixelFormat::RGB);
        let jpeg_data = Compressor::new().unwrap().compress_to_vec(image.as_deref()).unwrap();
        let expected = decompress(&jpeg_data, PixelFormat::RGB).unwrap();

        let mut decompressor = Decompressor::new().unwrap();
        for bad_jpeg_data in bad_jpeg_datas {
            let mut output = expected.clone();
            output.pixels.fill(0);

            assert!(decompressor.read_header(bad_jpeg_data).is_err());
            let header = decompressor.read_header(&jpeg_data).unwrap();
            assert_eq!((header.width, header.height), (32, 16));

            assert!(decompressor.decompress(bad_jpeg_data, output.as_deref_mut()).is_err());
            decompressor.decompress(&jpeg_data, output.as_deref_mut()).unwrap();
            assert_eq!(output.pixels, expected.pixels);
        }
    }
}
