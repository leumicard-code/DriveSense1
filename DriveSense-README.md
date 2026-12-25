<div align="center">

# DriveSense

### Modern GTK 4 + libadwaita Disk Health, S.M.A.R.T & Fake USB Flash Verifier

Know if your drive is dying. Know if your USB stick is lying.
Built in pure Rust. Native Linux. No Electron. No bloat.

[Rust](https://img.shields.io/badge/Rust-2021-orange?logo=rust)
[GTK4](https://img.shields.io/badge/GTK-4.14-blue?logo=gtk)
[libadwaita](https://img.shields.io/badge/libadwaita-1.6-purple)
[Version](https://img.shields.io/badge/version-1.0.0-green)
[Platform](https://img.shields.io/badge/platform-Linux-lightgrey)

</div>

---

## Overview

**DriveSense** is a modern native disk health monitor for Linux, part of the **Studio Desktop Suite**.

It combines a clean **GTK 4 + libadwaita** interface with a serious Rust engine that reads real drive health data, maps your partitions, benchmarks your storage, and exposes fake USB flash drives that lie about their capacity.

One glance tells you: is this drive healthy, how worn is it, how hot is it, and can you trust it with your data?

## Features

### Disk Health
- Overall health percentage with clear status: Healthy / Warning / Critical
- NVMe, SATA SSD, HDD, and USB flash support
- Temperature, Power-On Hours, and Power Cycles
- Total data written and read (TBW / TBR)
- Wear level / Percentage Used and Available Spare for NVMe
- Unsafe shutdowns and media errors tracking

### S.M.A.R.T Explorer
- Full S.M.A.R.T attribute table with live search
- Raw values, normalized values, and human-readable interpretation
- Critical attributes highlighted before they become a failure
- No need to parse `smartctl` output in a terminal

### Partitions & Volume Map
- All partitions with filesystem, mount point, size, and usage
- Visual volume map of the whole drive
- See at a glance what is eating your disk: `/`, `/home`, `/boot/efi`

### Benchmark
- Sequential read / write speed test
- Real MB/s numbers, not marketing numbers
- Compare NVMe vs SATA vs USB on the same machine

### Fake USB Flash Verifier (F3-Style)
The feature cheap USB sticks fear.

Fake flash drives report 512 GB or 2 TB, but contain a fraction of that. Files copy "successfully" and come back corrupted. DriveSense catches them.

- **Non-destructive:** writes only to free space, never touches your existing files
- **Unique seeded pattern:** every 8 bytes on the drive get a different SplitMix64 pattern keyed by global offset and a per-run seed. It cannot be compressed, deduplicated, or faked by a wrapping controller
- **Write all, then verify all:** catches controllers that wrap around and overwrite earlier data
- **Real cache flushing:** `sync_all()` + `POSIX_FADV_DONTNEED`, so you test the flash, not your RAM
- **Bit-by-bit verification** with corrupted-byte counting and first-bad-offset reporting
- **Three scopes:** Quick 256 MB, Medium 1 GB, Full Free Space
- **FAT32-safe:** test data is split into 64 MiB `.h2w` chunks
- **Always cleans up:** RAII guard deletes all test files on success, error, or cancel
- **Safety guards:** refuses to run on system roots (`/`, `/boot`, `/usr`, `/etc`...), always leaves 32 MiB breathing room

> A Quick test checks integrity. Only a **Full Free Space** test proves real capacity.

### Interface
- Native GTK 4 + libadwaita, Wayland-first
- Studio color themes, clean and elegant, no glaring colors
- Live progress with speed, processed GB, and corrupted bytes
- Cancellable at any moment, UI never freezes

## Why DriveSense?

GNOME Disks hides the important numbers. `smartctl` dumps them in a terminal only engineers can read. Fake-USB tools like F3 and H2testw are command-line only or Windows-only.

DriveSense puts all of it in one native, beautiful, fast application:

| Capability | GNOME Disks | smartctl | F3 / H2testw | DriveSense |
| :--- | :---: | :---: | :---: | :---: |
| Health % at a glance | Partial | No | No | ✅ |
| Full S.M.A.R.T table | Partial | ✅ | No | ✅ |
| NVMe wear / spare | Partial | ✅ | No | ✅ |
| Volume map | Partial | No | No | ✅ |
| Benchmark | ✅ | No | No | ✅ |
| Fake USB detection | No | No | ✅ | ✅ |
| Non-destructive verify | No | No | ✅ | ✅ |
| Native modern GUI | ✅ | No | No | ✅ |

## Tech Stack

| Component | Technology |
| :--- | :--- |
| Language | Rust 2021 |
| UI Toolkit | GTK 4.14 |
| Design System | libadwaita 1.6 |
| Error Handling | anyhow |
| Pattern Engine | SplitMix64, offset-keyed |
| Cache Control | `sync_all` + `posix_fadvise` |
| Cleanup | RAII guard, panic-safe |

## Requirements

- Linux with GTK 4.14+ and libadwaita 1.6+
- Rust stable toolchain
- Permissions to read drive health data (some S.M.A.R.T data may require elevated privileges)

### Fedora / OpenMandriva / RHEL
```bash
sudo dnf install gtk4-devel libadwaita-devel gcc
```

### Debian / Ubuntu
```bash
sudo apt install libgtk-4-dev libadwaita-1-dev build-essential
```

### Arch Linux
```bash
sudo pacman -S gtk4 libadwaita base-devel
```

## Build From Source

```bash
git clone https://github.com/your-username/drivesense.git
cd drivesense

cargo build --release
./target/release/drivesense
```

## Usage

### Check drive health
1. Launch **DriveSense**
2. Select a drive from the sidebar
3. Read the health %, temperature, wear, and S.M.A.R.T table

### Catch a fake USB stick
1. Plug in the USB drive and select it
2. Open the **USB Test** tab
3. Choose **Full Free Space** for a real capacity proof
4. Click **Start Verification** and wait for the verdict: passed, or corrupted bytes found

Your existing files are never touched, and all test files are deleted automatically.

## How The Verifier Works

```
Phase 1/2  Write uniquely seeded blocks to all free space
           pattern = SplitMix64(run_seed XOR word_index)
           every 8-byte word is unique across the whole drive

           sync_all() + POSIX_FADV_DONTNEED
           flush every cache, test the flash itself

Phase 2/2  Read everything back and verify bit-by-bit
           wrapped / fake flash overwrites itself in Phase 1
           and is exposed immediately in Phase 2
```

## Project Structure

```
drivesense/
├── Cargo.toml
├── README.md
└── src/
    ├── main.rs          # Application entry point
    ├── window.rs        # Main libadwaita window
    ├── smart.rs         # S.M.A.R.T / NVMe health engine
    ├── benchmark.rs     # Read / write benchmark
    ├── volume_map.rs    # Partition volume map
    └── usb_verify.rs    # F3-style fake flash verifier
```

## Philosophy

> Software should be fast, native, and honest.
> So should your USB stick.

DriveSense is a small, sharp, native Rust binary that does a serious job: telling you the truth about your storage before your data pays the price.

## Roadmap

- [ ] Real capacity estimate from first bad offset
- [ ] Live speed graph during verification
- [ ] Block map visualization (green / red), Victoria-style
- [ ] English / Hebrew language switch
- [ ] Health history and wear trend over time
- [ ] Flatpak package
- [ ] RPM / DEB packages

## Author

**Shay Kadosh** — Studio Desktop Suite

Built with Rust, GTK 4, and libadwaita on Linux.

## License

This project is licensed under the MIT License.
See the `LICENSE` file for details.

---

<div align="center">

**DriveSense 1.0.0** — Small binary. Serious truth about your drives.

</div>
