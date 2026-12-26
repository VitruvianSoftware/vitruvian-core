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

//! //tools/ci:gitops_values_render — `helm template` over every remote chart that an
//! ArgoCD Application pairs with a values file kept in this repo, and every
//! chart in this repo that one deploys, with the values it deploys and the
//! chart's own values.schema.json enforced. Then checks that the Application's
//! AppProject allows every kind the chart rendered (kinds.rs).

mod kinds;

use shell_compat::{
    capture, cat, env, err, is_file, mktemp_dir, os, out, status, status_with_input, subst,
};
use std::process::Command;

const DISCOVER_PY: &[u8] = br#"import glob, os, sys, yaml

out = []
projects = []
LISTS = [
    "%sResource%slist" % (scope, colour)
    for scope in ("namespace", "cluster")
    for colour in ("White", "Black")
]


def project_lines(path, doc):
    name = doc.get("metadata", {}).get("name", "?")
    spec = doc.get("spec") or {}
    yield ("project", name, path)
    for key in LISTS:
        if spec.get(key) is None:
            continue
        yield ("list", name, key)
        for e in spec[key]:
            yield ("entry", name, key, e.get("group", ""), e.get("kind", ""))


def specs_of(doc):
    kind = doc.get("kind")
    if kind == "Application":
        return [doc.get("spec", {})]
    if kind == "ApplicationSet":
        return [doc.get("spec", {}).get("template", {}).get("spec", {})]
    return []


for path in glob.glob("gitops/**/*.yaml", recursive=True):
    try:
        docs = list(yaml.safe_load_all(open(path)))
    except Exception:
        continue
    for doc in docs:
        if not isinstance(doc, dict):
            continue
        if doc.get("kind") == "AppProject":
            projects.extend("\t".join(l) for l in project_lines(path, doc))
        for spec in specs_of(doc):
            if not isinstance(spec, dict):
                continue
            sources = spec.get("sources") or (
                [spec["source"]] if spec.get("source") else []
            )
            name = doc.get("metadata", {}).get("name", "?")
            project = spec.get("project") or "default"
            chart = repo = rev = None
            value_files = []
            for src in sources:
                if not isinstance(src, dict):
                    continue
                if src.get("chart"):
                    chart = src["chart"]
                    repo = src.get("repoURL")
                    rev = src.get("targetRevision")
                own = [
                    vf.split("/", 1)[1] if vf.startswith("$values/") else vf
                    for vf in (src.get("helm") or {}).get("valueFiles") or []
                ]
                local = src.get("path") or ""
                if os.path.isfile(os.path.join(local, "Chart.yaml")):
                    # A chart in this repo: "-" for what it doesn't have.
                    for vf in own or ["-"]:
                        out.append("\t".join([name, "-", local, "-", vf, project]))
                else:
                    value_files.extend(own)
            if chart and repo and rev and value_files:
                for vf in value_files:
                    out.append("\t".join([name, repo, chart, str(rev), vf, project]))

with open(sys.argv[1], "w") as fh:
    fh.write("\n".join(sorted(set(out))) + ("\n" if out else ""))
with open(sys.argv[2], "w") as fh:
    fh.write("".join(l + "\n" for l in projects))
"#;

fn fail(msg: &[u8]) -> i32 {
    err(&cat(&[b"gitops-values-render: ", msg, b"\n"]));
    1
}

fn is_http(repo: &[u8]) -> bool {
    repo.starts_with(b"http://") || repo.starts_with(b"https://")
}

fn host_of(repo: &[u8]) -> Vec<u8> {
    let s = if let Some(rest) = strip_prefix(repo, b"oci://") {
        rest
    } else {
        repo
    };
    match s.iter().position(|&c| c == b'/') {
        Some(i) => s[..i].to_vec(),
        None => s.to_vec(),
    }
}

fn strip_prefix<'a>(hay: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    if hay.len() >= prefix.len() && &hay[..prefix.len()] == prefix {
        Some(&hay[prefix.len()..])
    } else {
        None
    }
}

fn oci_login(host: &[u8], work: &[u8]) -> bool {
    let marker = cat(&[work, b"/.logged-in-", host]);
    if is_file(&marker) {
        return true;
    }

    if let Some(token) = env("GITHUB_TOKEN") {
        if !token.is_empty() {
            let actor = shell_compat::env_or("GITHUB_ACTOR", b"x-access-token");
            let mut cmd = Command::new("helm");
            cmd.arg("registry")
                .arg("login")
                .arg(os(host))
                .arg("-u")
                .arg(os(&actor))
                .arg("--password-stdin")
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            if status_with_input(0, &mut cmd, &token, true) == 0 {
                let _ = shell_compat::write_file(&marker, b"", 0o644);
                return true;
            }
        }
    }

    if shell_compat::which(b"gh").is_some() {
        let r = capture(0, Command::new("gh").arg("auth").arg("token"));
        if r.ok() {
            let gh_token = subst(r.stdout);
            if !gh_token.is_empty() {
                let user_r = capture(
                    0,
                    Command::new("gh")
                        .arg("api")
                        .arg("user")
                        .arg("--jq")
                        .arg(".login"),
                );
                let user = if user_r.ok() && !user_r.stdout.is_empty() {
                    subst(user_r.stdout)
                } else {
                    b"x-access-token".to_vec()
                };
                let mut cmd = Command::new("helm");
                cmd.arg("registry")
                    .arg("login")
                    .arg(os(host))
                    .arg("-u")
                    .arg(os(&user))
                    .arg("--password-stdin")
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                if status_with_input(0, &mut cmd, &gh_token, true) == 0 {
                    let _ = shell_compat::write_file(&marker, b"", 0o644);
                    return true;
                }
            }
        }
    }

    err(&cat(&[
        b"gitops-values-render: no credential for ",
        host,
        b"; set GITHUB_TOKEN or run `gh auth login`\n",
    ]));
    false
}

fn pull_chart(repo: &[u8], chart: &[u8], rev: &[u8], dest: &[u8], work: &[u8]) -> bool {
    for attempt in 1..=3 {
        let _ = std::fs::remove_dir_all(shell_compat::path(dest));
        let _ = shell_compat::mkdir_p(dest);

        let rc = if is_http(repo) {
            status(
                0,
                Command::new("helm")
                    .arg("pull")
                    .arg(os(chart))
                    .arg("--repo")
                    .arg(os(repo))
                    .arg("--version")
                    .arg(os(rev))
                    .arg("--untar")
                    .arg("--untardir")
                    .arg(os(dest))
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null()),
                true,
            )
        } else {
            if !oci_login(&host_of(repo), work) {
                return false;
            }
            let oci_ref = cat(&[b"oci://", repo, b"/", chart]);
            status(
                0,
                Command::new("helm")
                    .arg("pull")
                    .arg(os(&oci_ref))
                    .arg("--version")
                    .arg(os(rev))
                    .arg("--untar")
                    .arg("--untardir")
                    .arg(os(dest))
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null()),
                true,
            )
        };

        if rc == 0 {
            return true;
        }

        err(&cat(&[
            b"gitops-values-render: pull of ",
            chart,
            b"@",
            rev,
            b" failed (attempt ",
            format!("{}", attempt).as_bytes(),
            b"/3), retrying...\n",
        ]));
        if attempt < 3 {
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
    }
    false
}

fn find_chartdir(dest: &[u8], chart: &[u8]) -> Option<Vec<u8>> {
    let candidate = cat(&[dest, b"/", chart]);
    if shell_compat::is_dir(&candidate) {
        return Some(candidate);
    }
    let r = capture(
        0,
        Command::new("find")
            .arg(os(dest))
            .arg("-maxdepth")
            .arg("2")
            .arg("-name")
            .arg("Chart.yaml")
            .arg("-print")
            .arg("-quit"),
    );
    let found = subst(r.stdout);
    if found.is_empty() {
        return None;
    }
    let dir = shell_compat::dirname(&found);
    if shell_compat::is_dir(&dir) {
        Some(dir)
    } else {
        None
    }
}

pub fn run(_args: &[Vec<u8>]) -> i32 {
    // Under `bazel run` the working directory is the runfiles tree, where no
    // Application is; scan the workspace instead. CI runs it from the checkout.
    if let Some(ws) = shell_compat::env("BUILD_WORKSPACE_DIRECTORY") {
        if !ws.is_empty() && std::env::set_current_dir(shell_compat::path(&ws)).is_err() {
            return fail(b"cannot cd to BUILD_WORKSPACE_DIRECTORY");
        }
    }
    if shell_compat::which(b"helm").is_none() {
        return fail(b"helm not found on PATH");
    }
    if shell_compat::which(b"python3").is_none() {
        return fail(b"python3 not found on PATH");
    }
    if status(
        0,
        Command::new("python3")
            .arg("-c")
            .arg("import yaml")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()),
        true,
    ) != 0
    {
        return fail(
            b"PyYAML not importable -- `pip install pyyaml`. The discovery step below \
parses the gitops tree; without it this gate would find no pairs and pass vacuously.",
        );
    }

    let work = match mktemp_dir() {
        Ok(d) => d,
        Err(e) => {
            err(&cat(&[
                b"gitops-values-render: mktemp failed: ",
                e.to_string().as_bytes(),
                b"\n",
            ]));
            return 1;
        }
    };

    let pairs_file = cat(&[&work, b"/pairs.tsv"]);
    let projects_file = cat(&[&work, b"/projects.tsv"]);

    let rc = status_with_input(
        0,
        Command::new("python3")
            .arg("-")
            .arg(os(&pairs_file))
            .arg(os(&projects_file)),
        DISCOVER_PY,
        false,
    );
    if rc != 0 {
        err(b"gitops-values-render: python3 discovery script failed\n");
        let _ = std::fs::remove_dir_all(shell_compat::path(&work));
        return 1;
    }

    let pairs_data = match std::fs::read(shell_compat::path(&pairs_file)) {
        Ok(d) => d,
        Err(_) => Vec::new(),
    };
    if pairs_data.is_empty() {
        let _ = std::fs::remove_dir_all(shell_compat::path(&work));
        return fail(
            b"discovered no chart+values pairs -- the discovery query \
matched nothing, which means this gate is inert. Fix the query, do not delete it.",
        );
    }

    // Each half of the discovery has to find something, or its half of the
    // gate is inert.
    let in_repo = |l: &&[u8]| l.split(|&c| c == b'\t').nth(1) == Some(&b"-"[..]);
    let pairs: Vec<&[u8]> = pairs_data
        .split(|&c| c == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    let pair_count = pairs.len();
    let local_count = pairs.iter().filter(|l| in_repo(l)).count();
    if local_count == 0 || local_count == pair_count {
        let _ = std::fs::remove_dir_all(shell_compat::path(&work));
        return fail(
            b"discovered charts only from this repo, or none from it -- the discovery \
query misses half of them. Fix the query, do not delete it.",
        );
    }
    let projects = std::fs::read_to_string(shell_compat::path(&projects_file))
        .map_err(|e| format!("could not read the AppProjects: {e}"))
        .and_then(|t| kinds::read_projects(&t));
    let projects = match projects {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_dir_all(shell_compat::path(&work));
            return fail(e.as_bytes());
        }
    };
    out(&cat(&[
        b"gitops-values-render: ",
        format!("{}", pair_count).as_bytes(),
        b" chart+values pair(s) to render\n",
    ]));

    let mut rc = 0i32;
    let mut kinds_refused = false;

    for line in shell_compat::lines(&pairs_data) {
        if line.is_empty() {
            continue;
        }
        let fields = shell_compat::read_fields(&line, b"\t", 6);
        if fields.len() < 6 {
            continue;
        }
        let app = &fields[0];
        let repo = &fields[1];
        let chart = &fields[2];
        let rev = &fields[3];
        let values = &fields[4];
        let project = String::from_utf8_lossy(&fields[5]).into_owned();
        let local = repo == b"-";
        let has_values = values != b"-";

        if app.is_empty() {
            continue;
        }

        if has_values && !is_file(values) {
            let _ = std::fs::remove_dir_all(shell_compat::path(&work));
            return fail(&cat(&[app, b": values file ", values, b" does not exist"]));
        }

        // A chart in this repo is where it is; a remote one is pulled.
        let chartdir = if local {
            chart.clone()
        } else {
            let dest = cat(&[&work, b"/", app]);
            if !pull_chart(repo, chart, rev, &dest, &work) {
                let _ = std::fs::remove_dir_all(shell_compat::path(&work));
                return fail(&cat(&[
                    app,
                    b": could not pull ",
                    chart,
                    b" ",
                    rev,
                    b" from ",
                    repo,
                    b" after 3 attempts",
                ]));
            }

            match find_chartdir(&dest, chart) {
                Some(d) => d,
                None => {
                    let _ = std::fs::remove_dir_all(shell_compat::path(&work));
                    return fail(&cat(&[
                        app,
                        b": could not locate the unpacked chart under ",
                        &dest,
                    ]));
                }
            }
        };

        let mut helm = Command::new("helm");
        helm.arg("template")
            .arg(os(&chartdir))
            .arg("--name-template")
            .arg(os(app))
            .arg("--namespace")
            .arg(os(app))
            .arg("--kube-version")
            .arg("1.35.3")
            .arg("--include-crds")
            // Argo CD never applies a chart's test hooks.
            .arg("--skip-tests");
        if has_values {
            helm.arg("--values").arg(os(values));
        }
        let rendered = capture(0, &mut helm);
        let label = if local {
            cat(&[app, b"  (", chart, b")"])
        } else {
            cat(&[app, b"  (", chart, b"@", rev, b")"])
        };

        if !rendered.ok() {
            err(&cat(&[b"  FAIL ", &label, b" values=", values, b"\n"]));
            for eline in shell_compat::lines(&rendered.stderr) {
                err(&cat(&[b"       ", &eline, b"\n"]));
            }
            rc = 1;
            continue;
        }

        let refused = match projects.get(&project) {
            None => vec![format!(
                "its project {project:?} is not defined under gitops/"
            )],
            Some(p) => match kinds::rendered_kinds(&String::from_utf8_lossy(&rendered.stdout)) {
                Err(e) => vec![e],
                Ok(k) if k.is_empty() => vec!["it renders nothing".to_string()],
                Ok(k) => kinds::refused(&project, p, &k).into_iter().collect(),
            },
        };
        if refused.is_empty() {
            out(&cat(&[b"  ok   ", &label, b"\n"]));
            continue;
        }
        err(&cat(&[b"  FAIL ", &label, b"\n"]));
        for r in &refused {
            err(&cat(&[b"       ", r.as_bytes(), b"\n"]));
        }
        kinds_refused = true;
    }

    if rc != 0 {
        let _ = std::fs::remove_dir_all(shell_compat::path(&work));
        return fail(
            b"at least one Application's values do not render against its chart. \
ArgoCD reports this as ComparisonError and STOPS DEPLOYING that app entirely -- \
including unrelated changes queued behind it.",
        );
    }

    if kinds_refused {
        let _ = std::fs::remove_dir_all(shell_compat::path(&work));
        return fail(
            b"at least one Application renders a kind its AppProject does not allow. \
ArgoCD refuses the whole sync, so nothing in that app deploys.",
        );
    }

    out(b"gitops-values-render: all pairs render, and their AppProjects allow every kind\n");
    let _ = std::fs::remove_dir_all(shell_compat::path(&work));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_http_detects_schemes() {
        assert!(is_http(b"http://example.com/charts"));
        assert!(is_http(b"https://charts.example.com"));
        assert!(!is_http(b"ghcr.io/org/charts"));
        assert!(!is_http(b"oci://ghcr.io/org/charts"));
        assert!(!is_http(b""));
    }

    #[test]
    fn host_of_extracts_registry_host() {
        assert_eq!(host_of(b"ghcr.io/org/charts"), b"ghcr.io");
        assert_eq!(host_of(b"ghcr.io"), b"ghcr.io");
        assert_eq!(
            host_of(b"registry.example.com/foo/bar"),
            b"registry.example.com"
        );
    }

    #[test]
    fn strip_prefix_works() {
        assert_eq!(
            strip_prefix(b"oci://ghcr.io", b"oci://"),
            Some(&b"ghcr.io"[..])
        );
        assert_eq!(strip_prefix(b"http://x", b"oci://"), None);
        assert_eq!(strip_prefix(b"", b"oci://"), None);
    }

    #[test]
    fn tsv_parsing_five_fields() {
        let line = b"backstage\thttps://charts.example.com\tbackstage\t2.0.0\tgitops/argocd/platform/backstage/values.yaml";
        let fields = shell_compat::read_fields(line, b"\t", 5);
        assert_eq!(fields.len(), 5);
        assert_eq!(fields[0], b"backstage");
        assert_eq!(fields[1], b"https://charts.example.com");
        assert_eq!(fields[2], b"backstage");
        assert_eq!(fields[3], b"2.0.0");
        assert_eq!(fields[4], b"gitops/argocd/platform/backstage/values.yaml");
    }

    #[test]
    fn tsv_parsing_oci_repo() {
        let line = b"buzz\tghcr.io/block/buzz/charts\tbuzz\t1.2.3\tvalues.yaml";
        let fields = shell_compat::read_fields(line, b"\t", 5);
        assert_eq!(fields.len(), 5);
        assert_eq!(fields[0], b"buzz");
        assert_eq!(fields[1], b"ghcr.io/block/buzz/charts");
        assert!(!is_http(&fields[1]));
        assert_eq!(host_of(&fields[1]), b"ghcr.io");
    }

    #[test]
    fn tsv_parsing_short_line() {
        let line = b"only\ttwo";
        let fields = shell_compat::read_fields(line, b"\t", 5);
        assert_eq!(fields.len(), 5);
        assert_eq!(fields[0], b"only");
        assert_eq!(fields[1], b"two");
        assert!(fields[2].is_empty());
    }
}
