//! Only for the tests of this crate: a window that says what was done to it, and turns red when it is clicked.
#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use x11rb::{
        connection::Connection,
        protocol::{Event, xproto::*},
        wrapper::ConnectionExt as _,
    };
    let (x, n) = x11rb::connect(None)?;
    let s = &x.setup().roots[n];
    let w = x.generate_id()?;
    let want = EventMask::BUTTON_PRESS | EventMask::KEY_PRESS;
    let look = CreateWindowAux::new()
        .background_pixel(0xffffff)
        .event_mask(want);
    x.create_window(
        0,
        w,
        s.root,
        0,
        0,
        300,
        200,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &look,
    )?;
    x.change_property8(
        PropMode::REPLACE,
        w,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        b"A test",
    )?;
    x.map_window(w)?;
    x.flush()?;
    loop {
        match x.wait_for_event()? {
            Event::ButtonPress(e) => {
                println!("button {} at {},{}", e.detail, e.event_x, e.event_y);
                if e.detail == 1 {
                    let red = ChangeWindowAttributesAux::new().background_pixel(0xc82828);
                    x.change_window_attributes(w, &red)?;
                    x.clear_area(false, w, 0, 0, 0, 0)?;
                    x.flush()?
                }
            }
            Event::KeyPress(e) => {
                let all = x.get_keyboard_mapping(e.detail, 1)?.reply()?;
                let state = u16::from(e.state);
                let shift = state & 1;
                let sign = all.keysyms[shift as usize];
                let words = [(1, " shift"), (4, " control"), (8, " alt")];
                let held: String = words
                    .iter()
                    .filter(|w| state & w.0 != 0)
                    .map(|w| w.1)
                    .collect();
                println!("sign {sign:x} held{held}");
                if sign == b'q' as u32 {
                    return Ok(());
                }
            }
            _ => {}
        }
    }
}
#[cfg(not(target_os = "linux"))]
fn main() {}
