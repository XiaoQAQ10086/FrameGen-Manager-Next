use std::cmp::Ordering;

/// Compares pack versions while treating `-bugfix[N]` / `-hotfix[N]` / `-fix[N]`
/// post-release tags (such as `0.4.3-bugfix` and `0.4.3-bugfix2`) as newer than
/// the bare release and ordering numbered fixes numerically.
pub fn is_newer_pack(candidate: &str, current: &str) -> bool {
    compare_pack_version(candidate, current) == Some(Ordering::Greater)
}

pub fn compare_pack_version(left: &str, right: &str) -> Option<Ordering> {
    Some(parse_pack_version(left)?.cmp(&parse_pack_version(right)?))
}

/// Total ordering suitable for `slice::sort_by`: valid pack versions sort
/// strictly before unparseable folder names, with deterministic tie-breaking.
pub fn compare_pack_version_total(left: &str, right: &str) -> Ordering {
    match (parse_pack_version(left), parse_pack_version(right)) {
        (Some(a), Some(b)) => a.cmp(&b).then_with(|| left.cmp(right)),
        (Some(_), None) => Ordering::Greater,
        (None, Some(_)) => Ordering::Less,
        (None, None) => left.cmp(right),
    }
}

/// Returns `true` when `app_version` satisfies `min_app_version` (core SemVer).
pub fn app_satisfies_min(min_app_version: &str, app_version: &str) -> bool {
    let Some((min_maj, min_min, min_pat, _, _, _)) = parse_pack_version(min_app_version) else {
        return false;
    };
    let Some((app_maj, app_min, app_pat, _, _, _)) = parse_pack_version(app_version) else {
        return false;
    };
    (app_maj, app_min, app_pat) >= (min_maj, min_min, min_pat)
}

fn parse_pack_version(value: &str) -> Option<(u64, u64, u64, i8, u64, String)> {
    let trimmed = value.trim().trim_start_matches(['v', 'V']);
    let without_build = trimmed.split('+').next()?;
    let (core_raw, suffix_raw) = match without_build.split_once('-') {
        Some((core, suffix)) => (core, Some(suffix)),
        None => (without_build, None),
    };
    let core = core_raw
        .split('.')
        .map(|part| part.parse::<u64>().ok())
        .collect::<Option<Vec<_>>>()?;
    if core.is_empty() {
        return None;
    }
    let (rank, fix_num, suffix) = match suffix_raw {
        None => (0, 0, String::new()),
        Some(raw) => {
            let lower = raw.to_ascii_lowercase();
            if let Some(rev) = parse_post_fix_revision(&lower) {
                (1, rev, String::new())
            } else {
                (-1, 0, lower)
            }
        }
    };
    Some((
        *core.first()?,
        *core.get(1).unwrap_or(&0),
        *core.get(2).unwrap_or(&0),
        rank,
        fix_num,
        suffix,
    ))
}

fn parse_post_fix_revision(lower: &str) -> Option<u64> {
    for prefix in ["bugfix", "hotfix", "fix"] {
        let Some(rest) = lower.strip_prefix(prefix) else {
            continue;
        };
        if rest.is_empty() {
            return Some(1);
        }
        let digits = rest.strip_prefix(['.', '-']).unwrap_or(rest);
        if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return digits.parse::<u64>().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_bugfix_revisions_and_prereleases() {
        assert!(is_newer_pack("0.4.3-bugfix", "0.4.3"));
        assert!(is_newer_pack("0.4.3-bugfix2", "0.4.3-bugfix"));
        assert!(is_newer_pack("0.4.3-bugfix10", "0.4.3-bugfix2"));
        assert!(is_newer_pack("0.4.4", "0.4.3-bugfix10"));
        assert!(!is_newer_pack("0.4.3-rc1", "0.4.3"));
        assert!(!is_newer_pack("0.4.3-bugfix", "0.4.3-bugfix2"));
    }

    #[test]
    fn evaluates_min_app_version_requirement() {
        assert!(app_satisfies_min("2.0.0", "2.6.1"));
        assert!(app_satisfies_min("2.6.1", "2.6.1"));
        assert!(!app_satisfies_min("2.7.0", "2.6.1"));
        assert!(!app_satisfies_min("3.0.0", "2.6.1"));
    }

    #[test]
    fn total_ordering_handles_equal_and_unparseable_versions_without_panicking() {
        let mut names = [
            "weird-b",
            "0.4.3-bugfix",
            "0.4.3-fix",
            "weird-a",
            "0.4.3-bugfix1",
            "0.4.4",
            "0.4.3-bugfix",
        ];
        names.sort_by(|a, b| compare_pack_version_total(b, a));
        assert_eq!(names[0], "0.4.4");
    }
}
