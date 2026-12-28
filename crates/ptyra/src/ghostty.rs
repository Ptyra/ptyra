//! The emulator (M33): libghostty-vt through ghostty/shim.c. See PRD section 15.

use std::ffi::c_void;

#[repr(C)]
struct Ts {
    _private: [u8; 0],
}

/// `GhosttyMouseAction` values.
#[derive(Clone, Copy, Debug)]
pub enum MouseAction {
    Press = 0,
    Release = 1,
    Move = 2,
}

/// `GhosttyMouseButton` values. The wheel is two buttons.
#[derive(Clone, Copy, Debug)]
pub enum MouseButton {
    Left = 1,
    Right = 2,
    Middle = 3,
    WheelUp = 4,
    WheelDown = 5,
}

/// Shift is not here: with it, the mouse belongs to the client's selection.
#[derive(Clone, Copy, Debug)]
pub struct Mouse {
    pub action: MouseAction,
    pub button: MouseButton,
    pub ctrl: bool,
    pub alt: bool,
}

extern "C" {
    fn ts_dirty_rows(ts: *mut Ts, dirty: *mut u8, rows: usize) -> bool;
    fn ts_new(cols: u16, rows: u16) -> *mut Ts;
    fn ts_free(ts: *mut Ts);
    fn ts_feed(ts: *mut Ts, bytes: *const u8, len: usize);
    fn ts_resize(ts: *mut Ts, cols: u16, rows: u16) -> bool;
    fn ts_palette(ts: *mut Ts, out: *mut u8) -> bool;
    fn ts_take_replies(ts: *mut Ts, out: *mut u8, cap: usize) -> usize;
    fn ts_scrollback_rows(ts: *mut Ts) -> usize;
    fn ts_alternate(ts: *mut Ts) -> bool;
    fn ts_mouse_tracking(ts: *mut Ts) -> bool;
    fn ts_mouse(
        ts: *mut Ts,
        action: i32,
        button: i32,
        mods: u16,
        row: u16,
        col: u16,
        rows: u16,
        cols: u16,
        out: *mut u8,
        cap: usize,
    ) -> usize;
    fn ts_cursor(ts: *mut Ts, row: *mut u16, col: *mut u16);
    fn ts_cursor_style(ts: *mut Ts) -> i32;
    fn ts_mode(ts: *mut Ts, mode: u16) -> i32;
    fn ts_mouse_shape(ts: *mut Ts) -> i32;
    fn ts_kitty_flags(ts: *mut Ts) -> i32;
    fn ts_progress(ts: *mut Ts, state: *mut i32, value: *mut i32);
    fn ts_set_appearance(ts: *mut Ts, appearance: i32);
    fn ts_set_colors(ts: *mut Ts, rgb: *const u8);
    fn ts_colors(ts: *mut Ts, out: *mut u8) -> bool;
    fn ts_style_ids(ts: *mut Ts, row: u32, cols: u16, ids: *mut u16) -> bool;
    #[allow(clippy::too_many_arguments)]
    fn ts_cell(
        ts: *mut Ts,
        history: bool,
        row: u32,
        col: u16,
        cps: *mut u32,
        cap: usize,
        width: *mut i32,
        flags: *mut i32,
        underline: *mut i32,
        fg_tag: *mut i32,
        fg: *mut u8,
        bg_tag: *mut i32,
        bg: *mut u8,
        ul_tag: *mut i32,
        ul: *mut u8,
        link: *mut u8,
        link_cap: usize,
        link_len: *mut usize,
    ) -> i32;
    fn ts_prompt_row(ts: *mut Ts, y: u32) -> bool;
    fn ts_logical_text(ts: *mut Ts, unwrap: bool, out: *mut *mut u8, len: *mut usize) -> i32;
    fn ts_free_text(text: *mut u8, len: usize);
    fn ts_track(ts: *mut Ts, row: u16, col: u16) -> *mut c_void;
    fn ts_tracked_row(tracked: *mut c_void) -> i32;
    fn ts_untrack(tracked: *mut c_void);
}

/// One libghostty-vt terminal. Owned by one `Screen`, used under its lock.
pub struct Terminal(*mut Ts);

// The terminal is only touched through `&mut self` or `&self` under the pane's mutex.
unsafe impl Send for Terminal {}

/// A color as the emulator stores it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Default,
    Palette(u8),
    Rgb([u8; 3]),
}

/// One column, read from the emulator.
pub struct RawCell {
    pub text: String,
    pub width: u8,
    /// `GHOSTTY_STYLE_FLAG_*`: bit 0 bold, 1 italic, 2 faint, 3 blink, 4 inverse,
    /// 5 invisible, 6 strike, 7 overline.
    pub flags: u8,
    /// 0 none, 1 single, 2 double, 3 curly, 4 dotted, 5 dashed.
    pub underline: i32,
    pub fg: Color,
    pub bg: Color,
    pub underline_color: Color,
    pub link: Option<String>,
}

fn color(tag: i32, rgb: [u8; 3]) -> Color {
    match tag {
        1 => Color::Palette(rgb[0]),
        2 => Color::Rgb(rgb),
        _ => Color::Default,
    }
}

impl Terminal {
    /// # Panics
    ///
    /// Panics if libghostty-vt cannot allocate the terminal.
    pub fn new(rows: u16, cols: u16) -> Self {
        let ts = unsafe { ts_new(cols, rows) };
        assert!(!ts.is_null(), "ghostty_terminal_new failed");
        Self(ts)
    }

    /// The current 256-color palette, or `None` if the emulator gave none.
    pub fn dirty_rows(&self, rows: u16) -> Vec<u8> {
        let mut dirty = vec![0; usize::from(rows)];
        if !unsafe { ts_dirty_rows(self.0, dirty.as_mut_ptr(), dirty.len()) } {
            dirty.fill(1);
        }
        dirty
    }

    pub fn palette(&self) -> Option<[[u8; 3]; 256]> {
        let mut flat = [0u8; 768];
        if !unsafe { ts_palette(self.0, flat.as_mut_ptr()) } {
            return None;
        }
        let mut out = [[0u8; 3]; 256];
        for (index, rgb) in out.iter_mut().enumerate() {
            rgb.copy_from_slice(&flat[index * 3..index * 3 + 3]);
        }
        Some(out)
    }

    pub fn resize(&mut self, rows: u16, cols: u16) -> bool {
        unsafe { ts_resize(self.0, cols, rows) }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        unsafe { ts_feed(self.0, bytes.as_ptr(), bytes.len()) }
    }

    /// Bytes the emulator wants to send to the program (replies to its queries).
    pub fn take_replies(&mut self) -> Vec<u8> {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = unsafe { ts_take_replies(self.0, buf.as_mut_ptr(), buf.len()) };
            out.extend_from_slice(&buf[..n]);
            if n < buf.len() {
                return out;
            }
        }
    }

    pub fn scrollback_rows(&self) -> usize {
        unsafe { ts_scrollback_rows(self.0) }
    }

    pub fn alternate(&self) -> bool {
        unsafe { ts_alternate(self.0) }
    }

    pub fn mouse_tracking(&self) -> bool {
        unsafe { ts_mouse_tracking(self.0) }
    }

    /// One mouse event over a cell, as the program asked for it. Empty when it did not.
    pub fn mouse(&self, event: Mouse, at: (u16, u16), size: (u16, u16)) -> Vec<u8> {
        let mut out = [0; 64];
        let len = unsafe {
            ts_mouse(
                self.0,
                event.action as i32,
                event.button as i32,
                u16::from(event.ctrl) << 1 | u16::from(event.alt) << 2,
                at.0,
                at.1,
                size.0,
                size.1,
                out.as_mut_ptr(),
                out.len(),
            )
        };
        out[..len.min(out.len())].to_vec()
    }

    /// (row, col)
    pub fn cursor(&self) -> (u16, u16) {
        let (mut row, mut col) = (0, 0);
        unsafe { ts_cursor(self.0, &mut row, &mut col) };
        (row, col)
    }

    /// `GHOSTTY_CURSOR_STYLE_*`, as of the last `dirty_rows`.
    pub fn cursor_style(&self) -> i32 {
        unsafe { ts_cursor_style(self.0) }
    }

    /// A DEC private mode: `Some(true)` set, `Some(false)` reset, `None` unknown.
    pub fn mode(&self, mode: u16) -> Option<bool> {
        match unsafe { ts_mode(self.0, mode) } {
            1 => Some(true),
            0 => Some(false),
            _ => None,
        }
    }

    /// `GhosttyMouseShape`, or `None` when unset.
    pub fn mouse_shape(&self) -> Option<i32> {
        Some(unsafe { ts_mouse_shape(self.0) }).filter(|shape| *shape >= 0)
    }

    pub fn kitty_flags(&self) -> u8 {
        u8::try_from(unsafe { ts_kitty_flags(self.0) }).unwrap_or(0)
    }

    /// (state, percent) of the last OSC 9;4. State 0 is none or removed.
    pub fn progress(&self) -> (i32, i32) {
        let (mut state, mut value) = (0, -1);
        unsafe { ts_progress(self.0, &mut state, &mut value) };
        (state, value)
    }

    /// `None` unknown, `Some(true)` dark, `Some(false)` light.
    pub fn set_appearance(&mut self, dark: Option<bool>) {
        let value = match dark {
            None => -1,
            Some(false) => 0,
            Some(true) => 1,
        };
        unsafe { ts_set_appearance(self.0, value) }
    }

    /// Theme RGB: foreground, background, cursor, then 16 colors. `None` restores today's.
    pub fn set_colors(&mut self, rgb: Option<&[u8; 57]>) {
        unsafe { ts_set_colors(self.0, rgb.map_or(std::ptr::null(), |bytes| bytes.as_ptr())) }
    }

    /// Current foreground, background, and cursor.
    pub fn colors(&self) -> Option<[[u8; 3]; 3]> {
        let mut flat = [0u8; 9];
        if !unsafe { ts_colors(self.0, flat.as_mut_ptr()) } {
            return None;
        }
        Some([
            [flat[0], flat[1], flat[2]],
            [flat[3], flat[4], flat[5]],
            [flat[6], flat[7], flat[8]],
        ])
    }

    pub fn style_ids(&self, row: u32, ids: &mut [u16]) -> bool {
        unsafe { ts_style_ids(self.0, row, ids.len().try_into().unwrap(), ids.as_mut_ptr()) }
    }

    pub fn cell(&self, history: bool, row: u32, col: u16) -> Option<RawCell> {
        let mut cps = [0u32; 16];
        let (mut width, mut flags, mut underline, mut fg_tag, mut bg_tag, mut ul_tag) =
            (1, 0, 0, 0, 0, 0);
        let (mut fg, mut bg, mut ul) = ([0u8; 3], [0u8; 3], [0u8; 3]);
        let mut link = [0u8; 2048];
        let mut link_len = 0usize;
        let n = unsafe {
            ts_cell(
                self.0,
                history,
                row,
                col,
                cps.as_mut_ptr(),
                cps.len(),
                &mut width,
                &mut flags,
                &mut underline,
                &mut fg_tag,
                fg.as_mut_ptr(),
                &mut bg_tag,
                bg.as_mut_ptr(),
                &mut ul_tag,
                ul.as_mut_ptr(),
                link.as_mut_ptr(),
                link.len(),
                &mut link_len,
            )
        };
        let n = usize::try_from(n).ok()?;
        let text = cps[..n.min(cps.len())]
            .iter()
            .filter_map(|cp| char::from_u32(*cp))
            .collect();
        let link = (link_len > 0 && link_len <= link.len())
            .then(|| String::from_utf8_lossy(&link[..link_len]).into_owned());
        Some(RawCell {
            text,
            width: u8::try_from(width).unwrap_or(1),
            flags: u8::try_from(flags & 0xff).unwrap_or(0),
            underline,
            fg: color(fg_tag, fg),
            bg: color(bg_tag, bg),
            underline_color: color(ul_tag, ul),
            link,
        })
    }

    pub fn prompt_row(&self, y: u32) -> bool {
        unsafe { ts_prompt_row(self.0, y) }
    }
    pub fn logical_text(&self, unwrap: bool) -> String {
        let mut ptr = std::ptr::null_mut();
        let mut len = 0usize;
        if unsafe { ts_logical_text(self.0, unwrap, &mut ptr, &mut len) } != 0 || ptr.is_null() {
            return String::new();
        }
        let text =
            String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(ptr, len) }).into_owned();
        unsafe { ts_free_text(ptr, len) };
        text
    }

    /// Feeds `bytes` and returns how many rows the cell at (`row`, 0) moved up,
    /// or `None` when it left the screen.
    pub fn feed_tracking(&mut self, row: u16, bytes: &[u8]) -> Option<u16> {
        let tracked = unsafe { ts_track(self.0, row, 0) };
        self.feed(bytes);
        if tracked.is_null() {
            return Some(0);
        }
        let now = unsafe { ts_tracked_row(tracked) };
        unsafe { ts_untrack(tracked) };
        u16::try_from(now).ok().map(|now| row.saturating_sub(now))
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        unsafe { ts_free(self.0) }
    }
}
