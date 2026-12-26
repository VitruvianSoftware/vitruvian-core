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

//! //tools/ci:gitops_values_render — `helm template` over every chart an ArgoCD
//! Application or ApplicationSet deploys, remote or in this repo, with the
//! values it deploys and the chart's own values.schema.json enforced. Then
//! checks that its AppProject allows every kind the chart rendered (kinds.rs).

mod kinds;

use shell_compat::{
    capture, cat, env, err, is_file, mktemp_dir, os, out, status, status_with_input, subst,
};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Charts pulled, and rendered, at a time.
const AT_ONCE: usize = 6;

/// Writes what there is to check into the folder it is given: `apps.tsv` (one
/// line a chart: name, repo, chart, revision, project, then the arguments for
/// `helm template`, each its own field), `projects.tsv` (kinds.rs reads it),
/// and the values written inside the Applications, one file each.
///
/// It stops, rather than leaves something out, on what it can't work out
/// exactly: a template expression where a name has to be, a setting it doesn't
/// know, a file that doesn't parse. Inside values, an ApplicationSet's quoted
/// text (`{{` + a raw string + `}}`, which keeps alert messages from being
/// expanded) is unwrapped as ArgoCD does; any other expression stops it too.
const DISCOVER_PY: &[u8] = br#"import glob, json, os, re, sys, yaml

WORK = sys.argv[1]
OURS = "github.com/VitruvianSoftware/vitruvian-core"
KUBE_VERSION = "1.35.3"
LISTS = [
    "%sResource%slist" % (scope, colour)
    for scope in ("namespace", "cluster")
    for colour in ("White", "Black")
]
HELM = {
    "releaseName", "namespace", "kubeVersion", "apiVersions", "skipCrds",
    "valueFiles", "values", "valuesObject", "parameters",
    # No bearing on what is rendered: test hooks are always left out.
    "version", "passCredentials", "skipTests",
}
apps, projects = [], []


def stop(where, why):
    sys.exit("gitops-values-render: %s: %s" % (where, why))


def known(where, what, value):
    # A number is refused too: Kubernetes takes only text here, and an unquoted
    # 1.10 has already lost its zero.
    if not isinstance(value, str) or not value or re.search(r"\{\{|[\t\n]", value):
        stop(where, "can't tell what %s is: %r" % (what, value))
    return value


def project_lines(path, doc):
    name = doc["metadata"]["name"]
    yield ("project", name, path)
    for key in LISTS:
        entries = (doc.get("spec") or {}).get(key)
        if entries is None:
            continue
        yield ("list", name, key)
        for e in entries:
            group, kind = e.get("group", ""), e.get("kind", "")
            if set(e) - {"group", "kind"} or re.search(r"[\[\]{}\\\s]", group + kind):
                stop(path, "%s has an entry this can't check: %r" % (key, e))
            yield ("entry", name, key, group, kind)


def expanded(where, go_template, text):
    """What an ApplicationSet makes of `text`, if it only quotes in it."""
    quoted = re.compile(r"\{\{\s*(?:`([^`]*)`|\"([^\"\\]*)\")\s*\}\}")
    if "{{" in (quoted.sub("", text) if go_template else text):
        stop(where, "its values have a template expression, which this can't expand yet")
    return quoted.sub(lambda m: m[1] if m[1] is not None else m[2], text)


def overrides_template(generators):
    """Whether one of these (or one nested in it) has a template of its own."""
    settings = [v for g in generators or [] for v in g.values() if isinstance(v, dict)]
    return any(v.get("template") or overrides_template(v.get("generators")) for v in settings)


def helm_args(where, helm, name, namespace, chart_dir, appset):
    for key in set(helm) - HELM:
        stop(where, "helm.%s is not something this can render yet" % key)
    args = [
        "--name-template", known(where, "the release name", helm.get("releaseName") or name),
        "--namespace", known(where, "the namespace", helm.get("namespace") or namespace or "default"),
        "--kube-version", known(where, "helm.kubeVersion", helm.get("kubeVersion") or KUBE_VERSION),
        "--skip-tests",
    ]
    if not helm.get("skipCrds"):
        args.append("--include-crds")
    for v in helm.get("apiVersions") or []:
        args += ["--api-versions", known(where, "helm.apiVersions", v)]
    # Later ones win, in ArgoCD's order: files, then inline values, then parameters.
    for f in helm.get("valueFiles") or []:
        f = known(where, "helm.valueFiles", f)
        if f.startswith("$"):
            f = f.partition("/")[2]
        elif chart_dir:
            f = os.path.normpath(os.path.join(chart_dir, f))
        else:
            stop(where, "%s is a file inside the remote chart, which this can't use" % f)
        args += ["--values", f]
    inline = helm.get("valuesObject")
    inline = helm.get("values") if inline is None else json.dumps(inline)
    if inline:
        if appset is not None:
            inline = expanded(where, appset.get("goTemplate") is True, inline)
        args += ["--values", "%s/values-%d.yaml" % (WORK, len(apps))]
        with open(args[-1], "w") as fh:
            fh.write(inline)
    for p in helm.get("parameters") or []:
        value = str(p.get("value", ""))
        if not (value.startswith("{") and value.endswith("}")):  # a list
            value = re.sub(r"(?<!\\),", r"\\,", value)
        args += [
            "--set-string" if p.get("forceString") else "--set",
            known(where, "helm.parameters", "%s=%s" % (p["name"], value)),
        ]
    return args


def charts_of(path, doc):
    app, appset = doc, None
    if doc["kind"] == "ApplicationSet":
        appset = doc["spec"]
        app = appset["template"]
        if appset.get("templatePatch"):
            stop(path, "templatePatch is not something this can render yet")
        if overrides_template(appset.get("generators")):
            stop(path, "a generator's own template is not something this can render yet")
    name = known(path, "the Application's name", app["metadata"].get("name"))
    where, spec = "%s: %s" % (path, name), app["spec"]
    project = known(where, "the project", spec.get("project") or "default")
    namespace = (spec.get("destination") or {}).get("namespace")
    for src in spec.get("sources") or [spec.get("source") or {}]:
        chart, chart_dir = src.get("chart"), src.get("path")
        if chart:
            at = [
                known(where, "repoURL", src.get("repoURL")),
                known(where, "the chart", chart),
                known(where, "targetRevision", src.get("targetRevision")),
            ]
            if not re.fullmatch(r"v?\d+\.\d+\.\d+([-+].*)?", at[2]):
                stop(where, "targetRevision %s is not one exact version" % at[2])
            chart_dir = None
        elif chart_dir:
            chart_dir = known(where, "the path", chart_dir)
            if OURS not in src.get("repoURL", ""):
                stop(where, "%s is in another repository" % chart_dir)
            if not os.path.isdir(chart_dir):
                stop(where, "there is no folder %s" % chart_dir)
            if not os.path.isfile(os.path.join(chart_dir, "Chart.yaml")):
                if src.get("helm") is not None:
                    stop(where, "%s has no Chart.yaml, but helm settings" % chart_dir)
                continue  # plain manifests
            at = ["-", chart_dir, "-"]
        else:
            continue  # only a `ref`, for the values files
        args = helm_args(where, src.get("helm") or {}, name, namespace, chart_dir, appset)
        apps.append([name] + at + [project] + args)


def objects(doc):
    """The objects in a document: itself, or a list's items."""
    if isinstance(doc, dict) and isinstance(doc.get("items"), list):
        return [o for item in doc["items"] for o in objects(item)]
    return [doc] if isinstance(doc, dict) else []


# Every file ArgoCD would read. One that names such a kind anywhere has to parse.
paths = [os.path.join(d, f) for d, _, files in os.walk("gitops") for f in files]
for path in sorted(p for p in paths if p.endswith((".yaml", ".yml", ".json"))):
    with open(path) as fh:
        text = fh.read()
    if not re.search(r"\bkind[\"']?\s*:\s*[\"']?App(lication(Set)?|Project)\b", text):
        continue
    try:
        docs = [json.loads(text)] if path.endswith(".json") else list(yaml.safe_load_all(text))
    except (yaml.YAMLError, ValueError) as e:
        stop(path, "does not parse: %s" % e)
    for doc in (o for d in docs for o in objects(d)):
        if doc.get("kind") == "AppProject":
            projects.extend(project_lines(path, doc))
        elif doc.get("kind") in ("Application", "ApplicationSet"):
            charts_of(path, doc)

for file, rows in (("apps", apps), ("projects", projects)):
    with open("%s/%s.tsv" % (WORK, file), "w") as fh:
        fh.writelines("\t".join(r) + "\n" for r in rows)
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

/// The file a chart is kept in, in the folder of pulled charts: another name
/// for every other chart, since nothing in the three parts reads as `@`.
fn chart_file(repo: &str, chart: &str, rev: &str) -> String {
    let safe = |part: &str| -> String {
        part.bytes()
            .map(|b| match b {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'+' => {
                    char::from(b).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    };
    format!("{}@{}@{}.tgz", safe(repo), safe(chart), safe(rev))
}

/// Removes the charts in `dir` that no Application uses any more, so a folder
/// kept from run to run doesn't grow with every upgrade. Only files named as
/// [`chart_file`] names them are touched.
fn drop_unused(dir: &Path, used: &[PathBuf]) {
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, name) = (file.path(), file.file_name());
        let name = name.to_string_lossy();
        let ours = name.ends_with(".tgz") && name.matches('@').count() == 2;
        if ours && !used.contains(&path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Whether `file` is a whole archive. A registry can answer with a web page,
/// or stop halfway.
fn is_whole(file: &Path) -> bool {
    capture(0, Command::new("gzip").arg("-t").arg(file)).ok()
}

/// Pulls a chart into `dir` (three attempts) unless it is there already and
/// whole, and returns its file, which helm renders as it is. A version is never published
/// twice with other contents, so a chart pulled once stays good.
fn pull_chart(dir: &Path, work: &Path, repo: &str, chart: &str, rev: &str) -> Option<PathBuf> {
    let name = chart_file(repo, chart, rev);
    let kept = dir.join(&name);
    if is_whole(&kept) {
        return Some(kept);
    }
    // Pulled elsewhere and moved in whole: a file in `dir` is a whole chart.
    let pulling = work.join(name + ".pulling");
    for attempt in 1..=3 {
        let _ = std::fs::remove_dir_all(&pulling);
        std::fs::create_dir_all(&pulling).ok()?;
        let mut helm = Command::new("helm");
        helm.arg("pull");
        if is_http(repo.as_bytes()) {
            helm.args([chart, "--repo", repo]);
        } else {
            helm.arg(format!("oci://{repo}/{chart}"));
        }
        helm.args(["--version", rev, "--destination"]).arg(&pulling);
        let pulled = capture(0, &mut helm);
        let file = std::fs::read_dir(&pulling)
            .ok()
            .and_then(|mut d| d.next()?.ok())
            .map(|f| f.path());
        if let (true, Some(file)) = (pulled.ok(), file.filter(|f| is_whole(f))) {
            let part = kept.with_extension("part");
            std::fs::copy(file, &part).ok()?;
            std::fs::rename(part, &kept).ok()?;
            return Some(kept);
        }
        let why = if pulled.ok() {
            b"what came is not a whole archive".to_vec()
        } else {
            subst(pulled.stderr)
        };
        err(&cat(&[
            format!("gitops-values-render: pull of {chart}@{rev} failed (attempt {attempt}/3): ")
                .as_bytes(),
            &why,
            b"\n",
        ]));
        if attempt < 3 {
            std::thread::sleep(std::time::Duration::from_secs(5));
        }
    }
    None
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

    let rc = check(&work);
    let _ = std::fs::remove_dir_all(shell_compat::path(&work));
    rc
}

/// One chart an Application deploys.
#[derive(Debug, PartialEq)]
struct App {
    name: String,
    /// `-` for a chart in this repo, whose folder is then `chart`.
    repo: String,
    chart: String,
    rev: String,
    project: String,
    /// What `helm template` takes after the chart.
    args: Vec<String>,
}

impl App {
    fn in_repo(&self) -> bool {
        self.repo == "-"
    }
    fn label(&self) -> String {
        if self.in_repo() {
            format!("{}  ({})", self.name, self.chart)
        } else {
            format!("{}  ({}@{})", self.name, self.chart, self.rev)
        }
    }
    /// What has to be pulled for it.
    fn remote(&self) -> Option<(&str, &str, &str)> {
        (!self.in_repo()).then_some((&self.repo, &self.chart, &self.rev))
    }
}

/// Reads `apps.tsv`. Finding no chart in this repo, or no remote one, means
/// the discovery is broken, not that there is nothing to check.
fn read_apps(tsv: &str) -> Result<Vec<App>, String> {
    let mut apps = Vec::new();
    for line in tsv.lines() {
        let f: Vec<String> = line.split('\t').map(str::to_string).collect();
        let [name, repo, chart, rev, project, args @ ..] = &f[..] else {
            return Err(format!("unreadable line from the discovery: {line:?}"));
        };
        apps.push(App {
            name: name.clone(),
            repo: repo.clone(),
            chart: chart.clone(),
            rev: rev.clone(),
            project: project.clone(),
            args: args.to_vec(),
        });
    }
    let in_repo = apps.iter().filter(|a| a.in_repo()).count();
    if in_repo == 0 || in_repo == apps.len() {
        return Err(format!(
            "discovered {} charts, {in_repo} of them in this repo -- the discovery query \
misses some, which means this gate is inert. Fix the query, do not delete it.",
            apps.len()
        ));
    }
    Ok(apps)
}

/// `f` over `items`, [`AT_ONCE`] at a time, results in order.
fn in_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..AT_ONCE.min(items.len()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                let Some(item) = items.get(i) else { break };
                let r = f(i, item);
                done.lock().unwrap().push((i, r));
            });
        }
    });
    let mut done = done.into_inner().unwrap();
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, r)| r).collect()
}

enum Outcome {
    Ok,
    /// It does not render: what helm said.
    Unrendered(Vec<u8>),
    /// It renders what its project does not allow, or can't be judged.
    Refused(Vec<String>),
}

fn render(app: &App, chart: &Path, project: Option<&kinds::Project>) -> Outcome {
    let mut helm = Command::new("helm");
    helm.arg("template").arg(chart).args(&app.args);
    let rendered = capture(0, &mut helm);
    if !rendered.ok() {
        return Outcome::Unrendered(rendered.stderr);
    }
    let refused = match project {
        None => vec![format!(
            "its project {:?} is not defined under gitops/",
            app.project
        )],
        Some(p) => match kinds::rendered_kinds(&String::from_utf8_lossy(&rendered.stdout)) {
            Err(e) => vec![e],
            Ok(k) if k.is_empty() => vec!["it renders nothing".to_string()],
            Ok(k) => kinds::refused(&app.project, p, &k).into_iter().collect(),
        },
    };
    if refused.is_empty() {
        Outcome::Ok
    } else {
        Outcome::Refused(refused)
    }
}

/// Everything after the preconditions, in the scratch folder `work`.
fn check(work: &[u8]) -> i32 {
    let rc = status_with_input(
        0,
        Command::new("python3").arg("-").arg(os(work)),
        DISCOVER_PY,
        false,
    );
    if rc != 0 {
        return fail(b"the discovery step stopped (see above)");
    }
    let read = |file: &str| {
        std::fs::read_to_string(shell_compat::path(work).join(file))
            .map_err(|e| format!("could not read {file}: {e}"))
    };
    let found = read("apps.tsv")
        .and_then(|t| read_apps(&t))
        .and_then(|apps| Ok((apps, kinds::read_projects(&read("projects.tsv")?)?)));
    let (apps, projects) = match found {
        Ok(f) => f,
        Err(e) => return fail(e.as_bytes()),
    };
    out(format!(
        "gitops-values-render: {} chart(s) to render, {} of them in this repo\n",
        apps.len(),
        apps.iter().filter(|a| a.in_repo()).count()
    )
    .as_bytes());

    // Several Applications can share a chart: each is pulled once. CI keeps
    // the folder from run to run, so a registry that is down doesn't fail it.
    let charts: Vec<_> = apps
        .iter()
        .filter_map(App::remote)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let work_dir = shell_compat::path(work);
    let dir = match env("CHART_CACHE_DIR") {
        Some(d) if !d.is_empty() => shell_compat::path(&d),
        _ => work_dir.join("charts"),
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return fail(format!("could not make {}: {e}", dir.display()).as_bytes());
    }
    // ghcr.io refuses helm's anonymous pulls even of public charts; the other
    // registries take them.
    let from_ghcr = |(repo, chart, rev): &(&str, &str, &str)| {
        !is_http(repo.as_bytes())
            && host_of(repo.as_bytes()) == b"ghcr.io"
            && !is_whole(&dir.join(chart_file(repo, chart, rev)))
    };
    if charts.iter().any(from_ghcr) && !oci_login(b"ghcr.io", work) {
        return fail(b"could not sign in to ghcr.io");
    }
    let files = in_parallel(&charts, |_, (repo, chart, rev)| {
        pull_chart(&dir, &work_dir, repo, chart, rev)
            .ok_or_else(|| format!("could not pull {chart} {rev} from {repo} after 3 attempts"))
    });
    let files: Vec<PathBuf> = match files.into_iter().collect() {
        Ok(f) => f,
        Err(e) => return fail(e.as_bytes()),
    };
    drop_unused(&dir, &files);

    let outcomes = in_parallel(&apps, |_, app| {
        let chart = match app.remote() {
            None => Path::new(&app.chart),
            Some(c) => &files[charts.binary_search(&c).expect("pulled above")],
        };
        render(app, chart, projects.get(&app.project))
    });

    let (mut unrendered, mut refused) = (false, false);
    for (app, outcome) in apps.iter().zip(outcomes) {
        let label = app.label();
        let lines: Vec<Vec<u8>> = match outcome {
            Outcome::Ok => {
                out(format!("  ok   {label}\n").as_bytes());
                continue;
            }
            Outcome::Unrendered(e) => {
                unrendered = true;
                shell_compat::lines(&e)
            }
            Outcome::Refused(why) => {
                refused = true;
                why.into_iter().map(String::into_bytes).collect()
            }
        };
        err(format!("  FAIL {label}\n").as_bytes());
        for l in lines {
            err(&cat(&[b"       ", &l, b"\n"]));
        }
    }

    if unrendered {
        return fail(
            b"at least one Application's values do not render against its chart. \
ArgoCD reports this as ComparisonError and STOPS DEPLOYING that app entirely -- \
including unrelated changes queued behind it.",
        );
    }
    if refused {
        return fail(
            b"at least one Application renders a kind its AppProject does not allow. \
ArgoCD refuses the whole sync, so nothing in that app deploys.",
        );
    }
    out(b"gitops-values-render: all charts render, and their AppProjects allow every kind\n");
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
    fn apps_are_read_with_their_arguments() {
        let apps = read_apps(
            "buzz\tghcr.io/block/buzz/charts\tbuzz\t1.2.3\tbuzz-project\t--namespace\tbuzz\n\
             relay\t-\tapps/relay/chart\t-\trelay-project\t--set\ta=b c\n",
        )
        .unwrap();
        assert_eq!(apps.len(), 2);
        assert_eq!(
            apps[0].remote(),
            Some(("ghcr.io/block/buzz/charts", "buzz", "1.2.3"))
        );
        assert_eq!(apps[0].args, ["--namespace", "buzz"]);
        assert_eq!(apps[0].label(), "buzz  (buzz@1.2.3)");
        assert_eq!(apps[1].remote(), None);
        assert_eq!(apps[1].project, "relay-project");
        assert_eq!(apps[1].args, ["--set", "a=b c"]);
        assert_eq!(apps[1].label(), "relay  (apps/relay/chart)");
    }

    #[test]
    fn a_discovery_that_misses_half_is_an_error() {
        let remote = "buzz\tghcr.io/x\tbuzz\t1\tp\n";
        let in_repo = "relay\t-\tapps/relay\t-\tp\n";
        assert!(read_apps(&format!("{remote}{in_repo}")).is_ok());
        for bad in ["", remote, in_repo, "only\ttwo\n"] {
            assert!(read_apps(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_chart_that_is_there_is_not_pulled_again() {
        let dir = shell_compat::path(&mktemp_dir().unwrap());
        let (repo, chart, rev) = ("https://none.invalid/a b", "c", "v1.0.0+x");
        let file = dir.join(chart_file(repo, chart, rev));
        let plain = dir.join("plain");
        std::fs::write(&plain, "a chart ".repeat(1000)).unwrap();
        assert!(capture(0, Command::new("gzip").arg(&plain)).ok());
        std::fs::rename(dir.join("plain.gz"), &file).unwrap();
        assert_eq!(pull_chart(&dir, &dir, repo, chart, rev), Some(file.clone()));

        // One that isn't whole is not taken for a chart.
        let whole = std::fs::read(&file).unwrap();
        for bad in [&whole[..whole.len() / 2], b"<html>Sorry</html>", b""] {
            std::fs::write(&file, bad).unwrap();
            assert!(!is_whole(&file), "{} bytes", bad.len());
        }
        assert!(!is_whole(&dir.join("missing")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_charts_no_longer_used_are_dropped() {
        let dir = shell_compat::path(&mktemp_dir().unwrap());
        let (old, new) = (chart_file("r", "c", "1.0.0"), chart_file("r", "c", "1.0.1"));
        for f in [&old, &new, "notes.txt", "mine.tgz"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        drop_unused(&dir, &[dir.join(&new)]);
        let mut left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|f| f.unwrap().file_name().into_string().unwrap())
            .collect();
        left.sort_unstable();
        assert_eq!(left, ["mine.tgz", "notes.txt", &new]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn every_chart_has_a_file_of_its_own() {
        assert_eq!(
            chart_file("https://a.b/c", "d", "v1.0.0+x"),
            "https%3A%2F%2Fa.b%2Fc@d@v1.0.0+x.tgz"
        );
        let names: BTreeSet<String> = [
            ("a/b", "c", "1"),
            ("a_b", "c", "1"),
            ("a:b", "c", "1"),
            ("a%2Fb", "c", "1"),
            ("a", "b_c", "1"),
            ("a", "b", "c_1"),
            ("a@b", "c", "1"),
            ("a", "b@c", "1"),
        ]
        .iter()
        .map(|(repo, chart, rev)| chart_file(repo, chart, rev))
        .collect();
        assert_eq!(names.len(), 8, "{names:?}");
    }

    #[test]
    fn work_in_parallel_comes_back_in_order() {
        let items: Vec<u64> = (0..40).collect();
        let got = in_parallel(&items, |i, n| {
            std::thread::sleep(std::time::Duration::from_millis(3 - n % 3));
            (i as u64, n * 2)
        });
        assert_eq!(got, items.iter().map(|n| (*n, n * 2)).collect::<Vec<_>>());
        assert_eq!(in_parallel(&[] as &[u64], |_, n| *n), Vec::<u64>::new());
    }

    /// Runs the discovery on a tree of `files` (path, contents) and returns
    /// `apps.tsv`, `projects.tsv` and the inline values files it wrote, or what
    /// it stopped with. `FILES` stands for the folder it writes into.
    fn discover(files: &[(&str, &str)]) -> Result<(Vec<String>, Vec<String>, Vec<String>), String> {
        let python = std::env::var("PYYAML_PYTHON").expect("PYYAML_PYTHON is set by BUILD");
        let python = std::fs::canonicalize(python).unwrap();
        let root = shell_compat::path(&mktemp_dir().unwrap());
        let (tree, work) = (root.join("tree"), root.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&tree).unwrap();
        for (path, body) in files {
            let p = tree.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        let script = root.join("discover.py");
        std::fs::write(&script, DISCOVER_PY).unwrap();
        // One at a time: this Python sets its environment up in a shared folder
        // when it starts.
        static PYTHON: Mutex<()> = Mutex::new(());
        let one = PYTHON.lock().unwrap_or_else(|e| e.into_inner());
        let o = Command::new(python)
            .arg("-")
            .arg(&work)
            .current_dir(&tree)
            .stdin(std::fs::File::open(script).unwrap())
            .output()
            .unwrap();
        drop(one);
        let files = work.display().to_string();
        let lines = |f: &str| -> Vec<String> {
            let t = std::fs::read_to_string(work.join(f)).unwrap_or_default();
            t.replace(&files, "FILES")
                .lines()
                .map(str::to_string)
                .collect()
        };
        let got = if o.status.success() {
            let values = (0..9)
                .filter_map(|i| std::fs::read_to_string(work.join(format!("values-{i}.yaml"))).ok())
                .collect();
            Ok((lines("apps.tsv"), lines("projects.tsv"), values))
        } else {
            Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
        };
        let _ = std::fs::remove_dir_all(&root);
        got
    }

    /// One Application, whose `spec` is given.
    fn application(spec: &str) -> String {
        format!("kind: Application\nmetadata: {{name: relay}}\nspec: {spec}\n")
    }

    const OURS: &str = "repoURL: 'https://github.com/VitruvianSoftware/vitruvian-core.git'";
    const CHART: (&str, &str) = ("apps/relay/Chart.yaml", "name: relay\n");
    const PLAIN: (&str, &str) = ("gitops/plain/x.yaml", "kind: ConfigMap\n");

    #[test]
    fn an_in_repo_chart_is_rendered_with_everything_argocd_gives_it() {
        let app = application(&format!(
            "{{project: relay-project, destination: {{namespace: relay-ns}}, sources: [
               {{{OURS}, ref: values}},
               {{{OURS}, path: apps/relay, helm: {{
                 releaseName: gateway, apiVersions: [a/v1], skipCrds: true,
                 valueFiles: [$values/gitops/one.yaml, ../two.yaml],
                 values: 'text: 1', valuesObject: {{a: {{b: 1}}}},
                 parameters: [{{name: c, value: 'x,y\\,z'}}, {{name: l, value: '{{p,q}}'}}, {{name: d, value: '1', forceString: true}}]}}}}]}}"
        ));
        let (apps, _, values) = discover(&[CHART, ("gitops/a.yaml", &app)]).unwrap();
        assert_eq!(
            apps,
            [[
                "relay\t-\tapps/relay\t-\trelay-project",
                "--name-template\tgateway\t--namespace\trelay-ns\t--kube-version\t1.35.3",
                "--skip-tests\t--api-versions\ta/v1",
                "--values\tgitops/one.yaml\t--values\tapps/two.yaml\t--values\tFILES/values-0.yaml",
                "--set\tc=x\\,y\\,z\t--set\tl={p,q}\t--set-string\td=1",
            ]
            .join("\t")]
        );
        assert_eq!(values, [r#"{"a": {"b": 1}}"#], "valuesObject wins");
    }

    #[test]
    fn every_chart_of_an_applicationset_is_found_with_its_inline_values() {
        let set = "kind: ApplicationSet
metadata: {name: the-set}
spec:
  goTemplate: true
  template:
    metadata: {name: db}
    spec:
      sources:
        - {repoURL: https://charts.example.com, chart: cluster, targetRevision: 0.8.1, helm: {values: \"m: '{{ `{{ $labels.node }}` }}'\"}}
        - {repoURL: ghcr.io/x/charts, chart: other, targetRevision: '1.10.0'}
";
        // A .yml file counts too; a file with neither kind may be anything.
        let (apps, _, values) = discover(&[
            ("gitops/deep/er/a.yml", set),
            ("gitops/b.yaml", "{{ no yaml"),
        ])
        .unwrap();
        let common = "--name-template\tdb\t--namespace\tdefault\t--kube-version\t1.35.3\t--skip-tests\t--include-crds";
        assert_eq!(
            apps,
            [
                format!("db\thttps://charts.example.com\tcluster\t0.8.1\tdefault\t{common}\t--values\tFILES/values-0.yaml"),
                format!("db\tghcr.io/x/charts\tother\t1.10.0\tdefault\t{common}"),
            ]
        );
        assert_eq!(values, ["m: '{{ $labels.node }}'"]);
    }

    #[test]
    fn a_generators_values_can_have_any_name() {
        // Not a template of its own: only a value to fill one in with.
        let set = "kind: ApplicationSet\nmetadata: {name: s}\nspec:\n  goTemplate: true\n  \
                   generators: [{list: {elements: [{template: web}]}}]\n  template: {metadata: \
                   {name: a}, spec: {source: {repoURL: https://c.example.com, chart: c, \
                   targetRevision: 1.0.0}}}\n";
        assert_eq!(discover(&[("gitops/a.yaml", set)]).unwrap().0.len(), 1);
    }

    #[test]
    fn an_application_is_found_however_it_is_written() {
        let spec = r#""spec": {"source": {"repoURL": "https://c.example.com", "chart": "c", "targetRevision": "1.0.0"}}"#;
        let one = |name: &str| {
            format!(r#"{{"metadata": {{"name": "{name}"}}, {spec}, "kind": "Application"}}"#)
        };
        let list = format!("kind: List\nitems:\n  - {}\n  - {}\n", one("l1"), one("l2"));
        let quoted = format!("'kind': Application\nmetadata: {{name: q}}\n{spec}\n");
        let (apps, _, _) = discover(&[
            ("gitops/flow.yaml", &one("flow")),
            ("gitops/x.json", &one("json").replacen('{', "{\n\t", 1)),
            ("gitops/.hidden/.a.yaml", &one("hidden")),
            ("gitops/list.yaml", &list),
            ("gitops/quoted.yml", &quoted),
        ])
        .unwrap();
        let mut names: Vec<_> = apps.iter().map(|a| a.split('\t').next().unwrap()).collect();
        names.sort_unstable();
        assert_eq!(names, ["flow", "hidden", "json", "l1", "l2", "q"]);
    }

    #[test]
    fn projects_and_plain_manifests() {
        let project = "kind: AppProject
metadata: {name: p}
spec:
  clusterResourceWhitelist: []
  namespaceResourceWhitelist: [{group: apps, kind: Deployment}, {group: '', kind: '*'}]
";
        let plain = application(&format!("{{source: {{{OURS}, path: gitops/plain}}}}"));
        let (apps, projects, _) =
            discover(&[("gitops/p.yaml", project), ("gitops/a.yaml", &plain), PLAIN]).unwrap();
        assert_eq!(apps, Vec::<String>::new(), "no chart in gitops/plain");
        assert_eq!(
            projects,
            [
                "project\tp\tgitops/p.yaml",
                "list\tp\tnamespaceResourceWhitelist",
                "entry\tp\tnamespaceResourceWhitelist\tapps\tDeployment",
                "entry\tp\tnamespaceResourceWhitelist\t\t*",
                "list\tp\tclusterResourceWhitelist",
            ]
        );
    }

    #[test]
    fn the_discovery_stops_on_what_it_cannot_work_out() {
        let remote = "repoURL: https://c.example.com, chart: c, targetRevision: '1.0.0'";
        let set = |name: &str, more: &str, source: &str| {
            format!(
                "kind: ApplicationSet\nmetadata: {{name: s}}\nspec:\n  {more}\n  template: {{metadata: {{name: '{name}'}}, spec: {{source: {{{source}}}}}}}\n"
            )
        };
        let project = |entry: &str| {
            format!("kind: AppProject\nmetadata: {{name: p}}\nspec: {{clusterResourceWhitelist: [{entry}]}}\n")
        };
        for (doc, why) in [
            (set("{{ .name }}", "", remote), "the Application's name"),
            (
                set("s", "", &format!("{OURS}, path: 'apps/{{{{ .x }}}}'")),
                "the path",
            ),
            (set("s", "templatePatch: x", remote), "templatePatch"),
            (
                set(
                    "s",
                    "",
                    &format!("{remote}, helm: {{values: 'a: \"{{{{ .x }}}}\"'}}"),
                ),
                "template expression",
            ),
            (
                application(&format!(
                    "{{source: {{{remote}, helm: {{fileParameters: []}}}}}}"
                )),
                "helm.fileParameters",
            ),
            (
                application(&format!(
                    "{{source: {{{remote}, helm: {{valueFiles: [in.yaml]}}}}}}"
                )),
                "inside the remote chart",
            ),
            (
                application(&format!("{{source: {{{OURS}, path: gitops/plian}}}}")),
                "no folder gitops/plian",
            ),
            (
                application(&format!(
                    "{{source: {{{OURS}, path: gitops/plain, helm: {{values: 'a: 1'}}}}}}"
                )),
                "no Chart.yaml",
            ),
            (
                application(&format!(
                    "{{source: {{{OURS}, path: gitops/plain, helm: {{}}}}}}"
                )),
                "no Chart.yaml",
            ),
            (
                set(
                    "s",
                    "generators: [{matrix: {generators: [{clusters: {template: {spec: {}}}}]}}]",
                    remote,
                ),
                "a generator's own template",
            ),
            (
                set(
                    "s",
                    "",
                    &format!("{remote}, helm: {{values: 'a: \"{{{{ `x` }}}}\"'}}"),
                ),
                "template expression",
            ),
            (
                application("{source: {repoURL: https://github.com/x/y, path: chart}}"),
                "another repository",
            ),
            (
                application("{source: {repoURL: https://c.example.com, chart: c}}"),
                "targetRevision",
            ),
            (
                application(
                    "{source: {repoURL: https://c.example.com, chart: c, targetRevision: '1.*'}}",
                ),
                "not one exact version",
            ),
            (
                application(
                    "{source: {repoURL: https://c.example.com, chart: c, targetRevision: 1.10}}",
                ),
                "targetRevision",
            ),
            (format!("{}\n  bad: [", application("{}")), "does not parse"),
            (
                project("{group: '', kind: Namespace, name: a}"),
                "can't check",
            ),
            (project("{group: '', kind: 'N[ao]*'}"), "can't check"),
        ] {
            let e = discover(&[("gitops/a.yaml", &doc), PLAIN]).expect_err(&doc);
            assert!(e.contains(why) && e.contains("gitops/a.yaml"), "{why}: {e}");
            assert!(!e.contains("Traceback"), "{e}");
        }
    }
}
