//! Supply the same straight-alpha TIFF as AppKit's PNG decoder, without
//! decompressing the PNG again when the original screenshot is available.
use objc2::{AnyThread, rc::Retained};
use objc2_app_kit::{NSBitmapFormat, NSBitmapImageRep, NSColorSpace, NSDeviceRGBColorSpace};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGImage, CGImageAlphaInfo,
};
use objc2_foundation::NSData;
use std::{ffi::c_void, ptr};

// vImage_Types.h and vImage_Utilities.h on 64-bit macOS.
#[repr(C)]
struct Buffer {
    data: *mut c_void,
    height: usize,
    width: usize,
    row_bytes: usize,
}

#[repr(C)]
struct Format {
    bits_per_component: u32,
    bits_per_pixel: u32,
    color_space: *const CGColorSpace,
    bitmap_info: CGBitmapInfo,
    version: u32,
    decode: *const f64,
    rendering_intent: CGColorRenderingIntent,
}

#[link(name = "Accelerate", kind = "framework")]
unsafe extern "C" {
    fn vImageBuffer_InitWithCGImage(
        buffer: *mut Buffer,
        format: *mut Format,
        background: *const f64,
        image: &CGImage,
        flags: u32,
    ) -> isize;
}

pub(super) fn encode(frame: &CGImage, profile: &NSColorSpace) -> Option<Retained<NSData>> {
    // Use the PNG's profile for both representations. A direct bitmap copy
    // can carry display-specific calibration and premultiplied alpha.
    let space = profile.CGColorSpace()?;
    let tagged = CGImage::new_copy_with_color_space(Some(frame), Some(&space))?;
    let width = CGImage::width(Some(frame));
    let height = CGImage::height(Some(frame));
    // SAFETY: Null planes request AppKit-owned storage for interleaved RGBA8.
    // AppKit chooses the stride. No pointers escape the bitmap's lifetime.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), ptr::null_mut(), width.try_into().ok()?, height.try_into().ok()?,
            8, 4, true, false, NSDeviceRGBColorSpace, NSBitmapFormat::AlphaNonpremultiplied, 0, 32,
        )?
    };
    let mut buffer = Buffer {
        data: bitmap.bitmapData().cast(),
        height,
        width,
        row_bytes: bitmap.bytesPerRow().try_into().ok()?,
    };
    if buffer.data.is_null()
        || buffer.row_bytes < width.checked_mul(4)?
        || buffer.row_bytes.checked_mul(height)? > usize::try_from(bitmap.bytesPerPlane()).ok()?
    {
        return None;
    }
    let mut format = Format {
        bits_per_component: 8,
        bits_per_pixel: 32,
        color_space: &*space,
        bitmap_info: CGBitmapInfo(CGImageAlphaInfo::Last.0),
        version: 0,
        decode: ptr::null(),
        rendering_intent: CGColorRenderingIntent::RenderingIntentDefault,
    };
    const NO_ALLOCATE: u32 = 512; // kvImageNoAllocate
    // SAFETY: The checked bitmap holds the complete output and is exclusively
    // owned here. The input, profile and storage live through this synchronous
    // conversion. Alpha is preserved, so there is no background color.
    let status = unsafe {
        vImageBuffer_InitWithCGImage(&mut buffer, &mut format, ptr::null(), &tagged, NO_ALLOCATE)
    };
    if status != 0 {
        return None;
    }
    bitmap
        .bitmapImageRepByRetaggingWithColorSpace(profile)?
        .TIFFRepresentation()
}
