//! Soundness regression tests: memory-safety bugs reachable from the safe public API.
//!
//! Some of these tests only trigger issues under Valgrind. Run with `JSIMD_FORCENONE=1` to avoid
//! triggering false positives about uninitialized values in the SIMD code in TurboJPEG.
use turbojpeg::{Image, PixelFormat};

/// TurboJPEG remembers the last output buffer that it allocated on a handle and frees it the next
/// time it grows an output buffer on that handle. Buffers that were handed out to Rust as owned
/// buffers must never be freed this way.
///
/// https://github.com/honzasp/rust-turbojpeg/issues/50
mod issue_50 {
    use turbojpeg::{Compressor, OutputBuf, Subsamp, Transform, TransformOp, Transformer};
    use super::*;

    #[test]
    fn reusing_compressor_keeps_other_owned_output_intact() {
        let (small, large) = (small_image(), large_image());
        let mut compressor = Compressor::new().unwrap();

        let mut a = OutputBuf::new_owned();
        let mut b = OutputBuf::new_owned();
        compressor.compress(small.as_deref(), &mut a).unwrap();
        compressor.compress(small.as_deref(), &mut b).unwrap();
        let b_copy = b.to_vec();

        // grows `a`, which must not free the buffer owned by `b`
        compressor.compress(large.as_deref(), &mut a).unwrap();

        assert_eq!(&b[..], &b_copy[..], "contents of `b` changed");
        turbojpeg::read_header(&a).unwrap();
        turbojpeg::read_header(&b).unwrap();
        drop(b);
        drop(a);
    }

    #[test]
    fn reusing_compressor_after_dropping_owned_output() {
        let (small, large) = (small_image(), large_image());
        let mut compressor = Compressor::new().unwrap();

        let first = compressor.compress_to_owned(small.as_deref()).unwrap();
        let mut output = OutputBuf::allocate_owned(16);
        drop(first);

        // grows `output`, which must not free the buffer that was owned by `first`
        compressor.compress(large.as_deref(), &mut output).unwrap();
        turbojpeg::read_header(&output).unwrap();
    }

    #[test]
    fn reusing_transformer_keeps_other_owned_output_intact() {
        let small_jpeg = turbojpeg::compress(small_image().as_deref(), 95, Subsamp::None).unwrap();
        let large_jpeg = turbojpeg::compress(large_image().as_deref(), 95, Subsamp::None).unwrap();
        let transform = Transform::op(TransformOp::Hflip);
        let mut transformer = Transformer::new().unwrap();

        let mut a = OutputBuf::new_owned();
        let mut b = OutputBuf::new_owned();
        transformer.transform(&transform, &small_jpeg, &mut a).unwrap();
        transformer.transform(&transform, &small_jpeg, &mut b).unwrap();
        let b_copy = b.to_vec();

        // grows `a`, which must not free the buffer owned by `b`
        transformer.transform(&transform, &large_jpeg, &mut a).unwrap();

        assert_eq!(&b[..], &b_copy[..], "contents of `b` changed");
        turbojpeg::read_header(&a).unwrap();
        turbojpeg::read_header(&b).unwrap();
        drop(b);
        drop(a);
    }
}

/// TurboJPEG 3.0.x ignores the size of the output buffer when `TJPARAM_NOREALLOC` is set: it assumes
/// that the buffer has at least `tj3JPEGBufSize()` bytes and writes past the end of a shorter one.
///
/// This was fixed in TurboJPEG 3.1, so these tests can fail only when the crate is linked to
/// TurboJPEG 3.0.x (using `TURBOJPEG_SOURCE=pkg-config` or `TURBOJPEG_SOURCE=explicit`).
///
/// https://github.com/honzasp/rust-turbojpeg/issues/51
mod issue_51 {
    use turbojpeg::{Compressor, Result, Subsamp, Transform, Transformer, YuvImage, YuvPlanesImage};
    use super::*;

    const WIDTH: usize = 16;
    const HEIGHT: usize = 16;
    /// Shorter than the headers of any JPEG produced by TurboJPEG.
    const SLICE_LEN: usize = 100;

    /// Calls `encode` with a slice that is too short for the JPEG, and checks that it returns an
    /// error and does not write past the end of the slice.
    fn check_short_slice(encode: impl FnOnce(&mut [u8]) -> Result<usize>) {
        // the slice is followed by enough memory for the largest possible JPEG, so that the write
        // past the end of the slice stays inside of this allocation and we can detect it
        const FILL: u8 = 0xa5;
        let max_len = turbojpeg::compressed_buf_len(WIDTH, HEIGHT, Subsamp::None).unwrap();
        let mut memory = vec![FILL; SLICE_LEN + max_len];

        let result = encode(&mut memory[..SLICE_LEN]);

        let overrun = memory[SLICE_LEN..].iter().rposition(|&byte| byte != FILL).map_or(0, |i| i + 1);
        assert_eq!(overrun, 0, "wrote {} bytes past the end of the slice, returned {:?}", overrun, result);
        assert!(result.is_err(), "returned {:?} for a slice of {} bytes", result, SLICE_LEN);
    }

    #[test]
    fn compress_to_short_slice() {
        let image = Image::mandelbrot(WIDTH, HEIGHT, PixelFormat::RGB);
        let mut compressor = Compressor::new().unwrap();
        check_short_slice(|output| compressor.compress_to_slice(image.as_deref(), output));
    }

    #[test]
    fn compress_yuv_to_short_slice() {
        let pixels = vec![128; 3 * WIDTH * HEIGHT];
        let image = YuvImage {
            pixels: &pixels[..],
            width: WIDTH,
            align: 1,
            height: HEIGHT,
            subsamp: Subsamp::None,
        };
        let mut compressor = Compressor::new().unwrap();
        check_short_slice(|output| compressor.compress_yuv_to_slice(image, output));
    }

    #[test]
    fn compress_yuv_planes_to_short_slice() {
        let plane = vec![128; WIDTH * HEIGHT];
        let image = YuvPlanesImage {
            y_plane: &plane[..],
            u_plane: &plane[..],
            v_plane: &plane[..],
            width: WIDTH,
            height: HEIGHT,
            y_stride: WIDTH,
            u_stride: WIDTH,
            v_stride: WIDTH,
            subsamp: Subsamp::None,
        };
        let mut compressor = Compressor::new().unwrap();
        check_short_slice(|output| compressor.compress_yuv_planes_to_slice(&image, output));
    }

    #[test]
    fn transform_to_short_slice() {
        let image = Image::mandelbrot(WIDTH, HEIGHT, PixelFormat::RGB);
        let jpeg_data = turbojpeg::compress(image.as_deref(), 95, Subsamp::None).unwrap();
        let mut transformer = Transformer::new().unwrap();
        check_short_slice(|output| {
            transformer.transform_to_slice(&Transform::default(), &jpeg_data, output)
        });
    }
}

/// `tj3DecompressToYUVPlanes8()` decodes into a temporary buffer with the size of the decoded DCT
/// blocks (`iw` x `ih`, the number of blocks times the scaled DCT size), and then copies the Y plane
/// with the size of the output (`pw` x `ph`, the scaled image size padded to a multiple of the
/// sampling factor). With a scaling factor other than 1, the output can be larger than the decoded
/// blocks. As a result:
///
/// - if `pw > iw`, bytes past the end of the temporary buffer can be read (heap buffer over-read), and
/// - if `ph > ih`, uninitialized heap memory can be copied into the padding of the Y plane.
///
/// This was fixed in TurboJPEG 3.2.2.
///
/// https://github.com/honzasp/rust-turbojpeg/issues/52
mod issue_52 {
    use turbojpeg::{
        Compressor, Decompressor, Error, Image, PixelFormat, ScalingFactor, Subsamp, YuvImage,
    };
    use super::*;

    fn compress(width: usize, height: usize, subsamp: Subsamp) -> Vec<u8> {
        let image = Image::mandelbrot(width, height, PixelFormat::RGB);
        let mut compressor = Compressor::new().unwrap();
        compressor.set_subsamp(subsamp).unwrap();
        compressor.compress_to_vec(image.as_deref()).unwrap()
    }

    /// Allocates a zeroed YUV image.
    fn zeroed_yuv(width: usize, align: usize, height: usize, subsamp: Subsamp) -> YuvImage<Vec<u8>> {
        let pixels_len = turbojpeg::yuv_pixels_len(width, align, height, subsamp).unwrap();
        YuvImage { pixels: vec![0; pixels_len], width, align, height, subsamp }
    }

    /// Decompresses a JPEG of given size and `subsamp` into YUV, scaled by `scale`.
    fn decompress_scaled_yuv(
        width: usize,
        height: usize,
        subsamp: Subsamp,
        scale: ScalingFactor,
    ) -> Vec<u8> {
        let jpeg_data = compress(width, height, subsamp);
        let mut decompressor = Decompressor::new().unwrap();
        decompressor.set_scaling_factor(scale).unwrap();
        let mut yuv_image = zeroed_yuv(scale.scale(width), 1, scale.scale(height), subsamp);
        decompressor.decompress_to_yuv(&jpeg_data, yuv_image.as_deref_mut()).unwrap();
        yuv_image.pixels
    }

    #[test]
    fn decompress_to_yuv_scaled_411_reads_in_bounds() {
        // the Y plane is 4 bytes wide, but the temporary buffer has rows of 1 byte and 3 bytes in
        // total, so the copy would read past its end and we must return an error
        let scale = ScalingFactor::ONE_EIGHTH;
        for width in [1, 8] {
            let jpeg_data = compress(width, 1, Subsamp::Sub4x1);
            let mut decompressor = Decompressor::new().unwrap();
            decompressor.set_scaling_factor(scale).unwrap();
            let mut yuv_image = zeroed_yuv(1, 1, 1, Subsamp::Sub4x1);
            let result = decompressor.decompress_to_yuv(&jpeg_data, yuv_image.as_deref_mut());
            assert!(matches!(result, Err(Error::CannotScaleNarrowYuv)), "returned {:?}", result);
        }

        // these are the closest cases that stay in bounds
        let pixels = decompress_scaled_yuv(9, 1, Subsamp::Sub4x1, scale);
        assert_initialized(&pixels);
        let pixels = decompress_scaled_yuv(1, 1, Subsamp::Sub4x1, ScalingFactor::ONE_QUARTER);
        assert_initialized(&pixels);
    }

    #[test]
    fn decompress_to_yuv_scaled_420_output_initialized() {
        // the Y plane is 2x2, but the decoder writes only 1x1 of it
        let pixels = decompress_scaled_yuv(1, 1, Subsamp::Sub2x2, ScalingFactor::ONE_EIGHTH);
        assert_initialized(&pixels);
    }

    #[test]
    fn decompress_to_yuv_scaled_440_output_initialized() {
        // the Y plane is 1x2, but the decoder writes only 1x1 of it
        let pixels = decompress_scaled_yuv(1, 1, Subsamp::Sub1x2, ScalingFactor::ONE_EIGHTH);
        assert_initialized(&pixels);
    }

    #[test]
    fn decompress_to_yuv_scaled_441_output_initialized() {
        // the Y plane is 1x4, but the decoder writes only 1x2 of it
        let pixels = decompress_scaled_yuv(1, 1, Subsamp::Sub1x4, ScalingFactor::ONE_QUARTER);
        assert_initialized(&pixels);
    }

    #[test]
    fn decompress_to_yuv_scaled_441_multiple_blocks_output_initialized() {
        // the Y plane is 1x4, but the decoder writes only 1x3 of it (one row from each DCT block)
        let pixels = decompress_scaled_yuv(8, 24, Subsamp::Sub1x4, ScalingFactor::ONE_EIGHTH);
        assert_initialized(&pixels);
    }

    #[test]
    fn decompress_to_yuv_upscaled_420_output_initialized() {
        // the Y plane is 10x10, but the decoder writes only 9x9 of it
        let pixels = decompress_scaled_yuv(8, 8, Subsamp::Sub2x2, ScalingFactor::new(9, 8));
        assert_initialized(&pixels);
    }

    #[test]
    fn decompress_to_yuv_scaled_with_warning_output_initialized() {
        // without the EOI marker, TurboJPEG decodes the whole image but reports a warning, so we
        // return an error after the output has been written
        let mut jpeg_data = compress(1, 1, Subsamp::Sub2x2);
        assert_eq!(jpeg_data.split_off(jpeg_data.len() - 2), [0xff, 0xd9]);

        let mut decompressor = Decompressor::new().unwrap();
        decompressor.set_scaling_factor(ScalingFactor::ONE_EIGHTH).unwrap();
        let mut yuv_image = zeroed_yuv(1, 1, 1, Subsamp::Sub2x2);
        assert!(decompressor.decompress_to_yuv(&jpeg_data, yuv_image.as_deref_mut()).is_err());
        assert_initialized(&yuv_image.pixels);
    }

    #[test]
    fn decompress_to_yuv_scaled_into_larger_image_output_initialized() {
        // TurboJPEG lays out the planes using the size of the scaled JPEG and `align`, not using the
        // size of the output image: the Y plane is 2x2 with a stride of 4
        let jpeg_data = compress(1, 1, Subsamp::Sub2x2);
        let mut decompressor = Decompressor::new().unwrap();
        decompressor.set_scaling_factor(ScalingFactor::ONE_EIGHTH).unwrap();
        let mut yuv_image = zeroed_yuv(10, 4, 10, Subsamp::Sub2x2);
        decompressor.decompress_to_yuv(&jpeg_data, yuv_image.as_deref_mut()).unwrap();
        assert_initialized(&yuv_image.pixels);
    }
}

/// A failed compression into an empty owned buffer must not leave the `OutputBuf` pointing at
/// memory that was never written: `Deref` would expose uninitialized bytes.
///
/// https://github.com/honzasp/rust-turbojpeg/issues/53
mod issue_53 {
    use turbojpeg::{
        Colorspace, Compressor, Image, OutputBuf, PixelFormat, Subsamp, Transform, Transformer,
        YuvImage, YuvPlanesImage,
    };
    use super::*;

    /// Wider than `JPEG_MAX_DIMENSION` (65500), so libjpeg rejects the image inside
    /// `jpeg_start_compress()`, after TurboJPEG has already allocated the output buffer.
    const TOO_WIDE: usize = 70_000;

    #[test]
    fn failed_compress_leaves_owned_output_empty() {
        let pixels = vec![0u8; TOO_WIDE];
        let image = Image {
            pixels: &pixels[..],
            width: TOO_WIDE,
            pitch: TOO_WIDE,
            height: 1,
            format: PixelFormat::GRAY,
        };
        let mut compressor = Compressor::new().unwrap();
        let mut output = OutputBuf::new_owned();
        assert!(compressor.compress(image, &mut output).is_err());
        assert!(output.is_empty(), "output has {} bytes after a failed compression", output.len());
    }

    #[test]
    fn failed_compress_yuv_leaves_owned_output_empty() {
        let mut image = YuvImage {
            pixels: Vec::new(),
            width: TOO_WIDE,
            align: 1,
            height: 1,
            subsamp: Subsamp::Gray,
        };
        image.pixels = vec![0u8; image.y_width() * image.y_height()];
        let mut compressor = Compressor::new().unwrap();
        let mut output = OutputBuf::new_owned();
        assert!(compressor.compress_yuv(image.as_deref(), &mut output).is_err());
        assert!(output.is_empty(), "output has {} bytes after a failed compression", output.len());
    }

    #[test]
    fn failed_compress_yuv_planes_leaves_owned_output_empty() {
        let y_plane = vec![0u8; TOO_WIDE * 2];
        let uv_plane = vec![0u8; TOO_WIDE / 2];
        let image = YuvPlanesImage {
            y_plane: &y_plane[..],
            u_plane: &uv_plane[..],
            v_plane: &uv_plane[..],
            width: TOO_WIDE,
            height: 2,
            y_stride: TOO_WIDE,
            u_stride: TOO_WIDE / 2,
            v_stride: TOO_WIDE / 2,
            subsamp: Subsamp::Sub2x2,
        };
        let mut compressor = Compressor::new().unwrap();
        let mut output = OutputBuf::new_owned();
        assert!(compressor.compress_yuv_planes(&image, &mut output).is_err());
        assert!(output.is_empty(), "output has {} bytes after a failed compression", output.len());
    }

    #[test]
    fn failed_transform_leaves_owned_output_empty() {
        // converting to grayscale is only supported for YCbCr images, and TurboJPEG rejects it for
        // an RGB image after it has already allocated the output buffer
        let mut compressor = Compressor::new().unwrap();
        compressor.set_colorspace(Colorspace::RGB).unwrap();
        let jpeg_data = compressor.compress_to_vec(small_image().as_deref()).unwrap();
        let mut transform = Transform::default();
        transform.gray = true;

        let mut transformer = Transformer::new().unwrap();
        let mut output = OutputBuf::new_owned();
        assert!(transformer.transform(&transform, &jpeg_data, &mut output).is_err());
        assert!(output.is_empty(), "output has {} bytes after a failed transform", output.len());
    }
}

/// `tj3Alloc()` does not initialize the allocated memory, so `OwnedBuf` and `OutputBuf` can leak
/// uninitialized memory to safe Rust
///
/// https://github.com/honzasp/rust-turbojpeg/issues/49
mod issue_49 {
    use turbojpeg::{OutputBuf, OwnedBuf};
    use super::*;

    #[test]
    fn owned_buf_deref_reads_uninitialized_byte() {
        let buffer = OwnedBuf::allocate(1);
        assert_initialized(&buffer);
    }

    #[test]
    #[expect(clippy::unnecessary_mut_passed)]
    fn owned_buf_deref_mut_reads_uninitialized_byte() {
        let mut buffer = OwnedBuf::allocate(1);
        assert_initialized(&mut buffer);
    }

    #[test]
    fn output_buf_deref_reads_uninitialized_byte() {
        let buffer = OutputBuf::allocate_owned(1);
        assert_initialized(&buffer);
    }

    #[test]
    #[expect(clippy::unnecessary_mut_passed)]
    fn output_buf_deref_mut_reads_uninitialized_byte() {
        let mut buffer = OutputBuf::allocate_owned(1);
        assert_initialized(&mut buffer);
    }
}

/// https://github.com/honzasp/rust-turbojpeg/issues/57
mod issue_57 {
    use turbojpeg::{Colorspace, Compressor, Subsamp, YuvImage, YuvPlanesImage};

    #[test]
    fn grayscale_image_with_color_colorspace() {
        let pixels = [128; 32 * 16];
        let image = YuvImage {
            pixels: &pixels[..], width: 32, align: 1, height: 16, subsamp: Subsamp::Gray,
        };
        let mut compressor = Compressor::new().unwrap();
        compressor.set_colorspace(Colorspace::YCbCr).unwrap();
        compressor.compress_yuv_to_vec(image).unwrap();
    }

    #[test]
    fn cmyk_colorspace() {
        let plane = [128; 16 * 16];
        let image = YuvPlanesImage {
            y_plane: &plane[..], u_plane: &plane[..], v_plane: &plane[..],
            width: 16, height: 16,
            y_stride: 16, u_stride: 16, v_stride: 16,
            subsamp: Subsamp::None,
        };
        let mut compressor = Compressor::new().unwrap();
        compressor.set_colorspace(Colorspace::CMYK).unwrap();
        compressor.compress_yuv_planes_to_vec(&image).unwrap();
    }

    #[test]
    fn lossless() {
        let pixels = [128; 96]; // yuv_pixels_len(8, 1, 8, Subsamp::Sub2x2)
        let image = YuvImage {
            pixels: &pixels[..], width: 8, align: 1, height: 8, subsamp: Subsamp::Sub2x2,
        };
        let mut compressor = Compressor::new().unwrap();
        compressor.set_lossless(true).unwrap();
        compressor.compress_yuv_to_vec(image).unwrap_err();
    }
}

// https://github.com/honzasp/rust-turbojpeg/pull/59
mod issue_59 {
    use turbojpeg::{Colorspace, Subsamp, Compressor, YuvImage, YuvPlanesImage, Error, read_header};

    #[test]
    fn compress_yuv_ignores_color_colorspace_for_grayscale() {
        let pixels = vec![128u8; 32 * 16];
        for colorspace in [Colorspace::RGB, Colorspace::YCbCr, Colorspace::CMYK, Colorspace::YCCK] {
            let image = YuvImage {
                pixels: &pixels[..],
                width: 32,
                align: 1,
                height: 16,
                subsamp: Subsamp::Gray,
            };
            let mut compressor = Compressor::new().unwrap();
            compressor.set_colorspace(colorspace).unwrap();
            let data = compressor.compress_yuv_to_vec(image).unwrap();
            let header = read_header(&data).unwrap();
            assert_eq!(header.colorspace, Colorspace::Gray, "set_colorspace({:?})", colorspace);
            assert_eq!(header.subsamp, Subsamp::Gray);
            assert_eq!((header.width, header.height), (32, 16));
        }
    }

    #[test]
    fn compress_yuv_planes_accepts_grayscale() {
        let y_plane = vec![128u8; 32 * 16];
        for colorspace in [Colorspace::RGB, Colorspace::CMYK] {
            let image = YuvPlanesImage {
                y_plane: &y_plane[..],
                u_plane: &[],
                v_plane: &[],
                width: 32,
                height: 16,
                y_stride: 32,
                u_stride: 0,
                v_stride: 0,
                subsamp: Subsamp::Gray,
            };
            let mut compressor = Compressor::new().unwrap();
            compressor.set_colorspace(colorspace).unwrap();
            let data = compressor.compress_yuv_planes_to_vec(&image).unwrap();
            let header = read_header(&data).unwrap();
            assert_eq!(header.colorspace, Colorspace::Gray, "set_colorspace({:?})", colorspace);
            assert_eq!(header.subsamp, Subsamp::Gray);
        }
    }

    #[test]
    fn compress_yuv_ignores_cmyk_colorspace() {
        let pixels = vec![128u8; 16 * 16 * 3];
        for colorspace in [Colorspace::CMYK, Colorspace::YCCK] {
            let image = YuvImage {
                pixels: &pixels[..],
                width: 16,
                align: 1,
                height: 16,
                subsamp: Subsamp::None,
            };
            let mut compressor = Compressor::new().unwrap();
            compressor.set_colorspace(colorspace).unwrap();
            let data = compressor.compress_yuv_to_vec(image).unwrap();
            let header = read_header(&data).unwrap();
            assert_eq!(header.colorspace, Colorspace::YCbCr, "set_colorspace({:?})", colorspace);
            assert_eq!(header.subsamp, Subsamp::None);
        }
    }

    #[test]
    fn compress_yuv_planes_ignores_cmyk_colorspace() {
        let plane = vec![128u8; 16 * 16];
        for colorspace in [Colorspace::CMYK, Colorspace::YCCK] {
            let image = YuvPlanesImage {
                y_plane: &plane[..],
                u_plane: &plane[..],
                v_plane: &plane[..],
                width: 16,
                height: 16,
                y_stride: 16,
                u_stride: 16,
                v_stride: 16,
                subsamp: Subsamp::None,
            };
            let mut compressor = Compressor::new().unwrap();
            compressor.set_colorspace(colorspace).unwrap();
            let data = compressor.compress_yuv_planes_to_vec(&image).unwrap();
            let header = read_header(&data).unwrap();
            assert_eq!(header.colorspace, Colorspace::YCbCr, "set_colorspace({:?})", colorspace);
            assert_eq!(header.subsamp, Subsamp::None);
        }
    }

    #[test]
    fn compress_yuv_ignores_rgb_and_gray_colorspaces() {
        let pixels = vec![128u8; 32 * 16 * 3 / 2];
        for colorspace in [Colorspace::RGB, Colorspace::Gray] {
            let image = YuvImage {
                pixels: &pixels[..],
                width: 32,
                align: 1,
                height: 16,
                subsamp: Subsamp::Sub2x2,
            };
            let mut compressor = Compressor::new().unwrap();
            compressor.set_colorspace(colorspace).unwrap();
            let data = compressor.compress_yuv_to_vec(image).unwrap();
            let header = read_header(&data).unwrap();
            assert_eq!(header.colorspace, Colorspace::YCbCr, "set_colorspace({:?})", colorspace);
            assert_eq!(header.subsamp, Subsamp::Sub2x2);
        }
    }

    #[test]
    fn compress_yuv_rejects_lossless() {
        let pixels = [128u8; 96];
        let image = YuvImage {
            pixels: &pixels[..],
            width: 8,
            align: 1,
            height: 8,
            subsamp: Subsamp::Sub2x2,
        };
        let mut compressor = Compressor::new().unwrap();
        compressor.set_lossless(true).unwrap();
        let err = compressor.compress_yuv_to_vec(image).unwrap_err();
        let Error::TurboJpegError(msg) = err else {
            panic!("Unexpected error: {:?}", err);
        };
        assert_eq!(msg, "Requested features are incompatible");
    }
}

/// Branches on every byte, so that memcheck reports any byte that is not initialized.
fn assert_initialized(bytes: &[u8]) {
    let mut count = 0;
    for &byte in bytes {
        if std::hint::black_box(byte) == 0 {
            count += 1;
        }
    }
    std::hint::black_box(count);
}

fn small_image() -> Image<Vec<u8>> {
    // compresses to well under 4096 bytes (the initial size of a TurboJPEG-allocated buffer)
    Image::mandelbrot(16, 16, PixelFormat::RGB)
}

fn large_image() -> Image<Vec<u8>> {
    // compresses to well over 4096 bytes, so TurboJPEG has to grow the output buffer
    Image::mandelbrot(512, 512, PixelFormat::RGB)
}
