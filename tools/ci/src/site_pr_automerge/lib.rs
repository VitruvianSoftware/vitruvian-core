// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! //tools/ci:site_pr_automerge — arm/disarm auto-merge on website PRs.

use shell_compat::{capture_stdout as capture, cat, env, err, out, status, subst};
use std::process::Command;

fn say(summary: &[u8], msg: &[u8]) {
    out(&cat(&[msg, b"\n"]));
    if !summary.is_empty() {
        let _ = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(shell_compat::path(summary))
            .and_then(|mut f| {
                use std::io::Write;
                f.write_all(msg)?;
                f.write_all(b"\n\n")
            });
    }
}

fn fail(summary: &[u8], msg: &[u8]) -> i32 {
    out(&cat(&[b"::error title=auto-merge not armed::", msg, b"\n"]));
    if !summary.is_empty() {
        let _ = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(shell_compat::path(summary))
            .and_then(|mut f| {
                use std::io::Write;
                f.write_all(b"> [!WARNING]\n> **Auto-merge is not armed.** ")?;
                f.write_all(msg)?;
                f.write_all(b"\n\n")
            });
    }
    1
}

fn open_pr(repo: &[u8], branch: &[u8]) -> Result<Vec<u8>, i32> {
    let r = capture(
        103,
        Command::new("gh")
            .arg("pr")
            .arg("list")
            .arg("--repo")
            .arg(shell_compat::os(repo))
            .arg("--head")
            .arg(shell_compat::os(branch))
            .arg("--base")
            .arg("main")
            .arg("--state")
            .arg("open")
            .arg("--json")
            .arg("number")
            .arg("--jq")
            .arg(".[0].number // empty"),
    );
    if !r.ok() {
        return Err(r.status);
    }
    Ok(subst(r.stdout))
}

fn disarm_pr(repo: &[u8], summary: &[u8], number: &[u8], why: &[u8]) -> i32 {
    let rc = status(
        116,
        Command::new("gh")
            .arg("pr")
            .arg("merge")
            .arg(shell_compat::os(number))
            .arg("--repo")
            .arg(shell_compat::os(repo))
            .arg("--disable-auto"),
        false,
    );
    if rc == 0 {
        say(
            summary,
            &cat(&[b"Turned auto-merge off on #", number, b": ", why, b"."]),
        );
        0
    } else {
        out(&cat(&[
            b"::warning title=auto-merge still on::could not turn auto-merge off on #",
            number,
            b" (",
            why,
            b")\n",
        ]));
        if !summary.is_empty() {
            let _ = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(shell_compat::path(summary))
                .and_then(|mut f| {
                    use std::io::Write;
                    f.write_all(b"> [!WARNING]\n> Could not turn auto-merge off on #")?;
                    f.write_all(number)?;
                    f.write_all(b" (")?;
                    f.write_all(why)?;
                    f.write_all(b").\n\n")
                });
        }
        1
    }
}

/// What `disarm` needs to know about the open PR before the push.
struct PrState {
    armed: bool,
    queued: bool,
    id: Vec<u8>,
}

/// Reads "<armed> <in merge queue> <node id>" over GraphQL (`gh pr view` has
/// no merge-queue field); None when gh fails or prints something else. A
/// queued PR reports auto-merge off, so `armed` alone never saw it.
fn pr_state(repo: &[u8], number: &[u8]) -> Option<PrState> {
    let slash = repo.iter().position(|&c| c == b'/')?;
    let (owner, name) = (&repo[..slash], &repo[slash + 1..]);
    let r = capture(
        136,
        Command::new("gh")
            .arg("api")
            .arg("graphql")
            .arg("-f")
            .arg(shell_compat::os(&cat(&[b"owner=", owner])))
            .arg("-f")
            .arg(shell_compat::os(&cat(&[b"name=", name])))
            .arg("-F")
            .arg(shell_compat::os(&cat(&[b"number=", number])))
            .arg("-f")
            .arg("query=query($owner:String!,$name:String!,$number:Int!){repository(owner:$owner,name:$name){pullRequest(number:$number){id isInMergeQueue autoMergeRequest{enabledAt}}}}")
            .arg("--jq")
            .arg(".data.repository.pullRequest | [(.autoMergeRequest != null), .isInMergeQueue, .id] | map(tostring) | join(\" \")"),
    );
    if !r.ok() {
        return None;
    }
    let line = subst(r.stdout);
    let f: Vec<&[u8]> = line.split(|&c| c == b' ').collect();
    match f.as_slice() {
        [armed, queued, id] if !id.is_empty() => Some(PrState {
            armed: *armed == b"true",
            queued: *queued == b"true",
            id: id.to_vec(),
        }),
        _ => None,
    }
}

/// Takes the PR out of the merge queue; Err carries gh's output.
fn dequeue(id: &[u8]) -> Result<(), Vec<u8>> {
    let r = shell_compat::capture(
        150,
        Command::new("gh")
            .arg("api")
            .arg("graphql")
            .arg("-f")
            .arg(shell_compat::os(&cat(&[b"id=", id])))
            .arg("-f")
            .arg("query=mutation($id:ID!){dequeuePullRequest(input:{id:$id}){clientMutationId}}"),
    );
    if r.ok() {
        Ok(())
    } else {
        Err(subst(cat(&[&r.stdout, &r.stderr])))
    }
}

/// Re-reads the PR until GitHub reports it out of the queue, so the push that
/// follows is not refused. SITE_PR_AUTOMERGE_POLL_MS shortens the wait in tests.
fn wait_out_of_queue(repo: &[u8], number: &[u8]) -> Option<PrState> {
    let pause = env("SITE_PR_AUTOMERGE_POLL_MS")
        .and_then(|v| std::str::from_utf8(&v).ok()?.parse::<u64>().ok())
        .unwrap_or(1000);
    for attempt in 0..10 {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(pause));
        }
        match pr_state(repo, number) {
            Some(s) if !s.queued => return Some(s),
            _ => {}
        }
    }
    None
}

const USAGE: &[u8] =
    b"usage: site-pr-automerge disarm --branch <branch> | arm --branch <branch> --sha <sha>\n";

/// The script's `usage`: one message, exit 2.
fn usage() -> i32 {
    err(USAGE);
    2
}

pub fn run(args: &[Vec<u8>]) -> i32 {
    // As the script: the arguments are checked first, then REPO.
    let mode: Vec<u8> = args.first().cloned().unwrap_or_default();
    let mut branch = Vec::new();
    let mut sha = Vec::new();
    let mut i = 1;
    while i < args.len() {
        let slot = match args[i].as_slice() {
            b"--branch" => &mut branch,
            b"--sha" => &mut sha,
            _ => return usage(),
        };
        // `shift 2` fails when the value is missing: usage.
        if i + 1 >= args.len() {
            return usage();
        }
        *slot = args[i + 1].clone();
        i += 2;
    }
    match mode.as_slice() {
        b"disarm" if !branch.is_empty() => {}
        b"arm" if !branch.is_empty() && !sha.is_empty() => {}
        _ => return usage(),
    }

    // REPO first; else the repository every GitHub Actions job is told it runs
    // in. A workflow step that forgot `REPO: ${{ github.repository }}` is the
    // same repository, and refusing it stranded vitruvian-remote-release's
    // update-feed pull request for 0.1.48.
    let repo = match env("REPO").filter(|v| !v.is_empty()) {
        Some(v) => v,
        None => match env("GITHUB_REPOSITORY").filter(|v| !v.is_empty()) {
            Some(v) => v,
            None => {
                err(b"REPO (owner/name) is not set, and neither is GITHUB_REPOSITORY\n");
                return 2;
            }
        },
    };
    let summary = env("GITHUB_STEP_SUMMARY").unwrap_or_default();

    if mode == b"disarm" {
        let number = match open_pr(&repo, &branch) {
            Ok(n) => n,
            Err(_) => {
                out(&cat(&[
                    b"::error::could not look up the open pull request from ",
                    &branch,
                    b"\n",
                ]));
                return 1;
            }
        };
        if number.is_empty() {
            out(&cat(&[b"No open pull request from ", &branch, b" yet.\n"]));
            return 0;
        }
        // A PR in the merge queue cannot be pushed to (GH006), and turning
        // auto-merge off does not take it out of the queue. That refusal
        // stranded the website a release behind when catalog-publish ran while
        // its previous PR was queued (run 47247019648). The queued commit
        // signs an older main than the one this run is about to push, so it is
        // taken out of the queue first; the push then supersedes it.
        let state = match pr_state(&repo, &number) {
            Some(s) => s,
            None => {
                out(&cat(&[b"::error::could not read #", &number, b"\n"]));
                return 1;
            }
        };
        let armed = if state.queued {
            if let Err(e) = dequeue(&state.id) {
                out(&cat(&[
                    b"::error title=still in the merge queue::could not take #",
                    &number,
                    b" out of the merge queue, so the push would be refused: ",
                    &e,
                    b". If it is merging now, re-run this workflow once it has merged.\n",
                ]));
                return 1;
            }
            say(
                &summary,
                &cat(&[
                    b"Took #",
                    &number,
                    b" out of the merge queue: this run is about to push a newer commit, which is armed again at that commit only.",
                ]),
            );
            match wait_out_of_queue(&repo, &number) {
                Some(s) => s.armed,
                None => {
                    out(&cat(&[
                        b"::error title=still in the merge queue::#",
                        &number,
                        b" is still in the merge queue after it was taken out, so the push would be refused.\n",
                    ]));
                    return 1;
                }
            }
        } else {
            state.armed
        };
        if armed {
            let rc = disarm_pr(
                &repo,
                &summary,
                &number,
                b"this run is about to push a new commit; it is armed again at that commit only",
            );
            if rc != 0 {
                return 1;
            }
        } else {
            out(&cat(&[b"Auto-merge is off on #", &number, b".\n"]));
        }
        return 0;
    }

    // arm mode
    let number = match open_pr(&repo, &branch) {
        Ok(n) => n,
        Err(_) => {
            return fail(
                &summary,
                &cat(&[
                    b"could not look up the open pull request from `",
                    &branch,
                    b"`.",
                ]),
            );
        }
    };
    if number.is_empty() {
        return fail(
            &summary,
            &cat(&[
                b"no open pull request from `",
                &branch,
                b"`, though this run just pushed it.",
            ]),
        );
    }

    // Read PR state: "<armed> <draft> <head> <hold labels>"
    let r = capture(
        109,
        Command::new("gh")
            .arg("pr")
            .arg("view")
            .arg(shell_compat::os(&number))
            .arg("--repo")
            .arg(shell_compat::os(&repo))
            .arg("--json")
            .arg("autoMergeRequest,isDraft,headRefOid,labels")
            .arg("--jq")
            .arg("[(.autoMergeRequest != null), .isDraft, .headRefOid, ([.labels[].name | select(. == \"do-not-automerge\" or . == \"needs-human\")] | join(\",\"))] | map(tostring) | join(\" \")"),
    );
    if !r.ok() {
        return fail(&summary, &cat(&[b"could not read #", &number, b"."]));
    }
    let state = subst(r.stdout);
    let fields: Vec<&[u8]> = state.splitn(4, |&c| c == b' ').collect();
    if fields.len() < 3 {
        return fail(&summary, &cat(&[b"could not read #", &number, b"."]));
    }
    let armed = fields[0];
    let draft = fields[1];
    let head = fields[2];
    let held = if fields.len() > 3 { fields[3] } else { b"" };

    if !held.is_empty() || draft == b"true" {
        let mut why = b"it is held".to_vec();
        if !held.is_empty() {
            why.extend_from_slice(b" (");
            // Replace commas with ", "
            for (i, part) in held.split(|&c| c == b',').enumerate() {
                if i > 0 {
                    why.extend_from_slice(b", ");
                }
                why.extend_from_slice(part);
            }
            why.extend_from_slice(b")");
        }
        if draft == b"true" {
            why.extend_from_slice(b" (a draft)");
        }
        if armed == b"true" {
            let rc = disarm_pr(&repo, &summary, &number, &why);
            if rc != 0 {
                return 1;
            }
        }
        say(
            &summary,
            &cat(&[
                b"#",
                &number,
                b" is not armed: ",
                &why,
                b". Lift the hold and arm it by hand: `gh pr merge ",
                &number,
                b" --squash --auto`.",
            ]),
        );
        return 0;
    }

    if head != sha.as_slice() {
        if armed == b"true" {
            let why = cat(&[
                b"its head moved to ",
                head,
                b" after this run pushed ",
                &sha,
            ]);
            let rc = disarm_pr(&repo, &summary, &number, &why);
            if rc != 0 {
                return 1;
            }
        }
        out(&cat(&[
            b"::warning title=auto-merge not armed::#",
            &number,
            b"'s head is ",
            head,
            b", not ",
            &sha,
            b": someone pushed after this run. Not arming a commit this run did not write.\n",
        ]));
        say(
            &summary,
            &cat(&[
                b"#",
                &number,
                b" is not armed: its head is `",
                head,
                b"`, not `",
                &sha,
                b"`, which this run pushed.",
            ]),
        );
        return 0;
    }

    if armed == b"true" {
        say(
            &summary,
            &cat(&[b"Auto-merge is already on for #", &number, b"."]),
        );
        return 0;
    }

    let rc = status(
        184,
        Command::new("gh")
            .arg("pr")
            .arg("merge")
            .arg(shell_compat::os(&number))
            .arg("--repo")
            .arg(shell_compat::os(&repo))
            .arg("--squash")
            .arg("--auto")
            .arg("--match-head-commit")
            .arg(shell_compat::os(&sha)),
        false,
    );
    if rc != 0 {
        return fail(
            &summary,
            &cat(&[
                b"`gh pr merge ",
                &number,
                b" --squash --auto --match-head-commit ",
                &sha,
                b"` failed. Re-run this workflow, or arm it by hand.",
            ]),
        );
    }
    say(
        &summary,
        &cat(&[
            b"Armed auto-merge on #",
            &number,
            b" at `",
            &sha,
            b"`: the merge queue merges it once its checks pass.",
        ]),
    );
    0
}
