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

//! headscale_ops.sh: the headscale CLI inside its pod, behind one target
//! per operation. Each runs `kubectl exec -c headscale POD -- headscale ...`
//! and exits with its status.

use shell_compat as sc;

use super::common::*;

const SUBCMDS: &str = "raw|apikey-create|apikey-list|apikey-expire|user-create|user-list|user-destroy|node-list|node-register|node-delete|preauthkey-create|preauthkey-list|policy-check|policy-set|policy-sync-pause|policy-sync-resume";

const PAUSE_CONFIGMAP_NAME: &[u8] = b"headscale-policy-sync-pause";
const PAUSE_CONFIGMAP_YAML: &[u8] = b"\
apiVersion: v1
kind: ConfigMap
metadata:
  name: headscale-policy-sync-pause
  namespace: headscale
data:
  paused: \"true\"
";

pub fn main(args: &[Vec<u8>]) -> i32 {
    match run_ops(args) {
        Ok(c) | Err(c) => c,
    }
}

fn run_ops(args: &[Vec<u8>]) -> Res<i32> {
    let sub = param(
        args,
        1,
        41,
        &format!("usage: headscale-SUBCMD ({})", SUBCMDS),
    )?;
    let a: Vec<&[u8]> = args[1..].iter().map(|x| x.as_slice()).collect();
    let k = preflight(
        &process_env,
        &|path| std::env::set_var("KUBECONFIG", sc::os(path)),
        &|| std::process::Command::new("kubectl"),
    )?;
    if let Some(st) = policy_sync(&sub, &a, &k, &kubectl) {
        return st;
    }
    let pod = headscale_pod(&k)?;
    let kexec = |words: &[&[u8]], rest: &[&[u8]]| -> i32 {
        let mut c = kubectl(
            &k,
            &[
                b"-n",
                b"headscale",
                b"exec",
                b"-c",
                b"headscale",
                &pod,
                b"--",
                b"headscale",
            ],
        );
        for w in words.iter().chain(rest.iter()) {
            c.arg(sc::os(w));
        }
        run(0, &mut c, false)
    };
    let st = match sub.as_slice() {
        b"raw" => kexec(&[], &a),
        b"apikey-create" => kexec(&[b"apikeys", b"create"], &a),
        b"apikey-list" => kexec(&[b"apikeys", b"list"], &a),
        b"apikey-expire" => kexec(&[b"apikeys", b"expire"], &a),
        b"user-create" => {
            let user = param(&args[1..], 1, 75, "usage: headscale-user-create USERNAME")?;
            assign_exported("USER", &user);
            kexec(&[b"users", b"create", &user], &[])
        }
        b"user-list" => kexec(&[b"users", b"list"], &a),
        b"user-destroy" => {
            // "$@" still holds USERNAME (the script never shifts it off), so
            // headscale gets it twice: `users destroy NAME NAME ...`.
            let user = param(&args[1..], 1, 82, "usage: headscale-user-destroy USERNAME")?;
            assign_exported("USER", &user);
            kexec(&[b"users", b"destroy", &user], &a)
        }
        b"node-list" => kexec(&[b"nodes", b"list"], &a),
        b"node-register" => kexec(&[b"nodes", b"register"], &a),
        b"node-delete" => {
            let node = param(&args[1..], 1, 92, "usage: headscale-node-delete NODE_ID")?;
            kexec(&[b"nodes", b"delete", b"--identifier", &node], &[])
        }
        b"preauthkey-create" => kexec(&[b"preauthkeys", b"create"], &a),
        b"preauthkey-list" => kexec(&[b"preauthkeys", b"list"], &a),
        b"policy-check" => {
            let policy = read_policy(&a)?;
            policy_exec(&k, &pod, b"check", &policy)?
        }
        b"policy-set" => {
            // Read once, so the bytes `set` sends are the bytes `check` passed
            // even if the file changes in between.
            let policy = read_policy(&a)?;
            let st = policy_exec(&k, &pod, b"check", &policy)?;
            if st != 0 {
                return die(
                    st,
                    b"ERROR: policy check did not pass (see the output above); the live policy was not changed.",
                );
            }
            policy_exec(&k, &pod, b"set", &policy)?
        }
        _ => return die(2, &sc::cat(&[b"ERROR: unknown subcmd '", &sub, b"'"])),
    };
    Ok(st)
}

/// The running headscale pod's name, or the "is it synced?" error.
pub fn headscale_pod(k: &[u8]) -> Res<Vec<u8>> {
    let (_, pod) = capture_quiet(
        0,
        kubectl(
            k,
            &[
                b"-n",
                b"headscale",
                b"get",
                b"pods",
                b"-l",
                b"app.kubernetes.io/name=headscale",
                b"-o",
                b"jsonpath={.items[0].metadata.name}",
            ],
        ),
    );
    if pod.is_empty() {
        return die(
            1,
            b"ERROR: no running headscale pod found in namespace 'headscale' (kubectl get pods -n headscale -l app.kubernetes.io/name=headscale). Is the headscale Application synced?",
        );
    }
    Ok(pod)
}

/// The script's checks before any subcommand: default $KUBECONFIG to
/// ~/.kube/cluster.yaml (and export it), pick the kube context, and require
/// kubectl on PATH. Ok carries the context.
///
/// Variables are read through `env`, the default goes to `export_kubeconfig`
/// (which sets the real variable in the real program), and `kubectl` starts
/// the kubectl that lists contexts, so a test can run all of it without
/// touching the process environment the other tests share.
fn preflight(
    env: EnvLookup,
    export_kubeconfig: &dyn Fn(&[u8]),
    kubectl: &dyn Fn() -> std::process::Command,
) -> Res<Vec<u8>> {
    let default = kubeconfig_default(44, env)?;
    if let Some(path) = &default {
        export_kubeconfig(path);
    }
    // What the environment holds once that default is exported.
    let env_now = |name: &str| match (&default, name) {
        (Some(path), "KUBECONFIG") => Some(path.clone()),
        _ => env(name),
    };
    let k = kctx_with(&env_now, kubectl);
    if !have_with("kubectl", env) {
        return die(1, b"ERROR: kubectl not found on PATH.");
    }
    Ok(k)
}

/// `policy-sync-pause` and `policy-sync-resume`: create or delete the
/// ConfigMap that pauses the policy sync. None for any other subcommand.
/// `kubectl` builds each kubectl command (`common::kubectl` in the real
/// program), so a test can point it at a stand-in without changing PATH for
/// the whole test process.
fn policy_sync(
    sub: &[u8],
    a: &[&[u8]],
    k: &[u8],
    kubectl: &dyn Fn(&[u8], &[&[u8]]) -> std::process::Command,
) -> Option<Res<i32>> {
    let st = match sub {
        b"policy-sync-pause" => {
            if !a.is_empty() {
                return Some(die(2, b"usage: headscale-policy-sync-pause"));
            }
            Ok(feed(
                0,
                kubectl(k, &[b"-n", b"headscale", b"apply", b"-f", b"-"]),
                PAUSE_CONFIGMAP_YAML,
                None,
            ))
        }
        b"policy-sync-resume" => {
            if !a.is_empty() {
                return Some(die(2, b"usage: headscale-policy-sync-resume"));
            }
            Ok(run(
                0,
                &mut kubectl(
                    k,
                    &[
                        b"-n",
                        b"headscale",
                        b"delete",
                        b"configmap",
                        PAUSE_CONFIGMAP_NAME,
                        b"--ignore-not-found",
                    ],
                ),
                false,
            ))
        }
        _ => return None,
    };
    Some(st)
}

/// The policy file in git that `policy-check`/`policy-set` send by default.
const POLICY_FILE: &str = "gitops/argocd/platform/headscale/policy.hujson";

/// The policy file's contents: $1 (relative to the workspace) or
/// [`POLICY_FILE`]. An unreadable file is its own error, never reported as a
/// failed policy check.
fn read_policy(rest: &[&[u8]]) -> Res<Vec<u8>> {
    cd_workspace(120)?;
    let path: Vec<u8> = rest
        .first()
        .map(|p| p.to_vec())
        .unwrap_or_else(|| POLICY_FILE.as_bytes().to_vec());
    match std::fs::read(sc::path(&path)) {
        Ok(b) => Ok(b),
        Err(e) => die(
            1,
            &sc::cat(&[
                b"ERROR: cannot read ",
                &path,
                b": ",
                sc::strerror(&e).as_bytes(),
            ]),
        ),
    }
}

/// `headscale policy {check,set} -f /dev/stdin` with `policy` written to the
/// command's stdin over `kubectl exec -i`, so nothing has to be copied into
/// the pod.
fn policy_exec(k: &[u8], pod: &[u8], verb: &[u8], policy: &[u8]) -> Res<i32> {
    use std::io::Write;
    use std::process::Stdio;
    let mut c = kubectl(
        k,
        &[
            b"-n",
            b"headscale",
            b"exec",
            b"-i",
            b"-c",
            b"headscale",
            pod,
            b"--",
            b"headscale",
            b"policy",
            verb,
            b"-f",
            b"/dev/stdin",
        ],
    );
    c.stdin(Stdio::piped());
    let mut child = match c.spawn() {
        Ok(ch) => ch,
        Err(e) => {
            return die(
                1,
                &sc::cat(&[b"ERROR: kubectl: ", sc::strerror(&e).as_bytes()]),
            )
        }
    };
    {
        let mut sin = child.stdin.take().expect("piped stdin");
        if let Err(e) = sin.write_all(policy) {
            // kubectl may have exited before reading (bad context, no pod);
            // its own status and message say why, so report that first.
            drop(sin);
            if let Ok(st) = child.wait() {
                let code = sc::status_code(st);
                if code != 0 {
                    return Ok(code);
                }
            }
            return die(
                1,
                &sc::cat(&[
                    b"ERROR: writing the policy to kubectl: ",
                    sc::strerror(&e).as_bytes(),
                ]),
            );
        }
        // Dropping stdin closes it, so headscale sees EOF.
    }
    match child.wait() {
        Ok(st) => Ok(sc::status_code(st)),
        Err(e) => die(
            1,
            &sc::cat(&[b"ERROR: kubectl: ", sc::strerror(&e).as_bytes()]),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// Removes the test's scratch directory, pass or fail.
    struct RemoveDir(std::path::PathBuf);

    impl Drop for RemoveDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn subcmds_and_pause_manifest_cover_pause_and_resume() {
        assert!(SUBCMDS.split('|').any(|s| s == "policy-sync-pause"));
        assert!(SUBCMDS.split('|').any(|s| s == "policy-sync-resume"));
        let yaml = std::str::from_utf8(PAUSE_CONFIGMAP_YAML).unwrap();
        assert!(yaml.contains("kind: ConfigMap"));
        assert!(yaml.contains("name: headscale-policy-sync-pause"));
        assert!(yaml.contains("namespace: headscale"));
        assert!(yaml.contains("paused: \"true\""));
    }

    #[test]
    fn policy_sync_pause_and_resume_invoke_expected_kubectl_commands() {
        let dir =
            std::env::temp_dir().join(format!("gitops-headscale-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let bin_dir = dir.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();
        let log_file = dir.join("kubectl.log");
        let stdin_file = dir.join("kubectl.stdin");
        let fake_kubectl = bin_dir.join("kubectl");
        std::fs::write(
            &fake_kubectl,
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\ncat > '{}'\n",
                log_file.display(),
                stdin_file.display()
            ),
        )
        .unwrap();
        let mut perms = std::fs::metadata(&fake_kubectl).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&fake_kubectl, perms).unwrap();

        let _cleanup = RemoveDir(dir.clone());

        // The real kubectl command line, run by the stand-in instead of the
        // kubectl on PATH. PATH belongs to the whole test process, so it is
        // left alone.
        let fake = |k: &[u8], args: &[&[u8]]| {
            let real = kubectl(k, args);
            let mut c = std::process::Command::new(&fake_kubectl);
            c.args(real.get_args());
            c
        };
        const NO_ARGS: &[&[u8]] = &[];
        const EXTRA: &[&[u8]] = &[b"--unexpected"];
        let sync = |sub: &[u8], rest: &[&[u8]]| match policy_sync(sub, rest, b"test-ctx", &fake) {
            Some(Ok(c)) | Some(Err(c)) => Some(c),
            None => None,
        };

        assert_eq!(sync(b"policy-sync-pause", NO_ARGS), Some(0));
        assert_eq!(std::fs::read(&stdin_file).unwrap(), PAUSE_CONFIGMAP_YAML);

        assert_eq!(sync(b"policy-sync-resume", NO_ARGS), Some(0));

        let calls = std::fs::read_to_string(&log_file).unwrap();
        let lines: Vec<&str> = calls.lines().collect();
        assert_eq!(
            lines,
            vec![
                "--context test-ctx -n headscale apply -f -",
                "--context test-ctx -n headscale delete configmap headscale-policy-sync-pause --ignore-not-found",
            ]
        );

        assert_eq!(sync(b"policy-sync-pause", EXTRA), Some(2));
        assert_eq!(sync(b"policy-sync-resume", EXTRA), Some(2));
        // Every other subcommand is left to the rest of run_ops.
        assert_eq!(sync(b"user-list", NO_ARGS), None);
    }

    /// A stand-in environment holding exactly `pairs`.
    fn fake_env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<Vec<u8>> {
        let map: std::collections::HashMap<String, Vec<u8>> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.as_bytes().to_vec()))
            .collect();
        move |name| map.get(name).cloned()
    }

    /// A fresh scratch directory, removed when the returned guard drops.
    fn scratch(name: &str) -> (std::path::PathBuf, RemoveDir) {
        let dir =
            std::env::temp_dir().join(format!("gitops-headscale-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        (dir.clone(), RemoveDir(dir))
    }

    /// Writes a shell script to `path`, executable when `exec` is true.
    fn script(path: &std::path::Path, body: &str, exec: bool) {
        std::fs::write(path, format!("#!/bin/sh\n{body}")).unwrap();
        let mode = if exec { 0o755 } else { 0o644 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    /// Records what preflight exports as KUBECONFIG.
    fn recorder() -> (
        std::rc::Rc<std::cell::RefCell<Vec<Vec<u8>>>>,
        impl Fn(&[u8]),
    ) {
        let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = seen.clone();
        (seen, move |path: &[u8]| {
            sink.borrow_mut().push(path.to_vec())
        })
    }

    /// KUBECONFIG and KUBE_CONTEXT already set and kubectl on PATH: the
    /// context is KUBE_CONTEXT, nothing is exported, and kubectl is not asked.
    #[test]
    fn preflight_passes_with_kubeconfig_context_and_kubectl() {
        let (dir, _cleanup) = scratch("preflight-ok");
        script(&dir.join("bin/kubectl"), "exit 99\n", true);
        let bin = dir.join("bin").display().to_string();
        let env = fake_env(&[
            ("KUBECONFIG", "/somewhere/kube.yaml"),
            ("KUBE_CONTEXT", "test-ctx"),
            ("PATH", &bin),
        ]);
        let (exported, export) = recorder();
        let got = preflight(&env, &export, &|| panic!("kubectl should not be asked"));
        assert_eq!(got, Ok(b"test-ctx".to_vec()));
        assert!(exported.borrow().is_empty());
    }

    /// No KUBECONFIG: it defaults to ~/.kube/cluster.yaml, is exported, and
    /// with no KUBE_CONTEXT the context comes from that kubeconfig.
    #[test]
    fn preflight_defaults_kubeconfig_and_asks_kubectl_for_the_context() {
        let (dir, _cleanup) = scratch("preflight-default");
        let log = dir.join("kubectl.log");
        let fake = dir.join("bin/kubectl");
        script(
            &fake,
            &format!("printf '%s\\n' \"$*\" >> '{}'\necho lab\n", log.display()),
            true,
        );
        let bin = dir.join("bin").display().to_string();
        let env = fake_env(&[("HOME", "/home/test"), ("PATH", &bin)]);
        let (exported, export) = recorder();
        let got = preflight(&env, &export, &|| std::process::Command::new(&fake));
        assert_eq!(got, Ok(b"lab".to_vec()));
        assert_eq!(
            *exported.borrow(),
            [b"/home/test/.kube/cluster.yaml".to_vec()]
        );
        assert_eq!(
            std::fs::read_to_string(&log).unwrap(),
            "config get-contexts -o name --kubeconfig /home/test/.kube/cluster.yaml\n"
        );
    }

    /// The failures stop the run with status 1: no KUBECONFIG and no HOME,
    /// no kubectl on PATH, or a kubectl there that is not executable.
    #[test]
    fn preflight_fails_without_home_or_kubectl() {
        let (dir, _cleanup) = scratch("preflight-fail");
        let bin = dir.join("bin").display().to_string();
        let ignore_export = |_: &[u8]| {};
        let never = || -> std::process::Command { panic!("kubectl should not be asked") };

        script(&dir.join("bin/kubectl"), "exit 0\n", true);
        let (exported, export) = recorder();
        let env = fake_env(&[("PATH", &bin)]);
        assert_eq!(preflight(&env, &export, &never), Err(1));
        assert!(exported.borrow().is_empty());

        let empty = dir.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        let empty = empty.display().to_string();
        let env = fake_env(&[
            ("KUBECONFIG", "/somewhere/kube.yaml"),
            ("KUBE_CONTEXT", "test-ctx"),
            ("PATH", &empty),
        ]);
        assert_eq!(preflight(&env, &ignore_export, &never), Err(1));

        script(&dir.join("bin/kubectl"), "exit 0\n", false);
        let env = fake_env(&[
            ("KUBECONFIG", "/somewhere/kube.yaml"),
            ("KUBE_CONTEXT", "test-ctx"),
            ("PATH", &bin),
        ]);
        assert_eq!(preflight(&env, &ignore_export, &never), Err(1));
    }
}
