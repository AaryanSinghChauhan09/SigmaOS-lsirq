// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for sigmaos-lsirq.

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sigmaos-lsirq"))
}

#[test]
fn help_and_version() {
    let o = bin().arg("--help").output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("Usage:"));
    assert!(out.contains("Available output columns:"));

    let o = bin().arg("--version").output().unwrap();
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        "lsirq from util-linux 2.41.3\n"
    );
}

#[test]
fn default_table_output() {
    let o = bin().output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("IRQ"));
    assert!(out.contains("TOTAL"));
    assert!(out.contains("NAME"));
}

#[test]
fn json_output_shape() {
    let o = bin().arg("-J").output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("\"interrupts\""));
    assert!(out.contains("\"irq\""));
    assert!(out.contains("\"total\""));
    assert!(out.contains("\"name\""));
}

#[test]
fn pairs_output_shape() {
    let o = bin().arg("-P").output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("IRQ=\""));
    assert!(out.contains("TOTAL=\""));
    assert!(out.contains("NAME=\""));
}

#[test]
fn softirq_mode() {
    let o = bin().arg("-S").output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("TIMER"));
    assert!(out.contains("softirq"));
}

#[test]
fn mutually_exclusive_json_pairs() {
    let o = bin().args(["-J", "-P"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("mutually exclusive arguments"));
}

#[test]
fn bad_sort_column() {
    let o = bin().args(["-s", "bogus"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("unsupported column name to sort output"));
}

#[test]
fn bad_threshold() {
    let o = bin().args(["-t", "xyz"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("error: --threshold"));
}

#[test]
fn bad_cpu_list() {
    let o = bin().args(["-C", "2-1"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("failed to parse CPU list"));
}

#[test]
fn unknown_output_column() {
    let o = bin().args(["-o", "BOGUS"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("unknown column: BOGUS"));
}

#[test]
fn empty_output_column_list() {
    let o = bin().args(["-o", ""]).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stderr.is_empty());
}

#[test]
fn cpu_list_filter_runs() {
    let o = bin().args(["-C", "0"]).output().unwrap();
    assert!(o.status.success());
    let o2 = bin().args(["-C", "0-3:2"]).output().unwrap();
    assert!(o2.status.success());
}

#[test]
fn threshold_filter() {
    let o = bin().args(["-t", "999999999999"]).output().unwrap();
    assert!(o.status.success());
}

#[test]
fn invalid_option() {
    let o = bin().arg("-z").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("invalid option"));
}

#[test]
fn unrecognized_long_option() {
    let o = bin().arg("--bogus").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("unrecognized option '--bogus'"));
}

#[test]
fn column_subset() {
    let o = bin().args(["-o", "IRQ"]).output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("IRQ"));
    assert!(!out.contains("TOTAL"));
}

#[test]
fn noheadings_json() {
    let o = bin().args(["-J", "-n"]).output().unwrap();
    assert!(o.status.success());
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(!out.contains("IRQ    TOTAL"));
}
