//! Windows desktop capture and a small, visible, locally stoppable screen badge.
//! The indicator must be live before any connection or pixel capture.
use std::{
    ffi::c_void, mem,
    sync::{
        atomic::{AtomicBool, AtomicIsize, Ordering},
        mpsc, Arc,
    },
    thread, time::Duration,
};
use jpeg_encoder::{ColorType, Encoder};

const WM_PAINT: u32 = 0x000F;
const WM_CLOSE: u32 = 0x0010;
const WM_DESTROY: u32 = 0x0002;
const WM_LBUTTONUP: u32 = 0x0202;
const WS_POPUP: u32 = 0x80000000;
const WS_VISIBLE: u32 = 0x10000000;
const WS_BORDER: u32 = 0x00800000;
const WS_EX_TOPMOST: u32 = 0x00000008;
const WS_EX_TOOLWINDOW: u32 = 0x00000080;
const WS_EX_NOACTIVATE: u32 = 0x08000000;
const DT_SINGLELINE: u32 = 0x20;
const DT_VCENTER: u32 = 0x04;
const DT_CENTER: u32 = 0x01;
const SRCCOPY: u32 = 0x00CC0020;

#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Rect { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Point { x: i32, y: i32 }
#[repr(C)]
#[derive(Default, Copy, Clone)]
struct Msg {
    hwnd: isize,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt: Point,
    l_private: u32,
}
#[repr(C)]
#[derive(Default)]
struct Paint {
    hdc: isize,
    erase: i32,
    rect: Rect,
    restore: i32,
    update: i32,
    reserved: [u8; 32],
}
#[repr(C)]
struct WindowClass {
    style: u32,
    callback: Option<unsafe extern "system" fn(isize, u32, usize, isize) -> isize>,
    class_extra: i32,
    window_extra: i32,
    instance: isize,
    icon: isize,
    cursor: isize,
    background: isize,
    menu: *const u16,
    class_name: *const u16,
}
#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    image_bytes: u32,
    x_pixels: i32,
    y_pixels: i32,
    colors_used: u32,
    colors_important: u32,
}
#[repr(C)]
struct BitmapInfo { header: BitmapInfoHeader, colors: [u32; 1] }

#[link(name="kernel32")]
extern "system" {
    fn GetModuleHandleW(module: *const u16) -> isize;
    fn GetCurrentProcessId() -> u32;
    fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
}
#[link(name="user32")]
extern "system" {
    fn RegisterClassW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        extended: u32, class: *const u16, title: *const u16,
        style: u32, x: i32, y: i32, width: i32, height: i32,
        parent: isize, menu: isize, instance: isize, param: *mut c_void
    ) -> isize;
    fn DefWindowProcW(hwnd: isize, message: u32, w_param: usize, l_param: isize) -> isize;
    fn DestroyWindow(hwnd: isize) -> i32;
    fn IsWindow(hwnd: isize) -> i32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn PostQuitMessage(code: i32);
    fn GetMessageW(message: *mut Msg, hwnd: isize, first: u32, last: u32) -> i32;
    fn TranslateMessage(message: *const Msg) -> i32;
    fn DispatchMessageW(message: *const Msg) -> isize;
    fn PostMessageW(hwnd: isize, message: u32, w_param: usize, l_param: isize) -> i32;
    fn BeginPaint(hwnd: isize, paint: *mut Paint) -> isize;
    fn EndPaint(hwnd: isize, paint: *const Paint) -> i32;
    fn FillRect(hdc: isize, rect: *const Rect, brush: isize) -> i32;
    fn DrawTextW(hdc: isize, text: *const u16, count: i32, rect: *mut Rect, flags: u32) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, flags: u32) -> i32;
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, hdc: isize) -> i32;
}
#[link(name="gdi32")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> isize;
    fn DeleteObject(object: isize) -> i32;
    fn SetBkMode(hdc: isize, mode: i32) -> i32;
    fn SetTextColor(hdc: isize, color: u32) -> u32;
    fn CreateCompatibleDC(hdc: isize) -> isize;
    fn DeleteDC(hdc: isize) -> i32;
    fn CreateDIBSection(
        hdc: isize, info: *const BitmapInfo, usage: u32,
        pixels: *mut *mut c_void, section: isize, offset: u32
    ) -> isize;
    fn SelectObject(hdc: isize, object: isize) -> isize;
    fn BitBlt(dest: isize, x: i32, y: i32, width: i32, height: i32,
              source: isize, sx: i32, sy: i32, code: u32) -> i32;
}

const MB_YESNO: u32 = 0x00000004;
const MB_ICONWARNING: u32 = 0x00000030;
const MB_TOPMOST: u32 = 0x00040000;
const IDYES: i32 = 6;
const CONSENT_TIMEOUT: Duration = Duration::from_secs(120);
fn can_continue_after_consent(answer: i32, cancelled: bool) -> bool { consent_approved(answer) && !cancelled }
fn consent_approved(answer: i32) -> bool { answer == IDYES }
static ACTIVE: AtomicBool = AtomicBool::new(false);
static BADGE_HWND: AtomicIsize = AtomicIsize::new(0);

fn utf16(text: &str) -> Vec<u16> { text.encode_utf16().chain(std::iter::once(0)).collect() }

unsafe extern "system" fn badge_handler(hwnd: isize, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_CLOSE | WM_LBUTTONUP => {
            ACTIVE.store(false, Ordering::Release);
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            ACTIVE.store(false, Ordering::Release);
            BADGE_HWND.store(0, Ordering::Release);
            PostQuitMessage(0);
            0
        }
        WM_PAINT => {
            let mut paint: Paint = mem::zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            if dc != 0 {
                let brush = CreateSolidBrush(0x00202020);
                if brush != 0 {
                    FillRect(dc, &paint.rect, brush);
                    DeleteObject(brush);
                }
                SetBkMode(dc, 1); // TRANSPARENT
                SetTextColor(dc, 0x00FFFFFF);
                let message = utf16("Pantalla compartida  |  Detener");
                let mut rect = paint.rect;
                DrawTextW(dc, message.as_ptr(), -1, &mut rect, DT_SINGLELINE|DT_VCENTER|DT_CENTER);
                EndPaint(hwnd, &paint);
            }
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

pub struct VisibleBadge { _active: Arc<()> }
impl VisibleBadge {
    pub fn open() -> Result<Self, String> {
        // A SYSTEM service in session 0 cannot start capture without an
        // interactive Windows user session and a visible stop control.
        let mut session: u32 = 0;
        let ok = unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) };
        if ok == 0 || session == 0 { return Err("interactive_desktop_required".into()); }
        ACTIVE.store(false, Ordering::Release);
        let (tx, rx) = mpsc::sync_channel::<Result<(), String>>(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_thread = Arc::clone(&cancelled);
        thread::spawn(move || unsafe {
            // Source user must explicitly approve before badge, relay, or pixel capture.
            let consent_text = utf16("Daiki Remote solicita compartir esta pantalla con una sesion remota.\nSe enviara una imagen JPEG cada 10 segundos durante un maximo de 30 minutos.\nLa barra visible permite detener la sesion en cualquier momento.\n\nAutorizar ahora la transmision?");
            let consent_title = utf16("Daiki Remote - Consentimiento de pantalla");
            let answer = MessageBoxW(0, consent_text.as_ptr(), consent_title.as_ptr(),
                MB_YESNO | MB_ICONWARNING | MB_TOPMOST);
            if !can_continue_after_consent(answer, cancel_thread.load(Ordering::Acquire)) {
                let _ = tx.send(Err("screen_consent_denied_or_unavailable".into()));
                return;
            }
            let class_name = utf16("DaikiRustScreenBadgeV1");
            let title = utf16("Pantalla compartida");
            let instance = GetModuleHandleW(std::ptr::null());
            let class = WindowClass {
                style: 0, callback: Some(badge_handler),
                class_extra: 0, window_extra: 0, instance, icon: 0, cursor: 0,
                background: 0, menu: std::ptr::null(), class_name: class_name.as_ptr()
            };
            if RegisterClassW(&class) == 0 {
                let _ = tx.send(Err("screen_badge_registration_failed".into()));
                return;
            }
            let (width,height) = (256,34);
            let x = (GetSystemMetrics(0) - width - 16).max(0);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class_name.as_ptr(), title.as_ptr(),
                WS_POPUP | WS_VISIBLE | WS_BORDER,
                x, 18, width, height, 0, 0, instance, std::ptr::null_mut()
            );
            if hwnd == 0 {
                let _ = tx.send(Err("screen_badge_not_visible".into()));
                return;
            }
            if cancel_thread.load(Ordering::Acquire) {
                DestroyWindow(hwnd);
                let _ = tx.send(Err("screen_consent_timed_out".into()));
                return;
            }
            BADGE_HWND.store(hwnd, Ordering::Release);
            ACTIVE.store(true, Ordering::Release);
            let _ = tx.send(Ok(()));
            let mut msg: Msg = mem::zeroed();
            loop {
                if GetMessageW(&mut msg, 0, 0, 0) <= 0 { break; }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            ACTIVE.store(false, Ordering::Release);
            BADGE_HWND.store(0, Ordering::Release);
        });
        let response = rx.recv_timeout(CONSENT_TIMEOUT);
        if response.is_err() {
            cancelled.store(true, Ordering::Release);
            return Err("screen_consent_timed_out".into());
        }
        response.map_err(|_| "screen_badge_start_timeout".to_string())??;
        if !visible_badge_is_live() { return Err("screen_badge_not_running_or_visible".into()); }
        Ok(Self { _active: Arc::new(()) })
    }
    pub fn active(&self) -> bool { visible_badge_is_live() }
}
impl Drop for VisibleBadge {
    fn drop(&mut self) {
        ACTIVE.store(false, Ordering::Release);
        let hwnd = BADGE_HWND.load(Ordering::Acquire);
        if hwnd != 0 { unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0); } }
    }
}

fn visible_badge_is_live() -> bool {
    if !ACTIVE.load(Ordering::Acquire) { return false; }
    let hwnd = BADGE_HWND.load(Ordering::Acquire);
    hwnd != 0 && unsafe { IsWindow(hwnd) != 0 && IsWindowVisible(hwnd) != 0 }
}

pub fn capture_jpeg() -> Result<Vec<u8>, String> {
    if !visible_badge_is_live() {
        return Err("screen_badge_must_be_visible".into());
    }
    let (width, height) = unsafe { (GetSystemMetrics(0), GetSystemMetrics(1)) };
    if width < 256 || height < 200 || width > 8192 || height > 8192
       || (width as u64)*(height as u64) > 35_000_000 {
        return Err("invalid_interactive_screen_dimensions".into());
    }
    let stride = ((width as usize * 3) + 3) & !3usize;
    let screen_bytes = stride.checked_mul(height as usize).ok_or("screen_size_overflow")?;
    let info = BitmapInfo {
        header: BitmapInfoHeader {
            size: mem::size_of::<BitmapInfoHeader>() as u32,
            width, height: -height, planes: 1, bit_count: 24, compression: 0,
            image_bytes: screen_bytes as u32,
            x_pixels: 0, y_pixels: 0, colors_used: 0, colors_important: 0
        },
        colors: [0],
    };
    let mut pixels: *mut c_void = std::ptr::null_mut();
    unsafe {
        let screen = GetDC(0);
        if screen == 0 { return Err("interactive_screen_dc_unavailable".into()); }
        let memory = CreateCompatibleDC(screen);
        if memory == 0 {
            ReleaseDC(0, screen);
            return Err("screen_memory_dc_failed".into());
        }
        let bitmap = CreateDIBSection(screen, &info, 0, &mut pixels, 0, 0);
        if bitmap == 0 || pixels.is_null() {
            DeleteDC(memory); ReleaseDC(0,screen);
            return Err("screen_bitmap_allocation_failed".into());
        }
        let previous = SelectObject(memory, bitmap);
        let copied = BitBlt(memory, 0, 0, width, height, screen, 0, 0, SRCCOPY);
        let output = if copied != 0 && previous != 0 {
            let raw = std::slice::from_raw_parts(pixels as *const u8, screen_bytes);
            let target_width = width.min(1024) as usize;
            let target_height = ((target_width as f64 * height as f64 / width as f64).ceil() as usize).max(1);
            let mut rgb = vec![0u8; target_width * target_height * 3];
            for y in 0..target_height {
                let sy = y * height as usize / target_height;
                for x in 0..target_width {
                    let sx = x * width as usize / target_width;
                    let src = sy * stride + sx * 3;
                    let dst = (y * target_width + x) * 3;
                    rgb[dst] = raw[src+2];
                    rgb[dst+1] = raw[src+1];
                    rgb[dst+2] = raw[src];
                }
            }
            let mut jpeg = Vec::with_capacity(256*1024);
            let result = Encoder::new(&mut jpeg, 65)
                .encode(&rgb, target_width as u16, target_height as u16, ColorType::Rgb)
                .map_err(|_| "jpeg_encoding_failed".to_owned());
            result.map(|_| jpeg)
        } else {
            Err("bitblt_screen_capture_failed".into())
        };
        if previous != 0 { SelectObject(memory, previous); }
        DeleteObject(bitmap);
        DeleteDC(memory);
        ReleaseDC(0, screen);
        output
    }
}
#[cfg(test)]
mod consent_tests {
    use super::*;
    #[test]
    fn hidden_or_missing_badge_never_counts_as_active() {
        ACTIVE.store(false, Ordering::Release);
        BADGE_HWND.store(0, Ordering::Release);
        assert!(!visible_badge_is_live());
        ACTIVE.store(true, Ordering::Release);
        assert!(!visible_badge_is_live());
        ACTIVE.store(false, Ordering::Release);
    }
    #[test]
    fn timed_out_consent_never_authorizes_capture() {
        assert!(!can_continue_after_consent(6, true));
        assert!(can_continue_after_consent(6, false));
        assert!(!can_continue_after_consent(7, false));
        assert!(CONSENT_TIMEOUT >= Duration::from_secs(60));
    }
    #[test]
    fn consent_is_fail_closed() {
        assert!(consent_approved(6));
        for code in [0, 1, 2, 3, 4, 5, 7, -1] {
            assert!(!consent_approved(code), "unexpected approval for {code}");
        }
    }
}