# pipelane-tools-core

[![Crates.io](https://img.shields.io/crates/v/pipelane-tools-core?label=pipelane-tools-core&logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-tools-core) [![MSRV](https://img.shields.io/crates/msrv/pipelane-tools-core?logo=rust&logoColor=orange&color=B7410E)](https://crates.io/crates/pipelane-tools-core) [![docs.rs](https://img.shields.io/docsrs/pipelane-tools-core?logo=rust&color=B7410E&logoColor=orange)](https://docs.rs/pipelane-tools-core) [![CI](https://img.shields.io/github/actions/workflow/status/kanutocd/pipelane-tools/ci.yml?logo=github&label=CI)](https://github.com/kanutocd/pipelane-tools/actions/workflows/ci.yml) [![GitHub License](https://img.shields.io/github/license/kanutocd/pipelane-tools?logoColor=white&logo=opensourceinitiative)](https://github.com/kanutocd/pipelane-tools/blob/main/LICENSE)

Shared code for the [pipelane-tools](https://github.com/kanutocd/pipelane-tools) binaries: gzip-aware line blocks, the directory walk and name filters, rotation sorting, segments of large files, and ordered output that spills to disk.

Its API serves those binaries and may change in any 0.x release.
