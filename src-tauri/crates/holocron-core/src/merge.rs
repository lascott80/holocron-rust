//! Three-way line merge for concurrent external edits (`src/core/merge.ts`).

/// Performs a clean 3-way line merge of `mine` and `theirs` against `base`.
/// Returns `Some(merged)` if there are no overlapping edits, or `None` on conflict.
pub fn three_way_merge(base: &str, mine: &str, theirs: &str) -> Option<String> {
    if mine == theirs {
        return Some(mine.to_string());
    }
    if mine == base {
        return Some(theirs.to_string());
    }
    if theirs == base {
        return Some(mine.to_string());
    }

    let eol = if mine.contains("\r\n") { "\r\n" } else { "\n" };
    let b_lines: Vec<&str> = split_lines(base);
    let m_lines: Vec<&str> = split_lines(mine);
    let t_lines: Vec<&str> = split_lines(theirs);

    let m_hunks = diff_hunks(&b_lines, &m_lines);
    let t_hunks = diff_hunks(&b_lines, &t_lines);

    // Walk base indices and apply non-overlapping hunks from mine and theirs.
    let mut out: Vec<&str> = Vec::new();
    let mut bi = 0usize;
    let mut mi = 0usize;
    let mut ti = 0usize;

    while mi < m_hunks.len() || ti < t_hunks.len() {
        let mh = m_hunks.get(mi);
        let th = t_hunks.get(ti);

        match (mh, th) {
            (Some(m), Some(t)) => {
                // Check overlap (including insertions at the exact same base offset).
                let overlaps = if m.base_start == m.base_end && t.base_start == t.base_end {
                    m.base_start == t.base_start
                } else {
                    m.base_start < t.base_end && t.base_start < m.base_end
                };
                if overlaps {
                    if m.base_start == t.base_start && m.base_end == t.base_end && m.replacement == t.replacement {
                        out.extend_from_slice(&b_lines[bi..m.base_start]);
                        out.extend_from_slice(&m.replacement);
                        bi = m.base_end;
                        mi += 1;
                        ti += 1;
                    } else {
                        return None; // True conflict!
                    }
                } else if m.base_start <= t.base_start {
                    out.extend_from_slice(&b_lines[bi..m.base_start]);
                    out.extend_from_slice(&m.replacement);
                    bi = m.base_end;
                    mi += 1;
                } else {
                    out.extend_from_slice(&b_lines[bi..t.base_start]);
                    out.extend_from_slice(&t.replacement);
                    bi = t.base_end;
                    ti += 1;
                }
            }
            (Some(m), None) => {
                out.extend_from_slice(&b_lines[bi..m.base_start]);
                out.extend_from_slice(&m.replacement);
                bi = m.base_end;
                mi += 1;
            }
            (None, Some(t)) => {
                out.extend_from_slice(&b_lines[bi..t.base_start]);
                out.extend_from_slice(&t.replacement);
                bi = t.base_end;
                ti += 1;
            }
            (None, None) => break,
        }
    }

    out.extend_from_slice(&b_lines[bi..]);
    Some(out.join(eol))
}

fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        Vec::new()
    } else {
        text.split('\n').map(|l| l.trim_end_matches('\r')).collect()
    }
}

struct Hunk<'a> {
    base_start: usize,
    base_end: usize,
    replacement: Vec<&'a str>,
}

/// Computes minimal replacement hunks transforming `a` into `b` via LCS.
fn diff_hunks<'a>(a: &[&'a str], b: &[&'a str]) -> Vec<Hunk<'a>> {
    // Trim common prefix & suffix for O(changed) speed on large notes.
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut a_end = a.len();
    let mut b_end = b.len();
    while a_end > prefix && b_end > prefix && a[a_end - 1] == b[b_end - 1] {
        a_end -= 1;
        b_end -= 1;
    }

    let a_mid = &a[prefix..a_end];
    let b_mid = &b[prefix..b_end];
    let n = a_mid.len();
    let m = b_mid.len();

    if n == 0 && m == 0 {
        return Vec::new();
    }
    // Guard against huge quadratic DP on gigantic diffs: treat whole changed middle as one hunk.
    if n * m > 2_000_000 {
        return vec![Hunk {
            base_start: prefix,
            base_end: a_end,
            replacement: b_mid.to_vec(),
        }];
    }

    let mut dp = vec![0u32; (n + 1) * (m + 1)];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i * (m + 1) + j] = if a_mid[i] == b_mid[j] {
                dp[(i + 1) * (m + 1) + (j + 1)] + 1
            } else {
                dp[(i + 1) * (m + 1) + j].max(dp[i * (m + 1) + (j + 1)])
            };
        }
    }

    let mut hunks = Vec::new();
    let mut i = 0;
    let mut j = 0;
    while i < n || j < m {
        if i < n && j < m && a_mid[i] == b_mid[j] {
            i += 1;
            j += 1;
        } else {
            let start_i = i;
            let mut rep = Vec::new();
            while i < n || j < m {
                if i < n && j < m && a_mid[i] == b_mid[j] {
                    break;
                }
                if i < n && (j == m || dp[(i + 1) * (m + 1) + j] >= dp[i * (m + 1) + (j + 1)]) {
                    i += 1;
                } else {
                    rep.push(b_mid[j]);
                    j += 1;
                }
            }
            hunks.push(Hunk {
                base_start: prefix + start_i,
                base_end: prefix + i,
                replacement: rep,
            });
        }
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_non_overlapping_edits_and_detects_conflicts() {
        let base = "line 1\nline 2\nline 3\n";
        let mine = "line 1 edited\nline 2\nline 3\n";
        let theirs = "line 1\nline 2\nline 3 edited\n";
        assert_eq!(
            three_way_merge(base, mine, theirs).as_deref(),
            Some("line 1 edited\nline 2\nline 3 edited\n")
        );

        let conflict_theirs = "line 1 other\nline 2\nline 3\n";
        assert_eq!(three_way_merge(base, mine, conflict_theirs), None);
    }
}
