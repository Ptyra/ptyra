use objc2::{runtime::AnyObject, AllocAnyThread, MainThreadMarker};
use objc2_app_kit::{
    NSApplication, NSBezierPath, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSForegroundColorAttributeName, NSImage, NSImageView, NSStringDrawing,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};
use std::cell::Cell;

fn label(count: u32) -> String {
    if count > 99 {
        "99+".into()
    } else {
        count.to_string()
    }
}

// macOS can hide the system badge even when the Dock bounce works.
pub fn set(count: u32) {
    thread_local! { static LAST: Cell<Option<u32>> = const { Cell::new(None) }; }
    let mtm = MainThreadMarker::new().expect("Dock updates run on the main thread");
    if LAST.get() == Some(count) {
        return;
    }
    let app = NSApplication::sharedApplication(mtm);
    let tile = app.dockTile();
    if count == 0 {
        tile.setContentView(None);
    } else if let Some(icon) = app.applicationIconImage() {
        let image = draw(&icon, count);
        tile.setContentView(Some(&NSImageView::imageViewWithImage(&image, mtm)));
    } else {
        return;
    }
    tile.display();
    LAST.set(Some(count));
}

#[allow(deprecated)] // Draw once into a fixed-size Dock image with lockFocus.
fn draw(icon: &NSImage, count: u32) -> objc2::rc::Retained<NSImage> {
    let size = NSSize::new(256., 256.);
    let image = NSImage::initWithSize(NSImage::alloc(), size);
    let text = NSString::from_str(&label(count));
    // AppKit's attribute keys require an NSFont and NSColor respectively.
    let attrs = unsafe {
        let font = NSFont::systemFontOfSize_weight(58., NSFontWeightMedium);
        NSDictionary::<NSString, AnyObject>::from_slices(
            &[NSFontAttributeName, NSForegroundColorAttributeName],
            &[&font, &NSColor::whiteColor()],
        )
    };
    let measured = unsafe { text.sizeWithAttributes(Some(&attrs)) };
    let h = 88.;
    let w = (measured.width + 40.).max(h);
    let origin = NSPoint::new(size.width - w, size.height - h);
    let rect = NSRect::new(origin, NSSize::new(w, h));
    let point = NSPoint::new(
        origin.x + (w - measured.width) / 2.,
        origin.y + (h - measured.height) / 2.,
    );

    image.lockFocus();
    icon.drawInRect(NSRect::new(NSPoint::ZERO, size));
    NSColor::systemRedColor().setFill();
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, h / 2., h / 2.).fill();
    unsafe { text.drawAtPoint_withAttributes(point, Some(&attrs)) };
    image.unlockFocus();
    image
}

#[test]
fn badge_label_caps_at_99_plus() {
    assert_eq!([1, 12, 99, 100].map(label), ["1", "12", "99", "99+"]);
}
