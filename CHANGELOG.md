# Changelog

## Unreleased

## 1.7.0 -- 2027-01-02

- Expose `YuvComponent`
- Upgrade TurboJPEG to version 3.2.2 (building it from source now requires CMake 3.15)
- Require TurboJPEG 3.1 or newer when linking to a library found with `pkg-config`
- Upgrade `turbojpeg-sys` (reexported as `turbojpeg::raw`) to version 2.0, which translates `size_t`
  to `usize` and removes `raw::size_t`
- Fix soundness bugs:
    - Zero the memory allocated by `OwnedBuf::allocate()` and `OutputBuf::allocate_owned()`, which
      was previously exposed uninitialized ([#49](https://github.com/honzasp/rust-turbojpeg/issues/49))
    - Never pass a preallocated owned `OutputBuf` to TurboJPEG, which could free the buffer while it
      was still in use or write past its end. An owned `OutputBuf` is now always replaced with a new
      buffer ([#50](https://github.com/honzasp/rust-turbojpeg/issues/50))
    - Fix a buffer overflow with TurboJPEG 3.0 when the output slice was shorter than the maximum
      JPEG size. In this case, the JPEG is now written into a temporary buffer and copied
      ([#51](https://github.com/honzasp/rust-turbojpeg/issues/51))
    - Fix an out-of-bounds read and uninitialized memory in the output of
      `Decompressor::decompress_to_yuv()` with a scaling factor. Images with 4:1:1 subsampling that
      are at most 8 pixels wide now return `Error::CannotScaleNarrowYuv` with scaling factor 1/8
      ([#52](https://github.com/honzasp/rust-turbojpeg/issues/52))
    - Don't expose uninitialized memory in `OutputBuf` after an error
      ([#53](https://github.com/honzasp/rust-turbojpeg/issues/53))
    - Fix out-of-bounds reads when compressing YUV images after `Compressor::set_colorspace()` or
      `Compressor::set_lossless()`. YUV images are now always compressed as YCbCr or grayscale
      ([#57](https://github.com/honzasp/rust-turbojpeg/issues/57))
    - Fix memory corruption on 64-bit Windows caused by a wrong size of `size_t` in the pregenerated
      bindings ([#58](https://github.com/honzasp/rust-turbojpeg/issues/58))
- Fix `Compressor::buf_len()` to respect `Compressor::set_subsamp()`
  ([#54](https://github.com/honzasp/rust-turbojpeg/issues/54))
- Fix `Decompressor::read_header()` to never return the header of a previous image, and add
  `Error::NoImage` for JPEGs that contain only tables
  ([#55](https://github.com/honzasp/rust-turbojpeg/issues/55))
- Fix a panic when compressing grayscale images with `compress_yuv_planes()`
  ([#56](https://github.com/honzasp/rust-turbojpeg/issues/56))

## 1.6.0 -- 2026-12-13

- Add support for handling TurboJPEG warnings during decompression ([#45](https://github.com/honzasp/rust-turbojpeg/pull/45)):
    - Add `Decompressor::set_accept_warnings()`
    - Add `Decompressor::warning()`
- Add support for limits on intermediate buffers (requested in
  [#46](https://github.com/honzasp/rust-turbojpeg/pull/46))
    - Add `Compressor::set_max_memory()`
    - Add `Decompressor::set_max_memory()`
    - Add `Transformer::set_max_memory()`
- Fix a soundness bug caused by overflow in `Image::assert_valid()` ([#48](https://github.com/honzasp/rust-turbojpeg/issues/48))
- Fix a soundness bug caused by a missing check in `Image::decompress_to_yuv()` ([#47](https://github.com/honzasp/rust-turbojpeg/issues/47))

## 1.5.1 -- 2026-07-25

- Update `Cargo.toml` to fix the documentation build on docs.rs

## 1.5.0 -- 2026-07-25

- Add option to set colorspace during compression ([#40](https://github.com/honzasp/rust-turbojpeg/pull/40))
    - Add `Compressor::set_colorspace()`
- Add support for progressive and arithmetic encoding and fast chrominance upsampling
    - Add `Compressor::set_progressive()`
    - Add `Compressor::set_arithmetic()`
    - Add `DecompressHeader::is_progressive`
    - Add `DecompressHeader::is_arithmetic`
    - Add `Decompressor::set_fast_upsample()`
    - Add `Decompressor::set_scan_limit()`
    - Add `Transform::arithmetic`

## 1.4.0 -- 2026-01-23

- Add compression from YUV plane images ([#36](https://github.com/honzasp/rust-turbojpeg/pull/36))

## 1.3.3 -- 2025-05-14

- Include `Cargo.lock` in git, because it's included in the package published to
  crates.io and used on docs.rs ([#32](https://github.com/honzasp/rust-turbojpeg/issues/32))

## 1.3.2 -- 2025-04-18

- Actually upgrade libjpeg-turbo to version 3.1.0 ([#30](https://github.com/honzasp/rust-turbojpeg/issues/30))

## 1.3.1 -- 2025-04-16

- Upgrade libjpeg-turbo to version 3.1.0 ([#29](https://github.com/honzasp/rust-turbojpeg/pull/29))

## 1.3.0 -- 2025-03-10

- Add scaling during decompression ([#27](https://github.com/honzasp/rust-turbojpeg/pull/27))
  - Add `ScalingFactor`
  - Add `DecompressHeader::scaled()`
  - Add `Decompressor::set_scaling_factor()` and `Decompressor::scaling_factor()`
  - Add `Decompressor::supported_scaling_factors()`
- Don't pass `DESTDIR` env variable to CMake ([#28](https://github.com/honzasp/rust-turbojpeg/pull/28))

## 1.2.2 -- 2025-02-14

- Add `Compressor::set_lossless()` to enable lossless JPEG compression ([#26](https://github.com/honzasp/rust-turbojpeg/pull/26))

## 1.2.1 -- 2025-01-20

- Fix `Subsamp::from_int()` to handle `TJSAMP_411` ([#24](https://github.com/honzasp/rust-turbojpeg/pull/24))

## 1.2.0 -- 2025-01-16

- Add `Subsamp::Unknown` to handle unusual chrominance subsampling options
  ([#23](https://github.com/honzasp/rust-turbojpeg/pull/23))

## 1.1.1 -- 2024-08-01

- Change `image` dependency to `>= 0.24, < 0.26` to support both 0.24 and 0.25
  ([#20](https://github.com/honzasp/rust-turbojpeg/pull/20))

## 1.1.0 -- 2024-04-14

- Add option for encoding YUV images ([#18](https://github.com/honzasp/rust-turbojpeg/pull/18))

## 1.0.2 -- 2024-04-07

- Reexport the `image` dependency ([#17](https://github.com/honzasp/rust-turbojpeg/pull/17))

## 1.0.1 -- 2024-03-17

- Fix the version requirement on `image` dependency to `^0.24`

## 1.0.0 -- 2024-02-03

- Upgrade to TurboJPEG 3.0.1 ([#15](https://github.com/honzasp/rust-turbojpeg/pull/15))
- Use the new TurboJPEG API (functions starting with `tj3`)
- Change `Error::Null()` to more conventional `Error::Null`
- Add `Subsamp::Sub1x4` for 4:4:1 chrominance subsampling
- Add `Compressor::set_optimize()` and `Transform::optimize` to enable optimized
  baseline entropy coding
- Add `#[non_exhaustive]` attribute to `Error`, `Subsamp`, `DecompressHeader`,
  `Transform` and `TransformOp`
- `Compressor::set_quality()` and `Compressor::set_subsamp()` now return a `Result<()>`

## 0.5.4 -- 2023-07-31

- Added support for decompression into YUV
