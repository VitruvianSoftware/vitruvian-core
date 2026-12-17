// Copyright (c) 2026 VitruvianSoftware
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in all
// copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
// SOFTWARE.

//! `relay_help`: the guide the relay hands an AI app about itself. Answered by
//! the relay, never by a computer, so it works while every computer is
//! offline. Plain words, kept short; the sections are what the optional
//! `topic` argument picks from.

/// The relay's own tool: a short guide, or one section of it.
pub const RELAY_HELP: &str = "relay_help";

struct Section {
    /// What `topic` can say (lower case); the first is the heading's name.
    names: &'static [&'static str],
    heading: &'static str,
    body: &'static str,
}

const SECTIONS: &[Section] = &[
    Section {
        names: &["overview", "about", "relay"],
        heading: "What this is",
        body: "Vitruvian Desktop Relay lets you run tools on the person's own \
computers. You talk to the relay; the relay passes each call to a small agent \
(vrelay) on the chosen computer, which checks the person's rules and, for \
anything that is not a read, asks them to Allow or Deny on that computer. The \
relay keeps no call content: only tool names, sizes and outcomes.",
    },
    Section {
        names: &["tools", "groups"],
        heading: "Tool groups",
        body: "The tools a computer offers come from that computer, so call \
tools/list for the exact list. They fall in groups:\n\
- Files and search: read, write, list, move and find files and text.\n\
- Terminal: run a command and read its output. One call lasts at most 90 \
seconds.\n\
- Background jobs (job_*): start a long command with job_start and read it \
later with job_output; job_list lists them and job_cancel stops one. Use \
these for anything that may run past 90 seconds.\n\
- Courier (courier_*): search and read the person's chats in Vitruvian \
Courier, when it is installed. Read only.\n\
- Diagnostics (vrelay_*): check on vrelay itself (vrelay_status, \
vrelay_version, vrelay_log_tail). They only read.\n\
- The relay's own tools, answered by the relay and never sent to a computer: \
list_devices, relay_help, who_am_i, get_tool_result, list_remote_tool_calls, \
check_request, the help tools (search_remote_support, \
read_remote_support_article, report_remote_support_outcome) and, when the \
person has set up GitHub pushes, wait_for_status and recent_status (CI runs \
and releases).",
    },
    Section {
        names: &["devices", "computers", "device"],
        heading: "Several computers",
        body: "A person can have up to 5 computers. This connection starts on \
one of them, and a tool runs there unless you say otherwise.\n\
- Call list_devices to see all of the person's computers: id, name, whether \
each is online now, when it was last seen, and which one this connection is \
for.\n\
- Add the optional `device` argument to any computer tool to run it on \
another computer: its id, or its exact name (any capitals). The relay removes \
the argument before the call is passed on. A computer that is not the \
person's, or that does not exist, gets the same plain \"no match\" answer; an \
empty `device` is an error, not \"this computer\". If two of the person's \
computers share a name, use the id.\n\
- `device` applies only to the computer's own tools. The relay's own tools \
(list_devices, relay_help, who_am_i, get_tool_result, check_request, \
wait_for_status, recent_status) ignore it; get_tool_result finds a call on any \
of the person's computers by itself.\n\
- An offline computer answers \"offline\" with when it was last seen; wait or \
choose another.",
    },
    Section {
        names: &[
            "approvals",
            "approval",
            "check_request",
            "get_tool_result",
            "permissions",
        ],
        heading: "Approvals and long calls",
        body: "By default reads run at once and anything else (a write, a \
move, a terminal command) shows an Allow / Deny dialog on the computer. The \
person's rules can ask less often.\n\
- If the person has not answered after about 10 seconds, the reply says \
\"Waiting for you to allow this\" and gives a call_id. Tell the person to \
look at that computer, then call get_tool_result with the call_id to get the \
result (it waits a few seconds each time). Do not send the same call again.\n\
- A call still going after about 12 seconds answers \"Still running\" with a \
call_id: collect it the same way. list_remote_tool_calls lists the ones held.\n\
- If nobody answers a dialog within 60 seconds the request is cancelled. A \
result is held 5 minutes after it finishes.\n\
- A call belongs to the person, so get_tool_result finds it whichever \
computer it was sent to. A call_id that has finished, expired or is not \
theirs gets the same answer: send the original request again. check_request \
with request_id still works too.",
    },
    Section {
        names: &["jobs", "job", "background"],
        heading: "Background jobs",
        body: "A single call is cut off after 90 seconds. For a longer command \
call job_start: it answers at once with a job_id. Read progress and the exit \
code with job_output (pass the offset to get only new output; it can wait a \
little for it), list jobs with job_list, and stop one with job_cancel. A job keeps running on its computer if the connection drops, and \
the same `device` argument picks the computer.",
    },
    Section {
        names: &["docs", "documentation", "help"],
        heading: "Where the docs are",
        body: "For help with the relay itself (connecting a computer, offline, Claude or \
Gemini setup, approvals, rules, limits), call search_remote_support with a few \
words; it works with every computer offline. The same articles are public at \
/help on this relay. More detail is in the vitruvian-core repository: \
apps/suites/vitruvian-relay/README.md (overview), \
apps/suites/vitruvian-relay/ARCHITECTURE.md (how a request travels and who \
decides what), apps/suites/vitruvian-relay/relay/README.md (the relay's \
routes and its own tools) and apps/suites/vitruvian-relay/connector/README.md \
(vrelay, the rules, jobs, Courier, diagnostics).",
    },
];

/// The guide: every section, or just the one `topic` names. A topic that is
/// missing or that nothing matches gets the whole guide.
pub fn help_text(topic: Option<&str>) -> String {
    let wanted = topic.map(|t| t.trim().to_lowercase()).unwrap_or_default();
    let one = SECTIONS
        .iter()
        .find(|s| !wanted.is_empty() && s.names.contains(&wanted.as_str()));
    match one {
        Some(s) => format!("{}\n{}", s.heading, s.body),
        None => {
            let mut out = String::from("Vitruvian Desktop Relay: guide\n");
            for s in SECTIONS {
                out.push_str(&format!("\n{}\n{}\n", s.heading, s.body));
            }
            let topics: Vec<&str> = SECTIONS.iter().map(|s| s.names[0]).collect();
            out.push_str(&format!(
                "\nFor one part only, call relay_help with a topic: {}.\n",
                topics.join(", ")
            ));
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_topic_or_an_unknown_one_is_the_whole_guide() {
        let all = help_text(None);
        for s in SECTIONS {
            assert!(all.contains(s.heading), "{}", s.heading);
        }
        assert_eq!(help_text(Some("nonsense")), all);
        assert_eq!(help_text(Some("")), all);
    }

    #[test]
    fn a_topic_is_just_its_section_whatever_its_case() {
        let devices = help_text(Some(" Devices "));
        assert!(devices.starts_with("Several computers"));
        assert!(devices.contains("list_devices") && devices.contains("`device`"));
        assert!(!devices.contains("Background jobs"));
        assert!(help_text(Some("approvals")).contains("check_request"));
        let approvals = help_text(Some("get_tool_result"));
        assert!(approvals.contains("get_tool_result") && approvals.contains("Still running"));
        assert!(help_text(Some("tools")).contains("who_am_i"));
        assert!(help_text(Some("JOBS")).contains("job_start"));
    }

    #[test]
    fn the_docs_section_points_at_the_help_centre_and_its_search_tool() {
        let docs = help_text(Some("docs"));
        assert!(
            docs.contains("/help") && docs.contains("search_remote_support"),
            "{docs}"
        );
        let tools = help_text(Some("tools"));
        for name in [
            "search_remote_support",
            "read_remote_support_article",
            "report_remote_support_outcome",
        ] {
            assert!(tools.contains(name), "{name}");
        }
    }

    #[test]
    fn every_section_is_reachable_and_short_enough_to_read() {
        for s in SECTIONS {
            assert!(help_text(Some(s.names[0])).contains(s.heading));
        }
        assert!(help_text(None).len() < 6_000);
    }
}
