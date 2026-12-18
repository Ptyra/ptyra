use std::os::unix::{io::AsRawFd, net::UnixStream};

pub fn pid(conn: &UnixStream) -> Option<i32> {
    #[cfg(target_os = "macos")]
    let (level, key, mut info) = (libc::SOL_LOCAL, libc::LOCAL_PEERPID, 0i32);
    #[cfg(target_os = "linux")]
    let (level, key, mut info) = (libc::SOL_SOCKET, libc::SO_PEERCRED, unsafe {
        std::mem::zeroed::<libc::ucred>()
    });
    let size = std::mem::size_of_val(&info) as libc::socklen_t;
    let mut len = size;
    if unsafe {
        libc::getsockopt(
            conn.as_raw_fd(),
            level,
            key,
            std::ptr::addr_of_mut!(info).cast(),
            &mut len,
        )
    } != 0
        || len != size
    {
        return None;
    }
    #[cfg(target_os = "linux")]
    let info = info.pid;
    (info > 0).then_some(info)
}

#[cfg(target_os = "macos")]
fn parent(pid: i32) -> Option<i32> {
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as i32;
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDT_SHORTBSDINFO,
            0,
            std::ptr::addr_of_mut!(info).cast(),
            size,
        )
    };
    (n == size).then_some(info.pbsi_ppid as i32)
}

#[cfg(target_os = "linux")]
fn parent(pid: i32) -> Option<i32> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    let fields = stat.rsplit(|b| *b == b')').next()?;
    std::str::from_utf8(fields)
        .ok()?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

pub fn outside(mut peer: Option<i32>, pane: impl Fn(u32) -> bool) -> bool {
    while let Some(pid) = peer {
        if pid <= 0 || pane(pid as u32) {
            return false;
        }
        if pid == 1 {
            return true;
        }
        peer = parent(pid);
    }
    false
}
