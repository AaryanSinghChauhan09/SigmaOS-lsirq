// SPDX-License-Identifier: GPL-3.0-or-later
//! `lsirq` — display kernel interrupt information.
//!
//! Faithful port of util-linux 2.41.3 `sys-utils/lsirq.c`.

#![forbid(unsafe_code)]

use sigmaos_lsirq as li;
use std::collections::HashSet;
use std::env;
use std::os::unix::ffi::OsStrExt;
use std::process::exit;
use std::sync::OnceLock;

static ARGV0: OnceLock<String> = OnceLock::new();
static PROG: OnceLock<String> = OnceLock::new();

fn argv0_raw() -> &'static str {
    ARGV0.get().map(String::as_str).unwrap_or("lsirq")
}
fn prog() -> &'static str {
    PROG.get().map(String::as_str).unwrap_or("lsirq")
}

const USAGE: &str = "\nUsage:\n lsirq [options]\n\nUtility to display kernel interrupt information.\n\nOptions:\n -J, --json           use JSON output format\n -P, --pairs          use key=\"value\" output format\n -n, --noheadings     don't print headings\n -o, --output <list>  define which output columns to use\n -s, --sort <column>  specify sort column\n -S, --softirq        show softirqs instead of interrupts\n -t, --threshold <N>  only IRQs with counters above <N>\n -C, --cpu-list <list> only show counters for these CPUs\n\n -h, --help           display this help\n -V, --version        display version\n\nAvailable output columns:\n  IRQ    interrupts\n  TOTAL  total count\n  NAME   name\n\nFor more details see lsirq(1).\n";

const VERSION: &str = "lsirq from util-linux 2.41.3\n";

fn usage() -> ! {
    li::stdout_write(USAGE);
    li::close_stdout_or_exit(0);
}

fn version() -> ! {
    li::stdout_write(VERSION);
    li::close_stdout_or_exit(0);
}

/// `errtryhelp`: diagnostic + Try-line then exit 1.
fn gopt_err(msg: &str) -> ! {
    li::stderr_write(&format!("{}: {}\n", argv0_raw(), msg));
    li::stderr_write(&format!("Try '{} --help' for more information.\n", prog()));
    exit(1);
}

/// Long option table in declaration order: (name, char, has_arg).
const LONGOPTS: &[(&str, u8, bool)] = &[
    ("sort", b's', true),
    ("noheadings", b'n', false),
    ("output", b'o', true),
    ("threshold", b't', true),
    ("cpu-list", b'C', true),
    ("softirq", b'S', false),
    ("json", b'J', false),
    ("pairs", b'P', false),
    ("help", b'h', false),
    ("version", b'V', false),
];

/// `ul_excl_t excl[]` = {{'J','P'}} — ASCII order json,pairs.
fn check_excl(c: u8, seen: &mut HashSet<u8>) {
    const GROUP: &[u8] = b"JP";
    if !GROUP.contains(&c) {
        seen.insert(c);
        return;
    }
    for &m in GROUP {
        if m != c && seen.contains(&m) {
            li::errx(1, "mutually exclusive arguments: --json --pairs");
        }
    }
    seen.insert(c);
}

struct Opts {
    out: li::Output,
    outarg: Option<Vec<u8>>,
    softirq: bool,
    threshold: u64,
    cpuset: Option<li::CpuSet>,
}

/// Apply one resolved option (post-exclusivity), like the C switch.
fn apply(o: &mut Opts, c: u8, arg: Option<&[u8]>) {
    match c {
        b'J' => o.out.json = true,
        b'P' => o.out.pairs = true,
        b'n' => o.out.no_headings = true,
        b'o' => o.outarg = arg.map(|a| a.to_vec()),
        b's' => {
            let name = String::from_utf8_lossy(arg.unwrap_or(b""));
            match li::sort_key_by_name(&name) {
                Some(k) => o.out.sort = k,
                None => li::errx(1, "unsupported column name to sort output"),
            }
        }
        b'S' => o.softirq = true,
        b't' => {
            let s = String::from_utf8_lossy(arg.unwrap_or(b""));
            o.threshold = li::strtosize_or_err(&s);
        }
        b'C' => {
            let ncpus = li::get_max_number_of_cpus();
            if ncpus <= 0 {
                li::errx(1, "cannot determine NR_CPUS; aborting");
            }
            // cpuset_alloc(ncpus): CPU_ALLOC_SIZE rounds up to a
            // 1024-bit block; nbits = setsize * 8.
            let alloc_bits = (ncpus as usize).div_ceil(1024) * 1024;
            let mut set = li::CpuSet::for_nbits(alloc_bits);
            if li::cpulist_parse(arg.unwrap_or(b""), &mut set).is_err() {
                let list = String::from_utf8_lossy(arg.unwrap_or(b""));
                li::errx(1, &format!("failed to parse CPU list: {}", list));
            }
            o.cpuset = Some(set);
        }
        b'V' => version(),
        b'h' => usage(),
        _ => unreachable!(),
    }
}

/// getopt_long("no:s:t:C:ShJPV") emulation — permuting; operands keep
/// their relative order; `--` ends options; `POSIXLY_CORRECT` stops
/// at the first non-option.
fn getopt(args: &[Vec<u8>]) -> Opts {
    let mut o = Opts {
        out: li::Output::default(),
        outarg: None,
        softirq: false,
        threshold: 0,
        cpuset: None,
    };
    let mut seen: HashSet<u8> = HashSet::new();
    let posix = env::var_os("POSIXLY_CORRECT").is_some();
    let mut i = 0usize;
    let mut boundary = false;
    while i < args.len() {
        let a = &args[i];
        if boundary {
            i += 1;
            continue;
        }
        let b = a.as_slice();
        if b == b"--" {
            boundary = true;
            i += 1;
            continue;
        }
        if b.len() <= 1 || b[0] != b'-' {
            if posix {
                break;
            }
            i += 1;
            continue;
        }
        if b[1] == b'-' {
            // long option
            let body = &b[2..];
            let eq = body.iter().position(|&c| c == b'=');
            let (name, attached) = match eq {
                Some(p) => (&body[..p], Some(&body[p + 1..])),
                None => (body, None),
            };
            let mut cands: Vec<&'static str> = Vec::new();
            for (lname, _, _) in LONGOPTS {
                if lname.as_bytes().starts_with(name) {
                    cands.push(*lname);
                }
            }
            let elem_str = String::from_utf8_lossy(b);
            let chosen = if cands.len() == 1 {
                cands[0]
            } else if cands.iter().any(|l| l.as_bytes() == name) {
                *cands.iter().find(|l| l.as_bytes() == name).unwrap()
            } else if cands.is_empty() {
                gopt_err(&format!("unrecognized option '{elem_str}'"));
            } else {
                let list: String = cands.iter().map(|c| format!(" '--{c}'")).collect();
                gopt_err(&format!(
                    "option '{elem_str}' is ambiguous; possibilities:{list}"
                ));
            };
            let (_, ch, req) = *LONGOPTS.iter().find(|(l, _, _)| *l == chosen).unwrap();
            let arg: Option<Vec<u8>> = if let Some(v) = attached {
                Some(v.to_vec())
            } else if req {
                i += 1;
                if i >= args.len() {
                    gopt_err(&format!("option '--{chosen}' requires an argument"));
                }
                Some(args[i].clone())
            } else {
                None
            };
            if !req && attached.is_some() {
                gopt_err(&format!("option '--{chosen}' doesn't allow an argument"));
            }
            check_excl(ch, &mut seen);
            apply(&mut o, ch, arg.as_deref());
            i += 1;
            continue;
        }
        // short cluster
        let mut j = 1usize;
        while j < b.len() {
            let c = b[j];
            match c {
                b'n' | b'S' | b'h' | b'J' | b'P' | b'V' | b's' | b'o' | b't' | b'C' => {
                    let argb: Option<Vec<u8>> = match c {
                        b's' | b'o' | b't' | b'C' => {
                            if j + 1 < b.len() {
                                Some(b[j + 1..].to_vec())
                            } else {
                                i += 1;
                                if i >= args.len() {
                                    gopt_err(&format!(
                                        "option requires an argument -- '{}'",
                                        c as char
                                    ));
                                }
                                Some(args[i].clone())
                            }
                        }
                        _ => None,
                    };
                    check_excl(c, &mut seen);
                    apply(&mut o, c, argb.as_deref());
                    if argb.is_some() {
                        j = b.len();
                    }
                }
                _ => {
                    let mut bytes = format!("{}: invalid option -- '", argv0_raw()).into_bytes();
                    bytes.push(c);
                    bytes.extend_from_slice(b"'\n");
                    use std::io::Write;
                    let _ = std::io::stderr().write_all(&bytes);
                    eprintln!("Try '{} --help' for more information.", prog());
                    exit(1);
                }
            }
            j += 1;
        }
        i += 1;
    }
    o
}

fn main() {
    let raw0 = env::args_os()
        .next()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lsirq".to_string());
    let _ = ARGV0.set(raw0);
    let base = std::path::Path::new(argv0_raw())
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lsirq".to_string());
    let _ = PROG.set(base);
    li::set_prog(prog());

    let args: Vec<Vec<u8>> = env::args_os()
        .skip(1)
        .map(|a| a.as_bytes().to_vec())
        .collect();
    let mut o = getopt(&args);

    // defaults, then `-o [+]<list>` (post-getopt, like C main)
    if o.out.ncolumns == 0 {
        o.out.columns[o.out.ncolumns] = li::COL_IRQ;
        o.out.ncolumns += 1;
        o.out.columns[o.out.ncolumns] = li::COL_TOTAL;
        o.out.ncolumns += 1;
        o.out.columns[o.out.ncolumns] = li::COL_NAME;
        o.out.ncolumns += 1;
    }
    if let Some(outarg) = o.outarg.take() {
        if li::string_add_to_idarray(&outarg, &mut o.out.columns, &mut o.out.ncolumns).is_err() {
            exit(1);
        }
    }

    li::init_debug();

    let rc = li::print_irq_data(&mut o.out, o.softirq, o.threshold, o.cpuset.as_ref());
    li::close_stdout_or_exit(rc);
}
