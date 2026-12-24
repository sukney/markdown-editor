//! 读取本进程主窗口的真实客户区尺寸。
//!
//! cpui 的 `window_size()` 在窗口被拉伸 / 最大化 / 还原之后可能滞后，拿它算布局会让界面停在
//! 旧尺寸上。这里直接向系统要客户区尺寸，界面据此一次性铺满窗口。
//!
//! 一个进程可能同时存在多个顶层窗口（拖拽时的 OLE 提示窗、输入法辅助窗等），
//! 所以不能"拿到第一个可见窗口就用"——那样会按一个辅助小窗的尺寸排版，
//! 界面缩在左上角。这里取**客户区面积最大的那个**，并且在缓存失效时重新枚举。

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicIsize, Ordering};

    type Hwnd = isize;

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(cb: unsafe extern "system" fn(Hwnd, isize) -> i32, param: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn IsWindow(hwnd: Hwnd) -> i32;
        fn GetWindow(hwnd: Hwnd, cmd: u32) -> Hwnd;
        fn GetClientRect(hwnd: Hwnd, rect: *mut Rect) -> i32;
    }

    #[link(name = "winspool")]
    unsafe extern "system" {
        fn GetDefaultPrinterW(buffer: *mut u16, size: *mut u32) -> i32;
    }

    const GW_OWNER: u32 = 4;

    /// 枚举过程中记录面积最大的「无主可见窗口」。
    struct Best {
        hwnd: Hwnd,
        area: i64,
    }

    static MAIN: AtomicIsize = AtomicIsize::new(0);

    fn client_of(hwnd: Hwnd) -> Option<(f32, f32)> {
        let mut rect = Rect::default();
        // SAFETY: hwnd 是系统给出的句柄，rect 是栈上合法输出缓冲。
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            return None;
        }
        let (width, height) = (
            (rect.right - rect.left) as f32,
            (rect.bottom - rect.top) as f32,
        );
        if width > 0.0 && height > 0.0 {
            Some((width, height))
        } else {
            None
        }
    }

    unsafe extern "system" fn visit(hwnd: Hwnd, param: isize) -> i32 {
        let mut pid = 0u32;
        // SAFETY: hwnd 由系统在枚举中给出，指针指向栈上合法变量。
        unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
        if pid != std::process::id() || unsafe { IsWindowVisible(hwnd) } == 0 {
            return 1;
        }
        // 有拥有者的窗口是对话框 / 提示窗，不是主窗口。
        if unsafe { GetWindow(hwnd, GW_OWNER) } != 0 {
            return 1;
        }
        let Some((width, height)) = client_of(hwnd) else {
            return 1;
        };
        let best = unsafe { &mut *(param as *mut Best) };
        let area = i64::from(width as i32) * i64::from(height as i32);
        if area > best.area {
            best.hwnd = hwnd;
            best.area = area;
        }
        1
    }

    /// 找一个本进程可见的无主窗口，优先用缓存的那个。
    fn handle() -> Option<Hwnd> {
        let cached = MAIN.load(Ordering::Relaxed);
        if cached != 0 && unsafe { IsWindow(cached) } != 0 && client_of(cached).is_some() {
            return Some(cached);
        }
        let mut best = Best { hwnd: 0, area: 0 };
        // SAFETY: 回调只在枚举期间被系统调用，param 指向栈上合法结构。
        unsafe { EnumWindows(visit, &mut best as *mut Best as isize) };
        if best.hwnd == 0 {
            MAIN.store(0, Ordering::Relaxed);
            None
        } else {
            MAIN.store(best.hwnd, Ordering::Relaxed);
            Some(best.hwnd)
        }
    }

    /// 客户区尺寸（物理像素）。找不到窗口时返回 `None`，调用方退回 cpui 自己的尺寸。
    pub fn client_size() -> Option<(f32, f32)> {
        client_of(handle()?)
    }

    /// 系统默认打印机的名字，用来在状态栏告诉用户纸会出在哪台机器上。
    pub fn default_printer() -> Option<String> {
        let mut size = 0u32;
        // SAFETY: 传空缓冲只是查询所需长度，系统只写 size。
        unsafe { GetDefaultPrinterW(std::ptr::null_mut(), &mut size) };
        if size == 0 {
            return None;
        }
        let mut buffer = vec![0u16; size as usize];
        // SAFETY: buffer 正好是系统刚要求的长度（含结尾 NUL）。
        if unsafe { GetDefaultPrinterW(buffer.as_mut_ptr(), &mut size) } == 0 {
            return None;
        }
        let len = buffer
            .iter()
            .position(|ch| *ch == 0)
            .unwrap_or(buffer.len());
        String::from_utf16(&buffer[..len]).ok()
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn client_size() -> Option<(f32, f32)> {
        None
    }

    pub fn default_printer() -> Option<String> {
        None
    }
}

pub use imp::{client_size, default_printer};
