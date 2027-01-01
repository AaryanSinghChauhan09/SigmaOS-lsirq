# SigmaOS-lsirq

Display kernel interrupt information from /proc/interrupts and /proc/softirqs (util-linux lsirq port)

**Status:** implemented · GPL-3.0-or-later

## Component Contract

- **Provides:** `lsirq`
- **Depends on:** none declared

## Overview

Display kernel interrupt information — a faithful Rust port of
util-linux `lsirq(8)` (v2.41.3).

## What it does

Parses `/proc/interrupts` (or `/proc/softirqs` with `-S`), sums
per-CPU counters, sorts, filters by `--threshold`, and renders a
table, JSON (`-J`), or `KEY="VALUE"` pairs (`-P`) — byte-identical to
the reference tool.

## Fidelity notes

- Table/JSON/pairs rendering goes through the **same libsmartcols**
  the C tool links, loaded via `dlopen`/`dlsym` — column geometry,
  truncation, and export formatting match by construction.
- `ul_parse_size` port for `--threshold` (K/M/G suffixes, fractions,
  `KiB`/`KB` bases, errno-faithful EINVAL/ERANGE).
- `cpulist_parse` port of `lib/cpuset.c` — ranges, strides, comma
  lists, strtoul truncation, out-of-range tolerance.
- `strcoll`/`strverscmp` comparators for `-s` sorting.
- getopt_long replica: permuting scan, unique-prefix abbreviation,
  `err_exclusive_options` for `-J`/`-P`, `POSIXLY_CORRECT` mode.
- `/dev/full` write-error path verified (`write error` semantics).

## Verification

Differential harness vs `/usr/bin/lsirq` (util-linux 2.41.3):
**104 invocations + ~85 edge cases byte-identical** (stdout
normalized for live IRQ counters, stderr/rc raw).

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## License

GPL-3.0-or-later

## See Also

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-lsirq)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
