use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

#[cfg(feature = "mpv")]
use aether_core::{AetherError, Result};
#[cfg(feature = "mpv")]
use std::ffi::{c_char, c_int, c_void, CString};
#[cfg(feature = "mpv")]
use std::ptr;
#[cfg(feature = "mpv")]
use std::sync::atomic::{AtomicBool, Ordering};

/// Shared RGBA video frame staging buffer bridged to the `wgpu` shader pipeline.
#[derive(Debug, Clone)]
pub struct VideoFrameBuffer {
    inner: Arc<RwLock<FrameData>>,
}

#[derive(Debug)]
pub struct FrameData {
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub rgba: Vec<u8>,
    pub ambient_rgb: [f32; 3],
    last_ambient_sample: Instant,
}

impl Default for FrameData {
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            generation: 0,
            rgba: Vec::new(),
            ambient_rgb: [0.35, 0.58, 0.96],
            last_ambient_sample: Instant::now() - Duration::from_secs(1),
        }
    }
}

impl Default for VideoFrameBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl VideoFrameBuffer {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(RwLock::new(FrameData::default())),
        }
    }

    pub fn generation(&self) -> u64 {
        self.inner.read().map(|guard| guard.generation).unwrap_or(0)
    }

    pub fn ambient_rgb(&self) -> [f32; 3] {
        self.inner
            .read()
            .map(|guard| guard.ambient_rgb)
            .unwrap_or([0.35, 0.58, 0.96])
    }

    /// Reads the latest frame if its generation is newer than `last_gen`.
    pub fn read_if_newer(&self, last_gen: u64) -> Option<(u64, u32, u32, Vec<u8>)> {
        let guard = self.inner.read().ok()?;
        if guard.generation == last_gen || guard.width == 0 || guard.height == 0 {
            return None;
        }
        Some((guard.generation, guard.width, guard.height, guard.rgba.clone()))
    }

    /// Updates the RGBA pixel buffer in place and throttles ambient color extraction to ~2Hz.
    pub fn update_rgba(&self, width: u32, height: u32, rgba: Vec<u8>) {
        if let Ok(mut guard) = self.inner.write() {
            guard.width = width;
            guard.height = height;
            guard.rgba = rgba;
            guard.generation = guard.generation.wrapping_add(1);
            if guard.last_ambient_sample.elapsed() >= Duration::from_millis(500) {
                guard.ambient_rgb = compute_ambient_rgb(&guard.rgba);
                guard.last_ambient_sample = Instant::now();
            }
        }
    }

    /// Executes a writer closure directly against the internal RGBA buffer to avoid extra allocations.
    pub fn write_in_place<F>(&self, width: u32, height: u32, writer: F) -> bool
    where
        F: FnOnce(&mut [u8]) -> bool,
    {
        let Ok(mut guard) = self.inner.write() else {
            return false;
        };
        let byte_len = (width as usize).saturating_mul(height as usize).saturating_mul(4);
        if byte_len == 0 {
            return false;
        }
        if guard.rgba.len() != byte_len {
            guard.rgba.resize(byte_len, 0);
        }
        if !writer(&mut guard.rgba) {
            return false;
        }
        guard.width = width;
        guard.height = height;
        guard.generation = guard.generation.wrapping_add(1);
        if guard.last_ambient_sample.elapsed() >= Duration::from_millis(500) {
            guard.ambient_rgb = compute_ambient_rgb(&guard.rgba);
            guard.last_ambient_sample = Instant::now();
        }
        true
    }
}

/// Fast strided average of saturated pixels for Liquid Glass adaptive accent tinting.
fn compute_ambient_rgb(rgba: &[u8]) -> [f32; 3] {
    let pixel_count = rgba.len() / 4;
    if pixel_count == 0 {
        return [0.35, 0.58, 0.96];
    }
    let stride = (pixel_count / 256).max(1);
    let mut r_acc = 0.0_f64;
    let mut g_acc = 0.0_f64;
    let mut b_acc = 0.0_f64;
    let mut weight_acc = 0.0_f64;

    let mut idx = 0;
    while idx < pixel_count {
        let base = idx * 4;
        let r = f64::from(rgba[base]) / 255.0;
        let g = f64::from(rgba[base + 1]) / 255.0;
        let b = f64::from(rgba[base + 2]) / 255.0;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let sat = if max_c > 0.001 {
            (max_c - min_c) / max_c
        } else {
            0.0
        };
        // Favor moderately bright, colorful pixels over pure black letterbox bars.
        let w = 0.15 + sat * 1.5 * max_c;
        r_acc += r * w;
        g_acc += g * w;
        b_acc += b * w;
        weight_acc += w;
        idx += stride;
    }

    if weight_acc <= 0.001 {
        return [0.35, 0.58, 0.96];
    }

    // Clamp brightness so accent stays legible on dark Liquid Glass.
    let r = (r_acc / weight_acc).clamp(0.22, 0.95) as f32;
    let g = (g_acc / weight_acc).clamp(0.22, 0.95) as f32;
    let b = (b_acc / weight_acc).clamp(0.22, 0.95) as f32;
    [r, g, b]
}

/// Safe wrapper over `libmpv`'s `MPV_RENDER_API_TYPE_SW` context for cross-platform `wgpu` upload.
#[cfg(feature = "mpv")]
#[allow(unsafe_code)]
pub struct SwRenderContext {
    ctx: *mut libmpv2_sys::mpv_render_context,
    frame_dirty: Arc<AtomicBool>,
    // Retained raw pointer to Arc<AtomicBool> for mpv's update callback; freed in Drop.
    callback_ctx: *const AtomicBool,
    sw_format: CString,
}

#[cfg(feature = "mpv")]
#[allow(unsafe_code)]
unsafe extern "C" fn on_mpv_render_update(ctx: *mut c_void) {
    if !ctx.is_null() {
        let flag = &*(ctx as *const AtomicBool);
        flag.store(true, Ordering::Release);
    }
}

#[cfg(feature = "mpv")]
impl std::fmt::Debug for SwRenderContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SwRenderContext")
            .field("dirty", &self.frame_dirty.load(Ordering::Relaxed))
            .finish()
    }
}

#[cfg(feature = "mpv")]
#[allow(unsafe_code)]
impl SwRenderContext {
    pub fn new(mpv_handle: *mut libmpv2_sys::mpv_handle) -> Result<Self> {
        let api_type = CString::new("sw")
            .map_err(|err| AetherError::Engine(format!("invalid render api string: {err}")))?;
        let sw_format = CString::new("rgba")
            .map_err(|err| AetherError::Engine(format!("invalid sw format string: {err}")))?;

        let mut params = [
            libmpv2_sys::mpv_render_param {
                type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                data: api_type.as_ptr() as *mut c_void,
            },
            libmpv2_sys::mpv_render_param {
                type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];

        let mut ctx: *mut libmpv2_sys::mpv_render_context = ptr::null_mut();
        let err = unsafe {
            libmpv2_sys::mpv_render_context_create(&mut ctx, mpv_handle, params.as_mut_ptr())
        };
        if err < 0 || ctx.is_null() {
            return Err(AetherError::Engine(format!(
                "mpv_render_context_create(sw) failed with code {err}"
            )));
        }

        let frame_dirty = Arc::new(AtomicBool::new(false));
        let callback_ctx = Arc::into_raw(Arc::clone(&frame_dirty));

        unsafe {
            libmpv2_sys::mpv_render_context_set_update_callback(
                ctx,
                Some(on_mpv_render_update),
                callback_ctx as *mut c_void,
            );
        }

        Ok(Self {
            ctx,
            frame_dirty,
            callback_ctx,
            sw_format,
        })
    }

    pub fn has_pending_frame(&self) -> bool {
        self.frame_dirty.load(Ordering::Acquire)
    }

    /// Renders a new RGBA video frame into `buffer` if mpv has one ready.
    pub fn render_if_ready(
        &mut self,
        width: u32,
        height: u32,
        buffer: &VideoFrameBuffer,
    ) -> bool {
        if !self.frame_dirty.swap(false, Ordering::AcqRel) {
            return false;
        }
        if width == 0 || height == 0 {
            return false;
        }

        let flags = unsafe { libmpv2_sys::mpv_render_context_update(self.ctx) };
        if (flags & u64::from(libmpv2_sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME)) == 0 {
            return false;
        }

        let mut size: [c_int; 2] = [width as c_int, height as c_int];
        let mut stride: usize = (width as usize).saturating_mul(4);
        let fmt_ptr: *const c_char = self.sw_format.as_ptr();
        let ctx = self.ctx;

        buffer.write_in_place(width, height, |pixels| {
            let mut params = [
                libmpv2_sys::mpv_render_param {
                    type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                    data: size.as_mut_ptr() as *mut c_void,
                },
                libmpv2_sys::mpv_render_param {
                    type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                    data: fmt_ptr as *mut c_void,
                },
                libmpv2_sys::mpv_render_param {
                    type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                    data: (&mut stride as *mut usize) as *mut c_void,
                },
                libmpv2_sys::mpv_render_param {
                    type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                    data: pixels.as_mut_ptr() as *mut c_void,
                },
                libmpv2_sys::mpv_render_param {
                    type_: libmpv2_sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                    data: ptr::null_mut(),
                },
            ];
            let err = unsafe { libmpv2_sys::mpv_render_context_render(ctx, params.as_mut_ptr()) };
            err >= 0
        })
    }
}

#[cfg(feature = "mpv")]
#[allow(unsafe_code)]
impl Drop for SwRenderContext {
    fn drop(&mut self) {
        unsafe {
            libmpv2_sys::mpv_render_context_set_update_callback(self.ctx, None, ptr::null_mut());
            libmpv2_sys::mpv_render_context_free(self.ctx);
            drop(Arc::from_raw(self.callback_ctx));
        }
    }
}
