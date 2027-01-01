//! What reaches a program while another one is in front: a key that is heard everywhere, and the screen that the
//! pointer is on. Only a Mac gives such a key to a program. Elsewhere the desktop has it, and starts us.

/// A key can be heard everywhere.
pub const HEARS: bool = cfg!(target_os = "macos");

/// A chord like `main-shift-space`, as the system wants it: the number of the key, and what is held with it. The
/// numbers say where a key is, so `a` is the one that has an A on an american keyboard.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn native(chord: &str) -> Option<(u32, u32)> {
    const KEYS: [(&str, u32); 67] = [
        ("a", 0),
        ("s", 1),
        ("d", 2),
        ("f", 3),
        ("h", 4),
        ("g", 5),
        ("z", 6),
        ("x", 7),
        ("c", 8),
        ("v", 9),
        ("b", 11),
        ("q", 12),
        ("w", 13),
        ("e", 14),
        ("r", 15),
        ("y", 16),
        ("t", 17),
        ("1", 18),
        ("2", 19),
        ("3", 20),
        ("4", 21),
        ("6", 22),
        ("5", 23),
        ("=", 24),
        ("9", 25),
        ("7", 26),
        ("-", 27),
        ("8", 28),
        ("0", 29),
        ("]", 30),
        ("o", 31),
        ("u", 32),
        ("[", 33),
        ("i", 34),
        ("p", 35),
        ("enter", 36),
        ("l", 37),
        ("j", 38),
        ("'", 39),
        ("k", 40),
        (";", 41),
        ("\\", 42),
        (",", 43),
        ("/", 44),
        ("n", 45),
        ("m", 46),
        (".", 47),
        ("tab", 48),
        ("space", 49),
        ("`", 50),
        ("left", 123),
        ("right", 124),
        ("down", 125),
        ("up", 126),
        ("f1", 122),
        ("f2", 120),
        ("f3", 99),
        ("f4", 118),
        ("f5", 96),
        ("f6", 97),
        ("f7", 98),
        ("f8", 100),
        ("f9", 101),
        ("f10", 109),
        ("f11", 103),
        ("f12", 111),
        ("backspace", 51),
    ];
    // the key itself can be a minus
    let last = chord.char_indices().next_back()?.0;
    let (held, key) = chord.split_at(chord[..last].rfind('-').map_or(0, |i| i + 1));
    let code = KEYS.iter().find(|k| k.0 == key)?.1;
    let held = held.split_terminator('-').try_fold(0, |all, name| {
        Some(
            all | match name {
                "main" => 1 << 8,
                "shift" => 1 << 9,
                "alt" => 1 << 11,
                "ctrl" => 1 << 12,
                _ => return None,
            },
        )
    })?;
    Some((code, held))
}

#[cfg(target_os = "macos")]
mod mac {
    use std::{ffi::c_void, ptr};

    #[repr(C)]
    struct Spec {
        class: u32,
        kind: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Name {
        whose: u32,
        id: u32,
    }
    type Heard = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;
    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> *mut c_void;
        fn InstallEventHandler(
            target: *mut c_void,
            heard: Heard,
            n: usize,
            specs: *const Spec,
            data: *mut c_void,
            out: *mut *mut c_void,
        ) -> i32;
        fn RemoveEventHandler(handler: *mut c_void) -> i32;
        fn RegisterEventHotKey(
            code: u32,
            held: u32,
            name: Name,
            target: *mut c_void,
            options: u32,
            out: *mut *mut c_void,
        ) -> i32;
        fn UnregisterEventHotKey(key: *mut c_void) -> i32;
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: f64,
        y: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreate(source: *const c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *const c_void) -> Point;
        fn CGGetDisplaysWithPoint(at: Point, most: u32, out: *mut u32, n: *mut u32) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(it: *const c_void);
    }

    const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    const PRESSED: u32 = 5;
    const OURS: u32 = u32::from_be_bytes(*b"argo");
    /// another program has it, and for itself alone
    const TAKEN: i32 = -9878;

    type Does = Box<dyn Fn()>;
    extern "C" fn heard(_: *mut c_void, _: *mut c_void, data: *mut c_void) -> i32 {
        // SAFETY: this is the box of a `Key` that is still there: it takes the handler away before the box.
        let does = unsafe { &*data.cast::<Does>() };
        does();
        0
    }

    pub struct Key {
        key: *mut c_void,
        handler: *mut c_void,
        does: *mut Does,
    }
    impl Key {
        pub fn new((code, held): (u32, u32), does: Does) -> Result<Self, String> {
            let why = |n: i32| match n {
                TAKEN => "another program has these keys".to_owned(),
                n => format!("the system does not give these keys: {n}"),
            };
            let mut it = Self {
                key: ptr::null_mut(),
                handler: ptr::null_mut(),
                does: Box::into_raw(Box::new(does)),
            };
            let spec = Spec {
                class: KEYBOARD,
                kind: PRESSED,
            };
            let name = Name { whose: OURS, id: 1 };
            // SAFETY: everything that is pointed at is alive during the calls, and `does` until `drop`.
            unsafe {
                let target = GetApplicationEventTarget();
                let data = it.does.cast();
                match InstallEventHandler(target, heard, 1, &spec, data, &mut it.handler) {
                    0 => {}
                    n => return Err(why(n)),
                }
                match RegisterEventHotKey(code, held, name, target, 0, &mut it.key) {
                    0 => Ok(it),
                    n => Err(why(n)),
                }
            }
        }
    }
    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: both are ours and are given back once, and nobody calls `does` after that.
            unsafe {
                if !self.key.is_null() {
                    UnregisterEventHotKey(self.key);
                }
                if !self.handler.is_null() {
                    RemoveEventHandler(self.handler);
                }
                drop(Box::from_raw(self.does))
            }
        }
    }
    pub fn screen() -> Option<u64> {
        // SAFETY: the event is ours, and there is room for the one number that is asked for.
        unsafe {
            let event = CGEventCreate(ptr::null());
            if event.is_null() {
                return None;
            }
            let at = CGEventGetLocation(event);
            CFRelease(event);
            let (mut id, mut n) = (0, 0);
            (CGGetDisplaysWithPoint(at, 1, &mut id, &mut n) == 0 && n > 0).then_some(id.into())
        }
    }
}

/// A key that is heard for as long as this is there.
pub struct Key {
    #[cfg(target_os = "macos")]
    _key: mac::Key,
}
impl Key {
    /// On the main thread of a program with windows. `does` is called there too, in the middle of whatever goes on.
    #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
    pub fn new(chord: &str, does: impl Fn() + 'static) -> Result<Self, String> {
        #[cfg(target_os = "macos")]
        {
            let key = native(chord).ok_or("the system does not know this key")?;
            Ok(Self {
                _key: mac::Key::new(key, Box::new(does))?,
            })
        }
        #[cfg(not(target_os = "macos"))]
        Err("only the desktop can hear a key everywhere".into())
    }
}
/// The number of the screen that the pointer is on, where that is to be known.
pub fn screen() -> Option<u64> {
    #[cfg(target_os = "macos")]
    return mac::screen();
    #[cfg(not(target_os = "macos"))]
    None
}

#[cfg(test)]
mod tests {
    use super::native;

    #[test]
    fn a_chord_has_its_number_and_what_is_held() {
        assert_eq!(native("alt-space"), Some((49, 0x800)));
        assert_eq!(native("main-shift-k"), Some((40, 0x300)));
        assert_eq!(native("ctrl--"), Some((27, 0x1000)));
        assert_eq!(native("f5"), Some((96, 0)));
        assert_eq!(native("super-k"), None);
        assert_eq!(native("main-ф"), None);
        assert_eq!(native(""), None);
    }
}
