use std::os::unix::{io::AsRawFd, net::UnixStream};

/// What the attach check reads about one process.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Proc {
    pub ppid: i32,
    /// Start time, in platform units. A pid that is reused gets a later one.
    /// None when only the short info is readable (another user's process).
    pub start: Option<u64>,
    /// Controlling terminal device, if any.
    pub tty: Option<u64>,
    /// Session id, if readable.
    pub sid: Option<i32>,
}

/// The connecting process, pinned by its start time when the connection was accepted.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peer {
    pub pid: i32,
    pub start: u64,
}

pub fn peer(conn: &UnixStream) -> Option<Peer> {
    let pid = pid(conn)?;
    Some(Peer {
        pid,
        start: info(pid)?.start?,
    })
}

#[cfg(target_os = "macos")]
type Credentials = i32;
#[cfg(target_os = "linux")]
type Credentials = libc::ucred;

fn credentials(conn: &UnixStream) -> Option<Credentials> {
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
    Some(info)
}

#[cfg(target_os = "linux")]
pub fn uid(conn: &UnixStream) -> Option<u32> {
    Some(credentials(conn)?.uid)
}

fn pid(conn: &UnixStream) -> Option<i32> {
    let info = credentials(conn)?;
    #[cfg(target_os = "linux")]
    let info = info.pid;
    (info > 0).then_some(info)
}

#[cfg(target_os = "macos")]
fn sid(pid: i32) -> Option<i32> {
    let sid = unsafe { libc::getsid(pid) };
    (sid > 0).then_some(sid)
}

#[cfg(target_os = "macos")]
pub fn info(pid: i32) -> Option<Proc> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of_val(&info) as i32;
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::addr_of_mut!(info).cast(),
            size,
        )
    };
    if n != size {
        return short(pid);
    }
    Some(Proc {
        ppid: info.pbi_ppid as i32,
        start: Some(info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec),
        // NODEV (all ones) means no controlling terminal.
        tty: (info.e_tdev != u32::MAX && info.e_tdev != 0).then_some(info.e_tdev as u64),
        sid: sid(pid),
    })
}

/// Root-owned ancestors such as `login` refuse the full info but give the short one.
#[cfg(target_os = "macos")]
fn short(pid: i32) -> Option<Proc> {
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
    (n == size).then(|| Proc {
        ppid: info.pbsi_ppid as i32,
        start: None,
        tty: None,
        sid: sid(pid),
    })
}

#[cfg(target_os = "linux")]
pub fn info(pid: i32) -> Option<Proc> {
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    let fields = stat.rsplit(|b| *b == b')').next()?;
    // After the command: state ppid pgrp session tty_nr ... starttime (field 22).
    let fields: Vec<&str> = std::str::from_utf8(fields)
        .ok()?
        .split_whitespace()
        .collect();
    let tty: u64 = fields.get(4)?.parse().ok()?;
    Some(Proc {
        ppid: fields.get(1)?.parse().ok()?,
        start: Some(fields.get(19)?.parse().ok()?),
        tty: (tty != 0).then_some(tty),
        sid: fields.get(3)?.parse().ok().filter(|sid: &i32| *sid > 0),
    })
}

/// The program that has been in this process group longest, by pid and start time, which for
/// an agent's group is the agent and not a helper it started. Shells do not count, so a script
/// that runs an agent is not taken for it. A chat message is typed only while the program
/// found at the agent's last report is still the one found (M65).
///
/// ponytail: a helper that such a script started before the agent is taken for the agent.
pub fn program_in(group: i32) -> Option<(i32, u64)> {
    const SHELLS: [&str; 18] = [
        "sh", "bash", "rbash", "zsh", "fish", "nu", "elvish", "dash", "ksh", "ksh93", "mksh",
        "tcsh", "csh", "ash", "yash", "xonsh", "busybox", "pwsh",
    ];
    group_programs(group)
        .into_iter()
        .filter(|(_, name)| !SHELLS.contains(&name.as_str()))
        .filter_map(|(pid, _)| Some((pid, info(pid)?.start?)))
        .min_by_key(|(pid, start)| (*start, *pid))
}

/// Each process in the group and the file name of the program it runs. A script counts as its shell.
#[cfg(target_os = "macos")]
fn group_programs(group: i32) -> Vec<(i32, String)> {
    let mut pids = [0i32; 256];
    // SAFETY: the buffer and its size in bytes match. Unused entries stay 0.
    unsafe {
        libc::proc_listpgrppids(
            group,
            pids.as_mut_ptr().cast(),
            std::mem::size_of_val(&pids) as i32,
        )
    };
    let read = |pid: i32| {
        let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: both calls write at most the given size and return the length, or 0 or less.
        let mut len =
            unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        if len <= 0 {
            // An agent that updated itself no longer has a file at its path.
            len = unsafe { libc::proc_name(pid, path.as_mut_ptr().cast(), path.len() as u32) };
        }
        let path = String::from_utf8_lossy(path.get(..usize::try_from(len).ok()?)?).into_owned();
        let name = path.rsplit('/').next()?;
        (!name.is_empty()).then(|| (pid, name.to_string()))
    };
    pids.into_iter()
        .filter(|pid| *pid > 0)
        .filter_map(read)
        .collect()
}

#[cfg(target_os = "linux")]
fn group_programs(group: i32) -> Vec<(i32, String)> {
    let read = |entry: std::fs::DirEntry| {
        let pid = entry.file_name().to_str()?.parse().ok()?;
        let stat = std::fs::read_to_string(entry.path().join("stat")).ok()?;
        // After the command: state ppid pgrp.
        let pgrp = stat.rsplit(')').next()?.split_whitespace().nth(2)?;
        if pgrp.parse() != Ok(group) {
            return None;
        }
        let exe = std::fs::read_link(entry.path().join("exe")).ok()?;
        let name = exe.file_name()?.to_string_lossy().into_owned();
        // An agent that updated itself no longer has a file at its path.
        Some((pid, name.trim_end_matches(" (deleted)").to_string()))
    };
    let Ok(all) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    all.flatten().filter_map(read).collect()
}

/// True only when the peer is known, is not a descendant of any pid in `inside`, is
/// not in a session led by one, and is not on a live pane's terminal. `inside` holds
/// the server and every pane shell it ever started (each leads its own session), so a
/// closed pane and an occupant the server runs still count. `live` is the open panes.
/// Anything unreadable, or a pid whose start time moved (reused), counts as inside.
///
/// ponytail: a same-user process that reparents to init and calls setsid passes.
/// A real boundary is a separate uid for the panes.
pub fn outside(
    peer: Option<Peer>,
    live: &[i32],
    inside: &[i32],
    info: impl Fn(i32) -> Option<Proc>,
) -> bool {
    let Some(peer) = peer else { return false };
    let Some(mut cur) = info(peer.pid) else {
        return false;
    };
    if cur.start != Some(peer.start) {
        return false;
    }
    if cur.sid.is_some_and(|sid| inside.contains(&sid)) {
        return false;
    }
    for pane in live.iter().filter_map(|pid| info(*pid)) {
        if (cur.tty.is_some() && cur.tty == pane.tty) || (cur.sid.is_some() && cur.sid == pane.sid)
        {
            return false;
        }
    }
    let mut pid = peer.pid;
    loop {
        if pid <= 0 || inside.contains(&pid) {
            return false;
        }
        if pid == 1 || cur.ppid == 1 {
            return true;
        }
        let Some(parent) = info(cur.ppid) else {
            return false;
        };
        // A parent cannot start after its child; if it did, the pid was reused.
        if matches!((parent.start, cur.start), (Some(p), Some(c)) if p > c) {
            return false;
        }
        pid = cur.ppid;
        cur = parent;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn p(ppid: i32, start: u64, tty: Option<u64>, sid: i32) -> Proc {
        Proc {
            ppid,
            start: Some(start),
            tty,
            sid: Some(sid),
        }
    }

    fn check(procs: &[(i32, Proc)], peer: Peer, panes: &[i32]) -> bool {
        let map: HashMap<i32, Proc> = procs.iter().copied().collect();
        outside(Some(peer), panes, panes, |pid| map.get(&pid).copied())
    }

    // 100 is a terminal, 200 a pane shell on tty 7 in session 200.
    fn world() -> Vec<(i32, Proc)> {
        vec![
            (100, p(1, 10, Some(3), 100)),
            (200, p(50, 20, Some(7), 200)),
            (50, p(1, 5, None, 50)),
        ]
    }

    #[test]
    fn outside_terminal_passes() {
        let mut w = world();
        w.push((101, p(100, 30, Some(3), 100)));
        assert!(check(
            &w,
            Peer {
                pid: 101,
                start: 30
            },
            &[200]
        ));
    }

    #[test]
    fn unknown_peer_fails() {
        assert!(!outside(None, &[200], &[200], |_| None));
        assert!(!check(&world(), Peer { pid: 999, start: 1 }, &[200]));
    }

    #[test]
    fn pane_and_descendant_fail() {
        let mut w = world();
        w.push((201, p(200, 30, Some(7), 200)));
        assert!(!check(
            &w,
            Peer {
                pid: 200,
                start: 20
            },
            &[200]
        ));
        assert!(!check(
            &w,
            Peer {
                pid: 201,
                start: 30
            },
            &[200]
        ));
    }

    #[test]
    fn reparented_on_pane_tty_or_session_fails() {
        let mut w = world();
        // Double-forked: parent is init, but still the pane's terminal and session.
        w.push((300, p(1, 40, Some(7), 200)));
        assert!(!check(
            &w,
            Peer {
                pid: 300,
                start: 40
            },
            &[200]
        ));
        // Dropped the terminal but kept the session.
        w.push((301, p(1, 40, None, 200)));
        assert!(!check(
            &w,
            Peer {
                pid: 301,
                start: 40
            },
            &[200]
        ));
    }

    #[test]
    fn reused_pid_fails() {
        let mut w = world();
        w.push((101, p(100, 30, Some(3), 100)));
        // The process seen at accept started at 25; this pid now holds another one.
        assert!(!check(
            &w,
            Peer {
                pid: 101,
                start: 25
            },
            &[200]
        ));
        // A parent that started after its child is a reused pid.
        w.push((102, p(103, 30, None, 102)));
        w.push((103, p(1, 35, None, 103)));
        assert!(!check(
            &w,
            Peer {
                pid: 102,
                start: 30
            },
            &[200]
        ));
    }

    #[test]
    fn closed_pane_session_and_server_children_fail() {
        let map: HashMap<i32, Proc> = [
            (100, p(1, 10, Some(3), 100)),
            // Left a pane whose shell (session 200) is gone, kept its session.
            (300, p(1, 40, None, 200)),
            // The server (500, its own session) runs an occupant.
            (500, p(100, 15, None, 500)),
            (501, p(500, 45, None, 500)),
            // That occupant called setsid but is still the server's child.
            (502, p(500, 45, None, 502)),
        ]
        .into_iter()
        .collect();
        let info = |pid| map.get(&pid).copied();
        let inside = [500, 200];
        for pid in [300, 501, 502] {
            let peer = Some(Peer {
                pid,
                start: map[&pid].start.unwrap(),
            });
            assert!(!outside(peer, &[], &inside, info), "{pid}");
        }
        // The view that launched the server is its parent, not its child.
        let view = Some(Peer {
            pid: 100,
            start: 10,
        });
        assert!(outside(view, &[], &inside, info));
    }

    #[test]
    fn root_ancestor_without_start_passes() {
        let mut w = world();
        // Terminal.app -> login (root, short info only) -> zsh -> ptyra attach.
        w.push((
            400,
            Proc {
                ppid: 100,
                start: None,
                tty: None,
                sid: Some(100),
            },
        ));
        w.push((401, p(400, 50, Some(3), 401)));
        w.push((402, p(401, 60, Some(3), 401)));
        assert!(check(
            &w,
            Peer {
                pid: 402,
                start: 60
            },
            &[200]
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn socket_credentials_match_the_connecting_process() {
        let (conn, _other) = UnixStream::pair().unwrap();
        assert_eq!(uid(&conn), Some(unsafe { libc::geteuid() }));
        assert_eq!(pid(&conn), Some(std::process::id() as i32));
    }

    #[test]
    fn real_process_reads() {
        let me = info(std::process::id() as i32).expect("own info");
        assert!(me.start.is_some_and(|start| start > 0));
        assert_eq!(me.ppid, unsafe { libc::getppid() });
    }
}
