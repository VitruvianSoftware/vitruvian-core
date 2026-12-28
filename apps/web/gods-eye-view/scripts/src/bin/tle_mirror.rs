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

//! `bazel run //apps/web/gods-eye-view:tle_mirror -- <dir>`; see
//! scripts/src/tle_mirror.rs. Its tests are `:tle_mirror_test`.
//!
//! The module is included by path rather than through gev_scripts_lib so this
//! file builds alone, standard library only, with `rustc bin/tle_mirror.rs`:
//! that is how .github/workflows/gods-eye-view-tle-mirror.yaml builds it.

// The group-parity and URL checks are called only by the tests below.
#[cfg_attr(not(test), allow(dead_code))]
#[path = "../tle_mirror.rs"]
mod tle_mirror;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(code) = tle_mirror::run(&args) {
        std::process::exit(code);
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Duration;
    use crate::tle_mirror::{
        celestrak_group_url, curl_args, has_omm, mirror_with_fetcher, server_group_url, server_omm_url,
        verify_client_groups_mirrored, HttpResponse, CURL_ARGS, FETCH_BUDGET, MIRRORED_GROUPS,
        RETRY_DELAY,
    };

    /// The app's files: the test's runfiles under `bazel test` (`data` in
    /// BUILD.bazel), else the source tree under `cargo test`.
    fn app_root() -> PathBuf {
        let root = match std::env::var("TEST_SRCDIR") {
            Ok(srcdir) => PathBuf::from(srcdir).join("_main/apps/web/gods-eye-view"),
            Err(_) => PathBuf::from(option_env!("CARGO_MANIFEST_DIR").expect("bazel or cargo"))
                .join(".."),
        };
        assert!(root.join("package.json").is_file(), "no package.json in {}", root.display());
        root
    }

    /// mirror.test.mjs: "the mirror carries every group the client requests".
    #[test]
    fn verify_tle_mirror_client_groups() {
        let groups = verify_client_groups_mirrored(&app_root())
            .expect("TLE mirror client group parity check failed");
        assert!(groups.contains(&"active".to_string()));
        assert!(groups.contains(&"stations".to_string()));
    }

    /// The scan fails when the client asks for a group the mirror lacks.
    #[test]
    fn verify_client_groups_reports_an_unmirrored_group() {
        let tmp = std::env::temp_dir().join(format!("gev_tle_scan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("src/layers/satellites")).unwrap();
        std::fs::create_dir_all(tmp.join("src/tools/queries")).unwrap();
        std::fs::create_dir_all(tmp.join("src/layers/launches")).unwrap();
        std::fs::write(
            tmp.join("src/layers/satellites/policy.js"),
            "const CATALOG_GROUPS = [\n  { id: 'iss', path: 'stations' },\n];\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("src/tools/queries/space.js"),
            "const GROUPS = ['visual', 'molniya'];\n",
        )
        .unwrap();
        std::fs::write(
            tmp.join("src/layers/launches/feed.js"),
            "fetch('/api/celestrak/active'); fetch(\"/api/celestrak/cubesat\");\n",
        )
        .unwrap();
        // A test file's literal is not a client request.
        std::fs::write(
            tmp.join("src/layers/launches/feed.test.mjs"),
            "fetch('/api/celestrak/amateur');\n",
        )
        .unwrap();
        let err = verify_client_groups_mirrored(&tmp).unwrap_err();
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(err, "requested by the client but not mirrored: cubesat, molniya");
    }

    /// A group with a route of its own needs no mirror, but only while the
    /// client reads it from that route.
    #[test]
    fn verify_client_groups_skips_own_route_groups_only_while_routed() {
        let tmp = std::env::temp_dir().join(format!("gev_tle_own_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("src/layers/satellites")).unwrap();
        std::fs::create_dir_all(tmp.join("src/tools/queries")).unwrap();
        std::fs::write(
            tmp.join("src/layers/satellites/policy.js"),
            "const CATALOG_GROUPS = [\n  { id: 'iss', path: 'stations' },\n  { tag: 'classified', path: 'classified' },\n];\n",
        )
        .unwrap();
        std::fs::write(tmp.join("src/tools/queries/space.js"), "const GROUPS = ['active'];\n").unwrap();
        let routed = "return group === 'classified' ? '/api/satellites/classified' : `/api/celestrak/${group}`;\n";
        std::fs::write(tmp.join("src/layers/satellites/source.js"), routed).unwrap();
        let ok = verify_client_groups_mirrored(&tmp);
        std::fs::write(tmp.join("src/layers/satellites/source.js"), "return `/api/celestrak/${group}`;\n").unwrap();
        let err = verify_client_groups_mirrored(&tmp).unwrap_err();
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(ok.unwrap(), vec!["active".to_string(), "stations".to_string()]);
        assert!(err.contains("no longer reads classified"), "{}", err);
    }

    /// mirror.test.mjs: "the mirror fetches the URL the server would".
    #[test]
    fn fetches_the_url_the_server_would() {
        let source =
            std::fs::read_to_string(app_root().join("src/data/spaceProviderRequests.js"))
                .expect("read src/data/spaceProviderRequests.js");
        for group in MIRRORED_GROUPS {
            assert_eq!(
                celestrak_group_url(group),
                server_omm_url(&source, group).unwrap(),
                "{group}"
            );
        }
        // The whole URL, path and every parameter, as the server builds it.
        assert_eq!(
            server_group_url(&source, "gps-ops").unwrap(),
            "https://celestrak.org/NORAD/elements/gp.php?GROUP=gps-ops&FORMAT=tle"
        );
        assert_eq!(
            server_omm_url(&source, "gps-ops").unwrap(),
            "https://celestrak.org/NORAD/elements/gp.php?GROUP=gps-ops&FORMAT=json"
        );
        assert_eq!(
            celestrak_group_url("gps-ops"),
            "https://celestrak.org/NORAD/elements/gp.php?GROUP=gps-ops&FORMAT=json"
        );
    }

    /// celestrakOmmUrl's reader, like celestrakTleUrl's, errs on what it does
    /// not understand.
    #[test]
    fn server_omm_url_reader_rejects_what_it_does_not_understand() {
        let tle = "export function celestrakTleUrl(group) {\n  const url = new URL('https://celestrak.org/NORAD/elements/gp.php');\n  url.searchParams.set('GROUP', group);\n  url.searchParams.set('FORMAT', 'tle');\n  return url;\n}\n";
        let omm = "export function celestrakOmmUrl(group) {\n  const url = celestrakTleUrl(group);\n  url.searchParams.set('FORMAT', 'json');\n  return url;\n}\n";
        let good = format!("{tle}{omm}");
        assert_eq!(
            server_omm_url(&good, "stations").unwrap(),
            "https://celestrak.org/NORAD/elements/gp.php?GROUP=stations&FORMAT=json"
        );
        for (from, to) in [
            ("  return url;\n}\n", "  url.hash = 'x';\n  return url;\n}\n"),
            ("celestrakTleUrl(group);", "celestrakTleUrl('active');"),
            ("'json');", "format);"),
            ("  return url;\n}\n", "  return new URL(url);\n}\n"),
        ] {
            let mutant = format!("{tle}{}", omm.replacen(from, to, 1));
            assert_ne!(mutant, good, "{from}");
            assert!(server_omm_url(&mutant, "stations").is_err(), "accepted:\n{mutant}");
        }
        assert!(server_omm_url(tle, "stations").is_err());
    }

    /// Any change to celestrakTleUrl the reader does not understand is an
    /// error, never a silent pass.
    #[test]
    fn server_url_reader_rejects_what_it_does_not_understand() {
        let good = "export function celestrakTleUrl(group) {\n  const url = new URL('https://celestrak.org/NORAD/elements/gp.php');\n  url.searchParams.set('GROUP', group);\n  url.searchParams.set('FORMAT', 'tle');\n  return url;\n}\n";
        assert_eq!(
            server_group_url(good, "stations").unwrap(),
            "https://celestrak.org/NORAD/elements/gp.php?GROUP=stations&FORMAT=tle"
        );
        let with = |from: &str, to: &str| {
            assert!(good.contains(from), "{from}");
            good.replacen(from, to, 1)
        };
        let ret = "  return url;";
        let mutants = [
            with(ret, "  url.searchParams.append('SPECIAL', 'x');\n  return url;"),
            with(ret, "  url.pathname = '/NORAD/elements/other.php';\n  return url;"),
            with(ret, "  url.hash = 'x';\n  return url;"),
            with(ret, "  url.searchParams.delete('FORMAT');\n  return url;"),
            with(ret, "  url.searchParams.set('GROUP', 'active');\n  return url;"),
            with(ret, "  return url;\n  url.searchParams.set('X', 'y');"),
            with(ret, "  return new URL(url);"),
            with("url.searchParams.set('FORMAT', 'tle');", "url.searchParams.set('FORMAT', 'tle'); url.search = '';"),
            with("url.searchParams.set('FORMAT', 'tle');", "url.searchParams.set('FORMAT', format);"),
            with("gp.php');", "gp.php?X=1');"),
            with("new URL('https://", "new URL(`https://"),
        ];
        for m in &mutants {
            assert!(server_group_url(m, "stations").is_err(), "accepted:\n{m}");
        }
        // Comments and blank lines are not statements.
        let commented = with(ret, "\n  // Stable for every caller.\n  return url;");
        assert!(server_group_url(&commented, "stations").is_ok());
    }

    /// mirror.test.mjs: "a failed group keeps the file it had; good groups are
    /// refreshed; one retry".
    #[test]
    fn failed_group_keeps_its_file_good_groups_refresh_one_retry() {
        let tmp = std::env::temp_dir().join(format!("gev_tle_mirror_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("visual.json"), "previous visual\n").unwrap();

        let tle = r#"[{"OBJECT_NAME":"ISS (ZARYA)","NORAD_CAT_ID":25544,"EPOCH":"2026-10-07T12:00:00.000000"}]"#;
        let mut calls: Vec<String> = Vec::new();
        let ok = |body: &str| {
            Ok(HttpResponse {
                status: 200,
                body: body.to_string(),
            })
        };

        let failed = mirror_with_fetcher(
            &tmp,
            &["stations", "visual", "geo", "galileo"],
            Duration::ZERO,
            || false,
            |url| {
                let group = url
                    .split("GROUP=")
                    .nth(1)
                    .and_then(|s| s.split('&').next())
                    .unwrap_or("")
                    .to_string();
                calls.push(group.clone());
                match group.as_str() {
                    "stations" => ok(tle),
                    "visual" => ok("<html>error</html>"),
                    "geo" => Ok(HttpResponse {
                        status: 403,
                        body: "nope".to_string(),
                    }),
                    // Fails once, then answers: the retry recovers it.
                    "galileo" if calls.iter().filter(|g| *g == "galileo").count() == 1 => {
                        Err("fetch failed".to_string())
                    }
                    "galileo" => ok(tle),
                    _ => Err("unknown".to_string()),
                }
            },
        )
        .unwrap();

        let read = |name: &str| std::fs::read_to_string(tmp.join(name)).unwrap();
        assert_eq!(
            failed,
            vec!["visual: no OMM records in the response", "geo: HTTP 403"]
        );
        assert_eq!(read("stations.json"), tle);
        assert_eq!(read("galileo.json"), tle);
        assert_eq!(
            calls,
            vec!["stations", "visual", "visual", "geo", "geo", "galileo", "galileo"]
        );
        assert_eq!(read("visual.json"), "previous visual\n");
        assert!(!tmp.join("geo.json").exists());
        assert!(has_omm(tle) && !has_omm("<html>error</html>") && !has_omm("[]"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// When time runs out, the groups already fetched are kept, the rest are
    /// reported without a fetch, and their old files stay.
    #[test]
    fn out_of_time_keeps_what_was_fetched_and_skips_the_rest() {
        let tmp = std::env::temp_dir().join(format!("gev_tle_budget_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("visual.json"), "previous visual\n").unwrap();

        let tle = r#"[{"NORAD_CAT_ID":25544}]"#;
        let fetched = std::cell::Cell::new(0);
        let failed = mirror_with_fetcher(
            &tmp,
            &["stations", "visual", "geo"],
            Duration::ZERO,
            || fetched.get() >= 1,
            |_| {
                fetched.set(fetched.get() + 1);
                Ok(HttpResponse { status: 200, body: tle.to_string() })
            },
        )
        .unwrap();

        let stations = std::fs::read_to_string(tmp.join("stations.json")).unwrap();
        let visual = std::fs::read_to_string(tmp.join("visual.json")).unwrap();
        let geo_exists = tmp.join("geo.json").exists();
        let _ = std::fs::remove_dir_all(&tmp);
        assert_eq!(fetched.get(), 1);
        assert_eq!(
            failed,
            vec![
                "visual: not fetched, the run is out of time",
                "geo: not fetched, the run is out of time"
            ]
        );
        assert_eq!(stations, tle);
        assert_eq!(visual, "previous visual\n");
        assert!(!geo_exists);
    }

    /// The budget plus one last group that times out twice has to end inside
    /// the workflow's `timeout-minutes: 15`, with two minutes left for checkout,
    /// the build and the publish.
    #[test]
    fn the_slowest_run_ends_before_the_job_limit() {
        let max_time = CURL_ARGS.windows(2).find(|w| w[0] == "--max-time").unwrap()[1];
        let per_try = Duration::from_secs(max_time.parse().unwrap());
        let slowest = FETCH_BUDGET + per_try * 2 + RETRY_DELAY;
        assert!(slowest <= Duration::from_secs(13 * 60), "{slowest:?}");
    }

    /// curl never reads ~/.curlrc (`-q` first), stays on HTTPS with TLS 1.2+
    /// for every request and redirect, follows at most 5 redirects, and takes
    /// the URL after `--`, so it can never be read as an option.
    #[test]
    fn curl_is_hardened() {
        assert_eq!(CURL_ARGS[0], "-q");
        let pair = |flag: &str, value: &str| {
            CURL_ARGS.windows(2).any(|w| w[0] == flag && w[1] == value)
        };
        assert!(pair("--proto", "=https"), "{CURL_ARGS:?}");
        assert!(pair("--proto-redir", "=https"), "{CURL_ARGS:?}");
        assert!(pair("--max-redirs", "5"), "{CURL_ARGS:?}");
        assert!(CURL_ARGS.contains(&"--tlsv1.2"), "{CURL_ARGS:?}");
        assert!(!CURL_ARGS.contains(&"--"), "{CURL_ARGS:?}");

        let url = celestrak_group_url("stations");
        let args = curl_args(&url);
        assert_eq!(args[..CURL_ARGS.len()], CURL_ARGS[..]);
        assert_eq!(args[args.len() - 2..], ["--".to_string(), url]);
        // An option-shaped "URL" stays a positional argument.
        assert_eq!(curl_args("-K/etc/passwd").last().unwrap(), "-K/etc/passwd");
    }

    #[test]
    fn run_without_a_directory_is_a_usage_error() {
        assert_eq!(crate::tle_mirror::run(&[]), Err(2));
        assert_eq!(crate::tle_mirror::run(&[String::new()]), Err(2));
    }
}
