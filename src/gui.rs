// ============================================================================
// gui.rs — DriveSense Modern GTK 4 + libadwaita 4-Tab Studio Interface
// ============================================================================

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use adw::prelude::*;
use gtk::gdk;
use gtk::gio;
use gtk::glib;

use crate::bench::{self, BenchProgress, BenchResult};
use crate::config::DriveSenseConfig;
use crate::smart::{self, DriveInfo, HealthGrade};
use crate::themes::{ALL_THEMES, StudioTheme};
use crate::treemap::{self, Rect, ScanProgress, ScanResult, TreemapTile};
use crate::usb_verify::{self, VerifyProgress, VerifyReport, VerifyScope};

const APP_ID: &str = "io.github.shaykadosh.DriveSense";

const TILE_PALETTE: &[(f64, f64, f64)] = &[
    (0.21, 0.52, 0.89), // Blue
    (0.18, 0.69, 0.50), // Emerald
    (0.90, 0.50, 0.16), // Amber
    (0.58, 0.36, 0.86), // Purple
    (0.86, 0.30, 0.42), // Rose
    (0.13, 0.64, 0.72), // Teal
    (0.38, 0.46, 0.85), // Indigo
    (0.78, 0.62, 0.14), // Ochre
    (0.35, 0.67, 0.30), // Green
    (0.76, 0.34, 0.66), // Orchid
    (0.26, 0.60, 0.82), // Sky
    (0.82, 0.38, 0.25), // Terracotta
];

enum UiEvent {
    DrivesLoaded(Result<Vec<DriveInfo>, String>),
    SmartActionDone(Result<String, String>),
    ScanTick(ScanProgress),
    ScanDone(Result<ScanResult, String>),
    BenchTick(BenchProgress),
    BenchDone(Result<BenchResult, String>),
    VerifyTick(VerifyProgress),
    VerifyDone(Result<VerifyReport, String>),
}

struct AppState {
    cfg: DriveSenseConfig,
    css_provider: gtk::CssProvider,
    window: adw::ApplicationWindow,
    toast_overlay: adw::ToastOverlay,
    view_stack: adw::ViewStack,
    header_temp_pill: gtk::Label,

    // Tab 1: Health / S.M.A.R.T.
    drives: Vec<DriveInfo>,
    selected_drive_idx: usize,
    drive_list: gtk::ListBox,
    smart_detail_box: gtk::Box,
    smart_filter_query: String,

    // Tab 2: Disk Space Treemap
    scan_target: PathBuf,
    scan_mount_paths: Vec<PathBuf>,
    scan_mount_combo: gtk::DropDown,
    scan_path_label: gtk::Label,
    btn_scan: gtk::Button,
    scan_progress_bar: gtk::ProgressBar,
    scan_status_label: gtk::Label,
    treemap_area: gtk::DrawingArea,
    treemap_hover_label: gtk::Label,
    btn_up_dir: gtk::Button,
    btn_open_dir: gtk::Button,
    treemap_items_list: gtk::ListBox,
    scan_result: Option<ScanResult>,
    current_view_dir: Option<PathBuf>,
    current_tiles: Vec<TreemapTile>,
    hovered_tile_idx: Option<usize>,
    is_scanning: bool,
    scan_cancel: Option<Arc<AtomicBool>>,

    // Tab 3: Benchmark
    bench_target: PathBuf,
    bench_mount_paths: Vec<PathBuf>,
    bench_mount_combo: gtk::DropDown,
    bench_size_combo: gtk::DropDown,
    btn_bench: gtk::Button,
    bench_progress: gtk::ProgressBar,
    bench_status: gtk::Label,
    lbl_seq_read: gtk::Label,
    bar_seq_read: gtk::ProgressBar,
    lbl_seq_write: gtk::Label,
    bar_seq_write: gtk::ProgressBar,
    lbl_rnd_read: gtk::Label,
    lbl_rnd_read_iops: gtk::Label,
    bar_rnd_read: gtk::ProgressBar,
    lbl_rnd_write: gtk::Label,
    lbl_rnd_write_iops: gtk::Label,
    bar_rnd_write: gtk::ProgressBar,
    bench_history_list: gtk::ListBox,
    bench_history: Vec<BenchResult>,
    is_benchmarking: bool,
    bench_cancel: Option<Arc<AtomicBool>>,

    // Tab 4: USB Verifier
    verify_target: Option<PathBuf>,
    verify_mount_paths: Vec<PathBuf>,
    verify_mount_combo: gtk::DropDown,
    verify_scope_combo: gtk::DropDown,
    verify_target_label: gtk::Label,
    btn_verify: gtk::Button,
    verify_progress: gtk::ProgressBar,
    verify_phase: gtk::Label,
    verify_pill_speed: gtk::Label,
    verify_pill_xfer: gtk::Label,
    verify_pill_bad: gtk::Label,
    verify_verdict_box: gtk::Box,
    is_verifying: bool,
    verify_cancel: Option<Arc<AtomicBool>>,

    ui_tx: async_channel::Sender<UiEvent>,
}

pub fn run_gui() {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run_with_args::<&str>(&[]);
}

fn build_ui(app: &adw::Application) {
    let cfg = DriveSenseConfig::load();
    let theme = StudioTheme::by_index(cfg.theme_index);
    theme.apply_adwaita();

    let css_provider = gtk::CssProvider::new();
    css_provider.load_from_string(&theme.to_gtk_css());
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("DriveSense — Disk Health, Treemap & USB Verifier")
        .default_width(1140)
        .default_height(760)
        .width_request(760)
        .height_request(560)
        .build();
    window.add_css_class("ds-win");

    // ── HeaderBar + ViewSwitcher + Hamburger Menu ──────────────────────────
    let view_stack = adw::ViewStack::new();
    let view_switcher = adw::ViewSwitcher::builder()
        .stack(&view_stack)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();

    let header = adw::HeaderBar::new();
    header.add_css_class("ds-header");
    header.set_title_widget(Some(&view_switcher));

    let btn_rescan = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text("רענן רשימת דיסקים ונתוני S.M.A.R.T.")
        .build();
    header.pack_start(&btn_rescan);

    let header_temp_pill = gtk::Label::new(Some("🌡️ --°C"));
    header_temp_pill.add_css_class("ds-pill");
    header_temp_pill.set_tooltip_text(Some("טמפרטורת הדיסק החם ביותר"));
    header.pack_start(&header_temp_pill);

    // Three-line Hamburger Menu (12 Studio Themes + Tools + About)
    let main_menu = gio::Menu::new();
    let themes_menu = gio::Menu::new();
    for (idx, t) in ALL_THEMES.iter().enumerate() {
        themes_menu.append(Some(t.name), Some(&format!("win.theme::{idx}")));
    }
    main_menu.append_submenu(Some("Themes / ערכות צבעים"), &themes_menu);

    let sec_tools = gio::Menu::new();
    sec_tools.append(Some("Toggle °C / °F (יחידות טמפרטורה)"), Some("win.toggle_temp"));
    sec_tools.append(Some("Export Health Report (.md)..."), Some("win.export_report"));
    main_menu.append_section(None, &sec_tools);

    let sec_about = gio::Menu::new();
    sec_about.append(Some("About Developer / אודות המפתח"), Some("win.about"));
    main_menu.append_section(None, &sec_about);

    let menu_btn = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&main_menu)
        .tooltip_text("תפריט (ערכות צבע, דוח, אודות)")
        .build();
    header.pack_end(&menu_btn);

    // ═══════════════════════ TAB 1: DISK HEALTH (S.M.A.R.T.) ═══════════════
    let health_root = gtk::Box::new(gtk::Orientation::Horizontal, 0);

    let sidebar_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    sidebar_box.set_width_request(280);
    sidebar_box.add_css_class("ds-sidebar");
    sidebar_box.set_margin_top(0);

    let side_hdr = gtk::Label::new(Some("כוננים מחוברים"));
    side_hdr.set_halign(gtk::Align::Start);
    side_hdr.add_css_class("ds-section-title");
    side_hdr.set_margin_top(14);
    side_hdr.set_margin_start(14);
    side_hdr.set_margin_end(14);
    sidebar_box.append(&side_hdr);

    let drive_list = gtk::ListBox::new();
    drive_list.set_selection_mode(gtk::SelectionMode::Single);
    drive_list.add_css_class("navigation-sidebar");
    let side_scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&drive_list)
        .build();
    sidebar_box.append(&side_scroll);

    let smart_detail_box = gtk::Box::new(gtk::Orientation::Vertical, 14);
    smart_detail_box.set_margin_top(16);
    smart_detail_box.set_margin_bottom(24);
    smart_detail_box.set_margin_start(20);
    smart_detail_box.set_margin_end(20);

    let smart_scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&smart_detail_box)
        .build();

    health_root.append(&sidebar_box);
    health_root.append(&smart_scroll);

    view_stack.add_titled_with_icon(
        &health_root,
        Some("health"),
        "בריאות דיסקים",
        "drive-harddisk-symbolic",
    );

    // ═══════════════════════ TAB 2: DISK SPACE TREEMAP ═════════════════════
    let default_scan_dir = cfg
        .last_scan_dir
        .clone()
        .filter(|p| p.is_dir())
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("/"));

    let treemap_root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    treemap_root.set_margin_top(12);
    treemap_root.set_margin_bottom(12);
    treemap_root.set_margin_start(16);
    treemap_root.set_margin_end(16);

    let tm_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let scan_mount_combo = gtk::DropDown::from_strings(&["תיקיית הבית"]);
    scan_mount_combo.set_valign(gtk::Align::Center);
    let btn_pick_scan = gtk::Button::builder()
        .label("בחר תיקייה...")
        .valign(gtk::Align::Center)
        .build();
    let btn_scan = gtk::Button::builder()
        .label("🔍 סרוק נפח")
        .valign(gtk::Align::Center)
        .build();
    btn_scan.add_css_class("suggested-action");

    let scan_path_label = gtk::Label::new(Some(&default_scan_dir.display().to_string()));
    scan_path_label.set_hexpand(true);
    scan_path_label.set_halign(gtk::Align::Start);
    scan_path_label.set_ellipsize(gtk::pango::EllipsizeMode::Start);
    scan_path_label.add_css_class("ds-mono");
    scan_path_label.add_css_class("ds-muted");

    let btn_up_dir = gtk::Button::builder()
        .icon_name("go-up-symbolic")
        .tooltip_text("חזור לתיקיית האב")
        .sensitive(false)
        .build();
    let btn_open_dir = gtk::Button::builder()
        .icon_name("folder-open-symbolic")
        .tooltip_text("פתח תיקייה בסייר הקבצים")
        .sensitive(false)
        .build();

    tm_controls.append(&scan_mount_combo);
    tm_controls.append(&btn_pick_scan);
    tm_controls.append(&btn_scan);
    tm_controls.append(&scan_path_label);
    tm_controls.append(&btn_up_dir);
    tm_controls.append(&btn_open_dir);
    treemap_root.append(&tm_controls);

    let scan_prog_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let scan_progress_bar = gtk::ProgressBar::new();
    scan_progress_bar.set_hexpand(true);
    scan_progress_bar.set_valign(gtk::Align::Center);
    let scan_status_label = gtk::Label::new(Some("בחר כונן או תיקייה ולחץ על ״סרוק נפח״"));
    scan_status_label.add_css_class("ds-muted");
    scan_prog_row.append(&scan_progress_bar);
    scan_prog_row.append(&scan_status_label);
    treemap_root.append(&scan_prog_row);

    let treemap_area = gtk::DrawingArea::new();
    treemap_area.set_hexpand(true);
    treemap_area.set_vexpand(true);
    treemap_area.set_content_height(310);
    treemap_area.add_css_class("ds-treemap-frame");
    treemap_root.append(&treemap_area);

    let treemap_hover_label = gtk::Label::new(Some(
        "עבור עם העכבר מעל בלוק כדי לראות פרטים • לחץ על תיקייה כדי להיכנס פנימה",
    ));
    treemap_hover_label.set_halign(gtk::Align::Start);
    treemap_hover_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
    treemap_hover_label.add_css_class("ds-pill");
    treemap_root.append(&treemap_hover_label);

    let treemap_items_list = gtk::ListBox::new();
    treemap_items_list.set_selection_mode(gtk::SelectionMode::None);
    treemap_items_list.add_css_class("boxed-list");
    let tm_list_scroll = gtk::ScrolledWindow::builder()
        .height_request(175)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&treemap_items_list)
        .build();
    treemap_root.append(&tm_list_scroll);

    view_stack.add_titled_with_icon(
        &treemap_root,
        Some("treemap"),
        "מפת נפח",
        "view-grid-symbolic",
    );

    // ═══════════════════════ TAB 3: STORAGE BENCHMARK ══════════════════════
    let bench_target_init = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
    let bench_inner = gtk::Box::new(gtk::Orientation::Vertical, 16);
    bench_inner.set_margin_top(18);
    bench_inner.set_margin_bottom(24);
    bench_inner.set_margin_start(20);
    bench_inner.set_margin_end(20);

    let bench_top_card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    bench_top_card.add_css_class("ds-card");

    let bench_hdr = gtk::Label::new(Some("בנצ׳מרק מהירות אחסון (לא הרסני — Cache-Evicted)"));
    bench_hdr.set_halign(gtk::Align::Start);
    bench_hdr.add_css_class("ds-section-title");
    bench_top_card.append(&bench_hdr);

    let bench_ctrl_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let bench_mount_combo = gtk::DropDown::from_strings(&["תיקיית הבית"]);
    bench_mount_combo.set_hexpand(true);
    let btn_pick_bench = gtk::Button::with_label("בחר תיקייה...");
    let bench_size_combo =
        gtk::DropDown::from_strings(&["64 MB (מהיר)", "256 MB (מומלץ)", "512 MB", "1024 MB"]);
    bench_size_combo.set_selected(match cfg.bench_size_mb {
        64 => 0,
        512 => 2,
        1024 => 3,
        _ => 1,
    });
    let btn_bench = gtk::Button::with_label("⚡ הרץ בנצ׳מרק");
    btn_bench.add_css_class("suggested-action");
    btn_bench.add_css_class("ds-primary-btn");

    bench_ctrl_row.append(&bench_mount_combo);
    bench_ctrl_row.append(&btn_pick_bench);
    bench_ctrl_row.append(&bench_size_combo);
    bench_ctrl_row.append(&btn_bench);
    bench_top_card.append(&bench_ctrl_row);

    let bench_progress = gtk::ProgressBar::new();
    let bench_status = gtk::Label::new(Some(
        "יוצר קובץ בדיקה זמני, מנקה page-cache לפני קריאה ומוחק הכול אוטומטית בסיום.",
    ));
    bench_status.set_halign(gtk::Align::Start);
    bench_status.add_css_class("ds-muted");
    bench_top_card.append(&bench_progress);
    bench_top_card.append(&bench_status);
    bench_inner.append(&bench_top_card);

    // 2x2 CrystalDiskMark-style KPI Grid
    let bench_grid = gtk::Grid::new();
    bench_grid.set_column_spacing(14);
    bench_grid.set_row_spacing(14);
    bench_grid.set_column_homogeneous(true);

    let (card_sr, lbl_seq_read, bar_seq_read) = make_bench_card("SEQ1M Read (קריאה רציפה)", None);
    let (card_sw, lbl_seq_write, bar_seq_write) = make_bench_card("SEQ1M Write (כתיבה רציפה)", None);
    let lbl_rnd_read_iops = gtk::Label::new(Some("— IOPS"));
    let (card_rr, lbl_rnd_read, bar_rnd_read) =
        make_bench_card("RND4K Read (קריאה אקראית)", Some(&lbl_rnd_read_iops));
    let lbl_rnd_write_iops = gtk::Label::new(Some("— IOPS"));
    let (card_rw, lbl_rnd_write, bar_rnd_write) =
        make_bench_card("RND4K Write (כתיבה אקראית)", Some(&lbl_rnd_write_iops));

    bench_grid.attach(&card_sr, 0, 0, 1, 1);
    bench_grid.attach(&card_sw, 1, 0, 1, 1);
    bench_grid.attach(&card_rr, 0, 1, 1, 1);
    bench_grid.attach(&card_rw, 1, 1, 1, 1);
    bench_inner.append(&bench_grid);

    let hist_hdr = gtk::Label::new(Some("היסטוריית ריצות להשוואה"));
    hist_hdr.set_halign(gtk::Align::Start);
    hist_hdr.add_css_class("ds-section-title");
    bench_inner.append(&hist_hdr);

    let bench_history_list = gtk::ListBox::new();
    bench_history_list.set_selection_mode(gtk::SelectionMode::None);
    bench_history_list.add_css_class("boxed-list");
    bench_inner.append(&bench_history_list);

    let bench_clamp = adw::Clamp::builder()
        .maximum_size(920)
        .child(&bench_inner)
        .build();
    let bench_scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&bench_clamp)
        .build();

    view_stack.add_titled_with_icon(
        &bench_scroll,
        Some("bench"),
        "בנצ׳מרק",
        "utilities-system-monitor-symbolic",
    );

    // ═══════════════════════ TAB 4: FAKE USB VERIFIER (F3-STYLE) ═══════════
    let verify_inner = gtk::Box::new(gtk::Orientation::Vertical, 16);
    verify_inner.set_margin_top(18);
    verify_inner.set_margin_bottom(24);
    verify_inner.set_margin_start(20);
    verify_inner.set_margin_end(20);

    let verify_intro = gtk::Box::new(gtk::Orientation::Vertical, 6);
    verify_intro.add_css_class("ds-card");
    let v_title = gtk::Label::new(Some("בודק USB מזויף ותקינות בלוקים (Verify Flash)"));
    v_title.set_halign(gtk::Align::Start);
    v_title.add_css_class("ds-hero-title");
    let v_desc = gtk::Label::new(Some(
        "בדיקה בטוחה ולא הרסנית בסגנון F3: כותבת קבצי בדיקה ייחודיים בשטח הפנוי בלבד, מרוקנת זיכרון מטמון, קוראת ומאמתת ביט-אחר-ביט — ומוחקת את קבצי הבדיקה בסיום. הקבצים הקיימים שלך על הכונן לא נפגעים!",
    ));
    v_desc.set_halign(gtk::Align::Start);
    v_desc.set_wrap(true);
    v_desc.add_css_class("ds-muted");
    verify_intro.append(&v_title);
    verify_intro.append(&v_desc);
    verify_inner.append(&verify_intro);

    let verify_ctrl_card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    verify_ctrl_card.add_css_class("ds-card");

    let v_row1 = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let verify_mount_combo = gtk::DropDown::from_strings(&["לא זוהה כונן USB מעוגן"]);
    verify_mount_combo.set_hexpand(true);
    let btn_pick_verify = gtk::Button::with_label("בחר תיקיית כונן...");
    v_row1.append(&verify_mount_combo);
    v_row1.append(&btn_pick_verify);
    verify_ctrl_card.append(&v_row1);

    let verify_target_label = gtk::Label::new(Some("חבר דיסק-און-קי מעוגן או בחר תיקייה ידנית"));
    verify_target_label.set_halign(gtk::Align::Start);
    verify_target_label.add_css_class("ds-mono");
    verify_target_label.add_css_class("ds-muted");
    verify_ctrl_card.append(&verify_target_label);

    let v_row2 = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let verify_scope_combo = gtk::DropDown::from_strings(&[
        "בדיקה מהירה — 256 MB (תקינות בסיסית)",
        "בדיקה בינונית — 1 GB",
        "בדיקה מלאה — כל השטח הפנוי (מזהה כוננים מזויפים!)",
    ]);
    verify_scope_combo.set_hexpand(true);
    verify_scope_combo.set_selected(0);

    let btn_verify = gtk::Button::with_label("🛡️ התחל בדיקת USB");
    btn_verify.add_css_class("suggested-action");
    btn_verify.add_css_class("ds-primary-btn");
    v_row2.append(&verify_scope_combo);
    v_row2.append(&btn_verify);
    verify_ctrl_card.append(&v_row2);
    verify_inner.append(&verify_ctrl_card);

    // Live Telemetry Card
    let verify_prog_card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    verify_prog_card.add_css_class("ds-card");
    let verify_progress = gtk::ProgressBar::new();
    let verify_phase = gtk::Label::new(Some("ממתין להתחלת בדיקה..."));
    verify_phase.set_halign(gtk::Align::Start);
    verify_phase.add_css_class("ds-section-title");

    let v_pills = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let verify_pill_speed = make_pill("מהירות: 0.0 MB/s");
    let verify_pill_xfer = make_pill("0.00 / 0.00 GB");
    let verify_pill_bad = make_pill("בייטים פגומים: 0");
    v_pills.append(&verify_pill_speed);
    v_pills.append(&verify_pill_xfer);
    v_pills.append(&verify_pill_bad);

    verify_prog_card.append(&verify_progress);
    verify_prog_card.append(&verify_phase);
    verify_prog_card.append(&v_pills);
    verify_inner.append(&verify_prog_card);

    let verify_verdict_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    verify_verdict_box.set_visible(false);
    verify_inner.append(&verify_verdict_box);

    let verify_clamp = adw::Clamp::builder()
        .maximum_size(860)
        .child(&verify_inner)
        .build();
    let verify_scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&verify_clamp)
        .build();

    view_stack.add_titled_with_icon(
        &verify_scroll,
        Some("verify"),
        "בדיקת USB",
        "drive-removable-media-symbolic",
    );

    // ── Assemble Main Window ───────────────────────────────────────────────
    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&view_stack));

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&header);
    toolbar_view.set_content(Some(&toast_overlay));
    window.set_content(Some(&toolbar_view));

    let (ui_tx, ui_rx) = async_channel::unbounded::<UiEvent>();

    let state = Rc::new(RefCell::new(AppState {
        cfg,
        css_provider,
        window: window.clone(),
        toast_overlay,
        view_stack,
        header_temp_pill,
        drives: Vec::new(),
        selected_drive_idx: 0,
        drive_list,
        smart_detail_box,
        smart_filter_query: String::new(),
        scan_target: default_scan_dir,
        scan_mount_paths: Vec::new(),
        scan_mount_combo,
        scan_path_label,
        btn_scan,
        scan_progress_bar,
        scan_status_label,
        treemap_area,
        treemap_hover_label,
        btn_up_dir,
        btn_open_dir,
        treemap_items_list,
        scan_result: None,
        current_view_dir: None,
        current_tiles: Vec::new(),
        hovered_tile_idx: None,
        is_scanning: false,
        scan_cancel: None,
        bench_target: bench_target_init,
        bench_mount_paths: Vec::new(),
        bench_mount_combo,
        bench_size_combo,
        btn_bench,
        bench_progress,
        bench_status,
        lbl_seq_read,
        bar_seq_read,
        lbl_seq_write,
        bar_seq_write,
        lbl_rnd_read,
        lbl_rnd_read_iops,
        bar_rnd_read,
        lbl_rnd_write,
        lbl_rnd_write_iops,
        bar_rnd_write,
        bench_history_list,
        bench_history: Vec::new(),
        is_benchmarking: false,
        bench_cancel: None,
        verify_target: None,
        verify_mount_paths: Vec::new(),
        verify_mount_combo,
        verify_scope_combo,
        verify_target_label,
        btn_verify,
        verify_progress,
        verify_phase,
        verify_pill_speed,
        verify_pill_xfer,
        verify_pill_bad,
        verify_verdict_box,
        is_verifying: false,
        verify_cancel: None,
        ui_tx,
    }));

    // ── Event Loop ─────────────────────────────────────────────────────────
    {
        let st = Rc::clone(&state);
        glib::MainContext::default().spawn_local(async move {
            while let Ok(ev) = ui_rx.recv().await {
                handle_ui_event(&st, ev);
            }
        });
    }

    setup_window_actions(&state);
    setup_treemap_drawing(&state);

    // ── Wire Signals ───────────────────────────────────────────────────────
    {
        let st = Rc::clone(&state);
        btn_rescan.connect_clicked(move |_| trigger_drive_discovery(&st));
    }
    {
        let st = Rc::clone(&state);
        state
            .borrow()
            .drive_list
            .connect_row_selected(move |_, row| {
                if let Some(r) = row {
                    let idx = r.index();
                    if idx >= 0 {
                        st.borrow_mut().selected_drive_idx = idx as usize;
                        render_selected_drive_details(&st);
                    }
                }
            });
    }
    // Treemap controls
    {
        let st = Rc::clone(&state);
        state
            .borrow()
            .scan_mount_combo
            .connect_selected_notify(move |dd| {
                let idx = dd.selected() as usize;
                let picked = {
                    let s = st.borrow();
                    s.scan_mount_paths.get(idx).cloned()
                };
                if let Some(p) = picked {
                    let mut s = st.borrow_mut();
                    s.scan_target = p.clone();
                    s.scan_path_label.set_text(&p.display().to_string());
                }
            });
    }
    {
        let st = Rc::clone(&state);
        btn_pick_scan.connect_clicked(move |_| pick_folder_for(&st, FolderTarget::Scan));
    }
    {
        let st = Rc::clone(&state);
        state.borrow().btn_scan.connect_clicked(move |_| {
            let active = st.borrow().is_scanning;
            if active {
                if let Some(ref c) = st.borrow().scan_cancel {
                    c.store(true, Ordering::Relaxed);
                }
            } else {
                let target = st.borrow().scan_target.clone();
                start_directory_scan(&st, target);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        state.borrow().btn_up_dir.connect_clicked(move |_| {
            let parent = {
                let s = st.borrow();
                let root = s.scan_result.as_ref().map(|r| r.root.path.clone());
                let cur = s.current_view_dir.clone();
                match (root, cur) {
                    (Some(r), Some(c)) if c != r => c.parent().map(|p| p.to_path_buf()),
                    _ => None,
                }
            };
            if let Some(p) = parent {
                st.borrow_mut().current_view_dir = Some(p);
                refresh_treemap_view(&st);
            }
        });
    }
    {
        let st = Rc::clone(&state);
        state.borrow().btn_open_dir.connect_clicked(move |_| {
            let (win, path_opt) = {
                let s = st.borrow();
                (s.window.clone(), s.current_view_dir.clone())
            };
            if let Some(p) = path_opt {
                open_path_in_file_manager(&win, &p);
            }
        });
    }

    // Benchmark controls
    {
        let st = Rc::clone(&state);
        state
            .borrow()
            .bench_mount_combo
            .connect_selected_notify(move |dd| {
                let idx = dd.selected() as usize;
                let picked = {
                    let s = st.borrow();
                    s.bench_mount_paths.get(idx).cloned()
                };
                if let Some(p) = picked {
                    st.borrow_mut().bench_target = p;
                }
            });
    }
    {
        let st = Rc::clone(&state);
        btn_pick_bench.connect_clicked(move |_| pick_folder_for(&st, FolderTarget::Bench));
    }
    {
        let st = Rc::clone(&state);
        state
            .borrow()
            .bench_size_combo
            .connect_selected_notify(move |dd| {
                let mb = match dd.selected() {
                    0 => 64,
                    2 => 512,
                    3 => 1024,
                    _ => 256,
                };
                let mut s = st.borrow_mut();
                s.cfg.bench_size_mb = mb;
                let _ = s.cfg.save();
            });
    }
    {
        let st = Rc::clone(&state);
        state.borrow().btn_bench.connect_clicked(move |_| {
            let active = st.borrow().is_benchmarking;
            if active {
                if let Some(ref c) = st.borrow().bench_cancel {
                    c.store(true, Ordering::Relaxed);
                }
            } else {
                start_benchmark_worker(&st);
            }
        });
    }

    // USB Verifier controls
    {
        let st = Rc::clone(&state);
        state
            .borrow()
            .verify_mount_combo
            .connect_selected_notify(move |dd| {
                let idx = dd.selected() as usize;
                let picked = {
                    let s = st.borrow();
                    s.verify_mount_paths.get(idx).cloned()
                };
                if let Some(p) = picked {
                    let mut s = st.borrow_mut();
                    s.verify_target = Some(p.clone());
                    let free_str = smart::statvfs_usage(&p.to_string_lossy())
                        .map(|(_, f)| format!(" ({} פנוי)", smart::format_bytes(f)))
                        .unwrap_or_default();
                    s.verify_target_label
                        .set_text(&format!("{}{}", p.display(), free_str));
                }
            });
    }
    {
        let st = Rc::clone(&state);
        btn_pick_verify.connect_clicked(move |_| pick_folder_for(&st, FolderTarget::Verify));
    }
    {
        let st = Rc::clone(&state);
        state.borrow().btn_verify.connect_clicked(move |_| {
            let active = st.borrow().is_verifying;
            if active {
                if let Some(ref c) = st.borrow().verify_cancel {
                    c.store(true, Ordering::Relaxed);
                }
            } else {
                start_usb_verify_worker(&st);
            }
        });
    }

    // Cancel active workers cleanly on window close
    {
        let st = Rc::clone(&state);
        window.connect_close_request(move |_| {
            let s = st.borrow();
            if let Some(ref c) = s.scan_cancel {
                c.store(true, Ordering::Relaxed);
            }
            if let Some(ref c) = s.bench_cancel {
                c.store(true, Ordering::Relaxed);
            }
            if let Some(ref c) = s.verify_cancel {
                c.store(true, Ordering::Relaxed);
            }
            glib::Propagation::Proceed
        });
    }

    trigger_drive_discovery(&state);
    window.present();
}

fn make_pill(text: &str) -> gtk::Label {
    let lbl = gtk::Label::new(Some(text));
    lbl.add_css_class("ds-pill");
    lbl
}

fn make_bench_card(
    title: &str,
    iops_label: Option<&gtk::Label>,
) -> (gtk::Box, gtk::Label, gtk::ProgressBar) {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 6);
    card.add_css_class("ds-card");

    let lbl_t = gtk::Label::new(Some(title));
    lbl_t.set_halign(gtk::Align::Start);
    lbl_t.add_css_class("ds-kpi-label");

    let lbl_val = gtk::Label::new(Some("— MB/s"));
    lbl_val.set_halign(gtk::Align::Start);
    lbl_val.add_css_class("ds-kpi-value");

    let bar = gtk::ProgressBar::new();
    bar.set_fraction(0.0);

    card.append(&lbl_t);
    card.append(&lbl_val);
    if let Some(iops) = iops_label {
        iops.set_halign(gtk::Align::Start);
        iops.add_css_class("ds-muted");
        iops.add_css_class("ds-mono");
        card.append(iops);
    }
    card.append(&bar);
    (card, lbl_val, bar)
}

fn setup_window_actions(st: &Rc<RefCell<AppState>>) {
    let win = st.borrow().window.clone();
    let init_idx = st.borrow().cfg.theme_index.to_string();

    let act_theme = gio::SimpleAction::new_stateful(
        "theme",
        Some(glib::VariantTy::STRING),
        &init_idx.to_variant(),
    );
    {
        let st = Rc::clone(st);
        act_theme.connect_activate(move |action, param| {
            if let Some(val_str) = param.and_then(|v| v.get::<String>())
                && let Ok(idx) = val_str.parse::<usize>() {
                    action.set_state(&val_str.to_variant());
                    let clamped = idx % ALL_THEMES.len();
                    let theme = StudioTheme::by_index(clamped);
                    theme.apply_adwaita();
                    {
                        let mut s = st.borrow_mut();
                        s.css_provider.load_from_string(&theme.to_gtk_css());
                        s.cfg.theme_index = clamped;
                        let _ = s.cfg.save();
                        s.toast_overlay
                            .add_toast(adw::Toast::new(&format!("Theme: {}", theme.name)));
                    }
                }
        });
    }
    win.add_action(&act_theme);

    let act_temp = gio::SimpleAction::new("toggle_temp", None);
    {
        let st = Rc::clone(st);
        act_temp.connect_activate(move |_, _| {
            let f = {
                let mut s = st.borrow_mut();
                s.cfg.temp_fahrenheit = !s.cfg.temp_fahrenheit;
                let _ = s.cfg.save();
                s.cfg.temp_fahrenheit
            };
            populate_drive_sidebar(&st);
            render_selected_drive_details(&st);
            let msg = if f {
                "יחידת טמפרטורה: פרנהייט (°F)"
            } else {
                "יחידת טמפרטורה: צלזיוס (°C)"
            };
            st.borrow().toast_overlay.add_toast(adw::Toast::new(msg));
        });
    }
    win.add_action(&act_temp);

    let act_export = gio::SimpleAction::new("export_report", None);
    {
        let st = Rc::clone(st);
        act_export.connect_activate(move |_, _| export_health_report_dialog(&st));
    }
    win.add_action(&act_export);

    let act_about = gio::SimpleAction::new("about", None);
    {
        let st = Rc::clone(st);
        act_about.connect_activate(move |_, _| open_about_dialog(&st));
    }
    win.add_action(&act_about);
}

fn trigger_drive_discovery(st: &Rc<RefCell<AppState>>) {
    let tx = st.borrow().ui_tx.clone();
    thread::spawn(move || {
        let res = smart::discover_drives().map_err(|e| e.to_string());
        let _ = tx.send_blocking(UiEvent::DrivesLoaded(res));
    });
}

fn handle_ui_event(st: &Rc<RefCell<AppState>>, ev: UiEvent) {
    match ev {
        UiEvent::DrivesLoaded(res) => match res {
            Ok(drives) => {
                {
                    let mut s = st.borrow_mut();
                    let prev_dev = s
                        .drives
                        .get(s.selected_drive_idx)
                        .map(|d| d.device.clone());
                    s.drives = drives;
                    s.selected_drive_idx = prev_dev
                        .and_then(|dev| s.drives.iter().position(|d| d.device == dev))
                        .unwrap_or(0);
                }
                populate_drive_sidebar(st);
                render_selected_drive_details(st);
                refresh_mount_dropdowns(st);
            }
            Err(err) => {
                st.borrow()
                    .toast_overlay
                    .add_toast(adw::Toast::new(&format!("שגיאה בסריקת כוננים: {err}")));
            }
        },
        UiEvent::SmartActionDone(res) => {
            match res {
                Ok(msg) => {
                    st.borrow().toast_overlay.add_toast(adw::Toast::new(&msg));
                    trigger_drive_discovery(st);
                }
                Err(e) => {
                    let win = st.borrow().window.clone();
                    show_alert(&win, "פעולת S.M.A.R.T. נכשלה", &e);
                }
            }
        }
        UiEvent::ScanTick(p) => {
            let s = st.borrow();
            s.scan_progress_bar.pulse();
            s.scan_status_label.set_text(&format!(
                "{} קבצים • {}",
                p.files_scanned,
                smart::format_bytes(p.total_bytes)
            ));
        }
        UiEvent::ScanDone(res) => {
            {
                let mut s = st.borrow_mut();
                s.is_scanning = false;
                s.scan_cancel = None;
                s.btn_scan.set_label("🔍 סרוק נפח");
                s.btn_scan.remove_css_class("destructive-action");
                s.btn_scan.add_css_class("suggested-action");
            }
            match res {
                Ok(scan) => {
                    let summary = format!(
                        "{} • {} קבצים ({:.2} שנ׳)",
                        smart::format_bytes(scan.root.size),
                        scan.root.file_count,
                        scan.elapsed_ms as f64 / 1000.0
                    );
                    {
                        let mut s = st.borrow_mut();
                        s.scan_progress_bar.set_fraction(1.0);
                        s.scan_status_label.set_text(&summary);
                        s.current_view_dir = Some(scan.root.path.clone());
                        s.scan_result = Some(scan);
                    }
                    refresh_treemap_view(st);
                }
                Err(err) => {
                    let s = st.borrow();
                    s.scan_progress_bar.set_fraction(0.0);
                    s.scan_status_label.set_text(&err);
                }
            }
        }
        UiEvent::BenchTick(p) => {
            let s = st.borrow();
            s.bench_progress.set_fraction(p.fraction.clamp(0.0, 1.0));
            s.bench_status
                .set_text(&format!("{}  •  {:.1} MB/s", p.phase, p.live_mb_s));
        }
        UiEvent::BenchDone(res) => {
            {
                let mut s = st.borrow_mut();
                s.is_benchmarking = false;
                s.bench_cancel = None;
                s.btn_bench.set_label("⚡ הרץ בנצ׳מרק");
                s.btn_bench.remove_css_class("destructive-action");
                s.btn_bench.add_css_class("suggested-action");
            }
            match res {
                Ok(r) => {
                    {
                        let mut s = st.borrow_mut();
                        s.bench_progress.set_fraction(1.0);
                        s.bench_status.set_text(&format!(
                            "הושלם על {} ({} MB)",
                            r.target_dir, r.test_size_mb
                        ));
                        s.lbl_seq_read
                            .set_text(&format!("{:.1} MB/s", r.seq_read_mb_s));
                        s.bar_seq_read
                            .set_fraction((r.seq_read_mb_s / 3500.0).clamp(0.03, 1.0));
                        s.lbl_seq_write
                            .set_text(&format!("{:.1} MB/s", r.seq_write_mb_s));
                        s.bar_seq_write
                            .set_fraction((r.seq_write_mb_s / 3500.0).clamp(0.03, 1.0));
                        s.lbl_rnd_read
                            .set_text(&format!("{:.1} MB/s", r.rnd4k_read_mb_s));
                        s.lbl_rnd_read_iops
                            .set_text(&format!("{:.0} IOPS", r.rnd4k_read_iops));
                        s.bar_rnd_read
                            .set_fraction((r.rnd4k_read_iops / 80_000.0).clamp(0.03, 1.0));
                        s.lbl_rnd_write
                            .set_text(&format!("{:.1} MB/s", r.rnd4k_write_mb_s));
                        s.lbl_rnd_write_iops
                            .set_text(&format!("{:.0} IOPS", r.rnd4k_write_iops));
                        s.bar_rnd_write
                            .set_fraction((r.rnd4k_write_iops / 80_000.0).clamp(0.03, 1.0));
                        s.bench_history.insert(0, r);
                        s.bench_history.truncate(10);
                    }
                    render_bench_history(st);
                    st.borrow()
                        .toast_overlay
                        .add_toast(adw::Toast::new("הבנצ׳מרק הסתיים בהצלחה!"));
                }
                Err(err) => {
                    let s = st.borrow();
                    s.bench_progress.set_fraction(0.0);
                    s.bench_status.set_text(&err);
                }
            }
        }
        UiEvent::VerifyTick(p) => {
            let s = st.borrow();
            s.verify_progress.set_fraction(p.fraction.clamp(0.0, 1.0));
            s.verify_phase.set_text(&p.phase);
            s.verify_pill_speed
                .set_text(&format!("מהירות: {:.1} MB/s", p.speed_mb_s));
            s.verify_pill_xfer.set_text(&format!(
                "{} / {}",
                smart::format_bytes(p.bytes_processed),
                smart::format_bytes(p.total_bytes)
            ));
            s.verify_pill_bad
                .set_text(&format!("בייטים פגומים: {}", p.corrupted_bytes));
        }
        UiEvent::VerifyDone(res) => {
            {
                let mut s = st.borrow_mut();
                s.is_verifying = false;
                s.verify_cancel = None;
                s.btn_verify.set_label("🛡️ התחל בדיקת USB");
                s.btn_verify.remove_css_class("destructive-action");
                s.btn_verify.add_css_class("suggested-action");
            }
            match res {
                Ok(report) => render_verify_verdict(st, &report),
                Err(err) => {
                    let s = st.borrow();
                    s.verify_progress.set_fraction(0.0);
                    s.verify_phase.set_text(&err);
                }
            }
        }
    }
}

// ============================================================================
// Tab 1 Rendering: Drive Sidebar + S.M.A.R.T. Details
// ============================================================================

fn populate_drive_sidebar(st: &Rc<RefCell<AppState>>) {
    let (list, drives, selected_idx, fahrenheit, temp_pill) = {
        let s = st.borrow();
        (
            s.drive_list.clone(),
            s.drives.clone(),
            s.selected_drive_idx,
            s.cfg.temp_fahrenheit,
            s.header_temp_pill.clone(),
        )
    };

    clear_listbox(&list);

    let mut max_temp: Option<f64> = None;
    for d in &drives {
        if let Some(t) = d.smart.temperature_c {
            max_temp = Some(max_temp.map_or(t, |m| m.max(t)));
        }

        let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row_box.add_css_class("ds-drive-row");

        let icon = gtk::Image::from_icon_name(d.kind.icon_name());
        icon.set_pixel_size(24);
        row_box.append(&icon);

        let text_col = gtk::Box::new(gtk::Orientation::Vertical, 2);
        text_col.set_hexpand(true);

        let title = gtk::Label::new(Some(&d.display_title()));
        title.set_halign(gtk::Align::Start);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.add_css_class("heading");

        let sub = gtk::Label::new(Some(&format!(
            "{}  •  {}  •  {}",
            d.device,
            d.kind.badge(),
            smart::format_decimal_capacity(d.size_bytes)
        )));
        sub.set_halign(gtk::Align::Start);
        sub.set_ellipsize(gtk::pango::EllipsizeMode::End);
        sub.add_css_class("ds-muted");
        sub.add_css_class("caption");

        let badges = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        badges.set_margin_top(4);

        let health_txt = match d.health_score {
            Some(sc) => format!("{sc}%"),
            None => d.kind.badge().to_string(),
        };
        let health_badge = gtk::Label::new(Some(&health_txt));
        health_badge.add_css_class(d.health_grade.css_class());
        badges.append(&health_badge);

        if let Some(t) = d.smart.temperature_c {
            let tp = gtk::Label::new(Some(&smart::format_temp(t, fahrenheit)));
            tp.add_css_class("ds-pill");
            badges.append(&tp);
        }

        text_col.append(&title);
        text_col.append(&sub);
        text_col.append(&badges);
        row_box.append(&text_col);

        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&row_box));
        list.append(&row);
    }

    if let Some(t) = max_temp {
        temp_pill.set_text(&format!("🌡️ {}", smart::format_temp(t, fahrenheit)));
    } else {
        temp_pill.set_text("🌡️ --");
    }

    if let Some(row) = list.row_at_index(selected_idx as i32) {
        list.select_row(Some(&row));
    }
}

fn render_selected_drive_details(st: &Rc<RefCell<AppState>>) {
    let (container, drive_opt, fahrenheit, filter_q) = {
        let s = st.borrow();
        (
            s.smart_detail_box.clone(),
            s.drives.get(s.selected_drive_idx).cloned(),
            s.cfg.temp_fahrenheit,
            s.smart_filter_query.clone(),
        )
    };

    clear_box(&container);

    let Some(drive) = drive_opt else {
        let empty = adw::StatusPage::builder()
            .icon_name("drive-harddisk-symbolic")
            .title("לא נמצאו כוננים")
            .description("לחץ על כפתור הרענון למעלה כדי לסרוק שוב.")
            .build();
        container.append(&empty);
        return;
    };

    // ── Hero Card ──────────────────────────────────────────────────────────
    let hero_card = gtk::Box::new(gtk::Orientation::Vertical, 10);
    hero_card.add_css_class("ds-card");

    let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let icon = gtk::Image::from_icon_name(drive.kind.icon_name());
    icon.set_pixel_size(40);
    top_row.append(&icon);

    let title_col = gtk::Box::new(gtk::Orientation::Vertical, 2);
    title_col.set_hexpand(true);
    let lbl_name = gtk::Label::new(Some(&drive.display_title()));
    lbl_name.set_halign(gtk::Align::Start);
    lbl_name.add_css_class("ds-hero-title");
    lbl_name.set_selectable(true);

    let meta_text = format!(
        "{}  •  {} ({})  •  {}  •  FW: {}  •  S/N: {}",
        drive.device,
        drive.kind.badge(),
        drive.bus,
        smart::format_decimal_capacity(drive.size_bytes),
        if drive.firmware.is_empty() {
            "—"
        } else {
            &drive.firmware
        },
        if drive.serial.is_empty() {
            "—"
        } else {
            &drive.serial
        },
    );
    let lbl_meta = gtk::Label::new(Some(&meta_text));
    lbl_meta.set_halign(gtk::Align::Start);
    lbl_meta.set_wrap(true);
    lbl_meta.set_selectable(true);
    lbl_meta.add_css_class("ds-muted");
    lbl_meta.add_css_class("ds-mono");

    title_col.append(&lbl_name);
    title_col.append(&lbl_meta);
    top_row.append(&title_col);

    let grade_badge = gtk::Label::new(Some(drive.health_grade.label_he()));
    grade_badge.set_valign(gtk::Align::Start);
    grade_badge.add_css_class(drive.health_grade.css_class());
    top_row.append(&grade_badge);
    hero_card.append(&top_row);

    let lbl_summary = gtk::Label::new(Some(&drive.health_summary));
    lbl_summary.set_halign(gtk::Align::Start);
    lbl_summary.set_wrap(true);
    hero_card.append(&lbl_summary);

    if let Some(score) = drive.health_score {
        let bar = gtk::ProgressBar::new();
        bar.set_fraction(score as f64 / 100.0);
        hero_card.append(&bar);
    }

    // Action buttons row (Refresh SMART, Short Self-Test, Export Report)
    let action_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    if let Some(ref udisks_path) = drive.udisks_drive_path
        && drive.smart.supported {
            let btn_refresh = gtk::Button::with_label("🔄 רענן S.M.A.R.T.");
            {
                let st = Rc::clone(st);
                let p = udisks_path.clone();
                let is_nvme = drive.smart.is_nvme;
                btn_refresh.connect_clicked(move |_| {
                    let tx = st.borrow().ui_tx.clone();
                    let p = p.clone();
                    thread::spawn(move || {
                        let res = smart::refresh_drive_smart(&p, is_nvme)
                            .map(|_| "נתוני S.M.A.R.T. רועננו בהצלחה".to_string())
                            .map_err(|e| e.to_string());
                        let _ = tx.send_blocking(UiEvent::SmartActionDone(res));
                    });
                });
            }
            action_row.append(&btn_refresh);

            let btn_selftest = gtk::Button::with_label("🩺 בדיקה עצמית קצרה");
            {
                let st = Rc::clone(st);
                let p = udisks_path.clone();
                let is_nvme = drive.smart.is_nvme;
                btn_selftest.connect_clicked(move |_| {
                    let tx = st.borrow().ui_tx.clone();
                    let p = p.clone();
                    thread::spawn(move || {
                        let res = smart::start_smart_selftest(&p, is_nvme, "short")
                            .map(|_| "בדיקה עצמית קצרה הופעלה בכונן (כ-2 דקות)".to_string())
                            .map_err(|e| e.to_string());
                        let _ = tx.send_blocking(UiEvent::SmartActionDone(res));
                    });
                });
            }
            action_row.append(&btn_selftest);
        }

    let btn_export = gtk::Button::with_label("📄 ייצוא דוח");
    {
        let st = Rc::clone(st);
        btn_export.connect_clicked(move |_| export_health_report_dialog(&st));
    }
    action_row.append(&btn_export);
    hero_card.append(&action_row);
    container.append(&hero_card);

    // ── 4 KPI Cards Grid ───────────────────────────────────────────────────
    let kpi_grid = gtk::Grid::new();
    kpi_grid.set_column_spacing(12);
    kpi_grid.set_row_spacing(12);
    kpi_grid.set_column_homogeneous(true);

    let health_val = drive
        .health_score
        .map(|s| format!("{s}%"))
        .unwrap_or_else(|| "—".into());
    let health_sub = if let Some(u) = drive.smart.percent_used {
        format!("שחיקה: {u}%  •  חלופיים: {}%", drive.smart.available_spare.unwrap_or(100))
    } else if !drive.smart.selftest_status.is_empty() {
        format!("Self-Test: {}", drive.smart.selftest_status)
    } else {
        "ללא S.M.A.R.T.".into()
    };

    let temp_val = drive
        .smart
        .temperature_c
        .map(|c| smart::format_temp(c, fahrenheit))
        .unwrap_or_else(|| "—".into());
    let temp_sub = match (drive.smart.warning_temp_c, drive.smart.critical_temp_c) {
        (Some(w), Some(c)) => format!(
            "אזהרה {} • קריטי {}",
            smart::format_temp(w, fahrenheit),
            smart::format_temp(c, fahrenheit)
        ),
        _ => "חיישן פנימי".into(),
    };

    let hours_val = drive
        .smart
        .power_on_hours
        .map(|h| format!("{h}h"))
        .unwrap_or_else(|| "—".into());
    let hours_sub = match (drive.smart.power_on_hours, drive.smart.power_cycles) {
        (Some(h), Some(c)) => format!("{}  •  {c} הפעלות", smart::format_hours(h)),
        (Some(h), None) => smart::format_hours(h),
        _ => "לא זמין".into(),
    };

    let (fourth_title, fourth_val, fourth_sub) = if let Some(w) = drive.smart.data_written_bytes {
        let read_s = drive
            .smart
            .data_read_bytes
            .map(smart::format_bytes)
            .unwrap_or_else(|| "—".into());
        (
            "סה״כ כתיבה (TBW)",
            smart::format_bytes(w),
            format!("קריאה: {read_s}"),
        )
    } else if let Some(bad) = drive.smart.bad_sectors {
        (
            "סקטורים פגומים",
            format!("{bad}"),
            if bad == 0 {
                "אין סקטורים פגומים".into()
            } else {
                "מומלץ לגבות!".into()
            },
        )
    } else {
        (
            "נפח כולל",
            smart::format_decimal_capacity(drive.size_bytes),
            format!("{} מחיצות", drive.partitions.len()),
        )
    };

    kpi_grid.attach(&make_kpi_card("בריאות כללית", &health_val, &health_sub), 0, 0, 1, 1);
    kpi_grid.attach(&make_kpi_card("טמפרטורה", &temp_val, &temp_sub), 1, 0, 1, 1);
    kpi_grid.attach(&make_kpi_card("זמן עבודה", &hours_val, &hours_sub), 2, 0, 1, 1);
    kpi_grid.attach(&make_kpi_card(fourth_title, &fourth_val, &fourth_sub), 3, 0, 1, 1);
    container.append(&kpi_grid);

    // ── Partitions & Usage Card ────────────────────────────────────────────
    if !drive.partitions.is_empty() {
        let p_hdr = gtk::Label::new(Some("מחיצות ושטח אחסון"));
        p_hdr.set_halign(gtk::Align::Start);
        p_hdr.add_css_class("ds-section-title");
        container.append(&p_hdr);

        let p_list = gtk::ListBox::new();
        p_list.set_selection_mode(gtk::SelectionMode::None);
        p_list.add_css_class("boxed-list");

        for part in &drive.partitions {
            let row_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
            row_box.set_margin_top(10);
            row_box.set_margin_bottom(10);
            row_box.set_margin_start(14);
            row_box.set_margin_end(14);

            let line1 = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let lbl_dev = gtk::Label::new(Some(&format!(
                "{}  {}  ({})",
                part.device,
                if part.label.is_empty() {
                    ""
                } else {
                    &part.label
                },
                if part.fstype.is_empty() {
                    "raw"
                } else {
                    &part.fstype
                }
            )));
            lbl_dev.set_halign(gtk::Align::Start);
            lbl_dev.set_hexpand(true);
            lbl_dev.add_css_class("heading");
            line1.append(&lbl_dev);

            if let Some(ref mp) = part.mount_point {
                let mp_lbl = gtk::Label::new(Some(mp));
                mp_lbl.add_css_class("ds-pill");
                mp_lbl.add_css_class("ds-mono");
                line1.append(&mp_lbl);

                let btn_map = gtk::Button::with_label("מפת נפח");
                btn_map.set_tooltip_text(Some("סרוק מחיצה זו במפת הנפח"));
                {
                    let st = Rc::clone(st);
                    let mp_path = PathBuf::from(mp);
                    btn_map.connect_clicked(move |_| {
                        {
                            let mut s = st.borrow_mut();
                            s.scan_target = mp_path.clone();
                            s.scan_path_label.set_text(&mp_path.display().to_string());
                            s.view_stack.set_visible_child_name("treemap");
                        }
                        start_directory_scan(&st, mp_path.clone());
                    });
                }
                line1.append(&btn_map);
            }
            row_box.append(&line1);

            if let (Some(used), Some(free)) = (part.used_bytes, part.free_bytes) {
                let total = (used + free).max(1);
                let frac = (used as f64 / total as f64).clamp(0.0, 1.0);
                let bar = gtk::ProgressBar::new();
                bar.set_fraction(frac);
                row_box.append(&bar);

                let u_lbl = gtk::Label::new(Some(&format!(
                    "בשימוש: {} מתוך {} ({:.0}%)  •  פנוי: {}",
                    smart::format_bytes(used),
                    smart::format_bytes(total),
                    frac * 100.0,
                    smart::format_bytes(free)
                )));
                u_lbl.set_halign(gtk::Align::Start);
                u_lbl.add_css_class("ds-muted");
                u_lbl.add_css_class("caption");
                row_box.append(&u_lbl);
            } else {
                let sz_lbl = gtk::Label::new(Some(&format!(
                    "נפח מחיצה: {} (לא מעוגנת)",
                    smart::format_decimal_capacity(part.size_bytes)
                )));
                sz_lbl.set_halign(gtk::Align::Start);
                sz_lbl.add_css_class("ds-muted");
                row_box.append(&sz_lbl);
            }

            let row = gtk::ListBoxRow::new();
            row.set_child(Some(&row_box));
            p_list.append(&row);
        }
        container.append(&p_list);
    }

    // ── Full S.M.A.R.T. Attributes Table ───────────────────────────────────
    if !drive.smart.attributes.is_empty() {
        let attr_hdr_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let attr_hdr = gtk::Label::new(Some(&format!(
            "טבלת נתוני S.M.A.R.T. ({} פרמטרים)",
            drive.smart.attributes.len()
        )));
        attr_hdr.set_halign(gtk::Align::Start);
        attr_hdr.set_hexpand(true);
        attr_hdr.add_css_class("ds-section-title");
        attr_hdr_row.append(&attr_hdr);

        let search = gtk::SearchEntry::new();
        search.set_placeholder_text(Some("סנן פרמטר..."));
        search.set_text(&filter_q);
        search.set_width_request(210);
        attr_hdr_row.append(&search);
        container.append(&attr_hdr_row);

        let attr_list = gtk::ListBox::new();
        attr_list.set_selection_mode(gtk::SelectionMode::None);
        attr_list.add_css_class("boxed-list");
        populate_smart_attr_rows(&attr_list, &drive.smart.attributes, &filter_q);

        {
            let st = Rc::clone(st);
            let list_ref = attr_list.clone();
            let attrs = drive.smart.attributes.clone();
            search.connect_search_changed(move |entry| {
                let q = entry.text().to_string();
                st.borrow_mut().smart_filter_query = q.clone();
                populate_smart_attr_rows(&list_ref, &attrs, &q);
            });
        }

        container.append(&attr_list);
    }
}

fn populate_smart_attr_rows(
    list: &gtk::ListBox,
    attrs: &[smart::SmartAttribute],
    filter: &str,
) {
    clear_listbox(list);
    let q = filter.trim().to_lowercase();
    for a in attrs {
        if !q.is_empty()
            && !a.name.to_lowercase().contains(&q)
            && !format!("0x{:02x}", a.id).contains(&q)
            && !a.raw_display.to_lowercase().contains(&q)
        {
            continue;
        }
        let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        hbox.set_margin_top(8);
        hbox.set_margin_bottom(8);
        hbox.set_margin_start(14);
        hbox.set_margin_end(14);

        let id_lbl = gtk::Label::new(Some(&format!("0x{:02X}", a.id)));
        id_lbl.set_width_request(52);
        id_lbl.set_halign(gtk::Align::Start);
        id_lbl.add_css_class("ds-mono");
        id_lbl.add_css_class("ds-muted");

        let name_lbl = gtk::Label::new(Some(&a.name));
        name_lbl.set_hexpand(true);
        name_lbl.set_halign(gtk::Align::Start);
        name_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);

        let vwt_str = match (a.value, a.worst, a.threshold) {
            (Some(v), Some(w), Some(t)) => format!("V:{v}  W:{w}  T:{t}"),
            (Some(v), None, Some(t)) => format!("V:{v}  T:{t}"),
            _ => String::new(),
        };
        let vwt_lbl = gtk::Label::new(Some(&vwt_str));
        vwt_lbl.add_css_class("ds-mono");
        vwt_lbl.add_css_class("ds-muted");

        let raw_lbl = gtk::Label::new(Some(&a.raw_display));
        raw_lbl.set_width_request(115);
        raw_lbl.set_halign(gtk::Align::End);
        raw_lbl.add_css_class("ds-mono");
        raw_lbl.add_css_class("heading");

        let badge = gtk::Label::new(Some(match a.status {
            HealthGrade::Good => "OK",
            HealthGrade::Warning => "WARN",
            HealthGrade::Critical => "CRIT",
            HealthGrade::Unsupported => "—",
        }));
        badge.add_css_class(a.status.css_class());

        hbox.append(&id_lbl);
        hbox.append(&name_lbl);
        if !vwt_str.is_empty() {
            hbox.append(&vwt_lbl);
        }
        hbox.append(&raw_lbl);
        hbox.append(&badge);

        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&hbox));
        list.append(&row);
    }
}

fn make_kpi_card(title: &str, value: &str, subtitle: &str) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
    card.add_css_class("ds-card");

    let t = gtk::Label::new(Some(title));
    t.set_halign(gtk::Align::Start);
    t.add_css_class("ds-kpi-label");

    let v = gtk::Label::new(Some(value));
    v.set_halign(gtk::Align::Start);
    v.add_css_class("ds-kpi-value");

    let s = gtk::Label::new(Some(subtitle));
    s.set_halign(gtk::Align::Start);
    s.set_ellipsize(gtk::pango::EllipsizeMode::End);
    s.add_css_class("ds-muted");
    s.add_css_class("caption");

    card.append(&t);
    card.append(&v);
    card.append(&s);
    card
}

fn refresh_mount_dropdowns(st: &Rc<RefCell<AppState>>) {
    let mut all_mounts: Vec<(String, PathBuf)> = Vec::new();
    let mut usb_mounts: Vec<(String, PathBuf)> = Vec::new();

    if let Some(home) = dirs::home_dir() {
        all_mounts.push((format!("תיקיית הבית ({})", home.display()), home));
    }

    {
        let s = st.borrow();
        for d in &s.drives {
            for p in &d.partitions {
                if let Some(ref mp) = p.mount_point {
                    if mp == "/boot/efi" || mp == "/boot" {
                        continue;
                    }
                    let free_s = p
                        .free_bytes
                        .map(|f| format!(" — {} פנוי", smart::format_bytes(f)))
                        .unwrap_or_default();
                    let label = format!("{} [{}]{}", mp, d.display_title(), free_s);
                    let pb = PathBuf::from(mp);
                    if !all_mounts.iter().any(|(_, x)| x == &pb) {
                        all_mounts.push((label.clone(), pb.clone()));
                    }
                    if d.removable || d.kind == smart::DriveKind::Usb || d.kind == smart::DriveKind::SdCard {
                        usb_mounts.push((label, pb));
                    }
                }
            }
        }
    }

    let (scan_combo, bench_combo, verify_combo, verify_lbl) = {
        let mut s = st.borrow_mut();
        s.scan_mount_paths = all_mounts.iter().map(|(_, p)| p.clone()).collect();
        s.bench_mount_paths = all_mounts.iter().map(|(_, p)| p.clone()).collect();
        s.verify_mount_paths = usb_mounts.iter().map(|(_, p)| p.clone()).collect();
        if s.verify_target.is_none() {
            s.verify_target = s.verify_mount_paths.first().cloned();
        }
        (
            s.scan_mount_combo.clone(),
            s.bench_mount_combo.clone(),
            s.verify_mount_combo.clone(),
            s.verify_target_label.clone(),
        )
    };

    let all_labels: Vec<&str> = all_mounts.iter().map(|(l, _)| l.as_str()).collect();
    if !all_labels.is_empty() {
        scan_combo.set_model(Some(&gtk::StringList::new(&all_labels)));
        bench_combo.set_model(Some(&gtk::StringList::new(&all_labels)));
    }

    if usb_mounts.is_empty() {
        verify_combo.set_model(Some(&gtk::StringList::new(&[
            "לא זוהה כונן USB מעוגן (בחר תיקייה ידנית)",
        ])));
    } else {
        let usb_labels: Vec<&str> = usb_mounts.iter().map(|(l, _)| l.as_str()).collect();
        verify_combo.set_model(Some(&gtk::StringList::new(&usb_labels)));
        verify_combo.set_selected(0);
        if let Some((_, first_p)) = usb_mounts.first() {
            verify_lbl.set_text(&first_p.display().to_string());
        }
    }
}

// ============================================================================
// Tab 2: Interactive Squarified Treemap + Space List
// ============================================================================

fn start_directory_scan(st: &Rc<RefCell<AppState>>, target: PathBuf) {
    let cancel = Arc::new(AtomicBool::new(false));
    let tx = {
        let mut s = st.borrow_mut();
        if s.is_scanning {
            return;
        }
        s.is_scanning = true;
        s.scan_cancel = Some(Arc::clone(&cancel));
        s.cfg.last_scan_dir = Some(target.clone());
        let _ = s.cfg.save();
        s.btn_scan.set_label("⏹ בטל סריקה");
        s.btn_scan.remove_css_class("suggested-action");
        s.btn_scan.add_css_class("destructive-action");
        s.scan_status_label.set_text("סורק תיקייה...");
        s.ui_tx.clone()
    };

    thread::spawn(move || {
        let tx_prog = tx.clone();
        let res = treemap::scan_directory(&target, &cancel, |p| {
            let _ = tx_prog.send_blocking(UiEvent::ScanTick(p));
        })
        .map_err(|e| e.to_string());
        let _ = tx.send_blocking(UiEvent::ScanDone(res));
    });
}

fn setup_treemap_drawing(st: &Rc<RefCell<AppState>>) {
    let area = st.borrow().treemap_area.clone();

    {
        let st = Rc::clone(st);
        area.set_draw_func(move |_da, cr, w, h| {
            let bounds = Rect {
                x: 4.0,
                y: 4.0,
                w: (w as f64 - 8.0).max(0.0),
                h: (h as f64 - 8.0).max(0.0),
            };
            let (tiles, hovered) = {
                let mut s = st.borrow_mut();
                let new_tiles = match (&s.scan_result, &s.current_view_dir) {
                    (Some(scan), Some(cur)) => {
                        let node = treemap::find_node(&scan.root, cur);
                        treemap::compute_treemap(node, bounds)
                    }
                    _ => Vec::new(),
                };
                s.current_tiles = new_tiles.clone();
                (new_tiles, s.hovered_tile_idx)
            };

            if tiles.is_empty() {
                cr.set_source_rgba(0.5, 0.5, 0.5, 0.08);
                cr.rectangle(0.0, 0.0, w as f64, h as f64);
                let _ = cr.fill();
                return;
            }

            for (i, tile) in tiles.iter().enumerate() {
                let pad = 2.0;
                let rx = tile.rect.x + pad;
                let ry = tile.rect.y + pad;
                let rw = (tile.rect.w - pad * 2.0).max(1.0);
                let rh = (tile.rect.h - pad * 2.0).max(1.0);

                let (r, g, b) = TILE_PALETTE[tile.color_idx % TILE_PALETTE.len()];
                let is_hov = hovered == Some(i);
                let alpha = if is_hov { 0.96 } else if tile.is_dir { 0.80 } else { 0.62 };

                cr.set_source_rgba(r, g, b, alpha);
                cr.rectangle(rx, ry, rw, rh);
                let _ = cr.fill();

                cr.set_source_rgba(
                    1.0,
                    1.0,
                    1.0,
                    if is_hov { 0.90 } else { 0.22 },
                );
                cr.set_line_width(if is_hov { 2.0 } else { 1.0 });
                cr.rectangle(rx, ry, rw, rh);
                let _ = cr.stroke();

                // Draw clean label when tile is large enough
                if rw > 72.0 && rh > 28.0 {
                    let _ = cr.save();
                    cr.rectangle(rx + 4.0, ry + 2.0, rw - 8.0, rh - 4.0);
                    cr.clip();

                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
                    cr.select_font_face(
                        "Sans",
                        gtk::cairo::FontSlant::Normal,
                        gtk::cairo::FontWeight::Bold,
                    );
                    cr.set_font_size(12.0);
                    cr.move_to(rx + 7.0, ry + 18.0);
                    let display_name = if tile.is_dir {
                        format!("{}/", tile.name)
                    } else {
                        tile.name.clone()
                    };
                    let _ = cr.show_text(&display_name);

                    if rh > 42.0 {
                        cr.select_font_face(
                            "Sans",
                            gtk::cairo::FontSlant::Normal,
                            gtk::cairo::FontWeight::Normal,
                        );
                        cr.set_font_size(11.0);
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.85);
                        cr.move_to(rx + 7.0, ry + 34.0);
                        let sz = format!(
                            "{} ({:.1}%)",
                            smart::format_bytes(tile.size),
                            tile.fraction * 100.0
                        );
                        let _ = cr.show_text(&sz);
                    }
                    let _ = cr.restore();
                }
            }
        });
    }

    // Hover motion tracking
    let motion = gtk::EventControllerMotion::new();
    {
        let st = Rc::clone(st);
        motion.connect_motion(move |_, x, y| {
            let found = {
                let s = st.borrow();
                s.current_tiles.iter().enumerate().find_map(|(i, t)| {
                    if x >= t.rect.x
                        && x <= t.rect.x + t.rect.w
                        && y >= t.rect.y
                        && y <= t.rect.y + t.rect.h
                    {
                        Some((i, t.clone()))
                    } else {
                        None
                    }
                })
            };
            let mut s = st.borrow_mut();
            let new_idx = found.as_ref().map(|(i, _)| *i);
            if s.hovered_tile_idx != new_idx {
                s.hovered_tile_idx = new_idx;
                if let Some((_, tile)) = found {
                    s.treemap_hover_label.set_text(&format!(
                        "{}{}  •  {} ({:.1}%)",
                        tile.path.display(),
                        if tile.is_dir { " [לחץ לכניסה]" } else { "" },
                        smart::format_bytes(tile.size),
                        tile.fraction * 100.0
                    ));
                } else {
                    s.treemap_hover_label.set_text(
                        "עבור עם העכבר מעל בלוק כדי לראות פרטים • לחץ על תיקייה כדי להיכנס פנימה",
                    );
                }
                s.treemap_area.queue_draw();
            }
        });
    }
    {
        let st = Rc::clone(st);
        motion.connect_leave(move |_| {
            let mut s = st.borrow_mut();
            if s.hovered_tile_idx.is_some() {
                s.hovered_tile_idx = None;
                s.treemap_area.queue_draw();
            }
        });
    }
    area.add_controller(motion);

    // Click to drill down into folder tile
    let click = gtk::GestureClick::new();
    {
        let st = Rc::clone(st);
        click.connect_released(move |_, _n, x, y| {
            let target_dir = {
                let s = st.borrow();
                s.current_tiles.iter().find_map(|t| {
                    if t.is_dir
                        && x >= t.rect.x
                        && x <= t.rect.x + t.rect.w
                        && y >= t.rect.y
                        && y <= t.rect.y + t.rect.h
                    {
                        Some(t.path.clone())
                    } else {
                        None
                    }
                })
            };
            if let Some(dir) = target_dir {
                st.borrow_mut().current_view_dir = Some(dir);
                refresh_treemap_view(&st);
            }
        });
    }
    area.add_controller(click);
}

fn refresh_treemap_view(st: &Rc<RefCell<AppState>>) {
    let (area, list, cur_opt, root_opt, btn_up, btn_open, path_lbl) = {
        let s = st.borrow();
        (
            s.treemap_area.clone(),
            s.treemap_items_list.clone(),
            s.current_view_dir.clone(),
            s.scan_result.as_ref().map(|r| r.root.clone()),
            s.btn_up_dir.clone(),
            s.btn_open_dir.clone(),
            s.scan_path_label.clone(),
        )
    };

    area.queue_draw();
    clear_listbox(&list);

    let (Some(root), Some(cur)) = (root_opt, cur_opt) else {
        btn_up.set_sensitive(false);
        btn_open.set_sensitive(false);
        return;
    };

    btn_up.set_sensitive(cur != root.path);
    btn_open.set_sensitive(true);
    path_lbl.set_text(&cur.display().to_string());

    let node = treemap::find_node(&root, &cur);
    let total = node.size.max(1) as f64;

    for ch in node.children.iter().take(40) {
        let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        hbox.set_margin_top(6);
        hbox.set_margin_bottom(6);
        hbox.set_margin_start(12);
        hbox.set_margin_end(12);

        let ic = gtk::Image::from_icon_name(if ch.is_dir {
            "folder-symbolic"
        } else {
            "text-x-generic-symbolic"
        });
        hbox.append(&ic);

        let name = gtk::Label::new(Some(&ch.name));
        name.set_hexpand(true);
        name.set_halign(gtk::Align::Start);
        name.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        hbox.append(&name);

        let pct = (ch.size as f64 / total) * 100.0;
        let sz_lbl = gtk::Label::new(Some(&format!(
            "{}  ({:.1}%)",
            smart::format_bytes(ch.size),
            pct
        )));
        sz_lbl.add_css_class("ds-mono");
        sz_lbl.add_css_class("ds-muted");
        hbox.append(&sz_lbl);

        if ch.is_dir {
            let btn_in = gtk::Button::builder()
                .icon_name("go-next-symbolic")
                .tooltip_text("היכנס לתיקייה")
                .build();
            let st_ref = Rc::clone(st);
            let p = ch.path.clone();
            btn_in.connect_clicked(move |_| {
                st_ref.borrow_mut().current_view_dir = Some(p.clone());
                refresh_treemap_view(&st_ref);
            });
            hbox.append(&btn_in);
        }

        let btn_trash = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text("העבר לאשפה (ניתן לשחזר)")
            .build();
        {
            let st_ref = Rc::clone(st);
            let p = ch.path.clone();
            let item_name = ch.name.clone();
            let item_sz = smart::format_bytes(ch.size);
            btn_trash.connect_clicked(move |_| {
                let win = st_ref.borrow().window.clone();
                let dlg = adw::AlertDialog::new(
                    Some("העברה לאשפה?"),
                    Some(&format!(
                        "להעביר את \"{item_name}\" ({item_sz}) לאשפה?\n({})",
                        p.display()
                    )),
                );
                dlg.add_responses(&[("cancel", "ביטול"), ("trash", "העבר לאשפה")]);
                dlg.set_response_appearance("trash", adw::ResponseAppearance::Destructive);
                dlg.set_default_response(Some("cancel"));
                let st2 = Rc::clone(&st_ref);
                let p2 = p.clone();
                dlg.choose(Some(&win), Option::<&gio::Cancellable>::None, move |resp| {
                    if resp == "trash" {
                        let f = gio::File::for_path(&p2);
                        match f.trash(gio::Cancellable::NONE) {
                            Ok(()) => {
                                st2.borrow()
                                    .toast_overlay
                                    .add_toast(adw::Toast::new("הועבר לאשפה בהצלחה"));
                                let scan_root = st2.borrow().scan_target.clone();
                                start_directory_scan(&st2, scan_root);
                            }
                            Err(e) => {
                                let w = st2.borrow().window.clone();
                                show_alert(&w, "שגיאה בהעברה לאשפה", &e.to_string());
                            }
                        }
                    }
                });
            });
        }
        hbox.append(&btn_trash);

        let row = gtk::ListBoxRow::new();
        row.set_child(Some(&hbox));
        list.append(&row);
    }
}

// ============================================================================
// Tab 3: Benchmark Worker & History
// ============================================================================

fn start_benchmark_worker(st: &Rc<RefCell<AppState>>) {
    let cancel = Arc::new(AtomicBool::new(false));
    let (target, size_mb, tx) = {
        let mut s = st.borrow_mut();
        if s.is_benchmarking {
            return;
        }
        s.is_benchmarking = true;
        s.bench_cancel = Some(Arc::clone(&cancel));
        s.btn_bench.set_label("⏹ בטל");
        s.btn_bench.remove_css_class("suggested-action");
        s.btn_bench.add_css_class("destructive-action");
        s.bench_progress.set_fraction(0.02);
        s.bench_status.set_text("מכין קובץ בנצ׳מרק...");
        (s.bench_target.clone(), s.cfg.bench_size_mb, s.ui_tx.clone())
    };

    thread::spawn(move || {
        let tx_p = tx.clone();
        let res = bench::run_benchmark(&target, size_mb, &cancel, |p| {
            let _ = tx_p.send_blocking(UiEvent::BenchTick(p));
        })
        .map_err(|e| e.to_string());
        let _ = tx.send_blocking(UiEvent::BenchDone(res));
    });
}

fn render_bench_history(st: &Rc<RefCell<AppState>>) {
    let (list, history) = {
        let s = st.borrow();
        (s.bench_history_list.clone(), s.bench_history.clone())
    };
    clear_listbox(&list);

    for r in &history {
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&format!(
                "{} ({} MB • {})",
                r.target_dir, r.test_size_mb, r.timestamp
            )))
            .subtitle(glib::markup_escape_text(&format!(
                "SEQ R: {:.1} MB/s  •  SEQ W: {:.1} MB/s  •  RND4K R: {:.0} IOPS  •  RND4K W: {:.0} IOPS",
                r.seq_read_mb_s, r.seq_write_mb_s, r.rnd4k_read_iops, r.rnd4k_write_iops
            )))
            .build();
        list.append(&row);
    }
}

// ============================================================================
// Tab 4: USB Verifier Worker & Verdict
// ============================================================================

fn start_usb_verify_worker(st: &Rc<RefCell<AppState>>) {
    let target_opt = st.borrow().verify_target.clone();
    let Some(target) = target_opt else {
        let win = st.borrow().window.clone();
        show_alert(
            &win,
            "לא נבחר כונן",
            "חבר כונן USB מעוגן או לחץ על ״בחר תיקיית כונן...״.",
        );
        return;
    };

    let scope = match st.borrow().verify_scope_combo.selected() {
        1 => VerifyScope::Medium1Gb,
        2 => VerifyScope::FullFreeSpace,
        _ => VerifyScope::Quick256Mb,
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let tx = {
        let mut s = st.borrow_mut();
        if s.is_verifying {
            return;
        }
        s.is_verifying = true;
        s.verify_cancel = Some(Arc::clone(&cancel));
        s.btn_verify.set_label("⏹ בטל בדיקה");
        s.btn_verify.remove_css_class("suggested-action");
        s.btn_verify.add_css_class("destructive-action");
        s.verify_progress.set_fraction(0.02);
        s.verify_phase.set_text("מתחיל כתיבת בלוקים ייחודיים...");
        s.verify_verdict_box.set_visible(false);
        s.ui_tx.clone()
    };

    thread::spawn(move || {
        let tx_p = tx.clone();
        let res = usb_verify::verify_flash_capacity(&target, scope, &cancel, |p| {
            let _ = tx_p.send_blocking(UiEvent::VerifyTick(p));
        })
        .map_err(|e| e.to_string());
        let _ = tx.send_blocking(UiEvent::VerifyDone(res));
    });
}

fn render_verify_verdict(st: &Rc<RefCell<AppState>>, report: &VerifyReport) {
    let s = st.borrow();
    s.verify_progress.set_fraction(1.0);
    s.verify_phase.set_text("הבדיקה הושלמה — כל קבצי הבדיקה הזמניים נמחקו.");
    s.verify_pill_bad
        .set_text(&format!("בייטים פגומים: {}", report.corrupted_bytes));

    let vbox = &s.verify_verdict_box;
    clear_box(vbox);
    vbox.remove_css_class("ds-verdict-pass");
    vbox.remove_css_class("ds-verdict-fail");
    vbox.add_css_class(if report.passed {
        "ds-verdict-pass"
    } else {
        "ds-verdict-fail"
    });

    let headline = gtk::Label::new(Some(if report.passed {
        "✅ הכונן תקין ומקורי — 0 שגיאות אימות!"
    } else {
        "🚨 אזהרה: זוהו שגיאות כתיבה / כונן מזויף או תקול!"
    }));
    headline.set_halign(gtk::Align::Start);
    headline.add_css_class("ds-hero-title");

    let details = if report.passed {
        format!(
            "אומתו {} בהצלחה (ביט-אחר-ביט) ב-{}  •  מהירות כתיבה ממוצעת: {:.1} MB/s  •  מהירות קריאה ממוצעת: {:.1} MB/s",
            smart::format_bytes(report.total_tested_bytes),
            report.target_dir,
            report.avg_write_mb_s,
            report.avg_read_mb_s
        )
    } else {
        format!(
            "נבדקו {} • תקינים: {} • פגומים: {} • שגיאה ראשונה בהיסט: {} • כתיבה {:.1} MB/s • קריאה {:.1} MB/s.\nמומלץ לא לשמור מידע חשוב על כונן זה!",
            smart::format_bytes(report.total_tested_bytes),
            smart::format_bytes(report.verified_ok_bytes),
            smart::format_bytes(report.corrupted_bytes),
            report
                .first_bad_offset
                .map(smart::format_bytes)
                .unwrap_or_else(|| "—".into()),
            report.avg_write_mb_s,
            report.avg_read_mb_s
        )
    };
    let lbl_det = gtk::Label::new(Some(&details));
    lbl_det.set_halign(gtk::Align::Start);
    lbl_det.set_wrap(true);
    lbl_det.set_selectable(true);

    vbox.append(&headline);
    vbox.append(&lbl_det);
    vbox.set_visible(true);
}

// ============================================================================
// Dialogs & Helpers
// ============================================================================

#[derive(Clone, Copy)]
enum FolderTarget {
    Scan,
    Bench,
    Verify,
}

fn pick_folder_for(st: &Rc<RefCell<AppState>>, target: FolderTarget) {
    let win = st.borrow().window.clone();
    let dlg = gtk::FileDialog::builder()
        .title("בחר תיקייה / נקודת עגינה")
        .modal(true)
        .build();
    let st_ref = Rc::clone(st);
    dlg.select_folder(Some(&win), Option::<&gio::Cancellable>::None, move |res| {
        if let Ok(file) = res
            && let Some(path) = file.path() {
                let mut s = st_ref.borrow_mut();
                match target {
                    FolderTarget::Scan => {
                        s.scan_target = path.clone();
                        s.scan_path_label.set_text(&path.display().to_string());
                    }
                    FolderTarget::Bench => {
                        s.bench_target = path.clone();
                        s.bench_status
                            .set_text(&format!("יעד נבחר: {}", path.display()));
                    }
                    FolderTarget::Verify => {
                        s.verify_target = Some(path.clone());
                        let free_s = smart::statvfs_usage(&path.to_string_lossy())
                            .map(|(_, f)| format!(" ({} פנוי)", smart::format_bytes(f)))
                            .unwrap_or_default();
                        s.verify_target_label
                            .set_text(&format!("{}{}", path.display(), free_s));
                    }
                }
            }
    });
}

fn export_health_report_dialog(st: &Rc<RefCell<AppState>>) {
    let (win, drives, fahrenheit) = {
        let s = st.borrow();
        (s.window.clone(), s.drives.clone(), s.cfg.temp_fahrenheit)
    };
    let report = smart::export_markdown_report(&drives, fahrenheit);

    let dlg = gtk::FileDialog::builder()
        .title("שמור דוח בריאות דיסקים")
        .initial_name("drivesense-report.md")
        .modal(true)
        .build();

    let st_ref = Rc::clone(st);
    dlg.save(Some(&win), Option::<&gio::Cancellable>::None, move |res| {
        if let Ok(file) = res
            && let Some(path) = file.path() {
                match std::fs::write(&path, &report) {
                    Ok(()) => {
                        st_ref.borrow().toast_overlay.add_toast(adw::Toast::new(&format!(
                            "הדוח נשמר: {}",
                            path.display()
                        )));
                    }
                    Err(e) => {
                        let w = st_ref.borrow().window.clone();
                        show_alert(&w, "שגיאה בשמירת הדוח", &e.to_string());
                    }
                }
            }
    });
}

fn open_about_dialog(st: &Rc<RefCell<AppState>>) {
    let win = st.borrow().window.clone();
    let header = adw::HeaderBar::new();
    header.add_css_class("ds-header");

    let content = gtk::Box::new(gtk::Orientation::Vertical, 14);
    content.set_margin_top(16);
    content.set_margin_bottom(22);
    content.set_margin_start(22);
    content.set_margin_end(22);

    let icon = gtk::Image::from_icon_name("drive-harddisk-solidstate-symbolic");
    icon.set_pixel_size(64);
    icon.add_css_class("accent");

    let hero = gtk::Label::new(Some("DriveSense 1.0"));
    hero.add_css_class("ds-hero-title");

    let tagline = gtk::Label::new(Some(
        "Modern Rust + GTK 4 + libadwaita Disk Health, Space Treemap,\nStorage Benchmark & Fake USB Verifier",
    ));
    tagline.set_justify(gtk::Justification::Center);
    tagline.set_wrap(true);

    let dev_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    dev_card.add_css_class("about-dev-card");

    let lbl_role = gtk::Label::new(Some("Developer / אודות המפתח"));
    lbl_role.set_halign(gtk::Align::Start);
    lbl_role.add_css_class("ds-muted");

    let lbl_name = gtk::Label::new(Some("Shay Kadosh — Studio Desktop Suite"));
    lbl_name.set_halign(gtk::Align::Start);
    lbl_name.add_css_class("ds-section-title");

    let lbl_feat = gtk::Label::new(Some(
        "• Zero-Password Live NVMe & SATA S.M.A.R.T. via UDisks2 D-Bus\n\
         • Interactive Squarified Disk Space Treemap with Safe Trash\n\
         • Non-Destructive SEQ1M & RND4K Storage Benchmark (Cache-Evicted)\n\
         • F3-Style Fake / Failing USB Flash Capacity Verifier\n\
         • 12 Studio Color Themes + Markdown Health Report Export",
    ));
    lbl_feat.set_halign(gtk::Align::Start);
    lbl_feat.set_wrap(true);

    dev_card.append(&lbl_role);
    dev_card.append(&lbl_name);
    dev_card.append(&lbl_feat);

    let btn_ok = gtk::Button::with_label("Close / סגור");
    btn_ok.add_css_class("pill");
    btn_ok.set_halign(gtk::Align::Center);

    content.append(&icon);
    content.append(&hero);
    content.append(&tagline);
    content.append(&dev_card);
    content.append(&btn_ok);

    let tb = adw::ToolbarView::new();
    tb.add_top_bar(&header);
    tb.set_content(Some(&content));

    let dlg = adw::Dialog::builder()
        .title("About DriveSense")
        .content_width(460)
        .child(&tb)
        .build();
    dlg.add_css_class("ds-dialog");

    {
        let d = dlg.clone();
        btn_ok.connect_clicked(move |_| {
            d.close();
        });
    }
    dlg.present(Some(&win));
}

fn open_path_in_file_manager(win: &adw::ApplicationWindow, path: &Path) {
    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
    launcher.launch(Some(win), gio::Cancellable::NONE, |_| {});
}

fn show_alert(win: &adw::ApplicationWindow, heading: &str, body: &str) {
    let dlg = adw::AlertDialog::new(Some(heading), Some(body));
    dlg.add_response("ok", "אישור");
    dlg.set_default_response(Some("ok"));
    dlg.set_close_response("ok");
    dlg.choose(Some(win), Option::<&gio::Cancellable>::None, |_| {});
}

fn clear_box(b: &gtk::Box) {
    while let Some(child) = b.first_child() {
        b.remove(&child);
    }
}

fn clear_listbox(lb: &gtk::ListBox) {
    while let Some(child) = lb.first_child() {
        lb.remove(&child);
    }
}
