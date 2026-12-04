//! The differential test: every input of `qt_oracle.txt` (written by `oracle/generate.py` from
//! what the C++ gitcli module answered, 5049 of them: the C++ tests' inputs and mutations of
//! them) gives the same answer here — compared by the SHA-256 of the answer, written in the
//! format `oracle/oracle.cpp` writes. Set BRULION_GITCLI_DUMP to a folder to have the answers
//! that differ written there (`NNNN.txt`, as the generator's dump names them).

use brulion_gitcli::*;

const F: char = '\u{1f}';
const R: char = '\u{1e}';

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).expect("hex"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    brulion_crypto::to_hex(bytes)
}

fn b(v: bool) -> String {
    if v { "1" } else { "0" }.to_owned()
}

fn join(fields: &[String]) -> String {
    fields.join(&F.to_string())
}

macro_rules! fields {
    ($($f:expr),* $(,)?) => { join(&[$($f.to_string()),*]) };
}

fn status(data: &[u8]) -> String {
    let s = parse_status(data);
    let br = &s.branch;
    let mut out = fields!(
        br.oid,
        br.head,
        b(br.detached),
        b(br.initial),
        br.upstream,
        br.ahead,
        br.behind,
        b(br.ahead_behind_known),
        s.stash_count,
        s.skipped
    );
    for e in &s.entries {
        let kind = match e.kind {
            EntryKind::Ordinary => 0,
            EntryKind::Renamed => 1,
            EntryKind::Copied => 2,
            EntryKind::Unmerged => 3,
            EntryKind::Untracked => 4,
            EntryKind::Ignored => 5,
        };
        out.push(R);
        out += &fields!(
            kind,
            e.staged,
            e.unstaged,
            e.path,
            e.old_path,
            e.score,
            b(e.submodule),
            e.head_mode,
            e.index_mode,
            e.worktree_mode
        );
    }
    out
}

fn diff(data: &[u8]) -> String {
    let d = parse_diff(data);
    let mut out = "diff".to_owned();
    for e in &d.raw {
        out.push(R);
        out += &fields!(
            "raw", e.old_mode, e.new_mode, e.old_oid, e.new_oid, e.status, e.score, e.path,
            e.old_path
        );
    }
    for e in &d.numstat {
        out.push(R);
        out += &fields!(
            "num",
            e.path,
            e.old_path,
            e.additions,
            e.deletions,
            b(e.binary)
        );
    }
    out
}

fn worktrees(data: &[u8]) -> String {
    let mut out = "worktrees".to_owned();
    for w in parse_worktrees(data) {
        out.push(R);
        out += &fields!(
            w.path,
            w.head,
            w.branch,
            b(w.bare),
            b(w.detached),
            b(w.locked),
            w.lock_reason,
            b(w.prunable),
            w.prunable_reason
        );
    }
    out
}

fn branches(data: &[u8]) -> String {
    let list = parse_branches(data);
    let mut out = "branches".to_owned();
    for x in &list {
        out.push(R);
        out += &fields!(
            x.name,
            x.ref_name,
            x.oid,
            x.upstream,
            x.ahead,
            x.behind,
            b(x.upstream_gone),
            b(x.current),
            b(x.remote),
            x.worktree_path
        );
    }
    for head in ["origin/main", ""] {
        for p in picker_branches(&list, head) {
            out.push(R);
            out += &fields!("pick", p.branch.name, b(p.is_default));
        }
    }
    out
}

fn log(data: &[u8]) -> String {
    let mut out = "log".to_owned();
    for c in parse_log(data) {
        out.push(R);
        out += &fields!(
            c.oid,
            c.parents.join(" "),
            c.author_name,
            c.author_email,
            c.author_time,
            c.subject
        );
    }
    out
}

fn stashes(data: &[u8]) -> String {
    let mut out = "stashes".to_owned();
    for s in parse_stashes(data) {
        out.push(R);
        out += &fields!(s.index, s.oid, s.time, s.message, s.branch);
    }
    out
}

fn remotes(data: &[u8]) -> String {
    let list = parse_remotes(data);
    let mut out = "remotes".to_owned();
    for r in &list {
        out.push(R);
        out += &fields!(r.name, r.fetch_url, r.push_url);
    }
    for push in ["", "origin", "upstream", "fork"] {
        let t = fork_target(&list, push, "x");
        out.push(R);
        out += &fields!("fork", t.repo, t.head);
    }
    out
}

fn pr_view(data: &[u8]) -> String {
    let pr = parse_pull_request_view(data);
    fields!(pr.number, pr.url, pr.state, pr.title, pr.base_ref_name)
}

fn repo_list(data: &[u8]) -> String {
    let mut out = "repos".to_owned();
    for r in parse_repository_list(data) {
        out.push(R);
        out += &fields!(
            r.name_with_owner,
            r.description,
            r.url,
            r.ssh_url,
            b(r.is_private),
            b(r.is_fork),
            b(r.is_archived),
            r.updated_at
        );
    }
    out
}

fn hunks(p: &FilePatch) -> String {
    let mut out = fields!(hex(&p.header), b(p.binary));
    for h in &p.hunks {
        let lines: Vec<String> = h.lines.iter().map(|l| hex(l)).collect();
        out.push(R);
        out += &fields!(
            h.old_start,
            h.old_lines,
            h.new_start,
            h.new_lines,
            hex(&h.section),
            lines.join(","),
            h.old_first,
            h.old_last,
            h.new_first,
            h.new_last
        );
    }
    out
}

fn patch(data: &[u8]) -> String {
    let p = parse_patch(data);
    let mut out = hunks(&p);
    let ranges = [
        (1, 1, true),
        (1, 5, true),
        (3, 10, false),
        (10, 3, true),
        (0, 100, true),
        (0, 100, false),
        (5, 5, false),
    ];
    for (first, last, new_side) in ranges {
        let found: Vec<String> = hunks_touching(&p, first, last, new_side)
            .iter()
            .map(usize::to_string)
            .collect();
        out.push(R);
        out += &fields!("t", found.join(","));
    }
    let all: Vec<usize> = (0..p.hunks.len()).collect();
    for reverse in [false, true] {
        for i in 0..p.hunks.len().min(4) {
            out.push(R);
            out += &fields!("of", hex(&patch_of(&p, &[i], reverse)));
        }
        out.push(R);
        out += &fields!("all", hex(&patch_of(&p, &all, reverse)));
        if p.hunks.len() > 2 {
            out.push(R);
            out += &fields!("skip", hex(&patch_of(&p, &[2, 0], reverse)));
        }
    }
    let cuts = [
        (1, 3, 1, 3, false),
        (2, 2, 2, 2, true),
        (0, 0, 1, 100, false),
        (1, 100, 0, 0, true),
        (4, 9, 0, 0, false),
    ];
    for (old_first, old_last, new_first, new_last, reverse) in cuts {
        let cut = lines_only(&p, old_first, old_last, new_first, new_last, reverse);
        let cut_all: Vec<usize> = (0..cut.hunks.len()).collect();
        out.push(R);
        out += &fields!("cut", hunks(&cut), hex(&patch_of(&cut, &cut_all, reverse)));
    }
    out
}

fn clone_source(t: &str) -> String {
    let s = parse_clone_source(t);
    fields!(
        s.url,
        s.host,
        s.path,
        s.name,
        b(s.shorthand),
        b(s.local),
        s.error,
        s.display_name()
    )
}

fn progress(t: &str) -> String {
    let p = parse_clone_progress(t);
    let stage = match p.stage {
        CloneStage::Connecting => 0,
        CloneStage::Counting => 1,
        CloneStage::Receiving => 2,
        CloneStage::Resolving => 3,
        CloneStage::Checkout => 4,
    };
    let percent = p.percent.map_or(-1, i64::from);
    fields!(stage, percent, p.detail, clone_stage_name(p.stage))
}

fn answer(mode: &str, data: &[u8]) -> String {
    // (`QString::fromUtf8()`: the oracle's text drops a leading byte order mark.)
    let text = String::from_utf8_lossy(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data));
    let t = text.as_ref();
    match mode {
        "status" => status(data),
        "diff" => diff(data),
        "worktrees" => worktrees(data),
        "branches" => branches(data),
        "log" => log(data),
        "stashes" => stashes(data),
        "remotes" => remotes(data),
        "prview" => pr_view(data),
        "repolist" => repo_list(data),
        "patch" => patch(data),
        "conflict" => b(has_conflict_markers(data)),
        "binary" => b(looks_binary(data)),
        "clone" => clone_source(t),
        "proto" => fields!(
            clone_url_for_protocol(t, true),
            clone_url_for_protocol(t, false)
        ),
        "cred" => without_url_credentials(t),
        "progress" => progress(t),
        "auth" => b(is_authentication_failure(t)),
        "remoteurl" => {
            let s = parse_remote_url(t);
            fields!(s.host, s.owner, s.name)
        }
        "rules" => fields!(
            b(is_valid_branch_name(t)),
            b(is_valid_checkpoint_id(t)),
            b(is_safe_relative_path(t)),
            b(is_safe_revision(t)),
            b(is_valid_repository_name(t)),
            subject_of(t)
        ),
        "prurl" => parse_pull_request_url(t),
        _ => "?".to_owned(),
    }
}

#[test]
fn every_input_as_the_cs() {
    let dump = std::env::var("BRULION_GITCLI_DUMP").ok();
    let mut differ = Vec::new();
    let mut count = 0;
    for (i, line) in include_str!("qt_oracle.txt").lines().enumerate() {
        let mut parts = line.split('\t');
        let (Some(mode), Some(input), Some(expected)) = (parts.next(), parts.next(), parts.next())
        else {
            panic!("line {i}: {line}");
        };
        let data = unhex(input);
        let got = answer(mode, &data);
        count += 1;
        if brulion_crypto::sha256_hex(got.as_bytes()) != expected {
            if let Some(dir) = &dump {
                std::fs::create_dir_all(dir).expect("dump folder");
                std::fs::write(format!("{dir}/{i:04}.txt"), got.as_bytes()).expect("dump");
            }
            differ.push(format!(
                "{i:04} {mode} {:?}",
                String::from_utf8_lossy(&data)
                    .chars()
                    .take(120)
                    .collect::<String>()
            ));
        }
    }
    assert_eq!(count, 5049);
    assert!(
        differ.is_empty(),
        "{} of {count} differ:\n{}",
        differ.len(),
        differ
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
