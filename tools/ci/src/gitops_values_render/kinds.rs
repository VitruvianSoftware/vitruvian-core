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

//! Whether an AppProject lets an Application create the kinds its chart
//! renders. One kind it doesn't allow fails the whole Argo CD sync, so
//! nothing in the Application deploys.
//!
//! The rules are Argo CD's (`AppProject.IsGroupKindPermitted`): a namespaced
//! kind is allowed when the project has no `namespaceResourceWhitelist` or is
//! on it, a cluster-scoped one only when it is on `clusterResourceWhitelist`,
//! and either blacklist wins. Group and kind may be glob patterns.

use std::collections::{BTreeMap, BTreeSet};

/// Cluster-scoped kinds. Argo CD asks the cluster which those are; nothing here
/// can, so every kind a chart renders has to be on this list or on
/// [`NAMESPACED`]. One on neither fails until it is put on the right one
/// (`kubectl api-resources` says which).
const CLUSTER_SCOPED: &[(&str, &str)] = &[
    ("", "Namespace"),
    ("", "Node"),
    ("", "PersistentVolume"),
    ("admissionregistration.k8s.io", "MutatingAdmissionPolicy"),
    (
        "admissionregistration.k8s.io",
        "MutatingAdmissionPolicyBinding",
    ),
    (
        "admissionregistration.k8s.io",
        "MutatingWebhookConfiguration",
    ),
    ("admissionregistration.k8s.io", "ValidatingAdmissionPolicy"),
    (
        "admissionregistration.k8s.io",
        "ValidatingAdmissionPolicyBinding",
    ),
    (
        "admissionregistration.k8s.io",
        "ValidatingWebhookConfiguration",
    ),
    ("apiextensions.k8s.io", "CustomResourceDefinition"),
    ("apiregistration.k8s.io", "APIService"),
    ("argoproj.io", "ClusterAnalysisTemplate"),
    ("cert-manager.io", "ClusterIssuer"),
    ("certificates.k8s.io", "CertificateSigningRequest"),
    ("cilium.io", "CiliumCIDRGroup"),
    ("cilium.io", "CiliumClusterwideNetworkPolicy"),
    ("cilium.io", "CiliumL2AnnouncementPolicy"),
    ("cilium.io", "CiliumLoadBalancerIPPool"),
    ("external-secrets.io", "ClusterExternalSecret"),
    ("external-secrets.io", "ClusterPushSecret"),
    ("external-secrets.io", "ClusterSecretStore"),
    ("flowcontrol.apiserver.k8s.io", "FlowSchema"),
    ("flowcontrol.apiserver.k8s.io", "PriorityLevelConfiguration"),
    ("gateway.networking.k8s.io", "GatewayClass"),
    ("generators.external-secrets.io", "ClusterGenerator"),
    ("networking.k8s.io", "IngressClass"),
    ("node.k8s.io", "RuntimeClass"),
    ("postgresql.cnpg.io", "ClusterImageCatalog"),
    ("rbac.authorization.k8s.io", "ClusterRole"),
    ("rbac.authorization.k8s.io", "ClusterRoleBinding"),
    ("scheduling.k8s.io", "PriorityClass"),
    ("storage.k8s.io", "CSIDriver"),
    ("storage.k8s.io", "CSINode"),
    ("storage.k8s.io", "StorageClass"),
    ("storage.k8s.io", "VolumeAttachment"),
];

/// Namespaced kinds: see [`CLUSTER_SCOPED`].
const NAMESPACED: &[(&str, &str)] = &[
    ("", "ConfigMap"),
    ("", "Endpoints"),
    ("", "LimitRange"),
    ("", "PersistentVolumeClaim"),
    ("", "Pod"),
    ("", "ResourceQuota"),
    ("", "Secret"),
    ("", "Service"),
    ("", "ServiceAccount"),
    ("actions.github.com", "AutoscalingRunnerSet"),
    ("apps", "DaemonSet"),
    ("apps", "Deployment"),
    ("apps", "ReplicaSet"),
    ("apps", "StatefulSet"),
    ("autoscaling", "HorizontalPodAutoscaler"),
    ("barmancloud.cnpg.io", "ObjectStore"),
    ("batch", "CronJob"),
    ("batch", "Job"),
    ("bitnami.com", "SealedSecret"),
    ("cert-manager.io", "Certificate"),
    ("cert-manager.io", "Issuer"),
    ("cilium.io", "CiliumNetworkPolicy"),
    ("external-secrets.io", "ExternalSecret"),
    ("external-secrets.io", "SecretStore"),
    ("externaldns.k8s.io", "DNSEndpoint"),
    ("gateway.envoyproxy.io", "BackendTrafficPolicy"),
    ("gateway.networking.k8s.io", "Gateway"),
    ("gateway.networking.k8s.io", "HTTPRoute"),
    ("monitoring.coreos.com", "PodMonitor"),
    ("monitoring.coreos.com", "PrometheusRule"),
    ("monitoring.coreos.com", "ServiceMonitor"),
    ("networking.k8s.io", "Ingress"),
    ("networking.k8s.io", "NetworkPolicy"),
    ("policy", "PodDisruptionBudget"),
    ("postgresql.cnpg.io", "Cluster"),
    ("postgresql.cnpg.io", "Pooler"),
    ("postgresql.cnpg.io", "ScheduledBackup"),
    ("rbac.authorization.k8s.io", "Role"),
    ("rbac.authorization.k8s.io", "RoleBinding"),
];

/// A `(group, kind)` pair; the core group is empty.
type GroupKind = (String, String);

/// What one AppProject allows.
#[derive(Debug, Default, PartialEq)]
pub struct Project {
    /// The file it is in, for the message.
    pub file: String,
    /// `None`: the project has no such list, so every namespaced kind is allowed.
    namespaced: Option<Vec<GroupKind>>,
    namespaced_denied: Vec<GroupKind>,
    cluster: Vec<GroupKind>,
    cluster_denied: Vec<GroupKind>,
}

impl Project {
    /// None if the project allows it, else the list it has to go on (or come
    /// off).
    fn refusal(&self, group: &str, kind: &str) -> Option<&'static str> {
        let on = |list: &[GroupKind]| {
            list.iter().any(|(g, k)| {
                glob(g.as_bytes(), group.as_bytes()) && glob(k.as_bytes(), kind.as_bytes())
            })
        };
        if CLUSTER_SCOPED.contains(&(group, kind)) {
            if on(&self.cluster_denied) {
                return Some("remove it from clusterResourceBlacklist");
            }
            return (!on(&self.cluster)).then_some("add it to clusterResourceWhitelist");
        }
        if on(&self.namespaced_denied) {
            return Some("remove it from namespaceResourceBlacklist");
        }
        match &self.namespaced {
            Some(list) if !on(list) => Some("add it to namespaceResourceWhitelist"),
            _ => None,
        }
    }
}

/// `*` (any run) and `?` (any one), the patterns AppProjects use.
fn glob(pattern: &[u8], text: &[u8]) -> bool {
    match (pattern.first(), text.first()) {
        (None, None) => true,
        (Some(b'*'), _) => {
            glob(&pattern[1..], text) || (!text.is_empty() && glob(pattern, &text[1..]))
        }
        (Some(b'?'), Some(_)) => glob(&pattern[1..], &text[1..]),
        (Some(p), Some(t)) if p == t => glob(&pattern[1..], &text[1..]),
        _ => false,
    }
}

/// Reads what the discovery step wrote: one line a project
/// (`name<TAB>file`), then one a list it has (`name<TAB>list`) and one an
/// entry (`name<TAB>list<TAB>group<TAB>kind`).
pub fn read_projects(tsv: &str) -> Result<BTreeMap<String, Project>, String> {
    let mut projects: BTreeMap<String, Project> = BTreeMap::new();
    for line in tsv.lines().filter(|l| !l.is_empty()) {
        let bad = || format!("unreadable project line: {line:?}");
        let fields: Vec<&str> = line.split('\t').collect();
        if let ["project", name, file] = fields[..] {
            projects.entry(name.to_string()).or_default().file = file.to_string();
            continue;
        }
        let (name, list, entry) = match fields[..] {
            ["list", name, list] => (name, list, None),
            ["entry", name, list, group, kind] => {
                (name, list, Some((group.to_string(), kind.to_string())))
            }
            _ => return Err(bad()),
        };
        let p = projects.get_mut(name).ok_or_else(bad)?;
        let into = match list {
            "namespaceResourceWhitelist" => p.namespaced.get_or_insert_with(Vec::new),
            "namespaceResourceBlacklist" => &mut p.namespaced_denied,
            "clusterResourceWhitelist" => &mut p.cluster,
            "clusterResourceBlacklist" => &mut p.cluster_denied,
            _ => return Err(bad()),
        };
        into.extend(entry);
    }
    Ok(projects)
}

/// A kind a chart renders, and the first template that does.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rendered {
    pub group: String,
    pub kind: String,
    pub template: String,
}

/// The value of a top-level `key:` line, without its quotes or comment.
fn top_level<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let v = line.strip_prefix(key)?.strip_prefix(':')?.trim_start();
    match v.chars().next() {
        Some(quote @ ('"' | '\'')) => v[1..].split(quote).next(),
        _ => v.split(char::is_whitespace).next(),
    }
}

/// What follows the marker on a line that ends a document (`---`, `...`), with
/// no comment.
fn document_end(line: &str) -> Option<&str> {
    let rest = line
        .strip_prefix("---")
        .or_else(|| line.strip_prefix("..."))?;
    if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim();
    Some(if rest.starts_with('#') { "" } else { rest })
}

/// Every kind in `helm template`'s output, each once. Anything this can't
/// place is an error, not a pass: an object with no kind or apiVersion of its
/// own at the start of a line, or a list (Argo CD takes anything with `items`
/// apart), whose items it would miss.
pub fn rendered_kinds(manifests: &str) -> Result<Vec<Rendered>, String> {
    let mut found: BTreeMap<GroupKind, String> = BTreeMap::new();
    let mut template = String::new();
    let (mut api, mut kind, mut content) = (None, None, false);
    for line in manifests.lines().chain(["---"]) {
        let Some(rest) = document_end(line) else {
            if let Some(source) = line.strip_prefix("# Source: ") {
                template = source.trim().to_string();
            }
            if top_level(line, "items").is_some() {
                return Err(format!(
                    "{template} renders a list; render its items as separate objects"
                ));
            }
            content |= !line.trim().is_empty() && !line.trim_start().starts_with('#');
            for (value, key) in [(&mut api, "apiVersion"), (&mut kind, "kind")] {
                let Some(v) = top_level(line, key) else {
                    continue;
                };
                if value.replace(v).is_some() {
                    return Err(format!(
                        "{template} renders two objects with no --- between them"
                    ));
                }
            }
            continue;
        };
        match (api.take(), kind.take()) {
            (Some(a), Some(k)) if !a.is_empty() && !k.is_empty() => {
                let group = a.split_once('/').map_or("", |(g, _)| g);
                found
                    .entry((group.to_string(), k.to_string()))
                    .or_insert_with(|| template.clone());
            }
            _ if content => {
                return Err(format!(
                    "{template} renders an object without a top-level apiVersion and kind"
                ));
            }
            _ => {}
        }
        // An object on the marker's own line (`--- {kind: ...}`).
        content = !rest.is_empty();
    }
    Ok(found
        .into_iter()
        .map(|((group, kind), template)| Rendered {
            group,
            kind,
            template,
        })
        .collect())
}

/// One line for each rendered kind `project` refuses.
pub fn refused(name: &str, project: &Project, rendered: &[Rendered]) -> BTreeSet<String> {
    rendered
        .iter()
        .filter_map(|r| {
            let group = if r.group.is_empty() { "core" } else { &r.group };
            let gk = (r.group.as_str(), r.kind.as_str());
            if !CLUSTER_SCOPED.contains(&gk) && !NAMESPACED.contains(&gk) {
                return Some(format!(
                    "{group}/{} ({}) may be cluster-scoped or namespaced: add it to the right \
list in tools/ci/src/gitops_values_render/kinds.rs",
                    r.kind, r.template
                ));
            }
            let fix = project.refusal(&r.group, &r.kind)?;
            Some(format!(
                "{group}/{} ({}) is not allowed by {name}: {fix} in {}",
                r.kind, r.template, project.file
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECTS: &str = "\
project\trelay-project\tgitops/argocd/projects/relay-project.yaml
list\trelay-project\tclusterResourceWhitelist
entry\trelay-project\tclusterResourceWhitelist\t\tNamespace
list\trelay-project\tnamespaceResourceWhitelist
entry\trelay-project\tnamespaceResourceWhitelist\tapps\tDeployment
entry\trelay-project\tnamespaceResourceWhitelist\t\tService
project\topen\topen.yaml
list\topen\tnamespaceResourceBlacklist
entry\topen\tnamespaceResourceBlacklist\t\tSecret
project\tshut\tshut.yaml
list\tshut\tnamespaceResourceWhitelist
project\tglobs\tglobs.yaml
list\tglobs\tnamespaceResourceWhitelist
entry\tglobs\tnamespaceResourceWhitelist\t*.cnpg.io\t*
entry\tglobs\tclusterResourceWhitelist\t*\t*
entry\tglobs\tclusterResourceBlacklist\trbac.authorization.k8s.io\tClusterRole*
";

    fn allows(project: &str, group: &str, kind: &str) -> bool {
        read_projects(PROJECTS).unwrap()[project]
            .refusal(group, kind)
            .is_none()
    }

    #[test]
    fn a_kind_must_be_on_the_list_for_its_scope() {
        assert!(allows("relay-project", "apps", "Deployment"));
        assert!(allows("relay-project", "", "Service"));
        assert!(allows("relay-project", "", "Namespace"));
        // Not listed, listed under another group, and cluster-scoped.
        assert!(!allows("relay-project", "", "Secret"));
        assert!(!allows("relay-project", "extensions", "Deployment"));
        assert!(!allows(
            "relay-project",
            "rbac.authorization.k8s.io",
            "ClusterRole"
        ));
    }

    #[test]
    fn no_namespaced_list_allows_all_but_an_empty_one_allows_none() {
        assert!(allows("open", "apps", "Deployment"));
        assert!(!allows("open", "", "Secret"), "blacklisted");
        assert!(
            !allows("open", "", "Namespace"),
            "no cluster list allows none"
        );
        assert!(!allows("shut", "apps", "Deployment"));
    }

    #[test]
    fn groups_and_kinds_may_be_patterns() {
        assert!(allows("globs", "postgresql.cnpg.io", "Cluster"));
        assert!(!allows("globs", "apps", "Deployment"));
        assert!(allows("globs", "storage.k8s.io", "StorageClass"));
        assert!(!allows(
            "globs",
            "rbac.authorization.k8s.io",
            "ClusterRoleBinding"
        ));
        for (p, t, want) in [
            ("*", "", true),
            ("Cluster*", "Cluster", true),
            ("?ob", "Job", true),
            ("?ob", "CronJob", false),
            ("Job", "Jobs", false),
            ("", "apps", false),
        ] {
            assert_eq!(glob(p.as_bytes(), t.as_bytes()), want, "{p} {t}");
        }
    }

    #[test]
    fn an_unreadable_project_line_is_an_error() {
        for bad in [
            "nonsense",
            "entry\tnobody\tnamespaceResourceWhitelist\t\tPod",
            "project\ta\ta.yaml\nlist\ta\tsomeOtherList",
        ] {
            assert!(read_projects(bad).is_err(), "{bad:?}");
        }
    }

    const MANIFESTS: &str = "\
---
# Source: relay/templates/service.yaml
apiVersion: v1
kind: Service
metadata:
  name: relay
---
# Source: relay/templates/empty.yaml
# nothing enabled
---
# Source: relay/templates/deployment.yaml
kind: \"Deployment\"
apiVersion: 'apps/v1' # quoted, and kind first
spec:
  template:
    kind: NotTheKind
---
# Source: relay/templates/second-service.yaml
apiVersion: v1
kind: Service
data:
  script: |
    ---
    kind: AlsoNotAKind
";

    #[test]
    fn rendered_kinds_are_the_top_level_ones_each_once() {
        let of = |group: &str, kind: &str, template: &str| Rendered {
            group: group.into(),
            kind: kind.into(),
            template: template.into(),
        };
        assert_eq!(
            rendered_kinds(MANIFESTS).unwrap(),
            vec![
                of("", "Service", "relay/templates/service.yaml"),
                of("apps", "Deployment", "relay/templates/deployment.yaml"),
            ]
        );
        assert_eq!(rendered_kinds("").unwrap(), vec![]);
        // Line endings, comments after a tab, and both ways to end a document.
        let kinds: Vec<_> = rendered_kinds(
            "apiVersion: v1\r\nkind: Secret\r\n--- # next\r\napiVersion: v1\nkind: Pod\t# c\n\
             ...\napiVersion: v1\nkind: Service\n---\t\nkind: 'Node' # c\napiVersion: \"v1\"\n",
        )
        .unwrap()
        .into_iter()
        .map(|r| r.kind)
        .collect();
        assert_eq!(kinds, ["Node", "Pod", "Secret", "Service"]);
    }

    #[test]
    fn an_object_it_cannot_place_is_an_error() {
        let list = "# Source: c/templates/l.yaml\napiVersion: v1\nkind: List\nitems: []\n";
        assert!(rendered_kinds(list)
            .unwrap_err()
            .contains("c/templates/l.yaml"));
        for bad in [
            "kind: Service\n",
            "apiVersion: v1\n",
            "foo: bar\n",
            "\"apiVersion\": v1\n\"kind\": Pod\n",
            "{apiVersion: v1, kind: Pod}\n",
            "--- {apiVersion: v1, kind: Pod}\n",
            "apiVersion: v1\nkind: Service\napiVersion: v1\nkind: Node\n",
            "apiVersion: scheduling.k8s.io/v1\nkind: PriorityClassList\nitems:\n- kind: PriorityClass\n",
        ] {
            let after_a_good_one = format!("apiVersion: v1\nkind: Pod\n---\n{bad}");
            assert!(rendered_kinds(&after_a_good_one).is_err(), "{bad:?}");
        }
    }

    /// A project with no namespaced list allows every namespaced kind, so a
    /// cluster-scoped one taken for namespaced would pass there.
    #[test]
    fn a_kind_of_unknown_scope_is_refused_even_where_all_are_allowed() {
        let projects = read_projects(PROJECTS).unwrap();
        for name in ["open", "globs"] {
            let r = rendered_kinds("apiVersion: example.com/v1\nkind: ClusterThing\n").unwrap();
            let got = refused(name, &projects[name], &r);
            assert!(
                got.iter()
                    .next()
                    .unwrap()
                    .contains("may be cluster-scoped or namespaced"),
                "{got:?}"
            );
        }
    }

    #[test]
    fn the_two_lists_of_kinds_are_sorted_and_apart() {
        for list in [CLUSTER_SCOPED, NAMESPACED] {
            assert!(list.windows(2).all(|w| w[0] < w[1]), "{list:?}");
        }
        assert!(!CLUSTER_SCOPED.iter().any(|k| NAMESPACED.contains(k)));
    }

    #[test]
    fn a_refusal_names_the_kind_the_template_and_the_fix() {
        let projects = read_projects(PROJECTS).unwrap();
        let rendered = rendered_kinds(MANIFESTS).unwrap();
        let relay = &projects["relay-project"];
        assert!(refused("relay-project", relay, &rendered).is_empty());
        let shut = refused("shut", &projects["shut"], &rendered);
        assert_eq!(shut.len(), 2);
        let first = shut.iter().next().unwrap();
        assert!(
            first.starts_with(
                "apps/Deployment (relay/templates/deployment.yaml) is not allowed by shut: \
                 add it to namespaceResourceWhitelist"
            ) && first.ends_with("in shut.yaml"),
            "{first}"
        );
    }
}
