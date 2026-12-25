// ============================================================================
// smart.rs — Native UDisks2 D-Bus Drive Discovery, S.M.A.R.T. & Telemetry
// ============================================================================

use anyhow::{Context, Result, bail};
use gtk::gio;
use gtk::glib;
use gtk::glib::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::CString;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriveKind {
    Nvme,
    Ssd,
    Hdd,
    Usb,
    SdCard,
    Unknown,
}

impl DriveKind {
    pub fn badge(self) -> &'static str {
        match self {
            Self::Nvme => "NVMe",
            Self::Ssd => "SATA SSD",
            Self::Hdd => "HDD",
            Self::Usb => "USB",
            Self::SdCard => "SD / MMC",
            Self::Unknown => "DISK",
        }
    }

    pub fn icon_name(self) -> &'static str {
        match self {
            Self::Nvme | Self::Ssd => "drive-harddisk-solidstate-symbolic",
            Self::Hdd => "drive-harddisk-symbolic",
            Self::Usb => "drive-removable-media-usb-symbolic",
            Self::SdCard => "media-flash-symbolic",
            Self::Unknown => "drive-harddisk-symbolic",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HealthGrade {
    Good,
    Warning,
    Critical,
    Unsupported,
}

impl HealthGrade {
    pub fn label_he(self) -> &'static str {
        match self {
            Self::Good => "תקין (Good)",
            Self::Warning => "אזהרה (Warning)",
            Self::Critical => "קריטי (Critical)",
            Self::Unsupported => "ללא S.M.A.R.T.",
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Good => "ds-badge-good",
            Self::Warning => "ds-badge-warn",
            Self::Critical => "ds-badge-crit",
            Self::Unsupported => "ds-badge-neutral",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartitionInfo {
    pub device: String,
    pub label: String,
    pub fstype: String,
    pub size_bytes: u64,
    pub mount_point: Option<String>,
    pub used_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmartAttribute {
    pub id: u8,
    pub name: String,
    pub value: Option<i32>,
    pub worst: Option<i32>,
    pub threshold: Option<i32>,
    pub raw_display: String,
    pub status: HealthGrade,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SmartTelemetry {
    pub supported: bool,
    pub is_nvme: bool,
    pub overall_failing: bool,
    pub temperature_c: Option<f64>,
    pub warning_temp_c: Option<f64>,
    pub critical_temp_c: Option<f64>,
    pub percent_used: Option<u8>,
    pub available_spare: Option<u8>,
    pub spare_threshold: Option<u8>,
    pub power_on_hours: Option<u64>,
    pub power_cycles: Option<u64>,
    pub unsafe_shutdowns: Option<u64>,
    pub data_read_bytes: Option<u64>,
    pub data_written_bytes: Option<u64>,
    pub bad_sectors: Option<u64>,
    pub media_errors: Option<u64>,
    pub selftest_status: String,
    pub critical_warnings: Vec<String>,
    pub attributes: Vec<SmartAttribute>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriveInfo {
    pub udisks_drive_path: Option<String>,
    pub device: String,
    pub name: String,
    pub model: String,
    pub vendor: String,
    pub serial: String,
    pub firmware: String,
    pub size_bytes: u64,
    pub kind: DriveKind,
    pub bus: String,
    pub removable: bool,
    pub rotation_rpm: i32,
    pub smart: SmartTelemetry,
    pub health_grade: HealthGrade,
    pub health_score: Option<u8>,
    pub health_summary: String,
    pub partitions: Vec<PartitionInfo>,
}

impl DriveInfo {
    pub fn display_title(&self) -> String {
        let v = self.vendor.trim();
        let m = self.model.trim();
        match (v.is_empty(), m.is_empty()) {
            (false, false) => {
                if m.to_lowercase().starts_with(&v.to_lowercase()) {
                    m.to_string()
                } else {
                    format!("{v} {m}")
                }
            }
            (false, true) => v.to_string(),
            (true, false) => m.to_string(),
            (true, true) => self.device.clone(),
        }
    }

    pub fn mounted_paths(&self) -> Vec<String> {
        self.partitions
            .iter()
            .filter_map(|p| p.mount_point.clone())
            .collect()
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const K: f64 = 1024.0;
    const M: f64 = K * 1024.0;
    const G: f64 = M * 1024.0;
    const T: f64 = G * 1024.0;
    let b = bytes as f64;
    if b >= T {
        format!("{:.2} TB", b / T)
    } else if b >= G {
        format!("{:.1} GB", b / G)
    } else if b >= M {
        format!("{:.1} MB", b / M)
    } else if b >= K {
        format!("{:.1} KB", b / K)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_decimal_capacity(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e12 {
        format!("{:.2} TB", b / 1e12)
    } else if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_temp(temp_c: f64, fahrenheit: bool) -> String {
    if fahrenheit {
        format!("{:.0}°F", temp_c * 9.0 / 5.0 + 32.0)
    } else {
        format!("{:.0}°C", temp_c)
    }
}

pub fn format_hours(hours: u64) -> String {
    if hours >= 24 * 365 {
        let years = hours as f64 / (24.0 * 365.0);
        format!("{hours} שעות ({years:.1} שנים)")
    } else if hours >= 48 {
        let days = hours / 24;
        format!("{hours} שעות ({days} ימים)")
    } else {
        format!("{hours} שעות")
    }
}

pub fn statvfs_usage(mount_point: &str) -> Option<(u64, u64)> {
    let c_path = CString::new(mount_point).ok()?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }
    let frsize = if stat.f_frsize > 0 {
        stat.f_frsize
    } else {
        stat.f_bsize
    };
    let total = (stat.f_blocks).saturating_mul(frsize);
    let avail = (stat.f_bavail).saturating_mul(frsize);
    let free_root = (stat.f_bfree).saturating_mul(frsize);
    let used = total.saturating_sub(free_root);
    Some((used, avail))
}

/// Evaluates health grade, 0..=100 score, and human-readable Hebrew summary.
pub fn evaluate_health(smart: &SmartTelemetry) -> (HealthGrade, Option<u8>, String) {
    if !smart.supported {
        return (
            HealthGrade::Unsupported,
            None,
            "הכונן אינו מדווח נתוני S.M.A.R.T. (נפוץ בכונני USB פלאש)".to_string(),
        );
    }

    let mut score: i32 = 100;
    let mut notes: Vec<String> = Vec::new();
    let mut grade = HealthGrade::Good;

    if smart.overall_failing {
        grade = HealthGrade::Critical;
        score = score.min(20);
        notes.push("S.M.A.R.T. מדווח על כשל מתקרב!".to_string());
    }

    if !smart.critical_warnings.is_empty() {
        grade = HealthGrade::Critical;
        score = score.min(25);
        notes.push(format!(
            "אזהרות NVMe קריטיות: {}",
            smart.critical_warnings.join(", ")
        ));
    }

    if let Some(used) = smart.percent_used {
        score = score.min(100 - (used.min(100) as i32));
        if used >= 90 {
            grade = HealthGrade::Critical;
            notes.push(format!("שחיקת SSD גבוהה מאוד ({used}%)"));
        } else if used >= 75 {
            if grade == HealthGrade::Good {
                grade = HealthGrade::Warning;
            }
            notes.push(format!("שחיקת SSD מוגברת ({used}%)"));
        } else {
            notes.push(format!("שחיקה {used}%"));
        }
    }

    if let (Some(spare), Some(thresh)) = (smart.available_spare, smart.spare_threshold)
        && spare <= thresh {
            grade = HealthGrade::Critical;
            score = score.min(25);
            notes.push(format!("בלוקים חלופיים מתחת לסף ({spare}% <= {thresh}%)"));
        }

    if let Some(media_err) = smart.media_errors
        && media_err > 0 {
            grade = HealthGrade::Critical;
            score = (score - 35).max(10);
            notes.push(format!("{media_err} שגיאות מדיה"));
        }

    if let Some(bad) = smart.bad_sectors {
        if bad > 50 {
            grade = HealthGrade::Critical;
            score = score.min(30);
            notes.push(format!("{bad} סקטורים פגומים"));
        } else if bad > 0 {
            if grade == HealthGrade::Good {
                grade = HealthGrade::Warning;
            }
            score = (score - 15).max(40);
            notes.push(format!("{bad} סקטורים פגומים"));
        } else {
            notes.push("0 סקטורים פגומים".to_string());
        }
    }

    if let Some(temp) = smart.temperature_c {
        let crit = smart.critical_temp_c.unwrap_or(75.0);
        let warn = smart.warning_temp_c.unwrap_or(60.0);
        if temp >= crit {
            grade = HealthGrade::Critical;
            score = (score - 25).max(15);
            notes.push(format!("טמפרטורה קריטית ({temp:.0}°C)"));
        } else if temp >= warn {
            if grade == HealthGrade::Good {
                grade = HealthGrade::Warning;
            }
            score = (score - 10).max(50);
            notes.push(format!("טמפרטורה גבוהה ({temp:.0}°C)"));
        } else {
            notes.push(format!("טמפרטורה תקינה ({temp:.0}°C)"));
        }
    }

    let summary = if notes.is_empty() {
        "כל מדדי ה-S.M.A.R.T. תקינים".to_string()
    } else {
        notes.join("  •  ")
    };

    (grade, Some(score.clamp(0, 100) as u8), summary)
}

/// Discovers all physical drives and reads full S.M.A.R.T. via UDisks2 D-Bus
/// (zero password needed for active desktop sessions; falls back to sysfs).
pub fn discover_drives() -> Result<Vec<DriveInfo>> {
    match discover_via_udisks2() {
        Ok(drives) if !drives.is_empty() => Ok(drives),
        _ => discover_via_sysfs(),
    }
}

/// Requests UDisks2 to refresh cached S.M.A.R.T. data for a specific drive.
pub fn refresh_drive_smart(udisks_drive_path: &str, is_nvme: bool) -> Result<()> {
    let conn = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .context("Failed to connect to system D-Bus")?;
    let iface = if is_nvme {
        "org.freedesktop.UDisks2.NVMe.Controller"
    } else {
        "org.freedesktop.UDisks2.Drive.Ata"
    };
    let params = glib::Variant::tuple_from_iter([glib::VariantDict::new(None).end()]);
    conn.call_sync(
        Some("org.freedesktop.UDisks2"),
        udisks_drive_path,
        iface,
        "SmartUpdate",
        Some(&params),
        None,
        gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
        30_000,
        gio::Cancellable::NONE,
    )
    .map_err(|e| anyhow::anyhow!("SmartUpdate failed: {e}"))?;
    Ok(())
}

/// Starts a hardware S.M.A.R.T. self-test ("short" or "extended") via UDisks2.
pub fn start_smart_selftest(udisks_drive_path: &str, is_nvme: bool, kind: &str) -> Result<()> {
    let conn = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .context("Failed to connect to system D-Bus")?;
    let iface = if is_nvme {
        "org.freedesktop.UDisks2.NVMe.Controller"
    } else {
        "org.freedesktop.UDisks2.Drive.Ata"
    };
    let params =
        glib::Variant::tuple_from_iter([kind.to_variant(), glib::VariantDict::new(None).end()]);
    conn.call_sync(
        Some("org.freedesktop.UDisks2"),
        udisks_drive_path,
        iface,
        "SmartSelftestStart",
        Some(&params),
        None,
        gio::DBusCallFlags::ALLOW_INTERACTIVE_AUTHORIZATION,
        30_000,
        gio::Cancellable::NONE,
    )
    .map_err(|e| anyhow::anyhow!("SmartSelftestStart failed: {e}"))?;
    Ok(())
}

/// Exports a clean Markdown report of all discovered drives and S.M.A.R.T. metrics.
pub fn export_markdown_report(drives: &[DriveInfo], fahrenheit: bool) -> String {
    let mut out = String::new();
    out.push_str("# DriveSense — Disk Health Report\n\n");
    for d in drives {
        out.push_str(&format!(
            "## {} (`{}`)\n",
            d.display_title(),
            d.device
        ));
        out.push_str(&format!(
            "- **Type:** {} ({})  \n- **Capacity:** {}  \n- **Serial:** `{}`  \n- **Firmware:** `{}`  \n- **Health:** {} ({})\n",
            d.kind.badge(),
            d.bus,
            format_decimal_capacity(d.size_bytes),
            if d.serial.is_empty() { "N/A" } else { &d.serial },
            if d.firmware.is_empty() { "N/A" } else { &d.firmware },
            d.health_grade.label_he(),
            d.health_score
                .map(|s| format!("{s}%"))
                .unwrap_or_else(|| "N/A".to_string()),
        ));
        if let Some(t) = d.smart.temperature_c {
            out.push_str(&format!("- **Temperature:** {}\n", format_temp(t, fahrenheit)));
        }
        if let Some(h) = d.smart.power_on_hours {
            out.push_str(&format!("- **Power-On Hours:** {h}\n"));
        }
        if let Some(u) = d.smart.percent_used {
            out.push_str(&format!("- **Wear Used:** {u}%\n"));
        }
        if let Some(w) = d.smart.data_written_bytes {
            out.push_str(&format!("- **Data Written:** {}\n", format_bytes(w)));
        }
        if !d.smart.attributes.is_empty() {
            out.push_str("\n| ID | Attribute | Value | Worst | Thresh | Raw |\n|---:|---|---:|---:|---:|---|\n");
            for a in &d.smart.attributes {
                out.push_str(&format!(
                    "| `0x{:02X}` | {} | {} | {} | {} | {} |\n",
                    a.id,
                    a.name,
                    a.value.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                    a.worst.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                    a.threshold.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
                    a.raw_display,
                ));
            }
        }
        out.push('\n');
    }
    out
}

// ============================================================================
// UDisks2 D-Bus Implementation
// ============================================================================

struct RawBlock {
    device: String,
    drive_path: String,
    size: u64,
    id_type: String,
    id_label: String,
    is_partition: bool,
    mount_point: Option<String>,
}

fn discover_via_udisks2() -> Result<Vec<DriveInfo>> {
    let conn = gio::bus_get_sync(gio::BusType::System, gio::Cancellable::NONE)
        .context("Cannot connect to system D-Bus")?;

    let reply = conn
        .call_sync(
            Some("org.freedesktop.UDisks2"),
            "/org/freedesktop/UDisks2",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
            None,
            None,
            gio::DBusCallFlags::NONE,
            10_000,
            gio::Cancellable::NONE,
        )
        .context("UDisks2 GetManagedObjects failed")?;

    let objects = reply.child_value(0);
    let obj_count = objects.n_children();

    let mut blocks: Vec<RawBlock> = Vec::new();
    let mut drive_objects: Vec<(String, glib::Variant)> = Vec::new();

    for i in 0..obj_count {
        let entry = objects.child_value(i);
        let path = entry.child_value(0).get::<String>().unwrap_or_default();
        let ifaces = entry.child_value(1);

        if path.starts_with("/org/freedesktop/UDisks2/drives/") {
            drive_objects.push((path, ifaces));
        } else if path.starts_with("/org/freedesktop/UDisks2/block_devices/")
            && let Some(blk) = parse_block_object(&ifaces) {
                blocks.push(blk);
            }
    }

    let hwmon_temps = read_hwmon_nvme_temps();
    let mut drives = Vec::new();

    for (drive_path, ifaces) in drive_objects {
        let Some(drive_props_v) = lookup_iface(&ifaces, "org.freedesktop.UDisks2.Drive") else {
            continue;
        };
        let d = glib::VariantDict::new(Some(&drive_props_v));

        let size_bytes = dict_u64(&d, "Size").unwrap_or(0);
        let optical = dict_bool(&d, "Optical").unwrap_or(false);
        if optical || size_bytes < 32 * 1024 * 1024 {
            // Skip optical drives and tiny phantom virtual flash (< 32 MB)
            continue;
        }

        let model = dict_string(&d, "Model").unwrap_or_default();
        let vendor = dict_string(&d, "Vendor").unwrap_or_default();
        let serial = dict_string(&d, "Serial").unwrap_or_default();
        let firmware = dict_string(&d, "Revision").unwrap_or_default();
        let removable = dict_bool(&d, "Removable").unwrap_or(false)
            || dict_bool(&d, "MediaRemovable").unwrap_or(false);
        let bus_raw = dict_string(&d, "ConnectionBus").unwrap_or_default();
        let rotation_rpm = dict_i32(&d, "RotationRate").unwrap_or(-1);

        // Find matching root block device + partitions
        let mut root_dev = String::new();
        let mut partitions = Vec::new();
        for blk in &blocks {
            if blk.drive_path != drive_path {
                continue;
            }
            if !blk.is_partition && root_dev.is_empty() {
                root_dev = blk.device.clone();
            }
            if blk.is_partition || blk.mount_point.is_some() || !blk.id_type.is_empty() {
                let usage = blk.mount_point.as_deref().and_then(statvfs_usage);
                partitions.push(PartitionInfo {
                    device: blk.device.clone(),
                    label: blk.id_label.clone(),
                    fstype: blk.id_type.clone(),
                    size_bytes: blk.size,
                    mount_point: blk.mount_point.clone(),
                    used_bytes: usage.map(|u| u.0),
                    free_bytes: usage.map(|u| u.1),
                });
            }
        }
        partitions.sort_by(|a, b| a.device.cmp(&b.device));

        if root_dev.is_empty() {
            continue;
        }
        let name = root_dev
            .rsplit('/')
            .next()
            .unwrap_or(&root_dev)
            .to_string();

        let has_nvme = lookup_iface(&ifaces, "org.freedesktop.UDisks2.NVMe.Controller").is_some();
        let has_ata = lookup_iface(&ifaces, "org.freedesktop.UDisks2.Drive.Ata").is_some();

        let kind = if has_nvme || name.starts_with("nvme") {
            DriveKind::Nvme
        } else if name.starts_with("mmcblk") {
            DriveKind::SdCard
        } else if bus_raw == "usb" || removable {
            DriveKind::Usb
        } else if rotation_rpm == 0 {
            DriveKind::Ssd
        } else if rotation_rpm > 0 {
            DriveKind::Hdd
        } else if read_sysfs_rotational(&name) == Some(false) {
            DriveKind::Ssd
        } else if read_sysfs_rotational(&name) == Some(true) {
            DriveKind::Hdd
        } else {
            DriveKind::Unknown
        };

        let bus = if has_nvme {
            "PCIe / NVMe".to_string()
        } else if !bus_raw.is_empty() {
            bus_raw.to_uppercase()
        } else if has_ata {
            "SATA / ATA".to_string()
        } else {
            "Block".to_string()
        };

        let mut smart = if let Some(nvme_v) =
            lookup_iface(&ifaces, "org.freedesktop.UDisks2.NVMe.Controller")
        {
            read_nvme_smart(&conn, &drive_path, &nvme_v)
        } else if let Some(ata_v) = lookup_iface(&ifaces, "org.freedesktop.UDisks2.Drive.Ata") {
            read_ata_smart(&conn, &drive_path, &ata_v)
        } else {
            SmartTelemetry::default()
        };

        // Supplement NVMe temperature from sysfs hwmon if UDisks2 cache lacked one
        if smart.temperature_c.is_none() && name.starts_with("nvme") {
            let ctrl_prefix = name.split('n').next().unwrap_or(&name);
            if let Some(&t) = hwmon_temps.get(ctrl_prefix) {
                smart.temperature_c = Some(t);
            }
        }

        let (health_grade, health_score, health_summary) = evaluate_health(&smart);

        drives.push(DriveInfo {
            udisks_drive_path: Some(drive_path),
            device: root_dev,
            name,
            model,
            vendor,
            serial,
            firmware,
            size_bytes,
            kind,
            bus,
            removable,
            rotation_rpm,
            smart,
            health_grade,
            health_score,
            health_summary,
            partitions,
        });
    }

    // Sort: NVMe/internal SSD/HDD first, then USB/removable
    drives.sort_by(|a, b| {
        a.removable
            .cmp(&b.removable)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(drives)
}

fn read_nvme_smart(
    conn: &gio::DBusConnection,
    drive_path: &str,
    nvme_props_v: &glib::Variant,
) -> SmartTelemetry {
    let nd = glib::VariantDict::new(Some(nvme_props_v));
    let mut t = SmartTelemetry {
        supported: true,
        is_nvme: true,
        power_on_hours: dict_u64(&nd, "SmartPowerOnHours"),
        selftest_status: dict_string(&nd, "SmartSelftestStatus").unwrap_or_default(),
        critical_warnings: dict_string_vec(&nd, "SmartCriticalWarning"),
        ..Default::default()
    };

    if let Some(kelvin) = dict_f64(&nd, "SmartTemperature")
        && kelvin > 200.0 && kelvin < 450.0 {
            t.temperature_c = Some(kelvin - 273.15);
        }

    // Fetch rich NVMe SMART log via SmartGetAttributes({})
    let params = glib::Variant::tuple_from_iter([glib::VariantDict::new(None).end()]);
    if let Ok(reply) = conn.call_sync(
        Some("org.freedesktop.UDisks2"),
        drive_path,
        "org.freedesktop.UDisks2.NVMe.Controller",
        "SmartGetAttributes",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        5_000,
        gio::Cancellable::NONE,
    ) {
        let attr_map = reply.child_value(0);
        let ad = glib::VariantDict::new(Some(&attr_map));

        t.available_spare = dict_u64(&ad, "avail_spare").map(|v| v.min(100) as u8);
        t.spare_threshold = dict_u64(&ad, "spare_thresh").map(|v| v.min(100) as u8);
        t.percent_used = dict_u64(&ad, "percent_used").map(|v| v.min(100) as u8);
        t.data_read_bytes = dict_u64(&ad, "total_data_read");
        t.data_written_bytes = dict_u64(&ad, "total_data_written");
        t.power_cycles = dict_u64(&ad, "power_cycles");
        t.unsafe_shutdowns = dict_u64(&ad, "unsafe_shutdowns");
        t.media_errors = dict_u64(&ad, "media_errors");

        if let Some(wc) = dict_f64(&ad, "wctemp")
            && wc > 200.0 && wc < 450.0 {
                t.warning_temp_c = Some(wc - 273.15);
            }
        if let Some(cc) = dict_f64(&ad, "cctemp")
            && cc > 200.0 && cc < 450.0 {
                t.critical_temp_c = Some(cc - 273.15);
            }

        // Populate structured NVMe attributes table
        let mut attrs = Vec::new();
        if let Some(pu) = t.percent_used {
            let st = if pu >= 90 {
                HealthGrade::Critical
            } else if pu >= 75 {
                HealthGrade::Warning
            } else {
                HealthGrade::Good
            };
            attrs.push(SmartAttribute {
                id: 0x05,
                name: "Percentage Used (שחיקה)".into(),
                value: Some(100 - pu as i32),
                worst: None,
                threshold: Some(10),
                raw_display: format!("{pu}%"),
                status: st,
            });
        }
        if let Some(sp) = t.available_spare {
            let thr = t.spare_threshold.unwrap_or(10);
            attrs.push(SmartAttribute {
                id: 0x03,
                name: "Available Spare (בלוקים חלופיים)".into(),
                value: Some(sp as i32),
                worst: None,
                threshold: Some(thr as i32),
                raw_display: format!("{sp}% (סף {thr}%)"),
                status: if sp <= thr {
                    HealthGrade::Critical
                } else {
                    HealthGrade::Good
                },
            });
        }
        if let Some(tc) = t.temperature_c {
            let st = if tc >= t.critical_temp_c.unwrap_or(75.0) {
                HealthGrade::Critical
            } else if tc >= t.warning_temp_c.unwrap_or(60.0) {
                HealthGrade::Warning
            } else {
                HealthGrade::Good
            };
            attrs.push(SmartAttribute {
                id: 0x02,
                name: "Composite Temperature (טמפרטורה)".into(),
                value: None,
                worst: None,
                threshold: t.warning_temp_c.map(|w| w.round() as i32),
                raw_display: format!("{tc:.1}°C"),
                status: st,
            });
        }
        if let Some(dr) = t.data_read_bytes {
            attrs.push(SmartAttribute {
                id: 0x06,
                name: "Data Units Read (סה״כ קריאה)".into(),
                value: None,
                worst: None,
                threshold: None,
                raw_display: format_bytes(dr),
                status: HealthGrade::Good,
            });
        }
        if let Some(dw) = t.data_written_bytes {
            attrs.push(SmartAttribute {
                id: 0x07,
                name: "Data Units Written (סה״כ כתיבה / TBW)".into(),
                value: None,
                worst: None,
                threshold: None,
                raw_display: format_bytes(dw),
                status: HealthGrade::Good,
            });
        }
        if let Some(h) = t.power_on_hours {
            attrs.push(SmartAttribute {
                id: 0x0C,
                name: "Power On Hours (שעות פעולה)".into(),
                value: None,
                worst: None,
                threshold: None,
                raw_display: format!("{h} h"),
                status: HealthGrade::Good,
            });
        }
        if let Some(pc) = t.power_cycles {
            attrs.push(SmartAttribute {
                id: 0x0B,
                name: "Power Cycles (מחזורי הפעלה)".into(),
                value: None,
                worst: None,
                threshold: None,
                raw_display: format!("{pc}"),
                status: HealthGrade::Good,
            });
        }
        if let Some(us) = t.unsafe_shutdowns {
            attrs.push(SmartAttribute {
                id: 0x0D,
                name: "Unsafe Shutdowns (כיבויים לא בטוחים)".into(),
                value: None,
                worst: None,
                threshold: None,
                raw_display: format!("{us}"),
                status: HealthGrade::Good,
            });
        }
        if let Some(me) = t.media_errors {
            attrs.push(SmartAttribute {
                id: 0x0E,
                name: "Media & Integrity Errors (שגיאות מדיה)".into(),
                value: None,
                worst: None,
                threshold: Some(0),
                raw_display: format!("{me}"),
                status: if me > 0 {
                    HealthGrade::Critical
                } else {
                    HealthGrade::Good
                },
            });
        }
        if let Some(errs) = dict_u64(&ad, "num_err_log_entries") {
            attrs.push(SmartAttribute {
                id: 0x0F,
                name: "Error Log Entries (רשומות יומן שגיאות)".into(),
                value: None,
                worst: None,
                threshold: None,
                raw_display: format!("{errs}"),
                status: HealthGrade::Good,
            });
        }
        t.attributes = attrs;
    }

    t
}

fn read_ata_smart(
    conn: &gio::DBusConnection,
    drive_path: &str,
    ata_props_v: &glib::Variant,
) -> SmartTelemetry {
    let ad = glib::VariantDict::new(Some(ata_props_v));
    let supported = dict_bool(&ad, "SmartSupported").unwrap_or(false)
        && dict_bool(&ad, "SmartEnabled").unwrap_or(false);

    if !supported {
        return SmartTelemetry::default();
    }

    let mut t = SmartTelemetry {
        supported: true,
        is_nvme: false,
        overall_failing: dict_bool(&ad, "SmartFailing").unwrap_or(false),
        power_on_hours: dict_u64(&ad, "SmartPowerOnSeconds").map(|s| s / 3600),
        bad_sectors: dict_i64(&ad, "SmartNumBadSectors")
            .filter(|&v| v >= 0)
            .map(|v| v as u64),
        selftest_status: dict_string(&ad, "SmartSelftestStatus").unwrap_or_default(),
        ..Default::default()
    };

    if let Some(kelvin) = dict_f64(&ad, "SmartTemperature")
        && kelvin > 200.0 && kelvin < 450.0 {
            t.temperature_c = Some(kelvin - 273.15);
        }

    let params = glib::Variant::tuple_from_iter([glib::VariantDict::new(None).end()]);
    if let Ok(reply) = conn.call_sync(
        Some("org.freedesktop.UDisks2"),
        drive_path,
        "org.freedesktop.UDisks2.Drive.Ata",
        "SmartGetAttributes",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        5_000,
        gio::Cancellable::NONE,
    ) {
        let list = reply.child_value(0);
        let n = list.n_children();
        let mut attrs = Vec::with_capacity(n);

        for i in 0..n {
            let item = list.child_value(i);
            if item.n_children() < 8 {
                continue;
            }
            let id = item.child_value(0).get::<u8>().unwrap_or(0);
            let name = item.child_value(1).get::<String>().unwrap_or_default();
            let value = item.child_value(3).get::<i32>().unwrap_or(0);
            let worst = item.child_value(4).get::<i32>().unwrap_or(0);
            let threshold = item.child_value(5).get::<i32>().unwrap_or(0);
            let pretty = item.child_value(6).get::<i64>().unwrap_or(0);
            let pretty_unit = item.child_value(7).get::<i32>().unwrap_or(0);

            if id == 0x0C && pretty >= 0 {
                t.power_cycles = Some(pretty as u64);
            }

            let raw_display = format_ata_pretty(pretty, pretty_unit);
            let critical_id = matches!(id, 0x05 | 0xC5 | 0xC6 | 0xBB);
            let status = if threshold > 0 && value <= threshold {
                HealthGrade::Critical
            } else if critical_id && pretty > 0 {
                HealthGrade::Warning
            } else {
                HealthGrade::Good
            };

            attrs.push(SmartAttribute {
                id,
                name,
                value: Some(value),
                worst: Some(worst),
                threshold: Some(threshold),
                raw_display,
                status,
            });
        }
        attrs.sort_by_key(|a| a.id);
        t.attributes = attrs;
    }

    t
}

pub fn format_ata_pretty(pretty: i64, unit: i32) -> String {
    match unit {
        1 => format!("{pretty}"),
        2 => {
            // Milliseconds
            if pretty >= 3_600_000 {
                format!("{} h", pretty / 3_600_000)
            } else if pretty >= 1_000 {
                format!("{:.1} s", pretty as f64 / 1000.0)
            } else {
                format!("{pretty} ms")
            }
        }
        3 => format!("{pretty} sectors"),
        4 => {
            // Millikelvin
            let c = (pretty as f64 / 1000.0) - 273.15;
            format!("{c:.1}°C")
        }
        _ => format!("{pretty}"),
    }
}

fn parse_block_object(ifaces: &glib::Variant) -> Option<RawBlock> {
    let blk_v = lookup_iface(ifaces, "org.freedesktop.UDisks2.Block")?;
    let bd = glib::VariantDict::new(Some(&blk_v));

    let device = dict_cstr(&bd, "PreferredDevice").or_else(|| dict_cstr(&bd, "Device"))?;
    let drive_path = dict_string(&bd, "Drive").unwrap_or_default();
    if drive_path.is_empty() || drive_path == "/" {
        return None;
    }
    let size = dict_u64(&bd, "Size").unwrap_or(0);
    let id_type = dict_string(&bd, "IdType").unwrap_or_default();
    let id_label = dict_string(&bd, "IdLabel").unwrap_or_default();
    let is_partition = lookup_iface(ifaces, "org.freedesktop.UDisks2.Partition").is_some();

    let mount_point = lookup_iface(ifaces, "org.freedesktop.UDisks2.Filesystem").and_then(|fs_v| {
        let fd = glib::VariantDict::new(Some(&fs_v));
        let val = fd.lookup_value("MountPoints", None)?;
        if val.n_children() == 0 {
            return None;
        }
        let first = val.child_value(0);
        bytes_variant_to_string(&first)
    });

    Some(RawBlock {
        device,
        drive_path,
        size,
        id_type,
        id_label,
        is_partition,
        mount_point,
    })
}

fn lookup_iface(ifaces: &glib::Variant, name: &str) -> Option<glib::Variant> {
    let n = ifaces.n_children();
    for i in 0..n {
        let kv = ifaces.child_value(i);
        if kv.child_value(0).get::<String>().as_deref() == Some(name) {
            return Some(kv.child_value(1));
        }
    }
    None
}

fn dict_string(d: &glib::VariantDict, key: &str) -> Option<String> {
    let v = d.lookup_value(key, None)?;
    v.get::<String>().or_else(|| v.str().map(|s| s.to_string()))
}

fn dict_string_vec(d: &glib::VariantDict, key: &str) -> Vec<String> {
    let Some(v) = d.lookup_value(key, None) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for i in 0..v.n_children() {
        if let Some(s) = v.child_value(i).get::<String>()
            && !s.is_empty() {
                out.push(s);
            }
    }
    out
}

fn dict_cstr(d: &glib::VariantDict, key: &str) -> Option<String> {
    let v = d.lookup_value(key, None)?;
    bytes_variant_to_string(&v)
}

fn bytes_variant_to_string(v: &glib::Variant) -> Option<String> {
    let bytes = v.get::<Vec<u8>>()?;
    let trimmed = match bytes.iter().position(|&b| b == 0) {
        Some(pos) => &bytes[..pos],
        None => &bytes[..],
    };
    let s = String::from_utf8_lossy(trimmed).trim().to_string();
    if s.is_empty() { None } else { Some(s) }
}

fn dict_bool(d: &glib::VariantDict, key: &str) -> Option<bool> {
    d.lookup_value(key, None)?.get::<bool>()
}

fn dict_i32(d: &glib::VariantDict, key: &str) -> Option<i32> {
    let v = d.lookup_value(key, None)?;
    v.get::<i32>()
        .or_else(|| v.get::<i16>().map(i32::from))
        .or_else(|| v.get::<u16>().map(i32::from))
}

fn dict_i64(d: &glib::VariantDict, key: &str) -> Option<i64> {
    let v = d.lookup_value(key, None)?;
    v.get::<i64>()
        .or_else(|| v.get::<i32>().map(i64::from))
        .or_else(|| v.get::<u64>().map(|x| x as i64))
}

fn dict_u64(d: &glib::VariantDict, key: &str) -> Option<u64> {
    let v = d.lookup_value(key, None)?;
    v.get::<u64>()
        .or_else(|| v.get::<u32>().map(u64::from))
        .or_else(|| v.get::<u16>().map(u64::from))
        .or_else(|| v.get::<u8>().map(u64::from))
        .or_else(|| v.get::<i64>().filter(|&x| x >= 0).map(|x| x as u64))
        .or_else(|| v.get::<i32>().filter(|&x| x >= 0).map(|x| x as u64))
}

fn dict_f64(d: &glib::VariantDict, key: &str) -> Option<f64> {
    let v = d.lookup_value(key, None)?;
    v.get::<f64>()
        .or_else(|| v.get::<u16>().map(f64::from))
        .or_else(|| v.get::<u32>().map(f64::from))
        .or_else(|| v.get::<u64>().map(|x| x as f64))
        .or_else(|| v.get::<i32>().map(f64::from))
}

fn read_sysfs_rotational(name: &str) -> Option<bool> {
    let raw = fs::read_to_string(format!("/sys/block/{name}/queue/rotational")).ok()?;
    match raw.trim() {
        "0" => Some(false),
        "1" => Some(true),
        _ => None,
    }
}

fn read_hwmon_nvme_temps() -> HashMap<String, f64> {
    let mut map = HashMap::new();
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return map;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let name = fs::read_to_string(p.join("name"))
            .unwrap_or_default()
            .trim()
            .to_string();
        if name != "nvme" {
            continue;
        }
        let Ok(milli_c) = fs::read_to_string(p.join("temp1_input"))
            .unwrap_or_default()
            .trim()
            .parse::<f64>()
        else {
            continue;
        };
        if let Ok(target) = fs::canonicalize(p.join("device"))
            && let Some(ctrl) = target.file_name().and_then(|s| s.to_str()) {
                map.insert(ctrl.to_string(), milli_c / 1000.0);
            }
    }
    map
}

// ============================================================================
// Pure Sysfs Fallback (if UDisks2 daemon is unavailable)
// ============================================================================

fn discover_via_sysfs() -> Result<Vec<DriveInfo>> {
    let mut drives = Vec::new();
    let sys_block = PathBuf::from("/sys/block");
    if !sys_block.exists() {
        bail!("Cannot access /sys/block");
    }
    let hwmon_temps = read_hwmon_nvme_temps();
    let mounts = parse_proc_mounts();

    for entry in fs::read_dir(&sys_block)?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("nvme") && !name.starts_with("sd") && !name.starts_with("mmcblk") {
            continue;
        }
        if name.contains("boot") || name.contains("rpmb") {
            continue;
        }
        let p = entry.path();
        let sectors: u64 = fs::read_to_string(p.join("size"))
            .unwrap_or_default()
            .trim()
            .parse()
            .unwrap_or(0);
        let size_bytes = sectors.saturating_mul(512);
        if size_bytes < 32 * 1024 * 1024 {
            continue;
        }

        let removable = fs::read_to_string(p.join("removable"))
            .unwrap_or_default()
            .trim()
            == "1";
        let rota = read_sysfs_rotational(&name);
        let model = fs::read_to_string(p.join("device/model"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let vendor = fs::read_to_string(p.join("device/vendor"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let serial = fs::read_to_string(p.join("device/serial"))
            .unwrap_or_default()
            .trim()
            .to_string();
        let firmware = fs::read_to_string(p.join("device/firmware_rev"))
            .unwrap_or_default()
            .trim()
            .to_string();

        let kind = if name.starts_with("nvme") {
            DriveKind::Nvme
        } else if name.starts_with("mmcblk") {
            DriveKind::SdCard
        } else if removable {
            DriveKind::Usb
        } else if rota == Some(false) {
            DriveKind::Ssd
        } else {
            DriveKind::Hdd
        };

        let mut smart = SmartTelemetry::default();
        if name.starts_with("nvme") {
            let ctrl = name.split('n').next().unwrap_or(&name);
            if let Some(&t) = hwmon_temps.get(ctrl) {
                smart.temperature_c = Some(t);
            }
        }

        let device = format!("/dev/{name}");
        let mut partitions = Vec::new();
        for (mdev, mpoint, fstype) in &mounts {
            if mdev == &device || mdev.starts_with(&device) {
                let usage = statvfs_usage(mpoint);
                partitions.push(PartitionInfo {
                    device: mdev.clone(),
                    label: String::new(),
                    fstype: fstype.clone(),
                    size_bytes: usage.map(|u| u.0 + u.1).unwrap_or(0),
                    mount_point: Some(mpoint.clone()),
                    used_bytes: usage.map(|u| u.0),
                    free_bytes: usage.map(|u| u.1),
                });
            }
        }

        let (health_grade, health_score, health_summary) = evaluate_health(&smart);
        drives.push(DriveInfo {
            udisks_drive_path: None,
            device,
            name,
            model,
            vendor,
            serial,
            firmware,
            size_bytes,
            kind,
            bus: if kind == DriveKind::Nvme {
                "PCIe / NVMe".into()
            } else if removable {
                "USB".into()
            } else {
                "SATA".into()
            },
            removable,
            rotation_rpm: if rota == Some(false) { 0 } else { -1 },
            smart,
            health_grade,
            health_score,
            health_summary,
            partitions,
        });
    }

    drives.sort_by(|a, b| a.removable.cmp(&b.removable).then(a.name.cmp(&b.name)));
    Ok(drives)
}

fn parse_proc_mounts() -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let Ok(raw) = fs::read_to_string("/proc/mounts") else {
        return out;
    };
    for line in raw.lines() {
        let mut parts = line.split_whitespace();
        let (Some(dev), Some(mp), Some(fs_type)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if dev.starts_with("/dev/") {
            let unescaped = mp.replace("\\040", " ");
            out.push((dev.to_string(), unescaped, fs_type.to_string()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_evaluation_scores_nvme_and_ata() {
        let healthy_nvme = SmartTelemetry {
            supported: true,
            is_nvme: true,
            temperature_c: Some(42.0),
            percent_used: Some(3),
            available_spare: Some(100),
            spare_threshold: Some(10),
            media_errors: Some(0),
            ..Default::default()
        };
        let (grade, score, _) = evaluate_health(&healthy_nvme);
        assert_eq!(grade, HealthGrade::Good);
        assert_eq!(score, Some(97));

        let failing_ata = SmartTelemetry {
            supported: true,
            bad_sectors: Some(120),
            temperature_c: Some(45.0),
            ..Default::default()
        };
        let (grade2, score2, _) = evaluate_health(&failing_ata);
        assert_eq!(grade2, HealthGrade::Critical);
        assert!(score2.unwrap() <= 30);
    }

    #[test]
    fn formats_ata_pretty_units() {
        assert_eq!(format_ata_pretty(148_773_600_000, 2), "41326 h");
        assert_eq!(format_ata_pretty(303_150, 4), "30.0°C");
        assert_eq!(format_ata_pretty(12, 3), "12 sectors");
    }
}
