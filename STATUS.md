# STATUS

- [x] Port of util-linux lsirq(8) v2.41.3 (`sys-utils/lsirq.c` +
      `sys-utils/irq-common.c` + `lib/cpuset.c` + `lib/strutils.c`)
- [x] libsmartcols FFI (dlopen/dlsym) for table/JSON/pairs output
- [x] ul_parse_size port for --threshold
- [x] cpulist_parse port for -C/--cpu-list
- [x] getopt_long replica (long opts, clusters, excl J/P, POSIX mode)
- [x] Differential verified vs oracle: 104 + ~85 cases byte-identical
- [x] Tests: 6 lib + 17 CLI green; clippy -D warnings; fmt clean
- [x] Published to GitHub
