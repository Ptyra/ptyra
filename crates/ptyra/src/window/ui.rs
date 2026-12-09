//! The AppKit side of the window (M35): the grid view, which takes keys through the
//! system text input path and reads as a text area to VoiceOver, and the controller
//! that turns buttons and menu items into commands for the main loop.

use std::cell::RefCell;
use std::rc::Rc;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, Sel};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSResponder, NSTextInputClient, NSView};
use objc2_foundation::{
    NSArray, NSAttributedString, NSNotFound, NSPoint, NSRange, NSRect, NSString, NSUInteger,
};

/// What a view or a control asks the main loop to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Keys(String),
    Click(u16, u16),
    Select(String),
    Hover(u16, u16),
    Copy,
    Paste,
    /// A tagged button or menu item, see `tag`.
    Tag(isize),
}

/// Button and menu tags.
pub mod tag {
    pub const COMMANDS: isize = 1;
    pub const INSPECTOR: isize = 2;
    pub const FILTER: isize = 3;
    pub const RENAME: isize = 4;
    pub const FIND: isize = 5;
    /// Plus the index of the ask choice in the sidebar.
    pub const ANSWER: isize = 100;
    /// Plus the index of the palette row.
    pub const PALETTE: isize = 1000;
}

/// State the views read and the main loop writes, on the main thread only.
#[derive(Default)]
pub struct Shared {
    pub cmds: Vec<Cmd>,
    /// The primary screen's text, for VoiceOver.
    pub text: String,
    pub cursor: (u16, u16),
    /// Cell size in points, for mouse hits and the input method's caret rect.
    pub cell: (f64, f64),
    pub rows: Vec<Vec<String>>,
    pub marked: String,
    pub drag: Option<(u16, u16)>,
    pub selection: Option<((u16, u16), (u16, u16))>,
}

pub struct ViewIvars {
    pub shared: Rc<RefCell<Shared>>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PtyraGridView"]
    #[ivars = ViewIvars]
    pub struct GridView;

    impl GridView {
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let flags = event.modifierFlags();
            let control = flags.contains(NSEventModifierFlags::Control)
                && !flags.contains(NSEventModifierFlags::Command);
            if control && !self.has_marked() {
                if let Some(text) = event.characters() {
                    let text = text.to_string();
                    if !text.is_empty() {
                        self.push(Cmd::Keys(text));
                        return;
                    }
                }
            }
            let events = NSArray::from_retained_slice(&[event.retain()]);
            self.interpretKeyEvents(&events);
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let (row, col) = self.cell_at(event);
            let mut shared = self.ivars().shared.borrow_mut();
            shared.drag = Some((row, col));
            shared.selection = None;
            shared.cmds.push(Cmd::Click(row, col));
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let end = self.cell_at(event);
            let mut shared = self.ivars().shared.borrow_mut();
            if let Some(start) = shared.drag {
                shared.selection = Some((start.min(end), start.max(end)));
            }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _event: &NSEvent) {
            let mut shared = self.ivars().shared.borrow_mut();
            shared.drag = None;
            if let Some((start, end)) = shared.selection {
                let text = selected_text(&shared.rows, start, end);
                if !text.is_empty() {
                    shared.cmds.push(Cmd::Select(text));
                }
            }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let (row, col) = self.cell_at(event);
            self.push(Cmd::Hover(row, col));
        }

        #[unsafe(method(copy:))]
        fn copy(&self, _sender: Option<&AnyObject>) {
            self.push(Cmd::Copy);
        }

        #[unsafe(method(paste:))]
        fn paste(&self, _sender: Option<&AnyObject>) {
            self.push(Cmd::Paste);
        }

        // VoiceOver reads the grid as a text area whose value is the primary screen.

        #[unsafe(method(isAccessibilityElement))]
        fn is_accessibility_element(&self) -> bool {
            true
        }

        #[unsafe(method_id(accessibilityRole))]
        fn accessibility_role(&self) -> Retained<NSString> {
            NSString::from_str("AXTextArea")
        }

        #[unsafe(method_id(accessibilityLabel))]
        fn accessibility_label(&self) -> Retained<NSString> {
            NSString::from_str("Terminal")
        }

        #[unsafe(method_id(accessibilityValue))]
        fn accessibility_value(&self) -> Retained<NSString> {
            NSString::from_str(&self.ivars().shared.borrow().text)
        }

        #[unsafe(method(accessibilityInsertionPointLineNumber))]
        fn accessibility_line(&self) -> isize {
            isize::from(self.ivars().shared.borrow().cursor.0 as i16)
        }

        #[unsafe(method(accessibilitySelectedTextRange))]
        fn accessibility_selected(&self) -> NSRange {
            let shared = self.ivars().shared.borrow();
            NSRange::new(cursor_offset(&shared.text, shared.cursor), 0)
        }
    }

    unsafe impl NSObjectProtocol for GridView {}

    unsafe impl NSTextInputClient for GridView {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert_text(&self, string: &AnyObject, _range: NSRange) {
            self.ivars().shared.borrow_mut().marked.clear();
            let text = text_of(string);
            if !text.is_empty() {
                self.push(Cmd::Keys(text));
            }
        }

        #[unsafe(method(doCommandBySelector:))]
        fn do_command(&self, selector: Sel) {
            if let Some(keys) = command_keys(selector) {
                self.push(Cmd::Keys(keys.to_string()));
            }
        }

        // ponytail: the composition string is kept but not drawn; the input method's
        // own candidate window shows it. Draw it at the cursor when that is not enough.
        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn set_marked_text(&self, string: &AnyObject, _selected: NSRange, _replace: NSRange) {
            self.ivars().shared.borrow_mut().marked = text_of(string);
        }

        #[unsafe(method(unmarkText))]
        fn unmark_text(&self) {
            self.ivars().shared.borrow_mut().marked.clear();
        }

        #[unsafe(method(hasMarkedText))]
        fn has_marked_text(&self) -> bool {
            self.has_marked()
        }

        #[unsafe(method(markedRange))]
        fn marked_range(&self) -> NSRange {
            let len = self.ivars().shared.borrow().marked.encode_utf16().count();
            if len == 0 {
                NSRange::new(NSNotFound as NSUInteger, 0)
            } else {
                NSRange::new(0, len)
            }
        }

        #[unsafe(method(selectedRange))]
        fn selected_range(&self) -> NSRange {
            NSRange::new(NSNotFound as NSUInteger, 0)
        }

        #[unsafe(method_id(validAttributesForMarkedText))]
        fn valid_attributes(&self) -> Retained<NSArray<NSString>> {
            NSArray::new()
        }

        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn attributed_substring(
            &self,
            _range: NSRange,
            _actual: *mut NSRange,
        ) -> Option<Retained<NSAttributedString>> {
            None
        }

        #[unsafe(method(characterIndexForPoint:))]
        fn character_index(&self, _point: NSPoint) -> NSUInteger {
            NSNotFound as NSUInteger
        }

        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, _range: NSRange, _actual: *mut NSRange) -> NSRect {
            let (cursor, cell) = {
                let shared = self.ivars().shared.borrow();
                (shared.cursor, shared.cell)
            };
            let local = NSRect::new(
                NSPoint::new(
                    super::PAD + f64::from(cursor.1) * cell.0,
                    super::PAD + f64::from(cursor.0) * cell.1,
                ),
                objc2_foundation::NSSize::new(cell.0, cell.1),
            );
            let in_window = self.convertRect_toView(local, None);
            match self.window() {
                Some(window) => window.convertRectToScreen(in_window),
                None => in_window,
            }
        }
    }
);

impl GridView {
    pub fn new(
        mtm: MainThreadMarker,
        shared: Rc<RefCell<Shared>>,
        frame: NSRect,
    ) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ViewIvars { shared });
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    fn push(&self, cmd: Cmd) {
        self.ivars().shared.borrow_mut().cmds.push(cmd);
    }

    fn has_marked(&self) -> bool {
        !self.ivars().shared.borrow().marked.is_empty()
    }

    fn cell_at(&self, event: &NSEvent) -> (u16, u16) {
        let point = self.convertPoint_fromView(event.locationInWindow(), None);
        let point = NSPoint::new(point.x - super::PAD, point.y - super::PAD);
        let cell = self.ivars().shared.borrow().cell;
        let clamp = |value: f64| value.max(0.0).min(f64::from(u16::MAX)) as u16;
        if cell.0 <= 0.0 || cell.1 <= 0.0 {
            return (0, 0);
        }
        (clamp(point.y / cell.1), clamp(point.x / cell.0))
    }
}

pub struct ControllerIvars {
    pub shared: Rc<RefCell<Shared>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "PtyraController"]
    #[ivars = ControllerIvars]
    pub struct Controller;

    impl Controller {
        #[unsafe(method(act:))]
        fn act(&self, sender: &AnyObject) {
            let tag: isize = unsafe { msg_send![sender, tag] };
            self.ivars().shared.borrow_mut().cmds.push(Cmd::Tag(tag));
        }
    }

    unsafe impl NSObjectProtocol for Controller {}
);

impl Controller {
    pub fn new(mtm: MainThreadMarker, shared: Rc<RefCell<Shared>>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(ControllerIvars { shared });
        unsafe { msg_send![super(this), init] }
    }

    pub fn action() -> Sel {
        sel!(act:)
    }
}

fn text_of(string: &AnyObject) -> String {
    if let Some(text) = string.downcast_ref::<NSString>() {
        return text.to_string();
    }
    if let Some(text) = string.downcast_ref::<NSAttributedString>() {
        return text.string().to_string();
    }
    String::new()
}

/// The keys an editing command from the text input system sends to the PTY.
// ponytail: arrows are the normal-mode `ESC [` form; DECCKM's `ESC O` form when a
// program needs it from the window.
fn command_keys(selector: Sel) -> Option<&'static str> {
    let name = selector.name().to_str().ok()?;
    Some(match name {
        "insertNewline:" | "insertLineBreak:" | "insertNewlineIgnoringFieldEditor:" => "\r",
        "deleteBackward:" | "deleteBackwardByDecomposingPreviousCharacter:" => "\u{7f}",
        "deleteForward:" => "\x1b[3~",
        "insertTab:" | "insertTabIgnoringFieldEditor:" => "\t",
        "insertBacktab:" => "\x1b[Z",
        "cancelOperation:" => "\x1b",
        "moveUp:" => "\x1b[A",
        "moveDown:" => "\x1b[B",
        "moveRight:" => "\x1b[C",
        "moveLeft:" => "\x1b[D",
        "moveToBeginningOfLine:" | "moveToLeftEndOfLine:" | "scrollToBeginningOfDocument:" => {
            "\x1b[H"
        }
        "moveToEndOfLine:" | "moveToRightEndOfLine:" | "scrollToEndOfDocument:" => "\x1b[F",
        "scrollPageUp:" | "pageUp:" => "\x1b[5~",
        "scrollPageDown:" | "pageDown:" => "\x1b[6~",
        _ => return None,
    })
}

/// The text between two cells, row-major, with trailing blanks trimmed per row.
pub fn selected_text(rows: &[Vec<String>], start: (u16, u16), end: (u16, u16)) -> String {
    let mut lines = Vec::new();
    for row in start.0..=end.0 {
        let Some(cells) = rows.get(usize::from(row)) else {
            break;
        };
        let from = if row == start.0 {
            usize::from(start.1)
        } else {
            0
        };
        let to = if row == end.0 {
            usize::from(end.1) + 1
        } else {
            cells.len()
        };
        let line: String = cells
            .iter()
            .take(to.min(cells.len()))
            .skip(from)
            .map(|cell| if cell.is_empty() { " " } else { cell.as_str() })
            .collect();
        lines.push(line.trim_end().to_string());
    }
    lines.join("\n")
}

/// The UTF-16 offset of the cursor in the screen text.
fn cursor_offset(text: &str, cursor: (u16, u16)) -> NSUInteger {
    let mut offset = 0;
    for (row, line) in text.split('\n').enumerate() {
        if row == usize::from(cursor.0) {
            let cols: usize = line
                .chars()
                .take(usize::from(cursor.1))
                .map(char::len_utf16)
                .sum();
            return offset + cols;
        }
        offset += line.encode_utf16().count() + 1;
    }
    offset
}
