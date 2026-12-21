// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 VitruvianSoftware

use std::path::Path;

#[test]
fn test_all_mutation_fixtures_match_real_sources() {
    let app_dir = Path::new("apps/desktop/vitruvian-atrium");
    let problems = mutation_checks::stale_fixtures(app_dir);
    assert!(
        problems.is_empty(),
        "These mutations in mutation_checks no longer match the source they quote:\n  {}",
        problems.join("\n  ")
    );
    assert_eq!(mutation_checks::check(app_dir), 0);
    assert_eq!(
        mutation_checks::run_cli(&[
            "--check".to_string(),
            "--app-dir".to_string(),
            "apps/desktop/vitruvian-atrium".to_string(),
        ]),
        0
    );
}

/// A mutation whose suite does not exist, or never runs the test that prints
/// its diagnostic, reads as `NOT CAUGHT` in the weekly run however strong the
/// test is. Found here, in the pull request that moves the test.
#[test]
fn test_every_mutation_names_the_suite_and_words_of_its_test() {
    let app_dir = Path::new("apps/desktop/vitruvian-atrium");
    let problems = mutation_checks::misaimed_fixtures(app_dir);
    assert!(
        problems.is_empty(),
        "{} mutations could never be detected:\n  {}",
        problems.len(),
        problems.join("\n  ")
    );
}
