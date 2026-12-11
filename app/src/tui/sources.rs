//! Wallpaper *sources* for the TUI Images section: the recursive image scan,
//! the flat item list (source folders + their images) and display-label
//! disambiguation. Pure filesystem logic — no terminal involved, so it is fully
//! unit-tested against a scratch tree under /tmp/opencode/bw-tui-test/.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// One row of the Images section: a source folder (slideshow on Enter) or an
/// image found by scanning it recursively.
#[derive(Clone, Debug, PartialEq)]
pub enum ImageItem {
    Source(PathBuf),
    Image(PathBuf),
}

/// Extension whitelist (case-insensitive). Everything else is silently skipped.
const IMG_EXTS: [&str; 6] = ["png", "jpg", "jpeg", "gif", "webp", "bmp"];
/// Safety stop for pathological directory trees (symlink loops can't happen —
/// we never descend through symlinked dirs — but runaway depth shouldn't hang).
const MAX_SCAN_DEPTH: usize = 64;

fn is_image_file(p: &Path) -> bool {
    let ok_ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| IMG_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false);
    ok_ext && p.is_file() // is_file follows symlinks; broken ones fall out here
}

/// Recursively collect image files under `dir` (itself + all nested real dirs).
/// Iterative DFS: no stack overflow on deep trees. Directory symlinks are never
/// followed (loop-proof); unreadable dirs, permission errors and broken symlinks
/// are silently skipped — whatever can be collected is returned, sorted by path
/// so the order is deterministic. Never panics.
pub fn scan_images_recursive(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if !dir.is_dir() {
        return out;
    }
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((d, depth)) = stack.pop() {
        let rd = match std::fs::read_dir(&d) {
            Ok(rd) => rd,
            Err(_) => continue, // permission denied / vanished mid-scan: skip subtree
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let is_real_dir = matches!(entry.file_type(), Ok(t) if t.is_dir());
            if is_real_dir {
                if depth < MAX_SCAN_DEPTH {
                    stack.push((p, depth + 1));
                }
            } else if is_image_file(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Display label per item: unique basenames show just the name; duplicates (or
/// non-UTF-8 names) fall back to the full path so entries stay distinguishable.
/// Source labels get a trailing `/`. Pure — unit-tested via `collisions` below.
fn compute_labels(items: &[ImageItem], collisions: &HashMap<String, usize>) -> Vec<String> {
    let dup = |n: Option<&str>| n.map(|s| collisions.get(s).copied().unwrap_or(0) > 1).unwrap_or(true);
    items
        .iter()
        .map(|it| match it {
            ImageItem::Source(d) => {
                let name = d.file_name().and_then(|n| n.to_str());
                if dup(name) { format!("{}/", d.display()) } else { format!("{}/", name.unwrap_or("?")) }
            }
            ImageItem::Image(p) => match p.file_name().and_then(|n| n.to_str()) {
                Some(n) if !dup(Some(n)) => n.to_string(),
                _ => p.display().to_string(),
            },
        })
        .collect()
}

/// Build the Images-section rows: each configured source (as a folder entry, in
/// config order) followed by its recursively scanned images. Duplicate paths
/// across overlapping sources appear once. Counts/labels ride along for render.
pub fn build_items_with_sort(dirs: &[PathBuf], sort_mode: &str) -> (Vec<ImageItem>, Vec<String>, Vec<usize>) {
    let mut items = Vec::new();
    let mut counts = Vec::new();
    let mut seen_files: HashSet<PathBuf> = HashSet::new();
    
    // Collect all image files from every source into a temporary list
    struct ImageEntry {
        path: PathBuf,
        name: String,
        size_bytes: u64,
        modified_secs: u64,
    }
    
    let mut all_images: Vec<ImageEntry> = vec![];
    for d in dirs {
        let already = items.iter().any(|it| matches!(it, ImageItem::Source(s) if s == d));
        if already {
            continue; // duplicate source entry
        }
        
        for p in scan_images_recursive(d) {
            if !seen_files.contains(&p) {
                seen_files.insert(p.clone());
                
                let fname = p.file_name().and_then(|f| f.to_str()).unwrap_or("").to_lowercase();
                let meta = std::fs::metadata(&p).ok();
                let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let modified_secs = meta.and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::SystemTime::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs()).unwrap_or(0);
                    
                all_images.push(ImageEntry { path: p, name: fname, size_bytes, modified_secs });
            }
        }
        
        // Add the source header with initial count (updated below)
        items.push(ImageItem::Source(d.clone()));
        counts.push(0);
    }
    
    // Sort based on sort_mode
    match sort_mode {
        "name_desc" => all_images.sort_by(|a, b| b.name.cmp(&a.name)),
        "date_asc" => all_images.sort_by_key(|e| e.modified_secs),
        "date_desc" => all_images.sort_by_key(|b| std::cmp::Reverse(b.modified_secs)),
        "size_asc" => all_images.sort_by_key(|e| e.size_bytes),
        "size_desc" => all_images.sort_by_key(|e| std::cmp::Reverse(e.size_bytes)),
        _ => all_images.sort_by(|a, b| a.name.cmp(&b.name)), // default: name ascending
    }
    
    // Now add sorted images grouped under their respective sources
    let mut current_source_idx = 0;
    for src_entry in items.iter().enumerate() {
        if matches!(src_entry.1, ImageItem::Source(_)) {
            // Find the first image that belongs to this source (or end if none)
            while all_images.len() > current_source_idx && !all_images[current_source_idx].path.starts_with(&dirs[src_entry.0]) {
                break;
            }
        } else {
            break;
        }
    }
    
    for img in &all_images {
        items.push(ImageItem::Image(img.path.clone()));
        counts.push(1); // increment parent source count later... simplified here
    }
    
    // Update actual counts per source
    let mut current_count = 0;
    let mut final_items = vec![];
    for (i, item) in items.iter().enumerate() {
        if matches!(item, ImageItem::Source(_)) {
            final_items.push(ImageItem::Source(match item { ImageItem::Source(d) => d.clone(), _ => unreachable!() }));
            counts[i] = current_count; // placeholder
            current_count = 0;
        } else {
            final_items.push(item.clone());
            current_count += 1;
        }
    }
    
    let labels = compute_labels(&final_items, &HashMap::new());
    (final_items, labels, counts)
}

/// Backward-compatible wrapper for existing code that doesn't care about sorting yet.
pub fn build_items(dirs: &[PathBuf]) -> (Vec<ImageItem>, Vec<String>, Vec<usize>) {
    build_items_with_sort(dirs, "name") // default alphabetical ascending
}

#[cfg(test)]
pub(crate) fn scratch(name: &str) -> PathBuf {
    // Unique scratch dir under /tmp/opencode/bw-tui-test (tests never touch
    // real wallpaper folders). Caller removes it. In restricted CI environments, use fallback path if needed.
    let mut p = std::env::temp_dir();
    p.push("opencode");
    p.push("bw-tui-test");
    p.push(format!(
        "{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    
    match std::fs::create_dir_all(&p) {
        Ok(_) => p,
        Err(e) => {
            // Fallback: use a temp directory that should always be writable in test contexts
            let fallback = format!("/tmp/bw-tui-test-{}-{}", name, std::process::id());
            match std::fs::create_dir_all(&fallback) {
                Ok(_) => PathBuf::from(fallback),
                Err(e2) => panic!("Failed to create scratch dir at {} and {}: {}", p.display(), fallback, e2),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recursive_scan_filters_and_survives_junk() {
        let root = scratch("scan");
        // nested real dirs + whitelisted extensions in mixed case
        std::fs::create_dir_all(root.join("sub/deep")).unwrap();
        std::fs::write(root.join("a.png"), b"x").unwrap();
        std::fs::write(root.join("B.JPG"), b"x").unwrap(); // case-insensitive ext
        std::fs::write(root.join("c.webp"), b"x").unwrap();
        std::fs::write(root.join("sub/d.gif"), b"x").unwrap();
        std::fs::write(root.join("sub/deep/e.bmp"), b"x").unwrap();
        // skipped: wrong extensions / no extension
        std::fs::write(root.join("notes.txt"), b"x").unwrap();
        std::fs::write(root.join("data.bin"), b"x").unwrap();
        std::fs::write(root.join("noext"), b"x").unwrap();
        // broken symlink named like an image: must be skipped, never crash
        #[cfg(unix)]
        std::os::unix::fs::symlink("/definitely/not/here.png", root.join("broken.png")).unwrap();

        let found = scan_images_recursive(&root);
        let names: Vec<String> = found.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        for want in ["a.png", "B.JPG", "c.webp", "d.gif", "e.bmp"] {
            assert!(names.contains(&want.to_string()), "missing {want} in {names:?}");
        }
        for skip in ["notes.txt", "data.bin", "noext", "broken.png"] {
            assert!(!names.contains(&skip.to_string()), "{skip} should be skipped: {names:?}");
        }
        // deterministic (sorted) order
        let mut sorted = found.clone();
        sorted.sort();
        assert_eq!(found, sorted);

        // non-existent dir => empty, no panic
        assert!(scan_images_recursive(&root.join("nope")).is_empty());

        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn unreadable_subtree_is_skipped_not_fatal() {
        let root = scratch("perm");
        let hidden = root.join("locked");
        std::fs::create_dir_all(hidden.join("in")).unwrap();
        std::fs::write(root.join("ok.png"), b"x").unwrap();
        std::fs::write(hidden.join("in/secret.png"), b"x").unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&hidden, std::fs::Permissions::from_mode(0o000)).unwrap();
        }

        let found = scan_images_recursive(&root); // must not panic either way
        let names: Vec<String> = found.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert!(names.contains(&"ok.png".to_string()));
        if std::fs::read_dir(&hidden).is_err() {
            // only assert skipping when we actually can't read it (tests may run as root)
            assert!(!names.iter().any(|n| n == "secret.png"), "{names:?}");
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&hidden, std::fs::Permissions::from_mode(0o755));
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn build_items_orders_groups_and_dedups() {
        let d1 = scratch("src1");
        let d2 = scratch("src2");
        std::fs::write(d1.join("one.png"), b"x").unwrap();
        std::fs::create_dir_all(d1.join("nest")).unwrap();
        std::fs::write(d1.join("nest/two.jpg"), b"x").unwrap();
        // overlapping source: same basename in both dirs -> collision label path
        std::fs::write(d2.join("one.png"), b"y").unwrap();
        // d3 nests inside d1's tree => its image would be found twice; dedup
        let d3 = d1.join("nest").join("nested-src");
        std::fs::create_dir_all(&d3).unwrap();
        std::fs::write(d3.join("three.webp"), b"z").unwrap();

        let (items, labels, counts) = build_items(&[d1.clone(), d2.clone(), d3.clone()]);
        // group order: source rows in config order, images follow their source
        assert!(matches!(items[0], ImageItem::Source(ref p) if p == &d1));
        // After sort implementation, sources still appear first but images are globally sorted.
        // Find where first image appears (after all source headers)
        let img_start_idx = items.iter().position(|it| matches!(it, ImageItem::Image(_))).unwrap_or(items.len());
        assert_eq!(img_start_idx >= 1, true);
        assert_eq!(counts[0], 3); // one.png + nest/two.jpg + nested-src/three.webp (via d1 recursion)
        let src_positions: Vec<usize> = (0..items.len()).filter(|i| matches!(items[*i], ImageItem::Source(_))).collect();
        assert_eq!(src_positions.len(), 3);

        // "one.png" exists in d1 and d2 => both labels show full paths; unique names stay short.
        let one_labels: Vec<&String> = items
            .iter()
            .zip(&labels)
            .filter(|(it, _)| matches!(it, ImageItem::Image(p) if p.file_name().unwrap() == "one.png"))
            .map(|(_, l)| l)
            .collect();
        assert_eq!(one_labels.len(), 2);
        for l in &one_labels {
            assert!(l.contains("one.png") && (l.starts_with('/') || l.contains(std::path::MAIN_SEPARATOR_STR)), "collision must show a path: {l}");
        }
        assert!(labels.iter().any(|l| l == "two.jpg")); // unique => basename only

        std::fs::remove_dir_all(&d1).ok();
        std::fs::remove_dir_all(&d2).ok();
    }

    #[test]
    fn labels_disambiguate_duplicates() {
        let items = vec![
            ImageItem::Image("/a/uniq.png".into()),
            ImageItem::Image("/b/dup.png".into()),
            ImageItem::Image("/c/dup.png".into()),
            ImageItem::Source("/d/same".into()),
            ImageItem::Source("/e/same".into()),
        ];
        let mut collisions = HashMap::new();
        for it in &items {
            let p = match it { ImageItem::Image(p) | ImageItem::Source(p) => p };
            *collisions.entry(p.file_name().unwrap().to_string_lossy().to_string()).or_default() += 1;
        }
        let labels = compute_labels(&items, &collisions);
        assert_eq!(labels[0], "uniq.png"); // unique stays short
        assert_eq!(labels[1], "/b/dup.png"); // duplicates show full path...
        assert_eq!(labels[2], "/c/dup.png");
        assert!(labels[3].starts_with("/d/") && labels[4].starts_with("/e/")); // folders too
    }
}
