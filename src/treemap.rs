// ============================================================================
// treemap.rs — Fast Disk Space Analyzer & Squarified Treemap Layout Engine
// ============================================================================

use anyhow::{Result, bail};
use std::collections::{HashMap, HashSet};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use walkdir::WalkDir;

#[derive(Debug, Clone)]
pub struct SpaceNode {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub file_count: usize,
    pub is_dir: bool,
    pub children: Vec<SpaceNode>,
}

#[derive(Debug, Clone)]
pub struct ScanProgress {
    pub files_scanned: usize,
    pub total_bytes: u64,
    pub current_path: String,
}

#[derive(Debug, Clone)]
pub struct ScanResult {
    pub root: SpaceNode,
    pub largest_files: Vec<(PathBuf, u64)>,
    pub elapsed_ms: u128,
}

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone)]
pub struct TreemapTile {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub is_dir: bool,
    pub rect: Rect,
    pub color_idx: usize,
    pub fraction: f64,
}

const VIRTUAL_MOUNTS: &[&str] = &["/proc", "/sys", "/dev", "/run"];

/// Scans `root` safely without crossing into virtual filesystems and deduplicating hardlinks.
pub fn scan_directory<F>(
    root: &Path,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<ScanResult>
where
    F: FnMut(ScanProgress),
{
    if !root.exists() {
        bail!("Path does not exist: {}", root.display());
    }
    let root_canon = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let root_dev = std::fs::symlink_metadata(&root_canon)
        .map(|m| m.dev())
        .unwrap_or(0);

    let start = Instant::now();
    let mut last_emit = Instant::now();
    let mut seen_inodes: HashSet<(u64, u64)> = HashSet::new();
    let mut files_scanned = 0usize;
    let mut total_bytes = 0u64;
    let mut largest_files: Vec<(PathBuf, u64)> = Vec::new();

    // Map dir_path -> direct children (files + child dirs tracked in tree build)
    let mut dir_files: HashMap<PathBuf, Vec<SpaceNode>> = HashMap::new();
    let mut dir_subdirs: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    dir_files.insert(root_canon.clone(), Vec::new());

    let walker = WalkDir::new(&root_canon)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| {
            let p = e.path();
            if p == root_canon {
                return true;
            }
            if let Some(s) = p.to_str()
                && VIRTUAL_MOUNTS.contains(&s) {
                    return false;
                }
            // Stay on same filesystem when scanning root `/`
            if root_canon == Path::new("/")
                && let Ok(m) = e.metadata()
                    && m.dev() != root_dev {
                        return false;
                    }
            true
        });

    for entry in walker.flatten() {
        if cancel.load(Ordering::Relaxed) {
            bail!("Directory scan cancelled");
        }
        let p = entry.path().to_path_buf();
        if p == root_canon {
            continue;
        }
        let ft = entry.file_type();
        if ft.is_symlink() {
            continue;
        }

        if ft.is_dir() {
            dir_files.entry(p.clone()).or_default();
            if let Some(parent) = p.parent() {
                dir_subdirs
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(p.clone());
            }
        } else if ft.is_file() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            // Deduplicate hardlinks so total space is accurate
            if meta.nlink() > 1 && !seen_inodes.insert((meta.dev(), meta.ino())) {
                continue;
            }
            let sz = meta.len();
            files_scanned += 1;
            total_bytes = total_bytes.saturating_add(sz);

            if let Some(parent) = p.parent() {
                let name = p
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                dir_files
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(SpaceNode {
                        name,
                        path: p.clone(),
                        size: sz,
                        file_count: 1,
                        is_dir: false,
                        children: Vec::new(),
                    });
            }

            // Track top 50 largest files
            if largest_files.len() < 50 {
                largest_files.push((p.clone(), sz));
                if largest_files.len() == 50 {
                    largest_files.sort_by_key(|a| std::cmp::Reverse(a.1));
                }
            } else if sz > largest_files.last().map(|x| x.1).unwrap_or(0) {
                largest_files.pop();
                largest_files.push((p.clone(), sz));
                largest_files.sort_by_key(|a| std::cmp::Reverse(a.1));
            }

            if last_emit.elapsed() >= Duration::from_millis(80) {
                on_progress(ScanProgress {
                    files_scanned,
                    total_bytes,
                    current_path: p.display().to_string(),
                });
                last_emit = Instant::now();
            }
        }
    }

    largest_files.sort_by_key(|a| std::cmp::Reverse(a.1));
    let root_node = build_tree(&root_canon, &mut dir_files, &mut dir_subdirs);

    Ok(ScanResult {
        root: root_node,
        largest_files,
        elapsed_ms: start.elapsed().as_millis(),
    })
}

fn build_tree(
    dir: &Path,
    dir_files: &mut HashMap<PathBuf, Vec<SpaceNode>>,
    dir_subdirs: &mut HashMap<PathBuf, Vec<PathBuf>>,
) -> SpaceNode {
    let mut children = dir_files.remove(dir).unwrap_or_default();
    let subdirs = dir_subdirs.remove(dir).unwrap_or_default();

    for sub in subdirs {
        let child = build_tree(&sub, dir_files, dir_subdirs);
        if child.size > 0 || child.file_count > 0 {
            children.push(child);
        }
    }

    children.sort_by_key(|a| std::cmp::Reverse(a.size));

    let size = children.iter().fold(0u64, |acc, c| acc.saturating_add(c.size));
    let file_count = children.iter().map(|c| c.file_count).sum();
    let name = dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| dir.display().to_string());

    SpaceNode {
        name,
        path: dir.to_path_buf(),
        size,
        file_count,
        is_dir: true,
        children,
    }
}

/// Finds a node inside the scanned tree matching `target`.
pub fn find_node<'a>(root: &'a SpaceNode, target: &Path) -> &'a SpaceNode {
    if root.path == target {
        return root;
    }
    for ch in &root.children {
        if ch.is_dir && target.starts_with(&ch.path) {
            return find_node(ch, target);
        }
    }
    root
}

/// Computes a clean Squarified Treemap layout (Bruls–Huizing–van Wijk algorithm)
/// capped to top 36 items + an "Other" bucket so tiles stay readable and fast.
pub fn compute_treemap(node: &SpaceNode, bounds: Rect) -> Vec<TreemapTile> {
    if node.size == 0 || bounds.w <= 2.0 || bounds.h <= 2.0 || node.children.is_empty() {
        return Vec::new();
    }

    let mut items: Vec<(String, PathBuf, u64, bool)> = Vec::new();
    let mut other_bytes = 0u64;
    for (idx, ch) in node.children.iter().enumerate() {
        if ch.size == 0 {
            continue;
        }
        if idx < 35 && (ch.size as f64 / node.size as f64) >= 0.003 {
            items.push((ch.name.clone(), ch.path.clone(), ch.size, ch.is_dir));
        } else {
            other_bytes = other_bytes.saturating_add(ch.size);
        }
    }
    if other_bytes > 0 {
        items.push((
            "קבצים ותיקיות קטנות יותר".to_string(),
            node.path.clone(),
            other_bytes,
            false,
        ));
    }

    let total: f64 = items.iter().map(|x| x.2 as f64).sum();
    if total <= 0.0 {
        return Vec::new();
    }

    let total_area = bounds.w * bounds.h;
    let areas: Vec<f64> = items
        .iter()
        .map(|x| (x.2 as f64 / total) * total_area)
        .collect();

    let mut rects: Vec<Rect> = vec![
        Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0
        };
        items.len()
    ];

    squarify(&areas, 0, bounds, &mut rects);

    items
        .into_iter()
        .enumerate()
        .map(|(i, (name, path, size, is_dir))| TreemapTile {
            name,
            path,
            size,
            is_dir,
            rect: rects[i],
            color_idx: i,
            fraction: size as f64 / total,
        })
        .collect()
}

fn squarify(areas: &[f64], start: usize, mut rem: Rect, out: &mut [Rect]) {
    let mut idx = start;
    while idx < areas.len() && rem.w > 0.5 && rem.h > 0.5 {
        let short_side = rem.w.min(rem.h);
        let mut row_end = idx + 1;
        let mut row_sum = areas[idx];
        let mut best_worst = worst_aspect(&areas[idx..row_end], row_sum, short_side);

        while row_end < areas.len() {
            let candidate_sum = row_sum + areas[row_end];
            let candidate_worst = worst_aspect(&areas[idx..=row_end], candidate_sum, short_side);
            if candidate_worst <= best_worst {
                row_sum = candidate_sum;
                best_worst = candidate_worst;
                row_end += 1;
            } else {
                break;
            }
        }

        // Lay out row along the shorter side
        if rem.w >= rem.h {
            let strip_w = (row_sum / rem.h).min(rem.w);
            let mut cy = rem.y;
            for i in idx..row_end {
                let h = if strip_w > 0.0 { areas[i] / strip_w } else { 0.0 };
                out[i] = Rect {
                    x: rem.x,
                    y: cy,
                    w: strip_w,
                    h,
                };
                cy += h;
            }
            rem.x += strip_w;
            rem.w -= strip_w;
        } else {
            let strip_h = (row_sum / rem.w).min(rem.h);
            let mut cx = rem.x;
            for i in idx..row_end {
                let w = if strip_h > 0.0 { areas[i] / strip_h } else { 0.0 };
                out[i] = Rect {
                    x: cx,
                    y: rem.y,
                    w,
                    h: strip_h,
                };
                cx += w;
            }
            rem.y += strip_h;
            rem.h -= strip_h;
        }

        idx = row_end;
    }
}

fn worst_aspect(row: &[f64], sum: f64, side: f64) -> f64 {
    if row.is_empty() || sum <= 0.0 || side <= 0.0 {
        return f64::INFINITY;
    }
    let s2 = side * side;
    let sum2 = sum * sum;
    let mut worst = 0.0f64;
    for &a in row {
        if a <= 0.0 {
            continue;
        }
        let r1 = (s2 * a) / sum2;
        let r2 = sum2 / (s2 * a);
        worst = worst.max(r1.max(r2));
    }
    worst
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn scans_and_lays_out_squarified_treemap() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ds_treemap_{nanos}"));
        fs::create_dir_all(dir.join("videos")).unwrap();
        fs::create_dir_all(dir.join("docs")).unwrap();
        fs::write(dir.join("videos/clip.bin"), vec![0u8; 4096]).unwrap();
        fs::write(dir.join("docs/notes.txt"), vec![1u8; 1024]).unwrap();

        let cancel = AtomicBool::new(false);
        let res = scan_directory(&dir, &cancel, |_| {}).unwrap();
        assert_eq!(res.root.size, 5120);
        assert_eq!(res.root.file_count, 2);

        let tiles = compute_treemap(
            &res.root,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 800.0,
                h: 400.0,
            },
        );
        assert_eq!(tiles.len(), 2);
        let total_area: f64 = tiles.iter().map(|t| t.rect.w * t.rect.h).sum();
        assert!((total_area - 800.0 * 400.0).abs() < 1.0);

        let _ = fs::remove_dir_all(&dir);
    }
}
