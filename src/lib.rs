// SPDX-License-Identifier: GPL-3.0-or-later
//! SigmaOS-lsirq engine — a faithful port of util-linux 2.41.3
//! `sys-utils/lsirq.c` + `sys-utils/irq-common.c`.
//!
//! Parses `/proc/interrupts` (or `/proc/softirqs` with `-S`) with the
//! same fixed-stride CPU-column logic, sorts with the same
//! `strcoll`/`strverscmp` comparators, filters by `--threshold`, and
//! renders through the *same* libsmartcols the C tool links — loaded
//! via `dlopen`/`dlsym` so table geometry, JSON and pairs output stay
//! byte-identical.
//!
//! `unsafe` is used for the dlopen/dlsym FFI and the libc calls —
//! no safe-std equivalent exists.

#![warn(missing_docs)]

use std::ffi::{CStr, CString};
use std::sync::OnceLock;

// ------------------------------------------------------------------
// diagnostics
// ------------------------------------------------------------------

static PROG: OnceLock<String> = OnceLock::new();

/// Set the program name used in diagnostics (basename of argv[0],
/// matching `program_invocation_short_name`).
pub fn set_prog(name: &str) {
    let _ = PROG.set(name.to_string());
}

fn prog() -> &'static str {
    PROG.get().map(String::as_str).unwrap_or("lsirq")
}

/// Write bytes to stderr without panicking on write errors.
pub fn stderr_write_bytes(s: &[u8]) {
    use std::io::Write;
    let mut e = std::io::stderr().lock();
    let _ = e.write_all(s);
    let _ = e.flush();
}

/// Write bytes to the real glibc `stdout` FILE (buffered, like the
/// C `printf`/`fwrite` calls).  Write errors surface later via
/// `ferror`/`fflush` in `close_stdout_or_exit`.
pub fn stdout_write_bytes(b: &[u8]) {
    if b.is_empty() {
        return;
    }
    // SAFETY: stdout is a valid FILE*; fwrite on a plain buffer.
    unsafe {
        libc::fwrite(b.as_ptr() as *const libc::c_void, 1, b.len(), stdout);
    }
}

/// Write a string to stdout without panicking.
pub fn stdout_write(s: &str) {
    stdout_write_bytes(s.as_bytes());
}

/// Write a line to stderr without panicking.
pub fn stderr_write(s: &str) {
    stderr_write_bytes(s.as_bytes());
}

/// `warnx`: `<prog>: <msg>` (no errno suffix).
pub fn warnx(msg: &str) {
    stderr_write(&format!("{}: {}\n", prog(), msg));
}

/// `warn`: `<prog>: <msg>: <strerror(errno)>`.
pub fn warn_errno(msg: &str, errno: i32) {
    stderr_write(&format!("{}: {}: {}\n", prog(), msg, errno_str(errno)));
}

/// `err`: `<prog>: <msg>: <strerror(errno)>` then exit `code`.
pub fn err_errno(code: i32, msg: &str, errno: i32) -> ! {
    warn_errno(msg, errno);
    std::process::exit(code);
}

/// `errx`: `<prog>: <msg>` then exit `code` (no errno suffix).
pub fn errx(code: i32, msg: &str) -> ! {
    stderr_write(&format!("{}: {}\n", prog(), msg));
    std::process::exit(code);
}

/// `strerror(3)` text.
pub fn errno_str(e: i32) -> String {
    // SAFETY: strerror returns a pointer to a static/thread-local
    // buffer; contents are copied out immediately.
    unsafe {
        let p = libc::strerror(e);
        if p.is_null() {
            String::new()
        } else {
            CStr::from_ptr(p).to_string_lossy().into_owned()
        }
    }
}

fn errno_now() -> i32 {
    // SAFETY: thread-local errno.
    unsafe { *libc::__errno_location() }
}

extern "C" {
    /// The real glibc `stdout` global (libc crate lacks it here).
    static stdout: *mut libc::FILE;
}

/// Flush stdout; `Err(errno)` on pending write error (`close_stdout`).
///
/// Mirrors `close_stream`/`fclose` semantics: an already-errored
/// stream is *not* flushed again — the error is reported with the
/// errno left behind by the original failure.
pub fn flush_stdout() -> Result<(), i32> {
    // SAFETY: stdout is a valid FILE* for the process lifetime.
    unsafe {
        if libc::ferror(stdout) != 0 {
            return Err(errno_now());
        }
        libc::fflush(stdout);
        if libc::ferror(stdout) != 0 {
            return Err(errno_now());
        }
    }
    Ok(())
}

/// `close_stdout_atexit` behaviour: on write error print
/// `<prog>: write error[: <strerror>]` and exit 1 — bare when errno
/// is 0, exactly like gnulib `error(1, errno, "write error")`.
pub fn close_stdout_or_exit(code: i32) -> ! {
    if let Err(e) = flush_stdout() {
        if e == 0 {
            errx(1, "write error");
        } else {
            err_errno(1, "write error", e);
        }
    }
    std::process::exit(code);
}

/// Apply the locale from the environment (`setlocale(LC_ALL, "")`).
pub fn init() {
    // SAFETY: setlocale is a plain libc call.
    unsafe {
        libc::setlocale(libc::LC_ALL, c"".as_ptr());
    }
}

// ------------------------------------------------------------------
// C library helpers
// ------------------------------------------------------------------

extern "C" {
    fn strverscmp(a: *const libc::c_char, b: *const libc::c_char) -> libc::c_int;
}

fn cstr_of(bytes: &[u8]) -> CString {
    // File content should never contain NUL; fall back to truncation
    // at the first NUL like a C string would behave anyway.
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    CString::new(&bytes[..end]).unwrap_or_default()
}

/// `strcoll(a, b)` on byte strings.
fn strcoll_bytes(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    let ca = cstr_of(a);
    let cb = cstr_of(b);
    // SAFETY: valid NUL-terminated strings.
    let r = unsafe { libc::strcoll(ca.as_ptr(), cb.as_ptr()) };
    r.cmp(&0)
}

/// `strverscmp(a, b)` on byte strings.
fn strverscmp_bytes(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    let ca = cstr_of(a);
    let cb = cstr_of(b);
    // SAFETY: valid NUL-terminated strings.
    let r = unsafe { strverscmp(ca.as_ptr(), cb.as_ptr()) };
    r.cmp(&0)
}

/// C `isspace` (C locale: space, \t, \n, \v, \f, \r).
pub fn is_space_c(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

fn ltrim_ws(b: &mut Vec<u8>) {
    let n = b.iter().position(|&c| !is_space_c(c)).unwrap_or(b.len());
    b.drain(..n);
}

fn rtrim_ws(b: &mut Vec<u8>) {
    while b.last().is_some_and(|&c| is_space_c(c)) {
        b.pop();
    }
}

/// `remove_repeated_spaces`: collapse each isspace run to one ' '.
fn remove_repeated_spaces(b: &mut Vec<u8>) {
    let mut out = Vec::with_capacity(b.len());
    let mut prev_space = false;
    for &c in b.iter() {
        if is_space_c(c) {
            if !prev_space {
                out.push(b' ');
                prev_space = true;
            }
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    *b = out;
}

// ------------------------------------------------------------------
// ul_parse_size port (for --threshold) — errno-reporting variant
// ------------------------------------------------------------------

const EINVAL: i32 = libc::EINVAL;
const ERANGE: i32 = libc::ERANGE;

fn digit_val(c: u8) -> Option<u32> {
    match c {
        b'0'..=b'9' => Some((c - b'0') as u32),
        b'a'..=b'f' => Some((c - b'a' + 10) as u32),
        b'A'..=b'F' => Some((c - b'A' + 10) as u32),
        _ => None,
    }
}

fn strtoumax_base0(s: &[u8], start: usize) -> Result<(u64, usize), i32> {
    let mut i = start;
    while i < s.len() && is_space_c(s[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let (base, mut j): (u32, usize) = if i + 1 < s.len() && s[i] == b'0' {
        if matches!(s[i + 1], b'x' | b'X') {
            let mut k = i + 2;
            let mut any = false;
            while k < s.len() && digit_val(s[k]).is_some() {
                any = true;
                k += 1;
            }
            if any {
                (16, i + 2)
            } else {
                (8, i)
            }
        } else {
            (8, i)
        }
    } else {
        (10, i)
    };
    let mut val: u64 = 0;
    let mut any = false;
    let mut overflow = false;
    while j < s.len() {
        let d = match digit_val(s[j]) {
            Some(d) if d < base => d,
            _ => break,
        };
        any = true;
        match val
            .checked_mul(base as u64)
            .and_then(|v| v.checked_add(d as u64))
        {
            Some(v) => val = v,
            None => overflow = true,
        }
        j += 1;
    }
    if !any {
        return Ok((0, start));
    }
    if overflow {
        return Err(ERANGE);
    }
    if neg {
        val = val.wrapping_neg();
    }
    Ok((val, j))
}

fn do_scale_by_power(x: &mut u64, base: u64, power: u32) -> Result<(), i32> {
    for _ in 0..power {
        if u64::MAX / base < *x {
            return Err(ERANGE);
        }
        *x *= base;
    }
    Ok(())
}

/// `ul_parse_size` — returns Ok(value) or Err(errno).
pub fn parse_size(s: &str) -> Result<u64, i32> {
    let b = s.as_bytes();
    let mut i = 0usize;
    while i < b.len() && is_space_c(b[i]) {
        i += 1;
    }
    let t = &s[i..];
    if t.starts_with('-') {
        return Err(EINVAL);
    }
    let s_bytes = s.as_bytes();
    let (mut x, mut p) = strtoumax_base0(s_bytes, 0)?;
    if p == 0 {
        return Err(EINVAL);
    }
    if p >= s_bytes.len() {
        return Ok(x);
    }

    let suf = b"KMGTPEZY";
    let suf2 = b"kmgtpezy";
    let mut frac: u64 = 0;
    let mut frac_zeros = 0usize;
    let mut base: u64 = 1024;
    let mut rc: i32 = 0;

    loop {
        let p1 = s_bytes.get(p + 1).copied();
        let p2 = s_bytes.get(p + 2).copied();
        let p3 = s_bytes.get(p + 3).copied();
        if p1 == Some(b'i') && matches!(p2, Some(b'B') | Some(b'b')) && p3.is_none() {
            base = 1024;
        } else if matches!(p1, Some(b'B') | Some(b'b')) && p2.is_none() {
            base = 1000;
        } else if p1.is_some() {
            if frac == 0 && s_bytes[p] == b'.' {
                let mut f = p + 1;
                while f < s_bytes.len() && s_bytes[f] == b'0' {
                    frac_zeros += 1;
                    f += 1;
                }
                if f < s_bytes.len() && s_bytes[f].is_ascii_digit() {
                    let (fv, fe) = strtoumax_base0(s_bytes, f)?;
                    frac = fv;
                    f = fe;
                    p = f;
                } else {
                    p = f;
                }
                if frac != 0 && (p >= s_bytes.len()) {
                    return Err(EINVAL);
                }
                continue;
            }
            return Err(EINVAL);
        }
        let c = s_bytes[p];
        let pwr = suf
            .iter()
            .position(|&k| k == c)
            .or_else(|| suf2.iter().position(|&k| k == c));
        match pwr {
            Some(pos) => {
                let pwr = pos as u32 + 1;
                if let Err(e) = do_scale_by_power(&mut x, base, pwr) {
                    rc = e;
                }
                if frac != 0 && pwr != 0 {
                    let mut frac_base: u64 = 1;
                    let _ = do_scale_by_power(&mut frac_base, base, pwr);
                    let mut frac_div: u64 = 10;
                    let mut frac_poz: u64 = 1;
                    while frac_div < frac {
                        if frac_div <= u64::MAX / 10 {
                            frac_div *= 10;
                        } else {
                            frac /= 10;
                        }
                    }
                    for _ in 0..frac_zeros {
                        if frac_div <= u64::MAX / 10 {
                            frac_div *= 10;
                        } else {
                            frac /= 10;
                        }
                    }
                    loop {
                        let seg = frac % 10;
                        let seg_div = frac_div / frac_poz;
                        frac /= 10;
                        frac_poz = frac_poz.wrapping_mul(10);
                        if seg != 0 && seg_div / seg != 0 {
                            x = x.wrapping_add(frac_base / (seg_div / seg));
                        }
                        if frac == 0 {
                            break;
                        }
                    }
                }
                if rc != 0 {
                    return Err(rc);
                }
                return Ok(x);
            }
            None => return Err(EINVAL),
        }
    }
}

/// `strtosize_or_err(optarg, "error: --threshold")`.
pub fn strtosize_or_err(s: &str) -> u64 {
    match parse_size(s) {
        Ok(v) => v,
        Err(e) => {
            let msg = format!("error: --threshold: '{}'", s);
            if e != 0 {
                err_errno(1, &msg, e);
            } else {
                errx(1, &msg);
            }
        }
    }
}

// ------------------------------------------------------------------
// CPU set handling (-C/--cpu-list)
// ------------------------------------------------------------------

/// `get_max_number_of_cpus()` — sched_getaffinity bit count.
pub fn get_max_number_of_cpus() -> i64 {
    let mut cpus: usize = 2048;
    loop {
        // CPU_ALLOC_SIZE(ncpus): ceil to 1024-bit blocks of 16 bytes.
        let setsize = cpus.div_ceil(1024) * 16;
        let mut set = vec![0u8; setsize];
        // sched_getaffinity(0, setsize, set)
        // SAFETY: set is a valid writable buffer of setsize bytes.
        let n = unsafe {
            libc::syscall(
                libc::SYS_sched_getaffinity,
                0usize,
                setsize,
                set.as_mut_ptr(),
            )
        };
        if n < 0 {
            let e = errno_now();
            if e == libc::EINVAL && cpus < 1024 * 1024 {
                cpus *= 2;
                continue;
            }
            return -1;
        }
        return n * 8;
    }
}

/// CPU bit set (cpu_set_t equivalent) — bit `i` = CPU `i`.
#[derive(Clone)]
pub struct CpuSet {
    bits: Vec<u64>,
    nbits: usize,
}

impl CpuSet {
    /// Create a set with `nbits` addressable CPUs.
    pub fn for_nbits(nbits: usize) -> Self {
        Self {
            bits: vec![0; nbits.div_ceil(64)],
            nbits,
        }
    }
    fn zero(&mut self) {
        self.bits.fill(0);
    }
    fn set(&mut self, cpu: usize) {
        self.bits[cpu / 64] |= 1u64 << (cpu % 64);
    }
    fn isset(&self, cpu: usize) -> bool {
        cpu < self.nbits && (self.bits[cpu / 64] >> (cpu % 64)) & 1 == 1
    }
}

/// `nexttoken(q, sep)`: pointer just past the next `sep`, or None.
fn nexttoken(s: &[u8], from: usize, sep: u8) -> Option<usize> {
    s[from..]
        .iter()
        .position(|&c| c == sep)
        .map(|p| from + p + 1)
}

/// `nextnumber(str, &end, &result)`: strtoul base-10 at `from`.
/// Returns (value_as_u32, end_index) or Err on failure.
fn nextnumber(s: &[u8], from: usize) -> Result<(u32, usize), i32> {
    if from >= s.len() || !s[from].is_ascii_digit() {
        return Err(EINVAL);
    }
    let mut i = from;
    let mut val: u64 = 0;
    let mut overflow = false;
    while i < s.len() && s[i].is_ascii_digit() {
        let d = (s[i] - b'0') as u64;
        match val.checked_mul(10).and_then(|v| v.checked_add(d)) {
            Some(v) => val = v,
            None => overflow = true,
        }
        i += 1;
    }
    if overflow {
        return Err(ERANGE);
    }
    // (unsigned int) strtoul — truncate to 32 bits like C.
    Ok(((val & 0xFFFF_FFFF) as u32, i))
}

/// `cpulist_parse(str, set, setsize, fail=0)`.
///
/// Faithful port of lib/cpuset.c's pointer-based parser: `end` is the
/// strtoul endptr of the *last* `nextnumber` call and is only checked
/// once after the whole list — trailing junk inside an item is only
/// an error when it survives to the final item.
///
/// Returns Ok(()) on success, Err(()) on parse error.
#[allow(clippy::result_unit_err)] // mirrors C's -1/0 contract
pub fn cpulist_parse(s: &[u8], set: &mut CpuSet) -> Result<(), ()> {
    let max = set.nbits;
    set.zero();

    const NULL: usize = usize::MAX;
    let mut q = 0usize; // nexttoken result; NULL sentinel
    let mut end: usize = 0; // last nextnumber endptr (index)
    let mut end_valid = false;

    loop {
        let p = q;
        q = nexttoken(s, q, b',').unwrap_or(NULL);
        if p == NULL {
            break;
        }

        // nextnumber(p, &end, &a)
        let (mut a, e1) = nextnumber(s, p).map_err(|_| ())?;
        end = e1;
        end_valid = true;
        let mut b = a;
        let mut stride: u32 = 1;
        let pp = e1; // p = end after first number

        // c1 = nexttoken(p, '-'), c2 = nexttoken(p, ',')
        let c1 = nexttoken(s, pp, b'-');
        let c2 = nexttoken(s, pp, b',');
        let before = |x: Option<usize>, y: Option<usize>| match (x, y) {
            (Some(u), Some(v)) => u < v,
            (Some(_), None) => true,
            _ => false,
        };

        if before(c1, c2) {
            // range: nextnumber(c1, &end, &b)
            let (bv, e2) = nextnumber(s, c1.unwrap()).map_err(|_| ())?;
            end = e2;
            end_valid = true;
            b = bv;
            // stride: c1 = (*end && nexttoken(end, ':'))
            let c1s = if e2 < s.len() {
                nexttoken(s, e2, b':')
            } else {
                None
            };
            if before(c1s, c2) {
                let (sv, e3) = nextnumber(s, c1s.unwrap()).map_err(|_| ())?;
                if sv == 0 {
                    return Err(());
                }
                stride = sv;
                end = e3;
                end_valid = true;
            }
        }

        if a > b {
            return Err(());
        }
        loop {
            if a as usize >= max {
                break; // fail == 0: out-of-range tail ignored
            }
            set.set(a as usize);
            a = a.wrapping_add(stride);
            if a > b {
                break;
            }
        }
        if q == NULL {
            break;
        }
    }

    // `if (end && *end) return 1` — only the LAST nextnumber's
    // endptr matters; *end != '\0' means index < len.
    if end_valid && end < s.len() {
        return Err(());
    }
    Ok(())
}

// ------------------------------------------------------------------
// /proc parsing (get_irqinfo)
// ------------------------------------------------------------------

/// One parsed interrupt row.
#[derive(Clone)]
pub struct IrqInfo {
    /// IRQ column text (before ':').
    pub irq: Vec<u8>,
    /// Descriptive name (after CPU columns).
    pub name: Vec<u8>,
    /// Summed count across selected CPUs.
    pub total: u64,
    /// Delta vs previous snapshot (always 0 for single-shot lsirq).
    pub delta: u64,
}

/// Parsed interrupt statistics.
pub struct IrqStat {
    /// Parsed rows.
    pub irq_info: Vec<IrqInfo>,
    /// Per-CPU-column totals (indexed by column position).
    pub cpus: Vec<(u64, u64)>,
    /// Number of CPU columns seen in the header.
    pub nr_active_cpu: usize,
    /// Grand total across selected CPUs.
    pub total_irq: u64,
    /// Grand delta (unused by lsirq).
    pub delta_irq: u64,
}

const SOFTIRQ_DESCS: &[(&str, &str)] = &[
    ("HI", "high priority tasklet softirq"),
    ("TIMER", "timer softirq"),
    ("NET_TX", "network transmit softirq"),
    ("NET_RX", "network receive softirq"),
    ("BLOCK", "block device softirq"),
    ("IRQ_POLL", "IO poll softirq"),
    ("TASKLET", "normal priority tasklet softirq"),
    ("SCHED", "schedule softirq"),
    ("HRTIMER", "high resolution timer softirq"),
    ("RCU", "RCU softirq"),
];

/// `sscanf(tmp, " %10lu", &count)` — the ' ' directive skips all
/// leading whitespace, `%10lu` reads at most 10 digits.  Returns the
/// value or None when no digit was consumed.
fn scan_count(s: &[u8]) -> Option<u64> {
    let mut i = 0;
    while i < s.len() && is_space_c(s[i]) {
        i += 1;
    }
    let mut val: u64 = 0;
    let mut nd = 0;
    while i < s.len() && nd < 10 && s[i].is_ascii_digit() {
        val = val * 10 + (s[i] - b'0') as u64;
        i += 1;
        nd += 1;
    }
    (nd > 0).then_some(val)
}

/// `get_irqinfo(softirq, setsize, cpuset)`.
///
/// `cpuset` is `Some` when -C was given; `cpu_in_list(index)` then
/// gates which per-column counts are summed.
pub fn get_irqinfo(softirq: bool, cpuset: Option<&CpuSet>) -> Option<IrqStat> {
    let path = if softirq {
        "/proc/softirqs"
    } else {
        "/proc/interrupts"
    };
    // C opens with fopen; the warn always names _PATH_PROC_INTERRUPTS.
    let data = match std::fs::read(path) {
        Ok(d) => d,
        Err(e) => {
            warn_errno(
                "cannot open /proc/interrupts",
                e.raw_os_error().unwrap_or(0),
            );
            return None;
        }
    };

    // Split into lines keeping the trailing '\n' like getline.
    let mut lines: Vec<&[u8]> = Vec::new();
    let mut start = 0usize;
    for (i, &b) in data.iter().enumerate() {
        if b == b'\n' {
            lines.push(&data[start..=i]);
            start = i + 1;
        }
    }
    if start < data.len() {
        lines.push(&data[start..]);
    }
    if lines.is_empty() {
        warn_errno("cannot read /proc/interrupts", 0);
        return None;
    }

    // Header: count "CPU" substrings (strstr loop).
    let header = lines[0];
    let mut nr_active_cpu = 0usize;
    {
        let mut pos = 0usize;
        while let Some(p) = find_sub(header, b"CPU", pos) {
            nr_active_cpu += 1;
            pos = p + 3;
        }
    }

    let cpu_in_list = |index: usize| -> bool { cpuset.map_or(true, |c| c.isset(index)) };

    let mut stat = IrqStat {
        irq_info: Vec::new(),
        cpus: vec![(0, 0); nr_active_cpu],
        nr_active_cpu,
        total_irq: 0,
        delta_irq: 0,
    };

    for line in &lines[1..] {
        // strchr(line, ':')
        let Some(colon) = line.iter().position(|&b| b == b':') else {
            continue;
        };
        let length = line.len();
        let mut curr = IrqInfo {
            irq: Vec::new(),
            name: Vec::new(),
            total: 0,
            delta: 0,
        };
        curr.irq = line[..colon].to_vec();
        ltrim_ws(&mut curr.irq);

        // tmp points just past ':'; iterate cpu columns.
        let mut tmp = colon + 1;
        for index in 0..stat.nr_active_cpu {
            if tmp >= length {
                break;
            }
            // sscanf(tmp, " %10lu") — operates on the NUL-terminated
            // remainder; a '\n' is whitespace so scanning may cross
            // it only if digits follow (they can't — line ends).
            match scan_count(&line[tmp..]) {
                Some(count) => {
                    if cpu_in_list(index) {
                        curr.total += count;
                        stat.cpus[index].0 += count;
                        stat.total_irq += count;
                    }
                    tmp += 11; // fixed stride, like C
                }
                None => {
                    // `continue` — tmp does NOT advance
                    continue;
                }
            }
        }

        if softirq {
            // get_softirq_desc
            let irqstr = String::from_utf8_lossy(&curr.irq);
            curr.name = SOFTIRQ_DESCS
                .iter()
                .find(|(k, _)| *k == irqstr)
                .map(|(_, d)| d.as_bytes().to_vec())
                .unwrap_or_default();
        } else if tmp < length {
            // strip leading isspace, collapse repeats, rtrim
            while tmp < length && is_space_c(line[tmp]) {
                tmp += 1;
            }
            let mut name = line[tmp.min(length)..].to_vec();
            remove_repeated_spaces(&mut name);
            rtrim_ws(&mut name);
            curr.name = name;
        }

        stat.irq_info.push(curr);
    }

    Some(stat)
}

fn find_sub(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if from + needle.len() > hay.len() {
        return None;
    }
    hay[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| from + p)
}

// ------------------------------------------------------------------
// sorting
// ------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
/// Sort key selector (`-s` / default).
pub enum SortKey {
    /// Default: TOTAL descending, name ascending.
    #[default]
    Total,
    /// IRQ name via strverscmp.
    Interrupts,
    /// DELTA descending, name ascending.
    Delta,
    /// NAME via strcoll ascending.
    Name,
}

fn cmp_name(a: &IrqInfo, b: &IrqInfo) -> std::cmp::Ordering {
    strcoll_bytes(&a.name, &b.name)
}

fn cmp_total_key(a: &IrqInfo, b: &IrqInfo) -> std::cmp::Ordering {
    b.total.cmp(&a.total).then_with(|| cmp_name(a, b))
}

fn cmp_delta_key(a: &IrqInfo, b: &IrqInfo) -> std::cmp::Ordering {
    b.delta.cmp(&a.delta).then_with(|| cmp_name(a, b))
}

fn cmp_interrupts_key(a: &IrqInfo, b: &IrqInfo) -> std::cmp::Ordering {
    strverscmp_bytes(&a.irq, &b.irq)
}

/// `set_sort_func_by_name` — returns false on unsupported name
/// (caller prints errx).
pub fn sort_key_by_name(name: &str) -> Option<SortKey> {
    if name.eq_ignore_ascii_case("IRQ") {
        Some(SortKey::Interrupts)
    } else if name.eq_ignore_ascii_case("TOTAL") {
        Some(SortKey::Total)
    } else if name.eq_ignore_ascii_case("DELTA") {
        Some(SortKey::Delta)
    } else if name.eq_ignore_ascii_case("NAME") {
        Some(SortKey::Name)
    } else {
        None
    }
}

// ------------------------------------------------------------------
// output columns (-o)
// ------------------------------------------------------------------

/// Column identifiers (enum order in irq-common.h).
pub const COL_IRQ: usize = 0;
/// TOTAL column.
pub const COL_TOTAL: usize = 1;
/// DELTA column.
pub const COL_DELTA: usize = 2;
/// NAME column.
pub const COL_NAME: usize = 3;
/// Maximum column slots (`__COL_COUNT * 2`).
pub const MAX_COLUMNS: usize = 8;

/// `infos[]` table: name, whint, flags, json_type.
pub const COLS: &[(&str, f64, i32, i32)] = &[
    ("IRQ", 0.10, 4 /*SCOLS_FL_RIGHT*/, 0 /*STRING*/),
    ("TOTAL", 0.10, 4, 1 /*NUMBER*/),
    ("DELTA", 0.10, 4, 1),
    ("NAME", 0.70, 1 /*SCOLS_FL_TRUNC*/, 0),
];

/// `irq_column_name_to_id` — exact case-insensitive match.
pub fn column_name_to_id(name: &[u8]) -> Option<usize> {
    for (i, (cn, _, _, _)) in COLS.iter().enumerate() {
        if name.eq_ignore_ascii_case(cn.as_bytes()) {
            return Some(i);
        }
    }
    None
}

/// `string_to_idarray` — parse comma list into ids at `ary[pos..]`.
/// Returns Ok(count_added) or Err(-1 parse / -2 capacity).
fn string_to_idarray(
    list: &[u8],
    ary: &mut [usize; MAX_COLUMNS],
    pos: usize,
) -> Result<usize, i32> {
    if list.is_empty() || pos > MAX_COLUMNS {
        return Err(-1);
    }
    let mut n = pos;
    let mut begin: Option<usize> = None;
    let mut p = 0usize;
    // C iterates `for (p = list; p && *p; p++)` — p indexes bytes.
    while p < list.len() {
        if n >= MAX_COLUMNS {
            return Err(-2);
        }
        if begin.is_none() {
            begin = Some(p);
        }
        let mut end: Option<usize> = None;
        if list[p] == b',' {
            end = Some(p);
        }
        if p + 1 >= list.len() {
            end = Some(p + 1);
        }
        let (b, e) = match (begin, end) {
            (Some(b), Some(e)) => (b, e),
            _ => {
                p += 1;
                continue;
            }
        };
        if e <= b {
            return Err(-1);
        }
        let token = &list[b..e];
        let _ = token;
        match column_name_to_id(&list[b..e]) {
            Some(id) => {
                ary[n] = id;
                n += 1;
            }
            None => {
                // C passes `begin` (not NUL-terminated at `end`) to
                // warnx %s — the message runs to the end of the list.
                warnx(&format!(
                    "unknown column: {}",
                    String::from_utf8_lossy(&list[b..])
                ));
                return Err(-1);
            }
        }
        begin = None;
        if e >= list.len() {
            break; // *end == '\0'
        }
        p += 1;
    }
    Ok(n - pos)
}

/// `string_add_to_idarray` — '+' prefix appends, else replaces.
/// Returns Err(code) matching the C `< 0` check in main.
pub fn string_add_to_idarray(
    list: &[u8],
    columns: &mut [usize; MAX_COLUMNS],
    ncolumns: &mut usize,
) -> Result<(), i32> {
    if list.is_empty() || *ncolumns > MAX_COLUMNS {
        return Err(-1);
    }
    let (list_add, replace) = if list[0] == b'+' {
        (&list[1..], false)
    } else {
        (list, true)
    };
    if replace {
        *ncolumns = 0;
    }
    let pos = *ncolumns;
    match string_to_idarray(list_add, columns, pos) {
        Ok(added) => {
            *ncolumns = pos + added;
            Ok(())
        }
        Err(e) => Err(e),
    }
}

// ------------------------------------------------------------------
// libsmartcols FFI
// ------------------------------------------------------------------

type ScTable = libc::c_void;
type ScColumn = libc::c_void;
type ScLine = libc::c_void;

struct ScFn {
    new_table: unsafe extern "C" fn() -> *mut ScTable,
    unref_table: unsafe extern "C" fn(*mut ScTable),
    enable_json: unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int,
    enable_noheadings: unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int,
    enable_export: unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int,
    set_name: unsafe extern "C" fn(*mut ScTable, *const libc::c_char) -> libc::c_int,
    new_column:
        unsafe extern "C" fn(*mut ScTable, *const libc::c_char, f64, libc::c_int) -> *mut ScColumn,
    set_json_type: unsafe extern "C" fn(*mut ScColumn, libc::c_int) -> libc::c_int,
    new_line: unsafe extern "C" fn(*mut ScTable, *mut ScLine) -> *mut ScLine,
    refer_data: unsafe extern "C" fn(*mut ScLine, usize, *mut libc::c_char) -> libc::c_int,
    print_table: unsafe extern "C" fn(*mut ScTable) -> libc::c_int,
    init_debug: unsafe extern "C" fn(libc::c_int),
}

fn scols() -> Option<&'static ScFn> {
    static FNS: OnceLock<Option<ScFn>> = OnceLock::new();
    FNS.get_or_init(|| unsafe {
        let lib = CString::new("libsmartcols.so.1").unwrap();
        let h = libc::dlopen(lib.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if h.is_null() {
            return None;
        }
        macro_rules! sym {
            ($n:literal, $t:ty) => {{
                let p = libc::dlsym(h, concat!($n, "\0").as_ptr() as *const libc::c_char);
                if p.is_null() {
                    return None;
                }
                std::mem::transmute::<*mut libc::c_void, $t>(p)
            }};
        }
        Some(ScFn {
            new_table: sym!("scols_new_table", unsafe extern "C" fn() -> *mut ScTable),
            unref_table: sym!("scols_unref_table", unsafe extern "C" fn(*mut ScTable)),
            enable_json: sym!(
                "scols_table_enable_json",
                unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int
            ),
            enable_noheadings: sym!(
                "scols_table_enable_noheadings",
                unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int
            ),
            enable_export: sym!(
                "scols_table_enable_export",
                unsafe extern "C" fn(*mut ScTable, libc::c_int) -> libc::c_int
            ),
            set_name: sym!(
                "scols_table_set_name",
                unsafe extern "C" fn(*mut ScTable, *const libc::c_char) -> libc::c_int
            ),
            new_column: sym!(
                "scols_table_new_column",
                unsafe extern "C" fn(
                    *mut ScTable,
                    *const libc::c_char,
                    f64,
                    libc::c_int,
                ) -> *mut ScColumn
            ),
            set_json_type: sym!(
                "scols_column_set_json_type",
                unsafe extern "C" fn(*mut ScColumn, libc::c_int) -> libc::c_int
            ),
            new_line: sym!(
                "scols_table_new_line",
                unsafe extern "C" fn(*mut ScTable, *mut ScLine) -> *mut ScLine
            ),
            refer_data: sym!(
                "scols_line_refer_data",
                unsafe extern "C" fn(*mut ScLine, usize, *mut libc::c_char) -> libc::c_int
            ),
            print_table: sym!(
                "scols_print_table",
                unsafe extern "C" fn(*mut ScTable) -> libc::c_int
            ),
            init_debug: sym!("scols_init_debug", unsafe extern "C" fn(libc::c_int)),
        })
    })
    .as_ref()
}

/// malloc a C string that libscols takes ownership of
/// (`scols_line_refer_data` semantics — the C code passes xasprintf
/// results and never frees them).
fn scols_owned_string(bytes: &[u8]) -> *mut libc::c_char {
    let len = bytes.len() + 1;
    // SAFETY: malloc a buffer libscols will free() itself.
    let p = unsafe { libc::malloc(len) as *mut libc::c_char };
    if p.is_null() {
        return std::ptr::null_mut();
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), p as *mut u8, bytes.len());
        *(p as *mut u8).add(bytes.len()) = 0;
    }
    p
}

// ------------------------------------------------------------------
// output configuration + driver
// ------------------------------------------------------------------

/// Output mode flags (struct irq_output).
#[derive(Clone, Copy, Default)]
pub struct Output {
    /// Column ids (`columns[]` + `ncolumns`).
    pub columns: [usize; MAX_COLUMNS],
    /// Number of active columns.
    pub ncolumns: usize,
    /// JSON output.
    pub json: bool,
    /// key="value" pairs output.
    pub pairs: bool,
    /// Suppress headings.
    pub no_headings: bool,
    /// Sort key (default Total).
    pub sort: SortKey,
}

/// `new_scols_table` + `add_scols_line` + `scols_print_table` for one
/// stat snapshot.  Returns Ok(()) or Err(()) on table failure.
fn build_and_print(out: &Output, stat: &IrqStat, threshold: u64) -> Result<(), ()> {
    let f = scols().ok_or(())?;

    // SAFETY: all calls are the same sequence irq-common.c performs.
    unsafe {
        let table = (f.new_table)();
        if table.is_null() {
            warn("failed to initialize output table");
            return Err(());
        }
        (f.enable_json)(table, out.json as libc::c_int);
        (f.enable_noheadings)(table, out.no_headings as libc::c_int);
        (f.enable_export)(table, out.pairs as libc::c_int);
        if out.json {
            let name = c"interrupts";
            (f.set_name)(table, name.as_ptr());
        }
        for i in 0..out.ncolumns {
            let col = &COLS[out.columns[i]];
            let cname = CString::new(col.0).unwrap();
            let cl = (f.new_column)(table, cname.as_ptr(), col.1, col.2);
            if cl.is_null() {
                warnx("failed to initialize output column");
                (f.unref_table)(table);
                return Err(());
            }
            if out.json {
                (f.set_json_type)(cl, col.3);
            }
        }

        // sorted copy of irq_info
        let mut result: Vec<IrqInfo> = stat.irq_info.clone();
        match out.sort {
            SortKey::Total => result.sort_by(cmp_total_key),
            SortKey::Interrupts => result.sort_by(cmp_interrupts_key),
            SortKey::Delta => result.sort_by(cmp_delta_key),
            SortKey::Name => result.sort_by(cmp_name),
        }

        for info in &result {
            if info.total < threshold {
                continue;
            }
            let line = (f.new_line)(table, std::ptr::null_mut());
            if line.is_null() {
                warn("failed to add line to output");
                (f.unref_table)(table);
                return Err(());
            }
            for (i, &cid) in out.columns.iter().enumerate().take(out.ncolumns) {
                let bytes: Vec<u8> = match cid {
                    COL_IRQ => info.irq.clone(),
                    COL_TOTAL => info.total.to_string().into_bytes(),
                    COL_DELTA => info.delta.to_string().into_bytes(),
                    COL_NAME => info.name.clone(),
                    _ => Vec::new(),
                };
                let ptr = scols_owned_string(&bytes);
                if (f.refer_data)(line, i, ptr) != 0 {
                    err_oom();
                }
            }
        }

        // C ignores scols_print_table's return value.  After the
        // table is printed and unref'd, errno is observed to be 0 —
        // replicate so a later write error reports bare.
        (f.print_table)(table);
        (f.unref_table)(table);
        // SAFETY: thread-local errno (inside the enclosing unsafe).
        *libc::__errno_location() = 0;
        Ok(())
    }
}

fn err_oom() -> ! {
    err_errno(1, "out of memory", libc::ENOMEM);
}

fn warn(msg: &str) {
    warn_errno(msg, 0);
}

/// `print_irq_data` — parse, sort, filter, render.
/// Returns the process exit code (0 ok, 1 failure).
pub fn print_irq_data(
    out: &mut Output,
    softirq: bool,
    threshold: u64,
    cpuset: Option<&CpuSet>,
) -> i32 {
    let Some(stat) = get_irqinfo(softirq, cpuset) else {
        return 1;
    };

    if build_and_print(out, &stat, threshold).is_err() {
        return 1;
    }
    0
}

/// `scols_init_debug(0)`.
pub fn init_debug() {
    if let Some(f) = scols() {
        // SAFETY: plain call.
        unsafe { (f.init_debug)(0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_size_basics() {
        assert_eq!(parse_size("0"), Ok(0));
        assert_eq!(parse_size("1024"), Ok(1024));
        assert_eq!(parse_size("1K"), Ok(1024));
        assert_eq!(parse_size("1KB"), Ok(1000));
        assert_eq!(parse_size("1KiB"), Ok(1024));
        assert_eq!(parse_size("2M"), Ok(2 * 1024 * 1024));
        assert_eq!(parse_size("-1"), Err(EINVAL));
        assert_eq!(parse_size("xyz"), Err(EINVAL));
    }

    #[test]
    fn column_name_lookup() {
        assert_eq!(column_name_to_id(b"IRQ"), Some(COL_IRQ));
        assert_eq!(column_name_to_id(b"irq"), Some(COL_IRQ));
        assert_eq!(column_name_to_id(b"IrQ"), Some(COL_IRQ));
        assert_eq!(column_name_to_id(b"TOTAL"), Some(COL_TOTAL));
        assert_eq!(column_name_to_id(b"NAME"), Some(COL_NAME));
        assert_eq!(column_name_to_id(b"DELTA"), Some(COL_DELTA));
        assert_eq!(column_name_to_id(b"BOGUS"), None);
        assert_eq!(column_name_to_id(b"IRQX"), None);
        assert_eq!(column_name_to_id(b""), None);
    }

    #[test]
    fn sort_key_names() {
        assert_eq!(sort_key_by_name("IRQ"), Some(SortKey::Interrupts));
        assert_eq!(sort_key_by_name("total"), Some(SortKey::Total));
        assert_eq!(sort_key_by_name("DeLtA"), Some(SortKey::Delta));
        assert_eq!(sort_key_by_name("name"), Some(SortKey::Name));
        assert_eq!(sort_key_by_name("bogus"), None);
    }

    #[test]
    fn cpulist_parse_cases() {
        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"0", &mut set).is_ok());
        assert!(set.isset(0));
        assert!(!set.isset(1));

        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"0-3", &mut set).is_ok());
        for i in 0..4 {
            assert!(set.isset(i));
        }
        assert!(!set.isset(4));

        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"0-3:2", &mut set).is_ok());
        assert!(set.isset(0));
        assert!(!set.isset(1));
        assert!(set.isset(2));
        assert!(!set.isset(3));

        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"0,2,4", &mut set).is_ok());
        assert!(set.isset(0) && set.isset(2) && set.isset(4));
        assert!(!set.isset(1));

        // out-of-range values are ignored (fail == 0)
        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"0-5000", &mut set).is_ok());

        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"", &mut set).is_err());
        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"x", &mut set).is_err());
        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"2-1", &mut set).is_err());
        let mut set = CpuSet::for_nbits(1024);
        assert!(cpulist_parse(b"0-2:0", &mut set).is_err());
    }

    #[test]
    fn max_cpus_positive() {
        assert!(get_max_number_of_cpus() > 0);
    }

    #[test]
    fn whitespace_helpers() {
        assert!(is_space_c(b' '));
        assert!(is_space_c(b'\n'));
        assert!(is_space_c(0x0b));
        assert!(!is_space_c(b'x'));

        let mut v = b"  a  b  ".to_vec();
        remove_repeated_spaces(&mut v);
        assert_eq!(v, b" a b ");
        rtrim_ws(&mut v);
        assert_eq!(v, b" a b");
    }
}
