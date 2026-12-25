// ============================================================================
// themes.rs — 12 Studio Color Themes + Crisp Telemetry Styling (DriveSense)
// ============================================================================

use adw::ColorScheme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ThemeScheme {
    Auto,
    Dark,
    Light,
}

#[derive(Clone, Copy)]
pub struct StudioTheme {
    pub name: &'static str,
    pub scheme: ThemeScheme,
    pub use_custom_palette: bool,
    pub bg: &'static str,
    pub card: &'static str,
    pub header: &'static str,
    pub text: &'static str,
    pub muted: &'static str,
    pub accent: &'static str,
    pub accent_fg: &'static str,
    pub border: &'static str,
}

pub const ALL_THEMES: &[StudioTheme] = &[
    StudioTheme {
        name: "Adwaita Auto",
        scheme: ThemeScheme::Auto,
        use_custom_palette: false,
        bg: "@window_bg_color",
        card: "@card_bg_color",
        header: "@headerbar_bg_color",
        text: "@window_fg_color",
        muted: "alpha(@window_fg_color, 0.72)",
        accent: "@accent_bg_color",
        accent_fg: "@accent_fg_color",
        border: "alpha(@window_fg_color, 0.14)",
    },
    StudioTheme {
        name: "Adwaita Dark",
        scheme: ThemeScheme::Dark,
        use_custom_palette: false,
        bg: "@window_bg_color",
        card: "@card_bg_color",
        header: "@headerbar_bg_color",
        text: "@window_fg_color",
        muted: "alpha(@window_fg_color, 0.72)",
        accent: "@accent_bg_color",
        accent_fg: "@accent_fg_color",
        border: "alpha(@window_fg_color, 0.14)",
    },
    StudioTheme {
        name: "Adwaita Light",
        scheme: ThemeScheme::Light,
        use_custom_palette: false,
        bg: "@window_bg_color",
        card: "@card_bg_color",
        header: "@headerbar_bg_color",
        text: "@window_fg_color",
        muted: "alpha(@window_fg_color, 0.72)",
        accent: "@accent_bg_color",
        accent_fg: "@accent_fg_color",
        border: "alpha(@window_fg_color, 0.14)",
    },
    StudioTheme {
        name: "Catppuccin Mocha",
        scheme: ThemeScheme::Dark,
        use_custom_palette: true,
        bg: "#1e1e2e",
        card: "#282839",
        header: "#181825",
        text: "#cdd6f4",
        muted: "#a6adc8",
        accent: "#89b4fa",
        accent_fg: "#11111b",
        border: "#36384d",
    },
    StudioTheme {
        name: "Catppuccin Latte",
        scheme: ThemeScheme::Light,
        use_custom_palette: true,
        bg: "#eff1f5",
        card: "#ffffff",
        header: "#dce0e8",
        text: "#4c4f69",
        muted: "#6c6f85",
        accent: "#1e66f5",
        accent_fg: "#ffffff",
        border: "#ccd0da",
    },
    StudioTheme {
        name: "Nord",
        scheme: ThemeScheme::Dark,
        use_custom_palette: true,
        bg: "#2e3440",
        card: "#3b4252",
        header: "#242933",
        text: "#eceff4",
        muted: "#b8c2d1",
        accent: "#88c0d0",
        accent_fg: "#1e222a",
        border: "#4c566a",
    },
    StudioTheme {
        name: "Tokyo Night",
        scheme: ThemeScheme::Dark,
        use_custom_palette: true,
        bg: "#1a1b26",
        card: "#24283b",
        header: "#13141c",
        text: "#c0caf5",
        muted: "#9aa5ce",
        accent: "#7aa2f7",
        accent_fg: "#15161e",
        border: "#323854",
    },
    StudioTheme {
        name: "Dracula",
        scheme: ThemeScheme::Dark,
        use_custom_palette: true,
        bg: "#282a36",
        card: "#313442",
        header: "#21222c",
        text: "#f8f8f2",
        muted: "#bdbfd1",
        accent: "#bd93f9",
        accent_fg: "#1b1c24",
        border: "#44475a",
    },
    StudioTheme {
        name: "Gruvbox Dark",
        scheme: ThemeScheme::Dark,
        use_custom_palette: true,
        bg: "#282828",
        card: "#32302f",
        header: "#1d2021",
        text: "#ebdbb2",
        muted: "#bdae93",
        accent: "#fe8019",
        accent_fg: "#1d2021",
        border: "#504945",
    },
    StudioTheme {
        name: "Gruvbox Light",
        scheme: ThemeScheme::Light,
        use_custom_palette: true,
        bg: "#fbf1c7",
        card: "#f2e5bc",
        header: "#ebdbb2",
        text: "#3c3836",
        muted: "#665c54",
        accent: "#af3a03",
        accent_fg: "#ffffff",
        border: "#d5c4a1",
    },
    StudioTheme {
        name: "Rose Pine",
        scheme: ThemeScheme::Dark,
        use_custom_palette: true,
        bg: "#191724",
        card: "#211f30",
        header: "#14121d",
        text: "#e0def4",
        muted: "#a9a3c2",
        accent: "#ebbcba",
        accent_fg: "#191724",
        border: "#34304a",
    },
    StudioTheme {
        name: "Sepia Warm",
        scheme: ThemeScheme::Light,
        use_custom_palette: true,
        bg: "#f4ecd8",
        card: "#fbf6ea",
        header: "#e3d6ba",
        text: "#3a2e1f",
        muted: "#6d5c45",
        accent: "#a45c2a",
        accent_fg: "#ffffff",
        border: "#d5c5a3",
    },
];

impl StudioTheme {
    pub fn by_index(idx: usize) -> &'static Self {
        &ALL_THEMES[idx % ALL_THEMES.len()]
    }

    pub fn apply_adwaita(&self) {
        let mgr = adw::StyleManager::default();
        mgr.set_color_scheme(match self.scheme {
            ThemeScheme::Auto => ColorScheme::Default,
            ThemeScheme::Dark => ColorScheme::ForceDark,
            ThemeScheme::Light => ColorScheme::ForceLight,
        });
    }

    pub fn to_gtk_css(&self) -> String {
        let palette_rules = if self.use_custom_palette {
            format!(
                r#"
                window.ds-win,
                dialog.ds-dialog {{
                    background-color: {bg};
                    color: {text};
                }}
                headerbar.ds-header {{
                    background-color: {header};
                    color: {text};
                    border-bottom: 1px solid {border};
                }}
                .ds-sidebar {{
                    background-color: {header};
                    border-right: 1px solid {border};
                }}
                list.boxed-list,
                .ds-card,
                .about-dev-card {{
                    background-color: {card};
                    color: {text};
                    border: 1px solid {border};
                    border-radius: 14px;
                }}
                list.boxed-list > row {{
                    background-color: {card};
                    color: {text};
                    border-color: {border};
                }}
                list.boxed-list > row:hover {{
                    background-color: alpha({text}, 0.05);
                }}
                progressbar > trough {{
                    background-color: {border};
                    min-height: 9px;
                    border-radius: 99px;
                }}
                progressbar > trough > progress {{
                    background-color: {accent};
                    min-height: 9px;
                    border-radius: 99px;
                }}
                button.ds-primary-btn {{
                    background-color: {accent};
                    color: {accent_fg};
                }}
                .ds-pill {{
                    background-color: {card};
                    color: {text};
                    border: 1px solid {border};
                }}
                .ds-muted {{
                    color: {muted};
                }}
                "#,
                bg = self.bg,
                card = self.card,
                header = self.header,
                text = self.text,
                muted = self.muted,
                accent = self.accent,
                accent_fg = self.accent_fg,
                border = self.border,
            )
        } else {
            r#"
            .ds-sidebar {
                background-color: alpha(@window_fg_color, 0.03);
                border-right: 1px solid alpha(@window_fg_color, 0.12);
            }
            .ds-card,
            .about-dev-card {
                background-color: @card_bg_color;
                border: 1px solid alpha(@window_fg_color, 0.14);
                border-radius: 14px;
            }
            progressbar > trough {
                min-height: 9px;
                border-radius: 99px;
            }
            progressbar > trough > progress {
                min-height: 9px;
                border-radius: 99px;
            }
            .ds-pill {
                background-color: @card_bg_color;
                border: 1px solid alpha(@window_fg_color, 0.14);
            }
            .ds-muted {
                opacity: 0.72;
            }
            "#
            .to_string()
        };

        format!(
            r#"
            window.ds-win,
            dialog.ds-dialog {{
                font-family: "Adwaita Sans", "Heebo", "Inter", "Noto Sans Hebrew", sans-serif;
                font-size: 14px;
            }}
            headerbar.ds-header .title {{
                font-weight: 800;
                font-size: 16px;
            }}
            .ds-card {{
                padding: 14px 16px;
            }}
            .about-dev-card {{
                padding: 16px;
            }}
            .ds-section-title {{
                font-weight: 800;
                font-size: 15px;
            }}
            .ds-hero-title {{
                font-weight: 800;
                font-size: 20px;
            }}
            .ds-kpi-label {{
                font-size: 12px;
                font-weight: 600;
                opacity: 0.75;
            }}
            .ds-kpi-value {{
                font-size: 22px;
                font-weight: 800;
                font-feature-settings: "tnum";
            }}
            .ds-mono {{
                font-family: "JetBrains Mono", "Cascadia Code", "DejaVu Sans Mono", monospace;
                font-feature-settings: "tnum";
            }}
            .ds-pill {{
                border-radius: 99px;
                padding: 3px 10px;
                font-size: 12px;
                font-weight: 700;
                font-feature-settings: "tnum";
            }}
            .ds-badge-good {{
                background-color: alpha(#2ec27e, 0.20);
                color: #2ec27e;
                border: 1px solid alpha(#2ec27e, 0.45);
                border-radius: 99px;
                padding: 3px 10px;
                font-weight: 800;
                font-size: 12px;
            }}
            .ds-badge-warn {{
                background-color: alpha(#f5c211, 0.22);
                color: #e5a50a;
                border: 1px solid alpha(#f5c211, 0.50);
                border-radius: 99px;
                padding: 3px 10px;
                font-weight: 800;
                font-size: 12px;
            }}
            .ds-badge-crit {{
                background-color: alpha(#e01b24, 0.22);
                color: #f66151;
                border: 1px solid alpha(#e01b24, 0.50);
                border-radius: 99px;
                padding: 3px 10px;
                font-weight: 800;
                font-size: 12px;
            }}
            .ds-badge-neutral {{
                background-color: alpha(@window_fg_color, 0.10);
                border: 1px solid alpha(@window_fg_color, 0.18);
                border-radius: 99px;
                padding: 3px 10px;
                font-weight: 700;
                font-size: 12px;
            }}
            button.ds-primary-btn {{
                font-weight: 800;
                font-size: 15px;
                min-height: 44px;
                padding: 8px 24px;
                border-radius: 99px;
            }}
            .ds-drive-row {{
                padding: 10px 12px;
                border-radius: 10px;
            }}
            .ds-verdict-pass {{
                background-color: alpha(#2ec27e, 0.16);
                border: 1px solid alpha(#2ec27e, 0.45);
                border-radius: 14px;
                padding: 14px 16px;
            }}
            .ds-verdict-fail {{
                background-color: alpha(#e01b24, 0.18);
                border: 1px solid alpha(#e01b24, 0.50);
                border-radius: 14px;
                padding: 14px 16px;
            }}
            .ds-treemap-frame {{
                border: 1px solid alpha(@window_fg_color, 0.16);
                border-radius: 12px;
            }}

            {palette_rules}
            "#,
            palette_rules = palette_rules,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_twelve_themes_generate_css() {
        assert_eq!(ALL_THEMES.len(), 12);
        for (i, t) in ALL_THEMES.iter().enumerate() {
            let css = StudioTheme::by_index(i).to_gtk_css();
            assert!(!css.is_empty(), "empty css for {}", t.name);
            assert!(css.contains("ds-card"));
            assert!(css.contains("ds-badge-good"));
        }
    }
}
