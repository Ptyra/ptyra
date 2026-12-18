use std::{fs, path::PathBuf};
struct Root(PathBuf);
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
// The test harness runs each test on its own thread, including during unwinding.
pub fn dir() -> PathBuf {
    thread_local! {
        static ROOT: Root = {
            let mut template=*b"/tmp/ptyra-test-XXXXXX\0";
            let path=unsafe{libc::mkdtemp(template.as_mut_ptr().cast())};
            assert!(!path.is_null());
            Root(PathBuf::from(unsafe{std::ffi::CStr::from_ptr(path)}.to_str().unwrap()))
        };
    }
    ROOT.with(|root| root.0.clone())
}
