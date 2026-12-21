use gitviewer_lib::{
    ai,
    diff::{self, DiffSource, LineKind},
    error::Error,
    git::{self, detect},
    graph::{Commit, lanes},
    lock::lock_recovering,
    media, settings, status,
};

#[test]
fn environment_versions_and_error_categories() {
    for version in ["git version 2.38.0", "2.50.1.windows.1", "3.0.0"] {
        assert!(detect::version_supported(version));
    }
    for version in ["2.37.9", "1.99.0", "invalid", "2"] {
        assert!(!detect::version_supported(version));
    }
    assert_eq!(
        Error::git("Authentication failed".into()).category,
        "authentication"
    );
    assert_eq!(
        Error::git("Could not resolve host".into()).category,
        "network"
    );
    assert_eq!(Error::git("hook rejected".into()).category, "refused");
    assert_eq!(
        Error::from(std::io::Error::other("failure")).message,
        "failure"
    );
    assert!(
        git::Output {
            code: 1,
            bytes: b"reason".to_vec(),
            stderr: " detail".into()
        }
        .accept(&[0])
        .unwrap_err()
        .message
        .contains("reason detail")
    );
}
#[test]
fn a_poisoned_lock_is_recovered_with_its_value() {
    let stored = 7;
    let shared = std::sync::Mutex::new(stored);
    let poisoning = std::panic::catch_unwind(|| {
        let _guard = shared.lock();
        panic!("poison the lock");
    });
    assert!(poisoning.is_err());
    assert!(shared.is_poisoned());
    assert_eq!(*lock_recovering(&shared), stored);
}
#[tokio::test]
async fn missing_git_is_a_value() {
    let absent = detect::with(|| async { None }).await;
    assert!(!absent.found);
    assert!(!absent.supported);
    assert!(absent.version.is_empty());
    assert_eq!(absent.minimum, detect::MINIMUM_GIT_VERSION.to_string());
    let present = detect::with(|| async { Some("git version 2.50.1".to_string()) }).await;
    assert!(present.found);
    assert!(present.supported);
    assert_eq!(present.version, "2.50.1");
    assert_eq!(present.minimum, "2.38");
    assert!(
        detect::binary_version("gitviewer-nonexistent-test-binary")
            .await
            .is_none()
    );
    assert!(detect::environment().await.found);
}
#[test]
fn porcelain_handles_all_records_and_odd_paths() {
    let bytes = b"# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\x001 MM N... 100644 100644 100644 a b folder/file name.txt\x002 RM N... 100644 100644 100644 a b R100 new\0old\0? new\nfile\0u UU N... 100644 100644 100644 100644 a b c conflict\0";
    let parsed = status::parse(bytes).unwrap();
    assert_eq!(parsed.branch, "main");
    assert_eq!(parsed.divergence.ahead, Some(2));
    assert_eq!(parsed.divergence.behind, Some(3));
    assert_eq!(parsed.entries[0].path(), "folder/file name.txt");
    assert_eq!(parsed.entries[0].index(), "M");
    assert_eq!(parsed.entries[1].original_path(), Some("old"));
    assert_eq!(
        parsed.entries[1],
        status::Entry::Renamed {
            path: "new".into(),
            original_path: "old".into(),
            score: "R100".into(),
            index: "R".into(),
            worktree: "M".into(),
            index_hash: "b".into(),
            index_mode: "100644".into(),
        }
    );
    assert_eq!(parsed.entries[2].path(), "new\nfile");
    assert_eq!(parsed.entries[2].worktree(), "?");
    assert!(parsed.conflicted);
    assert_eq!(parsed.entries[3].worktree(), "C");
    assert_eq!(parsed.entries[3].original_path(), None);
    assert_eq!(
        parsed.entries[3],
        status::Entry::Unmerged {
            path: "conflict".into(),
            stage: "UU".into(),
            modes: [
                "100644".into(),
                "100644".into(),
                "100644".into(),
                "100644".into()
            ],
            hashes: ["a".into(), "b".into(), "c".into()],
            index: "C".into(),
            worktree: "C".into(),
        }
    );
    assert_eq!(
        parsed.entries[0],
        status::Entry::Ordinary {
            path: "folder/file name.txt".into(),
            index: "M".into(),
            worktree: "M".into(),
            index_hash: "b".into(),
            index_mode: "100644".into(),
        }
    );
}
#[test]
fn porcelain_tracks_index_identity_and_rejects_malformed_records() {
    let restaged = status::parse(b"# branch.oid abc\0# branch.head main\x001 MM N... 100644 100644 100644 a feedface folder/file name.txt\x002 RM N... 100644 100644 100644 a b R100 new\0old\0? new\nfile\0u UU N... 100644 100644 100644 100644 a b c conflict\0").unwrap();
    let rechmodded = status::parse(b"# branch.oid abc\0# branch.head main\x001 MM N... 100644 100755 100644 a b folder/file name.txt\x002 RM N... 100644 100644 100644 a b R100 new\0old\0? new\nfile\0u UU N... 100644 100644 100644 100644 a b c conflict\0").unwrap();
    let same = status::parse(b"# branch.oid abc\0# branch.head main\x001 MM N... 100644 100644 100644 a b folder/file name.txt\x002 RM N... 100644 100644 100644 a b R100 new\0old\0? new\nfile\0u UU N... 100644 100644 100644 100644 a b c conflict\0").unwrap();
    assert_ne!(restaged, same);
    assert_ne!(rechmodded, same);
    assert_eq!(same, same.clone());
    let serialized = serde_json::to_string(&[&restaged, &rechmodded]).unwrap();
    assert!(!serialized.contains("indexHash") && !serialized.contains("indexMode"));
    assert!(!serialized.contains("100755") && !serialized.contains("feedface"));
    let detached = status::parse(b"# branch.head (detached)\0").unwrap();
    assert!(detached.upstream.is_none());
    for invalid in [
        b"1 bad\0".as_slice(),
        b"2 RM N... 100644 100644 100644 a b R100 new\0",
        b"x bad\0",
        b"\xff",
    ] {
        assert!(status::parse(invalid).is_err());
    }
}
#[test]
fn porcelain_marks_collapsed_untracked_folders() {
    let parsed = status::parse(b"? generated/\0? notes.md\0").unwrap();
    assert_eq!(
        parsed.entries[0],
        status::Entry::Untracked {
            path: "generated".into(),
            index: "?".into(),
            worktree: "?".into(),
            folder: true,
        }
    );
    assert_eq!(parsed.entries[0].untracked_file_path(), None);
    assert_eq!(
        parsed.entries[1].untracked_file_path().map(String::as_str),
        Some("notes.md")
    );
    assert_eq!(parsed.untracked_count(), 2);
    assert_eq!(
        parsed.untracked_folders().into_iter().collect::<Vec<_>>(),
        vec!["generated".to_owned()]
    );
    let serialized = serde_json::to_value(&parsed).unwrap();
    assert_eq!(serialized["entries"][0]["folder"], true);
    assert_eq!(serialized["untrackedFolded"], false);
}
#[test]
fn diffs_preserve_ranges_words_modes_and_newlines() {
    let text = "diff --git a/a b/a\nold mode 100644\nnew mode 100755\n--- a/a\n+++ b/a\n@@ -1,2 +1,2 @@\n context\n-old text\n\\ No newline at end of file\n+new text\n\\ No newline at end of file\n";
    let parsed = diff::parse(text, "a", DiffSource::Unstaged).unwrap();
    assert_eq!(parsed.old_mode.as_deref(), Some("100644"));
    assert_eq!(parsed.new_mode.as_deref(), Some("100755"));
    assert_eq!(parsed.hunks[0].lines[1].marks, vec![[0, 3]]);
    assert_eq!(parsed.hunks[0].lines[2].marks, vec![[0, 3]]);
    assert!(parsed.hunks[0].lines[0].marks.is_empty());
    assert!(parsed.hunks[0].lines[2].no_newline);
    assert!(
        diff::patch("a", &parsed.hunks[0])
            .unwrap()
            .contains("\\ No newline at end of file")
    );
    assert!(diff::patch("a\n", &parsed.hunks[0]).is_err());
}
#[test]
fn diffs_reject_malformed_headers_and_detect_binary_and_images() {
    assert!(diff::parse("@@ -x +1 @@\n", "a", DiffSource::Staged).is_err());
    assert!(diff::parse("@@ -1,x +1 @@\n", "a", DiffSource::Staged).is_err());
    assert!(diff::parse("@@ malformed\n", "a", DiffSource::Staged).is_err());
    assert!(
        diff::parse("Binary files a and b differ\n", "a", DiffSource::Staged)
            .unwrap()
            .binary
    );
    assert!(media::is_image("example.PNG"));
    assert!(!media::is_image("example.rs"));
    let added = diff::parse("@@ -0,0 +1 @@\n+hello\n", "x", DiffSource::Staged).unwrap();
    assert_eq!(added.hunks[0].new_count, 1);
}
fn pairs(old: &[String], new: &[String]) -> String {
    let removed: String = old.iter().map(|line| format!("-{line}\n")).collect();
    let added: String = new.iter().map(|line| format!("+{line}\n")).collect();
    format!("@@ -1,{} +1,{} @@\n{removed}{added}", old.len(), new.len())
}
#[test]
fn word_marks_are_utf16_ranges_over_changed_words_only() {
    let text = "@@ -1,4 +1,4 @@\n kept line\n-let value = old;\n-h\u{e9}llo \u{1f389} w\u{f6}rld again\n+let value = new;\n+h\u{e9}llo \u{1f389} world again\n";
    let parsed = diff::parse(text, "a.rs", DiffSource::Commit).unwrap();
    let lines = &parsed.hunks[0].lines;
    assert!(lines[0].marks.is_empty());
    assert_eq!(lines[1].marks, vec![[12, 15]]);
    assert_eq!(lines[3].marks, vec![[12, 15]]);
    assert_eq!(lines[2].marks, vec![[9, 14]]);
    assert_eq!(lines[4].marks, vec![[9, 14]]);
    let units: Vec<u16> = lines[4].content.encode_utf16().collect();
    assert_eq!(String::from_utf16(&units[9..14]).unwrap(), "world");
    let adjacent = diff::parse(
        "@@ -1 +1 @@\n-call(one two, keep)\n+call(three, keep)\n",
        "a",
        DiffSource::Commit,
    )
    .unwrap();
    assert_eq!(adjacent.hunks[0].lines[0].marks, vec![[5, 12]]);
    assert_eq!(adjacent.hunks[0].lines[1].marks, vec![[5, 10]]);
}
#[test]
fn word_marks_skip_long_lines_and_stop_at_the_file_budget() {
    let limit = diff::MARK_LINE_LIMIT;
    let long = diff::parse(
        &pairs(
            &[
                "a".repeat(limit + 1),
                "short old".into(),
                format!("{} a", "w".repeat(limit - 2)),
            ],
            &[
                "b ".repeat(limit / 2),
                "short new".into(),
                format!("{} b", "w".repeat(limit - 2)),
            ],
        ),
        "a",
        DiffSource::Commit,
    )
    .unwrap();
    let lines = &long.hunks[0].lines;
    assert!(lines[0].marks.is_empty() && lines[3].marks.is_empty());
    assert_eq!(lines[1].marks, vec![[6, 9]]);
    assert_eq!(lines[4].marks, vec![[6, 9]]);
    let limit_u32 = u32::try_from(limit).unwrap();
    let last = vec![[limit_u32 - 1, limit_u32]];
    assert_eq!(lines[2].marks, last);
    assert_eq!(lines[5].marks, last);
    let side = |fill: &str, index: usize| format!("{index:04} {} {fill}", "w".repeat(limit - 7));
    let fits = diff::MARK_BUDGET / (2 * limit);
    let old: Vec<String> = (0..=fits).map(|index| side("a", index)).collect();
    let new: Vec<String> = (0..=fits).map(|index| side("b", index)).collect();
    let split = fits / 2;
    let text = format!(
        "{}{}",
        pairs(&old[..split], &new[..split]),
        pairs(&old[split..], &new[split..])
    );
    let budgeted = diff::parse(&text, "a", DiffSource::Commit).unwrap();
    let marked: Vec<bool> = budgeted
        .hunks
        .iter()
        .flat_map(|hunk| &hunk.lines)
        .filter(|line| line.kind == LineKind::Add)
        .map(|line| !line.marks.is_empty())
        .collect();
    assert_eq!(marked.len(), fits + 1);
    assert!(marked[..fits].iter().all(|marked| *marked));
    assert!(!marked[fits]);
    assert!(
        budgeted.hunks[1]
            .lines
            .iter()
            .rev()
            .take(1)
            .all(|line| line.marks.is_empty())
    );
}
#[test]
fn word_marks_pair_lines_by_content() {
    let wrapped = diff::parse(
        "@@ -1,3 +1,4 @@\n-  <Popover.Content\n-    align=\"start\"\n-    disabled={disabled || branch.current}\n+  {open && (\n+    <Popover.Content\n+      align=\"start\"\n+      disabled={disabled || branch.isHead}\n",
        "a.tsx",
        DiffSource::Commit,
    )
    .unwrap();
    let lines = &wrapped.hunks[0].lines;
    for index in [0, 1, 3, 4, 5] {
        assert!(lines[index].marks.is_empty(), "line {index}");
    }
    assert_eq!(lines[2].marks, vec![[33, 40]]);
    assert_eq!(lines[6].marks, vec![[35, 41]]);
    let inserted = diff::parse(
        "@@ -1 +1,2 @@\n-let total = price * count;\n+let shipping = 5;\n+let total = price * amount;\n",
        "a.rs",
        DiffSource::Commit,
    )
    .unwrap();
    let lines = &inserted.hunks[0].lines;
    assert_eq!(lines[0].marks, vec![[20, 25]]);
    assert!(lines[1].marks.is_empty());
    assert_eq!(lines[2].marks, vec![[20, 26]]);
}
#[test]
fn word_marks_skip_unrelated_and_mostly_rewritten_lines() {
    for text in [
        "@@ -1 +1 @@\n-  const rows = branches.filter(Boolean);\n+  return query.data?.map(toRow) ?? [];\n",
        "@@ -1 +1 @@\n-x = alpha_beta_gamma(1);\n+x = delta_epsilon_zeta(1);\n",
    ] {
        let parsed = diff::parse(text, "a", DiffSource::Commit).unwrap();
        assert!(
            parsed.hunks[0]
                .lines
                .iter()
                .all(|line| line.marks.is_empty())
        );
    }
}
#[test]
fn word_marks_fall_back_to_position_for_large_or_costly_gaps() {
    let numbered = |count: usize, word: &str| -> Vec<String> {
        (0..count)
            .map(|index| format!("value {index} = {word}"))
            .collect()
    };
    let marked = |text: &str| -> Vec<bool> {
        diff::parse(text, "a", DiffSource::Commit).unwrap().hunks[0]
            .lines
            .iter()
            .map(|line| !line.marks.is_empty())
            .collect()
    };
    let equal = marked(&pairs(&numbered(101, "old"), &numbered(101, "new")));
    assert!(equal.iter().all(|marked| *marked));
    let unequal = marked(&pairs(&numbered(101, "old"), &numbered(100, "new")));
    assert!(unequal.iter().all(|marked| !marked));
    let body = "z".repeat(diff::MARK_LINE_LIMIT - 40);
    let wide = |order: &str| -> Vec<String> {
        (0..100)
            .map(|index| format!("{body} {index:03} {order}"))
            .collect()
    };
    let costly = marked(&pairs(&wide("1 2 3 4 5 6 7 8"), &wide("9 8 7 6 5 4 3 2")));
    assert!(costly.iter().all(|marked| *marked));
}
#[test]
fn a_large_modify_heavy_diff_serializes_compactly() {
    let old: Vec<String> = (0..10_000)
        .map(|index| format!("    let value_{index} = compute(alpha, beta, {index});"))
        .collect();
    let new: Vec<String> = (0..10_000)
        .map(|index| format!("    let value_{index} = compute(alpha, gamma, {index});"))
        .collect();
    let parsed = diff::parse(&pairs(&old, &new), "large.rs", DiffSource::Commit).unwrap();
    let lines = &parsed.hunks[0].lines;
    assert_eq!(lines.len(), 20_000);
    assert!(lines.iter().all(|line| !line.marks.is_empty()));
    assert!(parsed.patches.is_empty());
    assert!(serde_json::to_string(&parsed).unwrap().len() < 3_000_000);
}
async fn counted_probe(
    probes: &std::sync::atomic::AtomicUsize,
    reported: Option<&'static str>,
) -> Option<String> {
    probes.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    tokio::task::yield_now().await;
    reported.map(String::from)
}
#[tokio::test]
async fn detection_caches_only_a_supported_environment() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let probes = AtomicUsize::new(0);
    let counter = &probes;
    let probe = |reported: Option<&'static str>| move || counted_probe(counter, reported);
    let detector = detect::Detector::default();
    assert!(!detector.detect(probe(None)).await.found);
    assert!(
        !detector
            .detect(probe(Some("git version 2.30.0")))
            .await
            .supported
    );
    assert_eq!(probes.load(Ordering::SeqCst), 2);
    assert!(
        detector
            .detect(probe(Some("git version 2.50.1")))
            .await
            .supported
    );
    assert_eq!(probes.load(Ordering::SeqCst), 3);
    let cached = detector.detect(probe(Some("git version 2.30.0"))).await;
    assert!(cached.supported);
    assert_eq!(cached.version, "2.50.1");
    assert_eq!(probes.load(Ordering::SeqCst), 3);
    let concurrent = detect::Detector::new();
    let supported = Some("git version 2.40.0");
    let (first, second, third) = tokio::join!(
        concurrent.detect(probe(supported)),
        concurrent.detect(probe(supported)),
        concurrent.detect(probe(supported))
    );
    assert!(first.supported && second.supported && third.supported);
    assert_eq!(probes.load(Ordering::SeqCst), 4);
}
#[tokio::test]
async fn a_supported_git_is_probed_once_per_run() {
    let dir = tempfile::tempdir().unwrap();
    let trace = dir.path().join("detect-trace.json");
    super::support::trace_git_events(&trace);
    let first = super::support::counted(&trace, detect::environment()).await;
    let repeated = super::support::counted(&trace, async {
        detect::environment().await;
        detect::environment().await;
    })
    .await;
    super::support::stop_tracing_git_events();
    assert_eq!((first, repeated), (1, 0));
}
#[test]
fn image_headers_yield_pixel_dimensions() {
    let size = |width: u32, height: u32| Some(diff::Dimensions { width, height });
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend_from_slice(&320u32.to_be_bytes());
    png.extend_from_slice(&180u32.to_be_bytes());
    assert_eq!(diff::dimensions(&png), size(320, 180));
    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&64u16.to_le_bytes());
    gif.extend_from_slice(&48u16.to_le_bytes());
    assert_eq!(diff::dimensions(&gif), size(64, 48));
    let mut bmp = b"BM".to_vec();
    bmp.resize(18, 0);
    bmp.extend_from_slice(&12i32.to_le_bytes());
    bmp.extend_from_slice(&(-9i32).to_le_bytes());
    assert_eq!(diff::dimensions(&bmp), size(12, 9));
    let mut ico = b"\0\0\x01\0\0\0".to_vec();
    ico.extend_from_slice(&[0, 16]);
    assert_eq!(diff::dimensions(&ico), size(256, 16));
    let mut jpeg = b"\xff\xd8\xff\xd8\xff\xe0\0\x04ab\xff\xc4\0\x03a\xff\xc0\0\x11\x08".to_vec();
    jpeg.extend_from_slice(&180u16.to_be_bytes());
    jpeg.extend_from_slice(&320u16.to_be_bytes());
    assert_eq!(diff::dimensions(&jpeg), size(320, 180));
    let mut extended = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
    extended.resize(24, 0);
    extended.extend_from_slice(&[63, 0, 0, 79, 0, 0]);
    assert_eq!(diff::dimensions(&extended), size(64, 80));
    let mut lossless = b"RIFF\0\0\0\0WEBPVP8L".to_vec();
    lossless.resize(21, 0);
    lossless.extend_from_slice(&((79u32 << 14) | 63u32).to_le_bytes());
    assert_eq!(diff::dimensions(&lossless), size(64, 80));
    let mut lossy = b"RIFF\0\0\0\0WEBPVP8 ".to_vec();
    lossy.resize(26, 0);
    lossy.extend_from_slice(&64u16.to_le_bytes());
    lossy.extend_from_slice(&80u16.to_le_bytes());
    assert_eq!(diff::dimensions(&lossy), size(64, 80));
    for unsupported in [
        b"RIFF\0\0\0\0WEBPXXXX".as_slice(),
        b"<svg></svg>",
        b"\xff\xd8\xff",
        b"\x89PNG\r\n\x1a\n",
        b"",
    ] {
        assert_eq!(diff::dimensions(unsupported), None);
    }
}
#[test]
fn settings_roundtrip_and_invalid_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings/settings.json");
    let defaults = settings::read(&path);
    assert_eq!(defaults.theme, "system");
    assert_eq!(settings::write(&path, defaults.clone()).unwrap(), defaults);
    assert_eq!(settings::read(&path), defaults);
    let mut invalid = defaults.clone();
    invalid.theme = "invalid".into();
    assert!(settings::write(&path, invalid).is_err());
    let mut always = defaults.clone();
    always.smart_commit = "always".into();
    assert_eq!(settings::write(&path, always.clone()).unwrap(), always);
    assert_eq!(defaults.max_file_tabs, 8);
    for max_file_tabs in [3, 20] {
        let limit = settings::Settings {
            max_file_tabs,
            ..defaults.clone()
        };
        assert_eq!(settings::write(&path, limit.clone()).unwrap(), limit);
    }
    for max_file_tabs in [2, 21] {
        let limit = settings::Settings {
            max_file_tabs,
            ..defaults.clone()
        };
        assert!(settings::write(&path, limit).is_err());
    }
    let mut unknown = defaults;
    unknown.smart_commit = "sometimes".into();
    assert_eq!(
        settings::write(&path, unknown).unwrap_err().message,
        "Invalid settings"
    );
    std::fs::write(&path, "invalid").unwrap();
    assert_eq!(settings::read(&path).density, "comfortable");
}
#[test]
fn zoom_is_limited_to_the_presets_and_applies_to_the_main_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let defaults = settings::read(&path);
    assert_eq!(defaults.zoom, 100);
    for zoom in settings::ZOOM_LEVELS {
        let preset = settings::Settings {
            zoom,
            ..defaults.clone()
        };
        assert_eq!(settings::write(&path, preset).unwrap().zoom, zoom);
    }
    let odd = settings::Settings {
        zoom: 105,
        ..defaults
    };
    assert!(settings::write(&path, odd).is_err());
    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    settings::apply_zoom(app.handle(), 125).unwrap();
    tauri::WebviewWindowBuilder::new(&app, "main", Default::default())
        .build()
        .unwrap();
    settings::apply_zoom(app.handle(), 125).unwrap();
    for theme in ["system", "light", "dark"] {
        settings::apply_backdrop(app.handle(), theme).unwrap();
    }
}
#[test]
fn settings_carry_ai_defaults_validation_and_a_legacy_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(
        &path,
        r#"{"theme":"dark","density":"compact","diffMode":"unified","updateCheckInterval":"7d","installUpdateOnQuit":false,"ai":{"enabled":true}}"#,
    )
    .unwrap();
    let legacy = settings::read(&path);
    assert_eq!(legacy.theme, "dark");
    assert_eq!(legacy.smart_commit, "ask");
    assert_eq!(legacy.ai, settings::Ai::default());
    assert_eq!(legacy.ai.prompt, settings::DEFAULT_PROMPT);
    assert_eq!(
        legacy.ai.reasoning_effort,
        settings::DEFAULT_REASONING_EFFORT
    );
    assert_eq!(legacy.ai.reasoning_budget, None);
    let mut configured = legacy.clone();
    configured.ai.base_url = "https://api.example.invalid/v1".into();
    configured.ai.model = "tiny".into();
    assert_eq!(
        settings::write(&path, configured.clone()).unwrap(),
        configured
    );
    assert_eq!(settings::read(&path), configured);
    for rejected in ["not a url", "file:///etc/passwd", "ftp://example.invalid"] {
        let mut invalid = configured.clone();
        invalid.ai.base_url = rejected.into();
        assert_eq!(
            settings::write(&path, invalid).unwrap_err().message,
            "Invalid endpoint"
        );
    }
}
#[test]
fn settings_validate_reasoning_effort_and_budget() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut configured = settings::Settings::default();
    configured.ai.reasoning_effort = "medium".into();
    configured.ai.reasoning_budget = Some(2_048);
    assert_eq!(
        settings::write(&path, configured.clone()).unwrap(),
        configured
    );
    for effort in ["none", "low", "medium", "high", "xhigh"] {
        let mut choice = configured.clone();
        choice.ai.reasoning_effort = effort.into();
        assert_eq!(
            settings::write(&path, choice).unwrap().ai.reasoning_effort,
            effort
        );
    }
    let mut bad_effort = configured.clone();
    bad_effort.ai.reasoning_effort = "turbo".into();
    assert_eq!(
        settings::write(&path, bad_effort).unwrap_err().message,
        "Invalid settings"
    );
    for out_of_range in [
        settings::MIN_REASONING_BUDGET - 1,
        settings::MAX_REASONING_BUDGET + 1,
    ] {
        let mut bad_budget = configured.clone();
        bad_budget.ai.reasoning_budget = Some(out_of_range);
        assert_eq!(
            settings::write(&path, bad_budget).unwrap_err().message,
            "Invalid settings"
        );
    }
}
#[test]
fn reasoning_effort_resolves_budgets_and_widely_supported_levels() {
    use settings::ReasoningEffort;
    let defaults = [
        (ReasoningEffort::None, 0),
        (ReasoningEffort::Low, settings::LOW_REASONING_BUDGET),
        (ReasoningEffort::Medium, settings::MEDIUM_REASONING_BUDGET),
        (ReasoningEffort::High, settings::HIGH_REASONING_BUDGET),
        (ReasoningEffort::Xhigh, settings::XHIGH_REASONING_BUDGET),
    ];
    for (effort, expected) in defaults {
        assert_eq!(effort.budget(None), expected);
    }
    assert_eq!(ReasoningEffort::None.budget(Some(2_048)), 0);
    assert_eq!(ReasoningEffort::Xhigh.budget(Some(4_096)), 4_096);
    assert_eq!(
        ReasoningEffort::Xhigh.widely_supported(),
        ReasoningEffort::High
    );
    assert_eq!(
        ReasoningEffort::Low.widely_supported(),
        ReasoningEffort::Low
    );
}
#[test]
fn settings_response_reports_key_presence_without_the_key() {
    ai::set_key("secret-key-value").unwrap();
    assert!(ai::key_stored());
    let response = serde_json::to_value(settings::Response {
        settings: settings::Settings::default(),
        key_stored: ai::key_stored(),
    })
    .unwrap();
    assert_eq!(response["keyStored"], true);
    assert_eq!(response["theme"], "system");
    assert!(response["ai"]["enabled"].is_null());
    assert!(!response.to_string().contains("secret-key-value"));
    ai::set_key("").unwrap();
    assert!(!ai::key_stored());
    assert_eq!(ai::key().unwrap(), None);
    assert_eq!(
        serde_json::to_value(settings::Response {
            settings: settings::Settings::default(),
            key_stored: ai::key_stored(),
        })
        .unwrap()["keyStored"],
        false
    );
}
#[tokio::test]
async fn ai_material_chooses_its_source_and_budget() {
    let (dir, handle) = super::support::fixture().await;
    super::support::base(&handle).await;
    let root = dir.path().to_path_buf();
    assert_eq!(
        ai::material(&root).await.unwrap_err().message,
        "There are no changes to describe"
    );
    std::fs::write(root.join("file.txt"), "one\ntwo\nfour\n").unwrap();
    let unstaged = ai::material(&root).await.unwrap();
    assert_eq!(unstaged.source, ai::Source::WorkingTree);
    assert_eq!(unstaged.detail, ai::Detail::Patch);
    assert!(unstaged.text.contains("+four"));
    super::support::command(&root, &["add", "file.txt"]).await;
    let staged = ai::material(&root).await.unwrap();
    assert_eq!(staged.source, ai::Source::Index);
    assert_eq!(staged.detail, ai::Detail::Patch);
    let large: String = std::iter::repeat_n("a line of change\n", 12_000).collect();
    assert!(large.chars().count() > ai::DIFF_BUDGET);
    std::fs::write(root.join("file.txt"), &large).unwrap();
    super::support::command(&root, &["add", "file.txt"]).await;
    let compacted = ai::material(&root).await.unwrap();
    assert_eq!(compacted.source, ai::Source::Index);
    assert_eq!(compacted.detail, ai::Detail::Compacted);
    assert!(compacted.text.contains("file.txt"));
    assert!(compacted.text.chars().count() <= ai::DIFF_BUDGET);
    super::support::command(&root, &["reset"]).await;
    let unstaged_compacted = ai::material(&root).await.unwrap();
    assert_eq!(unstaged_compacted.source, ai::Source::WorkingTree);
    assert_eq!(unstaged_compacted.detail, ai::Detail::Compacted);
}
#[tokio::test]
async fn ai_material_ignores_repository_diff_configuration() {
    let (dir, handle) = super::support::fixture().await;
    super::support::base(&handle).await;
    let root = dir.path().to_path_buf();
    super::support::command(&root, &["config", "diff.noprefix", "true"]).await;
    super::support::command(
        &root,
        &["config", "diff.external", "gitviewer-missing-external-diff"],
    )
    .await;
    std::fs::write(root.join("file.txt"), "one\ntwo\nfour\n").unwrap();
    let material = ai::material(&root).await.unwrap();
    assert!(
        material
            .text
            .starts_with("diff --git a/file.txt b/file.txt")
    );
    assert!(material.text.contains("+four"));
}
fn patch_section(path: &str, lines: &[String]) -> String {
    let body: String = lines.iter().map(|line| format!("+{line}\n")).collect();
    format!(
        "diff --git a/{path} b/{path}\nindex 1111111..2222222 100644\n--- a/{path}\n+++ b/{path}\n@@ -0,0 +1,{} @@\n{body}",
        lines.len()
    )
}
fn repeated(line: &str, count: usize) -> Vec<String> {
    std::iter::repeat_n(line.to_string(), count).collect()
}
#[test]
fn ai_compact_reduces_noise_files_to_their_header_first() {
    let code = patch_section("src/main.rs", &repeated("fn main() {}", 3));
    let lock = patch_section("pnpm-lock.yaml", &repeated("  version: 1.0.0", 5000));
    let patch = format!("{lock}{code}");
    let compacted = ai::compact(&patch, 2000);
    assert!(compacted.chars().count() <= 2000);
    assert!(compacted.ends_with(&code));
    assert!(compacted.contains("+++ b/pnpm-lock.yaml\n"));
    assert!(compacted.contains("… 5000 changed lines omitted"));
    assert!(!compacted.contains("version: 1.0.0"));
}
#[test]
fn ai_compact_shares_the_budget_and_outlines_what_it_cuts() {
    let small = patch_section("src/small.rs", &repeated("fn small() {}", 4));
    let mut lines = repeated("    let helper = 1;", 2000);
    lines.extend([
        "fn late_function_name() {".to_string(),
        "}".to_string(),
        String::new(),
    ]);
    let large = patch_section("src/large.rs", &lines);
    let compacted = ai::compact(&format!("{small}{large}"), 4000);
    assert!(compacted.chars().count() <= 4000);
    assert!(compacted.starts_with(&small));
    assert!(compacted.contains("+++ b/src/large.rs\n@@ -0,0 +1,2003 @@\n+    let helper = 1;\n"));
    let (_, outline) = compacted
        .split_once("more changed lines omitted, outline follows\n")
        .unwrap();
    assert_eq!(outline, "+fn late_function_name() {\n");
    assert!(compacted.matches("let helper").count() < 2000);
}
#[test]
fn ai_compact_never_exceeds_the_budget() {
    let patch: String = (0..200)
        .map(|index| {
            patch_section(
                &format!("src/file{index}.rs"),
                &repeated("fn body() {}", 40),
            )
        })
        .chain(
            (0..300).map(|index| patch_section(&format!("vendor/{index}.lock"), &repeated("x", 2))),
        )
        .collect();
    let compacted = ai::compact(&patch, 2000);
    assert!(compacted.chars().count() <= 2000);
    assert!(compacted.ends_with("… the remaining files are omitted\n"));
}
#[test]
fn ai_prompt_states_the_source_and_the_detail() {
    let material = |source, detail| ai::Material {
        text: "PATCH BODY".into(),
        source,
        detail,
    };
    let staged = ai::prompt(
        "Describe it.",
        &material(ai::Source::Index, ai::Detail::Patch),
    );
    assert!(staged.starts_with("Describe it."));
    assert!(staged.contains("The staged patch follows."));
    assert!(staged.ends_with("PATCH BODY"));
    assert!(
        ai::prompt("   ", &material(ai::Source::Index, ai::Detail::Patch))
            .starts_with(settings::DEFAULT_PROMPT)
    );
    let compacted = ai::prompt("t", &material(ai::Source::Index, ai::Detail::Compacted));
    assert!(
        compacted.contains("The staged patch exceeds the budget, so a compacted patch follows.")
    );
    assert!(compacted.contains("Write exactly one commit message from what is shown."));
    assert!(
        ai::prompt("t", &material(ai::Source::WorkingTree, ai::Detail::Patch))
            .contains("Nothing is staged, so the unstaged working tree patch follows.")
    );
    assert!(
        ai::prompt(
            "t",
            &material(ai::Source::WorkingTree, ai::Detail::Compacted)
        )
        .contains("Nothing is staged and the working tree patch exceeds the budget")
    );
}
#[test]
fn lane_assignment_handles_merges_and_termination() {
    let mut commits = vec![
        graph_commit("merge", &["left", "right"]),
        graph_commit("left", &["base"]),
        graph_commit("right", &["base"]),
        graph_commit("base", &[]),
    ];
    let mut active = Vec::new();
    lanes(&mut commits, &mut active);
    assert_eq!(commits[2].lane, 1);
    assert_eq!(commits[0].segments.len(), 2);
    assert!(!commits[0].entered);
    assert!(commits[2].entered);
    assert_eq!(commits[2].color, 1);
    assert!(
        commits[2]
            .segments
            .iter()
            .any(|segment| segment.from == 1 && segment.to == 0 && segment.color == 1)
    );
    assert!(active.is_empty());
}

fn graph_commit(hash: &str, parents: &[&str]) -> Commit {
    Commit {
        hash: hash.into(),
        parents: parents.iter().map(|parent| parent.to_string()).collect(),
        author: "A".into(),
        timestamp: 0,
        subject: hash.into(),
        refs: String::new(),
        lane: 0,
        color: 0,
        entered: false,
        segments: Vec::new(),
    }
}

#[test]
fn lane_assignment_keeps_the_first_parent_in_the_child_column() {
    let mut commits = vec![
        graph_commit("pr", &["m2", "f2"]),
        graph_commit("f2", &["f1", "m1"]),
        graph_commit("f1", &["base"]),
        graph_commit("m2", &["m1"]),
        graph_commit("m1", &["base"]),
        graph_commit("base", &[]),
    ];
    let mut active = Vec::new();
    lanes(&mut commits, &mut active);
    let lane = |hash: &str| commits.iter().find(|commit| commit.hash == hash).unwrap();
    for main in ["pr", "m2", "m1", "base"] {
        assert_eq!(lane(main).lane, 0, "{main}");
        assert_eq!(lane(main).color, 0, "{main}");
    }
    assert_eq!(lane("f2").lane, 1);
    assert_eq!(lane("f2").color, lane("f1").color);
    assert!(
        lane("m2")
            .segments
            .iter()
            .any(|segment| segment.from == 2 && segment.to == 0 && segment.color == 2)
    );
    assert!(!lane("pr").entered);
    assert!(lane("base").entered);
    assert!(active.is_empty());
}

#[test]
fn lane_colours_fall_back_to_the_lane_count_past_eight_lines() {
    let parents: Vec<String> = (0..9).map(|index| format!("p{index}")).collect();
    let parents: Vec<&str> = parents.iter().map(String::as_str).collect();
    let mut commits = vec![graph_commit("octopus", &parents)];
    let mut active = Vec::new();
    lanes(&mut commits, &mut active);
    let colors: Vec<usize> = active.iter().map(|lane| lane.color).collect();
    assert_eq!(colors, vec![0, 1, 2, 3, 4, 5, 6, 7, 0]);
}

#[tokio::test]
async fn infrastructure_errors_keep_their_reason_and_category() {
    use gitviewer_lib::error::Error;
    let json = serde_json::from_str::<serde_json::Value>("{").unwrap_err();
    assert_eq!(Error::from(json).category, "unexpected");
    let notification = notify::Error::generic("watch unavailable");
    assert!(
        Error::from(notification)
            .message
            .contains("watch unavailable")
    );
    let runtime = tauri::Error::Io(std::io::Error::other("runtime unavailable"));
    assert!(Error::from(runtime).message.contains("runtime unavailable"));
    let opener = tauri_plugin_opener::Error::UnknownProgramName("missing editor".into());
    let mapped = Error::from(opener);
    assert_eq!(mapped.category, "unexpected");
    assert!(mapped.message.contains("missing editor"));
    let task = tokio::spawn(std::future::pending::<()>());
    task.abort();
    assert_eq!(Error::from(task.await.unwrap_err()).category, "unexpected");
}
