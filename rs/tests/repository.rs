//! What the build of this repository promises, read from its files: nothing here runs a workflow.

use std::{fs, path::Path};

fn read(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("{path}: {error}"))
}

/// The lines of a file that begin with this word, without it.
fn lines<'a>(text: &'a str, word: &str) -> Vec<&'a str> {
    let trimmed = text.lines().map(|line| line.trim_start_matches([' ', '-']));
    trimmed
        .filter_map(|line| line.strip_prefix(word))
        .map(str::trim)
        .collect()
}

#[test]
fn every_action_and_every_base_image_is_pinned() {
    for workflow in ["ci.yml", "release.yml"] {
        let text = read(&format!(".github/workflows/{workflow}"));
        let used = lines(&text, "uses:");
        assert!(!used.is_empty(), "{workflow}");
        for action in used {
            // a workflow of this repository is of the same commit
            if action.starts_with("./") {
                continue;
            }
            let pin = action.split_once('@').map(|(_, pin)| pin);
            let commit = pin.and_then(|pin| pin.split_whitespace().next());
            let is_commit = commit.is_some_and(|commit| {
                commit.len() == 40 && commit.chars().all(|c| c.is_ascii_hexdigit())
            });
            assert!(is_commit, "{workflow}: {action}");
        }
    }
    let images = read("Dockerfile");
    let images = lines(&images, "FROM");
    assert!(!images.is_empty());
    for image in images {
        assert!(image.contains("@sha256:"), "{image}");
    }
}

#[test]
fn the_pins_are_kept_up_to_date() {
    let kept = read(".github/dependabot.yml");
    let kept = lines(&kept, "package-ecosystem:");
    assert_eq!(kept, ["github-actions", "docker"]);
}

#[test]
fn only_the_environment_release_publishes_an_image() {
    let release = read(".github/workflows/release.yml");
    // the jobs, each with its lines
    let (_, jobs) = release.split_once("\njobs:\n").expect("jobs");
    let jobs: Vec<&str> = jobs.split("\n\n").collect();
    let publishing: Vec<&&str> = jobs
        .iter()
        .filter(|job| job.contains("packages: write"))
        .collect();
    assert_eq!(publishing.len(), 1);
    assert_eq!(lines(publishing[0], "environment:"), ["release"]);
    assert_eq!(lines(publishing[0], "needs:"), ["[ guard, checks ]"]);
    // nothing else in the workflows may write anywhere
    let ci = read(".github/workflows/ci.yml");
    assert!(!ci.contains(": write"));
}
