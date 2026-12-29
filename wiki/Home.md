# SigmaOS-lsirq

lsirq(8)-compatible kernel interrupt display: /proc/interrupts + /proc/softirqs parsing with fixed-stride CPU columns, strcoll/strverscmp sorting, ul_parse_size --threshold, cpulist_parse -C filtering, and table/JSON/pairs output via the same libsmartcols (dlopen FFI) the C tool links — byte-identical getopt_long replica with J/P exclusivity and /dev/full parity (util-linux lsirq port)

## Overview

`SigmaOS-lsirq` — lsirq(8)-compatible kernel interrupt display: /proc/interrupts + /proc/softirqs parsing with fixed-stride CPU columns, strcoll/strverscmp sorting, ul_parse_size --threshold, cpulist_parse -C filtering, and table/JSON/pairs output via the same libsmartcols (dlopen FFI) the C tool links — byte-identical getopt_long replica with J/P exclusivity and /dev/full parity (util-linux lsirq port). It follows the fleet-wide
engineering principles: single responsibility, fail-fast errors, secure
defaults, AAA-tested code, and SigmaOS identity only.

## Component Contract

See `COMPONENT.toml` for the machine-readable contract (`provides`,
`depends_on`, maturity). See `AGENTS.md` for agent/contributor rules.

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector and registry
