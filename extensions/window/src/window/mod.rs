//! `ptyra window`: the native macOS window (PRD section 7, M19 and M35).
//!
//! It is a grid client, for the primary pane's cells, and a control client, for the
//! tree, history, asks, input, and everything else. It draws with Metal, shapes text
//! with Core Text, follows the system appearance, and keeps the human's hotkey, the
//! command palette, and the inspector on screen. Closing it leaves the server and the
//! shells running.

use std::cell::RefCell;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{sel, AllocAnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSAutoresizingMaskOptions, NSBackingStoreType,
    NSButton, NSColor, NSEventMask, NSImage, NSImageView, NSLayoutAttribute, NSLineBreakMode,
    NSMenu, NSMenuItem, NSPasteboard, NSPasteboardTypeString, NSScreen, NSSearchField, NSStackView,
    NSStackViewGravity, NSTextField, NSUserInterfaceLayoutOrientation, NSView, NSWindow,
    NSWindowStyleMask,
};
use objc2_core_foundation::CGSize;
use objc2_foundation::{
    NSData, NSDate, NSDefaultRunLoopMode, NSEdgeInsets, NSPoint, NSRect, NSSize, NSString,
};
use objc2_metal::MTLCommandBuffer;
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use ptyra::frame::{decode_all, ServerFrame, WireCell};
use serde_json::{json, Value};

mod render;
mod ui;

use render::{Look, Renderer};
use ui::{tag, Cmd, Controller, GridView, Shared};

const SIDEBAR: f64 = 280.0;
/// Space around the grid, in points, drawn in the terminal's background.
const PAD: f64 = 8.0;
const PALETTE_ROWS: [&str; 5] = [
    "New Tab",
    "Rename Tab",
    "Resize to Window",
    "Copy",
    "Search",
];

pub fn open() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--bench") {
        let frames = args.get(1).and_then(|n| n.parse().ok()).unwrap_or(1000);
        return render::bench(frames);
    }
    let socket = crate::control_path();
    let mut rpc = match crate::Rpc::connect(&socket) {
        Ok(rpc) => rpc,
        Err(err) => {
            eprintln!("ptyra: no server at {}: {err}", socket.display());
            return ExitCode::from(2);
        }
    };
    let Some(mtm) = MainThreadMarker::new() else {
        eprintln!("ptyra: the window runs on the main thread");
        return ExitCode::from(2);
    };
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.finishLaunching();
    let mut dark = is_dark(&app);
    let attached = match rpc.attach(
        &socket,
        json!({"caps":["images"],"appearance":appearance(dark)}),
    ) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("ptyra: {e}");
            return ExitCode::FAILURE;
        }
    };
    let client = client_id(&attached);
    rpc.view = Some((client.clone(), crate::json_field(&attached, "token")));
    rpc.register(&socket);
    let owned = started_by_a_pipe_or_terminal();
    let scale = NSScreen::mainScreen(mtm).map_or(2.0, |screen| screen.backingScaleFactor());
    let Some(renderer) = Renderer::new(scale) else {
        eprintln!("ptyra: no Metal device");
        return ExitCode::from(2);
    };
    let mut renderer = renderer;
    let shared = Rc::new(RefCell::new(Shared {
        cell: renderer.cell_pt(),
        ..Shared::default()
    }));
    let controller = Controller::new(mtm, shared.clone());
    let ui = Ui::build(mtm, &app, &shared, &controller, &renderer);
    hotkey::register();
    let grid = GridClient::start(&socket);

    let mut frame = Value::Null;
    let mut shown = String::new();
    let mut drawn_image: Option<Value> = None;
    let mut image_label = String::new();
    let mut seen = false;
    let mut last_poll = Instant::now() - Duration::from_secs(1);
    let mut look = Look::default();
    let mut drawn_look: Option<Look> = None;
    let mut sent_size = (0u16, 0u16);
    let mut secure = false;
    let mut focused = false;
    let mut hover = (0u16, 0u16);
    let mut answers: Vec<(Value, String, String)> = Vec::new();
    let mut sidebar_key = String::new();
    loop {
        if owned && stdin_closed() {
            break;
        }
        pump(&app);
        let active = ui.focused();
        if active && !focused {
            let _ = rpc.call("view.focus", &json!({"client": client}).to_string());
        }
        focused = active;
        if hotkey::take() {
            ui.toggle_quick(&app);
            drawn_look = None; // a newly shown panel has nothing drawn yet
        }
        let mut polled = false;
        let cmds = std::mem::take(&mut shared.borrow_mut().cmds);
        for cmd in cmds {
            polled |= matches!(cmd, Cmd::Keys(_) | Cmd::Tag(_) | Cmd::Paste);
            match cmd {
                Cmd::Keys(keys) => {
                    let _ = rpc.call(
                        "view.input",
                        &json!({"client": client, "keys": keys}).to_string(),
                    );
                }
                Cmd::Click(row, col) => {
                    let _ = rpc.call(
                        "view.click",
                        &json!({"client": client, "row": row, "col": col}).to_string(),
                    );
                    hover = (row, col);
                }
                Cmd::Select(text) => {
                    let _ = rpc.call(
                        "view.select",
                        &json!({"client": client, "text": text}).to_string(),
                    );
                }
                Cmd::Hover(row, col) => hover = (row, col),
                Cmd::Copy => copy(&mut rpc, &client, mtm),
                Cmd::Paste => {
                    let text = unsafe {
                        NSPasteboard::generalPasteboard().stringForType(NSPasteboardTypeString)
                    };
                    if let Some(text) = text {
                        let _ = rpc.call(
                            "view.input",
                            &json!({"client": client, "paste": text.to_string()}).to_string(),
                        );
                    }
                }
                Cmd::Tag(code) => {
                    ui.on_tag(
                        code, &mut rpc, &client, &frame, &answers, &grid, mtm, &renderer,
                    );
                }
            }
        }
        if polled || last_poll.elapsed() >= Duration::from_millis(100) {
            last_poll = Instant::now();
            let Ok(reply) = rpc.call("view.frame", &json!({ "client": client }).to_string()) else {
                break;
            };
            frame = serde_json::from_str::<Value>(&reply)
                .map(|value| value["result"].clone())
                .unwrap_or(Value::Null);
            look = look_of(&frame, ui.focused(), shared.borrow().selection);
            {
                let mut shared = shared.borrow_mut();
                shared.text = frame["text"].as_str().unwrap_or("").to_string();
                shared.cursor = look.cursor.map_or((0, 0), |(row, col, _)| (row, col));
            }
            answers = answer_targets(&frame);
            let key = format!("{}{}", frame["history"], frame["asks"]);
            if key != sidebar_key {
                ui.fill_sidebar(&frame, &answers, &controller);
                ui.fill_palette_answers(&answers, &controller);
                sidebar_key = key;
            }
            if ui.inspector_open() {
                let inspected = rpc
                    .call(
                        "view.inspect",
                        &json!({"client": client, "row": hover.0, "col": hover.1}).to_string(),
                    )
                    .ok()
                    .and_then(|reply| serde_json::from_str::<Value>(&reply).ok())
                    .map(|value| value["result"].clone())
                    .unwrap_or(Value::Null);
                ui.show_inspection(&inspected);
            }
            // The newest listed image is shown beside the grid. NSImage reads PNG.
            let newest = frame["images"]
                .as_array()
                .and_then(|images| images.last().cloned());
            if newest != drawn_image {
                let size = newest
                    .as_ref()
                    .and_then(|image| image_bytes(&mut rpc, &client, image))
                    .and_then(|bytes| ui.show_image(&bytes));
                if newest.is_none() {
                    ui.show_image(&[]);
                }
                image_label = size
                    .map(|(width, height)| format!("image {width}x{height}"))
                    .unwrap_or_default();
                drawn_image = newest;
            }
            let summary = format!("{} {image_label}", summary(&frame))
                .trim()
                .to_string();
            if !summary.is_empty() && summary != shown {
                println!("{summary}");
                let _ = io::stdout().flush();
                ui.window.setTitle(&NSString::from_str(&title(&frame)));
                shown = summary;
            }
            // Secure input while this window is key and the keyboard pane has echo off.
            let want = ui.focused() && frame["secret"] == json!(true);
            if want != secure {
                hotkey::secure_input(want);
                secure = want;
            }
        }
        let now_dark = is_dark(&app);
        if now_dark != dark {
            dark = now_dark;
            let _ = rpc.call(
                "view.appearance",
                &json!({"client": client, "appearance": appearance(dark)}).to_string(),
            );
            last_poll = Instant::now() - Duration::from_secs(1);
        }
        // The window's size, as the size owner would send it (M34).
        let size = ui.grid_size(&renderer);
        if size != sent_size && size.0 > 0 && size.1 > 0 {
            grid.resize(size.0, size.1);
            sent_size = size;
        }
        let selection = shared.borrow().selection;
        look.selection = selection;
        let dirty = grid.take_dirty();
        if dirty || drawn_look != Some(look) {
            let rows = grid.rows();
            shared.borrow_mut().rows = rows
                .iter()
                .map(|row| row.iter().map(|cell| cell.text.clone()).collect())
                .collect();
            ui.present(&mut renderer, &rows, &look);
            drawn_look = Some(look);
        }
        if ui.window.isVisible() {
            seen = true;
        } else if seen {
            break;
        }
    }
    if secure {
        hotkey::secure_input(false);
    }
    ExitCode::SUCCESS
}

/// Drains pending events, waiting up to a frame for the first.
fn pump(app: &NSApplication) {
    let mut until = NSDate::dateWithTimeIntervalSinceNow(0.008);
    while let Some(event) = unsafe {
        app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&until),
            NSDefaultRunLoopMode,
            true,
        )
    } {
        app.sendEvent(&event);
        until = NSDate::distantPast();
    }
    app.updateWindows();
}

fn is_dark(app: &NSApplication) -> bool {
    app.effectiveAppearance()
        .name()
        .to_string()
        .contains("Dark")
}

fn appearance(dark: bool) -> &'static str {
    if dark {
        "dark"
    } else {
        "light"
    }
}

fn look_of(frame: &Value, focused: bool, selection: Option<((u16, u16), (u16, u16))>) -> Look {
    let colors = &frame["colors"];
    let defaults = Look::default();
    let cursor = &frame["cursor"];
    let at = |key: &str| cursor[key].as_u64().and_then(|n| u16::try_from(n).ok());
    Look {
        fg: colors["fg"]
            .as_str()
            .and_then(render::hex)
            .unwrap_or(defaults.fg),
        bg: colors["bg"]
            .as_str()
            .and_then(render::hex)
            .unwrap_or(defaults.bg),
        cursor: match (at("row"), at("col"), cursor["visible"].as_bool()) {
            (Some(row), Some(col), Some(true)) => Some((row, col, focused)),
            _ => None,
        },
        selection,
        pad: PAD,
    }
}

/// Each declared choice of each open ask: the ask id, the choice label, the prompt.
fn answer_targets(frame: &Value) -> Vec<(Value, String, String)> {
    let mut out = Vec::new();
    for ask in frame["asks"].as_array().into_iter().flatten() {
        let prompt = ask["prompt"].as_str().unwrap_or("").to_string();
        for choice in ask["choices"].as_array().into_iter().flatten() {
            // `view.frame` lists a choice by its label. `{label, keys}` is accepted too.
            if let Some(label) = choice.as_str().or_else(|| choice["label"].as_str()) {
                out.push((ask["id"].clone(), label.to_string(), prompt.clone()));
            }
        }
    }
    out
}

fn copy(rpc: &mut crate::Rpc, client: &str, _mtm: MainThreadMarker) {
    let reply = rpc
        .call("view.copy", &json!({ "client": client }).to_string())
        .ok()
        .and_then(|reply| serde_json::from_str::<Value>(&reply).ok());
    let Some(text) = reply
        .as_ref()
        .and_then(|value| value["result"]["clipboard"].as_str())
    else {
        return;
    };
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    unsafe { board.setString_forType(&NSString::from_str(text), NSPasteboardTypeString) };
}

/// The window's widgets. Everything here is a standard AppKit control, so VoiceOver
/// and the accessibility API read it as it is.
struct Ui {
    window: Retained<NSWindow>,
    grid: Retained<GridView>,
    layer: Retained<CAMetalLayer>,
    quick: Retained<NSWindow>,
    quick_grid: Retained<GridView>,
    quick_layer: Retained<CAMetalLayer>,
    history: Retained<NSStackView>,
    asks: Retained<NSStackView>,
    image: Retained<NSImageView>,
    palette: Retained<NSWindow>,
    filter: Retained<NSSearchField>,
    palette_rows: Retained<NSStackView>,
    palette_answers: Retained<NSStackView>,
    rename_row: Retained<NSStackView>,
    rename_field: Retained<NSTextField>,
    search_row: Retained<NSStackView>,
    search_field: Retained<NSTextField>,
    search_results: Retained<NSTextField>,
    inspector: Retained<NSWindow>,
    inspector_text: Retained<NSTextField>,
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn label(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let field = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    field.setPreferredMaxLayoutWidth(SIDEBAR - 24.0);
    field
}

fn heading(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let field = label(mtm, text);
    field.setFont(Some(&objc2_app_kit::NSFont::boldSystemFontOfSize(12.0)));
    field.setTextColor(Some(&NSColor::systemBlueColor()));
    field
}

fn colored_label(mtm: MainThreadMarker, text: &str, color: &NSColor) -> Retained<NSTextField> {
    let field = label(mtm, text);
    field.setTextColor(Some(color));
    field
}

fn history_color(line: &str) -> Retained<NSColor> {
    match crate::history_tone(line) {
        crate::HistoryTone::Failed => NSColor::systemRedColor(),
        crate::HistoryTone::Running => NSColor::systemCyanColor(),
        crate::HistoryTone::Ok => NSColor::systemGreenColor(),
        crate::HistoryTone::Dim => NSColor::secondaryLabelColor(),
    }
}

fn button(
    mtm: MainThreadMarker,
    title: &str,
    code: isize,
    controller: &Controller,
) -> Retained<NSButton> {
    let button = unsafe {
        NSButton::buttonWithTitle_target_action(
            &NSString::from_str(title),
            Some(controller),
            Some(Controller::action()),
            mtm,
        )
    };
    button.setTag(code);
    button
}

fn stack(mtm: MainThreadMarker, vertical: bool) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(if vertical {
        NSUserInterfaceLayoutOrientation::Vertical
    } else {
        NSUserInterfaceLayoutOrientation::Horizontal
    });
    stack.setAlignment(if vertical {
        NSLayoutAttribute::Leading
    } else {
        NSLayoutAttribute::CenterY
    });
    stack.setSpacing(6.0);
    stack
}

fn clear(stack: &NSStackView) {
    for view in stack.arrangedSubviews().iter() {
        stack.removeArrangedSubview(&view);
        view.removeFromSuperview();
    }
}

fn panel(mtm: MainThreadMarker, title: &str, frame: NSRect) -> Retained<NSWindow> {
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            frame,
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&NSString::from_str(title));
    window
}

fn metal_view(
    mtm: MainThreadMarker,
    shared: &Rc<RefCell<Shared>>,
    renderer: &Renderer,
    frame: NSRect,
) -> (Retained<GridView>, Retained<CAMetalLayer>) {
    let view = GridView::new(mtm, shared.clone(), frame);
    let layer = CAMetalLayer::new();
    layer.setDevice(Some(renderer.device()));
    layer.setPixelFormat(objc2_metal::MTLPixelFormat::BGRA8Unorm);
    layer.setFramebufferOnly(true);
    view.setLayer(Some(&layer));
    view.setWantsLayer(true);
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    (view, layer)
}

impl Ui {
    fn build(
        mtm: MainThreadMarker,
        app: &NSApplication,
        shared: &Rc<RefCell<Shared>>,
        controller: &Controller,
        renderer: &Renderer,
    ) -> Self {
        let (width, height) = (1000.0, 640.0);
        let window = panel(mtm, "ptyra", rect(80.0, 80.0, width, height));
        window.setStyleMask(window.styleMask() | NSWindowStyleMask::Miniaturizable);
        window.setAcceptsMouseMovedEvents(true);
        let content = NSView::initWithFrame(NSView::alloc(mtm), rect(0.0, 0.0, width, height));
        let (grid, layer) = metal_view(
            mtm,
            shared,
            renderer,
            rect(0.0, 0.0, width - SIDEBAR, height),
        );
        content.addSubview(&grid);

        let sidebar = stack(mtm, true);
        sidebar.setFrame(rect(width - SIDEBAR, 0.0, SIDEBAR, height));
        sidebar.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewMinXMargin
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        sidebar.setEdgeInsets(NSEdgeInsets {
            top: 12.0,
            left: 12.0,
            bottom: 12.0,
            right: 12.0,
        });
        let tools = stack(mtm, false);
        tools.addArrangedSubview(&button(mtm, "Commands", tag::COMMANDS, controller));
        tools.addArrangedSubview(&button(mtm, "Inspector", tag::INSPECTOR, controller));
        let history = stack(mtm, true);
        let asks = stack(mtm, true);
        let image = NSImageView::initWithFrame(
            NSImageView::alloc(mtm),
            rect(0.0, 0.0, SIDEBAR - 24.0, 120.0),
        );
        for view in [
            &*tools as &NSView,
            &heading(mtm, "History"),
            &history,
            &heading(mtm, "Asks"),
            &asks,
            &image,
        ] {
            sidebar.addView_inGravity(view, NSStackViewGravity::Top);
        }
        content.addSubview(&sidebar);
        window.setContentView(Some(&content));

        // The palette: a filter, the on-screen actions, and one row per ask choice.
        let palette = panel(mtm, "Commands", rect(200.0, 200.0, 360.0, 420.0));
        let body = stack(mtm, true);
        body.setFrame(rect(0.0, 0.0, 360.0, 420.0));
        body.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        body.setEdgeInsets(NSEdgeInsets {
            top: 12.0,
            left: 12.0,
            bottom: 12.0,
            right: 12.0,
        });
        let filter =
            NSSearchField::initWithFrame(NSSearchField::alloc(mtm), rect(0.0, 0.0, 330.0, 24.0));
        unsafe {
            filter.setTarget(Some(controller));
            filter.setAction(Some(Controller::action()));
        }
        filter.setTag(tag::FILTER);
        filter.setSendsSearchStringImmediately(true);
        let palette_rows = stack(mtm, true);
        for (index, row) in PALETTE_ROWS.iter().enumerate() {
            palette_rows.addArrangedSubview(&button(
                mtm,
                row,
                tag::PALETTE + index as isize,
                controller,
            ));
        }
        let palette_answers = stack(mtm, true);
        let rename_row = stack(mtm, false);
        let rename_field =
            NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(0.0, 0.0, 200.0, 24.0));
        rename_field.setPlaceholderString(Some(&NSString::from_str("Tab title")));
        rename_row.addArrangedSubview(&rename_field);
        rename_row.addArrangedSubview(&button(mtm, "Rename", tag::RENAME, controller));
        rename_row.setHidden(true);
        let search_row = stack(mtm, false);
        let search_field =
            NSTextField::initWithFrame(NSTextField::alloc(mtm), rect(0.0, 0.0, 200.0, 24.0));
        search_field.setPlaceholderString(Some(&NSString::from_str("Search history")));
        search_row.addArrangedSubview(&search_field);
        search_row.addArrangedSubview(&button(mtm, "Find", tag::FIND, controller));
        search_row.setHidden(true);
        let search_results = label(mtm, "");
        search_results.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        for view in [
            &*filter as &NSView,
            &palette_rows,
            &palette_answers,
            &rename_row,
            &search_row,
            &search_results,
        ] {
            body.addView_inGravity(view, NSStackViewGravity::Top);
        }
        palette.setContentView(Some(&body));

        let inspector = panel(mtm, "Inspector", rect(240.0, 160.0, 420.0, 520.0));
        let inspector_text = label(mtm, "Move the pointer over the grid.");
        inspector_text.setLineBreakMode(NSLineBreakMode::ByWordWrapping);
        inspector_text.setPreferredMaxLayoutWidth(396.0);
        inspector_text.setSelectable(true);
        let inspector_body = stack(mtm, true);
        inspector_body.setFrame(rect(0.0, 0.0, 420.0, 520.0));
        inspector_body.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        inspector_body.setEdgeInsets(NSEdgeInsets {
            top: 12.0,
            left: 12.0,
            bottom: 12.0,
            right: 12.0,
        });
        inspector_body.addView_inGravity(&inspector_text, NSStackViewGravity::Top);
        inspector.setContentView(Some(&inspector_body));

        // The quick terminal: the same pane in a panel at the top of the screen.
        let screen = NSScreen::mainScreen(mtm).map_or(rect(0.0, 0.0, 1440.0, 900.0), |screen| {
            screen.visibleFrame()
        });
        let quick_height = (screen.size.height * 0.4).round();
        let quick = panel(
            mtm,
            "Quick Terminal",
            rect(
                screen.origin.x,
                screen.origin.y + screen.size.height - quick_height,
                screen.size.width,
                quick_height,
            ),
        );
        quick.setLevel(3); // NSFloatingWindowLevel
        quick.setAcceptsMouseMovedEvents(true);
        let (quick_grid, quick_layer) = metal_view(
            mtm,
            shared,
            renderer,
            rect(0.0, 0.0, screen.size.width, quick_height),
        );
        quick.setContentView(Some(&quick_grid));

        menus(mtm, app, controller);
        window.makeKeyAndOrderFront(None);
        window.makeFirstResponder(Some(&grid));
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        Self {
            window,
            grid,
            layer,
            quick,
            quick_grid,
            quick_layer,
            history,
            asks,
            image,
            palette,
            filter,
            palette_rows,
            palette_answers,
            rename_row,
            rename_field,
            search_row,
            search_field,
            search_results,
            inspector,
            inspector_text,
        }
    }

    fn focused(&self) -> bool {
        self.window.isKeyWindow() || self.quick.isKeyWindow()
    }

    fn inspector_open(&self) -> bool {
        self.inspector.isVisible()
    }

    fn toggle_quick(&self, app: &NSApplication) {
        if self.quick.isVisible() {
            self.quick.orderOut(None);
        } else {
            self.quick.makeKeyAndOrderFront(None);
            self.quick.makeFirstResponder(Some(&self.quick_grid));
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }
    }

    /// Rows and columns that fit the main grid view.
    fn grid_size(&self, renderer: &Renderer) -> (u16, u16) {
        let bounds = self.grid.bounds();
        let (cw, ch) = renderer.cell_pt();
        let fit =
            |space: f64, cell: f64| ((space - 2.0 * PAD) / cell).floor().clamp(0.0, 1000.0) as u16;
        (fit(bounds.size.height, ch), fit(bounds.size.width, cw))
    }

    fn present(&self, renderer: &mut Renderer, rows: &[Vec<WireCell>], look: &Look) {
        let mut views = vec![(&self.grid, &self.layer, &self.window)];
        if self.quick.isVisible() {
            views.push((&self.quick_grid, &self.quick_layer, &self.quick));
        }
        for (view, layer, window) in views {
            let scale = window.backingScaleFactor();
            renderer.set_scale(scale);
            let size = view.bounds().size;
            layer.setContentsScale(scale);
            layer.setDrawableSize(CGSize::new(size.width * scale, size.height * scale));
            let Some(drawable) = layer.nextDrawable() else {
                continue;
            };
            let texture = drawable.texture();
            if let Some(commands) = renderer.draw(&texture, rows, look) {
                commands.presentDrawable(ProtocolObject::from_ref(&*drawable));
                commands.commit();
            }
        }
        let cell = renderer.cell_pt();
        self.grid.ivars().shared.borrow_mut().cell = cell;
    }

    fn fill_sidebar(
        &self,
        frame: &Value,
        answers: &[(Value, String, String)],
        controller: &Controller,
    ) {
        let mtm = MainThreadMarker::from(&*self.window);
        clear(&self.history);
        for row in frame["history"].as_array().into_iter().flatten() {
            if let Some(text) = row.as_str().filter(|text| !text.is_empty()) {
                let color = history_color(text);
                self.history
                    .addArrangedSubview(&colored_label(mtm, text, &color));
            }
        }
        clear(&self.asks);
        for ask in frame["asks"].as_array().into_iter().flatten() {
            let prompt = ask["prompt"].as_str().unwrap_or("");
            let color = NSColor::systemOrangeColor();
            self.asks
                .addArrangedSubview(&colored_label(mtm, prompt, &color));
            let choices = stack(mtm, false);
            for (index, (id, choice, _)) in answers.iter().enumerate() {
                if *id == ask["id"] {
                    choices.addArrangedSubview(&button(
                        mtm,
                        choice,
                        tag::ANSWER + index as isize,
                        controller,
                    ));
                }
            }
            self.asks.addArrangedSubview(&choices);
        }
    }

    fn fill_palette_answers(&self, answers: &[(Value, String, String)], controller: &Controller) {
        let mtm = MainThreadMarker::from(&*self.window);
        clear(&self.palette_answers);
        for (index, (_, choice, prompt)) in answers.iter().enumerate() {
            let title = format!("Answer {prompt}: {choice}");
            self.palette_answers.addArrangedSubview(&button(
                mtm,
                &title,
                tag::ANSWER + index as isize,
                controller,
            ));
        }
        self.apply_filter();
    }

    fn apply_filter(&self) {
        let needle = self.filter.stringValue().to_string().to_lowercase();
        for stack in [&self.palette_rows, &self.palette_answers] {
            for view in stack.arrangedSubviews().iter() {
                let Some(button) = view.downcast_ref::<NSButton>() else {
                    continue;
                };
                let title = button.title().to_string().to_lowercase();
                button.setHidden(!needle.is_empty() && !title.contains(&needle));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_tag(
        &self,
        code: isize,
        rpc: &mut crate::Rpc,
        client: &str,
        frame: &Value,
        answers: &[(Value, String, String)],
        grid: &GridClient,
        mtm: MainThreadMarker,
        renderer: &Renderer,
    ) {
        match code {
            tag::COMMANDS => {
                if self.palette.isVisible() {
                    self.done_with_palette();
                } else {
                    self.palette.makeKeyAndOrderFront(None);
                    self.palette.makeFirstResponder(Some(&self.filter));
                }
            }
            // The inspector only shows. It never takes the keyboard from the grid.
            tag::INSPECTOR => {
                if self.inspector.isVisible() {
                    self.inspector.orderOut(None);
                } else {
                    self.inspector.orderFront(None);
                }
            }
            tag::FILTER => self.apply_filter(),
            tag::RENAME => {
                let title = self.rename_field.stringValue().to_string();
                let keyboard = frame["layout"]["keyboard"].clone();
                let tab = frame["layout"]["panes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|pane| pane["id"] == keyboard)
                    .map(|pane| pane["tab"].clone())
                    .unwrap_or(Value::Null);
                if !title.trim().is_empty() {
                    let _ = rpc.call(
                        "tab.rename",
                        &json!({"tab": tab, "title": title}).to_string(),
                    );
                    self.rename_row.setHidden(true);
                    self.done_with_palette();
                }
            }
            tag::FIND => {
                let query = self.search_field.stringValue().to_string();
                let reply = rpc
                    .call(
                        "view.search",
                        &json!({"client": client, "query": query}).to_string(),
                    )
                    .ok()
                    .and_then(|reply| serde_json::from_str::<Value>(&reply).ok())
                    .unwrap_or(Value::Null);
                let hits: Vec<String> = reply["result"]["hits"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(20)
                    .map(|hit| {
                        hit.get("text").or(hit.get("command")).map_or_else(
                            || hit.to_string(),
                            |text| text.as_str().unwrap_or("").to_string(),
                        )
                    })
                    .collect();
                let text = if hits.is_empty() {
                    "No matches".to_string()
                } else {
                    hits.join("\n")
                };
                self.search_results
                    .setStringValue(&NSString::from_str(&text));
            }
            code if code >= tag::PALETTE => {
                match PALETTE_ROWS.get((code - tag::PALETTE) as usize) {
                    Some(&"New Tab") => {
                        let _ = rpc.call("tab.create", "{}");
                        self.done_with_palette();
                    }
                    Some(&"Rename Tab") => {
                        self.rename_row.setHidden(false);
                        self.palette.makeFirstResponder(Some(&self.rename_field));
                    }
                    Some(&"Resize to Window") => {
                        let (rows, cols) = self.grid_size(renderer);
                        grid.resize(rows, cols);
                        self.done_with_palette();
                    }
                    Some(&"Copy") => {
                        copy(rpc, client, mtm);
                        self.done_with_palette();
                    }
                    Some(&"Search") => {
                        self.search_row.setHidden(false);
                        self.palette.makeFirstResponder(Some(&self.search_field));
                    }
                    _ => {}
                }
            }
            code if code >= tag::ANSWER => {
                if let Some((id, choice, _)) = answers.get((code - tag::ANSWER) as usize) {
                    let _ = rpc.call(
                        "view.answer",
                        &json!({"client": client, "id": id, "choice": choice}).to_string(),
                    );
                }
                if self.palette.isKeyWindow() {
                    self.done_with_palette();
                }
            }
            _ => {}
        }
    }

    /// Closes the palette and gives the keyboard back to the grid.
    fn done_with_palette(&self) {
        self.palette.orderOut(None);
        self.window.makeKeyAndOrderFront(None);
        self.window.makeFirstResponder(Some(&self.grid));
    }

    fn show_inspection(&self, inspected: &Value) {
        let cell = &inspected["cell"];
        let mut text = format!(
            "Cell row {} col {}\ntext {:?} width {}\nfg {} bg {}\n",
            cell["row"],
            cell["col"],
            cell["text"].as_str().unwrap_or(""),
            cell["width"],
            cell["fg"].as_str().unwrap_or(""),
            cell["bg"].as_str().unwrap_or(""),
        );
        let flags: Vec<&str> = [
            "bold", "dim", "italic", "strike", "blink", "inverse", "hidden",
        ]
        .into_iter()
        .filter(|flag| cell[*flag] == json!(true))
        .collect();
        if !flags.is_empty() {
            text.push_str(&flags.join(" "));
            text.push('\n');
        }
        if cell["underline"]
            .as_str()
            .is_some_and(|style| style != "none")
        {
            text.push_str(&format!(
                "underline {} {}\n",
                cell["underline"].as_str().unwrap_or(""),
                cell["underline_color"].as_str().unwrap_or("")
            ));
        }
        if let Some(link) = cell["link"].as_str() {
            text.push_str(&format!("link {link}\n"));
        }
        text.push_str("\nLast control sequences\n");
        for sequence in inspected["sequences"].as_array().into_iter().flatten() {
            text.push_str(sequence.as_str().unwrap_or(""));
            text.push('\n');
        }
        self.inspector_text
            .setStringValue(&NSString::from_str(&text));
    }

    /// Draws the image, or clears it for empty bytes. Returns the decoded size.
    fn show_image(&self, bytes: &[u8]) -> Option<(f64, f64)> {
        if bytes.is_empty() {
            self.image.setImage(None);
            return None;
        }
        let data = NSData::with_bytes(bytes);
        let image = NSImage::initWithData(NSImage::alloc(), &data)?;
        let size = image.size();
        self.image.setImage(Some(&image));
        Some((size.width, size.height))
    }
}

/// The app menu, the platform Edit menu, and a View menu with Commands and Inspector,
/// which have no key equivalent.
fn menus(mtm: MainThreadMarker, app: &NSApplication, controller: &Controller) {
    let item = |title: &str, action: Option<objc2::runtime::Sel>, key: &str| unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(title),
            action,
            &NSString::from_str(key),
        )
    };
    let bar = NSMenu::new(mtm);
    let submenu = |title: &str, items: Vec<Retained<NSMenuItem>>| {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for entry in items {
            menu.addItem(&entry);
        }
        let holder = item(title, None, "");
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    };
    submenu(
        "ptyra",
        vec![item("Quit ptyra window", Some(sel!(terminate:)), "q")],
    );
    submenu(
        "Edit",
        vec![
            item("Copy", Some(sel!(copy:)), "c"),
            item("Paste", Some(sel!(paste:)), "v"),
        ],
    );
    let commands = item("Commands", Some(Controller::action()), "");
    let inspector = item("Inspector", Some(Controller::action()), "");
    for (entry, code) in [(&commands, tag::COMMANDS), (&inspector, tag::INSPECTOR)] {
        unsafe { entry.setTarget(Some(controller)) };
        entry.setTag(code);
    }
    submenu("View", vec![commands, inspector]);
    app.setMainMenu(Some(&bar));
}

/// The grid socket session: cells of the primary pane, and the size owner's resize.
struct GridClient {
    state: Arc<Mutex<Vec<Vec<WireCell>>>>,
    dirty: Arc<AtomicBool>,
    writer: Option<Mutex<UnixStream>>,
}

impl GridClient {
    fn start(control: &Path) -> Self {
        let state = Arc::new(Mutex::new(Vec::new()));
        let dirty = Arc::new(AtomicBool::new(false));
        let pid = std::fs::read_to_string(format!("{}.pid", control.display())).unwrap_or_default();
        let path = crate::grid_path(pid.trim());
        let Ok(mut stream) = UnixStream::connect(&path) else {
            eprintln!("ptyra: no grid socket at {}", path.display());
            return Self {
                state,
                dirty,
                writer: None,
            };
        };
        let _ = writeln!(stream, r#"{{"proto":1,"caps":[]}}"#);
        let writer = stream.try_clone().ok();
        let (rows, flag) = (state.clone(), dirty.clone());
        std::thread::spawn(move || {
            let mut reader = BufReader::new(stream);
            let mut welcome = String::new();
            if reader.read_line(&mut welcome).unwrap_or(0) == 0 {
                return;
            }
            let mut acker = reader.get_ref().try_clone().ok();
            loop {
                let mut len = [0u8; 4];
                if reader.read_exact(&mut len).is_err() {
                    return;
                }
                let mut body = vec![0u8; u32::from_le_bytes(len) as usize];
                if reader.read_exact(&mut body).is_err() {
                    return;
                }
                let mut raw = len.to_vec();
                raw.extend(body);
                for frame in decode_all(&raw).unwrap_or_default() {
                    let seq = match frame {
                        ServerFrame::Snapshot(snapshot) => {
                            *rows.lock().expect("rows") = snapshot.rows;
                            snapshot.seq
                        }
                        ServerFrame::GridDiff(diff) => {
                            let mut grid = rows.lock().expect("rows");
                            for span in diff.rows {
                                let y = usize::from(span.y);
                                if y >= grid.len() {
                                    grid.resize(y + 1, Vec::new());
                                }
                                grid[y] = span.cells;
                            }
                            diff.seq
                        }
                        ServerFrame::Image(_) => continue,
                    };
                    flag.store(true, Ordering::Release);
                    if let Some(acker) = acker.as_mut() {
                        let _ = writeln!(acker, r#"{{"ack":{seq}}}"#);
                    }
                }
            }
        });
        Self {
            state,
            dirty,
            writer: writer.map(Mutex::new),
        }
    }

    fn take_dirty(&self) -> bool {
        self.dirty.swap(false, Ordering::AcqRel)
    }

    fn rows(&self) -> Vec<Vec<WireCell>> {
        self.state.lock().expect("rows").clone()
    }

    /// Sent as the size owner would. The server ignores it from any other client.
    fn resize(&self, rows: u16, cols: u16) {
        if let Some(writer) = &self.writer {
            let _ = writeln!(
                writer.lock().expect("grid writer"),
                r#"{{"resize":{{"rows":{rows},"cols":{cols}}}}}"#
            );
        }
    }
}

/// The global hotkey and secure event input, from the Carbon event manager. The
/// hotkey service needs no Accessibility permission.
mod hotkey {
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicBool, Ordering};

    static PRESSED: AtomicBool = AtomicBool::new(false);

    #[repr(C)]
    struct EventTypeSpec {
        class: u32,
        kind: u32,
    }

    #[repr(C)]
    struct HotKeyId {
        signature: u32,
        id: u32,
    }

    #[link(name = "Carbon", kind = "framework")]
    extern "C" {
        fn GetApplicationEventTarget() -> *mut c_void;
        fn InstallEventHandler(
            target: *mut c_void,
            handler: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32,
            count: usize,
            types: *const EventTypeSpec,
            data: *mut c_void,
            out: *mut *mut c_void,
        ) -> i32;
        fn RegisterEventHotKey(
            code: u32,
            modifiers: u32,
            id: HotKeyId,
            target: *mut c_void,
            options: u32,
            out: *mut *mut c_void,
        ) -> i32;
        fn EnableSecureEventInput() -> i32;
        fn DisableSecureEventInput() -> i32;
    }

    extern "C" fn on_hotkey(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
        PRESSED.store(true, Ordering::Release);
        0
    }

    const fn four(code: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*code)
    }

    /// Control and backtick (kVK_ANSI_Grave).
    pub fn register() {
        let spec = EventTypeSpec {
            class: four(b"keyb"),
            kind: 5,
        }; // kEventHotKeyPressed
        let mut handler = std::ptr::null_mut();
        let mut hotkey = std::ptr::null_mut();
        unsafe {
            let target = GetApplicationEventTarget();
            InstallEventHandler(
                target,
                on_hotkey,
                1,
                &spec,
                std::ptr::null_mut(),
                &mut handler,
            );
            RegisterEventHotKey(
                0x32,
                0x1000, // controlKey
                HotKeyId {
                    signature: four(b"tsqk"),
                    id: 1,
                },
                target,
                0,
                &mut hotkey,
            );
        }
    }

    pub fn take() -> bool {
        PRESSED.swap(false, Ordering::AcqRel)
    }

    pub fn secure_input(on: bool) {
        unsafe {
            if on {
                EnableSecureEventInput();
            } else {
                DisableSecureEventInput();
            }
        }
    }
}

fn client_id(attached: &str) -> String {
    serde_json::from_str::<Value>(attached)
        .ok()
        .and_then(|value| value["result"]["id"].as_str().map(str::to_string))
        .unwrap_or_default()
}

fn image_bytes(rpc: &mut crate::Rpc, client: &str, image: &Value) -> Option<Vec<u8>> {
    let params = json!({"client": client, "pane": image["pane"], "id": image["id"]});
    let reply = rpc.call("view.image", &params.to_string()).ok()?;
    let value: Value = serde_json::from_str(&reply).ok()?;
    ptyra::base64_decode(value["result"]["bytes"].as_str()?.as_bytes())
}

/// The window title: the keyboard pane and its tab's title.
fn title(frame: &Value) -> String {
    let keyboard = frame["layout"]["keyboard"].as_str().unwrap_or("");
    let tab = frame["layout"]["panes"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|pane| pane["id"] == json!(keyboard))
        .and_then(|pane| pane["tab"].as_str());
    let named = frame["layout"]["tabs"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|item| item["id"].as_str() == tab)
        .and_then(|item| item["title"].as_str());
    match named {
        Some(name) => format!("ptyra {name} {keyboard}"),
        None => format!("ptyra {keyboard}"),
    }
}

/// One line for stdout: the panes, history, and open asks.
fn summary(frame: &Value) -> String {
    let mut parts = Vec::new();
    if frame["secret"] == json!(true) {
        parts.push("[echo off: input not logged]".to_string());
    }
    for pane in frame["panes"].as_array().into_iter().flatten() {
        if let Some(id) = pane["id"].as_str() {
            parts.push(id.to_string());
        }
    }
    for row in frame["history"].as_array().into_iter().flatten() {
        if let Some(text) = row.as_str().filter(|text| !text.is_empty()) {
            parts.push(text.to_string());
        }
    }
    for ask in frame["asks"].as_array().into_iter().flatten() {
        if let Some(prompt) = ask["prompt"].as_str().filter(|prompt| !prompt.is_empty()) {
            parts.push(prompt.to_string());
        }
    }
    parts.join(" ")
}

/// The desktop app starts this window with `/dev/null` as stdin, which always reads as
/// closed and says nothing about whoever started it.
fn started_by_a_pipe_or_terminal() -> bool {
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    let null = unsafe {
        libc::fstat(0, &mut stat) == 0
            && stat.st_mode & libc::S_IFMT == libc::S_IFCHR
            && libc::isatty(0) == 0
    };
    !null
}

fn stdin_closed() -> bool {
    let mut fd = libc::pollfd {
        fd: 0,
        events: libc::POLLIN,
        revents: 0,
    };
    let ready = unsafe { libc::poll(&mut fd, 1, 0) };
    if ready <= 0 {
        return false;
    }
    if fd.revents & (libc::POLLHUP | libc::POLLNVAL) != 0 && fd.revents & libc::POLLIN == 0 {
        return true;
    }
    let mut buf = [0u8; 32];
    match io::stdin().read(&mut buf) {
        Ok(0) | Err(_) => true,
        Ok(_) => false,
    }
}
