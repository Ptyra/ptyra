use block2::{DynBlock, RcBlock};
use objc2::{
    define_class, msg_send,
    rc::Retained,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
    AnyThread, DefinedClass,
};
use objc2_foundation::{ns_string, NSBundle, NSDictionary, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest,
    UNNotificationResponse, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};
use tauri::{AppHandle, Emitter, Manager};

static GRANTED: AtomicBool = AtomicBool::new(false);

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "PtyraNotificationDelegate"]
    #[ivars = AppHandle]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl UNUserNotificationCenterDelegate for Delegate {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn received(
            &self,
            _center: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            completion: &DynBlock<dyn Fn()>,
        ) {
            let info = response.notification().request().content().userInfo();
            if let Some(pane) = info
                .objectForKey(ns_string!("pane"))
                .and_then(|value| value.downcast::<NSString>().ok())
            {
                let app = self.ivars();
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_focus();
                }
                let _ = app.emit(
                    "ptyra://notification-click",
                    serde_json::json!({"pane":pane.to_string()}),
                );
            }
            completion.call(());
        }
    }
);

pub fn setup(app: &AppHandle) {
    // currentNotificationCenter requires a bundle even in development.
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let this = Delegate::alloc().set_ivars(app.clone());
    let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
    center.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // The notification center holds only a weak reference.
    app.manage(delegate);

    let completion = RcBlock::new(|granted: Bool, error: *mut NSError| {
        GRANTED.store(granted.as_bool(), Ordering::Relaxed);
        if !granted.as_bool() {
            // The error, if present, is valid for the duration of this callback.
            eprintln!("macOS notifications refused: {:?}", unsafe {
                error.as_ref()
            });
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert | UNAuthorizationOptions::Badge,
        &completion,
    );
}

pub fn post(title: &str, body: &str, pane: &str) {
    if !GRANTED.load(Ordering::Relaxed) {
        return;
    }
    let millis = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let id = NSString::from_str(&format!("ptyra-{pane}-{millis}"));
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(body));
    let info = NSDictionary::from_slices(&[ns_string!("pane")], &[&*NSString::from_str(pane)]);
    // Both the key and value are property-list strings.
    unsafe { content.setUserInfo(info.cast_unchecked()) };
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&id, &content, None);
    UNUserNotificationCenter::currentNotificationCenter()
        .addNotificationRequest_withCompletionHandler(&request, None);
}
