//! M36: performance budgets (PRD section 9, "Performance (M36)").
//!
//! Run with `cargo test --release --test budgets`. One test, in order, so the measures
//! do not disturb each other. The budgets are measured on the machine as it is. Then,
//! with 4 busy processes per core and a grid client that never reads, nothing may
//! stall: the print finishes and keys are answered, each under a fixed ceiling.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use ptyra::PtyPane;

/// Ghostty 1.4.0 printing the same 100 MB on the reference machine: the mean of four
/// runs on 2026-12-08 (MILESTONES.md, M36).
const GHOSTTY_SECONDS: f64 = 1.20;
/// The budgets. Throughput is a multiple of Ghostty's time.
const THROUGHPUT_X_GHOSTTY: f64 = 3.0;
const KEY_P99_MS: f64 = 5.0;
const ECHO_P99_MS: f64 = 8.0;
// Best of three 200-key rounds on 2026-12-19, including grid decode.
const RECORDED_ECHO_P99_MS: f64 = 7.26;
const IDLE_PERCENT: f64 = 1.0;
/// The recorded numbers in MILESTONES.md, the worst of three runs. More than 20%
/// worse fails. Idle was recorded at 0.1% resolution, so one tick more is not
/// counted as worse.
const RECORDED_SECONDS: f64 = 2.08;
const RECORDED_KEY_P99_MS: f64 = 3.57;
const RECORDED_IDLE_PERCENT: f64 = 0.2;
const IDLE_TICK: f64 = 0.1;
/// Ceilings under 4x load. The machine's own load varies a lot; past these,
/// something stalled.
const LOADED_SECONDS: f64 = 600.0;
const LOADED_KEY_P99_MS: f64 = 250.0;

#[test]
fn the_budgets_hold_and_nothing_stalls_under_load() {
    if cfg!(debug_assertions) {
        eprintln!("budgets: skipped in a debug build; run `cargo test --release --test budgets`");
        return;
    }
    let text = scratch("text").join("100mb.txt");
    write_text(&text, 100_000_000);
    settle();
    check_command_growth();
    let server = Server::start("budgets");

    // The best of three: the machine's own background work varies from run to run.
    let seconds = (0..3)
        .map(|_| server.throughput(&text))
        .fold(f64::INFINITY, f64::min);
    let (p50, p99) = (0..3)
        .map(|_| server.key_latency())
        .fold((f64::INFINITY, f64::INFINITY), |best, (p50, p99)| {
            (best.0.min(p50), best.1.min(p99))
        });
    let idle = server.idle_percent();
    let echo_p99 = (0..3)
        .map(|_| echo_latency(200, false))
        .fold(f64::INFINITY, f64::min);
    eprintln!(
        "budgets: 100 MB {seconds:.2} s ({:.1}x Ghostty), key p50 {p50:.2} ms p99 {p99:.2} ms, idle {idle:.2}% of a core",
        seconds / GHOSTTY_SECONDS
    );

    let (loaded_seconds, loaded_p99) = {
        let _load = Load::start(4);
        let _stalled = server.grid_client();
        (server.throughput(&text), server.key_latency().1)
    };
    eprintln!("budgets under 4x load: 100 MB {loaded_seconds:.2} s, key p99 {loaded_p99:.2} ms");

    let mut failed = Vec::new();
    let mut check = |name: &str, value: f64, budget: f64, recorded: f64, slack: f64| {
        if value > budget {
            failed.push(format!("{name} {value:.2} over its budget {budget:.2}"));
        }
        if value > (recorded * 1.2).max(recorded + slack) {
            failed.push(format!(
                "{name} {value:.2} more than 20% over its recorded {recorded:.2}"
            ));
        }
    };
    check(
        "throughput s",
        seconds,
        GHOSTTY_SECONDS * THROUGHPUT_X_GHOSTTY,
        RECORDED_SECONDS,
        0.0,
    );
    check("key p99 ms", p99, KEY_P99_MS, RECORDED_KEY_P99_MS, 0.0);
    check(
        "idle %",
        idle,
        IDLE_PERCENT,
        RECORDED_IDLE_PERCENT,
        IDLE_TICK,
    );
    check(
        "echo p99 ms",
        echo_p99,
        ECHO_P99_MS.next_down(),
        RECORDED_ECHO_P99_MS,
        0.0,
    );
    if loaded_seconds > LOADED_SECONDS {
        failed.push(format!("under load, 100 MB took {loaded_seconds:.2} s"));
    }
    if loaded_p99 > LOADED_KEY_P99_MS {
        failed.push(format!("under load, key p99 was {loaded_p99:.2} ms"));
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// Pair commands on two minimal shells so a change in machine load over the
/// warmup cannot look like growth. The median tolerates isolated disk stalls.
fn check_command_growth() {
    let history = Server::start("history");
    let mut long = history.connect();
    for i in 0..350 {
        long.command_ms(i);
    }
    let fresh = Server::start("fresh");
    let mut short = fresh.connect();
    let mut ratios = Vec::new();
    for i in 0..50 {
        let early = short.command_ms(i);
        let late = long.command_ms(i + 350);
        ratios.push(late / early);
    }
    ratios.sort_by(f64::total_cmp);
    let growth = ratios[ratios.len() / 2];
    eprintln!("command time with 350 more blocks: median {growth:.2}x");
    assert!(growth <= 1.5, "command cost grew {growth:.2}x");
}

/// Waits for the machine's own load to fall under 4 per core, for up to 10 minutes.
/// A budget measured on a machine busier than that says nothing about this server, so
/// the test fails rather than pass or fail on noise.
fn settle() {
    let cores = std::thread::available_parallelism().map_or(8, |n| n.get()) as f64;
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        let mut load = [0f64; 3];
        unsafe { libc::getloadavg(load.as_mut_ptr(), 3) };
        if load[0] < 4.0 * cores {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the machine is too busy to measure: load average {:.0} on {cores} cores",
            load[0]
        );
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Lines of words, colors, and wide characters, the same every run.
fn write_text(path: &Path, size: usize) {
    if fs::metadata(path).is_ok_and(|meta| meta.len() as usize >= size) {
        return;
    }
    let words = [
        "alpha",
        "beta",
        "\x1b[31mred\x1b[0m",
        "gamma",
        "delta",
        "漢字",
        "epsilon",
        "\x1b[1mbold\x1b[0m",
        "zeta",
    ];
    let mut out = String::with_capacity(size + 256);
    let mut seed = 1u64;
    while out.len() < size {
        for word in 0..12 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            if word > 0 {
                out.push(' ');
            }
            out.push_str(words[(seed >> 33) as usize % words.len()]);
        }
        out.push('\n');
    }
    fs::write(path, out).expect("text");
}

/// Busy processes, per core, until dropped.
struct Load(Vec<Child>);

impl Load {
    fn start(per_core: usize) -> Self {
        let cores = std::thread::available_parallelism().map_or(8, |n| n.get());
        let children = (0..cores * per_core)
            .map(|_| {
                Command::new("yes")
                    .stdout(Stdio::null())
                    .spawn()
                    .expect("yes")
            })
            .collect();
        Self(children)
    }
}

impl Drop for Load {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

struct Server {
    child: Child,
    socket: String,
}

impl Server {
    fn start(name: &str) -> Self {
        let state = scratch(name).join("state");
        let _ = fs::remove_dir_all(&state);
        let socket = format!(
            "{}/ptyra-m36-{name}-{}.sock",
            temp::dir().display(),
            std::process::id()
        );
        let _ = fs::remove_file(&socket);
        let mut child = Command::new(env!("CARGO_BIN_EXE_ptyra"))
            .arg("serve")
            .env("SHELL", "/bin/zsh")
            .env("PTYRA_SKIP_USER_RC", "1")
            .env("PTYRA_GRID_DIR", temp::dir())
            .env("PTYRA_SOCKET", &socket)
            .env("PTYRA_STATE", &state)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("serve");
        let mut first = String::new();
        BufReader::new(child.stderr.take().expect("stderr"))
            .read_line(&mut first)
            .expect("first line");
        wait_until(|| Path::new(&socket).exists(), "control socket");
        Self { child, socket }
    }

    fn connect(&self) -> Rpc {
        let stream = UnixStream::connect(&self.socket).expect("connect");
        stream
            .set_read_timeout(Some(Duration::from_secs(600)))
            .expect("timeout");
        Rpc {
            reader: BufReader::new(stream.try_clone().expect("clone")),
            writer: stream,
            id: 0,
        }
    }

    /// Send hello. Leaving the returned socket unread simulates a stalled client.
    fn grid_client(&self) -> UnixStream {
        let pid = fs::read_to_string(format!("{}.pid", self.socket)).expect("pid");
        let mut stream = UnixStream::connect(format!(
            "{}/ptyra-{}.grid.sock",
            temp::dir().display(),
            pid.trim()
        ))
        .expect("grid");
        writeln!(stream, r#"{{"proto":1,"caps":[]}}"#).expect("hello");
        stream
    }

    /// Seconds from `block.run` of the print to its finish.
    fn throughput(&self, text: &Path) -> f64 {
        let mut rpc = self.connect();
        let params = format!(
            r#"{{"command":"cat {}","wait":true,"timeout":600000}}"#,
            text.display()
        );
        let (reply, started) = rpc.run(&params);
        // A wait returns after at most 60 s. A slower print is followed to its finish.
        let mut block: serde_json::Value = serde_json::from_str(&reply).expect("json");
        block = block["result"]["block"].take();
        while block["state"] == "running" {
            let wait = rpc.call(
                "pane.wait_for",
                &format!(
                    r#"{{"pane":{},"until":"block","block_id":{},"timeout":60000}}"#,
                    block["pane"], block["id"]
                ),
            );
            assert!(
                wait.contains("result") || wait.contains("\"Timeout\""),
                "pane.wait_for: {wait}"
            );
            let got = rpc.call("block.list", &format!(r#"{{"pane":{}}}"#, block["pane"]));
            let got: serde_json::Value = serde_json::from_str(&got).expect("json");
            block = got["result"]
                .as_array()
                .and_then(|rows| rows.iter().find(|row| row["id"] == block["id"]).cloned())
                .expect("the block");
        }
        let seconds = started.elapsed().as_secs_f64();
        assert_eq!(block["exit_code"], 0, "the print finished: {block}");
        rpc.call("input.release", "{}");
        seconds
    }

    /// `view.input` of one key at a time, p50 and p99 in milliseconds.
    fn key_latency(&self) -> (f64, f64) {
        let mut rpc = self.connect();
        let attached = rpc.call("view.attach", &attach::params(&self.socket, "{}"));
        let keys =
            [r#"{"keys":"x"}"#, r#"{"keys":"\u007f"}"#].map(|input| view::params(&attached, input));
        let mut times = Vec::new();
        for index in 0..1000 {
            let started = Instant::now();
            let reply = rpc.call("view.input", &keys[index % 2]);
            times.push(started.elapsed().as_secs_f64() * 1000.0);
            assert!(reply.contains("result"), "view.input: {reply}");
            std::thread::sleep(Duration::from_millis(5));
        }
        times.sort_by(f64::total_cmp);
        (times[times.len() / 2], times[times.len() * 99 / 100])
    }

    /// 10 panes at their prompts and one `ptyra attach` view, over 60 s: `ps` counts
    /// in 0.01 s, too coarse for a shorter sample.
    fn idle_percent(&self) -> f64 {
        for _ in 0..9 {
            let reply = self.connect().call("pane.create", "{}");
            assert!(reply.contains("result"), "pane.create: {reply}");
        }
        let view = PtyPane::spawn(
            24,
            80,
            &format!(
                "PTYRA_SOCKET={} exec {} attach",
                self.socket,
                env!("CARGO_BIN_EXE_ptyra")
            ),
        );
        std::thread::sleep(Duration::from_secs(5));
        let pid = self.child.id();
        let before = cpu_seconds(pid);
        let started = Instant::now();
        std::thread::sleep(Duration::from_secs(60));
        let used = cpu_seconds(pid) - before;
        drop(view);
        used / started.elapsed().as_secs_f64() * 100.0
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        let _ = self.child.wait();
        let _ = fs::remove_file(&self.socket);
    }
}

struct Rpc {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
    id: u64,
}

impl Rpc {
    fn command_ms(&mut self, i: usize) -> f64 {
        let (reply, started) = self.run(&format!(r#"{{"command":": {i}","wait":true}}"#));
        let released = self.call("input.release", "{}");
        let ms = started.elapsed().as_secs_f64() * 1000.;
        assert!(reply.contains(r#""exit_code":0"#), "{reply}");
        assert!(released.contains("result"), "{released}");
        ms
    }

    // Time the accepted command, excluding retries while waiting for the prompt.
    fn run(&mut self, params: &str) -> (String, Instant) {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let started = Instant::now();
            let reply = self.call("block.run", params);
            if !reply.contains("\"Busy\"") || Instant::now() > deadline {
                return (reply, started);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn call(&mut self, method: &str, params: &str) -> String {
        self.id += 1;
        writeln!(
            self.writer,
            r#"{{"jsonrpc":"2.0","id":{},"method":"{method}","params":{params}}}"#,
            self.id
        )
        .expect("write");
        let mut line = String::new();
        self.reader.read_line(&mut line).expect("read");
        line
    }
}

/// User and system CPU time of a process, from `ps`.
fn cpu_seconds(pid: u32) -> f64 {
    let out = Command::new("ps")
        .args(["-o", "time=", "-p", &pid.to_string()])
        .output()
        .expect("ps");
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim().split(':').fold(0.0, |total, part| {
        total * 60.0 + part.parse::<f64>().unwrap_or(0.0)
    })
}

fn scratch(name: &str) -> PathBuf {
    let dir = temp::dir().join(format!("ptyra-m36-{name}"));
    fs::create_dir_all(&dir).expect("scratch");
    dir
}

fn wait_until(mut ready: impl FnMut() -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if ready() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("timed out waiting for {what}");
}

#[path = "support/view.rs"]
mod view;

#[path = "support/attach.rs"]
mod attach;

#[path = "support/temp.rs"]
mod temp;

#[test]
fn sparse_echo_across_panes() {
    echo_latency(4, true);
}

/// Alternate a printable key and erase at a cadence below the 60 Hz frame cap.
/// Time through decoding the first frame containing the new character.
fn echo_latency(samples: usize, check: bool) -> f64 {
    use ptyra::frame::{decode_all, ServerFrame};
    use std::io::Read;
    let server = Server::start(if check { "sparse" } else { "echo" });
    let mut rpc = server.connect();
    let attached = rpc.call("view.attach", &attach::params(&server.socket, "{}"));
    std::thread::sleep(Duration::from_millis(250));
    let mut input = |keys: &str| {
        let params = view::params(&attached, &serde_json::json!({"keys":keys}).to_string());
        assert!(rpc.call("view.input", &params).contains("result"));
    };
    input("sleep 120\r");
    std::thread::sleep(Duration::from_millis(150));
    let mut grid = BufReader::new(server.grid_client());
    grid.get_ref()
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    grid.read_line(&mut String::new()).unwrap();
    writeln!(grid.get_mut(), r#"{{"resize":{{"rows":60,"cols":200}}}}"#).unwrap();
    let mut last = None;
    let mut times = vec![];
    let mut sizes = vec![];
    for i in 0..=samples * 2 {
        if check && i == 1 {
            server.connect().call("pane.create", "{}");
            std::thread::sleep(Duration::from_millis(250));
        }
        let echo = i % 2 == 1;
        let start = Instant::now();
        if i > 0 {
            input(if echo { "Z" } else { "\x7f" });
        }
        loop {
            let mut h = [0; 4];
            grid.read_exact(&mut h).unwrap();
            let mut raw = h.to_vec();
            raw.resize(4 + u32::from_le_bytes(h) as usize, 0);
            grid.read_exact(&mut raw[4..]).unwrap();
            let frame = decode_all(&raw).unwrap().pop().unwrap();
            let (seq, found) = match frame {
                ServerFrame::Snapshot(s) => {
                    // Resize snapshots can still be queued when the first key is sent.
                    let has_echo = s.rows.iter().flatten().any(|c| c.text == "Z");
                    assert!(!(check && echo && has_echo), "expected an echo diff");
                    (
                        s.seq,
                        s.rows.len() == 60 && s.rows[0].len() == 200 && has_echo == echo,
                    )
                }
                ServerFrame::GridDiff(d) => {
                    assert_eq!(Some(d.base_seq), last);
                    if check {
                        assert!(d.rows.len() <= 2, "{} rows", d.rows.len());
                    }
                    (
                        d.seq,
                        !d.rows.is_empty()
                            && d.rows.iter().flat_map(|r| &r.cells).any(|c| c.text == "Z") == echo,
                    )
                }
                _ => continue,
            };
            last = Some(seq);
            let elapsed = start.elapsed().as_secs_f64() * 1000.;
            writeln!(grid.get_mut(), r#"{{"ack":{seq}}}"#).unwrap();
            if found {
                if echo {
                    times.push(elapsed);
                    sizes.push(raw.len());
                }
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    times.sort_by(f64::total_cmp);
    sizes.sort();
    let p99 = times[samples * 99 / 100];
    eprintln!(
        "echo {} bytes p50 {:.2} ms p99 {p99:.2} ms",
        sizes[samples / 2],
        times[samples / 2]
    );
    p99
}
