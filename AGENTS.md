# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## What this is

YARO ("Yet Another Rust OS") is a hobby `#![no_std]` kernel in a Cargo workspace (Rust 2024, rolling nightly in `rust-toolchain.toml`). It boots via the Limine protocol. Only `x86_64-unknown-none` actually works; linker scripts for aarch64/riscv64/loongarch64 exist but support for them is incomplete.

## Commands

Run everything from the repo root. `.cargo/config.toml` sets the default target to `x86_64-unknown-none`, so plain `cargo build`/`cargo clippy` cross-compile for the kernel.

- `just build`: debug kernel ELF at `target/x86_64-unknown-none/debug/yaro_kernel`. Use `just profile=release build` for release.
- `just iso`: build plus a bootable BIOS/UEFI ISO at `target/kernel.iso`. The first run calls `just setup`, which downloads the Limine release pinned in `limine.rev` into `target/limine`.
- `just run [qemu args]`: build the ISO and boot it in QEMU (q35, UEFI/OVMF). Serial goes to stdio and a GDB server listens on `127.0.0.1:1234`. Examples: `just run -display none` runs headless; `just run -S` waits for a debugger. If firmware isn't found, set `OVMF_CODE`/`OVMF_VARS`.
- `just fmt` / `just fmt --check`: rustfmt across the workspace.
- `cargo clippy --workspace`: lint. Workspace lints are defined in the root `Cargo.toml` and each crate opts in with `[lints] workspace = true`. Notable rules: `unwrap_used` warns (prefer `expect("…")`), and `precedence`, `unreachable_patterns`, `unused_must_use` and `ptr_cast_constness` are deny.
- Nix: `nix develop` (or direnv) gives the full toolchain. `nix run` builds and boots; `nix build` gives the ELF and `nix build .#iso` gives the ISO.

There are no automated tests right now, and Nix uses `doCheck = false`. To validate a change, boot it with `just run` and read the serial log. Host-side `cargo test` would need an explicit `--target x86_64-unknown-linux-gnu` because of the default target in `.cargo/config.toml`.

## Architecture

### Crates (`crates/*`)

Dependencies flow downward:

- `log` (`yaro_log`): implements the `log` crate facade. Every record goes into a 1024-entry in-memory ring buffer (`SYSLOG`), then to each registered `Sink` (a `&'static dyn Sink`, at most 128). Other crates log through `yaro_log::{info, debug, …}`.
- `time` (`yaro_time`): `Frequency`, `Instant`, and the `ClockSource` trait. `init` stores one global clock source in a `Box`, so the kernel heap has to exist before it runs. `ClockSource` implementations must be safe to call from interrupt context: no allocation, no logging, no locks.
- `memory` (`yaro_memory`): `PhysicalAddress`/`VirtualAddress`, the bitmap physical frame allocator, and paging. Paging is generic over an `Arch` trait (with `Entry` and `MappingFlags`). `CurrentArch` aliases the x64 implementation. `PageMapper<A>` walks and edits tables through the HHDM. Mapping changes return a `#[must_use]` `PageFlush` token that must be either `.flush()`ed or explicitly `.ignore()`d. Global state lives behind `yaro_memory::init(hhdm_offset, regions)`, `frame_allocator()`, `page_mapper()` and `hhdm_offset()`.
- `arch` (`yaro_arch`): CPU-specific code under `src/x64/`, which covers GDT, TSS, IDT, exception handlers, MSRs/registers, port I/O, per-CPU blocks, and devices (LAPIC, PIT, TSC). The top-level modules `device`, `interrupts`, `smp` and `time` are thin `#[cfg(target_arch)]` re-exports of the x64 implementation. Code that isn't arch-specific should go through those modules, not `x64::` directly.
  - `smp::PerCpu<T>` is the per-CPU block that `GS_BASE` points to. It is `#[repr(C)]`: arch-owned fields come first (self pointer at `gs:[0]`, user/kernel stack slots, TSS, GDT) and the caller's payload `data: T` comes last, so the offsets asm relies on are the same for every `T`. `smp::init_cpu` loads a block's GDT and TSS and the shared IDT on the calling CPU and sets `GS_BASE`; `smp::current` reads the block back through `gs:[0]`. There is no trait for this: each arch must export the same names and signatures.
- `device` (`yaro_device`): device drivers. Currently a UART 16550 with port-I/O and MMIO variants.
- `smp` (`yaro_smp`): the arch-independent side of per-CPU state. It depends on `yaro_arch`, never the reverse. `CpuLocal` is `PerCpu<CpuData>`, and this crate is the only place that picks the payload type. `init_bsp` sets up the boot CPU from a static block, `init_current` leaks a heap-allocated block for an AP, and `current` returns the calling CPU's block.
- `kernel` (`yaro_kernel`): the binary. `build.rs` picks `linker-scripts/linker-{arch}.ld`. `src/sink/` holds the serial and framebuffer log sinks, and `src/allocator.rs` holds the global heap (a `linked_list_allocator` mapped at `0xffff_ff7f_8000_0000`).

### Boot sequence (`crates/kernel/src/main.rs`, `kmain`)

The order matters, because later steps rely on earlier ones:

1. Read Limine responses (HHDM, memory map, boot time, TSC frequency, MP). Request statics have to stay `#[used]` in the `.requests` link section between the start and end markers that the linker script `KEEP`s.
2. Start logging: `yaro_log::init` plus the serial and framebuffer sinks.
3. `yaro_arch::init_global()`: build the IDT shared by all CPUs (exceptions, spurious vector, LAPIC timer vector). The double fault uses IST 0. This does not load it; until a CPU runs its per-CPU init (step 6) it is still on Limine's GDT and IDT.
4. `yaro_memory::init`, then `allocator::init()`, which maps the heap. Anything that allocates must come after this.
5. Start time with a TSC clock source. It uses Limine's TSC frequency if available and otherwise calibrates against the PIT.
6. Per-CPU init, driven by the Limine MP response: the boot CPU calls `yaro_smp::init_bsp`, and each AP is started through `bootstrap`, where it calls `yaro_smp::init_current` (which allocates, so the heap must exist). Both end in `yaro_arch::smp::init_cpu`.
7. `yaro_arch::device::init`, once per CPU after its per-CPU init: calibrate the LAPIC timer against `Instant` (so time must already be running) and start a 250 Hz periodic timer. The first call also masks the legacy PICs and maps and enables the LAPIC. The boot CPU then halts with `hcf()`.

### Conventions

- `unsafe fn`s document their contract under `/// # Safety`, and each `unsafe` block gets a `// SAFETY:` comment explaining why that contract holds. Many contracts assume early-boot exclusivity ("boot CPU, interrupts disabled, no APs started"). Re-check those assumptions when touching SMP-related code.
- Global singletons use `spin::Once`/`spin::Mutex`. Remaining `static mut` uses are known debt: the double-fault stack in `arch/src/x64/mod.rs` (still shared by every CPU) and the boot CPU's block in `smp/src/lib.rs`. The `static_mut_refs` lint is meant to become deny eventually.
- After `init_cpu`, a per-CPU block is only ever reached through shared references, so fields that change later need interior mutability (atomics for the slots asm touches).
- Keep kernel crates `core`/`alloc` only. Gate arch-specific code with `#[cfg(target_arch = "...")]`.
