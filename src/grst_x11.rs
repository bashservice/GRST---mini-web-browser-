/// Własna biblioteka okienkowa (100% MIT, zero zewnętrznych crate'ów):
/// Bezpośrednie wiązania FFI do systemowego X11 (libX11.so) + własny framebuffer RGB,
/// obsługa myszy, klawiatury i timera dla gier.
use std::ffi::{c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_void, CString};
use std::ptr;

#[repr(C)]
pub struct Display {
    _private: [u8; 0],
}

#[repr(C)]
struct Visual {
    _private: [u8; 0],
}

#[repr(C)]
struct GC {
    _private: [u8; 0],
}

#[repr(C)]
struct XImage {
    width: c_int,
    height: c_int,
    xoffset: c_int,
    format: c_int,
    data: *mut c_char,
    byte_order: c_int,
    bitmap_unit: c_int,
    bitmap_bit_order: c_int,
    bitmap_pad: c_int,
    depth: c_int,
    bytes_per_line: c_int,
    bits_per_pixel: c_int,
    red_mask: c_ulong,
    green_mask: c_ulong,
    blue_mask: c_ulong,
    obdata: *mut c_char,
    f: XImageFuncs,
}

#[repr(C)]
struct XImageFuncs {
    create_image: *mut c_void,
    destroy_image: *mut c_void,
    get_pixel: *mut c_void,
    put_pixel: *mut c_void,
    sub_image: *mut c_void,
    add_pixel: *mut c_void,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct XKeyEvent {
    pub type_: c_int,
    pub serial: c_ulong,
    pub send_event: c_int,
    pub display: *mut Display,
    pub window: c_ulong,
    pub root: c_ulong,
    pub subwindow: c_ulong,
    pub time: c_ulong,
    pub x: c_int,
    pub y: c_int,
    pub x_root: c_int,
    pub y_root: c_int,
    pub state: c_uint,
    pub keycode: c_uint,
    pub same_screen: c_int,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct XButtonEvent {
    pub type_: c_int,
    pub serial: c_ulong,
    pub send_event: c_int,
    pub display: *mut Display,
    pub window: c_ulong,
    pub root: c_ulong,
    pub subwindow: c_ulong,
    pub time: c_ulong,
    pub x: c_int,
    pub y: c_int,
    pub x_root: c_int,
    pub y_root: c_int,
    pub state: c_uint,
    pub button: c_uint,
    pub same_screen: c_int,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct XMotionEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    window: c_ulong,
    root: c_ulong,
    subwindow: c_ulong,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    is_hint: c_char,
    same_screen: c_int,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct XClientMessageEvent {
    pub type_: c_int,
    pub serial: c_ulong,
    pub send_event: c_int,
    pub display: *mut Display,
    pub window: c_ulong,
    pub message_type: c_ulong,
    pub format: c_int,
    pub data: [c_long; 5],
}

#[repr(C)]
#[derive(Copy, Clone)]
struct XSelectionRequestEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    owner: c_ulong,
    requestor: c_ulong,
    selection: c_ulong,
    target: c_ulong,
    property: c_ulong,
    time: c_ulong,
}

#[repr(C)]
#[derive(Copy, Clone)]
struct XSelectionEvent {
    type_: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: *mut Display,
    requestor: c_ulong,
    selection: c_ulong,
    target: c_ulong,
    property: c_ulong,
    time: c_ulong,
}

#[repr(C)]
pub union XEvent {
    pub type_: c_int,
    pub xkey: XKeyEvent,
    pub xbutton: XButtonEvent,
    xmotion: XMotionEvent,
    pub xclient: XClientMessageEvent,
    xselectionrequest: XSelectionRequestEvent,
    xselection: XSelectionEvent,
    pub pad: [c_long; 24],
}

const KEY_PRESS: c_int = 2;
const BUTTON_PRESS: c_int = 4;
const BUTTON_RELEASE: c_int = 5;
const MOTION_NOTIFY: c_int = 6;
const EXPOSE: c_int = 12;
const CLIENT_MESSAGE: c_int = 33;
const SELECTION_CLEAR: c_int = 29;
const SELECTION_REQUEST: c_int = 30;
const SELECTION_NOTIFY: c_int = 31;

const EXPOSURE_MASK: c_long = 1 << 15;
const KEY_PRESS_MASK: c_long = 1 << 0;
const BUTTON_PRESS_MASK: c_long = 1 << 2;
const BUTTON_RELEASE_MASK: c_long = 1 << 3;
const POINTER_MOTION_MASK: c_long = 1 << 6;
const BUTTON1_MASK: c_uint = 1 << 8;
const STRUCTURE_NOTIFY_MASK: c_long = 1 << 17;
const CONTROL_MASK: c_uint = 1 << 2;
const PROP_MODE_REPLACE: c_int = 0;
const XA_ATOM: c_ulong = 4;

const Z_PIXMAP: c_int = 2;

#[link(name = "X11")]
extern "C" {
    fn XOpenDisplay(display_name: *const c_char) -> *mut Display;
    fn XCloseDisplay(display: *mut Display) -> c_int;
    fn XDefaultScreen(display: *mut Display) -> c_int;
    fn XRootWindow(display: *mut Display, screen_number: c_int) -> c_ulong;
    fn XDefaultVisual(display: *mut Display, screen_number: c_int) -> *mut Visual;
    fn XDefaultDepth(display: *mut Display, screen_number: c_int) -> c_int;
    fn XCreateSimpleWindow(
        display: *mut Display,
        parent: c_ulong,
        x: c_int,
        y: c_int,
        width: c_uint,
        height: c_uint,
        border_width: c_uint,
        border: c_ulong,
        background: c_ulong,
    ) -> c_ulong;
    fn XSetSelectionOwner(display: *mut Display, selection: c_ulong, owner: c_ulong, time: c_ulong);
    fn XGetSelectionOwner(display: *mut Display, selection: c_ulong) -> c_ulong;
    fn XConvertSelection(
        display: *mut Display,
        selection: c_ulong,
        target: c_ulong,
        property: c_ulong,
        requestor: c_ulong,
        time: c_ulong,
    );
    fn XChangeProperty(
        display: *mut Display,
        w: c_ulong,
        property: c_ulong,
        type_: c_ulong,
        format: c_int,
        mode: c_int,
        data: *const c_uchar,
        nelements: c_int,
    ) -> c_int;
    fn XSendEvent(
        display: *mut Display,
        w: c_ulong,
        propagate: c_int,
        event_mask: c_long,
        event_send: *mut XEvent,
    ) -> c_int;
    fn XGetWindowProperty(
        display: *mut Display,
        w: c_ulong,
        property: c_ulong,
        long_offset: c_long,
        long_length: c_long,
        delete: c_int,
        req_type: c_ulong,
        actual_type: *mut c_ulong,
        actual_format: *mut c_int,
        nitems: *mut c_ulong,
        bytes_after: *mut c_ulong,
        prop_return: *mut *mut c_uchar,
    ) -> c_int;
    fn XFree(data: *mut c_void) -> c_int;
    fn XStoreName(display: *mut Display, w: c_ulong, window_name: *const c_char) -> c_int;
    fn XSelectInput(display: *mut Display, w: c_ulong, event_mask: c_long) -> c_int;
    fn XMapWindow(display: *mut Display, w: c_ulong) -> c_int;
    fn XCreateGC(
        display: *mut Display,
        d: c_ulong,
        valuemask: c_ulong,
        values: *mut c_void,
    ) -> *mut GC;
    fn XFreeGC(display: *mut Display, gc: *mut GC) -> c_int;
    fn XPending(display: *mut Display) -> c_int;
    fn XNextEvent(display: *mut Display, event_return: *mut XEvent) -> c_int;
    fn XLookupString(
        event_struct: *mut XKeyEvent,
        buffer_return: *mut c_char,
        bytes_buffer: c_int,
        keysym_return: *mut c_ulong,
        status_in_out: *mut c_void,
    ) -> c_int;
    fn XCreateImage(
        display: *mut Display,
        visual: *mut Visual,
        depth: c_uint,
        format: c_int,
        offset: c_int,
        data: *mut c_char,
        width: c_uint,
        height: c_uint,
        bitmap_pad: c_int,
        bytes_per_line: c_int,
    ) -> *mut XImage;
    fn XPutImage(
        display: *mut Display,
        d: c_ulong,
        gc: *mut GC,
        image: *mut XImage,
        src_x: c_int,
        src_y: c_int,
        dest_x: c_int,
        dest_y: c_int,
        width: c_uint,
        height: c_uint,
    ) -> c_int;
    fn XFlush(display: *mut Display) -> c_int;
    fn XInternAtom(
        display: *mut Display,
        atom_name: *const c_char,
        only_if_exists: c_int,
    ) -> c_ulong;
    fn XSetWMProtocols(
        display: *mut Display,
        w: c_ulong,
        protocols: *mut c_ulong,
        count: c_int,
    ) -> c_int;
}

#[derive(Debug, Clone)]
pub enum WindowEvent {
    Quit,
    Expose,
    MouseClick {
        x: i32,
        y: i32,
        button: u32,
    },
    MouseDown {
        x: i32,
        y: i32,
        button: u32,
    },
    MouseMove {
        x: i32,
        y: i32,
        left_button_down: bool,
    },
    MouseUp {
        x: i32,
        y: i32,
        button: u32,
    },
    KeyPress {
        keysym: u64,
        ch: Option<char>,
        control: bool,
    },
    ClipboardText(Result<String, String>),
}

pub const XK_BACKSPACE: u64 = 0xff08;
pub const XK_RETURN: u64 = 0xff0d;
pub const XK_ESCAPE: u64 = 0xff1b;
pub const XK_LEFT: u64 = 0xff51;
pub const XK_UP: u64 = 0xff52;
pub const XK_RIGHT: u64 = 0xff53;
pub const XK_DOWN: u64 = 0xff54;
pub const XK_PAGE_UP: u64 = 0xff55;
pub const XK_PAGE_DOWN: u64 = 0xff56;
pub const XK_F1: u64 = 0xffbe;
pub const XK_F2: u64 = 0xffbf;
pub const XK_F3: u64 = 0xffc0;
pub const XK_F4: u64 = 0xffc1;

pub struct NativeWindow {
    display: *mut Display,
    window: c_ulong,
    gc: *mut GC,
    visual: *mut Visual,
    depth: u32,
    wm_delete: c_ulong,
    clipboard: c_ulong,
    utf8_string: c_ulong,
    string: c_ulong,
    targets: c_ulong,
    clipboard_property: c_ulong,
    clipboard_text: String,
    clipboard_pending: bool,
    clipboard_target: c_ulong,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

impl NativeWindow {
    pub fn open(title: &str, width: usize, height: usize) -> Result<Self, String> {
        unsafe {
            let display = XOpenDisplay(ptr::null());
            if display.is_null() {
                return Err("Nie można otworzyć serwera X11 (sprawdź zmienną DISPLAY)".into());
            }

            let screen = XDefaultScreen(display);
            let root = XRootWindow(display, screen);
            let visual = XDefaultVisual(display, screen);
            let depth = XDefaultDepth(display, screen) as u32;

            let window = XCreateSimpleWindow(
                display,
                root,
                80,
                60,
                width as c_uint,
                height as c_uint,
                2,
                0x111111,
                0x181c1e,
            );

            if let Ok(c_title) = CString::new(title) {
                XStoreName(display, window, c_title.as_ptr());
            }

            let wm_del_name = CString::new("WM_DELETE_WINDOW").unwrap();
            let mut wm_delete = XInternAtom(display, wm_del_name.as_ptr(), 0);
            XSetWMProtocols(display, window, &mut wm_delete, 1);
            let clipboard = XInternAtom(display, CString::new("CLIPBOARD").unwrap().as_ptr(), 0);
            let utf8_string =
                XInternAtom(display, CString::new("UTF8_STRING").unwrap().as_ptr(), 0);
            let string = XInternAtom(display, CString::new("STRING").unwrap().as_ptr(), 0);
            let targets = XInternAtom(display, CString::new("TARGETS").unwrap().as_ptr(), 0);
            let clipboard_property =
                XInternAtom(display, CString::new("GRST_CLIPBOARD").unwrap().as_ptr(), 0);

            XSelectInput(
                display,
                window,
                EXPOSURE_MASK
                    | KEY_PRESS_MASK
                    | BUTTON_PRESS_MASK
                    | BUTTON_RELEASE_MASK
                    | POINTER_MOTION_MASK
                    | STRUCTURE_NOTIFY_MASK,
            );

            let gc = XCreateGC(display, window, 0, ptr::null_mut());
            XMapWindow(display, window);
            XFlush(display);

            Ok(Self {
                display,
                window,
                gc,
                visual,
                depth,
                wm_delete,
                clipboard,
                utf8_string,
                string,
                targets,
                clipboard_property,
                clipboard_text: String::new(),
                clipboard_pending: false,
                clipboard_target: 0,
                width,
                height,
                pixels: vec![0x181c1e; width * height],
            })
        }
    }

    pub fn poll_event(&mut self) -> Option<WindowEvent> {
        unsafe {
            if XPending(self.display) <= 0 {
                return None;
            }
            let mut ev: XEvent = std::mem::zeroed();
            XNextEvent(self.display, &mut ev);

            match ev.type_ {
                EXPOSE => Some(WindowEvent::Expose),
                SELECTION_REQUEST => {
                    self.handle_selection_request(ev.xselectionrequest);
                    None
                }
                SELECTION_NOTIFY => {
                    if self.clipboard_pending
                        && ev.xselection.property == 0
                        && self.clipboard_target == self.utf8_string
                    {
                        self.clipboard_target = self.string;
                        XConvertSelection(
                            self.display,
                            self.clipboard,
                            self.string,
                            self.clipboard_property,
                            self.window,
                            0,
                        );
                        XFlush(self.display);
                        None
                    } else if self.clipboard_pending {
                        self.clipboard_pending = false;
                        Some(WindowEvent::ClipboardText(
                            self.read_clipboard_selection(ev.xselection),
                        ))
                    } else {
                        None
                    }
                }
                SELECTION_CLEAR => None,
                CLIENT_MESSAGE => {
                    let msg = ev.xclient;
                    if msg.data[0] as c_ulong == self.wm_delete {
                        Some(WindowEvent::Quit)
                    } else {
                        None
                    }
                }

                BUTTON_PRESS => {
                    let btn = ev.xbutton;
                    if btn.button >= 4 {
                        Some(WindowEvent::MouseClick {
                            x: btn.x,
                            y: btn.y,
                            button: btn.button,
                        })
                    } else {
                        Some(WindowEvent::MouseDown {
                            x: btn.x,
                            y: btn.y,
                            button: btn.button,
                        })
                    }
                }
                BUTTON_RELEASE => {
                    let btn = ev.xbutton;
                    Some(WindowEvent::MouseUp {
                        x: btn.x,
                        y: btn.y,
                        button: btn.button,
                    })
                }
                MOTION_NOTIFY => {
                    let motion = ev.xmotion;
                    Some(WindowEvent::MouseMove {
                        x: motion.x,
                        y: motion.y,
                        left_button_down: motion.state & BUTTON1_MASK != 0,
                    })
                }
                KEY_PRESS => {
                    let mut key_ev = ev.xkey;
                    let mut buf = [0 as c_char; 16];
                    let mut keysym: c_ulong = 0;
                    let len = XLookupString(
                        &mut key_ev,
                        buf.as_mut_ptr(),
                        buf.len() as c_int,
                        &mut keysym,
                        ptr::null_mut(),
                    );
                    let ch = if len > 0 {
                        let bytes: Vec<u8> =
                            buf[..len as usize].iter().map(|&c| c as c_uchar).collect();
                        std::str::from_utf8(&bytes)
                            .ok()
                            .and_then(|s| s.chars().next())
                    } else {
                        None
                    };
                    Some(WindowEvent::KeyPress {
                        keysym: keysym as u64,
                        ch,
                        control: key_ev.state & CONTROL_MASK != 0,
                    })
                }
                _ => None,
            }
        }
    }

    pub fn set_clipboard(&mut self, text: &str) -> Result<(), String> {
        if text.len() > 1024 * 1024 {
            return Err("Tekst schowka przekracza 1 MB".to_string());
        }
        unsafe {
            XSetSelectionOwner(self.display, self.clipboard, self.window, 0);
            if XGetSelectionOwner(self.display, self.clipboard) != self.window {
                return Err("Nie można przejąć systemowego schowka".to_string());
            }
            XFlush(self.display);
        }
        self.clipboard_text = text.to_string();
        Ok(())
    }

    pub fn request_clipboard(&mut self) -> Result<(), String> {
        self.clipboard_target = self.utf8_string;
        unsafe {
            XConvertSelection(
                self.display,
                self.clipboard,
                self.utf8_string,
                self.clipboard_property,
                self.window,
                0,
            );
            XFlush(self.display);
        }
        self.clipboard_pending = true;
        Ok(())
    }

    fn handle_selection_request(&mut self, request: XSelectionRequestEvent) {
        let property = if request.property == 0 {
            request.target
        } else {
            request.property
        };
        let mut supported = true;
        unsafe {
            if request.target == self.targets {
                let targets = [self.targets, self.utf8_string, self.string];
                XChangeProperty(
                    self.display,
                    request.requestor,
                    property,
                    XA_ATOM,
                    32,
                    PROP_MODE_REPLACE,
                    targets.as_ptr() as *const c_uchar,
                    targets.len() as c_int,
                );
            } else if request.target == self.utf8_string || request.target == self.string {
                XChangeProperty(
                    self.display,
                    request.requestor,
                    property,
                    request.target,
                    8,
                    PROP_MODE_REPLACE,
                    self.clipboard_text.as_ptr(),
                    self.clipboard_text.len() as c_int,
                );
            } else {
                supported = false;
            }

            let mut response = XEvent {
                xselection: XSelectionEvent {
                    type_: SELECTION_NOTIFY,
                    serial: 0,
                    send_event: 1,
                    display: self.display,
                    requestor: request.requestor,
                    selection: request.selection,
                    target: request.target,
                    property: if supported { property } else { 0 },
                    time: request.time,
                },
            };
            XSendEvent(self.display, request.requestor, 0, 0, &mut response);
            XFlush(self.display);
        }
    }

    fn read_clipboard_selection(&mut self, event: XSelectionEvent) -> Result<String, String> {
        if event.property == 0 {
            return Err("Aplikacja schowka nie udostępnia tekstu UTF-8".to_string());
        }
        let mut actual_type = 0;
        let mut actual_format = 0;
        let mut nitems = 0;
        let mut bytes_after = 0;
        let mut data = ptr::null_mut();
        let status = unsafe {
            XGetWindowProperty(
                self.display,
                self.window,
                event.property,
                0,
                262_144,
                1,
                0,
                &mut actual_type,
                &mut actual_format,
                &mut nitems,
                &mut bytes_after,
                &mut data,
            )
        };
        if status != 0 {
            return Err(format!("Nie można odczytać schowka (X11: {status})"));
        }
        if bytes_after > 0 {
            if !data.is_null() {
                unsafe {
                    XFree(data as *mut c_void);
                }
            }
            return Err("Tekst schowka przekracza limit odczytu".to_string());
        }
        if actual_format != 8 || actual_type == 0 {
            if !data.is_null() {
                unsafe {
                    XFree(data as *mut c_void);
                }
            }
            return Err("Schowek nie zawiera tekstu".to_string());
        }
        if nitems > 0 && data.is_null() {
            return Err("Schowek zwrócił pusty bufor".to_string());
        }
        let bytes = if nitems == 0 {
            &[][..]
        } else {
            unsafe { std::slice::from_raw_parts(data, nitems as usize) }
        };
        let result = String::from_utf8(bytes.to_vec())
            .map_err(|error| format!("Schowek nie zawiera tekstu UTF-8: {error}"));
        if !data.is_null() {
            unsafe {
                XFree(data as *mut c_void);
            }
        }
        result
    }

    pub fn present(&mut self) {
        unsafe {
            let ximage = XCreateImage(
                self.display,
                self.visual,
                self.depth,
                Z_PIXMAP,
                0,
                self.pixels.as_mut_ptr() as *mut c_char,
                self.width as c_uint,
                self.height as c_uint,
                32,
                (self.width * 4) as c_int,
            );
            if !ximage.is_null() {
                XPutImage(
                    self.display,
                    self.window,
                    self.gc,
                    ximage,
                    0,
                    0,
                    0,
                    0,
                    self.width as c_uint,
                    self.height as c_uint,
                );
                (*ximage).data = ptr::null_mut();
                let destroy_fn: extern "C" fn(*mut XImage) -> c_int =
                    std::mem::transmute((*ximage).f.destroy_image);
                destroy_fn(ximage);
                XFlush(self.display);
            }
        }
    }
}

impl Drop for NativeWindow {
    fn drop(&mut self) {
        unsafe {
            if !self.gc.is_null() {
                XFreeGC(self.display, self.gc);
            }
            if !self.display.is_null() {
                XCloseDisplay(self.display);
            }
        }
    }
}
