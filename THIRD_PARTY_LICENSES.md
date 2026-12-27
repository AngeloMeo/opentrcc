# Third-Party Licenses & Notices

`Ax120Rust` itself is licensed under the **MIT License** (see `LICENSE`).
It bundles or depends on the following third-party components:

## 1. PawnIO `AMDFamily17.bin` Module
* **File:** `assets/AMDFamily17.bin`
* **Source:** [namazso/PawnIO.Modules (v0.2.11)](https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.11)
* **License:** GNU Lesser General Public License v2.1 (LGPL-2.1) — full verbatim text included in `assets/COPYING`.
* **Usage:** Unmodified signed PawnIO module loaded at runtime into the user-installed `PawnIO` kernel driver (`\\?\GLOBALROOT\Device\PawnIO`) to read AMD Zen SMN thermal register `0x00059800`.

## 2. Rust Crate Dependencies
* `windows-sys` — MIT OR Apache-2.0
* `serde` / `serde_json` — MIT OR Apache-2.0
* `embed-manifest` — MIT OR Apache-2.0
